//! The UB tools on the plugin's own frame, through the shell (ported from
//! the C#'s `MossTankPanelTests.UbCommands`).

mod common;

use ac_plugin_abi::items::{InventoryItem, ItemResult, ItemStatus};
use ac_plugin_abi::{TICK_SECONDS, calls};
use common::{World, character};

fn bare(id: u32, name: &str) -> InventoryItem {
    InventoryItem {
        object_id: id,
        name: name.to_owned(),
        container_id: 0x5000_0001,
        stack_size: 1,
        ..InventoryItem::default()
    }
}

/// Ticks for so many seconds of the C#'s frames.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn ticks_for(seconds: f64) -> usize {
    (seconds / TICK_SECONDS).round() as usize
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.UbCommands.cs :: ClearBuggedRunsOnThePanelTickAndStopsWithTheSession
#[test]
fn clear_bugged_runs_on_the_panel_tick_and_stops_with_the_session() {
    let mut world = World::with_character("Test Character");
    world.set_reply::<calls::ItemsOwned>(&vec![
        bare(0x8000_0010, "Phantom"),
        bare(0x8000_0011, "Other"),
    ]);
    world.set_reply::<calls::WorldIdentify>(&ItemResult::of(ItemStatus::Started));
    let mut plugin = world.enable();
    world.tick(&mut plugin);
    world.clear_chat();

    world.command(&mut plugin, "ub", "clearbugged");
    world.ticks(&mut plugin, ticks_for(0.3));

    assert_eq!(
        "[UB] InventoryManager: ClearBugged: Identifying 2 items, to check for bugged items...",
        world.chat()[0]
    );
    assert_eq!(vec![0x8000_0010], world.requests::<calls::WorldIdentify>());

    world.fake.character = None;
    world.tick(&mut plugin);
    world.fake.character = Some(character("Test Character"));
    world.clear_chat();
    world.ticks(&mut plugin, ticks_for(20.0));

    assert_eq!(vec![0x8000_0010], world.requests::<calls::WorldIdentify>());
    assert!(
        !world
            .chat()
            .iter()
            .any(|line| line.starts_with("ClearBugged"))
    );
}

// ---- Not a port of a C# test: what holds the pass --------------------------
//
// The C# has no test for the owner the suspension report names; this one
// checks that a running give is named as the give, not as a command jump.

#[test]
fn a_running_give_is_named_as_what_holds_the_pass() {
    use ac_plugin_abi::navigation::NavigationSnapshot;
    use ac_plugin_abi::world::{ObjectClass, Position, WorldObject};

    let mut world = World::with_character("Barris");
    let here = Position {
        cell_id: 0x0001_0001,
        is_outdoor: true,
        ..Position::default()
    };
    world.set_reply::<calls::NavigationSnapshot>(&NavigationSnapshot {
        is_available: true,
        local_object_id: 1,
        position: here.clone(),
        ..NavigationSnapshot::default()
    });
    let mule = WorldObject {
        object_id: 0x5000_0ABC,
        name: "Mule".to_owned(),
        object_class: ObjectClass::Player,
        position: Some(here),
        ..WorldObject::default()
    };
    world.set_reply::<calls::WorldObjects>(&vec![mule.clone()]);
    world.set_reply::<calls::WorldObject>(&Some(mule));
    world.set_reply::<calls::ItemsOwned>(&vec![bare(0x8000_0010, "Pyreal")]);
    world.set_reply::<calls::ItemsGive>(&ItemResult::of(ItemStatus::Started));
    let mut plugin = world.enable();
    world.tick(&mut plugin);
    world.with_tank(&mut plugin, |tank, client| {
        tank.set_macro_running(client, true);
    });
    world.command(&mut plugin, "ub", "give Pyreal to Mule");
    world.ticks(&mut plugin, ticks_for(1.0));

    let lines = plugin.tank().expect("enabled").action_history_lines();
    assert!(
        lines
            .iter()
            .any(|line| line.ends_with("Pause: a profile give owns the character")),
        "{lines:?}"
    );
    assert!(
        !lines
            .iter()
            .any(|line| line.contains("a command jump owns the character")),
        "{lines:?}"
    );
}

// Not a port of a C# test: `/ub equip dequip` pauses the macro while it
// takes the gear off, and the pause is named as the equip run.
#[test]
fn a_running_dequip_pauses_the_macro_and_is_named_as_what_holds_the_pass() {
    use ac_plugin_abi::items::EquipmentItem;
    use ac_plugin_abi::world::ObjectClass;

    const SWORD: u32 = 0x8000_0020;
    const WEAPON_SLOT: u32 = 0x0100_0000;
    let mut world = World::with_character("Barris");
    let player = world.fake.character.as_ref().expect("in the world").id;
    world.set_reply::<calls::ItemsOwned>(&vec![InventoryItem {
        object_id: SWORD,
        name: "Sword".to_owned(),
        container_id: player,
        wielder_id: player,
        valid_locations: WEAPON_SLOT,
        equipped_location: WEAPON_SLOT,
        stack_size: 1,
        object_class: ObjectClass::MeleeWeapon,
        ..InventoryItem::default()
    }]);
    world.set_reply::<calls::EquipmentOwned>(&vec![EquipmentItem {
        object_id: SWORD,
        name: "Sword".to_owned(),
        valid_locations: WEAPON_SLOT,
        equipped_location: WEAPON_SLOT,
        container_id: player,
        wielder_id: player,
        ..EquipmentItem::default()
    }]);
    world.set_reply::<calls::ItemsMoveJoinStack>(&ItemResult::of(ItemStatus::Started));
    let mut plugin = world.enable();
    world.tick(&mut plugin);
    world.with_tank(&mut plugin, |tank, client| {
        tank.set_macro_running(client, true);
    });
    world.command(&mut plugin, "ub", "equip dequip");
    world.ticks(&mut plugin, ticks_for(1.0));

    assert_eq!(1, world.requests::<calls::ItemsMoveJoinStack>().len());
    let lines = plugin.tank().expect("enabled").action_history_lines();
    assert!(
        lines
            .iter()
            .any(|line| line.ends_with("Pause: an equip run owns the character")),
        "{lines:?}"
    );
}

// Not a port of a C# test: UtilityBelt takes no lock for `/ub autostack`
// (nor autocram, autopack or count), so the macro is not paused while it
// runs (register UB-15); the C# held the pass for it.
#[test]
fn a_running_autostack_does_not_pause_the_macro() {
    let mut world = World::with_character("Barris");
    let player = world.fake.character.as_ref().expect("in the world").id;
    let arrows = |id: u32, stack: i32| InventoryItem {
        object_id: id,
        weenie_class_id: 77,
        name: "Arrow".to_owned(),
        item_type: 0x80,
        container_id: player,
        stack_size: stack,
        maximum_stack_size: 10,
        ..InventoryItem::default()
    };
    world.set_reply::<calls::ItemsOwned>(&vec![arrows(20, 3), arrows(21, 8)]);
    world.set_reply::<calls::ItemsState>(&ac_plugin_abi::items::ItemState {
        is_available: true,
        ..ac_plugin_abi::items::ItemState::default()
    });
    world.set_reply::<calls::ItemsMerge>(&ItemResult::of(ItemStatus::Started));
    let mut plugin = world.enable();
    world.tick(&mut plugin);
    world.with_tank(&mut plugin, |tank, client| {
        tank.set_macro_running(client, true);
    });
    world.command(&mut plugin, "ub", "autostack");
    world.ticks(&mut plugin, ticks_for(1.0));

    assert!(
        world.chat().contains(&"[UB] AutoStack running".to_owned()),
        "{:?}",
        world.chat()
    );
    assert!(!world.requests::<calls::ItemsMerge>().is_empty());
    let lines = plugin.tank().expect("enabled").action_history_lines();
    assert!(
        !lines.iter().any(|line| line.contains("Pause:")),
        "{lines:?}"
    );
}

// Not a port of a C# test: the plugin hands the give the status-line notice
// that comes just before the server refuses a pet device whose pet is out,
// so that item is asked for again by a later give.

#[test]
fn a_pet_device_refused_while_its_pet_is_out_is_asked_for_again_later() {
    use ac_plugin_abi::Event;
    use ac_plugin_abi::items::{InventoryCommandKind, InventoryCompletion, ItemState};
    use ac_plugin_abi::navigation::NavigationSnapshot;
    use ac_plugin_abi::world::{ObjectClass, Position, WorldObject};

    let mut world = World::with_character("Barris");
    let here = Position {
        cell_id: 0x0001_0001,
        is_outdoor: true,
        ..Position::default()
    };
    world.set_reply::<calls::NavigationSnapshot>(&NavigationSnapshot {
        is_available: true,
        local_object_id: 1,
        position: here.clone(),
        ..NavigationSnapshot::default()
    });
    let mule = WorldObject {
        object_id: 0x5000_0ABC,
        name: "Mule".to_owned(),
        object_class: ObjectClass::Player,
        position: Some(here),
        ..WorldObject::default()
    };
    world.set_reply::<calls::WorldObjects>(&vec![mule.clone()]);
    world.set_reply::<calls::WorldObject>(&Some(mule));
    world.set_reply::<calls::ItemsOwned>(&vec![bare(0x8000_0010, "Golem Essence")]);
    world.set_reply::<calls::ItemsGive>(&ItemResult::of(ItemStatus::Started));
    let mut plugin = world.enable();
    world.tick(&mut plugin);

    world.command(&mut plugin, "ub", "give Golem Essence to Mule");
    world.ticks(&mut plugin, ticks_for(0.3));
    assert_eq!(1, world.requests::<calls::ItemsGive>().len());
    world.send(
        &mut plugin,
        Event::StatusTextReceived(
            "You must unsummon your pet before you can transfer this item!".to_owned(),
        ),
    );
    world.set_reply::<calls::ItemsState>(&ItemState {
        is_available: true,
        last_inventory_completion: InventoryCompletion {
            revision: 1,
            kind: InventoryCommandKind::Give,
            source_id: 0x8000_0010,
            weenie_error: 0x0426,
            refused: true,
        },
        ..ItemState::default()
    });
    world.ticks(&mut plugin, ticks_for(0.3));
    assert_eq!(1, world.requests::<calls::ItemsGive>().len());

    world.command(&mut plugin, "ub", "give Golem Essence to Mule");
    world.ticks(&mut plugin, ticks_for(0.3));
    assert_eq!(2, world.requests::<calls::ItemsGive>().len());
}

// Not a port of a C# test: the plugin hands the give the system line that
// names a non-player character too busy to take a gift, so the give asks
// again after a pause rather than dropping the item.

#[test]
fn a_target_too_busy_for_a_gift_is_asked_again_once_the_line_says_so() {
    use ac_plugin_abi::items::{InventoryCommandKind, InventoryCompletion, ItemState};
    use ac_plugin_abi::navigation::NavigationSnapshot;
    use ac_plugin_abi::world::{ObjectClass, Position, WorldObject};
    use ac_plugin_abi::{ChatLine, Event};

    let mut world = World::with_character("Barris");
    let here = Position {
        cell_id: 0x0001_0001,
        is_outdoor: true,
        ..Position::default()
    };
    world.set_reply::<calls::NavigationSnapshot>(&NavigationSnapshot {
        is_available: true,
        local_object_id: 1,
        position: here.clone(),
        ..NavigationSnapshot::default()
    });
    let collector = WorldObject {
        object_id: 0x7000_0ABC,
        name: "Collector".to_owned(),
        object_class: ObjectClass::Npc,
        position: Some(here),
        ..WorldObject::default()
    };
    world.set_reply::<calls::WorldObjects>(&vec![collector.clone()]);
    world.set_reply::<calls::WorldObject>(&Some(collector));
    world.set_reply::<calls::ItemsOwned>(&vec![bare(0x8000_0010, "Golem Essence")]);
    world.set_reply::<calls::ItemsGive>(&ItemResult::of(ItemStatus::Started));
    let mut plugin = world.enable();
    world.tick(&mut plugin);

    world.command(&mut plugin, "ub", "give Golem Essence to Collector");
    world.ticks(&mut plugin, ticks_for(0.3));
    assert_eq!(1, world.requests::<calls::ItemsGive>().len());
    // The answer carries no error and the item stays in the packs.
    world.set_reply::<calls::ItemsState>(&ItemState {
        is_available: true,
        last_inventory_completion: InventoryCompletion {
            revision: 1,
            kind: InventoryCommandKind::Give,
            source_id: 0x8000_0010,
            weenie_error: 0,
            refused: true,
        },
        ..ItemState::default()
    });
    world.send(
        &mut plugin,
        Event::ChatReceived(ChatLine {
            kind: 4,
            text: "Collector is too busy to accept gifts right now.".to_owned(),
            ..ChatLine::default()
        }),
    );
    world.ticks(&mut plugin, ticks_for(2.0));
    assert_eq!(2, world.requests::<calls::ItemsGive>().len());
}
