# MossTank Loot Editor

The MossTank Loot Editor (`mosstank-loot-editor`) is a standalone desktop editor
for `.utl` loot profiles, in place of the old VTClassic settings editor. It
reads and writes with the plugin's own loot-profile code, so what it saves is
exactly what MossTank (and VTank) reads back, and the text of a rule you did
not touch is written back as it was.

- The rules are a filterable list. Each one shows its action and whether it is
  enabled, and you can reorder, duplicate, copy and paste rules. A copied rule
  is the same text VTClassic's editor copies, so rules paste between the two
  editors and between profiles. Rules are checked top to bottom, and the
  first that matches decides.
- Each requirement is a card with a sentence describing it
  ("ArmorLevel ≥ 300"). Keys, skills, object classes, materials, weapon
  masteries and equipment sets are picked by name from searchable lists, the
  most used keys first, and any number can still be typed in. Keys go by the
  game's property names; the ones the client adds (the salvage workmanship,
  the protections) are marked "(client)".
- Requirements that can only be decided once the item is appraised are
  marked "needs ID". A rule where every requirement needs one is shown in
  red, as VTClassic's editor shows it.
- The Tools menu has bulk edits like VTClassic's: auto-sort the rules (in
  the same order as VTClassic's editor), add free-pack-slot requirements, add
  or update a salvage rule per material of a group, and move salvage
  workmanship requirements up or down. The salvage groups are MossTank's own,
  by tinkering skill (the imbue materials apart), with the materials no
  tinkering skill uses in a group of their own; they are not VTClassic's
  groups.
- A requirement the plugin could not read (a bad number, a pattern that does
  not compile) is marked, in the plugin's own words.
- There is undo and redo; closing with unsaved changes asks first; you can
  drop a file on the window to open it. A damaged file opens with the rules
  that still read, as a new profile, so the original is never overwritten.
- The salvage-combine settings are on a tab of their own, and import from
  and export to VTClassic's `.ucr` combine-ranges files.

What a save can change in a file you did not otherwise edit:

- A UTF-16 or UTF-32 file (one starting with its byte-order mark, which
  MossTank also reads) is written back in its own encoding. Any other file
  is written as UTF-8, the way MossTank and VTank read a profile, with its
  byte-order mark if it had one. A file from an old editor may hold a lone
  Windows-1252 byte (an "é" as the single byte E9): the editor shows it as
  that character and saves it as UTF-8 (the bytes C3 A9). Both plugins read
  a lone byte like that as "�", so the save makes them read the "é" the
  editor showed.
- The salvage-combine settings list their materials lowest id first, which
  reads back the same.

The same `.utl` format is read by several tools, so the editor has a mode
for each, picked under "Profile for" at the right of the menu bar. Opening a
file picks the mode from its name and folder:

| Mode | Read by | Detected from | Actions |
| --- | --- | --- | --- |
| Loot | the looter | any other profile | all, plus the salvage-combine tab and the salvage tools |
| Autovendor | `/ub autovendor` | the `autovendor` folder | Buy all, Buy up to a number held, Sell, Skip |
| Autopack | `/ub autopack` | a name ending `.AutoPack.utl` | Pack into (a list of packs in order, the main pack included), Leave in place |
| Item giver / equip / count | `/ub ig`, `/ub equip`, `/ub count` | the `itemgiver` or `equip` folder | Match, Skip |

The mode changes only the labels and what is offered; the file is saved the
same way in every mode. A rule whose action the chosen tool does not take is
marked "ignored": that tool leaves a matching item alone, and the rules below
it never see the item. The status bar counts these rules.

Run `mosstank-loot-editor [profile.utl]`. Build it with
`cargo build --release -p mosstank-loot-editor` in `rust/`.

## Releasing the editor

Releases are built on GitHub for Linux, Windows and macOS (one universal app
for Intel and Apple silicon). Set the editor's own version in
`rust/crates/mosstank-loot-editor/Cargo.toml`, then push a matching tag:

```bash
git tag loot-editor-v0.1.0
git push origin loot-editor-v0.1.0
```

The *MossTank Loot Editor* workflow builds the three and publishes them as the release
*MossTank Loot Editor 0.1.0*. A tag that does not match the version fails the build.
Editor releases are never marked as the repository's latest release, so the
OpenAC launcher keeps installing MossTank from the `wasm-v` releases. The
macOS app is not notarized, so the first start needs right-click > Open.
