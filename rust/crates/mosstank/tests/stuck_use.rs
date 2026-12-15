//! An item use the server never answers is given up (register MACRO-3).

mod common;

use ac_plugin_abi::calls;
use ac_plugin_abi::social::{BusyState, RecoveryResult};
use common::World;
use common::automation::FakeAutomation;
use mosstank::MossTank;

const KIT: u32 = 0x5000_0001;

/// A use of `source` the client still waits on.
fn use_of(world: &mut World, source: u32, pending_inventory: bool) {
    world.automation().items_busy = true;
    world.set_reply::<calls::RecoveryBusyState>(&BusyState {
        busy_count: 1,
        pending_inventory,
        use_source: source,
        awaiting_use_completion: true,
        ..BusyState::default()
    });
}

/// The macro running, with a use waiting for its answer.
fn waiting() -> (World, MossTank) {
    let mut automation = FakeAutomation::combat_capable();
    automation.health = (100, 100);
    automation.stamina = (100, 100);
    automation.mana = (100, 100);
    let mut world = World::with_automation(automation);
    world.set_reply::<calls::RecoveryClearOneBusy>(&RecoveryResult {
        accepted: true,
        previous_count: 1,
        current_count: 0,
        message: String::new(),
    });
    let mut plugin = world.enable();
    world.act(&mut plugin, "ToggleCombat");
    use_of(&mut world, KIT, false);
    (world, plugin)
}

fn seconds(world: &mut World, plugin: &mut MossTank, count: usize) {
    for _ in 0..count * 2 {
        world.frame(plugin, 0.5);
    }
}

fn cleared(world: &World) -> usize {
    world.requests::<calls::RecoveryClearOneBusy>().len()
}

#[test]
fn a_use_never_answered_is_given_up_once_and_logged() {
    let (mut world, mut plugin) = waiting();

    seconds(&mut world, &mut plugin, 14);
    assert_eq!(cleared(&world), 0);
    seconds(&mut world, &mut plugin, 2);
    assert_eq!(cleared(&world), 1);
    assert!(
        world
            .infos()
            .iter()
            .any(|line| line.contains("action busy 1 -> 0") && line.contains("0x50000001")),
        "{:?}",
        world.infos()
    );

    world.automation().items_busy = false;
    seconds(&mut world, &mut plugin, 30);
    assert_eq!(cleared(&world), 1);
}

#[test]
fn a_new_use_or_an_answer_starts_the_wait_over() {
    let (mut world, mut plugin) = waiting();

    seconds(&mut world, &mut plugin, 10);
    use_of(&mut world, KIT + 1, false);
    seconds(&mut world, &mut plugin, 10);
    world.automation().items_busy = false;
    seconds(&mut world, &mut plugin, 1);
    world.automation().items_busy = true;
    seconds(&mut world, &mut plugin, 10);

    assert_eq!(cleared(&world), 0);
}

#[test]
fn a_moving_character_is_not_given_up_on() {
    let (mut world, mut plugin) = waiting();
    world.automation().navigation.is_moving = true;

    seconds(&mut world, &mut plugin, 30);

    assert_eq!(cleared(&world), 0);
}

#[test]
fn an_inventory_request_in_flight_is_left_alone() {
    let (mut world, mut plugin) = waiting();
    use_of(&mut world, KIT, true);

    seconds(&mut world, &mut plugin, 30);

    assert_eq!(cleared(&world), 0);
}

#[test]
fn a_stopped_macro_leaves_the_use_alone() {
    let (mut world, mut plugin) = waiting();
    world.act(&mut plugin, "ToggleCombat");

    seconds(&mut world, &mut plugin, 30);

    assert_eq!(cleared(&world), 0);
}

#[test]
fn one_long_frame_does_not_use_up_the_wait() {
    let (mut world, mut plugin) = waiting();

    for _ in 0..5 {
        world.frame(&mut plugin, 20.0);
    }

    assert_eq!(cleared(&world), 0);
}
