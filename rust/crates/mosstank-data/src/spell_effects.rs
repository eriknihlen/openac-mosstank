//! What a spell does to a weapon's or armour's appraised values: the spell
//! effect tables of Mag-Tools (`Shared/Constants/Dictionaries.cs`, 43ee2ec),
//! and a value with the spells active on the item taken off and the item's
//! own cantrips counted, as Mag-Tools' `MyWorldObject` works it out
//! (`Shared/MyWorldObject.cs`, its quirks kept).

use crate::item_spells::ItemSpells;

/// The values the tables change, by Decal's key numbers: the game property
/// ids, except for the weapon profile's values (`0x0A0000xx`,
/// `0x0D0000xx`).
pub mod key {
    /// ArmorLevel.
    pub const ARMOR_LEVEL: u32 = 28;
    /// The weapon profile's maximum damage.
    pub const MAX_DAMAGE: u32 = 218_103_842;
    /// ElementalDamageVersusMonsters (ElementalDamageMod).
    pub const ELEMENTAL_VS_MONSTERS: u32 = 152;
    /// The weapon profile's offense modifier.
    pub const ATTACK_BONUS: u32 = 167_772_172;
    /// MeleeDefenseBonus (WeaponDefense).
    pub const MELEE_DEFENSE_BONUS: u32 = 29;
    /// ManaCBonus (ManaConversionMod).
    pub const MANA_C_BONUS: u32 = 144;
}

/// One spell's effect on a key: what it adds when it is on the item
/// (`Bonus`) and what it added when active on the item (`Change`).
#[derive(Debug, Clone, Copy)]
pub struct SpellEffect<T> {
    /// The spell.
    pub spell: u32,
    /// The Decal key it changes.
    pub key: u32,
    /// `Change`.
    pub change: T,
    /// `Bonus` (0 when the source gives none).
    pub bonus: T,
}

const fn int_effect(spell: u32, key: u32, change: i32, bonus: i32) -> SpellEffect<i32> {
    SpellEffect {
        spell,
        key,
        change,
        bonus,
    }
}

const fn double_effect(spell: u32, key: u32, change: f64, bonus: f64) -> SpellEffect<f64> {
    SpellEffect {
        spell,
        key,
        change,
        bonus,
    }
}

/// `LongValueKeySpellEffects`, `Dictionaries.cs:345-371` (16 entries).
pub const LONG_SPELL_EFFECTS: [SpellEffect<i32>; 16] = [
    int_effect(1616, key::MAX_DAMAGE, 20, 0), // Blood Drinker VI
    int_effect(2096, key::MAX_DAMAGE, 22, 0), // Infected Caress
    int_effect(5183, key::MAX_DAMAGE, 24, 0), // Incantation of Blood Drinker Post Feb-2013
    int_effect(4395, key::MAX_DAMAGE, 24, 0), // Incantation of Blood Drinker Post Feb-2013
    int_effect(2598, key::MAX_DAMAGE, 2, 2),  // Minor Blood Thirst
    int_effect(2586, key::MAX_DAMAGE, 4, 4),  // Major Blood Thirst
    int_effect(4661, key::MAX_DAMAGE, 7, 7),  // Epic Blood Thirst
    int_effect(6089, key::MAX_DAMAGE, 10, 10), // Legendary Blood Thirst
    int_effect(3688, key::MAX_DAMAGE, 300, 0), // Prodigal Blood Drinker
    int_effect(1486, key::ARMOR_LEVEL, 200, 0), // Impenetrability VI
    int_effect(2108, key::ARMOR_LEVEL, 220, 0), // Brogard's Defiance
    int_effect(4407, key::ARMOR_LEVEL, 240, 0), // Incantation of Impenetrability
    int_effect(2604, key::ARMOR_LEVEL, 20, 20), // Minor Impenetrability
    int_effect(2592, key::ARMOR_LEVEL, 40, 40), // Major Impenetrability
    int_effect(4667, key::ARMOR_LEVEL, 60, 60), // Epic Impenetrability
    int_effect(6095, key::ARMOR_LEVEL, 80, 80), // Legendary Impenetrability
];

const VS_MONSTERS: u32 = key::ELEMENTAL_VS_MONSTERS;
const ATTACK: u32 = key::ATTACK_BONUS;
const MELEE_D: u32 = key::MELEE_DEFENSE_BONUS;
const MANA_C: u32 = key::MANA_C_BONUS;

/// `DoubleValueKeySpellEffects`, `Dictionaries.cs:379-434` (34 entries).
pub const DOUBLE_SPELL_EFFECTS: [SpellEffect<f64>; 34] = [
    double_effect(3258, VS_MONSTERS, 0.06, 0.0), // Spirit Drinker VI
    double_effect(3259, VS_MONSTERS, 0.07, 0.0), // Infected Spirit Caress
    double_effect(5182, VS_MONSTERS, 0.08, 0.0), // Incantation of Spirit Drinker Post Feb-2013
    double_effect(4414, VS_MONSTERS, 0.08, 0.0), // Incantation of Spirit Drinker Post Feb-2013
    double_effect(3251, VS_MONSTERS, 0.01, 0.01), // Minor Spirit Thirst
    double_effect(3250, VS_MONSTERS, 0.03, 0.03), // Major Spirit Thirst
    double_effect(4670, VS_MONSTERS, 0.05, 0.05), // Epic Spirit Thirst
    double_effect(6098, VS_MONSTERS, 0.07, 0.07), // Legendary Spirit Thirst
    double_effect(3735, VS_MONSTERS, 0.15, 0.0), // Prodigal Spirit Drinker
    double_effect(1592, ATTACK, 0.15, 0.0),      // Heart Seeker VI
    double_effect(2106, ATTACK, 0.17, 0.0),      // Elysa's Sight
    double_effect(4405, ATTACK, 0.20, 0.0),      // Incantation of Heart Seeker
    double_effect(2603, ATTACK, 0.03, 0.03),     // Minor Heart Thirst
    double_effect(2591, ATTACK, 0.05, 0.05),     // Major Heart Thirst
    double_effect(4666, ATTACK, 0.07, 0.07),     // Epic Heart Thirst
    double_effect(6094, ATTACK, 0.09, 0.09),     // Legendary Heart Thirst
    double_effect(1605, MELEE_D, 0.15, 0.0),     // Defender VI
    double_effect(2101, MELEE_D, 0.17, 0.0),     // Cragstone's Will
    double_effect(4400, MELEE_D, 0.20, 0.0),     // Incantation of Defender Post Feb-2013
    double_effect(2600, MELEE_D, 0.03, 0.03),    // Minor Defender
    double_effect(3985, MELEE_D, 0.04, 0.04),    // Mukkir Sense
    double_effect(2588, MELEE_D, 0.05, 0.05),    // Major Defender
    double_effect(4663, MELEE_D, 0.07, 0.07),    // Epic Defender
    double_effect(6091, MELEE_D, 0.09, 0.09),    // Legendary Defender
    double_effect(3699, MELEE_D, 0.25, 0.0),     // Prodigal Defender
    double_effect(1480, MANA_C, 1.60, 0.0),      // Hermetic Link VI
    double_effect(2117, MANA_C, 1.70, 0.0),      // Mystic's Blessing
    double_effect(4418, MANA_C, 1.80, 0.0),      // Incantation of Hermetic Link
    double_effect(3201, MANA_C, 1.05, 1.05),     // Feeble Hermetic Link
    double_effect(3199, MANA_C, 1.10, 1.10),     // Minor Hermetic Link
    double_effect(3202, MANA_C, 1.15, 1.15),     // Moderate Hermetic Link
    double_effect(3200, MANA_C, 1.20, 1.20),     // Major Hermetic Link
    double_effect(6086, MANA_C, 1.25, 1.25),     // Epic Hermetic Link
    double_effect(6087, MANA_C, 1.30, 1.30),     // Legendary Hermetic Link
];

/// .NET's `Double.Epsilon`: the smallest positive double (so `|x| <
/// Double.Epsilon` holds only for zero).
const DOUBLE_EPSILON: f64 = f64::from_bits(1);

/// The table's effect of `spell` when it changes `key`.
fn effect<T: Copy>(table: &[SpellEffect<T>], spell: u32, key: u32) -> Option<SpellEffect<T>> {
    table
        .iter()
        .find(|e| e.spell == spell)
        .filter(|e| e.key == key)
        .copied()
}

/// The value the tables say a spell changes; none for a spell they do not
/// have.
#[must_use]
pub fn changed_key(spell: u32) -> Option<u32> {
    let long = LONG_SPELL_EFFECTS.iter().map(|e| (e.spell, e.key));
    let double = DOUBLE_SPELL_EFFECTS.iter().map(|e| (e.spell, e.key));
    long.chain(double)
        .find(|&(id, _)| id == spell)
        .map(|(_, key)| key)
}

/// `GetBuffedIntValueKey`: the value of `key` with the active spells taken
/// off and the item's own counted.
#[must_use]
pub fn buffed_int(mut value: i32, lists: &ItemSpells, key: u32) -> i32 {
    for &spell in &lists.active {
        if let Some(e) = effect(&LONG_SPELL_EFFECTS, spell, key) {
            value = value.wrapping_sub(e.change);
        }
    }
    for &spell in &lists.own {
        if let Some(e) = effect(&LONG_SPELL_EFFECTS, spell, key) {
            value = value.wrapping_add(e.bonus);
        }
    }
    value
}

/// `GetBuffedDoubleValueKey`: the same for a double.
#[must_use]
pub fn buffed_double(mut value: f64, lists: &ItemSpells, key: u32) -> f64 {
    for &spell in &lists.active {
        if let Some(e) = effect(&DOUBLE_SPELL_EFFECTS, spell, key) {
            if (e.change - 1.0).abs() < DOUBLE_EPSILON {
                value /= e.change;
            } else {
                value -= e.change;
            }
        }
    }
    for &spell in &lists.own {
        if let Some(e) = effect(&DOUBLE_SPELL_EFFECTS, spell, key)
            && (e.bonus - 0.0).abs() > DOUBLE_EPSILON
        {
            if (e.change - 1.0).abs() < DOUBLE_EPSILON {
                value *= e.bonus;
            } else {
                value += e.bonus;
            }
        }
    }
    value
}

/// The number of `CalcedBuffedMissileDamage`: a launcher's damage, its
/// damage modifier at a third of a point the percent, and its elemental
/// bonus, each already buffed.
#[must_use]
pub fn missile_damage(damage: i32, damage_mod: f64, elemental_bonus: i32) -> f64 {
    f64::from(damage) + ((damage_mod - 1.0) * 100.0) / 3.0 + f64::from(elemental_bonus)
}
