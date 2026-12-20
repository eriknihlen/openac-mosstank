//! Which elements the weapons on the Items page leave out
//! ([`CombatController::element_coverage`]): the automatic choice's own
//! tests, asked of every weapon instead of for one monster.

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

impl CombatController {
    /// The elements none of the listed weapons can put on a monster, as the
    /// automatic choice would use them; none while the client cannot tell
    /// what the character owns. Nothing is said and nothing changes.
    #[must_use]
    pub fn element_coverage(&self, cx: &mut Look<'_>) -> Option<ElementCoverage> {
        if !cx.automation.equipment_available() {
            return None;
        }
        Some(self.decision(&mut PassMemory::default()).coverage(cx))
    }
}

impl Decision<'_> {
    fn coverage(&mut self, cx: &mut Look<'_>) -> ElementCoverage {
        let listed: Vec<EquipmentItem> = self
            .pass
            .equipment(cx.automation)
            .into_iter()
            .filter(|item| ladder::is_weapon(item) && main_hand_may_use(cx.settings, item))
            .collect();
        if (listed.iter()).any(|item| !is_assessed(cx.automation, item.object_id)) {
            return ElementCoverage::Checking;
        }
        // The choice keeps anything that strikes over a wand.
        let (casters, strikers): (Vec<_>, Vec<_>) = listed.iter().partition(|item| is_caster(item));
        let weapons: Vec<&EquipmentItem> = if strikers.is_empty() {
            let skills = cx.automation.skills();
            let school = resolve_magic_damage_mode(MonsterDamageType::Auto, &skills);
            if school != MonsterDamageType::Auto && !casters.is_empty() {
                return ElementCoverage::SpellsWithoutElement;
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
        let missing: Vec<MonsterDamageType> = ELEMENTS
            .into_iter()
            .filter(|element| !self.any_covers(cx, &weapons, *element))
            .collect();
        let shoots = weapons.iter().any(|item| launcher_type(item) != 0);
        if !missing.is_empty() && shoots && !self.game_info.is_loaded {
            return ElementCoverage::NoAmmunitionTable;
        }
        ElementCoverage::Missing(missing)
    }

    /// Whether one of the weapons has the element, or takes whatever its
    /// ammunition or the spell has.
    fn any_covers(
        &mut self,
        cx: &mut Look<'_>,
        weapons: &[&EquipmentItem],
        element: MonsterDamageType,
    ) -> bool {
        // Launchers of one type shoot the same ammunition: asked once.
        let mut asked: Vec<i32> = Vec::new();
        weapons.iter().any(|item| {
            let launcher = launcher_type(item);
            let strikes = match own_element(item) {
                MonsterDamageType::None => launcher != 0 || is_caster(item),
                own => own == element,
            };
            if !strikes || asked.contains(&launcher) {
                return false;
            }
            asked.push(launcher);
            self.can_weapon_deliver_core(cx, item, element)
        })
    }
}
