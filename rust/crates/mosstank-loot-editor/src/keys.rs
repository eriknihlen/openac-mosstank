//! Names for the numbers a loot profile stores: item value keys, object
//! classes, skills, and the values some keys hold (materials, weapon
//! masteries, equipment sets). A profile only ever holds the numbers;
//! these are for the eye, and a number without a name is shown as itself.
//!
//! Where the names come from (see `rust/NOTICE.md`):
//! - the server's property keys: the plugin's `property_names.tsv`, from
//!   UtilityBelt.Common (MIT);
//! - the keys the client adds above them, which VTank's files use: labels
//!   of the editor's own, saying what the plugin reads under each
//!   (`mosstank_loot::requirements`);
//! - skills, weapon masteries and equipment sets: the plugin's Mag-Tools
//!   tables (`mosstank_mag::item_info::names`);
//! - object classes: the openAC SDK's `ObjectClass`;
//! - materials: the plugin's `mosstank_data::material`.
//!
//! Which keys are listed first as the common ones is the editor's own
//! choice: the ones loot rules reach for most.

use std::sync::OnceLock;

use ac_plugin_abi::world::ObjectClass;
use mosstank_mag::item_info::names;

/// A named number, for pickers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// The number the file stores.
    pub id: i64,
    /// What it is called.
    pub name: String,
    /// One of the common ones: offered first, ahead of the rest.
    pub common: bool,
}

/// The kind of value a key reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyKind {
    /// An int ("long") value key.
    Int,
    /// A double value key.
    Double,
    /// A string value key.
    Text,
}

use mosstank_ub::commands::PROPERTY_NAMES;

/// The first of the int keys the client adds to the server's.
const CLIENT_INT_BASE: i64 = 218_103_808;
/// The first of the double keys the client adds to the server's.
const CLIENT_DOUBLE_BASE: i64 = 167_772_160;

/// The client's int keys the plugin reads, by their offset from
/// [`CLIENT_INT_BASE`]: what each holds, in the editor's words.
const CLIENT_INT_KEYS: [(i64, &str); 23] = [
    (0, "Weenie class (client)"),
    (1, "Icon (client)"),
    (2, "Container or wielder (client)"),
    (4, "Item slots (client)"),
    (5, "Pack slots (client)"),
    (6, "Stack size (client)"),
    (7, "Stack size limit (client)"),
    (9, "Is wielded (client)"),
    (13, "Body parts covered (client)"),
    (14, "Slots it can be worn in (client)"),
    (15, "Combat use (client)"),
    (16, "Effects and highlight (client)"),
    (17, "Ammunition type (client)"),
    (18, "Use target type (client)"),
    (26, "Item type bits (client)"),
    (27, "Object description flags (client)"),
    (31, "Weapon speed (client)"),
    (32, "Weapon skill (client)"),
    (33, "Damage type (client)"),
    (34, "Maximum damage (client)"),
    (35, "Use flags (client)"),
    (41, "Icon overlay (client)"),
    (42, "Icon underlay (client)"),
];

/// The client's double keys the plugin reads, by their offset from
/// [`CLIENT_DOUBLE_BASE`].
const CLIENT_DOUBLE_KEYS: [(i64, &str); 13] = [
    (0, "Slashing protection (client)"),
    (1, "Piercing protection (client)"),
    (2, "Bludgeoning protection (client)"),
    (3, "Acid protection (client)"),
    (4, "Lightning protection (client)"),
    (5, "Fire protection (client)"),
    (6, "Cold protection (client)"),
    (8, "Use distance (client)"),
    (9, "Salvage workmanship (client)"),
    (11, "Damage variance (client)"),
    (12, "Attack bonus (client)"),
    (13, "Missile range (client)"),
    (14, "Damage bonus (client)"),
];

/// The client's string keys the plugin reads.
const CLIENT_STRING_KEYS: [(i64, &str); 1] = [(184_549_376, "Plural name (client)")];

/// The int keys offered first.
const COMMON_INT_KEYS: [i64; 22] = [
    5,
    19,
    25,
    28,
    33,
    105,
    109,
    114,
    131,
    158,
    159,
    160,
    166,
    179,
    265,
    353,
    370,
    372,
    374,
    CLIENT_INT_BASE + 6,
    CLIENT_INT_BASE + 32,
    CLIENT_INT_BASE + 34,
];

/// The double keys offered first.
const COMMON_DOUBLE_KEYS: [i64; 14] = [
    29,
    62,
    63,
    136,
    144,
    147,
    149,
    150,
    152,
    CLIENT_DOUBLE_BASE + 9,
    CLIENT_DOUBLE_BASE + 11,
    CLIENT_DOUBLE_BASE + 12,
    CLIENT_DOUBLE_BASE + 14,
    CLIENT_DOUBLE_BASE + 13,
];

/// The string keys offered first.
const COMMON_STRING_KEYS: [i64; 3] = [1, 7, 8];

/// The server's property names of one kind.
fn properties(kind: &'static str) -> impl Iterator<Item = (i64, &'static str)> {
    PROPERTY_NAMES.lines().filter_map(move |line| {
        let mut fields = line.split('\t');
        if fields.next()? != kind {
            return None;
        }
        let id = fields.next()?.trim().parse().ok()?;
        let name = fields.next()?.trim();
        (id != 0 && !name.is_empty()).then_some((id, name))
    })
}

/// A table: the common entries first, then the rest, each part by name.
fn ordered(entries: impl Iterator<Item = (i64, String)>, common: &[i64]) -> Vec<Named> {
    let mut list: Vec<Named> = Vec::new();
    for (id, name) in entries {
        if list.iter().any(|entry| entry.id == id) {
            continue;
        }
        list.push(Named {
            id,
            name,
            common: common.contains(&id),
        });
    }
    list.sort_by_key(|entry| (!entry.common, entry.name.to_ascii_lowercase()));
    list
}

fn listed(entries: &[(i32, &str)]) -> Vec<Named> {
    ordered(
        entries
            .iter()
            .map(|&(id, name)| (i64::from(id), name.trim().to_owned())),
        &[],
    )
}

fn offset(base: i64, entries: &'static [(i64, &str)]) -> impl Iterator<Item = (i64, String)> {
    entries
        .iter()
        .map(move |&(offset, name)| (base + offset, name.to_owned()))
}

fn owned(
    entries: impl Iterator<Item = (i64, &'static str)>,
) -> impl Iterator<Item = (i64, String)> {
    entries.map(|(id, name)| (id, name.to_owned()))
}

macro_rules! table {
    ($(#[$doc:meta])* $name:ident => $make:expr) => {
        $(#[$doc])*
        #[must_use]
        pub fn $name() -> &'static [Named] {
            static CELL: OnceLock<Vec<Named>> = OnceLock::new();
            CELL.get_or_init(|| $make)
        }
    };
}

table!(
    /// Int value keys.
    int_keys => ordered(
        owned(properties("int")).chain(offset(CLIENT_INT_BASE, &CLIENT_INT_KEYS)),
        &COMMON_INT_KEYS,
    )
);
table!(
    /// Double value keys.
    double_keys => ordered(
        owned(properties("float")).chain(offset(CLIENT_DOUBLE_BASE, &CLIENT_DOUBLE_KEYS)),
        &COMMON_DOUBLE_KEYS,
    )
);
table!(
    /// String value keys.
    string_keys => ordered(
        owned(properties("string")).chain(owned(CLIENT_STRING_KEYS.iter().copied())),
        &COMMON_STRING_KEYS,
    )
);
table!(
    /// Object classes.
    object_classes => ordered(
        ObjectClass::ALL
            .iter()
            .map(|class| (i64::from(class.tag()), format!("{class:?}"))),
        &[],
    )
);
table!(
    /// Skills.
    skills => listed(names::SKILL_INFO)
);
table!(
    /// What `WeaponType` holds.
    masteries => listed(names::MASTERY_INFO)
);
table!(
    /// What `EquipmentSetId` holds.
    armor_sets => listed(names::ATTRIBUTE_SET_INFO)
);
table!(
    /// The materials, by the names item names use.
    materials => {
        let mut entries: Vec<Named> = mosstank_data::material::Material::ALL
            .iter()
            .filter_map(|material| {
                Some(Named {
                    id: i64::from(material.id()),
                    name: material.name()?.to_owned(),
                    common: false,
                })
            })
            .collect();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries
    }
);

/// The entries for a key kind.
#[must_use]
pub fn keys(kind: KeyKind) -> &'static [Named] {
    match kind {
        KeyKind::Int => int_keys(),
        KeyKind::Double => double_keys(),
        KeyKind::Text => string_keys(),
    }
}

/// The name of `id` in `table`.
#[must_use]
pub fn name_in(table: &[Named], id: i64) -> Option<&str> {
    table
        .iter()
        .find(|entry| entry.id == id)
        .map(|entry| entry.name.as_str())
}

/// A key's value has names of its own (a material, a skill, a weapon
/// mastery, an armor set): the table to pick it from.
#[must_use]
pub fn value_names(kind: KeyKind, key: i64) -> Option<&'static [Named]> {
    match (kind, key) {
        (KeyKind::Int, 131) => Some(materials()),
        (KeyKind::Int, 159 | 271 | 274 | 277 | 176) => Some(skills()),
        (KeyKind::Int, key) if key == CLIENT_INT_BASE + 32 => Some(skills()),
        (KeyKind::Int, 353) => Some(masteries()),
        (KeyKind::Int, 265) => Some(armor_sets()),
        _ => None,
    }
}

/// Whether the client knows a key's value only once the item is appraised
/// (identified): the plugin's own list.
#[must_use]
pub fn needs_id(kind: KeyKind, key: i64) -> bool {
    let Ok(key) = u32::try_from(key) else {
        return true;
    };
    match kind {
        KeyKind::Int => mosstank_loot::requirements::is_identified_int_key(key),
        KeyKind::Double => mosstank_loot::requirements::is_identified_double_key(key),
        KeyKind::Text => mosstank_loot::requirements::is_identified_string_key(key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_named_and_the_common_ones_come_first() {
        assert_eq!(name_in(int_keys(), 28), Some("ArmorLevel"));
        assert_eq!(name_in(int_keys(), 131), Some("MaterialType"));
        assert_eq!(name_in(int_keys(), 370), Some("GearDamage"));
        assert_eq!(
            name_in(int_keys(), 218_103_842),
            Some("Maximum damage (client)")
        );
        assert_eq!(name_in(double_keys(), 144), Some("ManaConversionMod"));
        assert_eq!(
            name_in(double_keys(), 167_772_169),
            Some("Salvage workmanship (client)")
        );
        assert_eq!(
            name_in(string_keys(), 184_549_376),
            Some("Plural name (client)")
        );
        assert_eq!(name_in(object_classes(), 39), Some("Salvage"));
        assert_eq!(name_in(skills(), 43), Some("Void"));
        assert_eq!(name_in(materials(), 0x3D), Some("Iron"));
        assert_eq!(name_in(armor_sets(), 10), Some("Arm, Mind, Heart Set"));
        assert_eq!(name_in(masteries(), 2), Some("Sword"));
        for (table, common) in [
            (int_keys(), COMMON_INT_KEYS.len()),
            (double_keys(), COMMON_DOUBLE_KEYS.len()),
            (string_keys(), COMMON_STRING_KEYS.len()),
        ] {
            let first = table.iter().take_while(|entry| entry.common).count();
            assert_eq!(first, common, "every common key is named, and listed first");
            assert_eq!(table.iter().filter(|entry| entry.common).count(), common);
        }
        for table in [int_keys(), double_keys(), string_keys(), skills()] {
            let mut ids: Vec<i64> = table.iter().map(|entry| entry.id).collect();
            let mut names: Vec<&str> = table.iter().map(|entry| entry.name.as_str()).collect();
            ids.sort_unstable();
            names.sort_unstable();
            assert!(
                ids.windows(2).all(|pair| pair[0] != pair[1]),
                "an id is listed twice"
            );
            assert!(
                names.windows(2).all(|pair| pair[0] != pair[1]),
                "a name is listed twice"
            );
        }
    }

    #[test]
    fn keys_the_client_has_without_an_appraisal_need_no_id() {
        assert!(!needs_id(KeyKind::Int, 131));
        assert!(!needs_id(KeyKind::Int, 19));
        assert!(needs_id(KeyKind::Int, 28));
        assert!(!needs_id(KeyKind::Double, 167772169));
        assert!(needs_id(KeyKind::Double, 144));
        assert!(!needs_id(KeyKind::Text, 1));
        assert!(needs_id(KeyKind::Text, 7));
    }
}
