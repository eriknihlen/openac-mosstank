//! How hard a weapon hits, for choosing between weapons the ladder treats as
//! equal. The number is compared only between weapons of one skill and one
//! launcher type ([`super::ladder`]); critical hits are not part of it.
//!
//! It must not count the character's buffs: the damage the server reports
//! for a weapon in hand includes the auras of whoever wields it, so a held
//! weapon would beat a better one in the pack. [`Numbers::of_assessment`]
//! takes the spells active on the weapon off again, and answers nothing when
//! one of them cannot be.

use ac_plugin_abi::character::ActiveEnchantment;
use ac_plugin_abi::items::EquipmentItem;
use ac_plugin_abi::world::{ItemProperties, ObjectClass};

use super::{MissileKind, missile_kind};
use crate::item_spells::ItemSpells;
use crate::spell_effects::{self, changed_key, key};

/// The slot that takes both hands.
const TWO_HANDED: u32 = 0x0200_0000;

/// The attack type (a property id).
const ATTACK_TYPE: u32 = 47;
/// The elemental damage bonus of a launcher (a property id).
const ELEMENTAL_DAMAGE_BONUS: u32 = 204;

/// The double slashes and thrusts, main hand and off hand.
const DOUBLE_STRIKE: i32 = 0x0020 | 0x0080 | 0x0800 | 0x2000;
/// The triple ones.
const TRIPLE_STRIKE: i32 = 0x0040 | 0x0100 | 0x1000 | 0x4000;

/// The spell families that change a weapon's damage or its damage modifier:
/// the Blood Drinker line, the Loather lines, the Blood Thirst cantrips, the
/// bow sights and the rare Blood Drinkers.
const WEAPON_FAMILIES: [u32; 5] = [154, 155, 323, 325, 473];
/// The same for a caster's elemental modifier: the Spirit Drinker line, the
/// Loather lines, the Spirit Thirst cantrips and the rare Spirit Drinker.
const CASTER_FAMILIES: [u32; 4] = [155, 323, 473, 695];

/// Prodigal Blood Drinker: the effect table takes 300 off for it, but the
/// spell's own description says 50, so the table cannot undo it.
const PRODIGAL_BLOOD_DRINKER: u32 = 3688;

/// How a weapon's strength is worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A melee weapon.
    Melee {
        /// It takes both hands, and then strikes twice whatever its attack
        /// type says.
        two_handed: bool,
    },
    /// A thrown weapon.
    Thrown,
    /// A bow, crossbow or atlatl.
    Launcher,
    /// A wand, staff or orb.
    Caster,
}

impl Kind {
    /// The item's kind; none for anything that is not a weapon.
    #[must_use]
    pub fn of(item: &EquipmentItem) -> Option<Self> {
        match item.object_class {
            ObjectClass::MeleeWeapon => Some(Self::Melee {
                two_handed: item.valid_locations & TWO_HANDED != 0,
            }),
            ObjectClass::MissileWeapon => match missile_kind(item) {
                MissileKind::None => None,
                MissileKind::Thrown => Some(Self::Thrown),
                MissileKind::Bow | MissileKind::Crossbow | MissileKind::Atlatl => {
                    Some(Self::Launcher)
                }
            },
            ObjectClass::WandStaffOrb => Some(Self::Caster),
            _ => None,
        }
    }
}

/// How hard a weapon hits, and the skill it does that with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strength {
    /// The number, compared only between weapons of one kind and skill.
    pub value: f64,
    /// The weapon skill, 0 for a caster. The server tells it in an
    /// assessment's weapon profile; the client's equipment list has 0.
    pub skill: u32,
}

/// What one assessment says of a weapon's strength, with the spells active
/// on it taken off and its own cantrips counted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Numbers {
    /// The most damage and the variance.
    damage: Option<(f64, f64)>,
    skill: u32,
    strikes: i32,
    launcher: Option<f64>,
    versus_monsters: Option<f64>,
}

/// Whether a class of object is a weapon with a strength.
#[must_use]
pub fn is_weapon(class: ObjectClass) -> bool {
    matches!(
        class,
        ObjectClass::MeleeWeapon | ObjectClass::MissileWeapon | ObjectClass::WandStaffOrb
    )
}

impl Numbers {
    /// Reads an assessment of a weapon.
    ///
    /// `running` is what ran on the wielder when it was taken, empty for a
    /// weapon nobody wielded. `family_of` names a spell's family. The answer
    /// is none when a spell that changed the numbers cannot be taken off
    /// them: one the effect tables do not have, or one that runs on the
    /// wielder and that the assessment does not list.
    #[must_use]
    pub fn of_assessment(
        class: ObjectClass,
        properties: &ItemProperties,
        spells: &ItemSpells,
        running: &[ActiveEnchantment],
        family_of: &mut dyn FnMut(u32) -> Option<u32>,
    ) -> Option<Self> {
        if !is_weapon(class) {
            return None;
        }
        let caster = class == ObjectClass::WandStaffOrb;
        let undone = spells.active.iter().all(|&spell| {
            match changed_key(spell) {
                Some(key) => key != strength_key(caster) || spell != PRODIGAL_BLOOD_DRINKER,
                // Not in the tables: harmless only when it is known to
                // change something else.
                None => family_of(spell).is_some_and(|family| !families(caster).contains(&family)),
            }
        });
        let listed = running.iter().all(|aura| {
            let counts = match changed_key(aura.spell_id) {
                Some(key) => key == strength_key(caster),
                None => families(caster).contains(&aura.family),
            };
            !counts || spells.active.contains(&aura.spell_id)
        });
        if !undone || !listed {
            return None;
        }

        // A caster's assessment has no weapon profile. A negative damage is
        // one the server does not tell.
        let profile = properties.weapon.as_ref().filter(|w| w.damage >= 0);
        let damage = profile.map(|w| spell_effects::buffed_int(w.damage, spells, key::MAX_DAMAGE));
        Some(Self {
            damage: damage
                .zip(profile)
                .map(|(damage, w)| (f64::from(damage), w.damage_variance)),
            skill: profile.map_or(0, |w| w.weapon_skill),
            strikes: strikes(properties.int(ATTACK_TYPE).unwrap_or(0)),
            launcher: damage
                .zip(profile)
                .zip(properties.int(ELEMENTAL_DAMAGE_BONUS))
                .map(|((damage, w), bonus)| {
                    spell_effects::missile_damage(damage, w.damage_mod, bonus)
                }),
            versus_monsters: properties
                .floats
                .iter()
                .find(|(id, _)| *id == key::ELEMENTAL_VS_MONSTERS)
                .map(|&(_, value)| {
                    spell_effects::buffed_double(value, spells, key::ELEMENTAL_VS_MONSTERS)
                }),
        })
    }

    /// The strength of a weapon of this kind; none when the assessment does
    /// not say it, or not with which skill.
    #[must_use]
    pub fn strength(&self, kind: Kind) -> Option<Strength> {
        let average = || {
            self.damage
                .map(|(most, variance)| most * (1.0 - variance / 2.0))
        };
        let value = match kind {
            Kind::Melee { two_handed: true } | Kind::Thrown => average(),
            Kind::Melee { two_handed: false } => {
                average().map(|damage| damage * f64::from(self.strikes))
            }
            Kind::Launcher => self.launcher,
            Kind::Caster => self.versus_monsters,
        }?;
        let skill = if kind == Kind::Caster { 0 } else { self.skill };
        (skill != 0 || kind == Kind::Caster).then_some(Strength { value, skill })
    }
}

/// How many times one attack of this type strikes.
fn strikes(attack_type: i32) -> i32 {
    if attack_type & TRIPLE_STRIKE != 0 {
        3
    } else if attack_type & DOUBLE_STRIKE != 0 {
        2
    } else {
        1
    }
}

/// The value the strength of a caster, or of any other weapon, rests on and
/// spells change.
fn strength_key(caster: bool) -> u32 {
    if caster {
        key::ELEMENTAL_VS_MONSTERS
    } else {
        key::MAX_DAMAGE
    }
}

fn families(caster: bool) -> &'static [u32] {
    if caster {
        &CASTER_FAMILIES
    } else {
        &WEAPON_FAMILIES
    }
}

#[cfg(test)]
mod tests {
    use ac_plugin_abi::world::WeaponProfile;

    use super::*;
    use crate::item_spells::ACTIVE_ON_ITEM;

    const MELEE: Kind = Kind::Melee { two_handed: false };
    const BLOOD_DRINKER_VI: u32 = 1616;
    const SPIRIT_DRINKER_VI: u32 = 3258;

    fn profile(damage: i32, variance: f64, damage_mod: f64) -> ItemProperties {
        ItemProperties {
            weapon: Some(WeaponProfile {
                weapon_skill: 44,
                damage,
                damage_variance: variance,
                damage_mod,
                ..WeaponProfile::default()
            }),
            ..ItemProperties::default()
        }
    }

    fn wand(modifier: f64) -> ItemProperties {
        ItemProperties {
            floats: vec![(152, modifier)],
            ..ItemProperties::default()
        }
    }

    fn running(spell_id: u32, family: u32) -> ActiveEnchantment {
        ActiveEnchantment {
            spell_id,
            family,
            ..ActiveEnchantment::default()
        }
    }

    /// The families of the spells these tests put on a weapon that the
    /// tables do not have.
    fn family(spell: u32) -> Option<u32> {
        match spell {
            49 => Some(158),   // Swift Killer I
            1621 => Some(155), // Blood Loather VI
            2452 => Some(323), // Greater Thorns
            5995 => Some(154), // Blood Drinker Other VI
            2415 => Some(325), // Eye of the Hunter
            _ => None,
        }
    }

    fn strength(
        kind: Kind,
        properties: &ItemProperties,
        appraised: &[u32],
        on_wielder: &[ActiveEnchantment],
    ) -> Option<f64> {
        let class = match kind {
            Kind::Melee { .. } => ObjectClass::MeleeWeapon,
            Kind::Thrown | Kind::Launcher => ObjectClass::MissileWeapon,
            Kind::Caster => ObjectClass::WandStaffOrb,
        };
        Numbers::of_assessment(
            class,
            properties,
            &ItemSpells::split(appraised),
            on_wielder,
            &mut family,
        )
        .and_then(|numbers| numbers.strength(kind))
        .map(|strength| strength.value)
    }

    fn close(actual: Option<f64>, expected: f64) -> bool {
        actual.is_some_and(|value| (value - expected).abs() < 1e-9)
    }

    #[test]
    fn a_melee_weapon_is_its_average_damage_times_its_strikes() {
        let mut sword = profile(60, 0.5, 1.0);
        assert!(close(strength(MELEE, &sword, &[], &[]), 45.0));
        for (attack_type, strikes) in [
            (0x0006, 1.0), // thrust, slash
            (0x0020, 2.0), // double slash
            (0x0080, 2.0), // double thrust
            (0x0800, 2.0), // the off hand's double slash
            (0x2000, 2.0), // and double thrust
            (0x0040, 3.0), // triple slash
            (0x0100, 3.0), // triple thrust
            (0x1000, 3.0), // the off hand's triple slash
            (0x4000, 3.0), // and triple thrust
            (0x00A0 | 0x0040, 3.0),
        ] {
            sword.ints = vec![(47, attack_type)];
            assert!(
                close(strength(MELEE, &sword, &[], &[]), 45.0 * strikes),
                "{attack_type:#x}"
            );
        }
    }

    #[test]
    fn a_two_handed_weapon_leaves_the_strikes_out() {
        let mut axe = profile(60, 0.5, 1.0);
        axe.ints = vec![(47, 0x0040)];
        let two_handed = Kind::Melee { two_handed: true };
        assert!(close(strength(two_handed, &axe, &[], &[]), 45.0));
    }

    #[test]
    fn a_thrown_weapon_is_its_average_damage() {
        let mut dart = profile(40, 0.5, 1.6);
        dart.ints = vec![(47, 0x0020)];
        assert!(close(strength(Kind::Thrown, &dart, &[], &[]), 30.0));
    }

    /// The number the item line prints for a bow: 10 + 130 / 3 + 12.
    #[test]
    fn a_launcher_is_the_item_lines_missile_value() {
        let mut bow = profile(10, 0.0, 2.3);
        assert_eq!(strength(Kind::Launcher, &bow, &[], &[]), None);
        bow.ints = vec![(204, 12)];
        assert!(close(
            strength(Kind::Launcher, &bow, &[], &[]),
            22.0 + 130.0 / 3.0
        ));
    }

    #[test]
    fn a_caster_is_its_modifier_against_monsters() {
        assert!(close(strength(Kind::Caster, &wand(1.12), &[], &[]), 1.12));
        assert_eq!(
            strength(Kind::Caster, &ItemProperties::default(), &[], &[]),
            None
        );
    }

    #[test]
    fn a_weapon_without_a_profile_has_no_strength() {
        assert_eq!(strength(MELEE, &ItemProperties::default(), &[], &[]), None);
        // A damage the server keeps to itself is not a small one.
        assert_eq!(strength(MELEE, &profile(-1, 0.0, 1.0), &[], &[]), None);
    }

    #[test]
    fn the_skill_is_the_assessments() {
        let read = |class, properties: &ItemProperties| {
            Numbers::of_assessment(class, properties, &ItemSpells::default(), &[], &mut family)
                .unwrap()
        };
        let mut sword = profile(60, 0.0, 1.0);
        let strength = read(ObjectClass::MeleeWeapon, &sword).strength(MELEE);
        assert_eq!(strength.map(|s| s.skill), Some(44));
        // One the server does not tell cannot be compared with any other.
        sword.weapon.as_mut().unwrap().weapon_skill = 0;
        assert_eq!(read(ObjectClass::MeleeWeapon, &sword).strength(MELEE), None);
        // A caster has none to tell.
        let strength = read(ObjectClass::WandStaffOrb, &wand(1.12)).strength(Kind::Caster);
        assert_eq!(strength.map(|s| s.skill), Some(0));
    }

    #[test]
    fn a_weapons_own_cantrips_count_whether_or_not_it_is_worn() {
        // Epic Blood Thirst: 7, on the numbers only while it is worn.
        let pack = strength(MELEE, &profile(50, 0.0, 1.0), &[4661], &[]);
        let worn = strength(
            MELEE,
            &profile(57, 0.0, 1.0),
            &[4661, ACTIVE_ON_ITEM | 4661],
            &[],
        );
        assert!(close(pack, 57.0));
        assert!(close(worn, 57.0));
    }

    #[test]
    fn an_aura_the_assessment_lists_is_taken_off() {
        assert!(close(
            strength(
                MELEE,
                &profile(70, 0.0, 1.0),
                &[ACTIVE_ON_ITEM | BLOOD_DRINKER_VI],
                &[running(BLOOD_DRINKER_VI, 154)],
            ),
            50.0
        ));
        assert!(close(
            strength(
                Kind::Caster,
                &wand(1.16),
                &[ACTIVE_ON_ITEM | SPIRIT_DRINKER_VI],
                &[running(SPIRIT_DRINKER_VI, 695)],
            ),
            1.10
        ));
    }

    #[test]
    fn an_aura_the_assessment_does_not_list_leaves_it_unknown() {
        let sword = profile(70, 0.0, 1.0);
        let blood_drinker = [running(BLOOD_DRINKER_VI, 154)];
        assert_eq!(strength(MELEE, &sword, &[], &blood_drinker), None);
        let spirit_drinker = [running(SPIRIT_DRINKER_VI, 695)];
        assert_eq!(
            strength(Kind::Caster, &wand(1.16), &[], &spirit_drinker),
            None
        );
        // Neither is the other's business: a bot runs both.
        assert!(close(strength(MELEE, &sword, &[], &spirit_drinker), 70.0));
        assert!(close(
            strength(Kind::Caster, &wand(1.16), &[], &blood_drinker),
            1.16
        ));
        // Nor is a buff that has nothing to do with weapons.
        assert!(close(strength(MELEE, &sword, &[], &[running(2, 1)]), 70.0));
    }

    #[test]
    fn a_damage_spell_the_tables_lack_leaves_it_unknown() {
        let sword = profile(70, 0.0, 1.0);
        for spell in [
            5995, // listed, and running on the wielder
            1621, // a monster's, on the weapon itself
            2452, // the weapon's own
            2415, // a bow's modifier
            9999, // one nobody can name
        ] {
            assert_eq!(
                strength(MELEE, &sword, &[ACTIVE_ON_ITEM | spell], &[]),
                None,
                "{spell}"
            );
        }
        // A faster swing is no part of the number.
        assert!(close(
            strength(MELEE, &sword, &[ACTIVE_ON_ITEM | 49], &[]),
            70.0
        ));
    }

    /// The table takes 300 off for it and the spell gives 50.
    #[test]
    fn the_spell_the_table_has_wrong_leaves_it_unknown() {
        assert_eq!(
            strength(
                MELEE,
                &profile(100, 0.0, 1.0),
                &[ACTIVE_ON_ITEM | 3688],
                &[running(3688, 473)],
            ),
            None
        );
    }
}
