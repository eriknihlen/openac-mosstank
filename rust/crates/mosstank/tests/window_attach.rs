//! What is drawn only for a window: not worked out while none shows the
//! session, brought up to date with the tick after one attaches, and
//! everything the macro relies on goes on without one.

mod common;

use ac_plugin_abi::calls;
use ac_plugin_abi::navigation::NavigationSnapshot;
use ac_plugin_abi::ui::{UiValue, WorldLabel};
use ac_plugin_abi::world::{ObjectClass, Position, WorldObject};
use ac_plugin_abi::{Event, TICK_SECONDS};
use common::World;
use mosstank::MossTank;

fn attach(world: &mut World, plugin: &mut MossTank) {
    world.attach_window();
    world.send(plugin, Event::WindowAttached(true));
}

/// What the client's main window holds for `name`.
fn shown(world: &World, name: &str) -> Option<UiValue> {
    let ui = &world.fake.ui;
    let main = ui
        .panels()
        .find(|panel| panel.descriptor.window_id == "main")?;
    world.fake.panel_value(main.id, name)
}

fn pushes(world: &World) -> usize {
    world.requests::<calls::UiPanelSet>().len()
}

/// Ticks for so many seconds.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn ticks_for(seconds: f64) -> usize {
    (seconds / TICK_SECONDS).round() as usize
}

#[test]
fn a_window_attached_to_a_session_without_one_shows_the_values_as_they_are() {
    let mut world = World::with_character("Barris");
    let mut plugin = world.enable();
    let p = &mut plugin;
    world.ticks(p, 20);
    let before = pushes(&world);
    assert_eq!(shown(&world, "LootEnabled"), Some(UiValue::Bool(false)));

    world.vt(p, "opt set EnableLooting true");
    world.act(p, "ShowMonsters");
    world.ticks(p, 40);
    assert_eq!(pushes(&world), before, "nobody sees the windows");
    assert_eq!(shown(&world, "LootEnabled"), Some(UiValue::Bool(false)));

    attach(&mut world, p);
    // A tick with work enough of its own leaves the push to the next.
    world.ticks(p, 2);
    assert_eq!(shown(&world, "LootEnabled"), Some(UiValue::Bool(true)));
    assert_eq!(shown(&world, "MonstersVisible"), Some(UiValue::Bool(true)));

    // With the window: a change is pushed as ever, and none after it left.
    world.vt(p, "opt set EnableLooting false");
    assert_eq!(shown(&world, "LootEnabled"), Some(UiValue::Bool(false)));
    world.fake.window_attached = false;
    world.send(p, Event::WindowAttached(false));
    let before = pushes(&world);
    world.vt(p, "opt set EnableLooting true");
    world.ticks(p, 40);
    assert_eq!(pushes(&world), before);
}

#[test]
fn a_plugin_started_with_a_window_pushes_from_the_start() {
    let mut world = World::with_character("Barris");
    world.attach_window();
    let mut plugin = world.enable();
    assert!(plugin.tank().expect("enabled").window_attached());
    world.vt(&mut plugin, "opt set EnableLooting true");
    world.ticks(&mut plugin, 20);
    assert_eq!(shown(&world, "LootEnabled"), Some(UiValue::Bool(true)));
}

/// One folder is listed a push, so the pickers follow in the ticks after.
#[test]
fn the_pickers_of_a_window_attached_follow_within_a_few_ticks() {
    let mut world = World::with_character("Barris");
    let mut plugin = world.enable();
    let p = &mut plugin;
    world.act(p, "ShowProfiles");
    world.ticks(p, 20);
    attach(&mut world, p);
    world.ticks(p, 20);
    world.fake.window_attached = false;
    world.send(p, Event::WindowAttached(false));

    world.profiles.insert("mosstank/metas/Board.met", "");
    world.profiles.insert("mosstank/navs/Road.nav", "");
    world.ticks(p, 20);
    attach(&mut world, p);
    world.ticks(p, 9);
    for (names, name) in [("MetaProfileNames", "Board"), ("RouteProfileNames", "Road")] {
        let Some(UiValue::TextList(listed)) = shown(&world, names) else {
            panic!("no {names}");
        };
        assert!(
            listed.iter().any(|line| line.contains(name)),
            "{names}: {listed:?}"
        );
    }
}

/// A character with a monster 5 m off and the client placing both.
fn beside_a_monster() -> (World, MossTank) {
    let mut world = World::with_character("Barris");
    let here = Position {
        cell_id: 0x0001_0001,
        is_outdoor: true,
        ..Position::default()
    };
    world.set_reply::<calls::NavigationSnapshot>(&NavigationSnapshot {
        is_available: true,
        local_object_id: 0x5000_0001,
        position: here.clone(),
        ..NavigationSnapshot::default()
    });
    let monster = WorldObject {
        object_id: 0x8000_0ABC,
        name: "Drudge Skulker".to_owned(),
        object_class: ObjectClass::Monster,
        is_landscape: true,
        position: Some(here),
        ..WorldObject::default()
    };
    world.set_reply::<calls::WorldObjects>(&vec![monster.clone()]);
    world.set_reply::<calls::WorldObject>(&Some(monster));
    let plugin = world.enable();
    (world, plugin)
}

fn labels(world: &World) -> Vec<Vec<WorldLabel>> {
    world.requests::<calls::UiLabelsShow>()
}

#[test]
fn name_tags_ask_for_appraisals_without_a_window_and_draw_with_one() {
    let (mut world, mut plugin) = beside_a_monster();
    let p = &mut plugin;
    world.ticks(p, ticks_for(2.0));
    assert_eq!(world.requests::<calls::WorldIdentify>(), [0x8000_0ABC]);
    assert!(labels(&world).is_empty(), "nobody sees the labels");

    attach(&mut world, p);
    world.tick(p);
    let drawn = labels(&world);
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0][0].text, "Drudge Skulker");
}

fn readout(world: &World) -> Option<(bool, usize)> {
    let ui = &world.fake.ui;
    ui.canvases()
        .find(|canvas| canvas.descriptor.canvas_id == "ub-clients")
        .map(|canvas| (canvas.visible, canvas.paint.len()))
}

#[test]
fn the_team_readout_is_painted_from_the_tick_a_window_attaches() {
    let mut world = World::with_character("Barris");
    let mut plugin = world.enable();
    let p = &mut plugin;
    world.command(p, "ub", "opt set NetworkUI.Enabled true");
    world.ticks(p, ticks_for(1.0));
    assert_eq!(readout(&world), Some((true, 0)), "there, and not painted");

    attach(&mut world, p);
    world.tick(p);
    let (visible, painted) = readout(&world).expect("the readout");
    assert!(visible && painted > 0);
}
