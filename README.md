# MossTank

**A VTank-style bot for [OpenAC](https://github.com/eriknihlen/OpenAC), the
open-source Asheron's Call client.** It fights, buffs, heals, loots and walks
your routes, using the VTank profiles you already have.

[Install](#install) ·
[Bring your VTank profiles](#bring-your-vtank-profiles) ·
[Guide](docs/guide.md) ·
[Loot editor](docs/loot-editor.md) ·
[Releases](https://github.com/eriknihlen/openac-mosstank/releases) ·
[Discord](https://discord.gg/C8cNvGq7Vd)

## What it does

- **Hunts:** picks targets by your monster rules, debuffs, attacks, and keeps
  health, stamina and mana up.
- **Loots:** opens corpses and chests, keeps what your loot profile says, and
  salvages.
- **Travels and thinks:** follows routes and runs metas.
- **Works as a team:** your characters heal each other and share debuffs, on
  one computer or several.
- **Has UtilityBelt inside:** auto vendor, auto pack, item giver, equipment
  sets, tinkering, dungeon maps and more.

It runs the same with a game window and without one, so a bot needs no window.

## Install

1. In the OpenAC launcher, open **Plugins**, then **Discover**, and install
   MossTank.
2. Enable it on the same tab. It is installed switched off.
3. Log in. Tick **Run Macro** in the MossTank window, or type `/vt start`.

The launcher keeps it up to date.

## Bring your VTank profiles

In the launcher, **Import VTank & UB…** copies your VirindiTank and
UtilityBelt settings and profiles to where MossTank reads them. Your originals
are only read, never changed.

MossTank reads and writes the real formats: `.usd` settings, `.utl` loot
rules, `.met` and `.af` metas, and `.nav` routes.
[The guide](docs/guide.md#your-existing-profiles) tells where the folders are.

## Commands

The commands you know work as they are:

| Type | For |
|---|---|
| `/vt start`, `/vt stop` | Start and stop the macro |
| `/vt help` | The VTank commands |
| `/ub help` | The UtilityBelt commands |
| `/vt team` | Your team, and why it does what it does |

## More

- [Guide](docs/guide.md): folders, options, team play, history and debug log
- [Pages and tools in detail](rust/README.md): monster rules, consumables,
  weapon choice, the looter, the item giver, the HUDs
- [Loot editor](docs/loot-editor.md): a desktop editor for `.utl` profiles
- [Kill statistics](KILL-STATISTICS.md): kills per hour, for each character

**Something wrong?** Open an
[issue](https://github.com/eriknihlen/openac-mosstank/issues) with your
version and what happened; the **Debug log** button in the main window records
the details.

## Build

[rust/README.md](rust/README.md) covers building, the full check and
packaging a release. The retired C# plugin is on the
[`deprecated`](https://github.com/eriknihlen/openac-mosstank/tree/deprecated)
branch.

## Thanks

The UtilityBelt features are ports of **UtilityBelt** (MIT) by Aquafir,
Brycter, Cosmic Jester, delasteve, dpbarrett, FlaggAC, enknamel, Harli,
Schneebly, trevis and Yonneh. MossTank works with the files and commands of
**VTank** by Virindi and contains no VTank code. Its `.af` files follow
**metaf** by Eskarina. The game information comes from
[openac-gamedata](https://github.com/eriknihlen/openac-gamedata). Details are
in [NOTICE.md](NOTICE.md) and [rust/NOTICE.md](rust/NOTICE.md).

## License

The Rust plugin in `rust/` is [MIT](rust/LICENSE). The rest of the repository
is [GPL-3.0 or later](LICENSE), and a built `mosstank.wasm` includes some of
it: the panel markup and the experience table from `src/`.
