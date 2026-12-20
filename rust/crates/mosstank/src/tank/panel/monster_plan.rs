//! What the bot will do, at the bottom of the Monster Rules window: the rule
//! the monster selected in the world gets, then the debuffs and the attack,
//! in plain words. The answer is the fight's own
//! (`CombatController::foresee`); nothing here decides anything, and asking
//! changes nothing in the fight.

use ac_plugin_abi::combat::CombatTarget;
use ac_plugin_abi::items::EquipmentItem;
use ac_plugin_abi::ui::UiValue;
use ac_plugin_abi::world::{SelectionChange, selection_source};
use mosstank_combat::controller::{
    ForeseenAmmunition, ForeseenAttack, ForeseenSpell, Foresight, ForesightSearch, ForesightStep,
    Look, Meeting, Reach, WeaponChoice,
};
use mosstank_combat::debuff::{self, DebuffIdentity};
use mosstank_combat::item_debuff::CombatDebuffSource;
use mosstank_data::damage::MonsterDamageType;
use mosstank_data::weapon::element as weapon_element;
use mosstank_data::weapon::ladder::{self, Bonus, Step};
use mosstank_data::weapon::strength::Kind;
use mosstank_dotnet::text::{casing, ordinal};
use mosstank_settings::monster::{MonsterActionFlags, MonsterRule, MonsterRuleActions};
use openac_plugin_compat::number::format_f64;

use super::monster_rules::{EVERYTHING_ELSE, WINDOW, damage_words, rule_name};
use super::t;
use crate::tank::TankCx;
use crate::tank::rules::CraftingHook;

/// How often the fight is asked while the window is shown, seconds.
const ASK_SECONDS: f64 = 0.5;

/// Why the fight has no wand to cast with.
const NO_WAND_LISTED: &str = "none you carry is on the Items page";

const HINT: &str = "Select a monster to see what the bot will do.";

/// The rows the window has, and the most one text takes of them.
const ROWS: usize = 5;
const ROWS_A_TEXT: usize = 2;
/// The characters that fit in a row at the window's smallest, in any
/// theme's font.
const ROW_CHARACTERS: usize = 92;

/// A caption, empty on a row that goes on with the text above, and a text.
type Row = (&'static str, String);

/// What the window keeps of it.
#[derive(Debug, Clone, Default)]
pub(crate) struct PlanState {
    due: f64,
    rows: Vec<Row>,
    /// The monster whose rule was chosen last.
    followed: u32,
    /// What something other than the player selected last, 0 for nothing.
    not_the_players: u32,
    /// Counts what makes an answer being worked out void.
    changes: u64,
}

/// An answer being worked out, and what it is about.
#[allow(missing_debug_implementations)]
pub(crate) struct PlanSearch {
    met: Meeting,
    search: ForesightSearch,
    /// [`PlanState::changes`] as it began.
    changes: u64,
}

impl PlanState {
    /// The rules are others, or the monsters are: the next monster selected
    /// chooses its rule.
    pub(super) fn forget(&mut self) {
        self.rows.clear();
        self.followed = 0;
        self.outdate();
    }

    /// The rules or the settings are others, or may be: an answer that is
    /// half worked out would be half of the old ones, and is begun again.
    pub(crate) fn outdate(&mut self) {
        self.changes += 1;
    }

    /// The client says who selected what. The fight selects the monsters it
    /// attacks, and those do not take the rule the player is looking at
    /// away.
    pub(crate) fn selection_changed(&mut self, change: &SelectionChange) {
        let by_player = matches!(
            change.source,
            selection_source::MOUSE | selection_source::KEYBOARD
        );
        self.not_the_players = if by_player {
            0
        } else {
            change.selected.unwrap_or(0)
        };
    }
}

/// `MonsterPlanHint`, `MonsterPlanCaption<row>` and `MonsterPlanText<row>`.
pub(super) fn value(cx: &TankCx<'_>, name: &str) -> Option<UiValue> {
    let rows = &cx.core.panel.monster_rules.plan.rows;
    let name = name.strip_prefix("MonsterPlan")?;
    if name == "Hint" {
        return t(if rows.is_empty() { HINT } else { "" });
    }
    let row = |number: &str| rows.get(number.parse::<usize>().ok()?.checked_sub(1)?);
    if let Some(number) = name.strip_prefix("Caption") {
        return t(row(number).map_or("", |(caption, _)| caption));
    }
    let number = name.strip_prefix("Text")?;
    t(row(number).map_or_else(String::new, |(_, text)| text.clone()))
}

impl TankCx<'_> {
    /// Asks the fight about the monster selected in the world, while the
    /// window is shown and twice a second at most, a step of the answer a
    /// tick. A monster the player newly selected has its rule chosen, once.
    pub(crate) fn ask_what_the_bot_will_do(&mut self, elapsed_seconds: f64) {
        let plan = &mut self.core.panel.monster_rules.plan;
        plan.due -= elapsed_seconds.max(0.0);
        if let Some(search) = self.core.memo.plan.take() {
            let selected = self.client.rules().selected_object().unwrap_or(0);
            if search.changes == plan.changes && search.met.target.object_id == selected {
                self.go_on_with_plan(search);
                return;
            }
            plan.due = 0.0;
        }
        if plan.due > 0.0 {
            return;
        }
        plan.due = ASK_SECONDS;
        if !self.client.mag().ui_view_visible(WINDOW) {
            return;
        }
        let Some(target) = self.monster_selected_in_world() else {
            self.core.panel.monster_rules.plan.rows.clear();
            return;
        };
        // A regex is dear to compile: one a tick, until the answer is known.
        let patterns = self.core.panel.monster_rules.patterns();
        patterns.allow(1);
        let core = &*self.core;
        let met = (core.combat).meet(&core.settings.combat, &target, &patterns);
        let plan = &mut self.core.panel.monster_rules.plan;
        if patterns.ran_out() {
            plan.due = 0.0;
            return;
        }
        if target.object_id != plan.followed && target.object_id != plan.not_the_players {
            plan.followed = target.object_id;
            if let Some(at) = met.rule.index {
                self.core.panel.monster_rules.choose(at);
            }
        }
        let priority = met.rule.priority();
        let why_not = if met.reach == Reach::LeftAlone {
            "None: the hunt under way leaves it alone".to_owned()
        } else if priority < 0 {
            format!("None: priority {priority} leaves these monsters alone")
        } else {
            let core = &mut *self.core;
            core.memo.plan = Some(PlanSearch {
                search: (core.combat).begin_foresight(met.rule.actions(), &met.target),
                changes: core.panel.monster_rules.plan.changes,
                met,
            });
            return;
        };
        self.show_plan(vec![
            ("Monster", monster_in_words(&met)),
            ("Attack", why_not),
        ]);
    }

    /// A step of the answer being worked out, shown once it is whole.
    fn go_on_with_plan(&mut self, mut plan: PlanSearch) {
        if !self.client.mag().ui_view_visible(WINDOW) {
            return;
        }
        let core = &mut *self.core;
        let step = core.combat.search_foresight(
            &mut Look {
                automation: self.client.rules(),
                settings: &core.settings.combat,
                crafting: Some(&CraftingHook {
                    crafting: &mut core.crafting,
                    inventory: &core.settings.inventory,
                    vitals: &core.settings.vitals,
                }),
            },
            &mut plan.search,
        );
        let foresight = match step {
            ForesightStep::SpellsNotSorted => return,
            ForesightStep::GoesOn => {
                core.memo.plan = Some(plan);
                return;
            }
            ForesightStep::Found(foresight) => foresight,
        };
        let met = &plan.met;
        let debuffs = self.debuffs_in_words(&foresight, met.rule.actions());
        let attack = self.attack_in_words(&foresight.attack, &met.target);
        self.show_plan(vec![
            ("Monster", monster_in_words(met)),
            ("Debuffs", debuffs),
            ("Attack", attack),
        ]);
    }

    fn show_plan(&mut self, rows: Vec<Row>) {
        self.core.panel.monster_rules.plan.rows = rows
            .into_iter()
            .flat_map(|(caption, text)| {
                let captions = std::iter::once(caption).chain(std::iter::repeat(""));
                captions.zip(wrapped(&text))
            })
            .take(ROWS)
            .collect();
    }

    fn monster_selected_in_world(&mut self) -> Option<CombatTarget> {
        let selected = self.client.rules().selected_object().unwrap_or(0);
        if selected == 0 {
            return None;
        }
        self.client
            .rules()
            .hostile_targets(f32::MAX)
            .into_iter()
            .find(|target| target.object_id == selected)
            .filter(|target| !target.is_dead && !casing::is_white_space_only(&target.name))
    }

    fn debuffs_in_words(&mut self, foresight: &Foresight, actions: &MonsterRuleActions) -> String {
        let mut names: Vec<String> = foresight
            .debuffs
            .iter()
            .map(|source| self.debuff_in_words(source))
            .collect();
        if let ForeseenAttack::NoWand {
            debuff: Some(stopped_at),
        } = foresight.attack
        {
            let name = debuff_words(stopped_at);
            names.push(format!("{name} needs a wand, and {NO_WAND_LISTED}"));
        } else if actions.damage_type == MonsterDamageType::Random
            && actions.flags.intersects(MonsterActionFlags::VULNERABILITY)
        {
            names.push("a vulnerability to each element rolled".to_owned());
        }
        if names.is_empty() {
            let asks = !debuff::required(actions).is_empty();
            return if asks {
                "None to cast now: it has them already, or no usable spell does it"
            } else {
                "None"
            }
            .to_owned();
        }
        let mut text = names.join(", ");
        if let Some(first) = text.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        text
    }

    fn debuff_in_words(&mut self, source: &CombatDebuffSource) -> String {
        let name = debuff_words(source.identity);
        if source.uses_item() {
            let item = self.item_display_name(source.item_object_id, "");
            format!("{name} with {item}")
        } else {
            name
        }
    }

    fn attack_in_words(&mut self, attack: &ForeseenAttack, target: &CombatTarget) -> String {
        let (weapon, choice, element, ammunition, spell) = match attack {
            ForeseenAttack::None => {
                return "None: Attack, Streak and Ring are off in this rule".to_owned();
            }
            ForeseenAttack::NoWeapon => {
                return "None: nothing on the Items page can be used against it".to_owned();
            }
            ForeseenAttack::NoWand { debuff: None } => {
                return format!("None: it needs a wand, and {NO_WAND_LISTED}; the macro stops");
            }
            ForeseenAttack::NoWand { debuff: Some(_) } => {
                return "None: the macro stops until you add a wand".to_owned();
            }
            ForeseenAttack::With {
                weapon,
                choice,
                element,
                ammunition,
                spell,
            } => (weapon.as_deref(), choice, *element, ammunition, spell),
        };
        let held = weapon.map(|item| self.item_display_name(item.object_id, &item.name));
        let first = match (spell, held) {
            (Some(ForeseenSpell::Unusable(reason)), _) => return reason.clone(),
            (None, held) => held.unwrap_or_default(),
            (Some(ForeseenSpell::Cast(spell)), Some(wand)) => format!("{spell} with {wand}"),
            (Some(ForeseenSpell::Cast(spell)), None) => spell.clone(),
            (Some(ForeseenSpell::SettledInTheFight), Some(wand)) => {
                format!("{wand}, the spell picked during the fight")
            }
            (Some(ForeseenSpell::SettledInTheFight), None) => {
                "A spell picked during the fight".to_owned()
            }
        };
        if let Some(shot) = ammunition.as_ref().and_then(without_ammunition) {
            return first + &shot;
        }
        let mut parts = vec![first];
        let why = match choice {
            WeaponChoice::Automatic(why) => Some(why).filter(|why| why.object_id != 0),
            WeaponChoice::AnyWand | WeaponChoice::Named => None,
        };
        let (Some(item), Some(why)) = (weapon, why) else {
            parts.extend(element_words(element));
            if *choice == WeaponChoice::Named {
                parts.push("named by the rule".to_owned());
            }
            parts.extend(ammunition.as_ref().and_then(made_first));
            return parts.join(", ");
        };
        parts.extend(reasons(
            item,
            why.step,
            element,
            &self.species_words(target),
        ));
        parts.extend(ammunition.as_ref().and_then(made_first));
        let Some((strength, kind)) = why.strength.zip(Kind::of(item)) else {
            return parts.join(", ");
        };
        parts.push(strength_words(kind, strength, true));
        let mut text = parts.join(", ");
        if let Some(beaten) = why.beat {
            let name = self.item_display_name(beaten.object_id, "");
            let strength = strength_words(kind, beaten.strength, false);
            text.push_str(&format!("; next best {name}, {strength}"));
        }
        text
    }

    fn species_words(&self, target: &CombatTarget) -> String {
        if target.species_name.is_empty() {
            self.core.panel.monster_rules.facts().species(&target.name)
        } else {
            target.species_name.clone()
        }
    }
}

/// The monster, the rule it gets and whether the fight can take it up where
/// it stands.
fn monster_in_words(met: &Meeting) -> String {
    let rule = rule_words(&met.target, &met.rule.rule);
    match met.reach {
        Reach::InReach | Reach::LeftAlone => rule,
        Reach::TooFar => format!("{rule}; out of reach now"),
        Reach::TooClose => format!("{rule}; too close now"),
    }
}

fn rule_words(target: &CombatTarget, rule: &MonsterRule) -> String {
    let name = target.name.trim();
    let rule = rule_name(rule);
    if rule == EVERYTHING_ELSE {
        format!("{name}, by the rule for everything else")
    } else if ordinal::equals_ignore_case(rule.trim(), name) {
        format!("{name}, by its own rule")
    } else {
        format!("{name}, by the rule {rule}")
    }
}

fn debuff_words(identity: DebuffIdentity) -> String {
    if identity.flag == MonsterActionFlags::VULNERABILITY {
        let element = element_words(identity.damage_type).unwrap_or_default();
        format!("{element} vulnerability")
    } else {
        debuff::label(identity)
    }
}

/// An element in words; none when nothing says which it is.
fn element_words(element: MonsterDamageType) -> Option<String> {
    Some(match element {
        MonsterDamageType::None => return None,
        MonsterDamageType::Random => "a new element each time".to_owned(),
        other => damage_words(other).to_lowercase(),
    })
}

/// What a launcher does without the ammunition it wants, after its name;
/// none when it has some.
fn without_ammunition(ammunition: &ForeseenAmmunition) -> Option<String> {
    let (lacks, quiver) = match ammunition {
        ForeseenAmmunition::Carried(_) | ForeseenAmmunition::Made(_) => return None,
        ForeseenAmmunition::Missing { wanted, quiver } => {
            let lacks = match wanted {
                MonsterDamageType::None | MonsterDamageType::Random | MonsterDamageType::Fists => {
                    "but no ammunition for it".to_owned()
                }
                wanted => format!(
                    "but no {} ammunition",
                    element_words(*wanted).unwrap_or_default()
                ),
            };
            (lacks, quiver)
        }
        ForeseenAmmunition::NoDatabase { quiver } => (
            "but the list of ammunition is not downloaded yet".to_owned(),
            quiver,
        ),
    };
    Some(match quiver {
        Some(loaded) => format!(", {lacks}: it shoots the {loaded} in the quiver"),
        None => format!(", {lacks} and an empty quiver"),
    })
}

/// The ammunition that has to be made before the first shot.
fn made_first(ammunition: &ForeseenAmmunition) -> Option<String> {
    match ammunition {
        ForeseenAmmunition::Made(name) => Some(format!("once {name} is made")),
        _ => None,
    }
}

/// What spoke for the weapon in the step that chose it.
fn reasons(
    item: &EquipmentItem,
    step: Step,
    element: MonsterDamageType,
    species: &str,
) -> Vec<String> {
    let word = || element_words(element).into_iter();
    let bonuses = || ladder::bonuses_of(item).map(|bonus| bonus_words(bonus).to_owned());
    match step {
        Step::Nothing | Step::Element => word().collect(),
        Step::Slayer => {
            let slayer = if species.is_empty() {
                "slayer of its kind".to_owned()
            } else {
                format!("{species} slayer")
            };
            word().chain([slayer]).collect()
        }
        Step::Imbue => {
            // The weapon's own element, which the ammunition need not have.
            let own = weapon_element::resolve(item.imbued_effect, item.resistance_cleaving, 0);
            let imbue = imbue_words(item);
            word().filter(|_| own != element).chain(imbue).collect()
        }
        Step::Rating | Step::CasterFallback => word().chain(bonuses()).collect(),
        Step::AnyLauncher | Step::LastResort => word()
            .chain(["nothing listed suits it better".to_owned()])
            .collect(),
    }
}

/// The element a weapon's imbue rends or its cleaving does, when it has one.
pub(super) fn imbue_words(item: &EquipmentItem) -> Option<String> {
    let element = weapon_element::resolve(item.imbued_effect, item.resistance_cleaving, 0);
    if element == MonsterDamageType::None {
        return None;
    }
    let rends = weapon_element::resolve(item.imbued_effect, 0, 0) == element;
    let how = if rends { "rending" } else { "cleaving" };
    element_words(element).map(|element| format!("{element} {how}"))
}

pub(super) fn bonus_words(bonus: Bonus) -> &'static str {
    match bonus {
        Bonus::ArmorRending => "armor rending",
        Bonus::CriticalStrike => "critical strike",
        Bonus::CripplingBlow => "crippling blow",
        Bonus::ArmorCleaving => "armor cleaving",
        Bonus::CrushingBlow => "crushing blow",
        Bonus::BitingStrike => "biting strike",
    }
}

/// A weapon's strength, with what it counts when asked.
pub(super) fn strength_words(kind: Kind, value: f64, in_full: bool) -> String {
    let number = |value: f64| format_f64(value, "0.#").unwrap_or_default();
    let (number, counts) = match kind {
        Kind::Melee { .. } | Kind::Thrown => (number(value), " per hit"),
        Kind::Launcher => (number(value), " missile damage"),
        Kind::Caster => (format!("+{}%", number((value - 1.0) * 100.0)), " damage"),
    };
    if in_full { number + counts } else { number }
}

/// A text in rows, broken where it pauses when it can be; the last row takes
/// what is left, to be read whole in its tooltip.
fn wrapped(text: &str) -> Vec<String> {
    let mut rows = Vec::new();
    let mut rest = text;
    while rows.len() + 1 < ROWS_A_TEXT {
        let Some((end, _)) = rest.char_indices().nth(ROW_CHARACTERS) else {
            break;
        };
        // The space after a pause may be the one that no longer fits.
        let head = rest.get(..=end).unwrap_or(rest);
        let Some(at) = ["; ", ", ", " "]
            .iter()
            .find_map(|pause| head.rfind(pause).map(|at| at + pause.len()))
        else {
            break;
        };
        let (row, after) = rest.split_at(at);
        rows.push(row.trim_end().to_owned());
        rest = after;
    }
    rows.push(rest.to_owned());
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_goes_on_in_a_second_row_after_a_pause() {
        let name = "Royal Runed Fire Isparian Two Handed Spear";
        let text = format!("{name}, fire, 52 per hit; next best {name}, 47");
        assert_eq!(
            wrapped(&text),
            [
                format!("{name}, fire, 52 per hit;"),
                format!("next best {name}, 47")
            ]
        );
        assert_eq!(wrapped("None"), ["None"]);
        let fits = "x".repeat(ROW_CHARACTERS);
        assert_eq!(wrapped(&fits), [fits.as_str()]);
        // A list breaks after a comma, and no name is cut.
        let list = ["Corruption"; 12].join(", ");
        let rows = wrapped(&list);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].ends_with("Corruption,") && rows[0].len() <= ROW_CHARACTERS);
        assert_eq!(rows.join(" "), list);
        // What no pause and no space breaks stays whole.
        let endless = "x".repeat(200);
        assert_eq!(wrapped(&endless), [endless.as_str()]);
    }
}
