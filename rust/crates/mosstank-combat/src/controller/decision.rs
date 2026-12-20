//! What the fight decides, apart from what it does about it: the weapon,
//! the off hand, the element, the debuffs due and the attack spell.
//!
//! A [`Decision`] only reads the fight: it borrows what the fight knows and
//! keeps what it learns in a [`PassMemory`] the caller owns. What the fight
//! says in chat or in its log because of a decision is left in that memory
//! too, and the fight says it once the decision is made
//! ([`CombatController::decide`]). So somebody else can ask the same
//! questions with a memory of their own and change nothing
//! ([`CombatController::foresee`]).

use std::collections::HashMap;

use ac_plugin_abi::combat::CombatTarget;
use ac_plugin_abi::items::{EquipmentItem, InventoryItem};
use ac_plugin_abi::magic::SpellInfo;
use ac_plugin_abi::projectile::{ProjectilePathResult, ProjectilePathStatus};
use ac_plugin_abi::world::ProjectilePathKind;
use mosstank_automation::Automation;
use mosstank_automation::equipment::is_weapon_slot;
use mosstank_data::attack_spells::AttackSpellCatalog;
use mosstank_data::damage::MonsterDamageType;
use mosstank_data::weapon::{ladder, launcher_type};
use mosstank_formats::gameinfo::VtankGameInfoDatabase;
use mosstank_settings::ammunition;
use mosstank_settings::model::CombatSettings;
use mosstank_settings::monster::{
    MonsterActionFlags, MonsterRuleActions, PatternCache, ResolvedMonsterRule,
};

use super::equip::{AmmunitionPlanKind, attacks_with_spells, own_element, quiver, stance_for};
use super::magic::NO_USABLE_ATTACK_SPELL;
use super::{AmmunitionCrafting, CombatController, Ctx, RANDOM_DAMAGE_CYCLE};
use crate::MacroLogChannel;
use crate::assessments::WeaponAssessments;
use crate::debuff::{DebuffIdentity, DebuffLines, DebuffTracker};
use crate::gate::{Prepare, find_wielded, primary_for};
use crate::hunt;
use crate::item_debuff::CombatDebuffSource;

/// A slot a weapon is held in, for one only supposed to be in hand.
const MAIN_HAND: u32 = 0x0010_0000;

/// What a decision asks of the client and the settings.
#[allow(missing_debug_implementations)]
pub struct Look<'a> {
    /// The client, which a decision only reads.
    pub automation: &'a mut dyn Automation,
    /// The combat settings.
    pub settings: &'a CombatSettings,
    /// The crafting, when the plugin has it.
    pub crafting: Option<&'a dyn AmmunitionCrafting>,
}

impl Ctx<'_> {
    /// The same call, to decide with.
    pub fn look(&mut self) -> Look<'_> {
        Look {
            automation: &mut *self.automation,
            settings: self.settings,
            crafting: self.crafting.as_deref(),
        }
    }
}

/// Something a decision has to say.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Remark {
    /// The attack's own warning, said once a run.
    Warning(String),
    /// A macro log line.
    Log(MacroLogChannel, String),
    /// Ammunition was looked for among what could be crafted.
    AskedCrafting,
}

/// What one pass has asked already, so each question goes to the client
/// once, and what it has to say about the answers.
#[derive(Default)]
pub(super) struct PassMemory {
    elements: Vec<(MonsterRuleActions, u32, MonsterDamageType)>,
    pub(super) debuff_sources: HashMap<(DebuffIdentity, u32), Vec<CombatDebuffSource>>,
    /// The sources of debuffs not asked about yet, before what the character
    /// cannot cast is left out.
    pub(super) collected_sources: HashMap<(DebuffIdentity, u32), Vec<CombatDebuffSource>>,
    /// The flights the fight tested; a decision only reads them.
    pub(super) clearance: Vec<((u32, ProjectilePathKind), ProjectilePathResult)>,
    pub(super) debuff_spells: HashMap<DebuffIdentity, Option<SpellInfo>>,
    /// Whether this pass has sorted every known combat spell into
    /// `debuff_spells` (each debuff's strongest).
    pub(super) debuff_spells_complete: bool,
    /// Which spells are which debuff, read from the spell table once a
    /// pass.
    debuff_lines: Option<std::rc::Rc<DebuffLines>>,
    pub(super) deliverable: HashMap<(MonsterDamageType, u32), bool>,
    pub(super) components: HashMap<u32, bool>,
    equipment: Option<Vec<EquipmentItem>>,
    inventory: Option<std::rc::Rc<[InventoryItem]>>,
    /// The attack spells refused: name, quality and why.
    pub(super) spell_refusals: HashMap<u32, (String, i32, String)>,
    pub(super) ammunition_counts: Option<HashMap<String, i32>>,
    pub(super) ammunition_answers: HashMap<String, bool>,
    /// How many more times the crafting may be asked whether ammunition
    /// could be made; none for as often as it takes.
    pub(super) crafting_looks: Option<usize>,
    /// It would have been asked once more: the answer given is no answer.
    pub(super) looks_ran_out: bool,
    remarks: Vec<Remark>,
}

impl PassMemory {
    /// What the character owns to wield.
    pub(super) fn equipment(&mut self, automation: &mut dyn Automation) -> Vec<EquipmentItem> {
        if let Some(equipment) = &self.equipment {
            return equipment.clone();
        }
        let equipment = if automation.equipment_available() {
            automation.owned_equipment()
        } else {
            Vec::new()
        };
        self.equipment = Some(equipment.clone());
        equipment
    }

    /// Goes on as if this item (0: none) were in the main hand; whether that
    /// changes anything.
    fn take_in_hand(&mut self, automation: &mut dyn Automation, object_id: u32) -> bool {
        if object_id == 0 {
            return false;
        }
        let mut equipment = self.equipment(automation);
        let is_held = |item: &EquipmentItem| is_weapon_slot(item.equipped_location);
        let taken = equipment
            .iter()
            .position(|item| item.object_id == object_id && !is_held(item));
        if let Some(at) = taken {
            for item in equipment.iter_mut().filter(|item| is_held(item)) {
                item.equipped_location = 0;
            }
            equipment[at].equipped_location = MAIN_HAND;
            self.equipment = Some(equipment);
            self.elements.clear();
        }
        taken.is_some()
    }

    /// What the character carries.
    pub(super) fn inventory(
        &mut self,
        automation: &mut dyn Automation,
    ) -> std::rc::Rc<[InventoryItem]> {
        if let Some(inventory) = &self.inventory {
            return std::rc::Rc::clone(inventory);
        }
        let inventory = automation.owned_items_shared();
        self.inventory = Some(std::rc::Rc::clone(&inventory));
        inventory
    }

    /// The element resolved for a rule and monster earlier in the pass.
    pub(super) fn element(
        &self,
        actions: &MonsterRuleActions,
        object_id: u32,
    ) -> Option<MonsterDamageType> {
        self.elements
            .iter()
            .find(|(memo, id, _)| *id == object_id && memo == actions)
            .map(|(_, _, element)| *element)
    }

    pub(super) fn keep_element(
        &mut self,
        actions: &MonsterRuleActions,
        object_id: u32,
        element: MonsterDamageType,
    ) {
        self.elements.push((actions.clone(), object_id, element));
    }

    /// What the pass already knows about a flight (untested: clear).
    pub(super) fn known_clear(
        &self,
        target_object_id: u32,
        kind: Option<ProjectilePathKind>,
    ) -> bool {
        let Some(shape) = kind else {
            return true;
        };
        self.clearance
            .iter()
            .find(|((target, memo_shape), _)| *target == target_object_id && *memo_shape == shape)
            .is_none_or(|(_, result)| result.status == ProjectilePathStatus::Clear)
    }

    /// Which spells are which debuff (read once per pass).
    pub(super) fn debuff_lines(
        &mut self,
        automation: &mut dyn Automation,
    ) -> std::rc::Rc<DebuffLines> {
        if let Some(lines) = &self.debuff_lines {
            return std::rc::Rc::clone(lines);
        }
        let lines = std::rc::Rc::new(DebuffLines::of(automation.spells()));
        self.debuff_lines = Some(std::rc::Rc::clone(&lines));
        lines
    }

    /// Why the pass found no attack spell: one clause per reason.
    pub(super) fn no_usable_attack_spell_reason(&self) -> String {
        if self.spell_refusals.is_empty() {
            return format!("{NO_USABLE_ATTACK_SPELL}: none of the wanted kind is known");
        }
        let mut reasons: Vec<&str> = self
            .spell_refusals
            .values()
            .map(|(_, _, reason)| reason.as_str())
            .collect();
        reasons.sort_unstable();
        reasons.dedup();
        let clauses: Vec<String> = reasons
            .iter()
            .map(|reason| {
                let mut group: Vec<&(String, i32, String)> = self
                    .spell_refusals
                    .values()
                    .filter(|(_, _, r)| r == reason)
                    .collect();
                group.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                let best = &group[0].0;
                let others = group.len() - 1;
                if others == 0 {
                    format!("{best}: {reason}")
                } else {
                    format!("{best} and {others} lower: {reason}")
                }
            })
            .collect();
        format!("{NO_USABLE_ATTACK_SPELL} ({})", clauses.join("; "))
    }

    pub(super) fn warn(&mut self, text: impl Into<String>) {
        self.remarks.push(Remark::Warning(text.into()));
    }

    pub(super) fn log(&mut self, channel: MacroLogChannel, text: String) {
        self.remarks.push(Remark::Log(channel, text));
    }

    pub(super) fn asked_crafting(&mut self) {
        self.remarks.push(Remark::AskedCrafting);
    }
}

/// The fight's judgement, for one monster at a time.
pub(super) struct Decision<'a> {
    pub(super) game_info: &'a VtankGameInfoDatabase,
    pub(super) debuffs: &'a DebuffTracker,
    pub(super) weapon_assessments: &'a WeaponAssessments,
    pub(super) attack_catalog: &'a AttackSpellCatalog,
    /// The fight's clock, seconds.
    pub(super) now: f64,
    pub(super) pass: &'a mut PassMemory,
}

/// How the weapon of an [`EquipmentPlan`] was come by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WeaponChoice {
    /// No weapon is asked for, so it is a wand: the one in hand, else the
    /// first on the Items page.
    AnyWand,
    /// The rule names it.
    Named,
    /// The automatic choice, and why.
    Automatic(ladder::Selection),
}

/// What the fight wields against a monster.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EquipmentPlan {
    /// The weapon's object id, 0 for none of its own.
    pub weapon: u32,
    /// How it was come by.
    pub choice: WeaponChoice,
    /// The off hand's object id, 0 for empty; none when the gate picks it.
    pub offhand: Option<u32>,
    /// The automatic choice has left nothing to fight with.
    pub nothing_can_fight: bool,
}

/// The spell a wand attacks with.
#[derive(Debug, Clone, PartialEq)]
pub enum ForeseenSpell {
    /// The one of this name.
    Cast(String),
    /// None can be cast, and why.
    Unusable(String),
    /// It is settled only during the fight: a ring counts the monsters
    /// about, a drain weighs both healths, a random element is rolled.
    SettledInTheFight,
}

/// What a launcher is fed.
#[derive(Debug, Clone, PartialEq)]
pub enum ForeseenAmmunition {
    /// This, from the quiver or the pack.
    Carried(String),
    /// This, made first.
    Made(String),
    /// None of this element can be had (none at all: `None`). The fight
    /// shoots on with what is in the quiver, when there is something.
    Missing {
        /// The element wanted.
        wanted: MonsterDamageType,
        /// The name of what is in the quiver.
        quiver: Option<String>,
    },
    /// The game database that lists ammunition is not there; the fight
    /// shoots what is in the quiver, when there is something.
    NoDatabase {
        /// The name of what is in the quiver.
        quiver: Option<String>,
    },
}

/// The attack the fight would make on a monster.
#[derive(Debug, Clone, PartialEq)]
pub enum ForeseenAttack {
    /// The rule has no attack.
    None,
    /// Nothing on the Items page can be fought with.
    NoWeapon,
    /// It takes a wand, or the next debuff does, and the character has none
    /// in hand and none of the Items page's: the macro stops and says so.
    NoWand {
        /// The debuff it stops at; none when it is the attack.
        debuff: Option<DebuffIdentity>,
    },
    /// This one.
    With {
        /// The weapon, when the client knows it as one.
        weapon: Option<Box<EquipmentItem>>,
        /// How it was come by.
        choice: WeaponChoice,
        /// The element the weapon or its ammunition strikes with, or the
        /// spell is cast for; `None` when nothing says.
        element: MonsterDamageType,
        /// What a launcher is fed.
        ammunition: Option<ForeseenAmmunition>,
        /// The spell, when it is a wand's attack.
        spell: Option<ForeseenSpell>,
    },
}

/// What the fight would do to a monster in its reach.
#[derive(Debug, Clone, PartialEq)]
pub struct Foresight {
    /// The debuffs due on it, in the order they are cast, each with what it
    /// is cast from.
    pub debuffs: Vec<CombatDebuffSource>,
    /// Then the attack, with those debuffs up.
    pub attack: ForeseenAttack,
}

/// Whether the fight takes a monster up where it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// It does.
    InReach,
    /// It is farther off than the fight attacks.
    TooFar,
    /// It is nearer than the fight attacks.
    TooClose,
    /// The hunt under way leaves it alone.
    LeftAlone,
}

/// A monster as the fight first takes it up.
#[derive(Debug, Clone)]
pub struct Meeting {
    /// The monster, at the distance where that happens: its own while it is
    /// in reach.
    pub target: CombatTarget,
    /// Whether that is where it stands.
    pub reach: Reach,
    /// The rule it gets there.
    pub rule: ResolvedMonsterRule,
}

/// How many steps of the fight are looked ahead at: more than there are
/// debuffs, each with a change of hands.
const MOST_STEPS: usize = 64;

/// What the fight does next to a monster.
enum NextStep {
    Debuff(Box<CombatDebuffSource>),
    Attack(ForeseenAttack),
}

/// What the fight would do to a monster, being worked out
/// ([`CombatController::search_foresight`]).
#[allow(missing_debug_implementations)]
pub struct ForesightSearch {
    actions: MonsterRuleActions,
    target: CombatTarget,
    /// The fight's clock as it began, seconds.
    now: f64,
    /// What rests on the monsters, with the debuffs foreseen.
    landed: DebuffTracker,
    pass: PassMemory,
    steps: usize,
    debuffs: Vec<CombatDebuffSource>,
}

/// What a step of the search came to.
#[derive(Debug, Clone, PartialEq)]
pub enum ForesightStep {
    /// Nothing is foreseen before the attack spells known are sorted.
    SpellsNotSorted,
    /// There is more to ask.
    GoesOn,
    /// The answer.
    Found(Foresight),
}

/// The rule as the fight has it with each element it rolls, when those
/// differ in the debuffs.
pub(super) fn rolled(actions: &MonsterRuleActions) -> Vec<MonsterRuleActions> {
    if actions.damage_type != MonsterDamageType::Random
        || !actions.flags.intersects(MonsterActionFlags::VULNERABILITY)
    {
        return Vec::new();
    }
    RANDOM_DAMAGE_CYCLE
        .into_iter()
        .map(|damage_type| MonsterRuleActions {
            damage_type,
            ..actions.clone()
        })
        .collect()
}

impl Decision<'_> {
    /// The next step, and what it has the character take in hand (0: it
    /// leaves the hands alone).
    fn next_step(
        &mut self,
        cx: &mut Look<'_>,
        actions: &MonsterRuleActions,
        target: &CombatTarget,
    ) -> (NextStep, u32) {
        self.next_debuff(cx, actions, target)
            .unwrap_or_else(|| self.foresee_attack(cx, actions, target))
    }

    /// The same while a debuff is due; none when the attack is next.
    fn next_debuff(
        &mut self,
        cx: &mut Look<'_>,
        actions: &MonsterRuleActions,
        target: &CombatTarget,
    ) -> Option<(NextStep, u32)> {
        let items = self.pass.inventory(cx.automation);
        let due = self.due_debuffs(cx, actions, target, &items, 1);
        let source = due
            .first()
            .and_then(|step| self.choose_debuff_source(cx, step.identity, target, &items, false))?;
        let hand = if source.uses_item() {
            source.item_object_id
        } else if cx.automation.equipment_available() {
            let equipment = self.pass.equipment(cx.automation);
            let request = self.wand_for_debuffs(cx, actions, target, &items, &equipment);
            let Some(wand) = readied(cx, &equipment, &request) else {
                let debuff = Some(source.identity);
                return Some((NextStep::Attack(ForeseenAttack::NoWand { debuff }), 0));
            };
            wand
        } else {
            0
        };
        Some((NextStep::Debuff(Box::new(source)), hand))
    }

    fn foresee_attack(
        &mut self,
        cx: &mut Look<'_>,
        actions: &MonsterRuleActions,
        target: &CombatTarget,
    ) -> (NextStep, u32) {
        let without = |attack| (NextStep::Attack(attack), 0);
        if !actions.attacks() && !actions.uses_streak() {
            return without(ForeseenAttack::None);
        }
        let plan = self.plan_equipment(cx, actions, target);
        if plan.is_some_and(|plan| plan.nothing_can_fight) {
            return without(ForeseenAttack::NoWeapon);
        }
        let (planned, mut choice) = plan.map_or((0, WeaponChoice::AnyWand), |plan| {
            (plan.weapon, plan.choice)
        });
        let equipment = self.pass.equipment(cx.automation);
        let (wanted, planned) = stance_for(planned, &equipment);
        let mut hand = planned;
        if cx.automation.equipment_available() {
            let request = Prepare {
                override_item_id: planned,
                auto_select: planned == 0,
                ..Prepare::mode(wanted)
            };
            let Some(ready) = readied(cx, &equipment, &request) else {
                return without(ForeseenAttack::NoWand { debuff: None });
            };
            hand = ready;
        }
        if hand != planned {
            choice = WeaponChoice::AnyWand;
        }
        let weapon = equipment.iter().find(|item| item.object_id == hand);
        let (element, ammunition, spell) = match weapon {
            Some(weapon) if launcher_type(weapon) != 0 => {
                let (element, fed) = self.foresee_ammunition(cx, &equipment, hand, actions, target);
                (element, Some(fed), None)
            }
            Some(weapon) if !attacks_with_spells(weapon) => (own_element(weapon), None, None),
            _ => {
                let element = self.resolve_attack_element(cx, actions, target);
                let distance = f64::from(target.distance);
                let spell = self.foresee_spell(cx, actions, element, distance);
                (element, None, Some(spell))
            }
        };
        let attack = ForeseenAttack::With {
            weapon: weapon.cloned().map(Box::new),
            choice,
            element,
            ammunition,
            spell,
        };
        (NextStep::Attack(attack), hand)
    }

    fn foresee_ammunition(
        &mut self,
        cx: &mut Look<'_>,
        equipment: &[EquipmentItem],
        launcher: u32,
        actions: &MonsterRuleActions,
        target: &CombatTarget,
    ) -> (MonsterDamageType, ForeseenAmmunition) {
        let configured = actions.damage_type;
        let plan = self.plan_ammunition(cx, equipment, launcher, configured, actions, target);
        let carried = match plan.kind {
            AmmunitionPlanKind::Satisfied | AmmunitionPlanKind::Wield => {
                ForeseenAmmunition::Carried(plan.name)
            }
            AmmunitionPlanKind::Craft => ForeseenAmmunition::Made(plan.name),
            AmmunitionPlanKind::Unavailable => {
                let quiver = quiver(equipment);
                let element = quiver.map_or(MonsterDamageType::None, |stack| {
                    let options = &self.game_info.ammunition_options;
                    let listed = options.iter().find(|option| option.name == stack.name);
                    listed.map_or_else(|| own_element(stack), ammunition::element_of)
                });
                let quiver = quiver.map(|stack| stack.name.clone());
                let fed = if self.game_info.is_loaded {
                    ForeseenAmmunition::Missing {
                        wanted: plan.element,
                        quiver,
                    }
                } else {
                    ForeseenAmmunition::NoDatabase { quiver }
                };
                return (element, fed);
            }
        };
        (plan.element, carried)
    }
}

/// What the gate would ready for a request; none when it takes a wand and
/// there is none.
fn readied(cx: &mut Look<'_>, equipment: &[EquipmentItem], request: &Prepare<'_>) -> Option<u32> {
    let worn = find_wielded(equipment);
    primary_for(cx.automation, cx.settings, equipment, worn, request).object_id
}

/// The greatest distance a scan can give that is nearer than `range`.
#[allow(clippy::cast_possible_truncation)]
fn just_inside(range: f64) -> f32 {
    let nearest = range as f32;
    if f64::from(nearest) < range {
        nearest
    } else {
        nearest.next_down()
    }
    .max(0.0)
}

impl CombatController {
    /// The fight's judgement as it knows things now.
    pub(super) fn decision<'a>(&'a self, pass: &'a mut PassMemory) -> Decision<'a> {
        Decision {
            game_info: &self.game_info,
            debuffs: &self.debuffs,
            weapon_assessments: &self.weapon_assessments,
            attack_catalog: &self.attack_catalog,
            now: self.now,
            pass,
        }
    }

    /// Decides, then says in chat and in the log what came of it.
    pub(super) fn decide<R>(
        &mut self,
        cx: &mut Ctx<'_>,
        ask: impl FnOnce(&mut Decision<'_>, &mut Look<'_>) -> R,
    ) -> R {
        let mut decision = Decision {
            game_info: &self.game_info,
            debuffs: &self.debuffs,
            weapon_assessments: &self.weapon_assessments,
            attack_catalog: &self.attack_catalog,
            now: self.now,
            pass: &mut self.pass,
        };
        let answer = ask(&mut decision, &mut cx.look());
        for remark in std::mem::take(&mut self.pass.remarks) {
            match remark {
                Remark::Warning(text) => self.post_attack_warning(cx.automation, &text),
                Remark::Log(channel, text) => self.log_line(channel, &text),
                Remark::AskedCrafting => {
                    if let Some(crafting) = cx.crafting.as_deref_mut() {
                        crafting.was_asked(&mut *cx.automation);
                    }
                }
            }
        }
        answer
    }

    /// The monster as the fight first takes it up, and the rule it gets
    /// there (the rules' regexes kept in `patterns`: the answer counts only
    /// when those did not run out).
    ///
    /// One out of reach comes into it, or is walked up to, and is first
    /// scanned just inside the attack distance. The scan teaches the fight
    /// the monster's species before the rule is chosen.
    #[must_use]
    pub fn meet(
        &self,
        settings: &CombatSettings,
        target: &CombatTarget,
        patterns: &PatternCache,
    ) -> Meeting {
        let distance = f64::from(target.distance);
        let (reach, met_at) = match hunt::fought_from(self.hunt.as_ref(), settings, &target.name) {
            None => (Reach::LeftAlone, target.distance),
            Some(range) if distance > range => (Reach::TooFar, just_inside(range)),
            #[allow(clippy::cast_possible_truncation)]
            Some(_) if distance < settings.minimum_range => {
                (Reach::TooClose, (settings.minimum_range as f32).next_up())
            }
            Some(_) => (Reach::InReach, target.distance),
        };
        let target = CombatTarget {
            distance: met_at,
            ..target.clone()
        };
        Meeting {
            rule: settings.resolve_rule_once_met(&target, patterns),
            target,
            reach,
        }
    }

    /// What the fight would do to a monster met with a rule of these
    /// actions, all of it in one call: [`Self::search_foresight`] to its end.
    /// None while the attack spells known are not sorted yet.
    #[must_use]
    pub fn foresee(
        &self,
        cx: &mut Look<'_>,
        actions: &MonsterRuleActions,
        target: &CombatTarget,
    ) -> Option<Foresight> {
        let mut search = self.begin_foresight(actions, target);
        loop {
            match self.search_foresight(cx, &mut search) {
                ForesightStep::SpellsNotSorted => return None,
                ForesightStep::GoesOn => {}
                ForesightStep::Found(found) => return Some(found),
            }
        }
    }

    /// Begins to work out what the fight would do to a monster met with a
    /// rule of these actions. What rests on the monster counts as it is now.
    #[must_use]
    pub fn begin_foresight(
        &self,
        actions: &MonsterRuleActions,
        target: &CombatTarget,
    ) -> ForesightSearch {
        ForesightSearch {
            actions: actions.clone(),
            target: target.clone(),
            now: self.now,
            landed: self.debuffs.clone(),
            pass: PassMemory::default(),
            steps: 0,
            debuffs: Vec::new(),
        }
    }

    /// Goes on by one step: the fight's own decisions, asked with a memory
    /// of their own, so nothing is said and the fight goes on as if nobody
    /// had asked. Each debuff foreseen counts as landed and what it is cast
    /// with as in hand for the steps after it, as they do in the fight. A
    /// step is about what the fight decides in one pass, as a call has a
    /// budget and the fight takes a pass for each as well.
    ///
    /// The search is over when it found the answer, and void when the attack
    /// spells known are not sorted ([`Self::warm_spell_catalogs`]).
    ///
    /// Walls in the way are not looked at: where everybody stands when the
    /// shot is made is the fight's to see.
    pub fn search_foresight(
        &self,
        cx: &mut Look<'_>,
        search: &mut ForesightSearch,
    ) -> ForesightStep {
        if !self.spell_catalogs_are_current(cx.automation) {
            return ForesightStep::SpellsNotSorted;
        }
        let ForesightSearch {
            actions,
            target,
            now,
            landed,
            pass,
            steps,
            debuffs,
        } = search;
        let mut decision = Decision {
            debuffs: landed,
            now: *now,
            ..self.decision(pass)
        };
        *steps += 1;
        if *steps == 1 {
            decision.collect_debuff_sources(cx, actions, target);
            return ForesightStep::GoesOn;
        }
        let (mut next, hand) = decision.next_step(cx, actions, target);
        if let NextStep::Debuff(again) = &next
            && debuffs.iter().any(|seen| seen.identity == again.identity)
        {
            // It wears off before the rest is cast: listed once.
            (next, _) = decision.foresee_attack(cx, actions, target);
        }
        let gives_up = *steps > MOST_STEPS;
        // The fight decides again with the item in hand.
        if !gives_up && pass.take_in_hand(cx.automation, hand) {
            return ForesightStep::GoesOn;
        }
        let mut attack = match next {
            NextStep::Attack(attack) => attack,
            NextStep::Debuff(_) if gives_up => ForeseenAttack::None,
            NextStep::Debuff(source) => {
                landed.record_applied(target.object_id, source.identity, &source.spell, *now);
                pass.elements.clear();
                debuffs.push(*source);
                return ForesightStep::GoesOn;
            }
        };
        // A rolled element's vulnerability is cast in between the attacks,
        // and stops the macro as well when there is no wand for it. It alone
        // does not have the monster taken up.
        if attack != ForeseenAttack::None || !debuffs.is_empty() {
            let mut decision = Decision {
                debuffs: landed,
                now: *now,
                ..self.decision(pass)
            };
            let stops = rolled(actions).into_iter().find_map(|rolled| {
                match decision.next_debuff(cx, &rolled, target)?.0 {
                    NextStep::Attack(stop) => Some(stop),
                    NextStep::Debuff(_) => None,
                }
            });
            attack = stops.unwrap_or(attack);
        }
        ForesightStep::Found(Foresight {
            debuffs: std::mem::take(debuffs),
            attack,
        })
    }
}
