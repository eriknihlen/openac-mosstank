//! An open loot profile: its file, what was last saved, and the undo
//! history. Reading and writing go through mosstank-formats, the plugin's
//! own reader and writer, so a saved file is one the plugin reads back to
//! the same rules.

use std::path::{Path, PathBuf};

use mosstank_formats::utl::{self, LootRule, VtankLootProfile, VtankSalvageCombineSettings};

const UNDO_LIMIT: usize = 200;
const BOM: &str = "\u{FEFF}";

/// One open profile.
#[derive(Debug)]
pub struct Document {
    /// Where it is saved; `None` until it is.
    pub path: Option<PathBuf>,
    /// The profile being edited.
    pub profile: VtankLootProfile,
    saved: VtankLootProfile,
    /// The file carried MossTank's expression block: it is written back.
    had_expressions: bool,
    /// The file started with a byte-order mark: it is written back.
    had_bom: bool,
    /// The encoding the file was read in, and is written back in.
    encoding: Encoding,
    undo: Vec<VtankLootProfile>,
    redo: Vec<VtankLootProfile>,
    /// The state the next change is undone to.
    checkpoint: VtankLootProfile,
}

impl Default for Document {
    fn default() -> Self {
        Self::from_profile(None, VtankLootProfile::default(), false, false)
    }
}

/// How a profile file is encoded. The plugin's host reads a profile the way
/// .NET's `File.ReadAllText` does: a UTF-16 or UTF-32 byte-order mark picks
/// that encoding, anything else is UTF-8.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Encoding {
    #[default]
    Utf8,
    Utf16 {
        big_endian: bool,
    },
    Utf32 {
        big_endian: bool,
    },
}

/// A file's bytes as text, and the encoding they were in. A UTF-16 or
/// UTF-32 byte-order mark is kept in the text as U+FEFF, as a UTF-8 one is.
fn read_text(bytes: &[u8]) -> (String, Encoding) {
    fn units16(bytes: &[u8], big_endian: bool) -> String {
        let units: Vec<u16> = bytes
            .chunks(2)
            .map(|pair| {
                let pair = [pair[0], pair.get(1).copied().unwrap_or(0)];
                if big_endian {
                    u16::from_be_bytes(pair)
                } else {
                    u16::from_le_bytes(pair)
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    }
    fn units32(bytes: &[u8], big_endian: bool) -> String {
        bytes
            .chunks(4)
            .map(|chunk| {
                let mut quad = [0_u8; 4];
                quad[..chunk.len()].copy_from_slice(chunk);
                let value = if big_endian {
                    u32::from_be_bytes(quad)
                } else {
                    u32::from_le_bytes(quad)
                };
                char::from_u32(value).unwrap_or(char::REPLACEMENT_CHARACTER)
            })
            .collect()
    }
    let (text, encoding) = match bytes {
        [0xFF, 0xFE, 0, 0, rest @ ..] => {
            (units32(rest, false), Encoding::Utf32 { big_endian: false })
        }
        [0, 0, 0xFE, 0xFF, rest @ ..] => {
            (units32(rest, true), Encoding::Utf32 { big_endian: true })
        }
        [0xEF, 0xBB, 0xBF, ..] => return (decode(bytes), Encoding::Utf8),
        [0xFF, 0xFE, rest @ ..] => (units16(rest, false), Encoding::Utf16 { big_endian: false }),
        [0xFE, 0xFF, rest @ ..] => (units16(rest, true), Encoding::Utf16 { big_endian: true }),
        _ => return (decode(bytes), Encoding::Utf8),
    };
    (format!("{BOM}{text}"), encoding)
}

/// Text in `encoding` (its byte-order mark is in the text, if it has one).
fn encode(text: &str, encoding: Encoding) -> Vec<u8> {
    match encoding {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf16 { big_endian } => text
            .encode_utf16()
            .flat_map(|unit| {
                if big_endian {
                    unit.to_be_bytes()
                } else {
                    unit.to_le_bytes()
                }
            })
            .collect(),
        Encoding::Utf32 { big_endian } => text
            .chars()
            .flat_map(|ch| {
                if big_endian {
                    u32::from(ch).to_be_bytes()
                } else {
                    u32::from(ch).to_le_bytes()
                }
            })
            .collect(),
    }
}

/// Bytes as text: UTF-8 wherever they are, and Windows-1252 (what an old
/// editor on a western Windows wrote) only for the bytes that are not. One
/// stray byte so leaves the rest of the file as it was written, instead of
/// turning every UTF-8 "é" into "Ã©".
fn decode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        text.push_str(chunk.valid());
        text.extend(chunk.invalid().iter().map(|&byte| windows_1252(byte)));
    }
    text
}

fn windows_1252(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž',
        '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}',
        'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9F => HIGH[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

impl Document {
    fn from_profile(
        path: Option<PathBuf>,
        profile: VtankLootProfile,
        had_expressions: bool,
        had_bom: bool,
    ) -> Self {
        Self {
            path,
            saved: profile.clone(),
            checkpoint: profile.clone(),
            profile,
            had_expressions,
            had_bom,
            encoding: Encoding::default(),
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// A profile read from text.
    ///
    /// # Errors
    /// Why the text is not a loot profile (the plugin's own words).
    pub fn parse(path: Option<PathBuf>, text: &str) -> Result<Self, String> {
        let had_bom = text.starts_with(BOM);
        let text = text.strip_prefix(BOM).unwrap_or(text);
        let mut profile = utl::try_read(Some(text))?;
        let had_expressions = profile
            .unknown_blocks
            .iter()
            .any(|block| block.kind == utl::MOSSTANK_RULES_BLOCK_TYPE);
        utl::apply_mosstank_expressions(&mut profile);
        Ok(Self::from_profile(path, profile, had_expressions, had_bom))
    }

    /// The profile in a file.
    ///
    /// # Errors
    /// The file does not read, or is not a loot profile.
    pub fn open(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let (text, encoding) = read_text(&bytes);
        let mut document = Self::parse(Some(path.to_owned()), &text)?;
        document.encoding = encoding;
        Ok(document)
    }

    /// What can be saved of a damaged profile file: the rules read before
    /// the damage, as a new, unsaved profile (so saving never overwrites
    /// the original), with why the rest did not read. `None` when not one
    /// rule reads.
    #[must_use]
    pub fn recover(path: &Path) -> Option<(Self, String)> {
        let (text, _) = read_text(&std::fs::read(path).ok()?);
        let text = text.strip_prefix(BOM).unwrap_or(&text);
        let read = utl::read_allowing_partial(Some(text));
        if read.is_complete || read.profile.rules.is_empty() {
            return None;
        }
        let mut profile = read.profile;
        utl::apply_mosstank_expressions(&mut profile);
        let mut document = Self::from_profile(None, VtankLootProfile::default(), false, false);
        document.profile = profile;
        Some((document, read.error))
    }

    /// The file's text as it would be saved now.
    #[must_use]
    pub fn text(&self) -> String {
        let mut profile = self.profile.clone();
        if self.had_expressions || profile.rules.iter().any(uses_expression) {
            utl::attach_mosstank_expressions(&mut profile);
        }
        let text = utl::write(&profile);
        if self.had_bom {
            format!("{BOM}{text}")
        } else {
            text
        }
    }

    /// Saves to `path` (written beside it first, then moved over it, so a
    /// failed write leaves the old file whole).
    ///
    /// A file read as UTF-16 or UTF-32 is written back in that encoding,
    /// with its byte-order mark, which MossTank reads the same way. Any
    /// other file is written as UTF-8, even when it held Windows-1252 bytes:
    /// MossTank and VTank read it as UTF-8, a lone Windows-1252 byte as "�".
    /// Saved as UTF-8, the character the editor read from that byte is the
    /// one they read; written back as the byte, it would stay "�" to them.
    ///
    /// # Errors
    /// The file could not be written.
    pub fn save_to(&mut self, path: &Path) -> Result<(), String> {
        let bytes = encode(&self.text(), self.encoding);
        let temporary = path.with_extension("utl.saving");
        std::fs::write(&temporary, bytes)
            .and_then(|()| std::fs::rename(&temporary, path))
            .map_err(|error| {
                let _ = std::fs::remove_file(&temporary);
                format!("{}: {error}", path.display())
            })?;
        self.path = Some(path.to_owned());
        self.saved = self.profile.clone();
        Ok(())
    }

    /// There are changes since the last save (or the open).
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.profile != self.saved
    }

    /// The file's name, or "Untitled".
    #[must_use]
    pub fn title(&self) -> String {
        self.path.as_deref().and_then(Path::file_name).map_or_else(
            || "Untitled".to_owned(),
            |name| name.to_string_lossy().into_owned(),
        )
    }

    /// Records the changes made since the last checkpoint as one undo step
    /// (nothing when there are none); whether there were.
    pub fn checkpoint(&mut self) -> bool {
        if self.profile == self.checkpoint {
            return false;
        }
        let previous = std::mem::replace(&mut self.checkpoint, self.profile.clone());
        self.undo.push(previous);
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }

    /// Undoes the last step; false when there is none.
    pub fn undo(&mut self) -> bool {
        let _ = self.checkpoint();
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        let current = std::mem::replace(&mut self.profile, previous);
        self.redo.push(current);
        self.checkpoint = self.profile.clone();
        true
    }

    /// Redoes the last undone step; false when there is none.
    pub fn redo(&mut self) -> bool {
        let _ = self.checkpoint();
        let Some(next) = self.redo.pop() else {
            return false;
        };
        let current = std::mem::replace(&mut self.profile, next);
        self.undo.push(current);
        self.checkpoint = self.profile.clone();
        true
    }

    /// Whether [`Self::undo`] has a step.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() || self.profile != self.checkpoint
    }

    /// Whether [`Self::redo`] has a step.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

/// The rule is decided by a MossTank expression rather than VTank
/// requirements.
#[must_use]
pub fn uses_expression(rule: &LootRule) -> bool {
    !rule.has_imported_requirements && rule.vtank_requirements.is_empty()
}

/// A new rule that always matches until requirements are added.
#[must_use]
pub fn new_rule(name: &str) -> LootRule {
    let mut rule = LootRule::named(name, "*");
    rule.has_imported_requirements = true;
    rule
}

const HEADER_ONE_RULE: &str = "UTL\r\n1\r\n1\r\n";

/// A rule as clipboard text: the bare rule record VTClassic's own editor
/// copies (so a rule pastes between the two), or, for a rule decided by a
/// MossTank expression, a whole profile carrying it.
#[must_use]
pub fn rule_to_clipboard(rule: &LootRule) -> String {
    let text = rules_to_text(std::slice::from_ref(rule));
    if uses_expression(rule) {
        return text;
    }
    let empty = rules_to_text(&[]);
    // The text after the rules is the same with or without them.
    let tail = &empty["UTL\r\n1\r\n0\r\n".len()..];
    text.strip_prefix(HEADER_ONE_RULE)
        .and_then(|rest| rest.strip_suffix(tail))
        .map_or(text.clone(), str::to_owned)
}

/// Rules as profile text.
#[must_use]
pub fn rules_to_text(rules: &[LootRule]) -> String {
    let mut profile = VtankLootProfile {
        rules: rules.to_vec(),
        ..VtankLootProfile::default()
    };
    if rules.iter().any(uses_expression) {
        utl::attach_mosstank_expressions(&mut profile);
    }
    utl::write(&profile)
}

/// The rules in clipboard text: a whole profile, or one bare rule record
/// as VTClassic's editor copies it.
#[must_use]
pub fn rules_from_clipboard(text: &str) -> Option<Vec<LootRule>> {
    let text = utl::normalize_payload(text.trim_start_matches(BOM));
    if text.starts_with("UTL\r\n") {
        return utl::try_parse_rules(Some(&text));
    }
    let profile = utl::try_read(Some(&format!("{HEADER_ONE_RULE}{text}"))).ok()?;
    (profile.rules.len() == 1).then_some(profile.rules)
}

/// The salvage-combine settings as VTClassic's combine-ranges file
/// (`.ucr`): the salvage block's own text.
#[must_use]
pub fn salvage_to_ucr(settings: &VtankSalvageCombineSettings) -> String {
    let text = utl::write_parts(&[], settings, &[]);
    let start = "UTL\r\n1\r\n0\r\nSalvageCombine\r\n";
    text.strip_prefix(start)
        .and_then(|rest| rest.split_once("\r\n"))
        .map_or(text.clone(), |(_, block)| block.to_owned())
}

/// The salvage-combine settings in a combine-ranges file.
///
/// # Errors
/// The text is not a salvage block.
pub fn salvage_from_ucr(text: &str) -> Result<VtankSalvageCombineSettings, String> {
    let mut block = utl::normalize_payload(text.trim_start_matches(BOM));
    if !block.ends_with("\r\n") {
        block.push_str("\r\n");
    }
    let length = block.encode_utf16().count();
    let profile = utl::try_read(Some(&format!(
        "UTL\r\n1\r\n0\r\nSalvageCombine\r\n{length}\r\n{block}"
    )))?;
    Ok(profile.salvage_combine)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stray_byte_does_not_change_how_the_rest_is_read() {
        // UTF-8 "é", then a lone Windows-1252 "é" (0xE9).
        let bytes = b"Caf\xC3\xA9 \xE9t\xE9";
        assert_eq!(decode(bytes), "Café été");
        assert_eq!(decode("Café".as_bytes()), "Café");
        assert_eq!(decode(b"\x80 \x9D"), "€ \u{9D}");
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../tests/AcDream.Plugins.MossTank.Tests/Fixtures")
            .join(name)
    }

    #[test]
    fn every_fixture_saves_back_to_the_same_text() {
        for name in [
            "vtank/loot-a.utl",
            "vtank/loot-b.utl",
            "vtank/loot-c.utl",
            "vt-proof/vt-proof-loot.utl",
        ] {
            let path = fixture(name);
            let original = decode(&std::fs::read(&path).expect("fixture"));
            let document = Document::open(&path).expect(name);
            assert!(!document.is_dirty());
            let saved = document.text();
            let again = Document::parse(None, &saved).expect("saved text reads");
            assert_eq!(again.profile, document.profile, "{name}");
            // The rules' text is written as it was; the salvage materials
            // come out in id order, which reads the same.
            if original.starts_with("UTL\r\n") {
                let rules = |text: &str| text.split("SalvageCombine").next().map(str::to_owned);
                assert_eq!(rules(&saved), rules(&original), "{name}");
            }
        }
    }

    #[test]
    fn a_damaged_file_recovers_the_rules_before_the_damage_unsaved() {
        let path = fixture("vtank/loot-d.utl");
        assert!(Document::open(&path).is_err());
        let (document, error) = Document::recover(&path).expect("some rules read");
        assert!(!error.is_empty());
        assert!(!document.profile.rules.is_empty());
        assert!(document.path.is_none());
        assert!(document.is_dirty());
        assert!(Document::recover(&fixture("vtank/loot-a.utl")).is_none());
    }

    #[test]
    fn undo_and_redo_walk_the_checkpoints() {
        let mut document = Document::default();
        document.profile.rules.push(new_rule("one"));
        assert!(document.checkpoint());
        document.profile.rules.push(new_rule("two"));
        assert!(document.is_dirty());
        assert!(document.undo());
        assert_eq!(document.profile.rules.len(), 1);
        assert!(document.undo());
        assert!(document.profile.rules.is_empty());
        assert!(!document.undo());
        assert!(document.redo());
        assert!(document.redo());
        assert_eq!(document.profile.rules.len(), 2);
        assert!(!document.redo());
    }

    #[test]
    fn a_new_rule_is_saved_as_a_vtank_rule_that_always_matches() {
        let mut document = Document::default();
        document.profile.rules.push(new_rule("all"));
        let again = Document::parse(None, &document.text()).expect("reads");
        assert_eq!(again.profile.rules, document.profile.rules);
        assert!(!again.text().contains(utl::MOSSTANK_RULES_BLOCK_TYPE));
    }

    #[test]
    fn a_rule_copies_as_vtclassics_bare_record_and_pastes_back() {
        let document = Document::open(&fixture("vtank/loot-c.utl")).expect("fixture");
        let rule = &document.profile.rules[0];
        let text = rule_to_clipboard(rule);
        assert!(text.starts_with("(H) 430 Insane\r\n\r\n0;1;12;7;2008;2;13\r\n"));
        assert!(!text.contains("SalvageCombine"));
        assert_eq!(rules_from_clipboard(&text), Some(vec![rule.clone()]));
        // As VTClassic puts it on the clipboard: line feeds may be lost.
        assert_eq!(
            rules_from_clipboard(&text.replace("\r\n", "\n")),
            Some(vec![rule.clone()])
        );
        let expression = LootRule::named("b", "Name ~ Pea");
        let text = rule_to_clipboard(&expression);
        assert!(text.starts_with("UTL"));
        assert_eq!(rules_from_clipboard(&text), Some(vec![expression]));
        assert_eq!(rules_from_clipboard("not a rule"), None);
    }

    #[test]
    fn combine_ranges_export_and_import() {
        let mut settings = VtankSalvageCombineSettings::default();
        settings.material_value_mode_values.insert(61, 5000);
        settings.default_combine_string = "1-5; 6-10".to_owned();
        let text = salvage_to_ucr(&settings);
        assert!(text.starts_with("1\r\n1-5; 6-10\r\n"));
        assert_eq!(salvage_from_ucr(&text), Ok(settings.clone()));
        assert_eq!(salvage_from_ucr(&text.replace("\r\n", "\n")), Ok(settings));
        // An old file without the value-mode part.
        let old = salvage_from_ucr("1\r\n1-10\r\n0\r\n").expect("reads");
        assert_eq!(old.default_combine_string, "1-10");
        assert!(salvage_from_ucr("nonsense").is_err());
    }

    #[test]
    fn a_utf16_profile_opens_and_saves_back_as_utf16() {
        let utf8 = Document::open(&fixture("vtank/loot-a.utl")).expect("fixture");
        let text = format!("{BOM}{}", utf8.text());
        let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let directory = std::env::temp_dir();
        let path = directory.join(format!("loot-editor-utf16-{}.utl", std::process::id()));
        let copy = directory.join(format!(
            "loot-editor-utf16-{}-saved.utl",
            std::process::id()
        ));
        std::fs::write(&path, &bytes).expect("written");
        let opened = Document::open(&path);
        let _ = std::fs::remove_file(&path);
        let mut document = opened.expect("a UTF-16 profile opens");
        assert_eq!(document.profile, utf8.profile);
        document.save_to(&copy).expect("saved");
        let saved = std::fs::read(&copy).expect("read back");
        let _ = std::fs::remove_file(&copy);
        assert_eq!(saved, bytes);
    }

    #[test]
    fn windows_1252_bytes_decode() {
        assert_eq!(decode(&[0x41, 0xE9, 0x80]), "Aé€");
    }
}
