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

/// The Blood Drinker and Spirit Drinker lines. As a weapon's own spell they add
/// nothing that counts: the character's own aura of the line stands in for it.
/// The effect tables say the same of the levels they have (VI and up).
const BLOOD_DRINKER_LINE: u32 = 154;
/// See [`BLOOD_DRINKER_LINE`].
const SPIRIT_DRINKER_LINE: u32 = 695;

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
pub struct Numbers(Read);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Read {
    /// A melee or missile weapon's.
    Weapon {
        skill: u32,
        /// The average damage of one strike.
        average: f64,
        strikes: i32,
        /// The missile value, for a launcher.
        missile: f64,
    },
    /// A caster's modifier against monsters.
    Caster(f64),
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
    /// Reads a successful assessment of a weapon.
    ///
    /// `running` is what ran on the wielder when it was taken, empty for a
    /// weapon nobody wielded. `family_of` names a spell's family. The answer
    /// is none when the assessment does not tell the weapon's damage or the
    /// skill it takes, and when a spell makes the numbers something other
    /// than the weapon's own: one of its spells, active or its own, that
    /// changes them and that the effect tables do not have, or one that runs
    /// on the wielder and that the assessment does not list.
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
        let counted = strength_key(caster);
        // A spell the tables do not have is harmless only when it is known
        // to change something else.
        let harmless =
            |family: Option<u32>| family.is_some_and(|family| !families(caster).contains(&family));
        let undone = spells.active.iter().all(|&spell| match changed_key(spell) {
            Some(key) => key != counted || spell != PRODIGAL_BLOOD_DRINKER,
            None => harmless(family_of(spell)),
        });
        let line = if caster {
            SPIRIT_DRINKER_LINE
        } else {
            BLOOD_DRINKER_LINE
        };
        let own_known = spells.own.iter().all(|&spell| {
            changed_key(spell).is_some() || {
                let family = family_of(spell);
                family == Some(line) || harmless(family)
            }
        });
        let listed = running.iter().all(|aura| {
            let counts = match changed_key(aura.spell_id) {
                Some(key) => key == counted,
                None => families(caster).contains(&aura.family),
            };
            !counts || spells.active.contains(&aura.spell_id)
        });
        if !undone || !own_known || !listed {
            return None;
        }
        if caster {
            Some(Self(Read::Caster(modifier(properties, spells))))
        } else {
            weapon(properties, spells).map(Self)
        }
    }

    /// The strength of a weapon of this kind; none for a kind the assessed
    /// weapon is not.
    #[must_use]
    pub fn strength(&self, kind: Kind) -> Option<Strength> {
        match (self.0, kind) {
            (Read::Caster(value), Kind::Caster) => Some(Strength { value, skill: 0 }),
            (
                Read::Weapon {
                    skill,
                    average,
                    strikes,
                    missile,
                },
                Kind::Melee { .. } | Kind::Thrown | Kind::Launcher,
            ) => Some(Strength {
                value: match kind {
                    Kind::Melee { two_handed: false } => average * f64::from(strikes),
                    Kind::Launcher => missile,
                    _ => average,
                },
                skill,
            }),
            _ => None,
        }
    }
}

/// A caster's modifier against monsters. The server takes 1 for a caster
/// without the property, and then has nothing to report an aura through.
fn modifier(properties: &ItemProperties, spells: &ItemSpells) -> f64 {
    let property = properties
        .floats
        .iter()
        .find(|(id, _)| *id == key::ELEMENTAL_VS_MONSTERS);
    match property {
        Some(&(_, value)) => {
            spell_effects::buffed_double(value, spells, key::ELEMENTAL_VS_MONSTERS)
        }
        None => {
            let own = ItemSpells {
                own: spells.own.clone(),
                active: Vec::new(),
            };
            spell_effects::buffed_double(1.0, &own, key::ELEMENTAL_VS_MONSTERS)
        }
    }
}

/// A melee or missile weapon's numbers; none when the assessment has no
/// weapon profile, keeps the damage to itself (a negative one) or names no
/// skill. A launcher without an elemental bonus has a bonus of nothing.
fn weapon(properties: &ItemProperties, spells: &ItemSpells) -> Option<Read> {
    let profile = properties
        .weapon
        .as_ref()
        .filter(|w| w.damage >= 0 && w.weapon_skill != 0)?;
    let damage = spell_effects::buffed_int(profile.damage, spells, key::MAX_DAMAGE);
    let bonus = properties.int(ELEMENTAL_DAMAGE_BONUS).unwrap_or(0);
    Some(Read::Weapon {
        skill: profile.weapon_skill,
        average: f64::from(damage) * (1.0 - profile.damage_variance / 2.0),
        strikes: strikes(properties.int(ATTACK_TYPE).unwrap_or(0)),
        missile: spell_effects::missile_damage(damage, profile.damage_mod, bonus),
    })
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
            35 => Some(154),   // Blood Drinker I
            5995 => Some(154), // Blood Drinker Other VI
            2415 => Some(325), // Eye of the Hunter
            2486 => Some(323), // Blood Thirst
            3252 => Some(323), // Spirit Thirst
            3253 => Some(695), // Spirit Drinker I
            2576 => Some(261), // Major Strength
            81 => Some(121),   // Flame Bolt II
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
        bow.ints = vec![(204, 12)];
        assert!(close(
            strength(Kind::Launcher, &bow, &[], &[]),
            22.0 + 130.0 / 3.0
        ));
    }

    /// The item line has no number for such a bow; the server adds nothing
    /// for it, so its strength is the rest.
    #[test]
    fn a_launcher_without_an_elemental_bonus_has_a_bonus_of_nothing() {
        let bow = profile(10, 0.0, 2.3);
        assert!(close(
            strength(Kind::Launcher, &bow, &[], &[]),
            10.0 + 130.0 / 3.0
        ));
        // Without a profile there is nothing to add to.
        assert_eq!(
            strength(Kind::Launcher, &ItemProperties::default(), &[], &[]),
            None
        );
    }

    #[test]
    fn a_caster_is_its_modifier_against_monsters() {
        assert!(close(strength(Kind::Caster, &wand(1.12), &[], &[]), 1.12));
    }

    /// The server multiplies by 1 for a caster without the property, adds
    /// the spells to that, and reports no aura through it.
    #[test]
    fn a_caster_without_a_modifier_has_one_of_1() {
        let plain = ItemProperties::default();
        assert!(close(strength(Kind::Caster, &plain, &[], &[]), 1.0));
        // Major Spirit Thirst, its own.
        assert!(close(strength(Kind::Caster, &plain, &[3250], &[]), 1.03));
        // Nothing was added to a property that is not there.
        assert!(close(
            strength(
                Kind::Caster,
                &plain,
                &[ACTIVE_ON_ITEM | SPIRIT_DRINKER_VI],
                &[running(SPIRIT_DRINKER_VI, 695)],
            ),
            1.0
        ));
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
        };
        let skill = |numbers: Option<Numbers>, kind| {
            numbers
                .and_then(|numbers| numbers.strength(kind))
                .map(|strength| strength.skill)
        };
        let mut sword = profile(60, 0.0, 1.0);
        assert_eq!(
            skill(read(ObjectClass::MeleeWeapon, &sword), MELEE),
            Some(44)
        );
        // A caster has none to tell.
        assert_eq!(
            skill(read(ObjectClass::WandStaffOrb, &wand(1.12)), Kind::Caster),
            Some(0)
        );
        // One the server does not tell cannot be compared with any other:
        // the answer is no answer, not half of one.
        sword.weapon.as_mut().unwrap().weapon_skill = 0;
        assert_eq!(read(ObjectClass::MeleeWeapon, &sword), None);
        assert_eq!(read(ObjectClass::MissileWeapon, &wand(1.12)), None);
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

    /// Blood Thirst gives 2 and the tables do not know it, so the weapon in
    /// the pack would read 2 too low.
    #[test]
    fn an_own_damage_spell_the_tables_lack_leaves_it_unknown() {
        let sword = profile(70, 0.0, 1.0);
        for spell in [2486, 2452, 9999] {
            assert_eq!(strength(MELEE, &sword, &[spell], &[]), None, "{spell}");
        }
        assert_eq!(strength(Kind::Caster, &wand(1.1), &[3252], &[]), None);
    }

    #[test]
    fn a_weapons_ordinary_spells_leave_it_known() {
        // Blood Drinker VI, Heart Seeker VI, Defender VI, Swift Killer I, a
        // strength cantrip and the Flame Bolt it casts on strike.
        let spells = [1616, 1592, 1605, 49, 2576, 81];
        assert!(close(
            strength(MELEE, &profile(70, 0.0, 1.0), &spells, &[]),
            70.0
        ));
        // Spirit Drinker VI, Hermetic Link VI and the others.
        let spells = [3258, 1480, 1605, 2576, 81];
        assert!(close(strength(Kind::Caster, &wand(1.1), &spells, &[]), 1.1));
        // A spell of the other kind's line is not the weapon's business.
        assert!(close(
            strength(MELEE, &profile(70, 0.0, 1.0), &[3253], &[]),
            70.0
        ));
    }

    /// The character's own aura stands in for it, as for level VI and up,
    /// which the tables give no bonus either.
    #[test]
    fn an_own_low_level_blood_or_spirit_drinker_adds_nothing() {
        let sword = profile(70, 0.0, 1.0);
        assert!(close(strength(MELEE, &sword, &[35], &[]), 70.0));
        assert!(close(strength(Kind::Caster, &wand(1.1), &[3253], &[]), 1.1));
        // Active on the weapon it is in the numbers, and cannot be taken off.
        assert_eq!(strength(MELEE, &sword, &[ACTIVE_ON_ITEM | 35], &[]), None);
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
