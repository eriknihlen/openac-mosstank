//! Kills by this character's summoned pet. The server names the pet, not
//! its owner, as a corpse's killer ("Killed by Fire Golem."), and the
//! corpse's owner never reaches the client; a pet's owner does, when the
//! pet appears. A corpse whose killer is the name of one of this
//! character's pets is this character's kill. The names are learned as the
//! pets appear (object changes) and from the object table, and remembered
//! for the character, so a pet that despawned or died right after the kill
//! still counts. Once a name is remembered, another player's pet of the
//! same name cannot be told apart from the description alone: its kill
//! reads as this character's, and the server refuses the open, which skips
//! the corpse as any refusal does.

use ac_plugin_abi::world::WorldObject;
use mosstank_dotnet::text::ordinal;

use crate::controller::LootController;
use crate::host::LootHost;

/// How often, at most, the object table is searched for this character's
/// pets: only when a corpse names a killer that is neither the character
/// nor a pet it already knows, so a town full of other players' kills
/// costs one search every few seconds.
pub const PET_SEARCH_INTERVAL_SECONDS: f64 = 2.0;

/// How many pet names are kept: a character summons a few kinds of pet,
/// each under its own name, whatever its object id.
const REMEMBERED_PET_NAMES: usize = 16;

/// The names of this character's pets seen this session.
#[derive(Debug, Default)]
pub(crate) struct OwnPets {
    /// The character the names are for; another character starts afresh.
    character_id: u32,
    /// The pets' names, oldest first, each once.
    names: Vec<String>,
    /// When the object table was last searched, on the controller's clock.
    searched_at: Option<f64>,
}

impl OwnPets {
    fn knows(&self, name: &str) -> bool {
        self.names
            .iter()
            .any(|known| ordinal::equals_ignore_case(known, name))
    }

    fn remember(&mut self, name: &str) {
        if name.is_empty() || self.knows(name) {
            return;
        }
        if self.names.len() == REMEMBERED_PET_NAMES {
            self.names.remove(0);
        }
        self.names.push(name.to_owned());
    }

    /// A search is due: none yet, the interval has passed, or the clock
    /// started again (a reset).
    fn search_due(&self, now: f64) -> bool {
        self.searched_at
            .is_none_or(|at| now < at || now - at >= PET_SEARCH_INTERVAL_SECONDS)
    }
}

impl LootController {
    /// Whether `killer` (a corpse's killer, not this character's own name)
    /// is the name of one of this character's pets: one remembered, else,
    /// when a search is due, one the object table holds now.
    pub(crate) fn is_own_pet_name(
        &self,
        host: &mut dyn LootHost,
        character_id: u32,
        killer: &str,
    ) -> bool {
        if character_id == 0 || killer.is_empty() {
            return false;
        }
        let mut pets = self.own_pets.borrow_mut();
        if pets.character_id != character_id {
            *pets = OwnPets {
                character_id,
                ..OwnPets::default()
            };
        }
        if pets.knows(killer) {
            return true;
        }
        if !pets.search_due(self.lifetime) {
            return false;
        }
        pets.searched_at = Some(self.lifetime);
        for object in host.objects() {
            if object.pet_owner_id == character_id {
                pets.remember(&object.name);
            }
        }
        pets.knows(killer)
    }

    /// An object appeared or changed: when it is a pet of this character
    /// (`character_id`), its name is remembered at once, so a pet that dies
    /// with its first kill, before that corpse is judged, still counts.
    pub fn observe_object(&mut self, character_id: u32, object: &WorldObject) {
        if character_id == 0 || object.pet_owner_id != character_id {
            return;
        }
        let pets = self.own_pets.get_mut();
        if pets.character_id != character_id {
            *pets = OwnPets {
                character_id,
                ..OwnPets::default()
            };
        }
        pets.remember(&object.name);
    }

    /// Forgets the pets: the session ended.
    pub fn forget_own_pets(&mut self) {
        *self.own_pets.borrow_mut() = OwnPets::default();
    }
}
