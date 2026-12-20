# Notices for the Rust conversion

Everything under `rust/` is licensed under the MIT license (see
[LICENSE](LICENSE)), by the owner's decision of 2026-10-13. The C# plugin
(on the `deprecated` branch since 2026-11-05) and the files it left outside
`rust/` that this port reads in place (`../src`: panel markup and the
experience table; `../tests`: test fixtures) keep their own terms
(`../LICENSE`, `../NOTICE.md`). The C# file paths named below are on that
branch.

## metaf: what is not translated, and why

MossTank's C# readers and writers for `.af`, `.met` and `.nav` files are
adapted from **metaf** by Eskarina of Morningthaw and Coldeve
(https://github.com/JJEII/metaf), which is GPL-3. That code cannot be
relicensed under MIT, so it is **not translated** into this port.

The metaf-derived C# files, identified by their header comment
("Adapted from metaf ... See NOTICE.md"), by the metaf section of
`../NOTICE.md`, and by commit `6110bc4` ("Relicense MossTank under GPLv3 and
credit metaf properly"), which added that header to exactly these files:

| C# file | What it is |
|---|---|
| `src/AcDream.Plugins.MossTank/MetafSerializer.cs` | `.af` (metaf text) reader and writer for metas and routes |
| `src/AcDream.Plugins.MossTank/VtankMetaProfileSerializer.cs` | VTank `.met` reader and writer |
| `src/AcDream.Plugins.MossTank/VtankNavRouteSerializer.cs` | VTank `.nav` reader and writer |

All three entered the history together in `91b4083` ("MossTank 0.2.5", the
first commit), so the history cannot narrow the set further; no other source
file carries the header or mentions a metaf origin. The meta model these
serializers fill (`Meta.cs`: condition and action kinds, rules, states) and
the route model (`Navigation.cs`: waypoints) are MossTank's own and are
converted normally.

How the Rust readers and writers for these formats were made:

- Written from the file formats themselves: the fixture files in
  `../tests/AcDream.Plugins.MossTank.Tests/Fixtures/vtank` (`af/`, `met/`,
  `nav/`) and the C# tests' inputs and expected outputs, used as golden data.
  The three files above were not read for the conversion, and no metaf code
  was read.
- metaf's format documentation (its reference of data types, keywords and
  node shapes, `metafReference.af`) was read for the facts it states about
  the format.
- The C# plugin was run as a black box: `RustPortGolden.cs` in the C# tests
  feeds it the cases in `crates/mosstank-formats/tests/golden/cases.txt` and
  records what its readers and writers return (`cases.out`); the Rust test
  `tests/golden.rs` must give the same. Outputs, not code, were compared.
- Test data is used as it is: the fixtures (including `.af` files metaf
  wrote) are read in place from the C# test folder, never copied in.
- The header every `.af` file starts with is metaf's own credit block; metaf's
  author asks that anything built on metaf credits it and links to it, and
  MossTank's `.af` files must stay readable by metaf. The Rust writer emits
  that header unchanged, kept as data in
  `crates/mosstank-formats/src/af/meta_header.txt` and `nav_header.txt`. **For the owner to confirm:**
  the header is metaf's text (a credit line, a link, and the format's keyword
  list), carried for attribution and compatibility, not code.

## UtilityBelt

The UB tab, its settings and the `/ub` commands port features of
**UtilityBelt** (https://gitlab.com/utilitybelt/utilitybelt.gitlab.io), MIT
licensed; see `../NOTICE.md` for what was taken and its MIT notice, which
applies here too.

The item description in chat (`crates/mosstank-ub/src/tools/item_info.rs`)
converts UtilityBelt's `ItemInfo` tool and its lookup tables
(`Lib/ItemInfoHelper/Dictionaries.cs`). UtilityBelt marks that description as
"slightly modified MagTools item description classes", from **Mag-Tools** by
Mag-nus (https://github.com/Mag-nus/Mag-Plugins). **For the owner to
confirm:** Mag-Plugins' license (believed MIT) and whether it wants a notice
of its own here.

## UtilityBelt.Common

The property names `/ub propertydump` prints, which MossTank Loot Editor
also lists its keys by
(`crates/mosstank-ub/src/commands/property_names.tsv`: the int, bool, float
and string property numbers and their names), are taken from the `IntId`,
`BoolId`, `FloatId` and `StringId` enums of **UtilityBelt.Common**
(`UtilityBelt.Common/Enums/Enums.cs` in https://gitlab.com/trevis/acclientlib),
the library UtilityBelt builds on, MIT licensed:

```
MIT License

Copyright (c) 2022 utilitybelt

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Mag-Tools

The Mag tab (its combat tracker, mana list and Inv. Items tracker), the
item-info line printed when an item is identified, the inventory logger,
the Inventory window's search, the Aetheria revealer and `/ub autopack` (its
Inventory Packer) port features of **Mag-Tools** by Mag-nus
(https://github.com/Mag-nus/Mag-Plugins, at commit `43ee2ec`), with its
strings and layouts. Its spell effect tables
(`crates/mosstank-data/src/spell_effects.rs`) also rate the weapons the
fight chooses between. The repository carries an LGPL-2.1 licence file; its
author gave permission (2026-09-23) to use any of the code in his
repositories with or without attribution or licensing requirements. It is
credited here anyway.

## VTank

MossTank reads and writes VTank's profile formats and answers its command
and expression names for interoperability; no VTank code is included. The
statement in `../NOTICE.md` ("VTank") applies to this port unchanged.

## MossTank Loot Editor and VTClassic

MossTank Loot Editor (`crates/mosstank-loot-editor`) edits the loot profiles
VTank's loot plugin, **VTClassic**, reads, and is made to work alongside
VTClassic's own editor: it reads and writes the `.utl` format (its
requirement type numbers and the lines each one holds), the bare rule record
that editor puts on the clipboard, and its `.ucr` combine-range files; it
names a material's salvage rule "S: <material>" so it finds the ones that
editor made; and its auto-sort orders rules as that editor's does. Its other
bulk tools do the same kinds of edit but are its own: the salvage-rule tool
groups materials by MossTank's tinkering data (below), not by that editor's
material groups, so the two offer different groups. That is for
interoperability only: no VTClassic code, tables or names are included.
VTClassic's license is not known; this notice claims no license to it and
grants none.

The names the editor shows come from:

- the game's property keys: `property_names.tsv`, from UtilityBelt.Common
  (above);
- skills, weapon masteries and equipment sets: the Mag-Tools tables in
  `crates/mosstank-mag/src/item_info/names.rs` (Mag-Tools, above);
- object classes: the openAC SDK's `ObjectClass` (below);
- materials and the tinkering groups of "Add/update salvage rules":
  MossTank's own `mosstank-data`, whose tinkering tables are UtilityBelt's
  (`../NOTICE.md`).

The labels of the keys the client adds (marked "(client)"), and which keys
are offered first, are the editor's own.

## Virindi HUDs

MossTank's Comps HUD (`/vt compshud`) reproduces the behaviour of the Comps
HUD in **Virindi HUDs**, Virindi's companion plugin to VTank, so a player
coming from it finds the same counter. On the same terms as VTank above: how
that HUD behaves (what it counts, its buttons, its refresh and removal
timing) was learned by decompiling Virindi HUDs for interoperability only;
no Virindi HUDs code, art or text is included, and the decompilation is not
distributed. Virindi HUDs is not open source; this notice claims no license
to it and grants none.

## The openAC plugin SDK

The plugin links `openac-plugin`, `openac-plugin-compat` and `ac-plugin-abi`
from the openAC-rust repository, MIT licensed.
