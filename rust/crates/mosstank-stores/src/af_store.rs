//! What the route store and the meta store have in common: a folder where
//! each profile is MossTank's own `.af` or the older form dropped in as it
//! was (`.nav`, `.met`), the one the character has selected, and the names
//! the picker and the commands know them by.

use mosstank_dotnet::text::ordinal;
use mosstank_formats::line_endings;

use crate::directory::{self, ProfileEntry, VtankCharacterBinding};
use crate::identity::CharacterIdentity;
use crate::profile_store::StoreError;
use crate::storage::{PluginStorage, Root, StoreHost};

/// The built-in character profile's name in the picker.
pub(crate) const BY_CHARACTER: &str = "By char";

/// One kind of profile kept this way.
#[derive(Debug)]
pub(crate) struct AfFamily {
    pub folder: &'static str,
    /// The older form's extension, with its dot.
    pub dropped_extension: &'static str,
    /// Whether a name may carry the folder in front.
    pub name_may_carry_folder: bool,
    /// Where an old JSON profile of a name was kept.
    pub legacy_key: fn(&str) -> String,
    /// The folder's profiles.
    pub list: fn(&mut dyn PluginStorage) -> Result<Vec<ProfileEntry>, StoreError>,
    /// The binding file's entry for this kind.
    pub read_binding: fn(VtankCharacterBinding) -> Option<String>,
    pub name_in_binding: fn(&mut VtankCharacterBinding, String),
}

impl AfFamily {
    /// Whether a file is in the older form, which it keeps.
    pub fn is_dropped(&self, key: &str) -> bool {
        ordinal::ends_with_ignore_case(key, self.dropped_extension)
    }

    /// Where a profile dropped in as the older form sits.
    fn dropped_file_name(&self, bare_name: &str) -> String {
        format!("{}/{bare_name}{}", self.folder, self.dropped_extension)
    }

    /// A profile in MossTank's own form unless the name carries an
    /// extension.
    pub fn file_name(&self, name: &str) -> String {
        let name = if self.name_may_carry_folder {
            directory::strip_folder(name, self.folder)
        } else {
            name
        };
        if self.is_dropped(name) || ordinal::ends_with_ignore_case(name, ".af") {
            format!("{}/{name}", self.folder)
        } else {
            format!("{}/{name}.af", self.folder)
        }
    }

    /// A name without the extension it may carry.
    pub fn bare_name<'a>(&self, name: &'a str) -> &'a str {
        for extension in [self.dropped_extension, ".af"] {
            if name.len() > extension.len() && ordinal::ends_with_ignore_case(name, extension) {
                return &name[..name.len() - extension.len()];
            }
        }
        name
    }

    /// The file a profile written under a new name goes to: the older form
    /// for a bare name, exactly the file a name with its extension says.
    pub fn new_file_name(&self, name: &str) -> String {
        if self.bare_name(name) == name {
            self.file_name(&format!("{name}{}", self.dropped_extension))
        } else {
            self.file_name(name)
        }
    }

    /// The name a file goes by, which also loads it again: the older form
    /// by its bare name, MossTank's `.af` too unless a file of the older
    /// form and that name sits beside it.
    fn name_of(&self, file_name: &str, dropped_exists: &mut dyn FnMut(&str) -> bool) -> String {
        if ordinal::equals_ignore_case(file_name, BY_CHARACTER) {
            return file_name.to_owned();
        }
        let value = file_name
            .strip_prefix(self.folder)
            .and_then(|rest| rest.strip_prefix('/'))
            .unwrap_or(file_name);
        if self.is_dropped(value) {
            return value[..value.len() - self.dropped_extension.len()].to_owned();
        }
        if !ordinal::ends_with_ignore_case(value, ".af") {
            return value.to_owned();
        }
        let bare = &value[..value.len() - 3];
        if dropped_exists(&self.dropped_file_name(bare)) {
            value.to_owned()
        } else {
            bare.to_owned()
        }
    }

    /// A file's name, the folder looked at.
    ///
    /// # Errors
    /// A storage failure.
    pub fn shown_name(
        &self,
        host: &mut dyn StoreHost,
        file_name: &str,
    ) -> Result<String, StoreError> {
        let mut failure = None;
        let name = self.name_of(file_name, &mut |dropped| {
            let storage = host.storage(Root::Profiles);
            if !storage.is_available() {
                return false;
            }
            match storage.read_text(dropped) {
                Ok(text) => text.is_some(),
                Err(error) => {
                    failure = Some(error);
                    false
                }
            }
        });
        failure.map_or(Ok(name), Err)
    }

    /// The picker's names: `By char`, then every profile by the name that
    /// loads it.
    ///
    /// # Errors
    /// The folder cannot be listed.
    pub fn available_names(&self, host: &mut dyn StoreHost) -> Result<Vec<String>, StoreError> {
        let entries = (self.list)(host.storage(Root::Profiles))?;
        let mut names = vec![BY_CHARACTER.to_owned()];
        for entry in &entries {
            if entry.file_name.is_empty() {
                continue;
            }
            names.push(self.name_of(&entry.file_name, &mut |dropped| {
                entries
                    .iter()
                    .any(|known| ordinal::equals_ignore_case(&known.file_name, dropped))
            }));
        }
        Ok(names)
    }

    /// The file a name stands for, if one is there: a name with its
    /// extension that exact file first; otherwise (or when it is not there,
    /// unless `exact_only`) the older form, then MossTank's `.af`.
    ///
    /// # Errors
    /// A storage failure.
    pub fn resolve_existing(
        &self,
        host: &mut dyn StoreHost,
        name: &str,
        exact_only: bool,
    ) -> Result<Option<String>, StoreError> {
        let storage = host.storage(Root::Profiles);
        if !storage.is_available() {
            return Ok(None);
        }
        let bare = self.bare_name(name);
        if bare != name {
            let exact = self.file_name(name);
            if storage.read_text(&exact)?.is_some() {
                return Ok(Some(exact));
            }
            if exact_only {
                return Ok(None);
            }
        }
        let dropped = self.dropped_file_name(bare);
        if storage.read_text(&dropped)?.is_some() {
            return Ok(Some(dropped));
        }
        let own = self.file_name(bare);
        Ok(storage.read_text(&own)?.is_some().then_some(own))
    }

    /// Whether an old JSON profile of that name waits to be migrated.
    fn legacy_exists(&self, host: &mut dyn StoreHost, bare: &str) -> Result<bool, StoreError> {
        let plugin = host.storage(Root::Plugin);
        Ok(plugin.is_available() && plugin.read_text(&(self.legacy_key)(bare))?.is_some())
    }

    /// Whether a profile of that name exists (or an old JSON one).
    ///
    /// # Errors
    /// A storage failure.
    pub fn exists(&self, host: &mut dyn StoreHost, name: Option<&str>) -> Result<bool, StoreError> {
        let name = normalize(name);
        if name.is_empty() {
            return Ok(false);
        }
        Ok(ordinal::equals_ignore_case(&name, BY_CHARACTER)
            || self.resolve_existing(host, &name, false)?.is_some()
            || self.legacy_exists(host, self.bare_name(&name))?)
    }
}

/// A name as typed, without the spaces around it.
pub(crate) fn normalize(name: Option<&str>) -> String {
    name.map(str::trim).unwrap_or_default().to_owned()
}

/// Writes a profile's text with the line breaks its file already has.
///
/// # Errors
/// The file cannot be read or written.
pub(crate) fn write_keeping_line_breaks(
    host: &mut dyn StoreHost,
    file_name: &str,
    text: &str,
) -> Result<(), StoreError> {
    let storage = host.storage(Root::Profiles);
    let existing = storage.read_text(file_name)?;
    let text = line_endings::match_existing(text, existing.as_deref());
    storage.write_text(file_name, &text)
}

/// A profile file that would not read.
#[derive(Debug, Clone)]
struct Unreadable {
    file_name: String,
    /// Whether its text was copied aside.
    kept: bool,
}

/// The character's selected profile of one kind.
#[derive(Debug, Clone)]
pub(crate) struct AfSelection {
    pub family: &'static AfFamily,
    pub identity: CharacterIdentity,
    /// The selected file's key, or [`BY_CHARACTER`].
    pub selected: String,
    /// The old JSON profile the next load migrates.
    pub pending_legacy_bare_name: Option<String>,
    /// The selected file, when its last load failed: what is in memory is
    /// not what it holds, so a save leaves it alone.
    unreadable: Option<Unreadable>,
}

impl AfSelection {
    /// Nobody's, `By char` selected.
    pub fn new(family: &'static AfFamily) -> Self {
        Self {
            family,
            identity: CharacterIdentity::default(),
            selected: BY_CHARACTER.to_owned(),
            pending_legacy_bare_name: None,
            unreadable: None,
        }
    }

    /// Whether the character's own profile is the selected one.
    pub fn is_by_character(&self) -> bool {
        ordinal::equals_ignore_case(&self.selected, BY_CHARACTER)
    }

    /// Whether the selected profile is the own one of a character nobody
    /// has named yet, which does not exist.
    pub fn files_under_nobody(&self) -> bool {
        !self.identity.is_named() && self.is_by_character()
    }

    /// A load of the selected file begins: what the last one found goes.
    pub fn begin_load(&mut self) {
        self.unreadable = None;
    }

    /// The load of the selected file failed; `kept` when its text was
    /// copied aside.
    pub fn load_failed(&mut self, kept: bool) {
        self.unreadable = Some(Unreadable {
            file_name: self.current_file_name(),
            kept,
        });
    }

    /// Whether the selected file is one whose last load failed.
    pub fn is_unreadable(&self) -> bool {
        self.unreadable
            .as_ref()
            .is_some_and(|file| file.file_name == self.current_file_name())
    }

    /// The selected file is to be emptied on purpose: one that would not
    /// read goes too, once its text is kept aside.
    pub fn allow_clearing(&mut self) {
        if self.unreadable.as_ref().is_some_and(|file| file.kept) {
            self.unreadable = None;
        }
    }

    /// A file was written: it holds what was in memory.
    pub fn written(&mut self, file_name: &str) {
        if self
            .unreadable
            .as_ref()
            .is_some_and(|file| file.file_name == file_name)
        {
            self.unreadable = None;
        }
    }

    /// The selected file's key (`By char` names the character's own `.af`).
    pub fn current_file_name(&self) -> String {
        if self.is_by_character() {
            format!(
                "{}/{}",
                self.family.folder,
                directory::auto_character_file_name(
                    &self.identity.character,
                    &self.identity.server,
                    "af"
                )
            )
        } else {
            self.selected.clone()
        }
    }

    /// Binds to a character on the current world and takes what its binding
    /// file selects. Whether it changed.
    ///
    /// # Errors
    /// The binding file exists but cannot be read: nobody is bound then, and
    /// the gone character's selection goes as well.
    pub fn bind_character(
        &mut self,
        host: &mut dyn StoreHost,
        character_name: Option<&str>,
    ) -> Result<bool, StoreError> {
        let (binding, result) = match self.identity.rebind(host, character_name) {
            Ok(None) => return Ok(false),
            Ok(Some(binding)) => (binding, Ok(true)),
            Err(error) => (None, Err(error)),
        };
        self.pending_legacy_bare_name = None;
        self.unreadable = None;
        self.selected = binding
            .and_then(self.family.read_binding)
            .filter(|file_name| !file_name.is_empty())
            .unwrap_or_else(|| BY_CHARACTER.to_owned());
        result
    }

    /// Selects a file, in the character's binding too.
    ///
    /// # Errors
    /// The binding cannot be written.
    pub fn select_file(
        &mut self,
        host: &mut dyn StoreHost,
        file_name: String,
    ) -> Result<(), StoreError> {
        self.selected = file_name;
        self.pending_legacy_bare_name = None;
        self.write_binding(host)
    }

    /// Selects by name (with `exact_only`, a name that carries its extension
    /// reaches that file or nothing); an old JSON profile of that name is
    /// migrated by the next load. Whether there was one.
    ///
    /// # Errors
    /// A storage failure.
    pub fn select(
        &mut self,
        host: &mut dyn StoreHost,
        name: Option<&str>,
        exact_only: bool,
    ) -> Result<bool, StoreError> {
        let name = normalize(name);
        if name.is_empty() {
            return Ok(false);
        }
        if ordinal::equals_ignore_case(&name, BY_CHARACTER) {
            self.select_file(host, BY_CHARACTER.to_owned())?;
            return Ok(true);
        }
        if let Some(found) = self.family.resolve_existing(host, &name, exact_only)? {
            self.select_file(host, found)?;
            return Ok(true);
        }
        let bare = self.family.bare_name(&name);
        if self.family.legacy_exists(host, bare)? {
            self.selected = self.family.file_name(bare);
            self.pending_legacy_bare_name = Some(bare.to_owned());
            self.write_binding(host)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Deletes the selected named profile and selects `By char`: the name it
    /// went by, or `None` when `By char` was selected, which stays.
    ///
    /// # Errors
    /// A storage failure.
    pub fn delete(&mut self, host: &mut dyn StoreHost) -> Result<Option<String>, StoreError> {
        if self.is_by_character() {
            return Ok(None);
        }
        let file_name = self.selected.clone();
        let storage = host.storage(Root::Profiles);
        if storage.is_available() {
            storage.delete(&file_name)?;
        }
        self.select_file(host, BY_CHARACTER.to_owned())?;
        self.family.shown_name(host, &file_name).map(Some)
    }

    fn write_binding(&self, host: &mut dyn StoreHost) -> Result<(), StoreError> {
        let current = self.current_file_name();
        self.identity.write_binding(host, |binding| {
            (self.family.name_in_binding)(binding, current);
        })
    }
}
