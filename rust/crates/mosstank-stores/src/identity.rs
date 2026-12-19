//! Whose files a profile store reads and writes: the character and the
//! world, and the binding file that names the character's profiles. Every
//! profile store holds one, so they all bind, and fail to bind, alike.

use mosstank_dotnet::text::ordinal;

use crate::directory::{self, VtankCharacterBinding};
use crate::profile_store::StoreError;
use crate::storage::{Root, StoreHost};

/// The character a store is bound to; nobody until one is named.
#[derive(Debug, Clone, Default)]
pub(crate) struct CharacterIdentity {
    pub character: String,
    pub server: String,
}

impl CharacterIdentity {
    /// Whether a character has been named.
    pub fn is_named(&self) -> bool {
        !self.character.is_empty()
    }

    /// Whether the character and the world are both known, as the binding
    /// file's name needs.
    pub fn can_bind_files(&self) -> bool {
        self.is_named() && !self.server.is_empty()
    }

    /// Takes a character on the current world, and what its binding file
    /// says (`None` inside for no file); the outer `None` when nothing
    /// changed (a partial identity never replaces an established one).
    ///
    /// # Errors
    /// The binding file exists but cannot be read. The store is then bound
    /// to nobody, so nothing is saved under either character's name and the
    /// next call tries again.
    pub fn rebind(
        &mut self,
        host: &mut dyn StoreHost,
        character_name: Option<&str>,
    ) -> Result<Option<Option<VtankCharacterBinding>>, StoreError> {
        let character = directory::canonical_character_key(character_name);
        let server = host.world_name();
        if character.is_empty() || (server.is_empty() && !self.server.is_empty()) {
            return Ok(None);
        }
        if ordinal::equals_ignore_case(&character, &self.character)
            && ordinal::equals_ignore_case(&server, &self.server)
        {
            return Ok(None);
        }
        *self = Self::default();
        let next = Self { character, server };
        let binding = if next.can_bind_files() {
            directory::try_read_character_binding(
                host.storage(Root::Profiles),
                &next.character,
                &next.server,
            )?
        } else {
            None
        };
        *self = next;
        Ok(Some(binding))
    }

    /// Writes the character's binding with one store's file changed by
    /// `name`, the others' kept.
    pub fn write_binding(
        &self,
        host: &mut dyn StoreHost,
        name: impl FnOnce(&mut VtankCharacterBinding),
    ) -> Result<(), StoreError> {
        let storage = host.storage(Root::Profiles);
        if !self.can_bind_files() || !storage.is_available() {
            return Ok(());
        }
        let mut binding =
            directory::try_read_character_binding(storage, &self.character, &self.server)?
                .unwrap_or(VtankCharacterBinding {
                    settings_file_name: String::new(),
                    loot_file_name: String::new(),
                    nav_file_name: String::new(),
                    meta_file_name: None,
                });
        name(&mut binding);
        directory::write_character_binding(storage, &self.character, &self.server, &binding)
    }
}
