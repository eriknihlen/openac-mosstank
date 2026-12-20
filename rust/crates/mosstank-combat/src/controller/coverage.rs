//! Which elements the weapons on the Items page leave out
//! ([`CombatController::search_element_coverage`]): the automatic choice's own
//! tests, asked of every weapon instead of for one monster.

use std::collections::VecDeque;

use ac_plugin_abi::items::EquipmentItem;
use mosstank_automation::surface::is_assessed;
use mosstank_data::attack_spells::resolve_magic_damage_mode;
use mosstank_data::damage::MonsterDamageType;
use mosstank_data::weapon::{is_caster, ladder, launcher_type};

use super::decision::{Decision, Look, PassMemory};
use super::equip::{main_hand_may_use, own_element};
use super::{CombatController, VOID_MAGIC_SKILL, WAR_MAGIC_SKILL, is_trained};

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

/// What the weapons the automatic choice may use can strike with.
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
    /// The elements nothing covers, none when nothing is missing.
    Missing(Vec<MonsterDamageType>),
}

impl ElementCoverage {
    /// How many elements there are to cover.
    pub const ELEMENTS: usize = ELEMENTS.len();
}

/// An element, and a launcher of each type that might shoot it.
type Question = (MonsterDamageType, Vec<EquipmentItem>);

/// An answer being worked out
/// ([`CombatController::search_element_coverage`]).
#[derive(Default)]
#[allow(missing_debug_implementations)]
pub struct CoverageSearch {
    pass: PassMemory,
    /// What is still to be asked, none before the weapons were looked at.
    questions: Option<VecDeque<Question>>,
    missing: Vec<MonsterDamageType>,
}

impl CombatController {
    /// Goes on with working out which elements none of the listed weapons
    /// can put on a monster, as the automatic choice would use them: the
    /// answer when this step found it, and then the search starts over. None
    /// comes while the client cannot tell what the character owns. Nothing
    /// is said and nothing changes.
    ///
    /// A step asks about one kind of ammunition at most, and the crafting
    /// about one name: whether it could be made is dear to find out, and
    /// nobody waits for the answer.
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
        let answer = self.decision(&mut search.pass).step_coverage(
            cx,
            &mut search.questions,
            &mut search.missing,
        );
        if answer.is_some() {
            *search = CoverageSearch::default();
        }
        answer
    }
}

impl Decision<'_> {
    fn step_coverage(
        &mut self,
        cx: &mut Look<'_>,
        questions: &mut Option<VecDeque<Question>>,
        missing: &mut Vec<MonsterDamageType>,
    ) -> Option<ElementCoverage> {
        let Some(questions) = questions else {
            return match self.coverage_questions(cx) {
                Ok(asked) => {
                    *questions = Some(asked);
                    None
                }
                Err(answer) => Some(answer),
            };
        };
        while let Some((element, launchers)) = questions.front_mut() {
            let element = *element;
            if let Some(launcher) = launchers.last() {
                let covers = self.can_weapon_deliver_core(cx, launcher, element);
                // Else asked again, knowing one name more.
                if !self.pass.looks_ran_out {
                    if covers {
                        questions.pop_front();
                    } else {
                        launchers.pop();
                    }
                }
                return None;
            }
            missing.push(element);
            questions.pop_front();
        }
        Some(ElementCoverage::Missing(std::mem::take(missing)))
    }

    /// The elements no weapon certainly covers, or the answer when there is
    /// nothing to ask.
    fn coverage_questions(
        &mut self,
        cx: &mut Look<'_>,
    ) -> Result<VecDeque<Question>, ElementCoverage> {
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
        let (casters, strikers): (Vec<_>, Vec<_>) = listed.iter().partition(|item| is_caster(item));
        let weapons: Vec<&EquipmentItem> = if strikers.is_empty() {
            let skills = cx.automation.skills();
            let school = resolve_magic_damage_mode(MonsterDamageType::Auto, &skills);
            if school != MonsterDamageType::Auto && !casters.is_empty() {
                return Err(ElementCoverage::SpellsWithoutElement);
            }
            let war = is_trained(cx.automation, WAR_MAGIC_SKILL);
            let void = is_trained(cx.automation, VOID_MAGIC_SKILL);
            casters
                .into_iter()
                .filter(|wand| ladder::can_cast_with(wand, war, void))
                .collect()
        } else {
            strikers
        };
        let questions: VecDeque<Question> = ELEMENTS
            .into_iter()
            .filter_map(|element| Some((element, launchers_to_ask(&weapons, element)?)))
            .collect();
        let shoots = weapons.iter().any(|item| launcher_type(item) != 0);
        if !questions.is_empty() && shoots && !self.game_info.is_loaded {
            return Err(ElementCoverage::NoAmmunitionTable);
        }
        Ok(questions)
    }
}

/// None when one of the weapons certainly has the element, else a launcher
/// of each type that takes whatever its ammunition has, or has the element
/// itself: those of one type shoot the same.
fn launchers_to_ask(
    weapons: &[&EquipmentItem],
    element: MonsterDamageType,
) -> Option<Vec<EquipmentItem>> {
    let mut launchers: Vec<EquipmentItem> = Vec::new();
    for item in weapons {
        let launcher = launcher_type(item);
        let strikes = match own_element(item) {
            // The spell is of the element the monster asks for.
            MonsterDamageType::None => launcher != 0 || is_caster(item),
            own => own == element,
        };
        if !strikes || (launchers.iter()).any(|other| launcher_type(other) == launcher) {
            continue;
        }
        if launcher == 0 {
            return None;
        }
        launchers.push((*item).clone());
    }
    Some(launchers)
}
