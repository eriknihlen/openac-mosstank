//! The Loot log says why a described corpse is left alone (issue #61).

mod common;

use ac_plugin_abi::social::FellowMember;
use common::{
    Lines, World, approach_corpse, capture_log, enabled_settings, expression_rule, lines_with,
    undescribed,
};
use mosstank_loot::LootController;
use mosstank_loot::host::LootCorpse;
use mosstank_settings::model::LootSettings;

const CORPSE: u32 = 0x7000_6100;

fn killed_by(killer: &str, distance: f32) -> LootCorpse {
    LootCorpse {
        long_description: format!("Killed by {killer}."),
        ..approach_corpse(CORPSE, distance)
    }
}

fn settings(range: f64) -> LootSettings {
    LootSettings {
        corpse_approach_range: range,
        ..enabled_settings(vec![expression_rule("*")])
    }
}

fn looter(settings: LootSettings) -> (LootController, Lines) {
    let mut controller = LootController::new(settings);
    let log = capture_log(&mut controller);
    (controller, log)
}

fn tick(world: &mut World, controller: &mut LootController, times: usize) {
    for _ in 0..times {
        controller.tick(world, 1.0, true);
    }
}

#[test]
fn a_corpse_outside_the_approach_range_is_said_once() {
    let mut world = World::with_corpses(vec![undescribed(killed_by("Tester", 8.2))]);
    let (mut controller, log) = looter(settings(0.0));
    tick(&mut world, &mut controller, 2);
    assert!(lines_with(&log, "skipping").is_empty());

    world.corpses = vec![killed_by("Tester", 8.2)];
    tick(&mut world, &mut controller, 5);
    world.corpses = vec![killed_by("Tester", 12.0)];
    tick(&mut world, &mut controller, 5);
    assert_eq!(
        lines_with(&log, "skipping"),
        [
            "LootCorpse: skipping Corpse (0x70006100) at 8.2m: outside the corpse approach range (0m)"
        ]
    );
}

#[test]
fn a_corpse_that_will_be_looted_is_not_said_to_be_skipped() {
    // In the walk's range, and within arm's reach with the range at 0.
    for (range, distance) in [(40.0, 8.2), (0.0, 3.0)] {
        let mut world = World::with_corpses(vec![killed_by("Tester", distance)]);
        let (mut controller, log) = looter(settings(range));
        tick(&mut world, &mut controller, 1);
        assert!(lines_with(&log, "skipping").is_empty());
    }
}

#[test]
fn a_strangers_corpse_is_said_with_its_killer() {
    let mut world = World::with_corpses(vec![killed_by("Stranger", 8.2)]);
    let (mut controller, log) = looter(settings(40.0));
    tick(&mut world, &mut controller, 3);
    assert_eq!(
        lines_with(&log, "skipping"),
        [
            "LootCorpse: skipping Corpse (0x70006100) at 8.2m: killed by Stranger, and LootAllCorpses is off"
        ]
    );

    let (mut controller, log) = looter(LootSettings {
        loot_all_corpses: true,
        ..settings(40.0)
    });
    tick(&mut world, &mut controller, 120);
    assert_eq!(
        lines_with(&log, "skipping"),
        [
            "LootCorpse: skipping Corpse (0x70006100) at 8.2m: killed by Stranger, left until it is 100 seconds old"
        ]
    );
}

#[test]
fn a_fellows_corpse_is_said_even_with_all_corpses_on() {
    let mut world = World {
        members: vec![FellowMember {
            object_id: 0x5000_0002,
            name: "Fellow".to_owned(),
            share_loot: true,
            ..FellowMember::default()
        }],
        ..World::with_corpses(vec![killed_by("Fellow", 60.0)])
    };
    let (mut controller, log) = looter(LootSettings {
        loot_all_corpses: true,
        ..settings(40.0)
    });
    tick(&mut world, &mut controller, 2);
    // Nearer, the reason is another one, and it is said too.
    world.corpses = vec![killed_by("Fellow", 8.2)];
    tick(&mut world, &mut controller, 2);
    assert_eq!(
        lines_with(&log, "skipping"),
        [
            "LootCorpse: skipping Corpse (0x70006100) at 60.0m: outside the corpse approach range (40m)",
            "LootCorpse: skipping Corpse (0x70006100) at 8.2m: killed by Fellow (fellowship), and LootFellowCorpses is off",
        ]
    );
}
