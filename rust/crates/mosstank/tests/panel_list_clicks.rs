//! The Items, Consumables, Buffs and Route pages' lists as the player clicks them:
//! a left click selects a row, a right click removes it (register UI-6).
//! Each click is worked out from the window's own markup, as the client's
//! list does, and reaches the plugin as the event the client sends; what a
//! test reads back is what the window was then given to show.

mod common;

use ac_plugin_abi::Event;
use ac_plugin_abi::calls;
use ac_plugin_abi::navigation::NavigationSnapshot;
use ac_plugin_abi::ui::{ActionValue, PanelValues, UiAction, UiEvent, UiValue};
use ac_plugin_abi::world::Position;
use common::{World, item, spell};
use mosstank::MossTank;
use mosstank::panel::WINDOWS;
use mosstank_formats::usd::{VtankCell, VtankDatabase, VtankRow};
use roxmltree::{Document, Node};

/// A list of the main window.
#[derive(Debug, Clone, Copy)]
struct List {
    /// Its page in front, with four rows in the list.
    page: fn() -> (World, MossTank),
    /// The binding of its selection, which names it in the markup.
    selected: &'static str,
    /// The binding of the words its rows are told apart by.
    rows: &'static str,
    columns: usize,
}

const ITEMS: List = List {
    page: items_page,
    selected: "SelectedItemRowIndex",
    rows: "ItemNameColumn",
    columns: 5,
};
/// Its Hands column.
const HANDS: usize = 1;
/// One column of text, with no `<column>` of its own.
const CONSUMABLES: List = List {
    page: consumables_page,
    selected: "SelectedConsumableRowIndex",
    rows: "ConsumableRows",
    columns: 1,
};
const EXCLUDED_SCARABS: List = List {
    page: excluded_scarabs,
    selected: "SelectedExcludedComponentIndex",
    rows: "ExcludedComponentRows",
    columns: 2,
};
const ROUTE: List = List {
    page: route_page,
    selected: "SelectedRouteWaypointIndex",
    rows: "RouteWaypointTextColumn",
    columns: 3,
};
const EXTRA_BUFFS: List = List {
    page: buffs_page,
    selected: "SelectedExtraBuffIndex",
    rows: "ExtraBuffRows",
    columns: 1,
};
const EXCLUDED_BUFFS: List = List {
    page: buffs_page,
    selected: "SelectedBlacklistedBuffIndex",
    rows: "BlacklistedBuffFamilyRows",
    columns: 1,
};
const LISTS: [List; 6] = [
    ITEMS,
    CONSUMABLES,
    EXCLUDED_SCARABS,
    EXTRA_BUFFS,
    EXCLUDED_BUFFS,
    ROUTE,
];

// ── The pages ───────────────────────────────────────────────────────────

/// A character with a profile that lists four swords, two gems and two other
/// consumables (one name in both), and more in the pack.
fn world() -> (World, MossTank) {
    let row = |a: VtankCell, b: i32| VtankRow {
        cells: vec![a, VtankCell::int(b)],
    };
    let number = |a: i32, b: i32| row(VtankCell::int(a), b);
    let named = |name: &str, b: i32| row(VtankCell::string(name), b);
    let spell_row = |id: i32| VtankRow {
        cells: vec![VtankCell::int(id)],
    };
    let mut database = mosstank_settings::defaults::create();
    for (table, rows) in [
        (
            "BuffedItems",
            [10, 11, 12, 13].map(|id| number(id, 101)).to_vec(),
        ),
        ("ItemUseSpecifiers", vec![number(11, 1), number(12, 2)]),
        (
            "GemFoodItems",
            vec![named("Gem A", 2001), named("Both", 2002)],
        ),
        ("AssistItems", vec![named("Kit C", 0), named("Both", 7)]),
        ("ExtraBuffSpells", [2, 4, 6, 8].map(spell_row).to_vec()),
        ("AntiExtraBuffSpells", [3, 5, 7, 9].map(spell_row).to_vec()),
    ] {
        database.find_mut(table).unwrap().rows = rows;
    }
    let mut world = World::panel_character("Clicker");
    world.attach_window();
    world.own_items(vec![
        item(10, "Fire Sword", 1),
        item(11, "Ice Sword", 1),
        item(12, "Acid Sword", 1),
        item(13, "Storm Sword", 1),
        item(14, "War Wand", 0x8000),
        item(20, "Iron Phial of Imperil", 0x100),
        item(21, "Iron Phial of Vulnerability", 0x100),
        item(22, "Iron Phial of Acid", 0x100),
        item(30, "Lead Scarab", 0x1000),
        item(31, "Iron Scarab", 0x1000),
        item(32, "Copper Scarab", 0x1000),
        item(33, "Silver Scarab", 0x1000),
    ]);
    world
        .profiles
        .insert("mosstank/profiles/Clicks.usd", &database.render());
    let mut plugin = world.enable();
    world.vt(&mut plugin, "settings load Clicks");
    (world, plugin)
}

fn items_page() -> (World, MossTank) {
    let (mut world, mut plugin) = world();
    press(&mut world, &mut plugin, "ShowItems");
    (world, plugin)
}

fn consumables_page() -> (World, MossTank) {
    let (mut world, mut plugin) = world();
    press(&mut world, &mut plugin, "ShowConsumables");
    assert_eq!(
        rows(&world, CONSUMABLES),
        ["Gem A", "Both", "Kit C", "Both"]
    );
    (world, plugin)
}

fn excluded_scarabs() -> (World, MossTank) {
    let (mut world, mut plugin) = consumables_page();
    for scarab in 30..34 {
        world.select_object(scarab);
        press(&mut world, &mut plugin, "AddSelectedComponent");
    }
    (world, plugin)
}

/// Both of its lists have four rows; the character knows nine buffs.
fn buffs_page() -> (World, MossTank) {
    let (mut world, mut plugin) = world();
    world.know_spells(
        (1..=9)
            .map(|id| spell(id, id * 10, "Increases the caster's Focus by 10 points."))
            .collect(),
    );
    press(&mut world, &mut plugin, "ShowBuffs");
    (world, plugin)
}

/// The third of the four waypoints is the one being walked to.
fn route_page() -> (World, MossTank) {
    let (mut world, mut plugin) = world();
    press(&mut world, &mut plugin, "ShowRoute");
    for east_west in [11.0, 22.0, 33.0, 44.0] {
        stand_at(&mut world, east_west);
        press(&mut world, &mut plugin, "AddRoutePoint");
    }
    press(&mut world, &mut plugin, "SkipRouteWaypoint");
    press(&mut world, &mut plugin, "SkipRouteWaypoint");
    (world, plugin)
}

/// Standing at `east_west` map units.
fn stand_at(world: &mut World, east_west: f64) {
    world.set_reply::<calls::NavigationSnapshot>(&NavigationSnapshot {
        is_available: true,
        local_object_id: 1,
        position: Position {
            cell_id: 0x7F7F_0001,
            east_west,
            is_outdoor: true,
            ..Position::default()
        },
        ..NavigationSnapshot::default()
    });
}

// ── The mouse ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy)]
enum Mouse {
    Left,
    Right,
}

fn main_panel(world: &World) -> u32 {
    let mut panels = world.fake.ui.panels();
    let main = panels.find(|panel| panel.descriptor.window_id == "main");
    main.expect("the main window").id
}

/// What the client sends the plugin for a control's handler.
fn send(world: &mut World, plugin: &mut MossTank, handler: &str, value: ActionValue) {
    let action = UiAction {
        panel: main_panel(world),
        handler: handler.to_owned(),
        value,
    };
    world.send(plugin, Event::Ui(UiEvent::Action(action)));
}

/// A press of a button or a tab.
fn press(world: &mut World, plugin: &mut MossTank, handler: &str) {
    send(world, plugin, handler, ActionValue::None);
}

/// The handler a click on `list`'s column `column` fires in the client, and
/// the `visible` binding of the list's page. A left click on a column goes to
/// the column's own handler and, only where it has none, to the list's
/// `onchange`: the client does not select the row by itself. A right click
/// goes to the list's `onrightclick`, whatever the column; a list with a
/// context menu opens that instead.
fn handler_of(list: List, mouse: Mouse, column: usize) -> (Option<String>, String) {
    let binding = |expression: &str| -> String {
        let name = expression.strip_prefix('{').unwrap().strip_suffix('}');
        name.unwrap().to_owned()
    };
    let main = WINDOWS.iter().find(|window| window.id == "main").unwrap();
    let document = Document::parse(main.markup).unwrap();
    let selected = format!("{{{}}}", list.selected);
    let control = document
        .descendants()
        .find(|node| node.has_tag_name("list") && node.attribute("selected") == Some(&selected))
        .unwrap();
    let mut around = control.ancestors().skip(1);
    let page = around.find_map(|node| node.attribute("visible")).unwrap();
    let of = |tag: &'static str| -> Vec<Node<'_, '_>> {
        let children = control.children();
        children.filter(|node| node.has_tag_name(tag)).collect()
    };
    let columns = of("column");
    assert_eq!(columns.len().max(1), list.columns, "{list:?}");
    let handler = match mouse {
        Mouse::Left => {
            let own = columns.get(column).and_then(|own| own.attribute("onclick"));
            own.or_else(|| control.attribute("onchange"))
        }
        Mouse::Right if of("contextmenu").is_empty() => control.attribute("onrightclick"),
        Mouse::Right => None,
    };
    (handler.map(binding), binding(page))
}

/// The player clicks `list` in `column` on `row`, on the page in front.
/// Nothing is sent where the client sends nothing: below the last row, for a
/// click the markup names no handler for, and for a handler the window did
/// not declare as one that takes a row.
fn click(
    world: &mut World,
    plugin: &mut MossTank,
    list: List,
    mouse: Mouse,
    column: usize,
    row: i32,
) {
    let (handler, page) = handler_of(list, mouse, column);
    let shown = world.fake.panel_value(main_panel(world), &page);
    assert_eq!(shown, Some(UiValue::Bool(true)), "{page}: not in front");
    let Some(handler) = handler else { return };
    let kind = world.fake.ui.handler_kind(main_panel(world), &handler);
    let takes_a_row = format!("{kind:?}") == "Some(IntAction)";
    let on_a_row = usize::try_from(row).is_ok_and(|row| row < rows(world, list).len());
    if takes_a_row && on_a_row {
        send(world, plugin, &handler, ActionValue::Int(row));
    }
}

// ── What the window shows ───────────────────────────────────────────────

/// The rows, without the mark of the waypoint being walked to.
fn rows(world: &World, list: List) -> Vec<String> {
    let Some(UiValue::TextList(rows)) = world.fake.panel_value(main_panel(world), list.rows) else {
        panic!("{list:?} shows no rows");
    };
    let words = |row: &String| row.trim_start_matches("<<").trim().to_owned();
    rows.iter().map(words).collect()
}

/// The row the selection band is on: its number, and its words (none on an
/// empty list).
fn selected(world: &World, list: List) -> (i32, Option<String>) {
    let Some(UiValue::Int(row)) = world.fake.panel_value(main_panel(world), list.selected) else {
        panic!("{list:?} shows no selection");
    };
    let words = usize::try_from(row).ok();
    let words = words.and_then(|row| rows(world, list).get(row).cloned());
    (row, words)
}

fn without(rows: &[String], row: i32) -> Vec<String> {
    let mut left = rows.to_vec();
    left.remove(usize::try_from(row).unwrap());
    left
}

/// The number of the waypoint the route is heading for.
fn walked_to(world: &mut World, plugin: &mut MossTank) -> Option<usize> {
    let rows = world.ui_list(plugin, "RouteRows");
    rows.iter().position(|row| row.starts_with("<<"))
}

/// Every file the plugin keeps, with what is in it.
fn files(world: &World) -> Vec<(String, Option<String>)> {
    [&world.profiles, &world.plugin_data]
        .iter()
        .flat_map(|storage| {
            let file = |key: &str| (key.to_owned(), storage.get(key).map(str::to_owned));
            storage.keys().map(file).collect::<Vec<_>>()
        })
        .collect()
}

// ── A left click ────────────────────────────────────────────────────────

/// On any row, in any column: the row is selected, nothing is removed, and
/// but for the hand a click on Hands changes nothing else is either.
#[test]
fn a_left_click_selects_the_row_and_removes_nothing() {
    for list in LISTS {
        let (mut world, mut plugin) = (list.page)();
        let p = &mut plugin;
        world.tick(p);
        let listed = rows(&world, list);
        for column in 0..list.columns {
            let before = files(&world);
            for row in [2, 0, 3, 1] {
                click(&mut world, p, list, Mouse::Left, column, row);
                assert_eq!(rows(&world, list), listed, "{list:?} {column} {row}");
                assert_eq!(selected(&world, list).0, row, "{list:?} {column}");
            }
            world.tick(p);
            if (list.selected, column) != (ITEMS.selected, HANDS) {
                assert_eq!(files(&world), before, "{list:?} {column}");
            }
        }
    }
}

/// The Hands cell still changes the hand, of the row clicked, which is
/// selected with it; a cell that shows no hand selects its row alone.
#[test]
fn a_click_on_hands_changes_the_hand_and_selects_the_row() {
    let (mut world, mut plugin) = items_page();
    let p = &mut plugin;
    let hands = |world: &mut World, p: &mut MossTank| world.ui_list(p, "ItemHandsColumn");
    let mut shown = ["BothHands", "RightHand", "LeftHand", "BothHands"].to_vec();
    assert_eq!(hands(&mut world, p), shown);
    click(&mut world, p, ITEMS, Mouse::Left, HANDS, 1);
    shown[1] = "LeftHand";
    assert_eq!(hands(&mut world, p), shown);
    assert_eq!(selected(&world, ITEMS).0, 1);

    world.select_object(14);
    press(&mut world, p, "AddSelectedItem");
    shown.push("");
    assert_eq!(hands(&mut world, p), shown);
    click(&mut world, p, ITEMS, Mouse::Left, HANDS, 4);
    assert_eq!(hands(&mut world, p), shown);
    assert_eq!(selected(&world, ITEMS).0, 4);
}

/// The selection on the Route page chooses where a waypoint is inserted. The
/// waypoint being walked to is another matter, and stays what it was.
#[test]
fn a_waypoint_is_inserted_beside_the_one_clicked_and_the_walk_goes_on() {
    let (mut world, mut plugin) = route_page();
    let p = &mut plugin;
    let route = rows(&world, ROUTE);
    assert_eq!(walked_to(&mut world, p), Some(2));
    click(&mut world, p, ROUTE, Mouse::Left, 0, 1);
    assert_eq!(walked_to(&mut world, p), Some(2));
    let above = ActionValue::Text("Insert Above".to_owned());
    send(&mut world, p, "SelectRouteInsertMode", above);
    stand_at(&mut world, 99.0);
    press(&mut world, p, "AddRoutePoint");
    let inserted = rows(&world, ROUTE);
    assert!(inserted[1].contains("99"), "{inserted:?}");
    assert_eq!(without(&inserted, 1), route);
    assert_eq!(walked_to(&mut world, p), Some(3));
}

// ── A right click ───────────────────────────────────────────────────────

/// In any column, that row goes and the others stay. "Both" is a gem and
/// another consumable: the one clicked goes.
#[test]
fn a_right_click_removes_the_row_under_it() {
    for list in LISTS {
        for column in 0..list.columns {
            for row in [0, 1, 3] {
                let (mut world, mut plugin) = (list.page)();
                let listed = rows(&world, list);
                click(&mut world, &mut plugin, list, Mouse::Right, column, row);
                assert_eq!(
                    rows(&world, list),
                    without(&listed, row),
                    "{list:?} {column} {row}"
                );
            }
        }
    }
}

/// A row the list no longer has, as a click made just before the rows
/// changed names.
#[test]
fn a_right_click_on_a_row_that_is_gone_removes_nothing() {
    for list in LISTS {
        let (mut world, mut plugin) = (list.page)();
        let listed = rows(&world, list);
        let handler = handler_of(list, Mouse::Right, 0).0.unwrap();
        for row in [4, 99, -1] {
            send(&mut world, &mut plugin, &handler, ActionValue::Int(row));
            assert_eq!(rows(&world, list), listed, "{list:?} {row}");
        }
    }
}

/// The selection stays on its row when another row goes, above it or below
/// it; when its own goes it moves to the next one, or to the new last one.
#[test]
fn the_selection_follows_its_row() {
    for list in LISTS {
        // The row selected, the row removed; then the selection's number, and
        // the number its row had before.
        for (chosen, removed, now, before) in [
            // One above it, further up and next to it.
            (2, 0, 1, 2),
            (3, 2, 2, 3),
            // One below it, further down and next to it.
            (0, 3, 0, 0),
            (1, 2, 1, 1),
            // Its own row: the next one, or the last one left.
            (0, 0, 0, 1),
            (1, 1, 1, 2),
            (3, 3, 2, 2),
        ] {
            let (mut world, mut plugin) = (list.page)();
            let p = &mut plugin;
            let listed = rows(&world, list);
            click(&mut world, p, list, Mouse::Left, 0, chosen);
            click(&mut world, p, list, Mouse::Right, 0, removed);
            assert_eq!(rows(&world, list), without(&listed, removed));
            assert_eq!(
                selected(&world, list),
                (now, listed.get(before).cloned()),
                "{list:?}: {chosen} selected, {removed} removed"
            );
        }

        // Row after row, down to none.
        let (mut world, mut plugin) = (list.page)();
        let p = &mut plugin;
        let last = rows(&world, list).pop();
        click(&mut world, p, list, Mouse::Left, 0, 3);
        for left in [3, 2, 1, 0] {
            assert_eq!(selected(&world, list), (left, last.clone()), "{list:?}");
            click(&mut world, p, list, Mouse::Right, 0, 0);
        }
        assert_eq!(selected(&world, list), (0, None), "{list:?}");
    }
}

/// The rows left and the renumbered selection reach the window together, in
/// one call: the client then knows the selection has not moved, and leaves
/// the list where it is scrolled to.
#[test]
fn a_removal_shows_the_rows_and_the_selection_at_once() {
    for list in LISTS {
        let (mut world, mut plugin) = (list.page)();
        let p = &mut plugin;
        click(&mut world, p, list, Mouse::Left, 0, 3);
        let before = world.requests::<calls::UiPanelSet>().len();
        click(&mut world, p, list, Mouse::Right, 0, 0);
        let pushes = world.requests::<calls::UiPanelSet>().split_off(before);
        let holds = |push: &PanelValues, name| push.values.iter().any(|value| value.name == name);
        let of_the_list: Vec<_> = pushes
            .iter()
            .map(|push| (holds(push, list.rows), holds(push, list.selected)))
            .filter(|(rows, selected)| *rows || *selected)
            .collect();
        assert_eq!(of_the_list, [(true, true)], "{list:?}");
    }
}

/// A consumable added takes the place an earlier removal left, above the
/// ones added since: the selection stays on its row then too.
#[test]
fn the_selection_stays_on_its_consumable_when_one_is_added_above_it() {
    let (mut world, mut plugin) = consumables_page();
    let p = &mut plugin;
    for phial in [20, 21] {
        world.select_object(phial);
        press(&mut world, p, "AddSelectedConsumable");
    }
    let vulnerability = "Iron Phial of Vulnerability";
    click(&mut world, p, CONSUMABLES, Mouse::Left, 0, 5);
    click(&mut world, p, CONSUMABLES, Mouse::Right, 0, 4);
    world.select_object(22);
    press(&mut world, p, "AddSelectedConsumable");
    assert_eq!(
        rows(&world, CONSUMABLES)[4..],
        ["Iron Phial of Acid", vulnerability]
    );
    assert_eq!(
        selected(&world, CONSUMABLES),
        (5, Some(vulnerability.to_owned()))
    );
}

/// The Buffs lists are sorted, so a buff added may land above the selected
/// one: the selection stays on its buff. The other list's is its own.
#[test]
fn the_selection_stays_on_its_buff_when_one_is_added_above_it() {
    for (list, other, picker) in [
        (EXTRA_BUFFS, EXCLUDED_BUFFS, "ShowExtraBuffPicker"),
        (EXCLUDED_BUFFS, EXTRA_BUFFS, "ShowBlacklistedBuffPicker"),
    ] {
        let (mut world, mut plugin) = buffs_page();
        let p = &mut plugin;
        let chosen = rows(&world, list)[2].clone();
        click(&mut world, p, list, Mouse::Left, 0, 2);
        click(&mut world, p, other, Mouse::Left, 0, 1);
        let others = selected(&world, other);
        press(&mut world, p, picker);
        send(&mut world, p, "PickBuffAt", ActionValue::Int(0));
        assert_eq!(rows(&world, list)[0], "Spell 1", "{list:?}");
        assert_eq!(selected(&world, list), (3, Some(chosen)), "{list:?}");
        assert_eq!(selected(&world, other), others, "{list:?}");
    }
}

/// A right click takes the buff out of the saved profile, out of the table of
/// the list clicked; a left click saves nothing (tested above for every list).
#[test]
fn a_right_click_takes_the_buff_out_of_the_saved_profile() {
    for (list, table, left) in [
        (EXTRA_BUFFS, "ExtraBuffSpells", [2, 6, 8]),
        (EXCLUDED_BUFFS, "AntiExtraBuffSpells", [3, 7, 9]),
    ] {
        let (mut world, mut plugin) = buffs_page();
        click(&mut world, &mut plugin, list, Mouse::Right, 0, 1);
        let saved = world.profiles.get("mosstank/profiles/Clicks.usd").unwrap();
        let database = VtankDatabase::parse(saved).unwrap();
        let ids = |table: &str| -> Vec<i32> {
            let rows = &database.find(table).unwrap().rows;
            rows.iter()
                .map(|row| row.cells[0].as_int().unwrap())
                .collect()
        };
        assert_eq!(ids(table), left, "{table}");
        assert_eq!(
            ids("ExtraBuffSpells").len() + ids("AntiExtraBuffSpells").len(),
            7
        );
    }
}

// ── The Remove buttons ──────────────────────────────────────────────────

/// They act on the row the window shows selected: the one clicked, then the
/// one that took its place.
#[test]
fn the_remove_buttons_remove_the_selected_row() {
    for (list, remove) in [
        (ITEMS, "RemoveSelectedItem"),
        (CONSUMABLES, "RemoveSelectedConsumable"),
    ] {
        let (mut world, mut plugin) = (list.page)();
        let p = &mut plugin;
        let listed = rows(&world, list);
        click(&mut world, p, list, Mouse::Left, 0, 2);
        press(&mut world, p, remove);
        assert_eq!(rows(&world, list), without(&listed, 2), "{remove}");
        assert_eq!(selected(&world, list), (2, Some(listed[3].clone())));
        press(&mut world, p, remove);
        assert_eq!(rows(&world, list), listed[..2], "{remove}");
    }
}

// ── While a profile loads ───────────────────────────────────────────────

/// Another settings profile begins to load, with the same rows the other way
/// round. The big loot profile that loads with it makes it take some ticks,
/// and the window shows the rows of the set before until it is over.
fn begin_a_long_load(world: &mut World, plugin: &mut MossTank) {
    use mosstank_formats::{fixtures, utl};
    let loading = |plugin: &MossTank| plugin.tank().unwrap().is_loading_profiles();
    let mut loot = utl::try_read(Some(&fixtures::read_vtank("loot-c.utl"))).unwrap();
    let rules = loot.rules.clone();
    while loot.rules.len() < 3000 {
        loot.rules.extend(rules.iter().cloned());
    }
    let big = "mosstank/loot/Big.utl";
    world.profiles.insert(big, &utl::write(&loot));
    let pick = ActionValue::Text("Big".to_owned());
    send(world, plugin, "SelectLootProfile", pick);
    for _ in 0..200 {
        world.tick(plugin);
    }
    assert!(!loading(plugin));

    let profile = world.profiles.get("mosstank/profiles/Clicks.usd");
    let mut database = VtankDatabase::parse(profile.unwrap()).unwrap();
    for table in ["BuffedItems", "GemFoodItems", "AssistItems"] {
        database.find_mut(table).unwrap().rows.reverse();
    }
    let reversed = "mosstank/profiles/Reversed.usd";
    world.profiles.insert(reversed, &database.render());
    world.vt(plugin, "settings load Reversed");
    assert!(loading(plugin), "loaded at once: this proves nothing");
}

/// A row clicked then is one of the set before, and its number another row of
/// the set that loads: neither button does anything with it. The click ends
/// the wait, as any does, so the next one is on the rows it was made on.
#[test]
fn a_row_clicked_while_a_profile_loads_is_left_alone() {
    let sorted = |world: &World, list: List| {
        let mut rows = rows(world, list);
        rows.sort();
        rows
    };
    for list in LISTS {
        for mouse in [Mouse::Right, Mouse::Left] {
            let (mut world, mut plugin) = (list.page)();
            let p = &mut plugin;
            click(&mut world, p, list, Mouse::Left, 0, 2);
            let (listed, chosen) = (rows(&world, list), selected(&world, list).1);
            begin_a_long_load(&mut world, p);
            assert_eq!(rows(&world, list), listed, "{list:?}");

            click(&mut world, p, list, mouse, 0, 0);
            assert!(!p.tank().unwrap().is_loading_profiles());
            let mut all = listed.clone();
            all.sort();
            assert_eq!(sorted(&world, list), all, "{list:?} {mouse:?}");
            assert_eq!(selected(&world, list).1, chosen, "{list:?} {mouse:?}");

            let shown = rows(&world, list);
            click(&mut world, p, list, Mouse::Right, 0, 0);
            assert_eq!(rows(&world, list), without(&shown, 0), "{list:?}");
        }
    }
}

/// Only a row's number is void then. What a switch, a choice, a menu, a field
/// or a button says does not hang on the rows shown.
#[test]
fn what_takes_no_row_works_while_a_profile_loads() {
    let (mut world, mut plugin) = items_page();
    let p = &mut plugin;
    let text = |text: &str| ActionValue::Text(text.to_owned());
    for (handler, value, name, expected) in [
        // The client tells a switch as a number too.
        (
            "SetCompsHudShown",
            ActionValue::from_bool(true),
            "CompsHudShown",
            UiValue::Bool(true),
        ),
        (
            "SetMagFilterType",
            ActionValue::Int(3),
            "MagFilterType",
            UiValue::Int(3),
        ),
        (
            "SelectRouteInsertMode",
            text("Insert Above"),
            "SelectedRouteInsertMode",
            UiValue::Text("Insert Above".to_owned()),
        ),
        (
            "SetRouteChatDraft",
            text("/ub count"),
            "RouteChatDraft",
            UiValue::Text("/ub count".to_owned()),
        ),
        (
            "ShowRoute",
            ActionValue::None,
            "RouteVisible",
            UiValue::Bool(true),
        ),
    ] {
        begin_a_long_load(&mut world, p);
        assert_ne!(world.ui(p, name), expected, "{handler}");
        send(&mut world, p, handler, value);
        assert_eq!(world.ui(p, name), expected, "{handler}");
    }
}
