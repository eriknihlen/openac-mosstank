//! The names Mag-Tools gives skills, weapon masteries, equipment sets and
//! materials (`Shared/Constants/Dictionaries.cs`, 43ee2ec): the shared
//! tables, where Mag-Tools knew no more and no less.

pub use mosstank_data::item_names::{ATTRIBUTE_SETS, skill};
pub use mosstank_data::material::material_name as material;

/// A weapon mastery's name (`MasteryInfo`, which has no wands).
#[must_use]
pub fn mastery(id: i32) -> Option<&'static str> {
    mosstank_data::item_names::mastery(id).filter(|_| id != 12)
}

/// An equipment set's name (`AttributeSetInfo`, which had no name for the
/// last three).
#[must_use]
pub fn attribute_set(id: i32) -> Option<&'static str> {
    match id {
        138 => Some("UNKNOWN_138"),
        139 => Some("UNKNOWN_139"),
        140 => Some("UNKNOWN_140"),
        _ => mosstank_data::item_names::attribute_set(id),
    }
}
