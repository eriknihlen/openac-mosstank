//! Which elements the weapons on the Items page leave out
//! ([`CombatController::search_element_coverage`]): for each element, what the
//! fight strikes with by a rule that asks for it and leaves the weapon to the
//! automatic choice.

use ac_plugin_abi::combat::CombatTarget;
use ac_plugin_abi::items::EquipmentItem;
use mosstank_automation::surface::is_assessed;
use mosstank_data::attack_spells::resolve_magic_damage_mode;
use mosstank_data::damage::MonsterDamageType;
use mosstank_data::weapon::{is_caster, ladder, launcher_type};
use mosstank_settings::monster::{MonsterActionFlags, MonsterRuleActions};

use super::decision::{Decision, Look, PassMemory};
use super::equip::{AmmunitionPlanKind, main_hand_may_use, own_element};
use super::{CombatController, WAR_MAGIC_SKILL, is_trained};

/// The elements a monster can be weak to.
const ELEMENTS: [MonsterDamageType; 7] = [
    MonsterDamageType::Slash,
    MonsterDamageType::Pierce,
    MonsterDamageType::Bludgeon,
    MonsterDamageType::Cold,
    MonsterDamageType::Fire,
    MonsterDamageType::Acid,
    MonsterDamageType::Electric,
];

/// What the weapons the automatic choice may use are struck with, by a rule
/// for each element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElementCoverage {
    /// A listed weapon is not appraised yet, so nothing is claimed.
    Checking,
    /// A listed launcher cannot be judged: the game database, which has the
    /// ammunition, is not loaded.
    NoAmmunitionTable,
    /// The attack is a spell that has no element to choose, void or a
    /// drain, so no weapon is missing one.
    SpellsWithoutElement,
    /// The elements a rule does not get, none when it gets each.
    Missing(Vec<MonsterDamageType>),
}

impl ElementCoverage {
    /// How many elements there are to cover.
    pub const ELEMENTS: usize = ELEMENTS.len();
}

/// An answer being worked out
/// ([`CombatController::search_element_coverage`]).
#[derive(Default)]
#[allow(missing_debug_implementations)]
pub struct CoverageSearch {
    pass: PassMemory,
    /// The weapons the automatic choice may use, none before they were
    /// looked at.
    weapons: Option<Vec<EquipmentItem>>,
    /// How many of the elements are answered.
    answered: usize,
    missing: Vec<MonsterDamageType>,
}

impl CombatController {
    /// Goes on with working out which elements the fight does not strike with
    /// by a rule that asks for them, of any monster: the answer when this
    /// step found it, and then the search starts over. None comes while the
    /// client cannot tell what the character owns. Nothing is said and
    /// nothing changes.
    ///
    /// A step asks about one element at most, and the crafting about one
    /// name: whether it could be made is dear to find out, and nobody waits
    /// for the answer.
    pub fn search_element_coverage(
        &self,
        cx: &mut Look<'_>,
        search: &mut CoverageSearch,
    ) -> Option<ElementCoverage> {
        if !cx.automation.equipment_available() {
            *search = CoverageSearch::default();
            return None;
        }
        search.pass.crafting_looks = Some(1);
        search.pass.looks_ran_out = false;
        let mut decision = self.decision(&mut search.pass);
        let answer = match &search.weapons {
            None => match decision.weapons_of_the_choice(cx) {
                Ok(weapons) => {
                    search.weapons = Some(weapons);
                    return None;
                }
                Err(answer) => answer,
            },
            Some(weapons) => {
                let element = ELEMENTS[search.answered];
                let strikes = decision.strikes_by_a_rule(cx, weapons, element);
                if search.pass.looks_ran_out {
                    // Asked again, knowing one name more: what was answered
                    // without it is no answer.
                    search.pass.deliverable.clear();
                    return None;
                }
                match strikes {
                    None => ElementCoverage::NoAmmunitionTable,
                    Some(strikes) => {
                        search.answered += 1;
                        if !strikes {
                            search.missing.push(element);
                        }
                        if search.answered < ELEMENTS.len() {
                            return None;
                        }
                        ElementCoverage::Missing(std::mem::take(&mut search.missing))
                    }
                }
            }
        };
        *search = CoverageSearch::default();
        Some(answer)
    }
}

impl Decision<'_> {
    /// The weapons the automatic choice may put in the main hand, or the
    /// answer when there is nothing to ask of them.
    fn weapons_of_the_choice(
        &mut self,
        cx: &mut Look<'_>,
    ) -> Result<Vec<EquipmentItem>, ElementCoverage> {
        let listed: Vec<EquipmentItem> = self
            .pass
            .equipment(cx.automation)
            .into_iter()
            .filter(|item| ladder::is_weapon(item) && main_hand_may_use(cx.settings, item))
            .collect();
        if (listed.iter()).any(|item| !is_assessed(cx.automation, item.object_id)) {
            return Err(ElementCoverage::Checking);
        }
        // The choice keeps anything that strikes over a wand.
        if !listed.is_empty() && listed.iter().all(is_caster) {
            let skills = cx.automation.skills();
            let school = resolve_magic_damage_mode(MonsterDamageType::Auto, &skills);
            if school != MonsterDamageType::Auto {
                return Err(ElementCoverage::SpellsWithoutElement);
            }
        }
        Ok(listed)
    }

    /// Whether the fight strikes with this element by a rule that asks for
    /// it; none when it takes a launcher and the table of ammunition is not
    /// there.
    fn strikes_by_a_rule(
        &mut self,
        cx: &mut Look<'_>,
        weapons: &[EquipmentItem],
        element: MonsterDamageType,
    ) -> Option<bool> {
        let rule = MonsterRuleActions {
            flags: MonsterActionFlags::ATTACK,
            damage_type: element,
            ..MonsterRuleActions::default()
        };
        // Any monster: none is slain by a slayer, or has a debuff on it.
        let monster = CombatTarget::default();
        let chosen = self
            .select_automatic_weapon(cx, weapons, &rule, &monster)
            .object_id;
        let Some(weapon) = weapons.iter().find(|item| item.object_id == chosen) else {
            return Some(false);
        };
        if launcher_type(weapon) != 0 {
            if !self.game_info.is_loaded {
                return None;
            }
            let fed = self.plan_ammunition(cx, weapons, chosen, element, &rule, &monster);
            // Prismatic ammunition does for any element.
            return Some(
                fed.kind != AmmunitionPlanKind::Unavailable
                    && (fed.element == element || fed.element == MonsterDamageType::Prismatic),
            );
        }
        if is_caster(weapon) {
            // The spell is of the element the rule asks for.
            return Some(is_trained(cx.automation, WAR_MAGIC_SKILL));
        }
        Some(own_element(weapon) == element)
    }
}
