//! The VTClassic requirement types: each one's name, its payload lines
//! (what each holds and how it is picked), a default for a new one, and a
//! sentence describing one. The payload stays the text the file holds,
//! line by line, so a requirement the editor never touches is written back
//! byte for byte.

use ac_plugin_abi::items::InventoryItem;
use ac_plugin_abi::world::ItemProperties;
use mosstank_formats::utl::VtankLootRequirement;

use crate::keys::{self, KeyKind};

/// What one payload line holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// A .NET regular expression.
    Pattern,
    /// A whole number.
    Int,
    /// A number with a fraction.
    Number,
    /// `true` or `false`.
    Bool,
    /// An item value key of this kind.
    Key(KeyKind),
    /// The value a key (on the line given) is compared with.
    KeyValue(KeyKind, usize),
    /// An object class number.
    ObjectClass,
    /// A skill number.
    Skill,
    /// A colour channel, 0 to 255.
    Channel,
    /// An armor colour region name.
    ArmorRegion,
}

/// Which group a requirement type is listed under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// What the item is.
    Item,
    /// The item's spells.
    Spells,
    /// Weapon numbers VTank works out.
    Weapon,
    /// Colours.
    Color,
    /// The character, not the item.
    Character,
    /// Anything else.
    Other,
}

impl Group {
    /// The heading.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Item => "Item values",
            Self::Spells => "Spells",
            Self::Weapon => "Weapon (calculated)",
            Self::Color => "Colors",
            Self::Character => "Character",
            Self::Other => "Other",
        }
    }
}

/// One requirement type.
#[derive(Debug, Clone, Copy)]
pub struct Kind {
    /// The number the file stores.
    pub id: i32,
    /// What the editor calls it.
    pub label: &'static str,
    /// VTClassic's own name for it.
    pub vt_name: &'static str,
    /// Its group.
    pub group: Group,
    /// Its payload lines: a label each and what they hold.
    pub fields: &'static [(&'static str, Field)],
    /// Kept for old files only: VTClassic no longer offers it.
    pub retired: bool,
}

const fn kind(
    id: i32,
    label: &'static str,
    vt_name: &'static str,
    group: Group,
    fields: &'static [(&'static str, Field)],
) -> Kind {
    Kind {
        id,
        label,
        vt_name,
        group,
        fields,
        retired: false,
    }
}

const INT_COMPARE: &[(&str, Field)] = &[
    ("Value", Field::KeyValue(KeyKind::Int, 1)),
    ("Key", Field::Key(KeyKind::Int)),
];
const DOUBLE_COMPARE: &[(&str, Field)] = &[
    ("Value", Field::KeyValue(KeyKind::Double, 1)),
    ("Key", Field::Key(KeyKind::Double)),
];
/// The buffed int comparison holds its value as a number with a fraction.
const BUFFED_INT_COMPARE: &[(&str, Field)] = &[
    ("At least", Field::Number),
    ("Key", Field::Key(KeyKind::Int)),
];
const ONE_NUMBER: &[(&str, Field)] = &[("At least", Field::Number)];
const ONE_INT: &[(&str, Field)] = &[("Value", Field::Int)];
const COLOR: [(&str, Field); 5] = [
    ("Red", Field::Channel),
    ("Green", Field::Channel),
    ("Blue", Field::Channel),
    ("Hue tolerance (degrees)", Field::Number),
    ("Saturation/value tolerance", Field::Number),
];

/// Every requirement type, in the order the picker lists them.
pub const KINDS: &[Kind] = &[
    kind(
        7,
        "Object class is",
        "ObjectClass",
        Group::Item,
        &[("Class", Field::ObjectClass)],
    ),
    kind(
        1,
        "Text value matches",
        "StringValueMatch",
        Group::Item,
        &[
            ("Pattern", Field::Pattern),
            ("Key", Field::Key(KeyKind::Text)),
        ],
    ),
    kind(3, "Int value ≥", "LongValKeyGE", Group::Item, INT_COMPARE),
    kind(2, "Int value ≤", "LongValKeyLE", Group::Item, INT_COMPARE),
    kind(12, "Int value =", "LongValKeyE", Group::Item, INT_COMPARE),
    kind(13, "Int value ≠", "LongValKeyNE", Group::Item, INT_COMPARE),
    kind(
        11,
        "Int value has flag bits",
        "LongValKeyFlagExists",
        Group::Item,
        &[("Flag bits", Field::Int), ("Key", Field::Key(KeyKind::Int))],
    ),
    kind(
        5,
        "Double value ≥",
        "DoubleValKeyGE",
        Group::Item,
        DOUBLE_COMPARE,
    ),
    kind(
        4,
        "Double value ≤",
        "DoubleValKeyLE",
        Group::Item,
        DOUBLE_COMPARE,
    ),
    kind(
        2003,
        "Buffed int value ≥",
        "BuffedLongValKeyGE",
        Group::Item,
        BUFFED_INT_COMPARE,
    ),
    kind(
        2005,
        "Buffed double value ≥",
        "BuffedDoubleValKeyGE",
        Group::Item,
        DOUBLE_COMPARE,
    ),
    kind(
        2007,
        "Total ratings ≥",
        "TotalRatingsGE",
        Group::Item,
        ONE_NUMBER,
    ),
    kind(
        0,
        "Has a spell matching",
        "SpellNameMatch",
        Group::Spells,
        &[("Spell name pattern", Field::Pattern)],
    ),
    kind(
        9,
        "Count of matching spells ≥",
        "SpellMatch",
        Group::Spells,
        &[
            ("Spell name pattern", Field::Pattern),
            ("Except names matching", Field::Pattern),
            ("At least", Field::Int),
        ],
    ),
    kind(
        8,
        "Spell count ≥",
        "SpellCountGE",
        Group::Spells,
        &[("At least", Field::Int)],
    ),
    kind(
        10,
        "Minimum damage ≥",
        "MinDamageGE",
        Group::Weapon,
        ONE_NUMBER,
    ),
    kind(
        2000,
        "Buffed median damage ≥",
        "BuffedMedianDamageGE",
        Group::Weapon,
        ONE_NUMBER,
    ),
    kind(
        2001,
        "Buffed missile damage ≥",
        "BuffedMissileDamageGE",
        Group::Weapon,
        ONE_NUMBER,
    ),
    kind(
        2006,
        "Buffed damage after tinks ≥",
        "CalcdBuffedTinkedDamageGE",
        Group::Weapon,
        ONE_NUMBER,
    ),
    kind(
        2008,
        "Can be tinked to reach",
        "CalcedBuffedTinkedTargetMeleeGE",
        Group::Weapon,
        &[
            ("Damage over time", Field::Number),
            ("Melee defense bonus", Field::Number),
            ("Attack bonus", Field::Number),
        ],
    ),
    kind(
        14,
        "Any color similar to",
        "AnySimilarColor",
        Group::Color,
        &COLOR,
    ),
    kind(
        15,
        "Armor region color similar to",
        "SimilarColorArmorType",
        Group::Color,
        &[
            COLOR[0],
            COLOR[1],
            COLOR[2],
            COLOR[3],
            COLOR[4],
            ("Region", Field::ArmorRegion),
        ],
    ),
    kind(
        16,
        "Palette slot color similar to",
        "SlotSimilarColor",
        Group::Color,
        &[
            COLOR[0],
            COLOR[1],
            COLOR[2],
            COLOR[3],
            COLOR[4],
            ("Slot", Field::Int),
        ],
    ),
    kind(
        17,
        "Palette slot is exactly",
        "SlotExactPalette",
        Group::Color,
        &[("Slot", Field::Int), ("Palette id", Field::Int)],
    ),
    kind(
        1000,
        "Character buffed skill ≥",
        "CharacterSkillGE",
        Group::Character,
        &[("At least", Field::Int), ("Skill", Field::Skill)],
    ),
    kind(
        1004,
        "Character base skill between",
        "CharacterBaseSkill",
        Group::Character,
        &[
            ("Skill", Field::Skill),
            ("Minimum", Field::Int),
            ("Maximum", Field::Int),
        ],
    ),
    kind(
        1002,
        "Character level ≥",
        "CharacterLevelGE",
        Group::Character,
        ONE_INT,
    ),
    kind(
        1003,
        "Character level ≤",
        "CharacterLevelLE",
        Group::Character,
        ONE_INT,
    ),
    kind(
        1001,
        "Free main pack slots ≥",
        "CharacterMainPackEmptySlotsGE",
        Group::Character,
        ONE_INT,
    ),
    kind(
        9999,
        "Rule disabled",
        "DisabledRule",
        Group::Other,
        &[("Disabled", Field::Bool)],
    ),
    Kind {
        retired: true,
        ..kind(
            6,
            "Damage percent ≥ (retired: never matches)",
            "DamagePercentGE",
            Group::Other,
            &[("At least", Field::Number)],
        )
    },
];

/// The type with this number.
#[must_use]
pub fn find(id: i32) -> Option<&'static Kind> {
    KINDS.iter().find(|kind| kind.id == id)
}

/// The payload's lines, as many as the type has (missing ones empty); all
/// of them for a type this editor does not know.
#[must_use]
pub fn lines(requirement: &VtankLootRequirement) -> Vec<String> {
    let mut lines: Vec<String> = requirement
        .payload
        .split("\r\n")
        .flat_map(|part| part.split(['\r', '\n']))
        .map(str::to_owned)
        .collect();
    match find(requirement.kind) {
        Some(kind) => lines.resize(kind.fields.len(), String::new()),
        None => {
            if lines.last().is_some_and(String::is_empty) {
                lines.pop();
            }
        }
    }
    lines
}

/// The payload for these lines, each ended with `\r\n`.
#[must_use]
pub fn payload(lines: &[String]) -> String {
    let mut payload = String::new();
    for line in lines {
        payload.push_str(line);
        payload.push_str("\r\n");
    }
    payload
}

/// A new requirement of this type, with sensible values.
#[must_use]
pub fn new_requirement(kind: &Kind) -> VtankLootRequirement {
    let lines: Vec<String> = kind
        .fields
        .iter()
        .map(|(_, field)| default_value(*field).to_owned())
        .collect();
    VtankLootRequirement {
        kind: kind.id,
        payload: payload(&lines),
    }
}

fn default_value(field: Field) -> &'static str {
    match field {
        Field::Pattern | Field::ArmorRegion => "",
        Field::Int | Field::Number | Field::Channel | Field::KeyValue(..) => "0",
        Field::Bool => "true",
        Field::Key(KeyKind::Int) => "28",
        Field::Key(KeyKind::Double) => "167772169",
        Field::Key(KeyKind::Text) => "1",
        Field::ObjectClass => "2",
        Field::Skill => "1",
    }
}

/// A number's name in a table, or the number itself.
fn named(table: &[keys::Named], text: &str) -> String {
    text.trim()
        .parse::<i64>()
        .ok()
        .and_then(|id| keys::name_in(table, id))
        .map_or_else(|| text.trim().to_owned(), str::to_owned)
}

fn key_name(kind: KeyKind, text: &str) -> String {
    named(keys::keys(kind), text)
}

/// How a key's value reads: a material or skill by name, else the number.
fn key_value(kind: KeyKind, key: &str, value: &str) -> String {
    key.trim()
        .parse::<i64>()
        .ok()
        .and_then(|key| keys::value_names(kind, key))
        .map_or_else(|| value.trim().to_owned(), |table| named(table, value))
}

/// One line describing the requirement, for the rule list and the cards.
#[must_use]
pub fn describe(requirement: &VtankLootRequirement) -> String {
    let values = lines(requirement);
    let at = |index: usize| values.get(index).map_or("", String::as_str).trim();
    let compare = |kind: KeyKind, op: &str| {
        format!(
            "{} {op} {}",
            key_name(kind, at(1)),
            key_value(kind, at(1), at(0))
        )
    };
    match requirement.kind {
        0 => format!("spell ~ /{}/", at(0)),
        1 => format!("{} ~ /{}/", key_name(KeyKind::Text, at(1)), at(0)),
        2 => compare(KeyKind::Int, "≤"),
        3 => compare(KeyKind::Int, "≥"),
        4 => compare(KeyKind::Double, "≤"),
        5 => compare(KeyKind::Double, "≥"),
        6 => format!("damage % ≥ {} (retired)", at(0)),
        7 => format!("class = {}", named(keys::object_classes(), at(0))),
        8 => format!("spells ≥ {}", at(0)),
        9 if at(1).is_empty() => format!("{}+ spells ~ /{}/", at(2), at(0)),
        9 => format!("{}+ spells ~ /{}/ not /{}/", at(2), at(0), at(1)),
        10 => format!("min damage ≥ {}", at(0)),
        11 => format!("{} & {}", key_name(KeyKind::Int, at(1)), at(0)),
        12 => compare(KeyKind::Int, "="),
        13 => compare(KeyKind::Int, "≠"),
        14 => format!("any color ≈ rgb({}, {}, {})", at(0), at(1), at(2)),
        15 => format!("{} ≈ rgb({}, {}, {})", at(5), at(0), at(1), at(2)),
        16 => format!("slot {} ≈ rgb({}, {}, {})", at(5), at(0), at(1), at(2)),
        17 => format!("slot {} palette = {}", at(0), at(1)),
        1000 => format!("char {} ≥ {}", named(keys::skills(), at(1)), at(0)),
        1001 => format!("free pack slots ≥ {}", at(0)),
        1002 => format!("char level ≥ {}", at(0)),
        1003 => format!("char level ≤ {}", at(0)),
        1004 => format!(
            "char base {} in {}..{}",
            named(keys::skills(), at(0)),
            at(1),
            at(2)
        ),
        2000 => format!("buffed median damage ≥ {}", at(0)),
        2001 => format!("buffed missile damage ≥ {}", at(0)),
        2003 => format!("{} (buffed) ≥ {}", key_name(KeyKind::Int, at(1)), at(0)),
        2005 => compare(KeyKind::Double, "(buffed) ≥"),
        2006 => format!("tinked damage ≥ {}", at(0)),
        2007 => format!("total ratings ≥ {}", at(0)),
        2008 => format!("tinkable to dmg {} / def {} / atk {}", at(0), at(1), at(2)),
        9999 if at(0).eq_ignore_ascii_case("true") => "DISABLED".to_owned(),
        9999 => "not disabled".to_owned(),
        other => format!("type {other} ({} lines)", values.len()),
    }
}

/// Whether the requirement can only be decided once the item is appraised
/// (VTClassic's `MayRequireID`): spells and calculated weapon numbers
/// always, a key comparison when the key arrives with the appraisal.
#[must_use]
pub fn needs_id(requirement: &VtankLootRequirement) -> bool {
    let values = lines(requirement);
    let key = |kind: KeyKind| {
        values
            .get(1)
            .and_then(|text| text.trim().parse::<i64>().ok())
            .is_none_or(|key| keys::needs_id(kind, key))
    };
    match requirement.kind {
        0 | 8 | 9 | 10 | 2000 | 2001 | 2003 | 2005 | 2006 | 2007 | 2008 => true,
        1 => key(KeyKind::Text),
        2 | 3 | 11 | 12 | 13 => key(KeyKind::Int),
        4 | 5 => key(KeyKind::Double),
        _ => false,
    }
}

/// Why the plugin could not read this requirement, in its own words; `None`
/// when it reads. The requirement is run once against an empty item, the
/// way the plugin runs it, so a bad number or pattern fails here as it
/// would there.
#[must_use]
pub fn problem(requirement: &VtankLootRequirement) -> Option<String> {
    if find(requirement.kind).is_none() {
        return Some(format!(
            "Requirement type {} is unknown to MossTank: it never matches.",
            requirement.kind
        ));
    }
    if requirement.kind == 15 {
        let region = lines(requirement).get(5).cloned().unwrap_or_default();
        if !mosstank_loot::requirements::armor_color_regions().any(|name| name == region) {
            return Some(format!("\"{region}\" is not an armor region."));
        }
    }
    if let Some(field) = find(requirement.kind) {
        let values = lines(requirement);
        for (line, (label, field)) in field.fields.iter().enumerate() {
            if *field == Field::Pattern && !pattern_compiles(&values[line]) {
                return Some(format!(
                    "{label} is not a valid regular expression: VTank refuses to load a \
                     profile holding one."
                ));
            }
        }
    }
    let (_, error) = mosstank_loot::requirements::is_match(
        std::slice::from_ref(requirement),
        &InventoryItem::default(),
        &ItemProperties::default(),
        None,
    );
    error
}

/// Whether a pattern compiles as the plugin compiles it.
#[must_use]
pub fn pattern_compiles(pattern: &str) -> bool {
    let probe = VtankLootRequirement {
        kind: 0,
        payload: format!("{pattern}\r\n"),
    };
    mosstank_loot::requirements::is_match(
        std::slice::from_ref(&probe),
        &InventoryItem::default(),
        &ItemProperties::default(),
        None,
    )
    .1
    .is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_type_has_the_line_count_the_format_reads() {
        for kind in KINDS {
            let requirement = new_requirement(kind);
            let text = format!(
                "UTL\r\n1\r\n1\r\nr\r\n\r\n0;1;{}\r\n{}\r\n{}",
                kind.id,
                requirement.payload.len(),
                requirement.payload
            );
            let profile = mosstank_formats::utl::try_read(Some(&text))
                .unwrap_or_else(|error| panic!("{}: {error}", kind.vt_name));
            assert_eq!(
                profile.rules[0].vtank_requirements[0], requirement,
                "{}",
                kind.vt_name
            );
        }
    }

    #[test]
    fn new_requirements_read_in_the_plugin_except_an_unnamed_region() {
        for kind in KINDS {
            let problem = problem(&new_requirement(kind));
            assert_eq!(
                problem.is_some(),
                kind.id == 15,
                "{}: {problem:?}",
                kind.vt_name
            );
        }
    }

    #[test]
    fn lines_and_payload_round_trip() {
        let requirement = VtankLootRequirement {
            kind: 3,
            payload: "300\r\n28\r\n".to_owned(),
        };
        let values = lines(&requirement);
        assert_eq!(values, ["300", "28"]);
        assert_eq!(payload(&values), requirement.payload);
        assert_eq!(describe(&requirement), "ArmorLevel ≥ 300");
    }

    #[test]
    fn descriptions_name_materials_classes_and_skills() {
        let material = VtankLootRequirement {
            kind: 12,
            payload: "61\r\n131\r\n".to_owned(),
        };
        assert_eq!(describe(&material), "Material = Iron");
        let class = VtankLootRequirement {
            kind: 7,
            payload: "39\r\n".to_owned(),
        };
        assert_eq!(describe(&class), "class = Salvage");
    }

    #[test]
    fn spells_and_appraised_keys_need_an_id() {
        let requirement = |kind, payload: &str| VtankLootRequirement {
            kind,
            payload: payload.to_owned(),
        };
        assert!(needs_id(&requirement(0, "Epic\r\n")));
        assert!(needs_id(&requirement(3, "300\r\n28\r\n")));
        assert!(!needs_id(&requirement(12, "61\r\n131\r\n")));
        assert!(!needs_id(&requirement(7, "2\r\n")));
        assert!(!needs_id(&requirement(1, "Pea\r\n1\r\n")));
    }

    #[test]
    fn a_pattern_that_does_not_compile_is_a_problem() {
        let requirement = VtankLootRequirement {
            kind: 1,
            payload: "Pea(\r\n1\r\n".to_owned(),
        };
        assert!(problem(&requirement).is_some_and(|text| text.contains("refuses")));
    }

    #[test]
    fn a_bad_number_is_a_problem() {
        let requirement = VtankLootRequirement {
            kind: 3,
            payload: "lots\r\n28\r\n".to_owned(),
        };
        assert!(problem(&requirement).is_some());
    }
}
