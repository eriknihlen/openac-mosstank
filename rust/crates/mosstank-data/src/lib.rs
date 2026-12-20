//! Game data MossTank carries.
//!
//! - [`spell_id`]: spell ids by name, generated from the C# spell table.
//! - [`damage`]: damage types, VTank's element numbers and the game
//!   database's element lists.
//! - [`item_spells`]: an appraisal's spell list, split into the item's own
//!   and the active ones.
//! - [`spell_effects`]: what a spell does to an item's appraised values.
//! - [`material`]: materials by id and name.
//! - [`tinker`]: the tinkering arithmetic and the rend table.
//! - [`experience`]: experience targets, cost tables and the spend planner.
//! - [`attack_spells`]: the attack-spell lines and their best known members.
//! - [`weapon`]: a weapon's element, launcher kind, and the weapon ladder.
//! - [`pet_damage`]: how hard each essence's pet hits, and the pet score.

pub mod attack_spells;
pub mod damage;
pub mod experience;
pub mod item_names;
pub mod item_spells;
pub mod material;
pub mod pet_damage;
pub mod spell_effects;
#[rustfmt::skip]
pub mod spell_id;
pub mod tinker;
pub mod weapon;
