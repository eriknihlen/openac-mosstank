//! A corpse killed by this character's summoned pet is this character's
//! kill: the server names the pet as the killer, and the looter knows the
//! pet by the owner the server sent when it appeared (issue #58).

mod common;

use ac_plugin_abi::world::{ObjectClass, WorldObject};
use common::{PLAYER, World, chain_corpse, enabled_settings, expression_rule};
use mosstank_loot::LootController;
use mosstank_loot::host::LootCorpse;
use mosstank_loot::pet_kills::PET_SEARCH_INTERVAL_SECONDS;
use mosstank_settings::model::LootSettings;

const CORPSE: u32 = 0x7000_5800;
const SECOND_CORPSE: u32 = 0x7000_5801;
const PET: u32 = 0x8000_5810;
const OTHER_PET: u32 = 0x8000_5811;
const SOMEONE_ELSE: u32 = 0x5000_0999;

/// A summoned pet in the world, `owner`'s.
fn pet(object_id: u32, name: &str, owner: u32) -> WorldObject {
    WorldObject {
        object_id,
        weenie_class_id: 0x9000,
        name: name.to_owned(),
        object_class: ObjectClass::CombatPet,
        item_type: 0x10,
        pet_owner_id: owner,
        ..WorldObject::default()
    }
}

/// A described corpse at arm's reach, killed by `killer`.
fn killed_by(object_id: u32, killer: &str) -> LootCorpse {
    LootCorpse {
        long_description: format!("Killed by {killer}."),
        ..chain_corpse(object_id, 3.0)
    }
}

/// Looting by the profile alone: no other player's corpses.
fn settings() -> LootSettings {
    LootSettings {
        scan_interval_seconds: 0.05,
        ..enabled_settings(vec![expression_rule("*")])
    }
}

#[test]
fn a_corpse_the_characters_pet_killed_is_looted() {
    let mut world = World {
        creatures: vec![pet(PET, "Fire Golem", PLAYER)],
        corpses: vec![killed_by(CORPSE, "Fire Golem")],
        ..World::default()
    };
    let mut controller = LootController::new(settings());

    assert!(controller.tick(&mut world, 0.25, true));
    assert_eq!(world.opened, [CORPSE]);
}

#[test]
fn another_players_pet_of_the_same_name_is_not_the_characters() {
    let mut world = World {
        creatures: vec![pet(OTHER_PET, "Fire Golem", SOMEONE_ELSE)],
        corpses: vec![killed_by(CORPSE, "Fire Golem")],
        ..World::default()
    };
    let mut controller = LootController::new(settings());

    for _ in 0..10 {
        assert!(!controller.tick(&mut world, 1.0, true));
    }
    assert!(world.opened.is_empty());
    // Still left alone past the age at which a stranger's corpse could be
    // looted (with that option, off here): not this character's kill.
    assert!(!controller.tick(&mut world, 100.0, true));
    assert!(world.opened.is_empty());
}

#[test]
fn a_pet_gone_after_the_kill_still_makes_it_the_characters() {
    let mut world = World {
        creatures: vec![pet(PET, "Fire Golem", PLAYER)],
        corpses: vec![killed_by(CORPSE, "Fire Golem")],
        ..World::default()
    };
    let mut controller = LootController::new(settings());
    assert!(controller.tick(&mut world, 0.25, true));
    assert_eq!(world.opened, [CORPSE]);

    // The pet despawned; its next kill lies there, and a profile change
    // (which resets the looter) does not forget it.
    controller.reset(&mut world);
    world.requested = 0;
    world.opened.clear();
    world.creatures.clear();
    world.corpses = vec![killed_by(SECOND_CORPSE, "Fire Golem")];

    assert!(controller.tick(&mut world, 0.25, true));
    assert_eq!(world.opened, [SECOND_CORPSE]);
}

#[test]
fn a_remembered_pet_name_counts_whoever_owns_the_pet_now_in_sight() {
    // The description names only the pet: once this character's pet of
    // that name has been seen, a kill by that name reads as its own.
    let mut world = World {
        creatures: vec![pet(PET, "Fire Golem", PLAYER)],
        corpses: vec![killed_by(CORPSE, "Fire Golem")],
        ..World::default()
    };
    let mut controller = LootController::new(settings());
    assert!(controller.tick(&mut world, 0.25, true));

    controller.reset(&mut world);
    world.requested = 0;
    world.opened.clear();
    world.creatures = vec![pet(OTHER_PET, "Fire Golem", SOMEONE_ELSE)];
    world.corpses = vec![killed_by(SECOND_CORPSE, "Fire Golem")];

    assert!(controller.tick(&mut world, 0.25, true));
    assert_eq!(world.opened, [SECOND_CORPSE]);
}

#[test]
fn the_pets_are_forgotten_with_the_session_and_for_another_character() {
    let mut world = World {
        creatures: vec![pet(PET, "Fire Golem", PLAYER)],
        corpses: vec![killed_by(CORPSE, "Fire Golem")],
        ..World::default()
    };
    let mut controller = LootController::new(settings());
    assert!(controller.tick(&mut world, 0.25, true));

    // The session ended: the gone pet's next kill is nobody's.
    controller.forget_own_pets();
    controller.reset(&mut world);
    world.requested = 0;
    world.opened.clear();
    world.creatures.clear();
    world.corpses = vec![killed_by(SECOND_CORPSE, "Fire Golem")];
    for _ in 0..5 {
        assert!(!controller.tick(&mut world, 1.0, true));
    }
    assert!(world.opened.is_empty());

    // The pet is back: the next search, within the search interval,
    // learns it again.
    world.creatures = vec![pet(PET, "Fire Golem", PLAYER)];
    let mut ticks = 0;
    while world.opened.is_empty() && ticks < 3 {
        controller.tick(&mut world, PET_SEARCH_INTERVAL_SECONDS / 2.0, true);
        ticks += 1;
    }
    assert_eq!(world.opened, [SECOND_CORPSE]);

    // Another character logs in: its own pets only.
    controller.reset(&mut world);
    world.requested = 0;
    world.opened.clear();
    world.creatures.clear();
    world.character_id = SOMEONE_ELSE;
    world.corpses = vec![killed_by(CORPSE, "Fire Golem")];
    for _ in 0..5 {
        assert!(!controller.tick(&mut world, 1.0, true));
    }
    assert!(world.opened.is_empty());
}

#[test]
fn a_rare_the_pet_killed_is_looted_with_rare_only_looting() {
    let mut world = World {
        creatures: vec![pet(PET, "Fire Golem", PLAYER)],
        corpses: vec![LootCorpse {
            is_generated_rare: true,
            long_description: "Killed by Fire Golem. This corpse generated a rare item!".to_owned(),
            ..chain_corpse(CORPSE, 3.0)
        }],
        ..World::default()
    };
    let mut controller = LootController::new(LootSettings {
        loot_only_rare_corpses: true,
        ..settings()
    });

    assert!(controller.tick(&mut world, 0.25, true));
    assert_eq!(world.opened, [CORPSE]);
}

#[test]
fn the_characters_own_kill_reads_no_object_table() {
    let mut world = World::with_corpses(vec![chain_corpse(CORPSE, 3.0)]);
    let mut controller = LootController::new(settings());

    assert!(controller.tick(&mut world, 0.25, true));
    assert_eq!(world.opened, [CORPSE]);
    assert_eq!(world.object_table_reads, 0);
}

#[test]
fn another_players_kills_search_the_object_table_only_now_and_then() {
    let mut world = World::with_corpses(vec![killed_by(CORPSE, "Stranger")]);
    let mut controller = LootController::new(settings());

    // Ten seconds of frames, a tenth of a second apart.
    for _ in 0..100 {
        assert!(!controller.tick(&mut world, 0.1, true));
    }
    assert!(world.opened.is_empty());
    let most = (10.0 / PET_SEARCH_INTERVAL_SECONDS).ceil() as usize + 1;
    assert!(
        (1..=most).contains(&world.object_table_reads),
        "{} searches",
        world.object_table_reads
    );
}

#[test]
fn a_pet_seen_appearing_counts_though_gone_before_its_corpse_is_judged() {
    let mut world = World::with_corpses(vec![killed_by(CORPSE, "Fire Golem")]);
    let mut controller = LootController::new(settings());
    // Another player's pet is not remembered; this character's is.
    controller.observe_object(PLAYER, &pet(OTHER_PET, "Ice Golem", SOMEONE_ELSE));
    controller.observe_object(PLAYER, &pet(PET, "Fire Golem", PLAYER));

    assert!(controller.tick(&mut world, 0.25, true));
    assert_eq!(world.opened, [CORPSE]);

    controller.reset(&mut world);
    world.requested = 0;
    world.opened.clear();
    world.corpses = vec![killed_by(SECOND_CORPSE, "Ice Golem")];
    for _ in 0..5 {
        assert!(!controller.tick(&mut world, 1.0, true));
    }
    assert!(world.opened.is_empty());
}
