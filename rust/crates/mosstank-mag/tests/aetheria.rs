//! The Aetheria revealer.
//!
//! Source: Mag-Tools `Mag-Tools/Macros/IdleActionManager.cs` at 43ee2ec:
//! the Aetheria Mana Stone on a Coalesced Aetheria, in peace mode, with no
//! container open and nothing in flight, every 4 seconds.

use ac_plugin_abi::combat::CombatMode;
use ac_plugin_abi::items::{InventoryItem, ItemStatus};
use ac_plugin_abi::world::{ObjectChange, ObjectChangeKind, WorldObject};
use mosstank_mag::aetheria::{AetheriaRevealer, COALESCED, MANA_STONE, MAX_ATTEMPTS};
use mosstank_mag::testing::FakeMagHost;

const STONE: u32 = 10;

fn item(object_id: u32, name: &str) -> InventoryItem {
    InventoryItem {
        object_id,
        name: name.to_owned(),
        ..InventoryItem::default()
    }
}

fn change(object_id: u32, name: &str) -> ObjectChange {
    ObjectChange {
        object_id,
        kind: ObjectChangeKind::Created,
        revision: 1,
        changed_fields: 0,
        current: Some(WorldObject {
            object_id,
            name: name.to_owned(),
            ..WorldObject::default()
        }),
    }
}

/// An idle character in peace, carrying the stone and `aetheria`.
fn idle_with(aetheria: &[u32]) -> FakeMagHost {
    let mut host = FakeMagHost::new();
    host.meta.combat_mode = CombatMode::Peace;
    host.meta.item_state.is_available = true;
    host.meta.owned_items = vec![item(STONE, MANA_STONE)];
    host.meta
        .owned_items
        .extend(aetheria.iter().map(|&id| item(id, COALESCED)));
    host
}

/// A frame every 100 ms for `seconds`.
fn run(revealer: &mut AetheriaRevealer, host: &mut FakeMagHost, seconds: u32) {
    for _ in 0..seconds * 10 {
        revealer.tick(host);
        host.now_ms += 100.0;
    }
}

#[test]
fn each_coalesced_aetheria_is_revealed_four_seconds_apart() {
    let mut host = idle_with(&[20, 21]);
    let mut revealer = AetheriaRevealer::default();
    run(&mut revealer, &mut host, 3);
    assert_eq!(host.applied, vec![(STONE, 20)]);
    // Revealed: it has another name now.
    host.meta.owned_items[1].name = "Aetheria".to_owned();
    run(&mut revealer, &mut host, 3);
    assert_eq!(host.applied, vec![(STONE, 20), (STONE, 21)]);
}

#[test]
fn nothing_is_used_until_the_character_is_idle_in_peace() {
    type Arrange = fn(&mut FakeMagHost);
    let blocks: [(&str, Arrange); 6] = [
        ("combat", |h| h.meta.combat_mode = CombatMode::Melee),
        ("container", |h| h.meta.open_container = 99),
        ("busy", |h| h.meta.item_state.is_busy = true),
        ("equipping", |h| h.meta.equipment_busy = true),
        ("moving", |h| h.meta.navigation.is_moving = true),
        ("listing", |h| h.complete = false),
    ];
    for (name, block) in blocks {
        let mut host = idle_with(&[20]);
        let mut revealer = AetheriaRevealer::default();
        block(&mut host);
        run(&mut revealer, &mut host, 10);
        assert!(host.applied.is_empty(), "{name}");
        // It is still remembered once the character is idle.
        let now = host.now_ms;
        host = idle_with(&[20]);
        host.now_ms = now;
        run(&mut revealer, &mut host, 2);
        assert_eq!(host.applied, vec![(STONE, 20)], "{name}");
    }
}

#[test]
fn the_pack_is_not_looked_through_again_until_either_item_arrives() {
    let mut host = idle_with(&[]);
    let mut revealer = AetheriaRevealer::default();
    run(&mut revealer, &mut host, 10);
    assert_eq!(host.owned_listings, 1);
    revealer.on_object_changed(&change(30, "Aetheria"));
    run(&mut revealer, &mut host, 10);
    assert_eq!(host.owned_listings, 1);

    host.meta.owned_items = vec![item(20, COALESCED)];
    revealer.on_object_changed(&change(20, COALESCED));
    run(&mut revealer, &mut host, 10);
    assert!(host.applied.is_empty(), "no stone");
    host.meta.owned_items.push(item(STONE, MANA_STONE));
    revealer.on_object_changed(&change(STONE, MANA_STONE));
    run(&mut revealer, &mut host, 2);
    assert_eq!(host.applied, vec![(STONE, 20)]);
}

#[test]
fn one_that_never_changes_is_left_alone_until_the_next_session() {
    let mut host = idle_with(&[20]);
    let mut revealer = AetheriaRevealer::default();
    run(&mut revealer, &mut host, 60);
    assert_eq!(host.applied.len(), MAX_ATTEMPTS as usize);
    revealer.on_object_changed(&change(20, COALESCED));
    run(&mut revealer, &mut host, 60);
    assert_eq!(host.applied.len(), MAX_ATTEMPTS as usize);
    revealer.reset();
    run(&mut revealer, &mut host, 2);
    assert_eq!(host.applied.len(), MAX_ATTEMPTS as usize + 1);
}

#[test]
fn a_busy_client_costs_no_attempt() {
    let mut host = idle_with(&[20]);
    host.apply_answers = vec![ItemStatus::Busy; 5].into();
    let mut revealer = AetheriaRevealer::default();
    run(&mut revealer, &mut host, 60);
    assert_eq!(host.applied.len(), 5 + MAX_ATTEMPTS as usize);
}

#[test]
fn the_macros_turn_is_wanted_only_with_something_to_reveal() {
    let mut host = idle_with(&[20]);
    host.meta.combat_mode = CombatMode::Melee;
    let mut revealer = AetheriaRevealer::default();
    assert!(revealer.wants_turn(&mut host));
    host.meta.open_container = 99;
    assert!(!revealer.wants_turn(&mut host), "the looter's");
    host.meta.open_container = 0;
    assert!(revealer.wants_turn(&mut host));
    host.meta.owned_items.truncate(1);
    assert!(!revealer.wants_turn(&mut host));
    assert!(!revealer.is_pending());
}

#[test]
fn a_turn_held_without_a_use_is_given_back_for_a_while() {
    let mut host = idle_with(&[20]);
    host.meta.combat_mode = CombatMode::Melee;
    let mut revealer = AetheriaRevealer::default();
    let mut ask = |host: &mut FakeMagHost, seconds: u32| {
        let mut held = 0;
        for _ in 0..seconds {
            held += u32::from(revealer.wants_turn(host));
            host.now_ms += 1_000.0;
        }
        held
    };
    assert_eq!(ask(&mut host, 60), 16);
    // A minute after it was given back it is held again.
    assert!(ask(&mut host, 20) > 0);
}

#[test]
fn a_hold_another_rule_broke_off_starts_afresh() {
    let mut host = idle_with(&[20]);
    host.meta.combat_mode = CombatMode::Melee;
    let mut revealer = AetheriaRevealer::default();
    assert!(revealer.wants_turn(&mut host));
    // A fight of half a minute.
    host.now_ms += 30_000.0;
    assert!(revealer.wants_turn(&mut host));
}
