//! The looter's walk: which corpse it steers at, the two radii that bound
//! it, and what a lost pass does to it (`LootingTests.CorpseApproach.cs`).

mod common;

use ac_plugin_abi::navigation::{GoToState, NavigationStatus};
use common::{
    World, approach_corpse, capture_log, contains_line, enabled_settings, expression_rule,
    own_rare_corpse,
};
use mosstank_combat::mover::MOVER_INTERVAL_SECONDS;
use mosstank_formats::route::ClientPathing;
use mosstank_loot::LootController;
use mosstank_loot::corpse_approach::{
    ApproachTurn, CLIENT_WALK_ARRIVAL_METERS, CorpseApproachController,
    OWN_RARE_WALK_GIVE_UP_SECONDS,
};
use mosstank_loot::host::LootCorpse;
use mosstank_meta::scheduler::{MACRO_RULE_TABLE, MacroRuleSlot};
use mosstank_settings::model::LootSettings;

/// `ApproachSettings`.
fn approach_settings(range: f64, walk_to_own_rares: bool) -> LootSettings {
    LootSettings {
        corpse_approach_range: range,
        scan_interval_seconds: 0.05,
        walk_to_own_rare_corpses: walk_to_own_rares,
        ..enabled_settings(vec![expression_rule("*")])
    }
}

/// `ApproachAutomation`: the corpses, and the character in the world at
/// the origin facing north.
fn approach_world(corpses: Vec<LootCorpse>) -> World {
    World {
        navigation_available: true,
        navigation_position: ac_plugin_abi::world::Position {
            cell_id: 0x7F7F_0001,
            is_outdoor: true,
            ..ac_plugin_abi::world::Position::default()
        },
        ..World::with_corpses(corpses)
    }
}

/// `Approach`/`ApproachWithLoot`: the walk, the looter it walks for, and
/// the client.
struct Walk {
    world: World,
    loot: LootController,
    approach: CorpseApproachController,
    client_pathing: ClientPathing,
}

impl Walk {
    fn new(corpse: LootCorpse, settings: LootSettings) -> Self {
        Self {
            world: approach_world(vec![corpse]),
            loot: LootController::new(settings),
            approach: CorpseApproachController::new(),
            client_pathing: ClientPathing::WhenStuck,
        }
    }

    fn claim(&mut self, can_act: bool) -> bool {
        let mut turn = ApproachTurn {
            host: &mut self.world,
            loot: &mut self.loot,
            creep: None,
            client_pathing: self.client_pathing,
        };
        self.approach.claim_from_rule_pass(&mut turn, can_act)
    }

    fn step(&mut self, elapsed: f64) {
        let mut turn = ApproachTurn {
            host: &mut self.world,
            loot: &mut self.loot,
            creep: None,
            client_pathing: self.client_pathing,
        };
        self.approach.step_armed_mover(&mut turn, elapsed);
    }

    fn status(&self) -> &str {
        self.approach.status()
    }

    fn has_own_rare_corpse_to_fetch(&mut self) -> bool {
        let range = self.loot.settings.corpse_approach_range;
        self.loot
            .has_own_rare_corpse_to_fetch(&mut self.world, range)
    }

    /// `WalkUntilGivenUp`: host frames of twenty a second, a rule pass every
    /// fifth, until the walk gives up (its status then) or the frames run
    /// out (empty). Pacing moves the character a metre east and back every
    /// half second.
    fn walk_until_given_up(&mut self, frames: usize, pace: bool) -> String {
        for frame in 0..frames {
            if pace {
                self.world.navigation_position.east_west = if (frame / 10) % 2 == 0 {
                    0.0
                } else {
                    1.0 / 240.0
                };
            }
            self.step(0.05);
            if self.status().starts_with("Gave up") {
                return self.status().to_owned();
            }
            if frame % 5 == 4 {
                let claimed = self.claim(true);
                if self.status().starts_with("Gave up") {
                    return self.status().to_owned();
                }
                assert!(claimed);
            }
        }
        String::new()
    }
}

fn corpse(id: u32, distance: f32) -> LootCorpse {
    approach_corpse(id, distance)
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: ACorpseBeyondArmsReachIsWalkedTo
#[test]
fn a_corpse_beyond_arms_reach_is_walked_to() {
    let mut walk = Walk::new(corpse(0x7000_2000, 12.0), approach_settings(30.0, false));

    assert!(walk.claim(true));

    assert_eq!(walk.world.intents.len(), 1);
    let intent = &walk.world.intents[0];
    assert!(intent.forward);
    assert!(intent.run);
    assert!(walk.status().contains("Walking to"));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: TheShippedZeroRangeWalksNowhere
#[test]
fn the_shipped_zero_range_walks_nowhere() {
    let mut walk = Walk::new(corpse(0x7000_2001, 12.0), approach_settings(0.0, false));

    assert!(!walk.claim(true));
    assert!(walk.world.intents.is_empty());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: ACorpseFurtherThanTheRangeIsNotWalkedTo
#[test]
fn a_corpse_further_than_the_range_is_not_walked_to() {
    let mut walk = Walk::new(corpse(0x7000_2002, 20.0), approach_settings(15.0, false));

    assert!(!walk.claim(true));
    assert!(walk.world.intents.is_empty());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: NoActiveProfileNeverWalksToACorpseForAnExternalClassifier
#[test]
fn no_active_profile_never_walks_to_a_corpse_for_an_external_classifier() {
    let mut settings = approach_settings(30.0, false);
    settings.profile_active = false;
    settings.external_classifier_id = "utility/loot".to_owned();
    settings.rules.clear();
    let mut walk = Walk::new(corpse(0x7000_2010, 12.0), settings);

    assert!(!walk.claim(true));
    assert!(walk.world.intents.is_empty());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: TheWalkEndsAtTheInnerRadius
#[test]
fn the_walk_ends_at_the_inner_radius() {
    for (distance, walks) in [(4.0, true), (3.0, false)] {
        let mut walk = Walk::new(
            corpse(0x7000_2003, distance),
            approach_settings(30.0, false),
        );

        assert_eq!(walk.claim(true), walks, "{distance}");
        assert_eq!(!walk.world.intents.is_empty(), walks, "{distance}");
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: ACorpseTheCharacterMayNotLootIsNotWalkedTo
#[test]
fn a_corpse_the_character_may_not_loot_is_not_walked_to() {
    let stranger = LootCorpse {
        long_description: "Killed by Stranger.".to_owned(),
        ..corpse(0x7000_2004, 12.0)
    };
    let mut walk = Walk::new(stranger, approach_settings(30.0, false));

    assert!(!walk.claim(true));
    assert!(walk.world.intents.is_empty());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: LosingThePassStopsTheWalk
#[test]
fn losing_the_pass_stops_the_walk() {
    let mut walk = Walk::new(corpse(0x7000_2005, 12.0), approach_settings(30.0, false));

    assert!(walk.claim(true));
    assert_eq!(walk.world.movement_clears, 0);

    walk.approach.stop_for_lost_turn(&mut walk.world);

    assert_eq!(walk.world.movement_clears, 1);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: TheArmedWalkStepsOnTheMoverInterval
#[test]
fn the_armed_walk_steps_on_the_mover_interval() {
    let mut walk = Walk::new(corpse(0x7000_2006, 12.0), approach_settings(30.0, false));

    assert!(walk.claim(true));
    assert_eq!(walk.world.intents.len(), 1);

    walk.step(MOVER_INTERVAL_SECONDS / 2.0);
    assert_eq!(walk.world.intents.len(), 1);

    walk.step(MOVER_INTERVAL_SECONDS);
    assert_eq!(walk.world.intents.len(), 2);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: ADisarmedWalkDoesNotSteer
#[test]
fn a_disarmed_walk_does_not_steer() {
    let mut walk = Walk::new(corpse(0x7000_2007, 12.0), approach_settings(30.0, false));

    walk.step(1.0);

    assert!(walk.world.intents.is_empty());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: TheWalkOutranksTheOpenAndTheRoute
#[test]
fn the_walk_outranks_the_open_and_the_route() {
    fn position(slot: MacroRuleSlot) -> Option<usize> {
        MACRO_RULE_TABLE
            .iter()
            .position(|entry| entry.slot() == Some(slot))
    }

    assert!(
        position(MacroRuleSlot::NavigateCorpsePriority)
            < position(MacroRuleSlot::OpenCorpsePriority)
    );
    assert!(
        position(MacroRuleSlot::OpenCorpsePriority)
            < position(MacroRuleSlot::NavigateRoutePriority)
    );
    assert!(position(MacroRuleSlot::NavigateCorpseIdle) < position(MacroRuleSlot::OpenCorpseIdle));
    assert!(position(MacroRuleSlot::OpenCorpseIdle) < position(MacroRuleSlot::NavigateRouteIdle));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: TheInnerRadiusComesFromTheProfile
#[test]
fn the_inner_radius_comes_from_the_profile() {
    for (minimum_range, walks) in [(3.0, true), (8.0, false)] {
        let mut settings = approach_settings(30.0, false);
        settings.corpse_minimum_approach_range = minimum_range;
        let mut walk = Walk::new(corpse(0x7000_2020, 6.0), settings);

        assert_eq!(walk.claim(true), walks, "{minimum_range}");
        assert_eq!(!walk.world.intents.is_empty(), walks, "{minimum_range}");
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: AnInnerRadiusWiderThanTheOuterReachLeavesNoBand
#[test]
fn an_inner_radius_wider_than_the_outer_reach_leaves_no_band() {
    let mut settings = approach_settings(10.0, false);
    settings.corpse_minimum_approach_range = 20.0;
    let mut walk = Walk::new(corpse(0x7000_2021, 8.0), settings);

    assert!(!walk.claim(true));
    assert!(walk.world.intents.is_empty());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: ThisCharactersRareIsWalkedToOutToTheRareReach
#[test]
fn this_characters_rare_is_walked_to_out_to_the_rare_reach() {
    for (distance, walks) in [(30.0, true), (99.0, true), (101.0, false)] {
        let mut walk = Walk::new(
            own_rare_corpse(0x7000_2030, distance),
            approach_settings(15.0, true),
        );

        assert_eq!(walk.claim(true), walks, "{distance}");
        assert_eq!(!walk.world.intents.is_empty(), walks, "{distance}");
        if walks {
            assert!(walk.status().contains("past the corpse approach range"));
        }
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: OnlyThisCharactersRareGetsTheRareReach
#[test]
fn only_this_characters_rare_gets_the_rare_reach() {
    for description in [
        "Killed by Stranger. This corpse generated a rare item!",
        "Killed by Tester.",
    ] {
        let corpse = LootCorpse {
            long_description: description.to_owned(),
            ..corpse(0x7000_2031, 30.0)
        };
        let mut walk = Walk::new(corpse, approach_settings(15.0, true));

        assert!(!walk.claim(true), "{description}");
        assert!(walk.world.intents.is_empty(), "{description}");
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: WithTheOptionOffThisCharactersRarePastTheRangeIsLeft
#[test]
fn with_the_option_off_this_characters_rare_past_the_range_is_left() {
    let settings = approach_settings(15.0, false);
    assert!(!settings.walk_to_own_rare_corpses);
    let mut walk = Walk::new(own_rare_corpse(0x7000_2032, 30.0), settings);

    assert!(!walk.claim(true));
    assert!(walk.world.intents.is_empty());
    assert!(!walk.has_own_rare_corpse_to_fetch());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: WithTheOptionOffARareWalkIsNeverGivenUp
// Changed by MossTank register LOOT-8: a walk that covers no ground is given
// up whatever the corpse, so this walk paces (covers ground) for longer than
// the own-rare time cap, which with the option off never applies.
#[test]
fn with_the_option_off_a_rare_walk_is_never_given_up_for_time() {
    let mut walk = Walk::new(
        own_rare_corpse(0x7000_2033, 20.0),
        approach_settings(30.0, false),
    );

    assert!(walk.claim(true));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let frames = (OWN_RARE_WALK_GIVE_UP_SECONDS / 0.05) as usize + 40;
    assert_eq!(walk.walk_until_given_up(frames, true), "");
    assert!(walk.claim(true));
}

// Source: MossTank register LOOT-8 (the C# gives up only the own-rare walk).
// Seen live: a corpse behind a shop wall in Holtburg held the pass until it
// decayed (openac-rust `docs/evidence/r10/2026-10-15-mosstank-loot-slow-ticks.md`).
#[test]
fn a_walk_that_covers_no_ground_is_given_up_whatever_the_corpse() {
    let mut walk = Walk::new(corpse(0x7000_2036, 10.0), approach_settings(15.0, false));
    let log = capture_log(&mut walk.loot);
    assert!(walk.claim(true));

    let given_up = walk.walk_until_given_up(100, false);

    assert!(
        given_up.contains("no ground covered for 3 seconds"),
        "{given_up}"
    );
    assert!(contains_line(
        &log,
        "LootCorpse: setting aside 0x70002036 for 200 seconds: no ground covered for 3 seconds"
    ));
    // Set aside: the walk has no goal and the keys are up.
    assert!(!walk.claim(true));
    assert_eq!(walk.status(), "No corpse to walk to.");
    assert!(walk.world.movement_clears > 0);
}

// Source: MossTank register LOOT-8.
#[test]
fn a_walk_that_covers_ground_is_not_given_up() {
    let mut walk = Walk::new(corpse(0x7000_2037, 10.0), approach_settings(15.0, false));
    assert!(walk.claim(true));

    assert_eq!(walk.walk_until_given_up(200, true), "");
    assert!(walk.claim(true));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: AStuckWalkToThisCharactersRareIsGivenUp
#[test]
fn a_stuck_walk_to_this_characters_rare_is_given_up() {
    let mut walk = Walk::new(
        own_rare_corpse(0x7000_2034, 30.0),
        approach_settings(15.0, true),
    );
    assert!(walk.claim(true));
    assert!(walk.has_own_rare_corpse_to_fetch());

    let given_up = walk.walk_until_given_up(100, false);

    assert!(given_up.contains("no ground covered"), "{given_up}");
    assert!(!walk.claim(true));
    assert!(!walk.has_own_rare_corpse_to_fetch());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/LootingTests.CorpseApproach.cs :: AWalkToThisCharactersRareThatNeverArrivesIsGivenUpAfterItsTimeCap
#[test]
fn a_walk_to_this_characters_rare_that_never_arrives_is_given_up_after_its_time_cap() {
    let mut walk = Walk::new(
        own_rare_corpse(0x7000_2035, 30.0),
        approach_settings(15.0, true),
    );
    assert!(walk.claim(true));

    // Pacing a metre east and back: always covering ground, never there.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let frames = (OWN_RARE_WALK_GIVE_UP_SECONDS / 0.05) as usize;
    assert_eq!(walk.walk_until_given_up(frames - 40, true), "");
    assert!(walk.has_own_rare_corpse_to_fetch());

    let given_up = walk.walk_until_given_up(80, true);

    assert!(given_up.contains("not reached in 60 seconds"), "{given_up}");
    assert!(!walk.claim(true));
    assert!(!walk.has_own_rare_corpse_to_fetch());
}

/// A walk at a corpse ten metres north that covers no ground until it is
/// stuck, with a client that plans walks.
fn stuck_walk_with_client_pathing(id: u32) -> (Walk, common::Lines) {
    let mut walk = Walk::new(corpse(id, 10.0), approach_settings(15.0, false));
    walk.world.path_answer = NavigationStatus::Accepted;
    let log = capture_log(&mut walk.loot);
    assert!(walk.claim(true));
    assert_eq!(walk.walk_until_given_up(100, false), "");
    (walk, log)
}

// Source: MossTank register LOOT-8. A wall between the character and the
// corpse: the straight walk gets nowhere, the client plans a way round.
#[test]
fn a_stuck_walk_goes_to_the_clients_pathing() {
    const CORPSE: u32 = 0x7000_2040;
    let (mut walk, log) = stuck_walk_with_client_pathing(CORPSE);

    assert_eq!(
        walk.world.path_walks,
        [(CORPSE, CLIENT_WALK_ARRIVAL_METERS)]
    );
    assert!(
        walk.status().ends_with("on the client's route."),
        "{}",
        walk.status()
    );
    assert!(walk.approach.is_client_walking());
    assert!(walk.world.movement_clears > 0);
    assert!(contains_line(
        &log,
        "LootCorpse: asking the client for a route to 0x70002040: no ground covered for 3 seconds"
    ));

    // The client walks: the turn is held, nothing is asked again.
    walk.world.set_path_state(GoToState::Walking, None);
    assert!(walk.claim(true));
    walk.step(0.5);
    assert_eq!(walk.world.path_walks.len(), 1);

    // Arrived: the corpse is the open's again, not set aside.
    walk.world.set_path_state(GoToState::Arrived, None);
    assert!(!walk.claim(true));
    assert!(!walk.approach.is_client_walking());
    assert_eq!(walk.loot.client_walk_corpse(), 0);
    assert!(!contains_line(&log, "setting aside"));
    assert!(
        walk.loot
            .try_select_approach_corpse(&mut walk.world, 15.0)
            .is_some()
    );
}

// Source: MossTank register LOOT-8.
#[test]
fn a_corpse_the_client_finds_no_route_to_is_set_aside() {
    const CORPSE: u32 = 0x7000_2041;
    let (mut walk, log) = stuck_walk_with_client_pathing(CORPSE);

    walk.world
        .set_path_state(GoToState::NoRoute, Some("no route to the goal"));
    assert!(!walk.claim(true));

    assert!(
        walk.status().starts_with("Gave up walking to"),
        "{}",
        walk.status()
    );
    assert!(contains_line(
        &log,
        "LootCorpse: setting aside 0x70002041 for 200 seconds: no ground covered for 3 seconds; the client's route did not get there (no route to the goal)"
    ));
    assert!(!walk.claim(true));
    assert_eq!(walk.status(), "No corpse to walk to.");
}

// Source: MossTank register LOOT-8. A corpse out of reach from one spot is
// tried again once the character is somewhere else.
#[test]
fn a_corpse_set_aside_is_tried_again_from_ten_metres_away() {
    const CORPSE: u32 = 0x7000_2042;
    let (mut walk, log) = stuck_walk_with_client_pathing(CORPSE);
    walk.world.set_path_state(GoToState::NoRoute, None);
    assert!(!walk.claim(true));

    // Nine metres on: still set aside.
    walk.world.navigation_position.east_west = 9.0 / 240.0;
    assert!(!walk.claim(true));

    // Twelve: tried again.
    walk.world.navigation_position.east_west = 12.0 / 240.0;
    assert!(walk.claim(true));
    assert!(walk.status().starts_with("Walking to"), "{}", walk.status());
    assert!(contains_line(
        &log,
        "LootCorpse: trying 0x70002042 again: the character is 12 m from where it was set aside"
    ));
}

// Source: MossTank register LOOT-8.
#[test]
fn a_corpse_set_aside_outdoors_is_tried_again_indoors() {
    const CORPSE: u32 = 0x7000_2043;
    let (mut walk, log) = stuck_walk_with_client_pathing(CORPSE);
    walk.world.set_path_state(GoToState::Blocked, None);
    assert!(!walk.claim(true));
    assert!(contains_line(
        &log,
        "the client's route did not get there (Blocked)"
    ));

    walk.world.navigation_position.is_outdoor = false;
    assert!(walk.claim(true));
    assert!(contains_line(
        &log,
        "LootCorpse: trying 0x70002043 again: the character has gone indoors"
    ));
}

// Source: MossTank register LOOT-8.
#[test]
fn with_client_pathing_never_a_stuck_walk_is_set_aside() {
    const CORPSE: u32 = 0x7000_2044;
    let mut walk = Walk::new(corpse(CORPSE, 10.0), approach_settings(15.0, false));
    walk.client_pathing = ClientPathing::Never;
    walk.world.path_answer = NavigationStatus::Accepted;
    let log = capture_log(&mut walk.loot);
    assert!(walk.claim(true));

    let given_up = walk.walk_until_given_up(100, false);

    assert!(
        given_up.contains("no ground covered for 3 seconds"),
        "{given_up}"
    );
    assert!(walk.world.path_walks.is_empty());
    assert!(contains_line(
        &log,
        "LootCorpse: setting aside 0x70002044 for 200 seconds: no ground covered for 3 seconds"
    ));
}

// Source: MossTank register LOOT-8.
#[test]
fn with_client_pathing_always_the_client_walks_from_the_start() {
    const CORPSE: u32 = 0x7000_2045;
    let mut walk = Walk::new(corpse(CORPSE, 10.0), approach_settings(15.0, false));
    walk.client_pathing = ClientPathing::Always;
    walk.world.path_answer = NavigationStatus::Accepted;

    assert!(walk.claim(true));

    assert_eq!(
        walk.world.path_walks,
        [(CORPSE, CLIENT_WALK_ARRIVAL_METERS)]
    );
    assert!(walk.world.intents.is_empty());
}

// Source: MossTank register LOOT-8.
#[test]
fn losing_the_pass_stops_the_clients_walk_and_the_next_turn_asks_again() {
    const CORPSE: u32 = 0x7000_2046;
    let (mut walk, _log) = stuck_walk_with_client_pathing(CORPSE);
    walk.world.set_path_state(GoToState::Walking, None);

    walk.approach.stop_for_lost_turn(&mut walk.world);

    assert_eq!(walk.world.path_stops, 1);
    assert!(!walk.approach.is_client_walking());
    assert_eq!(walk.loot.client_walk_corpse(), CORPSE);
    assert!(walk.claim(true));
    assert_eq!(walk.world.path_walks.len(), 2);
}

// Source: MossTank register LOOT-8. An open whose walk got no closer hands
// its corpse over; the corpse walk takes it up inside its own inner radius.
#[test]
fn a_corpse_an_open_handed_over_is_walked_by_the_client() {
    const CORPSE: u32 = 0x7000_2047;
    let mut walk = Walk::new(corpse(CORPSE, 2.0), approach_settings(15.0, false));
    walk.world.path_answer = NavigationStatus::Accepted;
    assert!(!walk.claim(true));

    walk.loot
        .hand_corpse_to_client_walk(&mut walk.world, CORPSE, "the walk to it got no closer");
    assert!(walk.claim(true));

    assert_eq!(
        walk.world.path_walks,
        [(CORPSE, CLIENT_WALK_ARRIVAL_METERS)]
    );
}

// Source: MossTank register LOOT-8.
#[test]
fn a_client_that_cannot_path_sets_the_corpse_aside() {
    const CORPSE: u32 = 0x7000_2048;
    let mut walk = Walk::new(corpse(CORPSE, 10.0), approach_settings(15.0, false));
    let log = capture_log(&mut walk.loot);
    assert!(walk.claim(true));

    let given_up = walk.walk_until_given_up(100, false);

    assert!(given_up.contains("the client cannot path"), "{given_up}");
    assert!(contains_line(
        &log,
        "LootCorpse: setting aside 0x70002048 for 200 seconds: no ground covered for 3 seconds; the client cannot path"
    ));
}

// Source: MossTank register LOOT-8. Another owner's walk holds the client's
// pathing for a while: the corpse stays handed over and the walk is asked
// for again after a pause, not set aside.
#[test]
fn a_walk_the_client_holds_for_another_owner_is_asked_for_again_later() {
    const CORPSE: u32 = 0x7000_2049;
    let mut walk = Walk::new(corpse(CORPSE, 10.0), approach_settings(15.0, false));
    walk.client_pathing = ClientPathing::Always;
    walk.world.path_answer = NavigationStatus::Held;
    let log = capture_log(&mut walk.loot);

    assert!(!walk.claim(true));
    assert_eq!(walk.world.path_walks.len(), 1);
    assert_eq!(walk.loot.client_walk_corpse(), CORPSE);
    assert!(!contains_line(&log, "setting aside"));

    // Not asked again on every pass.
    walk.step(1.0);
    assert!(!walk.claim(true));
    assert_eq!(walk.world.path_walks.len(), 1);

    // After the pause it is asked again, and the client takes it now.
    walk.step(2.5);
    walk.world.path_answer = NavigationStatus::Accepted;
    assert!(walk.claim(true));
    assert_eq!(walk.world.path_walks.len(), 2);
    assert!(walk.approach.is_client_walking());
    assert!(!contains_line(&log, "setting aside"));
}

// Source: MossTank register LOOT-8. A walk the client keeps holding for
// another owner is given up after half a minute.
#[test]
fn a_walk_the_client_holds_for_half_a_minute_sets_the_corpse_aside() {
    const CORPSE: u32 = 0x7000_204A;
    let mut walk = Walk::new(corpse(CORPSE, 10.0), approach_settings(15.0, false));
    walk.client_pathing = ClientPathing::Always;
    walk.world.path_answer = NavigationStatus::Held;
    let log = capture_log(&mut walk.loot);

    assert!(!walk.claim(true));
    for _ in 0..12 {
        walk.step(3.0);
        let _ = walk.claim(true);
    }

    assert!(contains_line(
        &log,
        "LootCorpse: setting aside 0x7000204A for 200 seconds: another plugin or the player has been driving the character for 30 seconds"
    ));
    assert_eq!(walk.loot.client_walk_corpse(), 0);
    assert!((10..=12).contains(&walk.world.path_walks.len()));
}

// Source: MossTank register LOOT-8. The client's walk to a corpse gets two
// tries: after the second that ends short of it (interrupted, replaced),
// the corpse is set aside for the blacklist period rather than walked to
// without end. The walk's own stop on a lost turn is not counted.
#[test]
fn a_corpse_whose_client_walks_end_short_twice_is_set_aside() {
    const CORPSE: u32 = 0x7000_204B;
    let mut walk = Walk::new(corpse(CORPSE, 10.0), approach_settings(15.0, false));
    walk.client_pathing = ClientPathing::Always;
    walk.world.path_answer = NavigationStatus::Accepted;
    let log = capture_log(&mut walk.loot);

    // Stopped by the walk itself on lost turns: not counted.
    for _ in 0..3 {
        assert!(walk.claim(true));
        walk.approach.stop_for_lost_turn(&mut walk.world);
    }

    // Interrupted by the player: the first try.
    assert!(walk.claim(true));
    walk.world.set_path_state(GoToState::Interrupted, None);
    assert!(!walk.claim(true));
    assert!(!contains_line(&log, "setting aside"));

    // Replaced by a later walk: the second.
    assert!(walk.claim(true));
    walk.world.path_report.sequence += 1;
    assert!(!walk.claim(true));

    assert!(contains_line(
        &log,
        "LootCorpse: setting aside 0x7000204B for 200 seconds: the client's walk there ended short of it 2 times (the last was replaced)"
    ));
    assert!(!walk.claim(true));
    assert_eq!(walk.status(), "No corpse to walk to.");
    assert_eq!(walk.world.path_walks.len(), 5);
}

// Source: MossTank register LOOT-8. The half minute a held walk is waited
// out belongs to one hand-over: a corpse handed over again starts afresh.
#[test]
fn a_held_walk_handed_over_again_waits_its_own_half_minute() {
    const CORPSE: u32 = 0x7000_204C;
    let mut walk = Walk::new(corpse(CORPSE, 10.0), approach_settings(15.0, false));
    walk.world.path_answer = NavigationStatus::Held;
    let log = capture_log(&mut walk.loot);
    walk.loot
        .hand_corpse_to_client_walk(&mut walk.world, CORPSE, "a wall");
    assert!(!walk.claim(true));

    // That hand-over ends without the corpse walk; much later the corpse
    // is handed over again.
    let _ = walk.loot.end_client_walk(&mut walk.world, false, None);
    walk.step(31.0);
    walk.loot
        .hand_corpse_to_client_walk(&mut walk.world, CORPSE, "a wall");

    assert!(!walk.claim(true));
    assert!(!contains_line(&log, "setting aside"));
    assert_eq!(walk.loot.client_walk_corpse(), CORPSE);
}

// Source: MossTank register LOOT-8. A lost turn ends the wait on a held
// walk: the next turn's half minute starts afresh.
#[test]
fn a_lost_turn_ends_the_wait_on_a_held_walk() {
    const CORPSE: u32 = 0x7000_204D;
    let mut walk = Walk::new(corpse(CORPSE, 10.0), approach_settings(15.0, false));
    walk.world.path_answer = NavigationStatus::Held;
    let log = capture_log(&mut walk.loot);
    walk.loot
        .hand_corpse_to_client_walk(&mut walk.world, CORPSE, "a wall");
    assert!(!walk.claim(true));

    walk.approach.stop_for_lost_turn(&mut walk.world);
    walk.step(31.0);

    assert!(!walk.claim(true));
    assert!(!contains_line(&log, "setting aside"));
    assert_eq!(walk.loot.client_walk_corpse(), CORPSE);
}
