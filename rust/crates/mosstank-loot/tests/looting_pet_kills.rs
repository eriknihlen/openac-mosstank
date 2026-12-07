//! A corpse killed by a pet: the server names a pet after its owner,
//! "<Owner>'s <pet>", so the kill is the owner's (issue #58).

mod common;

use ac_plugin_abi::social::FellowMember;
use common::{World, chain_corpse, enabled_settings, expression_rule};
use mosstank_loot::LootController;
use mosstank_loot::host::LootCorpse;
use mosstank_settings::model::LootSettings;

const CORPSE: u32 = 0x7000_5800;

/// A described corpse at arm's reach, killed by `killer`.
fn killed_by(killer: &str) -> LootCorpse {
    LootCorpse {
        long_description: format!("Killed by {killer}."),
        ..chain_corpse(CORPSE, 3.0)
    }
}

/// Looting by the profile alone: no other player's corpses.
fn settings() -> LootSettings {
    LootSettings {
        scan_interval_seconds: 0.05,
        ..enabled_settings(vec![expression_rule("*")])
    }
}

fn fellow(name: &str, share_loot: bool) -> FellowMember {
    FellowMember {
        object_id: 0x5000_0002,
        name: name.to_owned(),
        share_loot,
        ..FellowMember::default()
    }
}

/// Whether the looter opens the corpse within `seconds` of frames.
fn opens_within(world: &mut World, controller: &mut LootController, seconds: u32) -> bool {
    for _ in 0..seconds {
        controller.tick(world, 1.0, true);
        if !world.opened.is_empty() {
            return true;
        }
    }
    false
}

#[test]
fn a_corpse_the_characters_pet_killed_is_looted() {
    let mut world = World::with_corpses(vec![killed_by("Tester's Fire Golem")]);
    let mut controller = LootController::new(settings());

    assert!(controller.tick(&mut world, 0.25, true));
    assert_eq!(world.opened, [CORPSE]);
}

#[test]
fn an_admin_characters_pet_is_named_without_the_plus() {
    let mut world = World {
        name: "+Tester".to_owned(),
        ..World::with_corpses(vec![killed_by("tester's Fire Golem")])
    };
    let mut controller = LootController::new(settings());

    assert!(controller.tick(&mut world, 0.25, true));
    assert_eq!(world.opened, [CORPSE]);
}

#[test]
fn the_characters_own_kill_is_looted_as_before() {
    let mut world = World {
        name: "+Tester".to_owned(),
        ..World::with_corpses(vec![chain_corpse(CORPSE, 3.0)])
    };
    let mut controller = LootController::new(settings());

    assert!(controller.tick(&mut world, 0.25, true));
    assert_eq!(world.opened, [CORPSE]);
}

#[test]
fn a_strangers_pet_kill_is_not_the_characters() {
    let mut world = World::with_corpses(vec![killed_by("Stranger's Fire Golem")]);
    let mut controller = LootController::new(settings());

    assert!(!opens_within(&mut world, &mut controller, 120));

    // With other players' corpses on, it is looted as a stranger's: once
    // it has lain for 100 s.
    let mut world = World::with_corpses(vec![killed_by("Stranger's Fire Golem")]);
    let mut controller = LootController::new(LootSettings {
        loot_all_corpses: true,
        ..settings()
    });
    assert!(!opens_within(&mut world, &mut controller, 99));
    assert!(opens_within(&mut world, &mut controller, 3));
}

#[test]
fn a_fellows_pet_kill_follows_the_fellow_rules() {
    // Fellow corpses off: left alone.
    let mut world = World {
        members: vec![fellow("Fellow", true)],
        ..World::with_corpses(vec![killed_by("Fellow's Fire Golem")])
    };
    let mut controller = LootController::new(settings());
    assert!(!opens_within(&mut world, &mut controller, 120));

    // On, with the fellowship sharing loot: at once.
    let fellows_on = || LootSettings {
        loot_fellow_corpses: true,
        ..settings()
    };
    let mut world = World {
        members: vec![fellow("Fellow", true)],
        ..World::with_corpses(vec![killed_by("Fellow's Fire Golem")])
    };
    let mut controller = LootController::new(fellows_on());
    assert!(controller.tick(&mut world, 0.25, true));
    assert_eq!(world.opened, [CORPSE]);

    // On, not sharing: once it has lain for 100 s.
    let mut world = World {
        members: vec![fellow("+Fellow", false)],
        ..World::with_corpses(vec![killed_by("fellow's Fire Golem")])
    };
    let mut controller = LootController::new(fellows_on());
    assert!(!opens_within(&mut world, &mut controller, 99));
    assert!(opens_within(&mut world, &mut controller, 3));
}

#[test]
fn a_killer_with_an_apostrophe_but_no_owner_is_read_as_it_was() {
    let mut world = World {
        name: "O'Brien".to_owned(),
        ..World::with_corpses(vec![killed_by("O'Brien")])
    };
    let mut controller = LootController::new(settings());
    assert!(controller.tick(&mut world, 0.25, true));
    assert_eq!(world.opened, [CORPSE]);

    let mut world = World {
        members: vec![fellow("D'Arcy", true)],
        ..World::with_corpses(vec![killed_by("D'Arcy")])
    };
    let mut controller = LootController::new(LootSettings {
        loot_fellow_corpses: true,
        ..settings()
    });
    assert!(controller.tick(&mut world, 0.25, true));
    assert_eq!(world.opened, [CORPSE]);

    // Not a pet of a character called "O".
    let mut world = World {
        name: "O".to_owned(),
        ..World::with_corpses(vec![killed_by("O'Brien")])
    };
    let mut controller = LootController::new(settings());
    assert!(!opens_within(&mut world, &mut controller, 10));
}

#[test]
fn the_characters_pets_rare_is_looted_with_rare_only_looting() {
    let mut world = World::with_corpses(vec![LootCorpse {
        is_generated_rare: true,
        long_description: "Killed by Tester's Fire Golem. This corpse generated a rare item!"
            .to_owned(),
        ..chain_corpse(CORPSE, 3.0)
    }]);
    let mut controller = LootController::new(LootSettings {
        loot_only_rare_corpses: true,
        ..settings()
    });

    assert!(controller.tick(&mut world, 0.25, true));
    assert_eq!(world.opened, [CORPSE]);
}

#[test]
fn a_fellows_pets_rare_is_left_as_a_fellows_rare_is() {
    let mut world = World {
        members: vec![fellow("Fellow", true)],
        ..World::with_corpses(vec![LootCorpse {
            is_generated_rare: true,
            long_description: "Killed by Fellow's Fire Golem. This corpse generated a rare item!"
                .to_owned(),
            ..chain_corpse(CORPSE, 3.0)
        }])
    };
    let mut controller = LootController::new(LootSettings {
        loot_fellow_corpses: true,
        ..settings()
    });

    assert!(!opens_within(&mut world, &mut controller, 120));
}
