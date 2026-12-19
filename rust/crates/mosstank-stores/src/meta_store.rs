//! The meta store: which meta in `mosstank/metas/` is this character's,
//! read and written in the file's own form (MossTank's `.af`, or a `.met`
//! dropped into the folder, which stays a `.met`), named metas, importing a
//! VTank `.met`, and the one-time migration of older JSON metas.

use mosstank_dotnet::text::{casing, ordinal};
use mosstank_formats::af;
use mosstank_formats::met;
use mosstank_formats::meta::{
    MetaAction, MetaActionKind, MetaCondition, MetaConditionKind, MetaProfile, MetaRule,
};
use mosstank_formats::route::{
    ClientPathing, NavigationSettings, Position, RouteJumpDirection, RouteMode, RouteRecallKind,
    RouteWaypoint, RouteWaypointType, SpellLookup,
};
use openac_plugin_compat::json::{self, JsonValue};

use crate::af_store::{self, AfFamily, AfSelection};
use crate::directory::{self, META_FOLDER};
use crate::global_variables::hash as short_hash;
use crate::legacy_json;
use crate::profile_store::StoreError;
use crate::recovery;
use crate::stj::{JsonError, Object};
use crate::storage::{Root, StoreHost};

/// The built-in character meta's name in the picker.
pub const BY_CHARACTER: &str = af_store::BY_CHARACTER;

static FAMILY: AfFamily = AfFamily {
    folder: META_FOLDER,
    dropped_extension: ".met",
    name_may_carry_folder: true,
    legacy_key: legacy_named_key,
    list: directory::list_meta_profiles,
    read_binding: |binding| binding.meta_file_name,
    name_in_binding: |binding, file_name| binding.meta_file_name = Some(file_name),
};

const LEGACY_ROSTER_KEY: &str = "profiles/meta/index.json";

/// A meta's name without the extension it may carry.
#[must_use]
pub fn bare_name(name: &str) -> &str {
    FAMILY.bare_name(name)
}

fn legacy_named_key(name: &str) -> String {
    format!(
        "profiles/meta/named/{}.json",
        short_hash(&casing::to_lower_invariant(name))
    )
}

/// A meta as the C#'s JSON round trip copies it: everything but an
/// embedded route's waypoints, which System.Text.Json does not read back
/// into the getter-only list they live in.
#[must_use]
pub fn json_clone(profile: &MetaProfile) -> MetaProfile {
    fn strip(action: &mut MetaAction) {
        if let Some(route) = &mut action.embedded_route {
            route.waypoints.clear();
        }
        for child in &mut action.children {
            strip(child);
        }
    }
    let mut copy = profile.clone();
    for rule in &mut copy.rules {
        strip(&mut rule.action);
    }
    copy
}

/// How a meta load begins: over already (no file), or reading one.
#[derive(Debug, Clone)]
pub enum MetaLoadStart {
    /// The load is over: this meta.
    Done(MetaProfile),
    /// The file was read; it is parsed next.
    Reading(Box<MetaLoad>),
}

/// A meta's load whose file has been read and is being parsed, a run of
/// rules at a time ([`MetaProfileStore::begin_load`]).
#[derive(Debug, Clone)]
pub struct MetaLoad {
    file_name: String,
    text: String,
    /// The `.met` read under way (an `.af` meta is parsed at the end).
    read: Option<met::MetaRead>,
    result: Option<Result<MetaProfile, String>>,
}

impl MetaLoad {
    /// Parses on through at least `bytes` more of the file (a rule is
    /// never cut); whether the file is read, and the bytes parsed.
    pub fn step(&mut self, spells: Option<&dyn SpellLookup>, bytes: usize) -> (bool, usize) {
        if self.result.is_some() {
            return (true, 0);
        }
        let Some(read) = self.read.as_mut() else {
            return (true, 0);
        };
        let before = read.position();
        self.result = read.step(&self.text, spells, bytes);
        (self.result.is_some(), read.position() - before)
    }

    /// Whether the file is read (an `.af` meta: at the end).
    #[must_use]
    pub fn is_parsed(&self) -> bool {
        self.result.is_some() || self.read.is_none()
    }

    /// The file's length, in bytes.
    #[must_use]
    pub fn byte_len(&self) -> usize {
        self.text.len()
    }
}

/// The meta store (`MossTankMetaProfileStore`).
#[derive(Debug, Clone)]
pub struct MetaProfileStore {
    files: AfSelection,
    roster_swept: bool,
    recovery_notice: Option<String>,
    last_load_key: Option<String>,
    last_load_succeeded: bool,
    last_load_error: Option<String>,
    save_notice: Option<String>,
}

impl Default for MetaProfileStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MetaProfileStore {
    /// A store bound to nobody, `By char` selected.
    #[must_use]
    pub fn new() -> Self {
        Self {
            files: AfSelection::new(&FAMILY),
            roster_swept: false,
            recovery_notice: None,
            last_load_key: None,
            last_load_succeeded: false,
            last_load_error: None,
            save_notice: None,
        }
    }

    /// The selected meta's name.
    ///
    /// # Errors
    /// A storage failure.
    pub fn selected(&self, host: &mut dyn StoreHost) -> Result<String, StoreError> {
        FAMILY.shown_name(host, &self.files.selected)
    }

    /// The selected file's key, as kept (what [`Self::selected`] names).
    #[must_use]
    pub fn selected_key(&self) -> &str {
        &self.files.selected
    }

    /// What was said when a meta had to be preserved.
    #[must_use]
    pub fn recovery_notice(&self) -> Option<&str> {
        self.recovery_notice.as_deref()
    }

    /// The file the last load read, or tried to read.
    #[must_use]
    pub fn last_load_key(&self) -> Option<&str> {
        self.last_load_key.as_deref()
    }

    /// Whether the last load found and read its file.
    #[must_use]
    pub fn last_load_succeeded(&self) -> bool {
        self.last_load_succeeded
    }

    /// Why the last load could not read its file.
    #[must_use]
    pub fn last_load_error(&self) -> Option<&str> {
        self.last_load_error.as_deref()
    }

    /// Why the last save wrote nothing.
    #[must_use]
    pub fn save_notice(&self) -> Option<&str> {
        self.save_notice.as_deref()
    }

    /// The picker's names: `By char`, then every meta by the name that
    /// loads it.
    ///
    /// # Errors
    /// The metas folder cannot be listed.
    pub fn available_names(&self, host: &mut dyn StoreHost) -> Result<Vec<String>, StoreError> {
        FAMILY.available_names(host)
    }

    /// Binds the store to a character on the current world (a partial
    /// identity never replaces an established one). Whether it changed.
    ///
    /// # Errors
    /// The binding file exists but cannot be read: the store is then bound to
    /// nobody and saves nothing until a later call binds it.
    pub fn bind_character(
        &mut self,
        host: &mut dyn StoreHost,
        character_name: Option<&str>,
    ) -> Result<bool, StoreError> {
        self.files.bind_character(host, character_name)
    }

    /// Loads the selected meta in its file's own form (migrating an old JSON
    /// meta first); an empty meta when there is none or it will not read.
    ///
    /// # Errors
    /// A storage failure.
    pub fn load_current(
        &mut self,
        host: &mut dyn StoreHost,
        spells: Option<&dyn SpellLookup>,
    ) -> Result<MetaProfile, StoreError> {
        match self.begin_load(host)? {
            MetaLoadStart::Done(profile) => Ok(profile),
            MetaLoadStart::Reading(load) => Ok(self.finish_load(host, *load, spells)),
        }
    }

    /// The first part of [`Self::load_current`]: the file is found and
    /// read, and waits to be parsed ([`MetaLoad::step`]) and taken
    /// ([`Self::finish_load`]); a load with no file is over here.
    ///
    /// # Errors
    /// A storage failure.
    pub fn begin_load(&mut self, host: &mut dyn StoreHost) -> Result<MetaLoadStart, StoreError> {
        self.files.begin_load();
        let begun = self.begin_selected(host);
        if begun.is_err() {
            // The file may only be held by another program for a moment: a
            // save leaves it alone.
            self.files.load_failed(false);
        }
        begun
    }

    fn begin_selected(&mut self, host: &mut dyn StoreHost) -> Result<MetaLoadStart, StoreError> {
        self.sweep_legacy_roster_if_needed(host)?;
        self.migrate_legacy_if_needed(host)?;
        let file_name = self.current_file_name();
        self.last_load_key = Some(file_name.clone());
        self.last_load_succeeded = false;
        self.last_load_error = None;
        let text = {
            let storage = host.storage(Root::Profiles);
            if storage.is_available() {
                storage.read_text(&file_name)?
            } else {
                None
            }
        };
        let Some(text) = text else {
            return Ok(MetaLoadStart::Done(MetaProfile::default()));
        };
        let read = FAMILY.is_dropped(&file_name).then(met::MetaRead::new);
        Ok(MetaLoadStart::Reading(Box::new(MetaLoad {
            file_name,
            text,
            read,
            result: None,
        })))
    }

    /// The last part of [`Self::load_current`]: the meta, or an empty one
    /// when the file would not read (preserved and said).
    pub fn finish_load(
        &mut self,
        host: &mut dyn StoreHost,
        mut load: MetaLoad,
        spells: Option<&dyn SpellLookup>,
    ) -> MetaProfile {
        while !load.step(spells, usize::MAX).0 {}
        let MetaLoad {
            file_name,
            text,
            result,
            ..
        } = load;
        let loaded = result.unwrap_or_else(|| af::try_load_meta(&text, spells));
        match loaded {
            Ok(profile) => {
                self.last_load_succeeded = true;
                profile
            }
            Err(error) => {
                let preserved =
                    recovery::preserve_reporting(host, "meta", &file_name, Some(&text), &error);
                host.log().warn(&preserved.notice);
                self.recovery_notice = Some(preserved.notice);
                self.files.load_failed(preserved.kept);
                self.last_load_error = Some(error);
                MetaProfile::default()
            }
        }
    }

    /// Writes the meta back to the file it was loaded from, in that file's
    /// own form; false, with [`Self::save_notice`] saying why, when nothing
    /// was written.
    pub fn save_current(&mut self, host: &mut dyn StoreHost, profile: &MetaProfile) -> bool {
        self.save_notice = None;
        if self.files.files_under_nobody() {
            return false;
        }
        let file_name = self.current_file_name();
        if self.files.is_unreadable() {
            let shown = FAMILY
                .shown_name(host, &file_name)
                .unwrap_or_else(|_| file_name.clone());
            self.save_notice = Some(format!(
                "Meta profile {shown} was NOT saved: the file could not be read and was left as it is."
            ));
            return false;
        }
        self.save_to(host, &file_name, profile).is_ok()
    }

    /// Selects a meta by name (with `exact_only`, a name that carries its
    /// extension reaches that file or nothing); an old JSON meta of that
    /// name is migrated by the next load. Whether there was one.
    ///
    /// # Errors
    /// A storage failure.
    pub fn select(
        &mut self,
        host: &mut dyn StoreHost,
        name: Option<&str>,
        exact_only: bool,
    ) -> Result<bool, StoreError> {
        self.files.select(host, name, exact_only)
    }

    /// Whether a meta of that name exists (or an old JSON meta).
    ///
    /// # Errors
    /// A storage failure.
    pub fn exists(&self, host: &mut dyn StoreHost, name: Option<&str>) -> Result<bool, StoreError> {
        FAMILY.exists(host, name)
    }

    /// Writes a meta under a new name (a bare name as a `.met`) and selects
    /// it. The notice says what happened.
    ///
    /// # Errors
    /// A storage failure.
    pub fn create(
        &mut self,
        host: &mut dyn StoreHost,
        name: Option<&str>,
        copy_current: bool,
        current: &MetaProfile,
    ) -> Result<(bool, String), StoreError> {
        let normalized = af_store::normalize(name);
        let length = openac_plugin_compat::text::utf16::len(&normalized);
        if !(1..=64).contains(&length) || ordinal::equals_ignore_case(&normalized, BY_CHARACTER) {
            return Ok((
                false,
                "Enter a unique Meta profile name (1-64 characters).".to_owned(),
            ));
        }
        let file_name = FAMILY.new_file_name(&normalized);
        let document = if copy_current {
            json_clone(current)
        } else {
            MetaProfile::default()
        };
        if let Err(notice) = self.save_to(host, &file_name, &document) {
            return Ok((false, notice));
        }
        self.files.select_file(host, file_name.clone())?;
        let shown = FAMILY.shown_name(host, &file_name)?;
        Ok((
            true,
            if copy_current {
                format!("Copied Meta profile to {shown}.")
            } else {
                format!("Created Meta profile {shown}.")
            },
        ))
    }

    /// Whether a VTank `.met` of this name waits in imports or exports.
    ///
    /// # Errors
    /// A storage failure.
    pub fn legacy_import_exists(
        &self,
        host: &mut dyn StoreHost,
        name: Option<&str>,
    ) -> Result<bool, StoreError> {
        let normalized = af_store::normalize(name);
        Ok(host.storage(Root::Plugin).is_available()
            && !normalized.is_empty()
            && legacy_json::find_import(host, &normalized, ".met")?.is_some())
    }

    /// Imports a VTank `.met` from the plugin's `imports` (or `exports`)
    /// folder as a meta of that name and selects it: the meta read and the
    /// notice.
    ///
    /// # Errors
    /// A storage failure.
    pub fn try_import_legacy(
        &mut self,
        host: &mut dyn StoreHost,
        name: Option<&str>,
        spells: Option<&dyn SpellLookup>,
    ) -> Result<(bool, MetaProfile, String), StoreError> {
        let normalized = af_store::normalize(name);
        if !host.storage(Root::Plugin).is_available() || normalized.is_empty() {
            return Ok((
                false,
                MetaProfile::default(),
                "Legacy Meta storage is unavailable.".to_owned(),
            ));
        }
        let key = legacy_json::find_import(host, &normalized, ".met")?;
        let source = match &key {
            Some(key) => host.storage(Root::Plugin).read_text(key)?,
            None => None,
        };
        let Some(source) = source.filter(|text| !casing::is_white_space_only(text)) else {
            return Ok((
                false,
                MetaProfile::default(),
                format!("VTank Meta file '{normalized}.met' was not found in imports."),
            ));
        };
        let profile = match met::try_load(&source, spells) {
            Ok(profile) => profile,
            Err(error) => {
                let key = key.unwrap_or_default();
                let file = legacy_json::file_part(&key);
                return Ok((
                    false,
                    MetaProfile::default(),
                    format!("Could not import {file}: {error}"),
                ));
            }
        };
        let file_name = FAMILY.file_name(&normalized);
        if let Err(notice) = self.save_to(host, &file_name, &profile) {
            return Ok((false, profile, notice));
        }
        self.files.select_file(host, file_name.clone())?;
        let shown = FAMILY.shown_name(host, &file_name)?;
        Ok((
            true,
            profile,
            format!("Imported VTank Meta profile {shown}."),
        ))
    }

    /// Deletes the selected named meta; `By char` comes next.
    ///
    /// # Errors
    /// A storage failure.
    pub fn delete(&mut self, host: &mut dyn StoreHost) -> Result<(bool, String), StoreError> {
        Ok(match self.files.delete(host)? {
            Some(shown) => (true, format!("Deleted Meta profile {shown}.")),
            None => (
                false,
                "'By char' is the built-in Meta profile and cannot be deleted.".to_owned(),
            ),
        })
    }

    /// Saves an empty meta over the selected one, and returns it.
    pub fn clear_current(&mut self, host: &mut dyn StoreHost) -> MetaProfile {
        let empty = MetaProfile::default();
        self.files.allow_clearing();
        self.save_current(host, &empty);
        empty
    }

    // ---- Legacy JSON -> .af ------------------------------------------------

    fn sweep_legacy_roster_if_needed(
        &mut self,
        host: &mut dyn StoreHost,
    ) -> Result<(), StoreError> {
        if self.roster_swept {
            return Ok(());
        }
        self.roster_swept = true;
        if !host.storage(Root::Plugin).is_available() {
            return Ok(());
        }
        let names = self.read_roster_names(host);
        let Some(names) = names.filter(|names| !names.is_empty()) else {
            return Ok(());
        };
        let mut remaining: Vec<String> = Vec::new();
        let mut migrated = 0;
        for raw in names {
            let name = raw.as_deref().unwrap_or_default().trim().to_owned();
            if name.is_empty() || ordinal::equals_ignore_case(&name, BY_CHARACTER) {
                continue; // a stale row; dropped rather than looped on.
            }
            let legacy_key = legacy_named_key(&name);
            let Some(legacy) = self.read_legacy_json(host, &legacy_key) else {
                continue;
            };
            let bare = if ordinal::ends_with_ignore_case(&name, ".af") {
                name.clone()
            } else {
                format!("{name}.af")
            };
            let file_name = format!("{META_FOLDER}/{bare}");
            let storage = host.storage(Root::Profiles);
            if (!storage.is_available() || storage.read_text(&file_name)?.is_none())
                && let Err(notice) = self.save_to(host, &file_name, &legacy)
            {
                // A switched-off rule cannot go into the file, or it cannot be
                // written: the row is kept so this can be tried again.
                host.log().warn(&format!(
                    "MossTank could not sweep legacy Meta profile '{name}': {notice}"
                ));
                remaining.push(name);
                continue;
            }
            host.storage(Root::Plugin).delete(&legacy_key)?;
            migrated += 1;
        }
        if migrated == 0 {
            return Ok(());
        }
        legacy_json::finish_roster(host, LEGACY_ROSTER_KEY, remaining)?;
        host.log().warn(&format!(
            "Migrated {migrated} legacy MossTank named Meta profile(s) from the old roster."
        ));
        Ok(())
    }

    fn read_roster_names(&mut self, host: &mut dyn StoreHost) -> Option<Vec<Option<String>>> {
        legacy_json::read(
            host,
            &mut self.recovery_notice,
            "meta",
            LEGACY_ROSTER_KEY,
            read_roster,
        )
    }

    fn migrate_legacy_if_needed(&mut self, host: &mut dyn StoreHost) -> Result<(), StoreError> {
        let file_name = self.current_file_name();
        let storage = host.storage(Root::Profiles);
        if !storage.is_available() || storage.read_text(&file_name)?.is_some() {
            self.files.pending_legacy_bare_name = None;
            return Ok(());
        }
        let legacy_key = match &self.files.pending_legacy_bare_name {
            Some(bare) if !bare.is_empty() => legacy_named_key(bare),
            _ => format!(
                "profiles/meta/by-character/{}.json",
                short_hash(&casing::to_lower_invariant(&self.files.identity.character))
            ),
        };
        let Some(legacy) = self.read_legacy_json(host, &legacy_key) else {
            self.files.pending_legacy_bare_name = None;
            return Ok(());
        };
        if let Err(notice) = self.save_to(host, &file_name, &legacy) {
            // A switched-off rule blocks the migration rather than being
            // dropped: the JSON stays until it is resolved.
            host.log().warn(&format!(
                "MossTank could not migrate legacy Meta profile: {notice}"
            ));
            self.files.pending_legacy_bare_name = None;
            return Ok(());
        }
        let plugin = host.storage(Root::Plugin);
        if plugin.is_available() {
            plugin.delete(&legacy_key)?;
        }
        self.files.pending_legacy_bare_name = None;
        host.log().warn(&format!(
            "Migrated legacy MossTank Meta profile '{legacy_key}' to '{file_name}'."
        ));
        Ok(())
    }

    fn read_legacy_json(&mut self, host: &mut dyn StoreHost, key: &str) -> Option<MetaProfile> {
        let storage = host.storage(Root::Plugin);
        if !storage.is_available() {
            return None;
        }
        let failed = match storage.read_text(key) {
            Ok(text) => {
                let text = text.filter(|text| !casing::is_white_space_only(text))?;
                match read_legacy_meta(&text) {
                    Ok(profile) => return profile,
                    Err(error) => (Some(text), error),
                }
            }
            Err(error) => (None, error),
        };
        let notice = recovery::preserve(host, "meta", key, failed.0.as_deref(), &failed.1);
        host.log().error(&notice);
        self.recovery_notice = Some(notice);
        None
    }

    /// Writes a meta in its file's own form with the file's line breaks; a
    /// meta the form cannot hold is not written, and the notice says why.
    fn save_to(
        &mut self,
        host: &mut dyn StoreHost,
        file_name: &str,
        profile: &MetaProfile,
    ) -> Result<(), String> {
        let text = if FAMILY.is_dropped(file_name) {
            met::save(profile)
        } else {
            af::save_meta(profile, false)
        };
        let text = match text {
            Ok(text) => text,
            Err(error) => {
                let notice = format!("Meta profile '{file_name}' was NOT saved: {error}");
                host.log().warn(&notice);
                self.save_notice = Some(notice.clone());
                return Err(notice);
            }
        };
        if !host.storage(Root::Profiles).is_available() {
            let notice = "VTank Meta storage is unavailable.".to_owned();
            self.save_notice = Some(notice.clone());
            return Err(notice);
        }
        if let Err(error) = af_store::write_keeping_line_breaks(host, file_name, &text) {
            let notice = format!("Meta profile '{file_name}' could not be saved: {error}");
            host.log().warn(&notice);
            self.save_notice = Some(notice.clone());
            return Err(notice);
        }
        self.files.written(file_name);
        self.save_notice = None;
        Ok(())
    }

    // ---- File naming and storage -------------------------------------------

    /// The selected meta's key (`By char` names the character's own `.af`).
    #[must_use]
    pub fn current_file_name(&self) -> String {
        self.files.current_file_name()
    }
}

fn read_roster(text: &str) -> Result<Option<Vec<Option<String>>>, JsonError> {
    let document = json::parse(text).map_err(|error| error.to_string())?;
    let Some(o) = Object::of(&document, "$", "LegacyRosterDocument")? else {
        return Ok(None);
    };
    o.strings("Names")
}

/// An enum number this build has no member for (register row STORE-5).
fn unknown(path: &str, number: i32) -> JsonError {
    format!("The JSON value could not be converted to an enum: {number} at {path}")
}

fn read_condition(o: &Object<'_>) -> Result<MetaCondition, JsonError> {
    let number = o.int("Kind", 1)?;
    let kind = usize::try_from(number)
        .ok()
        .and_then(|index| MetaConditionKind::ALL.get(index).copied())
        .ok_or_else(|| unknown("Condition.Kind", number))?;
    let children = match o.objects("Children", Some(Vec::new()), "MetaCondition")? {
        None => Vec::new(),
        Some(items) => items
            .iter()
            .flatten()
            .map(read_condition)
            .collect::<Result<_, _>>()?,
    };
    Ok(MetaCondition {
        kind,
        text: o.string("Text", "")?.unwrap_or_default(),
        secondary_text: o.string("SecondaryText", "")?.unwrap_or_default(),
        number: o.double("Number", 0.0)?,
        secondary_number: o.double("SecondaryNumber", 0.0)?,
        tertiary_number: o.double("TertiaryNumber", 0.0)?,
        children,
    })
}

fn read_position(value: Option<&JsonValue>, path: &str) -> Result<Position, JsonError> {
    let Some(value) = value else {
        return Ok(Position::default());
    };
    let Some(o) = Object::of(value, path, "PluginNavigationPosition")? else {
        return Err(format!(
            "The JSON value could not be converted to PluginNavigationPosition. Path: {path}"
        ));
    };
    Ok(Position {
        cell_id: o.uint("CellId", 0)?,
        east_west: o.double("EastWest", 0.0)?,
        north_south: o.double("NorthSouth", 0.0)?,
        elevation: o.double("Elevation", 0.0)?,
        heading_degrees: o.float("HeadingDegrees", 0.0)?,
        is_outdoor: o.bool("IsOutdoor", false)?,
    })
}

/// An embedded route as System.Text.Json reads `NavigationSettings`: its
/// waypoints live in a getter-only list, so they are not read back.
fn read_route(o: &Object<'_>) -> Result<NavigationSettings, JsonError> {
    let defaults = NavigationSettings::default();
    let mode = match o.int("Mode", 0)? {
        0 => RouteMode::Circular,
        1 => RouteMode::Linear,
        2 => RouteMode::Target,
        3 => RouteMode::Once,
        other => return Err(unknown("EmbeddedRoute.Mode", other)),
    };
    let client_pathing = match o.int("ClientPathing", 1)? {
        0 => ClientPathing::Never,
        1 => ClientPathing::WhenStuck,
        2 => ClientPathing::Always,
        other => return Err(unknown("EmbeddedRoute.ClientPathing", other)),
    };
    // Read for their kind only: System.Text.Json does not set the getter-only
    // list they live in, so an embedded route comes back without them.
    if let Some(items) = o.objects("Waypoints", Some(Vec::new()), "RouteWaypoint")? {
        for item in items.iter().flatten() {
            read_waypoint(item)?;
        }
    }
    Ok(NavigationSettings {
        show_nav_lines: o.bool("ShowNavLines", false)?,
        enabled: o.bool("Enabled", false)?,
        priority: o.bool("Priority", false)?,
        mode,
        minimum_distance_meters: o
            .double("MinimumDistanceMeters", defaults.minimum_distance_meters)?,
        maximum_distance_meters: o
            .double("MaximumDistanceMeters", defaults.maximum_distance_meters)?,
        portal_use_distance_meters: o.double(
            "PortalUseDistanceMeters",
            defaults.portal_use_distance_meters,
        )?,
        follow_target_object_id: o.uint("FollowTargetObjectId", 0)?,
        follow_target_name: o.string("FollowTargetName", "")?.unwrap_or_default(),
        follow_around_corners: o.bool("FollowAroundCorners", true)?,
        client_pathing,
        open_doors: o.bool("OpenDoors", false)?,
        door_identify_range_meters: o.double(
            "DoorIdentifyRangeMeters",
            defaults.door_identify_range_meters,
        )?,
        door_open_range_meters: o.double("DoorOpenRangeMeters", defaults.door_open_range_meters)?,
        door_lockpick_excess_threshold: o.int(
            "DoorLockpickExcessThreshold",
            defaults.door_lockpick_excess_threshold,
        )?,
        jump_attempts: o.int("JumpAttempts", defaults.jump_attempts)?,
        waypoints: Vec::new(),
    })
}

fn read_waypoint(o: &Object<'_>) -> Result<RouteWaypoint, JsonError> {
    let kind_number = o.int("Type", 0)?;
    let recall_number = o.int("Recall", 0)?;
    let direction_number = o.int("JumpDirection", 0)?;
    Ok(RouteWaypoint {
        kind: RouteWaypointType::from_i32(kind_number)
            .ok_or_else(|| unknown("Waypoints.Type", kind_number))?,
        position: read_position(o.get("Position"), "Position")?,
        reference_position: read_position(o.get("ReferencePosition"), "ReferencePosition")?,
        object_id: o.uint("ObjectId", 0)?,
        object_name: o.string("ObjectName", "")?.unwrap_or_default(),
        legacy_object_class: o.int("LegacyObjectClass", 0)?,
        legacy_reference_valid: o.bool("LegacyReferenceValid", true)?,
        text: o.string("Text", "")?.unwrap_or_default(),
        duration_milliseconds: o.int("DurationMilliseconds", 5000)?,
        recall: usize::try_from(recall_number)
            .ok()
            .and_then(|index| RouteRecallKind::ALL.get(index).copied())
            .ok_or_else(|| unknown("Waypoints.Recall", recall_number))?,
        recall_spell_id: o.uint("RecallSpellId", 0)?,
        recall_spell_name: o.string("RecallSpellName", "")?.unwrap_or_default(),
        jump_heading_degrees: o.double("JumpHeadingDegrees", 0.0)?,
        jump_hold_shift: o.bool("JumpHoldShift", false)?,
        jump_charge_milliseconds: o.int("JumpChargeMilliseconds", 1000)?,
        jump_direction: match direction_number {
            0 => RouteJumpDirection::Forward,
            1 => RouteJumpDirection::StrafeLeft,
            2 => RouteJumpDirection::StrafeRight,
            3 => RouteJumpDirection::Backward,
            other => return Err(unknown("Waypoints.JumpDirection", other)),
        },
    })
}

fn read_action(o: &Object<'_>) -> Result<MetaAction, JsonError> {
    let number = o.int("Kind", 0)?;
    let kind = usize::try_from(number)
        .ok()
        .and_then(|index| MetaActionKind::ALL.get(index).copied())
        .ok_or_else(|| unknown("Action.Kind", number))?;
    let children = match o.objects("Children", Some(Vec::new()), "MetaAction")? {
        None => Vec::new(),
        Some(items) => items
            .iter()
            .flatten()
            .map(read_action)
            .collect::<Result<_, _>>()?,
    };
    let embedded_route = match o.get("EmbeddedRoute") {
        None => None,
        Some(value) => match Object::of(value, "EmbeddedRoute", "NavigationSettings")? {
            None => None,
            Some(route) => Some(Box::new(read_route(&route)?)),
        },
    };
    Ok(MetaAction {
        kind,
        text: o.string("Text", "")?.unwrap_or_default(),
        secondary_text: o.string("SecondaryText", "")?.unwrap_or_default(),
        number: o.double("Number", 0.0)?,
        secondary_number: o.double("SecondaryNumber", 0.0)?,
        children,
        embedded_route,
    })
}

/// An old JSON meta (the C#'s `MetaProfile` as System.Text.Json reads it).
fn read_legacy_meta(text: &str) -> Result<Option<MetaProfile>, JsonError> {
    let document = json::parse(text).map_err(|error| error.to_string())?;
    let Some(o) = Object::of(&document, "$", "MetaProfile")? else {
        return Ok(None);
    };
    let mut rules = Vec::new();
    if let Some(items) = o.objects("Rules", Some(Vec::new()), "MetaRule")? {
        for item in items.iter().flatten() {
            if let Some(id) = item.get("Id")
                && !matches!(id, JsonValue::String(_))
            {
                return Err(
                    "The JSON value could not be converted to System.Guid. Path: $.Rules.Id"
                        .to_owned(),
                );
            }
            let condition = match item.get("Condition") {
                None => MetaCondition::always(),
                Some(value) => match Object::of(value, "Condition", "MetaCondition")? {
                    // A null condition would throw when run (register row
                    // STORE-5); it reads as the default.
                    None => MetaCondition::always(),
                    Some(condition) => read_condition(&condition)?,
                },
            };
            let action = match item.get("Action") {
                None => MetaAction::default(),
                Some(value) => match Object::of(value, "Action", "MetaAction")? {
                    None => MetaAction::default(),
                    Some(action) => read_action(&action)?,
                },
            };
            rules.push(MetaRule {
                state: item
                    .string("State", mosstank_formats::meta::DEFAULT_STATE)?
                    .unwrap_or_default(),
                condition,
                action,
                enabled: item.bool("Enabled", true)?,
            });
        }
    }
    Ok(Some(MetaProfile { rules }))
}
