//! The old JSON documents the profile stores migrate once: reading one
//! (kept aside when it will not read), and the old rosters of names. A
//! document is deleted only after what replaces it was written.

use mosstank_dotnet::text::{casing, ordinal};
use openac_plugin_compat::json::JsonValue;

use crate::profile_store::StoreError;
use crate::recovery::{self, sha256_hex};
use crate::stj::{self, JsonError};
use crate::storage::{Root, StoreHost};

/// The key an old profile of `family` was kept under: by the character's
/// name, or by its own.
pub(crate) fn hashed_key(family: &str, value: &str, by_character: bool) -> String {
    let identity = format!(
        "{}{}",
        if by_character { "char:" } else { "named:" },
        casing::to_upper_invariant(value.trim())
    );
    format!("profiles/{family}/{}.json", sha256_hex(&identity))
}

/// Reads an old document; one that will not read is preserved, said in
/// `recovery_notice`, and reads as nothing.
pub(crate) fn read<T>(
    host: &mut dyn StoreHost,
    recovery_notice: &mut Option<String>,
    family: &str,
    key: &str,
    parse: impl Fn(&str) -> Result<Option<T>, JsonError>,
) -> Option<T> {
    let storage = host.storage(Root::Plugin);
    if !storage.is_available() {
        return None;
    }
    let (text, error) = match storage.read_text(key) {
        Ok(text) => {
            let text = text.filter(|text| !casing::is_white_space_only(text))?;
            match parse(&text) {
                Ok(document) => return document,
                Err(error) => (Some(text), error),
            }
        }
        Err(error) => (None, error),
    };
    let notice = recovery::preserve(host, family, key, text.as_deref(), &error);
    host.log().warn(&notice);
    *recovery_notice = Some(notice);
    None
}

/// A key's last part, whichever way its slashes lean.
pub(crate) fn file_part(key: &str) -> &str {
    key.rfind(['/', '\\']).map_or(key, |at| &key[at + 1..])
}

/// The VTank file of that name and `extension` waiting in the plugin's
/// `imports` (or `exports`) folder.
///
/// # Errors
/// A folder cannot be listed.
pub(crate) fn find_import(
    host: &mut dyn StoreHost,
    name: &str,
    extension: &str,
) -> Result<Option<String>, StoreError> {
    let plugin = host.storage(Root::Plugin);
    let mut candidates = plugin.list("imports")?;
    candidates.extend(plugin.list("exports")?);
    Ok(candidates.into_iter().find(|candidate| {
        let file = file_part(candidate);
        let stem = file.rfind('.').map_or(file, |dot| &file[..dot]);
        ordinal::ends_with_ignore_case(candidate, extension)
            && ordinal::equals_ignore_case(stem, name)
    }))
}

/// Puts an old roster of names away once its profiles were migrated: gone
/// when every one was, else left with the names still to do.
pub(crate) fn finish_roster(
    host: &mut dyn StoreHost,
    key: &str,
    remaining: Vec<String>,
) -> Result<(), StoreError> {
    let plugin = host.storage(Root::Plugin);
    if remaining.is_empty() {
        plugin.delete(key)?;
        return Ok(());
    }
    let document = JsonValue::object([(
        "Names",
        JsonValue::Array(remaining.into_iter().map(JsonValue::String).collect()),
    )]);
    plugin.write_text(key, &stj::write(&document))
}
