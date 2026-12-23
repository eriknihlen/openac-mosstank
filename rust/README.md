# MossTank for OpenAC

This folder is MossTank built as a WebAssembly plugin for OpenAC, the Rust
Asheron's Call client (released from
[eriknihlen/OpenAC](https://github.com/eriknihlen/OpenAC)). It is a
conversion to Rust of the C# plugin, which is now on this repository's
`deprecated` branch: the same macro and automation features
(VTank-compatible settings, loot, meta and route profiles; buffing, combat,
looting, navigation, vendoring, the UtilityBelt commands), built for
`wasm32-unknown-unknown` and tested natively. The same plugin runs in a
client session with a game window and in one without. The `// Source:`
comments in the tests name the C# tests each one ports, on that branch.

The code in this folder is licensed under the MIT license (see
[LICENSE](LICENSE)); [NOTICE.md](NOTICE.md) lists what was not converted and
why. The files the C# plugin left outside this folder, which the port reads
in place (its panel markup and experience table in `../src`, its test
fixtures in `../tests`), keep the repository's own terms (`../LICENSE`).

## Building

The toolchain is pinned in `rust-toolchain.toml` (Rust 1.95.0). Install the
WebAssembly target once, then build the release module:

```bash
rustup target add wasm32-unknown-unknown
cargo build --workspace --target wasm32-unknown-unknown --release
# -> target/wasm32-unknown-unknown/release/mosstank.wasm
```

The SDK crates (`openac-plugin`, `openac-plugin-compat`, `ac-plugin-abi`)
come from the OpenAC repository by git, pinned to a commit in
`Cargo.toml`: OpenAC at 959b6977, plugin API 1.21 (a right click on a list's
row; 1.19: whether the server refused an inventory request; 1.15: a tell to
an object by its id; 1.11: who changed the selection; 1.10: every enchantment
on the character, right-aligned list columns). MossTank needs OpenAC client
0.2.31 or later, the first with plugin API 1.21 (older clients refuse the
plugin).

`scripts/check.ps1` (or `scripts/check.sh`) runs the full check: formatting,
clippy, the tests, the WebAssembly build, the module's imports, and the
per-call time budgets.

## Packaging a release

A plugin folder holds `plugin.json` and the module it names
(`mosstank.wasm`). Copy both into an empty folder and pack it with
`plugincheck` from the OpenAC repository (see its
`docs/plugin-development.md`):

```bash
cargo install --locked --git https://github.com/eriknihlen/OpenAC plugincheck
plugincheck pack <plugin folder> <out dir>
plugincheck <out dir>/acdream.mosstank-<version>.zip
```

`pack` writes `plugin.json`, `acdream.mosstank-<version>.zip` and
`acdream.mosstank-<version>.zip.sha256`. They are published as the assets of
a release tagged `wasm-v<version>`, which keeps these builds apart from the C#
plugin's `v<version>` releases.

## Installing

In the OpenAC launcher, on the plugins tab:

- **Discover** lists the plugins published for OpenAC; find MossTank
  and install it.
- **Add from URL** installs it straight from this repository:
  `https://github.com/eriknihlen/openac-mosstank`.

The launcher installs it from this repository's `wasm-v` releases, checks
them for updates, and stages the plugin disabled; enabling it is a separate
choice on that tab.

## Selecting and removing rows

In the lists of the Items, Consumables, Buffs and Route pages a left click
selects a row and a right click removes it, at once and without asking. In VTank a click
on a row removes it (`docs/divergences.md`, UI-6).

- **Left click**, in any column, selects the row; on the Items page a click on
  Hands also changes the hand the item is used in.
- **Right click**, in any column, takes that row out of the profile or the
  route and saves it. The selection stays on its row when another one goes; when
  the selected row goes, the next one is selected.
- **Remove**, on the Items and Consumables pages, removes the selected row.
- On the Route page **Insert Above** and **Insert Below** add a waypoint beside
  the selected one. Selecting a waypoint does not change where the character
  walks next, except with the button that selects the nearest one: the route
  goes on from there.

## Buff consumables

Gems and other items that cast a buff of five minutes or more go on the
Consumables page (**Add** with the item selected), and the macro uses one
when the character's own buff of that kind is missing or runs out within the
rebuff window. As in VTank, an item whose spell enchants an item is refused:
the client cannot see an item's enchantments, so it could not tell whether
the buff is on. MossTank takes one such item that VTank refuses: the Black
Page of Salt and Ash. Its attack buff lands on the character, where the
client sees it, but only melee attacks use it. The page's row reads
`(Melee only)`, and the page is used only while a melee weapon is wielded,
never with a bow, crossbow, thrown weapon, wand or nothing in hand
(`docs/divergences.md`, BUFF-6).

## Which weapon the automatic choice takes

Where VTank's automatic weapon choice finds several weapons equally good (the
same slayer, imbue, rating or plain element), it takes the last on the Items
page, or the first among equal ratings. MossTank takes the one that hits
hardest, as long as they use the same weapon skill and shoot the same kind of
ammunition. A weapon named on the monster's rule always wins. The off hand
follows the main hand's element, and how hard a weapon hits does not count
there (`docs/divergences.md`, COMBAT-12).

How hard a weapon hits comes from its appraisal, without the character's
buffs: the server adds Blood Drinker and the like to the weapon in hand, so
it would otherwise look better than the ones in the pack. When that cannot be
told (a weapon not appraised yet, or a spell MossTank has no number for),
VTank's pick stays. MossTank appraises a listed weapon again by itself when
that can help: once after it was tinkered or imbued, once after it came out
of the hand if it was only ever appraised there, and once when the plugin was
enabled after the weapon had been appraised. **Prefer the stronger of equal
weapons** on the Items page, or `/vt opt set WeaponByDamage false`, switches
it off (`docs/divergences.md`, COMBAT-10).

## What the Items page says of the weapons

Beside each weapon the Items page shows what the automatic choice goes by:

- **Element**: what it strikes with, by its imbue or cleaving before the damage
  it deals. `Ammunition` is a launcher that shoots whatever it is fed, `Spell`
  a wand without an element of its own.
- **Strength**: the number **Prefer the stronger of equal weapons** compares,
  without the character's buffs. For a melee weapon it is the average damage of
  a swing, all its strikes together (a two-handed weapon's, of one strike), for
  a thrown one of a throw, for a bow, crossbow or atlatl its missile damage, and
  for a caster what it adds to spells against monsters (`+12%`). Only weapons
  of one skill are compared. `?` means it is not known: the weapon is not
  appraised yet; a spell on it changes the damage by an amount MossTank has no
  number for; or it was in hand and already appraised when the plugin was
  enabled, and then the number comes once it is put away.
- **Special**: the slayer and its species, the rend or the cleaving, and what
  else it is rated by (armor rending, critical strike, crippling blow, armor
  cleaving, crushing blow, biting strike).

Below the list, **No weapon for:** names the elements a monster rule set to
them would not strike with, by the fight's own choice of weapon and ammunition.
Only the weapons the automatic choice may put in the main hand count (a click on
Hands changes that). When none of them has the element, the fight takes a
launcher, the last one listed, and shoots what ammunition of the element you
have or can have made, also from a bow with an element of its own: a Fire Bow
with lightning arrows covers Lightning. A wand counts only for a war mage with
nothing else listed that strikes, since the fight never picks one otherwise; it
then covers every element, as the spell is of the one the rule asks for. A void
or drain mage's spells have no element to miss, so nothing is said. It says
`Checking weapons...` until all of them are appraised.

## Summoning essences on the Items page

**Add my summons** lists every summoning essence you carry. You need not sort
out the ones you cannot use: the summoner passes over an essence your level,
Summoning skill or mastery does not allow and one with no uses left, and the
page shows such a row greyed, with the reason in the Special column. Essences
looted later need another press.

Of the ones you can use, the summoner takes the element that suits the
monster, then the higher pet level, then the higher **pet score**: the pet's
estimated damage a second with the essence's bonuses (Damage, Crit and Crit
damage). Higher is better. The score counts the pet's own hit (its kind and
level), how often it attacks, and the bonuses; it leaves out the monster's
armour and resistances, which are the same for every pet. An essence whose pet
MossTank does not know shows `?` and keeps its place in the list. The row of
the essence the last summon went out with is green, and the line under the
buttons says which pet went out and for which monster. Selecting an essence
prints the same score at the end of its info line (`docs/divergences.md`,
COMBAT-11).

## The Monster Rules window

The rules of the Monsters page, for people who would rather not read its
grid. **Open editor** on that page opens it; it stays open when the main
window is closed. Both show the same rules of the same profile, so a change in
one shows in the other.

- **The box completes a monster's name** from the game database: the rest of
  the name in grey, and below it what Enter adds, with the monster's health and
  the elements it is weakest to. Up and Down choose another match; monsters
  near you come first. Once you have met a species, its word is offered as a
  rule for all of it (`every Tusker`). An expression such as
  `species==Tusker && range<10` is added as typed. **Add** always takes the
  text as typed.
- **Add selected** takes the monster selected in the world, and the **Nearby**
  menu lists the monsters about that no rule names, nearest first.
- **The list** shows the rules in the order they are tried. The rule for
  everything else stands last, because it is used only when nothing else
  matches; its place in the profile does not change. A rule that an earlier
  one always takes the monster from is red, marked `!`, as are a second rule
  for everything else and an expression that cannot be read; a name the game
  database does not have is marked `?`. Select it to read why. With some
  hundreds of rules the marks take a few seconds to appear.
- A click only selects a rule. The buttons under the list act on the selected
  one: **Delete**, **Move up** and **Move down**. **Undo delete** puts the last
  one deleted back in its place, until the profile changes or you log out. A
  button that cannot act now is greyed out, and its tooltip says why.
- On the right, the selected rule in words: switches for what it casts, menus
  for its priority, element, weapon, off hand and pet. The weapon and off hand
  menus list every item on the Items page except its summoning essences, which
  no hand holds (the Monsters page's cells pass them over too). The weapon can
  also be **None (use a wand)**, and the off hand **Automatic shield**,
  **Automatic weapon** or **Empty**: VTank's own choices, which the Monsters
  page shows as `<WAND>`, `<SHIELD>`, `<WEAPON>` and `<NONE>`. An off-hand
  weapon picked automatically is one of the main hand's element. When there is
  none, the off hand keeps the weapon it holds, or takes the first on the Items
  page it may use.
- **What the bot will do**, at the bottom, is about the monster selected in the
  world: the rule it gets, the debuffs due on it in the order they are cast,
  and the attack, with the weapon and why it was picked (`Silver Fire Sword,
  fire, 52 per hit; next best Iron Fire Sword, 47`). The fight's own decisions
  are asked step by step, each debuff counted as landed for what follows, and
  asking changes nothing. A monster too far off is shown as it will be met at
  the attack distance, and said to be out of reach. Where the fight cannot do
  what the rule asks, it says so: no wand on the Items page, or a launcher
  without ammunition of the element, which shoots on with what is in the
  quiver. What is settled only during the fight is not shown: whether a wall
  is in the way, the finishing streak, a ring (it counts the monsters about),
  a drain, and the element of a rule with random damage. Selecting a monster selects its
  rule once; one the bot selects to attack leaves your rule selected.

## The UB looter

A port of UtilityBelt's looter: it takes what the **active loot profile**
keeps out of chests and your own corpse, judged by MossTank's own loot rules
(the corpse looter's). Keep, Keep # (up to its count, counting what you carry)
and Salvage take an item (whether it is then salvaged is a switch of its own,
below); an item whose verdict needs an appraisal is appraised first, one at a time. Monster corpses
stay the macro's corpse looter's, and a container it is working is left to it.

- **Chests and your own corpse, as they open.** With `Looter.Enabled` on, a
  chest (with `Looter.EnableChests`) or your own corpse (with
  `Looter.EnableMyCorpse`) is looted when it opens, by hand or otherwise, and
  left open. Your own corpse gives back everything in it, whatever the loot
  profile says (as UtilityBelt does); while it does, the
  macro's route, attack spells and item use are held, and with
  `Looter.BlockVtankMelee` its melee and missile attacks too. Only a container
  with room for 48 items or more is looted (chests and corpses, never packs).
- **`/ub use <chest or corpse>`** opens it (up to `Looter.MaxOpenAttempts`
  tries, `Looter.DelaySpeed` milliseconds apart). With `Looter.Enabled` on it
  then loots it and closes it: a chest with `Looter.EnableChests`, your own
  corpse with `Looter.EnableMyCorpse` (everything in it), and a monster's
  corpse always. Otherwise it is only opened. A locked chest:
  `Looter: Chest is locked... bailing`. The key looter works whatever these
  switches say.
- **The key looter**: on the UB page, **Set key** (select a key first),
  **Set chest** (select the chest) and **Start**; or select the chest and type
  `/ub keyloot <key name>` (MossTank's own command; UtilityBelt has only the
  button), `/ub keyloot stop` to stop. Each round uses a key on the chest (up
  to `Looter.MaxUnlockAttempts` tries), opens it, loots it and closes it, and
  the next round starts while keys of that name are left.
- **Salvaging what a chest gave**: with `Looter.AutoSalvageAfterLooting` on
  (off by default, as in UtilityBelt), `/ub use` and the key looter salvage
  what a Salvage rule took, one item at a time with your Ust, once the
  container has closed. A chest opened by hand and your own corpse are looted
  only. Worn, retained, sticky and inscribed items are left whole, as are
  items tinkered more than once or with an imbue value above 1 (UtilityBelt's
  limits): an item tinkered once can be salvaged. `AutoSalvage.Think` thinks
  the closing line instead of printing it.
- `Looter.AttemptsBeforeBlacklisting` (500) is how many steps one item is tried
  before it is given up on; `Looter.OverallSpeed` (100, the least allowed) is
  how often, in milliseconds, the looter steps. `Looter.JumpWhenLooting`,
  `JumpHeight` and `TestMode` are kept for macros and do nothing here.

## The item giver

`/ub give` and `/ub ig` hand items to a player or NPC one at a time. The UB
page has the same under the key looter:

- **Set item** (select an item you carry): the items of that name in your
  packs are given. Worn items stay on.
- **Qty** (optional): how many to give, counting a stack as its size; the last
  stack is split to fit. Left blank, all of them go. A profile does not use it.
- **Profile** (optional): pick a profile of the `itemgiver` folder to give
  what it keeps instead, as `/ub ig` does. **Set item** goes back to the item.
- **Set receiver** (select the player or NPC): that very one, even when
  another of the same name stands nearer. They must be within
  `ItemGiver.Range` when the run starts.
- **Delay ms** (optional, 0 to 60000): the pause between one give and the
  next. Left blank, it is the `ItemGiver.Delay` setting (in seconds).
- **Start** begins, and **Stop** ends whatever give is under way, one started
  by a command too.

## The Comps HUD

A small strip that counts the items you choose (spell components, peas,
healing kits, anything you carry), after the comps counter of Virindi HUDs.
Each item shows its icon (as the game draws the item you carry) and how many
you carry, in packs or worn, counted again every 0.6 seconds. Like the mana
overlay it is drawn straight on the game, with no window around it: icons
and outlined counts. With the pointer over it its three buttons show (the
layout switch, the pencil and a ×); hover over an item for its name, or over
a button for what it does.

- **Show it**: tick **Show HUD** in the Comps HUD box on the Consumables page,
  or type `/vt compshud on`. The switch is the same for all your characters.
- **Layout**: **Column** (a narrow strip, one row per item: icon, then its
  count) or **Line** (one row: icon and count, icon and count). The strip is
  as wide as its counts need, and resizes when a count gains or loses a digit.
  Pick it in the box, with the strip's layout button, or with
  `/vt compshud column` and `/vt compshud line`.
- **Choose the items**: **Edit items...** in the box, or the pencil on the
  strip, opens Edit items. Tick what you carry (search it by name or filter it
  by kind) to put it on the HUD; on the right, select an item to move it up or
  down, remove it, or set **Warn below**: its count turns red below that
  number (0 never warns). **Add selected item** there, **Add to HUD** beside
  Remove on the Consumables page, and `/vt compshud add` add the item
  selected in the game. `/vt compshud remove <name>` takes one off.
- **Move it**: drag the strip anywhere but its buttons (it follows the pointer
  and is saved where you let go); it stops at the screen's top and left
  edges. `/vt compshud reset` puts it back at its first place. **Hide it**:
  its × (this unticks Show HUD).
- Each character keeps its own list (in order, with the warn levels), layout
  and place. `/vt compshud` alone lists what it counts. A saved list that does
  not read whole is copied to `recovery/comps-hud/` in MossTank's storage and
  said in the log; it is written again only when that copy was made, and
  otherwise left as it is for the session.

## The experience meters

The experience and luminance meters.
**Experience** on the Options page (or `/vt xpmeter show`) opens them:
experience and luminance earned since the last reset, each an hour over
that whole time and over the last five minutes, how long since the reset,
and when the next level comes at the rate so far. They start over at each
login.

- The five-minute rates show `---` until five minutes have passed: the
  character's experience and luminance are recorded once a minute, and the
  rate is the difference between the newest record and the one five
  minutes before it.
- Spent luminance takes from the luminance earned. What the next level
  still needs is the client's own count, on the game's level table; at the
  top of the table the ETA says `no next level`, and while a level
  already earned waits for the server it shows `---`.
- **Reset** (or `/vt xpmeter reset`) starts over from now. **Report** says
  the meters in one line to you alone (`/vt xpmeter`); **Report /a** and
  **Report /f** say it to your allegiance and your fellowship
  (`/vt xpmeter a`, `/vt xpmeter f`).

## Item info

After UtilityBelt's ItemInfo: select an item (in your packs, on a corpse or
on the ground) and a line about it is written in chat, starting with the
loot rule the looter would decide it by in the loot profile you have loaded:

```text
[UB] ItemInfo: Keep armor - Silver Breastplate, Soldier's Set, AL 512, AR, Tinks 2, Epic Strength, Major Impenetrability, Wield Lvl 150, Craft 7, [D 2]
```

UtilityBelt makes the name a link; here it is plain text, as the client
shows the tags in a plugin's chat line as written. An item not appraised yet
is appraised first. It is off until you turn it on, as in UtilityBelt:
`/ub opt set ItemInfo.Enabled true` and
`/ub opt set ItemInfo.DescribeOnSelect true` (or tick both on the UB
settings page). `DescribeOnSelect` describes every selection, however it
was made. To describe only what you click instead, turn on
`ItemInfo.DescribeOnLeftClick` or `ItemInfo.DescribeOnRightClick`: the
client says that the mouse made a selection but not with which button, so
either switch describes every selection made with the mouse, whichever
button. `ItemInfo.ShowValueAndBurden` adds the value and burden;
`ItemInfo.ShowDoorInfo` and `ItemInfo.ShowNpcInfo` describe doors and NPCs
too. UtilityBelt's buffed weapon values, damage calculations and retail
comparisons are not part of it (see `docs/divergences.md`, UB-13).

The Mag tab's item info (`Mag.ItemInfoOnIdent.Enabled`, on by default) is
a port of a separate plugin and writes its own line for the same item, so
with both on one click prints both lines; turn one off if you want one.

## The control service

MossTank offers other plugins, and the client on behalf of an AI agent, a
plugin service, `acdream.mosstank/control`: the caller decides what to hunt,
MossTank does what must be fast (fight, heal, buff, loot). A request is a JSON
object with `op`, and the answer is one with `ok` and `notice`. `help` tells
every operation and its members in words.

| op | members |
|---|---|
| `help`, `status` | |
| `start`, `stop` | |
| `hunt` | `names`, `distance` (metres), `kills`, `seconds`, `loot`, `defend` (metres), `guard` (seconds) |
| `hunt.stop` | |
| `items` | |
| `items.add`, `items.remove` | `ids` (object ids the character carries) |
| `buff`, `buff.cancel` | |
| `option.get` | `name` |
| `option.set` | `name`, `value` |
| `options` | `filter` |
| `profiles` | `kind` (`settings`, `loot`, `nav`, `meta`) |
| `profile.load` | `kind`, `name` |

Kill ten drudges that come within 30 metres, for ten minutes at most, and loot
them:

```json
{"op":"hunt","names":["drudge"],"distance":30,"kills":10,"seconds":600,"loot":true}
```

- What makes the character act, and a profile load, is answered with
  `"notice":"on the next tick"`; `status` shows what came of it, with
  `last_error` when it failed. A step that fails drops the ones queued after
  it. `stop` and `hunt.stop` are never refused, wait for no load, and drop
  everything queued.
- The macro uses only the items the profile lists, and a new character's lists
  none of its wands and weapons. `items` tells what is listed and, in `missing`, what a hunt still
  lacks (a wand to cast with, a weapon); `items.add` lists carried items as
  the Items and Consumables pages' Add buttons do, so first add a wand and the
  weapon the character fights with. `hunt` is refused, with `missing`, until
  then.
- `names` is what a hunt seeks. Any other creature within `defend` metres (5;
  0 for none) is fought too when nothing sought is in reach, and does not
  count toward `kills`. A creature the monster rules leave alone is left alone
  even when named.
- A hunt ends on its `kills` (this character's own killing blows) or its
  `seconds` (1800 when not given), or when combat is switched off. The seconds
  count from when the buffs due at its start are on, or from its first fight:
  until then, 600 seconds at most, `status.hunt` says `preparing` (a first
  buffing can take some minutes). One that is
  done and had started the macro leaves it on guard for `guard` seconds (60; 0
  for none): it heals, buffs and defends, and seeks, loots and walks nothing,
  while the meta waits. `status.hunt` then says `done` with `guarding` true.
- A hunt's settings lie over the profile's while it lasts and are never saved:
  however it ends, the player's own apply again. The macro stops after it if
  the hunt started it, unless the player started it meanwhile (`/vt start`). A
  route and a meta that are switched on go on running during the hunt.
- `option.set`, `items.add`, `items.remove` and `profile.load` change the
  player's profile for good, as the commands and pages do.
- An unknown operation or member is refused, and there is none that runs a
  chat line, a command or an expression. A meta the player saved can do so
  itself while it runs.
- The status line `agentState` (`{"running":true,"activity":"fighting","hunt":{"state":"running","kills":3}}`)
  is published when it changes, at most once a second.

## Spell professors

A port of UtilityBelt's `/ub professor`: it asks a spell professor (the
non-player characters named `Professor of <School> Magic`) to teach you a
level of a school's spells.

- `/ub professor <creature|item|life|war|void> <level>` finds the nearest
  professor of that school and tells it `level <level>` (one digit), again
  every 15 seconds until it answers. The professor's offer ("I can teach
  you ...") is answered Yes for you. The request ends when you hand over
  the fee, or when the professor says you lack the funds or the skill; one
  left unanswered for `Spells.Timeout` seconds (600) is given up:
  `[UB] Error: Spells: Professor command timed out`.
- Another `/ub professor` while one runs waits its turn; when none is left:
  `[UB] Spells: Finished`. With no professor of that school in sight:
  `[UB] Error: Spells: Unable to find object with name: Professor of Void Magic`,
  and nothing is queued.
- `/ub professor cancel` drops every request and stops.

It needs OpenAC's plugin API 1.15, which lets a plugin speak to a
non-player character by its object id. UtilityBelt also echoes every chat
line it sees while it runs; this port does not (`docs/divergences.md`,
UB-16).

## The Mag tab and the Inventory window

The **Mag** tab holds Mag-Tools' tracker pages (Combat, Mana and Inv. Items),
and the **Inventory** window, with its own button on the dock, searches the
items of every character logged on this server; both port Mag-Tools by
Mag-nus (https://github.com/Mag-nus/Mag-Plugins), used with his permission
(see [NOTICE.md](NOTICE.md)). Its **Filters...** button opens the filters
window (item type and slot, cantrips at a tier or better, ratings, set,
requirements, the characters searched: the filters of the owner's
MosswartOverlord inventory search), and a click on a column heading sorts
the rows by it.

**Auto reveal Aetheria** on the Mag tab (on by default; the setting is
`Mag.InventoryManagement.AetheriaRevealer`) is Mag-Tools' Aetheria revealer:
while you stand still in peace mode with no container open, the Aetheria Mana
Stone you carry is used on each Coalesced Aetheria you carry, one every four
seconds, whether the macro runs or not. While the macro runs and no monster is
around (within its attack and approach distances, 10 m at least), it stops the
route and drops to peace mode to do it; with the macro off your stance is
yours. One that does not change after three
uses is left alone until the next login.

**`/ub autopack`** is Mag-Tools' Inventory Packer: it sorts what you carry
into packs by a loot profile. A rule whose action is **Keep Up To** says
where its items go; the digits of its count are pack numbers, best first:
0 is the main pack, and a side pack's number is its slot on the character
plus one, counting the slots foci take (Mag-Tools' numbering). Without a
focus the first side pack is 1; with a focus in the first slot it is 2,
and a number whose slot holds a focus or nothing is no pack. So `1` reads
"pack 1" and `312` reads "pack 3, else pack 1 if that is full, else pack
2". The first rule that matches an item decides it, and a rule with any
other action leaves it where it is. The run first pours part stacks of the
same name in the same pack together, then moves one item at a time until
nothing is left; an item whose rule needs an appraisal is appraised first
(one whose appraisal does not come, after three unanswered requests or ten
seconds waiting while the looter or another tool holds the appraisal, is
packed by what the client knows of it), and one that will not move for ten
seconds is skipped. Worn and wielded things, packs and foci never move.

- `/ub autopack` packs by the loot profile `<character>.AutoPack.utl`, or
  `Default.AutoPack.utl` when the character has none (Mag-Tools' file names,
  kept with the other loot profiles).
  The name is case-sensitive on Linux: `Name.autopack.utl` (fine on Windows)
  is not found there, so use exactly `.AutoPack.utl`.
- `/ub autopack <lootProfile>` packs by that profile (MossTank's own).
- `/ub autopack stop` (or `cancel`, `quit`, `abort`) ends the run.

Mag-Tools also starts a run when someone says `<character> autopack` in
chat; MossTank does not: send `/ub autopack` with `/ub bc` instead.
