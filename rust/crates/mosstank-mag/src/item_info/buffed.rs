//! The buffed block (`ItemInfo.cs:116-143`): a weapon's or caster's values
//! with its own spells counted and the spells active on it taken off, as
//! Mag-Tools' `MyWorldObject` works them out (`Shared/MyWorldObject.cs`,
//! its quirks kept), with the spell effect tables of
//! `Shared/Constants/Dictionaries.cs` (43ee2ec), which are in
//! [`mosstank_data::spell_effects`].

use ac_plugin_abi::world::ObjectClass;

use std::fmt::Write as _;

use super::{Values, key, put};
use mosstank_data::item_spells::ItemSpells;
use mosstank_data::spell_effects;

use crate::fmt;

/// `GetBuffedIntValueKey(key, default)`.
fn buffed_int(v: &Values<'_>, lists: &ItemSpells, key: u32, default: i32) -> i32 {
    v.long_opt(key).map_or(default, |value| {
        spell_effects::buffed_int(value, lists, key)
    })
}

/// `GetBuffedDoubleValueKey(key, default)`.
fn buffed_double(v: &Values<'_>, lists: &ItemSpells, key: u32, default: f64) -> f64 {
    v.double_opt(key).map_or(default, |value| {
        spell_effects::buffed_double(value, lists, key)
    })
}

/// `CalculateDamageOverTime(maxDamage, variance)`, a critical chance of
/// .1 and a multiplier of 2.
fn damage_over_time(max_damage: i32, variance: f64) -> f64 {
    let crit_chance = 0.1;
    let crit_multiplier = 2.0;
    f64::from(max_damage)
        * ((1.0 - crit_chance) * (2.0 - variance) / 2.0 + (crit_chance * crit_multiplier))
}

/// `CalcedBuffedTinkedDoT`: the damage over time once the tinks left are
/// spent best (each an iron or a granite), -1 without a weapon profile.
fn calced_buffed_tinked_dot(v: &Values<'_>, lists: &ItemSpells) -> f64 {
    let (Some(mut variance), true) = (v.double_opt(key::VARIANCE), v.has_long(key::MAX_DAMAGE))
    else {
        return -1.0;
    };
    let mut max_damage = buffed_int(v, lists, key::MAX_DAMAGE, 0);
    let tinks = v.long_opt(key::TINKS).unwrap_or(-1);
    let mut left = (10 - tinks.max(0)).max(0);
    // Factor in an imbue tink.
    if v.long_opt(key::IMBUED).unwrap_or(0) == 0 {
        left -= 1;
    }
    // An item not loot generated cannot be tinked.
    if v.long_opt(key::MATERIAL).unwrap_or(0) == 0 {
        left = 0;
    }
    for _ in 1..=left {
        let iron = damage_over_time(max_damage.wrapping_add(24).wrapping_add(1), variance);
        let granite = damage_over_time(max_damage.wrapping_add(24), variance * 0.8);
        if iron >= granite {
            max_damage = max_damage.wrapping_add(1);
        } else {
            variance *= 0.8;
        }
    }
    damage_over_time(max_damage.wrapping_add(24), variance)
}

/// `CalcedBuffedMissileDamage`: -1 without the damage, its modifier or the
/// elemental bonus.
fn calced_buffed_missile_damage(v: &Values<'_>, lists: &ItemSpells) -> f64 {
    if !v.has_long(key::MAX_DAMAGE)
        || v.double_opt(key::DAMAGE_BONUS).is_none()
        || !v.has_long(key::ELEMENTAL_DMG_BONUS)
    {
        return -1.0;
    }
    spell_effects::missile_damage(
        buffed_int(v, lists, key::MAX_DAMAGE, 0),
        buffed_double(v, lists, key::DAMAGE_BONUS, 0.0),
        buffed_int(v, lists, key::ELEMENTAL_DMG_BONUS, 0),
    )
}

/// Append the block: `", (" + damage + " " + attack/defence/mana + ")"`.
pub(crate) fn append(sb: &mut String, v: &Values<'_>, lists: &ItemSpells, class: ObjectClass) {
    sb.push_str(", (");

    // (Damage)
    match class {
        ObjectClass::MeleeWeapon => {
            sb.push_str(&fmt::n1(calced_buffed_tinked_dot(v, lists)));
            put!(sb, "/{}", buffed_int(v, lists, key::MAX_DAMAGE, 0));
        }
        ObjectClass::MissileWeapon => {
            sb.push_str(&fmt::n1(calced_buffed_missile_damage(v, lists)));
        }
        ObjectClass::WandStaffOrb => {
            let vs = buffed_double(v, lists, key::ELEMENTAL_VS_MONSTERS, 0.0);
            sb.push_str(&fmt::n1((vs - 1.0) * 100.0));
        }
        _ => {}
    }

    // (AttackBonus/MeleeDefenseBonus/ManaCBonus)
    sb.push(' ');
    if v.double(key::ATTACK_BONUS, 1.0) != 1.0 {
        let attack = buffed_double(v, lists, key::ATTACK_BONUS, 0.0);
        sb.push_str(&fmt::n1(fmt::round((attack - 1.0) * 100.0, 0)));
        sb.push('/');
    }
    if v.double(key::MELEE_DEFENSE_BONUS, 1.0) != 1.0 {
        let defense = buffed_double(v, lists, key::MELEE_DEFENSE_BONUS, 0.0);
        sb.push_str(&fmt::n1(fmt::round((defense - 1.0) * 100.0, 0)));
    }
    if v.double(key::MANA_C_BONUS, 0.0) != 0.0 {
        let mana_c = buffed_double(v, lists, key::MANA_C_BONUS, 0.0);
        sb.push('/');
        sb.push_str(&fmt::g15(fmt::round(mana_c * 100.0, 0)));
    }

    sb.push(')');
}
