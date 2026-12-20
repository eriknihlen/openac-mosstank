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
use mosstank_data::attack_spells::AttackSpellCatalog;
use mosstank_data::damage::MonsterDamageType;
use mosstank_data::weapon::ladder;
use mosstank_formats::gameinfo::VtankGameInfoDatabase;
use mosstank_settings::model::CombatSettings;
use mosstank_settings::monster::MonsterRuleActions;

use super::equip::{attacks_with_spells, strikes_with};
use super::magic::NO_USABLE_ATTACK_SPELL;
use super::{AmmunitionCrafting, CombatController, Ctx};
use crate::MacroLogChannel;
use crate::assessments::WeaponAssessments;
use crate::debuff::{DebuffIdentity, DebuffLines, DebuffTracker};
use crate::item_debuff::CombatDebuffSource;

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

/// The attack the fight would make on a monster.
#[derive(Debug, Clone, PartialEq)]
pub enum ForeseenAttack {
    /// The rule has no attack.
    None,
    /// Nothing on the Items page can be fought with.
    NoWeapon,
    /// This one.
    With {
        /// The weapon, when it is a certain one.
        weapon: Option<Box<EquipmentItem>>,
        /// How it was come by.
        choice: WeaponChoice,
        /// The element the weapon strikes with or the spell is cast for.
        element: MonsterDamageType,
        /// The spell, when it is a wand's attack.
        spell: Option<ForeseenSpell>,
    },
}

/// What the fight would do to a monster in its reach now.
#[derive(Debug, Clone, PartialEq)]
pub struct Foresight {
    /// The debuffs due on it, in the order they are cast, each with what it
    /// is cast from.
    pub debuffs: Vec<CombatDebuffSource>,
    /// Then the attack.
    pub attack: ForeseenAttack,
}

impl Decision<'_> {
    fn foresee(
        &mut self,
        cx: &mut Look<'_>,
        actions: &MonsterRuleActions,
        target: &CombatTarget,
    ) -> Foresight {
        let items = self.pass.inventory(cx.automation);
        self.collect_debuff_sources(cx, actions, target, &items);
        let due = self.due_debuffs(cx, actions, target, &items, usize::MAX);
        let debuffs = due
            .iter()
            .filter_map(|step| self.choose_debuff_source(cx, step.identity, target, &items, false))
            .collect();
        Foresight {
            debuffs,
            attack: self.foresee_attack(cx, actions, target),
        }
    }

    fn foresee_attack(
        &mut self,
        cx: &mut Look<'_>,
        actions: &MonsterRuleActions,
        target: &CombatTarget,
    ) -> ForeseenAttack {
        if !actions.attacks() && !actions.uses_streak() {
            return ForeseenAttack::None;
        }
        let equipment = self.plan_equipment(cx, actions, target);
        if equipment.is_some_and(|plan| plan.nothing_can_fight) {
            return ForeseenAttack::NoWeapon;
        }
        let (weapon, choice) = equipment.map_or((0, WeaponChoice::AnyWand), |plan| {
            (plan.weapon, plan.choice)
        });
        let wanted = self.resolve_attack_element(cx, actions, target);
        let owned = self.pass.equipment(cx.automation);
        let (element, spell) = match owned.iter().find(|item| item.object_id == weapon) {
            Some(weapon) if !attacks_with_spells(weapon) => (strikes_with(weapon, wanted), None),
            _ => {
                let distance = f64::from(target.distance);
                let spell = self.foresee_spell(cx, actions, wanted, distance);
                (wanted, Some(spell))
            }
        };
        ForeseenAttack::With {
            weapon: owned
                .into_iter()
                .find(|item| item.object_id == weapon)
                .map(Box::new),
            choice,
            element,
            spell,
        }
    }
}

impl CombatController {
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

    /// What the fight would do to this monster now, were it in reach, by
    /// the rule that has these actions: the fight's own decisions, asked
    /// with a memory of their own, so nothing is said and the fight goes on
    /// as if nobody had asked. None while the attack spells known are not
    /// sorted yet ([`Self::warm_spell_catalogs`]).
    ///
    /// Walls in the way are not looked at: where everybody stands when the
    /// shot is made is the fight's to see.
    #[must_use]
    pub fn foresee(
        &self,
        cx: &mut Look<'_>,
        actions: &MonsterRuleActions,
        target: &CombatTarget,
    ) -> Option<Foresight> {
        if !self.spell_catalogs_are_current(cx.automation) {
            return None;
        }
        // The fight asks only once the monster is in its reach.
        #[allow(clippy::cast_possible_truncation)]
        let reach = self.attack_range(cx.settings) as f32;
        let target = CombatTarget {
            distance: target.distance.min(reach),
            ..target.clone()
        };
        Some(
            self.decision(&mut PassMemory::default())
                .foresee(cx, actions, &target),
        )
    }

    /// The fight's judgement with a memory of somebody else's, so asking it
    /// changes nothing.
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
}
