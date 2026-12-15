//! A stuck leg handed to the client's own pathing (`NavigationTests`).

mod common;

use ac_plugin_abi::navigation::{GoToState, MoveChannel, MoveDirection, NavigationStatus};
use common::*;
use mosstank_formats::route::{ClientPathing, RouteMode, RouteWaypointType};
use mosstank_nav::route_view::route_holds_client_walks;

/// A circular route of one point 12 m north, a character facing north.
fn twelve_metres_north(client_pathing: ClientPathing) -> Rig {
    Rig::new(
        FakeAutomation::at(snapshot(position_facing(0.0, 0.0, 0.0))),
        route(
            RouteMode::Circular,
            2.0,
            client_pathing,
            vec![waypoint(
                RouteWaypointType::Point,
                position(0.0, 12.0 / 240.0),
            )],
        ),
    )
}

// Source: tests/AcDream.Plugins.MossTank.Tests/NavigationTests.cs :: AStraightWalkStuckForThreeSecondsHandsTheLegToTheClient
#[test]
fn a_straight_walk_stuck_for_three_seconds_hands_the_leg_to_the_client() {
    let goal = position(0.0, 12.0 / 240.0);
    let mut rig = twelve_metres_north(ClientPathing::WhenStuck);

    assert!(rig.claim(true));
    rig.step_frames(2.8);
    assert!(rig.automation.go_to_requests.is_empty());
    assert!(rig.automation.intents.iter().any(|intent| intent.forward));

    rig.step_frames(0.4);

    assert_eq!(rig.automation.go_to_requests, [(goal, 2.0)]);
    assert!(rig.status().contains("walked by the client"));
    // The walk is the route's own, so the route does not hold it.
    assert!(rig.controller.is_client_walking());
    assert!(!route_holds_client_walks(
        true,
        rig.controller.is_client_walking()
    ));
    let intents_at_hand_off = rig.automation.intents.len();
    rig.step_frames(1.0);
    assert_eq!(rig.automation.intents.len(), intents_at_hand_off);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/NavigationTests.cs :: CoveringGroundKeepsTheStuckClockFromRunning
#[test]
fn covering_ground_keeps_the_stuck_clock_from_running() {
    let mut rig = Rig::new(
        FakeAutomation::at(snapshot(position_facing(0.0, 0.0, 0.0))),
        route(
            RouteMode::Circular,
            2.0,
            ClientPathing::WhenStuck,
            vec![waypoint(
                RouteWaypointType::Point,
                position(0.0, 200.0 / 240.0),
            )],
        ),
    );

    assert!(rig.claim(true));
    for _ in 0..120 {
        rig.automation.navigation_snapshot.position.north_south += 0.05 / 240.0;
        rig.step(0.05, true);
    }

    assert!(rig.automation.go_to_requests.is_empty());
    assert!(rig.automation.posted_system_messages.is_empty());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/NavigationTests.cs :: LosingThePassResetsTheStuckClock
#[test]
fn losing_the_pass_resets_the_stuck_clock() {
    let mut rig = twelve_metres_north(ClientPathing::WhenStuck);

    assert!(rig.claim(true));
    rig.step_frames(2.0);
    rig.stop_for_lost_turn();
    rig.step_frames(2.0);
    assert!(rig.claim(true));
    rig.step_frames(2.0);

    assert!(rig.automation.go_to_requests.is_empty());

    rig.step_frames(1.3);

    assert_eq!(rig.automation.go_to_requests.len(), 1);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/NavigationTests.cs :: TheClientArrivingAdvancesTheRouteAndReturnsTheKeys
#[test]
fn the_client_arriving_advances_the_route_and_returns_the_keys() {
    let mut rig = Rig::new(
        FakeAutomation::at(snapshot(position_facing(0.0, 0.0, 0.0))),
        route(
            RouteMode::Circular,
            2.0,
            ClientPathing::WhenStuck,
            vec![
                waypoint(RouteWaypointType::Point, position(0.0, 12.0 / 240.0)),
                waypoint(RouteWaypointType::Point, position(12.0 / 240.0, 0.0)),
            ],
        ),
    );

    assert!(rig.claim(true));
    rig.step_frames(3.3);
    assert_eq!(rig.automation.go_to_requests.len(), 1);
    let intents_at_hand_off = rig.automation.intents.len();

    rig.automation.end_go_to(GoToState::Arrived, "arrived");
    rig.step_frames(0.2);

    assert!(rig.status().starts_with("Waypoint 2/2"), "{}", rig.status());
    assert!(rig.automation.intents.len() > intents_at_hand_off);
    assert_eq!(rig.automation.go_to_requests.len(), 1);
}

/// Fails the client's walks until the route has asked `walks` times,
/// failing each one; panics when it stops asking.
fn fail_walks(rig: &mut Rig, walks: usize) {
    for walk in 1..=walks {
        for _ in 0..1000 {
            if rig.automation.go_to_requests.len() == walk {
                break;
            }
            rig.step_frames(0.1);
        }
        assert_eq!(rig.automation.go_to_requests.len(), walk);
        rig.automation.end_go_to(GoToState::Blocked, "no way");
        rig.step_frames(0.1);
    }
}

// Differs from the C#, which hands a waypoint to the client once and then
// pushes at the obstacle for good (issue #75).
#[test]
fn a_walk_the_client_could_not_make_is_tried_again_after_a_growing_wait() {
    for ending in [GoToState::NoRoute, GoToState::Blocked] {
        let mut rig = twelve_metres_north(ClientPathing::WhenStuck);
        assert!(rig.claim(true));
        rig.step_frames(3.3);
        assert_eq!(rig.automation.go_to_requests.len(), 1);

        for (walk, wait) in [(1, 10.0), (2, 20.0), (3, 40.0)] {
            let intents = rig.automation.intents.len();
            rig.automation.end_go_to(ending, "no way");
            rig.step_frames(1.0);
            // The sidestep is the client's own move: no keys against it.
            assert_eq!(rig.automation.moves.len(), walk);
            assert_eq!(rig.automation.intents.len(), intents);
            assert_eq!(rig.automation.posted_system_messages.len(), walk);
            assert!(rig.automation.posted_system_messages[walk - 1].contains("no way"));

            rig.step_frames(wait - 1.5);
            assert!(rig.automation.intents[intents..].iter().any(|i| i.forward));
            assert_eq!(rig.automation.go_to_requests.len(), walk, "{ending:?}");
            rig.step_frames(4.5);
            assert_eq!(rig.automation.go_to_requests.len(), walk + 1, "{ending:?}");
        }
        let sides: Vec<_> = rig.automation.moves.iter().map(|m| m.0).collect();
        assert_eq!(
            sides,
            [
                MoveDirection::StrafeLeft,
                MoveDirection::StrafeRight,
                MoveDirection::StrafeLeft
            ]
        );
    }
}

#[test]
fn a_waypoint_the_client_cannot_reach_in_four_tries_is_passed_over() {
    let mut rig = twelve_metres_north(ClientPathing::WhenStuck);
    let next = position(12.0 / 240.0, 0.0);
    rig.settings
        .waypoints
        .push(waypoint(RouteWaypointType::Point, next.clone()));
    assert!(rig.claim(true));

    fail_walks(&mut rig, 4);

    assert_eq!(rig.index(), 1);
    let said = rig.automation.posted_system_messages.last().unwrap();
    assert!(said.contains("going on to waypoint 2"), "{said}");
    // The next leg has its own tries, at once.
    rig.automation.navigation_snapshot.position.heading_degrees = 90.0;
    rig.step_frames(3.5);
    assert_eq!(rig.automation.go_to_requests.last().unwrap().0, next);
}

#[test]
fn the_end_of_a_back_and_forth_route_is_passed_over_the_other_way() {
    let mut rig = twelve_metres_north(ClientPathing::WhenStuck);
    rig.settings.mode = RouteMode::Linear;
    rig.settings.waypoints.insert(
        0,
        waypoint(RouteWaypointType::Point, position(12.0 / 240.0, 0.0)),
    );
    assert_eq!(rig.skip(1), 1);
    assert!(rig.claim(true));

    fail_walks(&mut rig, 4);

    assert_eq!(rig.index(), 0);
}

#[test]
fn a_waypoint_before_an_action_or_a_far_point_is_kept_and_tried_on() {
    for next in [
        waypoint(RouteWaypointType::Jump, position(0.0, 0.0)),
        waypoint(RouteWaypointType::Point, position(50.0, 0.0)),
    ] {
        let mut rig = twelve_metres_north(ClientPathing::WhenStuck);
        rig.settings.waypoints.push(next);
        rig.settings.maximum_distance_meters = 100.0;
        assert!(rig.claim(true));

        fail_walks(&mut rig, 6);

        assert_eq!(rig.index(), 0);
        // Chat is told once that there is no way on.
        assert_eq!(rig.automation.posted_system_messages.len(), 4);
    }
}

#[test]
fn a_walk_ended_by_the_player_or_a_lost_turn_is_no_failure() {
    let mut rig = twelve_metres_north(ClientPathing::WhenStuck);
    assert!(rig.claim(true));
    rig.step_frames(3.3);
    for ending in [GoToState::Interrupted, GoToState::Lost] {
        let asked = rig.automation.go_to_requests.len();
        rig.automation.end_go_to(ending, "no way");
        rig.step_frames(3.5);
        assert_eq!(rig.automation.go_to_requests.len(), asked + 1, "{ending:?}");
    }
    rig.stop_for_lost_turn();
    assert!(rig.claim(true));
    rig.step_frames(3.5);
    assert_eq!(rig.automation.go_to_requests.len(), 4);
    assert!(rig.automation.moves.is_empty());
    assert!(rig.automation.posted_system_messages.is_empty());
}

#[test]
fn losing_the_turn_ends_a_sidestep() {
    let mut rig = twelve_metres_north(ClientPathing::WhenStuck);
    assert!(rig.claim(true));
    fail_walks(&mut rig, 1);
    assert!(rig.automation.stopped_moves.is_empty());

    rig.stop_for_lost_turn();

    assert_eq!(rig.automation.stopped_moves, [Some(MoveChannel::Strafe)]);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/NavigationTests.cs :: LosingThePassStopsTheClientsWalk
#[test]
fn losing_the_pass_stops_the_clients_walk() {
    let mut rig = twelve_metres_north(ClientPathing::WhenStuck);

    assert!(rig.claim(true));
    rig.step_frames(3.3);
    assert_eq!(rig.automation.go_to_requests.len(), 1);

    rig.stop_for_lost_turn();

    assert_eq!(rig.automation.stop_go_to_calls, 1);
    assert_eq!(rig.automation.go_to_report.state, GoToState::Stopped);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/NavigationTests.cs :: ARefusedHandOffLeavesTheStraightWalkWalking
#[test]
fn a_refused_hand_off_leaves_the_straight_walk_walking() {
    let mut rig = twelve_metres_north(ClientPathing::WhenStuck);
    rig.automation.go_to_answer = NavigationStatus::Held;

    assert!(rig.claim(true));
    rig.step_frames(3.3);
    assert_eq!(rig.automation.go_to_requests.len(), 1);
    let intents_after_refusal = rig.automation.intents.len();

    rig.step_frames(0.2);

    assert!(rig.automation.intents.len() > intents_after_refusal);
    assert_eq!(rig.automation.stop_go_to_calls, 0);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/NavigationTests.cs :: NeverKeepsTheKeysAndOnlySaysItStalled
#[test]
fn never_keeps_the_keys_and_only_says_it_stalled() {
    let mut rig = twelve_metres_north(ClientPathing::Never);

    assert!(rig.claim(true));
    rig.step_frames(7.0);

    assert!(rig.automation.go_to_requests.is_empty());
    assert_eq!(rig.automation.posted_system_messages.len(), 1);
    let intents = &rig.automation.intents;
    assert!(
        intents[intents.len() - 3..]
            .iter()
            .any(|intent| intent.forward)
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/NavigationTests.cs :: AlwaysSendsEveryLegAndPausesOnALegTheClientCannotWalk
#[test]
fn always_sends_every_leg_and_pauses_on_a_leg_the_client_cannot_walk() {
    let mut rig = twelve_metres_north(ClientPathing::Always);

    assert!(rig.claim(true));
    assert_eq!(rig.automation.go_to_requests.len(), 1);
    assert!(rig.automation.intents.is_empty());

    rig.automation.end_go_to(GoToState::NoRoute, "no route");
    rig.step_frames(0.2);
    assert!(!rig.claim(true));
    assert!(rig.status().contains("paused"));
    assert_eq!(rig.automation.posted_system_messages.len(), 1);
    assert!(rig.automation.posted_system_messages[0].contains("paused"));
    assert!(!rig.claim(true));
    assert_eq!(rig.automation.go_to_requests.len(), 1);
    assert!(rig.automation.intents.is_empty());

    rig.reset();
    assert!(rig.claim(true));
    assert_eq!(rig.automation.go_to_requests.len(), 2);
}

/// A follow of a leader 12 m north, a character facing north.
fn leader_twelve_metres_north(client_pathing: ClientPathing) -> Rig {
    let mut rig = Rig::new(
        FakeAutomation::at(snapshot(position_facing(0.0, 0.0, 0.0))),
        route(RouteMode::Target, 2.0, client_pathing, Vec::new()),
    );
    rig.settings.follow_target_object_id = 7;
    leader_at(&mut rig, 0.0, 12.0);
    rig
}

fn leader_at(rig: &mut Rig, east_metres: f64, north_metres: f64) {
    let at = position(east_metres / 240.0, north_metres / 240.0);
    rig.automation.objects.insert(7, object(7, "Leader", at));
}

#[test]
fn a_stuck_follow_is_walked_to_the_target_by_the_client() {
    let mut rig = leader_twelve_metres_north(ClientPathing::WhenStuck);

    assert!(rig.claim(true));
    rig.step_frames(2.8);
    assert!(rig.automation.go_to_requests.is_empty());
    assert!(rig.automation.intents.iter().any(|intent| intent.forward));

    rig.step_frames(0.4);
    assert_eq!(
        rig.automation.go_to_requests,
        [(position(0.0, 12.0 / 240.0), 2.0)]
    );
    assert!(rig.controller.is_client_walking());
    assert!(
        rig.status().contains("walked by the client"),
        "{}",
        rig.status()
    );

    // The client has the character: nothing is steered, and a target that
    // stands still is asked for once.
    let intents_at_hand_off = rig.automation.intents.len();
    rig.step_frames(5.0);
    assert_eq!(rig.automation.intents.len(), intents_at_hand_off);
    assert_eq!(rig.automation.go_to_requests.len(), 1);
}

#[test]
fn a_follow_that_covers_ground_is_not_handed_to_the_client() {
    let mut rig = leader_twelve_metres_north(ClientPathing::WhenStuck);
    leader_at(&mut rig, 0.0, 200.0);

    assert!(rig.claim(true));
    for _ in 0..120 {
        rig.automation.navigation_snapshot.position.north_south += 0.05 / 240.0;
        rig.step(0.05, true);
    }

    assert!(rig.automation.go_to_requests.is_empty());
}

#[test]
fn a_follow_walk_is_asked_for_again_once_the_target_has_moved_on() {
    let mut rig = leader_twelve_metres_north(ClientPathing::Always);

    assert!(rig.claim(true));
    assert_eq!(rig.automation.go_to_requests.len(), 1);
    leader_at(&mut rig, 4.0, 12.0);
    rig.step_frames(3.0);
    assert_eq!(rig.automation.go_to_requests.len(), 1);

    leader_at(&mut rig, 6.0, 12.0);
    rig.step_frames(0.2);
    assert_eq!(rig.automation.go_to_requests.len(), 2);

    // Not again until two seconds have passed, however far it runs.
    leader_at(&mut rig, 20.0, 12.0);
    rig.step_frames(1.5);
    assert_eq!(rig.automation.go_to_requests.len(), 2);
    rig.step_frames(0.7);
    assert_eq!(rig.automation.go_to_requests.len(), 3);
    assert_eq!(
        rig.automation.go_to_requests[2].0,
        position(20.0 / 240.0, 12.0 / 240.0)
    );
    assert!(rig.automation.intents.is_empty());
}

#[test]
fn a_follow_steers_on_from_the_clients_goal_along_the_trail_left_since() {
    // A 3 m stop distance: the client's walk ends 3 m short of its goal,
    // too far from the trail for the steering to find its place on it.
    let mut rig = Rig::new(
        FakeAutomation::at(snapshot(position_facing(0.0, 0.0, 0.0))),
        route(RouteMode::Target, 3.0, ClientPathing::WhenStuck, Vec::new()),
    );
    rig.settings.follow_target_object_id = 7;
    rig.settings.follow_around_corners = true;
    leader_at(&mut rig, 0.0, 12.0);

    // The leader goes 6 m east while the character pushes into a wall on
    // the way to where it stood; the stuck walk is handed to the client,
    // to where the leader stands then.
    assert!(rig.claim(true));
    for east in 1..=6 {
        leader_at(&mut rig, f64::from(east), 12.0);
        rig.step_frames(0.25);
    }
    rig.step_frames(1.8);
    assert_eq!(
        rig.automation.go_to_requests,
        [(position(6.0 / 240.0, 12.0 / 240.0), 3.0)]
    );
    let intents_at_hand_off = rig.automation.intents.len();

    // The client stops 3 m short of that goal, facing north, and the
    // leader has gone 4 m on north: the trail up to the goal is behind the
    // character, so it walks straight on north, not back west to where the
    // trail began.
    rig.automation.navigation_snapshot.position = position_facing(6.0 / 240.0, 9.0 / 240.0, 0.0);
    leader_at(&mut rig, 6.0, 16.0);
    rig.automation.end_go_to(GoToState::Arrived, "arrived");
    rig.step_frames(0.3);

    assert!(!rig.controller.is_client_walking());
    let after = &rig.automation.intents[intents_at_hand_off..];
    assert!(after.iter().any(|intent| intent.forward), "{after:?}");
    assert!(
        after
            .iter()
            .all(|intent| !intent.turn_left && !intent.turn_right),
        "{after:?}"
    );
    assert!(rig.automation.posted_system_messages.is_empty());
}

#[test]
fn a_follow_the_client_cannot_walk_steers_on_and_asks_again_later() {
    for refused in [false, true] {
        let mut rig = leader_twelve_metres_north(ClientPathing::WhenStuck);
        if refused {
            rig.automation.go_to_answer = NavigationStatus::Rejected;
        }

        assert!(rig.claim(true));
        rig.step_frames(3.3);
        assert_eq!(rig.automation.go_to_requests.len(), 1);
        let intents_at_hand_off = rig.automation.intents.len();
        if !refused {
            rig.automation.end_go_to(GoToState::NoRoute, "no route");
        }

        rig.step_frames(9.0);
        assert!(
            rig.automation.intents[intents_at_hand_off..]
                .iter()
                .any(|intent| intent.forward)
        );
        assert_eq!(rig.automation.go_to_requests.len(), 1);
        assert_eq!(rig.automation.posted_system_messages.len(), 1);

        rig.step_frames(5.0);
        assert_eq!(rig.automation.go_to_requests.len(), 2);
        assert_eq!(rig.automation.posted_system_messages.len(), 1);
    }
}

#[test]
fn a_follow_always_walked_by_the_client_stands_and_asks_again_after_a_failure() {
    let mut rig = leader_twelve_metres_north(ClientPathing::Always);

    assert!(rig.claim(true));
    rig.automation.end_go_to(GoToState::NoRoute, "no route");
    rig.step_frames(0.2);
    assert!(!rig.claim(true));
    assert_eq!(rig.automation.go_to_requests.len(), 1);

    for _ in 0..110 {
        rig.step_frames(0.1);
        let _ = rig.claim(true);
    }
    assert_eq!(rig.automation.go_to_requests.len(), 2);
    assert!(rig.automation.intents.is_empty());
}

#[test]
fn a_follow_with_client_pathing_never_only_steers() {
    let mut rig = leader_twelve_metres_north(ClientPathing::Never);

    assert!(rig.claim(true));
    rig.step_frames(10.0);

    assert!(rig.automation.go_to_requests.is_empty());
    assert!(rig.automation.posted_system_messages.is_empty());
}

#[test]
fn a_follow_walk_ends_when_the_target_is_reached_gone_or_the_turn_is_lost() {
    for ending in 0..3 {
        let mut rig = leader_twelve_metres_north(ClientPathing::Always);
        assert!(rig.claim(true));

        match ending {
            0 => leader_at(&mut rig, 0.0, 1.0),
            1 => {
                rig.automation.objects.remove(&7);
            }
            _ => rig.stop_for_lost_turn(),
        }
        rig.step_frames(0.2);

        assert!(!rig.controller.is_client_walking());
        assert_eq!(rig.automation.stop_go_to_calls, 1, "{ending}");
    }
}

#[test]
fn a_follow_walk_does_not_advance_a_route_the_mode_is_switched_to() {
    let mut rig = leader_twelve_metres_north(ClientPathing::WhenStuck);
    assert!(rig.claim(true));
    rig.step_frames(3.3);
    assert!(rig.controller.is_client_walking());

    rig.settings.mode = RouteMode::Circular;
    rig.settings.waypoints = vec![
        waypoint(RouteWaypointType::Point, position(0.0, 12.0 / 240.0)),
        waypoint(RouteWaypointType::Point, position(12.0 / 240.0, 0.0)),
    ];
    rig.step_frames(0.2);

    assert_eq!(rig.automation.stop_go_to_calls, 1);
    assert_eq!(rig.index(), 0);
}

/// Rule passes and mover frames for `seconds`, as the macro runs them: a
/// rule pass every 0.1 s, the armed mover's frames between.
fn run_passes(rig: &mut Rig, seconds: f64) {
    let mut elapsed = 0.0;
    while elapsed < seconds {
        rig.step_frames(0.1);
        let _ = rig.claim(true);
        elapsed += 0.1;
    }
}

/// A follow with the client's walk under way: at once with Always, after
/// the steered walk is stuck with When stuck.
fn follow_walk_under_way(client_pathing: ClientPathing) -> Rig {
    let mut rig = leader_twelve_metres_north(client_pathing);
    assert!(rig.claim(true));
    if client_pathing == ClientPathing::WhenStuck {
        rig.step_frames(3.3);
    }
    assert_eq!(rig.automation.go_to_requests.len(), 1);
    assert!(rig.controller.is_client_walking());
    rig
}

#[test]
fn a_follow_walk_held_for_another_owner_stands_silent_and_is_asked_again_after_three_seconds() {
    for client_pathing in [ClientPathing::WhenStuck, ClientPathing::Always] {
        let mut rig = leader_twelve_metres_north(client_pathing);
        rig.automation.go_to_answer = NavigationStatus::Held;

        let _ = rig.claim(true);
        if client_pathing == ClientPathing::WhenStuck {
            rig.step_frames(3.3);
        }
        assert_eq!(rig.automation.go_to_requests.len(), 1, "{client_pathing:?}");
        let intents_when_held = rig.automation.intents.len();
        assert!(
            rig.status().contains("driving the character"),
            "{}",
            rig.status()
        );

        // Another owner drives: nothing is steered against its walk and the
        // pass is left to the other rules.
        assert!(!rig.claim(true));
        run_passes(&mut rig, 2.5);
        assert_eq!(rig.automation.go_to_requests.len(), 1, "{client_pathing:?}");
        assert_eq!(rig.automation.intents.len(), intents_when_held);

        run_passes(&mut rig, 0.7);
        assert_eq!(rig.automation.go_to_requests.len(), 2, "{client_pathing:?}");
        assert_eq!(rig.automation.intents.len(), intents_when_held);
        assert!(
            rig.automation.posted_system_messages.is_empty(),
            "{:?}",
            rig.automation.posted_system_messages
        );
        assert_eq!(rig.automation.stop_go_to_calls, 0);
    }
}

#[test]
fn an_interrupted_or_stopped_follow_walk_is_asked_for_again_after_three_seconds() {
    for ending in [GoToState::Interrupted, GoToState::Stopped] {
        let mut rig = follow_walk_under_way(ClientPathing::Always);

        rig.automation.end_go_to(ending, "the player moved");
        run_passes(&mut rig, 2.7);
        assert_eq!(rig.automation.go_to_requests.len(), 1, "{ending:?}");

        run_passes(&mut rig, 0.6);
        assert_eq!(rig.automation.go_to_requests.len(), 2, "{ending:?}");
        assert!(rig.automation.posted_system_messages.is_empty());
        assert!(rig.automation.intents.is_empty());
    }
}

#[test]
fn a_replaced_follow_walk_is_asked_for_again_at_once() {
    for client_pathing in [ClientPathing::WhenStuck, ClientPathing::Always] {
        let mut rig = follow_walk_under_way(client_pathing);
        let intents_at_hand_off = rig.automation.intents.len();

        // Another owner's walk replaces the follow's, and the client holds
        // the next ask for it.
        rig.automation.go_to_report.sequence += 1;
        rig.automation.go_to_answer = NavigationStatus::Held;
        rig.step_frames(0.1);
        assert_eq!(rig.automation.go_to_requests.len(), 2, "{client_pathing:?}");
        assert!(!rig.claim(true));

        run_passes(&mut rig, 2.5);
        assert_eq!(rig.automation.go_to_requests.len(), 2, "{client_pathing:?}");
        run_passes(&mut rig, 0.7);
        assert_eq!(rig.automation.go_to_requests.len(), 3, "{client_pathing:?}");
        assert_eq!(rig.automation.intents.len(), intents_at_hand_off);
        assert!(rig.automation.posted_system_messages.is_empty());
        assert_eq!(rig.automation.stop_go_to_calls, 0);
    }
}

#[test]
fn a_follow_walk_lost_to_portal_space_is_asked_for_again_without_a_word() {
    let mut rig = follow_walk_under_way(ClientPathing::Always);

    rig.automation.end_go_to(GoToState::Lost, "portal space");
    run_passes(&mut rig, 0.2);

    assert_eq!(rig.automation.go_to_requests.len(), 2);
    assert!(rig.controller.is_client_walking());
    assert!(rig.automation.posted_system_messages.is_empty());
}

#[test]
fn switching_from_follow_to_a_route_ends_the_follows_walk() {
    let mut rig = follow_walk_under_way(ClientPathing::Always);

    rig.settings.mode = RouteMode::Circular;
    rig.settings.waypoints = vec![waypoint(
        RouteWaypointType::Point,
        position(12.0 / 240.0, 0.0),
    )];
    rig.step_frames(0.1);

    assert_eq!(rig.automation.stop_go_to_calls, 1);
    assert_eq!(rig.automation.go_to_requests.len(), 2);
    assert_eq!(
        rig.automation.go_to_requests[1].0,
        position(12.0 / 240.0, 0.0)
    );
    assert!(rig.status().starts_with("Waypoint 1/1"), "{}", rig.status());
}

#[test]
fn a_macro_stop_ends_the_follows_walk() {
    let mut rig = follow_walk_under_way(ClientPathing::Always);

    rig.stop_for_macro_stop();

    assert_eq!(rig.automation.stop_go_to_calls, 1);
    assert!(!rig.controller.is_client_walking());

    // The next start asks for a walk at once.
    assert!(rig.claim(true));
    assert_eq!(rig.automation.go_to_requests.len(), 2);
}

#[test]
fn portal_space_ends_the_follows_walk() {
    let mut rig = follow_walk_under_way(ClientPathing::Always);

    rig.automation.navigation_snapshot.is_portal_space = true;
    assert!(!rig.claim(true));
    assert_eq!(rig.automation.stop_go_to_calls, 1);
    assert!(!rig.controller.is_client_walking());
    run_passes(&mut rig, 3.0);
    assert_eq!(rig.automation.go_to_requests.len(), 1);

    // Out of portal space, the leader still in reach: a walk is asked for.
    rig.automation.navigation_snapshot.is_portal_space = false;
    assert!(rig.claim(true));
    assert_eq!(rig.automation.go_to_requests.len(), 2);
    assert!(rig.automation.posted_system_messages.is_empty());
}

#[test]
fn a_stuck_follows_walk_is_not_asked_for_again_as_the_leader_runs_on() {
    let mut rig = follow_walk_under_way(ClientPathing::WhenStuck);
    let intents_at_hand_off = rig.automation.intents.len();

    // The leader runs 20 m east: the client's walk to where it stood runs
    // to its goal.
    for east in 1..=20 {
        leader_at(&mut rig, f64::from(east), 12.0);
        rig.step_frames(0.25);
    }
    assert_eq!(rig.automation.go_to_requests.len(), 1);
    assert_eq!(rig.automation.intents.len(), intents_at_hand_off);
    assert!(rig.controller.is_client_walking());

    // Then the follow steers again, after the leader.
    rig.automation.navigation_snapshot.position = position_facing(0.0, 11.0 / 240.0, 90.0);
    rig.automation.end_go_to(GoToState::Arrived, "arrived");
    rig.step_frames(0.3);
    assert!(!rig.controller.is_client_walking());
    assert!(rig.automation.intents.len() > intents_at_hand_off);
    assert_eq!(rig.automation.go_to_requests.len(), 1);
}

#[test]
fn the_movement_keys_are_let_go_before_a_follow_walk_is_asked_for() {
    let mut rig = leader_twelve_metres_north(ClientPathing::WhenStuck);
    assert!(rig.claim(true));
    rig.step_frames(1.0);
    assert!(rig.automation.intents.iter().any(|intent| intent.forward));
    let clears_while_steering = rig.automation.clear_count;

    rig.settings.client_pathing = ClientPathing::Always;
    {
        let (controller, mut turn) = rig.parts();
        controller.client_pathing_changed(&mut turn);
    }
    rig.step_frames(0.1);

    assert_eq!(rig.automation.go_to_requests.len(), 1);
    assert!(rig.automation.clear_count > clears_while_steering);
}

#[test]
fn a_held_follow_walk_is_forgotten_when_the_follow_lets_go() {
    for way_out in ["reached", "gone", "out of range", "route"] {
        let mut rig = leader_twelve_metres_north(ClientPathing::WhenStuck);
        rig.settings.maximum_distance_meters = 50.0;
        rig.automation.go_to_answer = NavigationStatus::Held;
        assert!(rig.claim(true));
        rig.step_frames(3.3);
        assert_eq!(rig.automation.go_to_requests.len(), 1, "{way_out}");

        match way_out {
            "reached" => leader_at(&mut rig, 0.0, 1.0),
            "gone" => {
                rig.automation.objects.remove(&7);
            }
            "out of range" => leader_at(&mut rig, 0.0, 100.0),
            _ => {
                rig.settings.mode = RouteMode::Circular;
                rig.settings.waypoints = vec![waypoint(
                    RouteWaypointType::Point,
                    position(0.0, 30.0 / 240.0),
                )];
            }
        }
        let _ = rig.claim(true);
        rig.settings.mode = RouteMode::Target;
        rig.settings.waypoints = Vec::new();
        rig.automation.go_to_answer = NavigationStatus::Accepted;
        let intents_before = rig.automation.intents.len();

        // The leader walks off over open ground and the character keeps up:
        // nothing is stuck, so nothing is asked of the client.
        leader_at(&mut rig, 0.0, 25.0);
        for _ in 0..40 {
            rig.automation.navigation_snapshot.position.north_south += 0.1 / 240.0;
            rig.step_frames(0.1);
            let _ = rig.claim(true);
        }
        assert_eq!(rig.automation.go_to_requests.len(), 1, "{way_out}");
        assert!(
            rig.automation.intents[intents_before..]
                .iter()
                .any(|intent| intent.forward),
            "{way_out}"
        );
    }
}

#[test]
fn a_follow_keeps_the_trail_left_after_the_clients_goal_when_the_target_loops_back() {
    let mut rig = Rig::new(
        FakeAutomation::at(snapshot(position_facing(0.0, 0.0, 0.0))),
        route(RouteMode::Target, 3.0, ClientPathing::WhenStuck, Vec::new()),
    );
    rig.settings.follow_target_object_id = 7;
    rig.settings.follow_around_corners = true;
    leader_at(&mut rig, 0.0, 12.0);

    assert!(rig.claim(true));
    for east in 1..=6 {
        leader_at(&mut rig, f64::from(east), 12.0);
        rig.step_frames(0.25);
    }
    rig.step_frames(1.8);
    assert_eq!(
        rig.automation.go_to_requests,
        [(position(6.0 / 240.0, 12.0 / 240.0), 3.0)]
    );
    let intents_at_hand_off = rig.automation.intents.len();

    // While the client walks, the leader goes on east, north, west and
    // back south to 1 m from the client's goal; the client's route passes
    // the start of that trail.
    for (east, north) in [
        (7, 12),
        (8, 12),
        (9, 12),
        (9, 13),
        (9, 14),
        (9, 15),
        (9, 16),
        (8, 16),
        (7, 16),
        (6, 16),
        (6, 15),
        (6, 14),
        (6, 13),
    ] {
        leader_at(&mut rig, f64::from(east), f64::from(north));
        rig.step_frames(0.1);
    }
    rig.automation.navigation_snapshot.position = position_facing(8.0 / 240.0, 10.5 / 240.0, 0.0);
    rig.step_frames(0.1);
    assert!(rig.controller.is_client_walking());

    // The client stops 3 m short of its goal, facing north. The loop the
    // leader walked is still ahead: the follow turns right, towards it,
    // rather than straight north to where the loop came back.
    rig.automation.navigation_snapshot.position = position_facing(6.0 / 240.0, 9.0 / 240.0, 0.0);
    rig.automation.end_go_to(GoToState::Arrived, "arrived");
    rig.step_frames(0.3);

    assert!(!rig.controller.is_client_walking());
    let after = &rig.automation.intents[intents_at_hand_off..];
    assert!(after.iter().any(|intent| intent.turn_right), "{after:?}");
    assert!(after.iter().all(|intent| !intent.turn_left), "{after:?}");
}

#[test]
fn a_held_follow_walk_is_asked_for_again_at_once_after_the_turn_is_lost() {
    let mut rig = leader_twelve_metres_north(ClientPathing::WhenStuck);
    rig.automation.go_to_answer = NavigationStatus::Held;
    assert!(rig.claim(true));
    rig.step_frames(3.3);
    assert_eq!(rig.automation.go_to_requests.len(), 1);
    let intents_when_held = rig.automation.intents.len();

    // The held ask's own decline loses the turn: the wait starts afresh,
    // and nothing is steered against the other owner's walk meanwhile.
    rig.stop_for_lost_turn();
    assert!(!rig.claim(true));
    assert_eq!(rig.automation.go_to_requests.len(), 2);
    run_passes(&mut rig, 2.5);
    assert_eq!(rig.automation.go_to_requests.len(), 2);
    assert_eq!(rig.automation.intents.len(), intents_when_held);
    assert!(rig.automation.posted_system_messages.is_empty());
}

/// A When stuck follow whose stuck walk the client held for another owner.
fn held_follow() -> Rig {
    let mut rig = leader_twelve_metres_north(ClientPathing::WhenStuck);
    rig.automation.go_to_answer = NavigationStatus::Held;
    assert!(rig.claim(true));
    rig.step_frames(3.3);
    assert_eq!(rig.automation.go_to_requests.len(), 1);
    rig
}

#[test]
fn a_door_on_the_way_does_not_end_a_held_follows_wait() {
    let mut rig = held_follow();
    let intents_when_held = rig.automation.intents.len();

    // A closed door 2.4 m ahead is opened while the other owner drives.
    rig.settings.open_doors = true;
    rig.automation
        .world_objects
        .push(door(55, "Door", position(0.0, 2.4 / 240.0), true));
    assert!(rig.door(0.05, true));
    rig.automation.world_objects[0].is_open = true;
    assert!(!rig.door(0.05, true));

    // The wait goes on: nothing is steered against the other owner's walk,
    // and the walk is asked for again when the 3 s are up.
    run_passes(&mut rig, 2.3);
    assert_eq!(rig.automation.go_to_requests.len(), 1);
    assert_eq!(rig.automation.intents.len(), intents_when_held);
    run_passes(&mut rig, 0.8);
    assert_eq!(rig.automation.go_to_requests.len(), 2);
}

#[test]
fn portal_space_ends_a_held_follows_wait() {
    let mut rig = held_follow();

    rig.automation.navigation_snapshot.is_portal_space = true;
    assert!(!rig.claim(true));
    rig.automation.navigation_snapshot.is_portal_space = false;
    rig.automation.go_to_answer = NavigationStatus::Accepted;
    let intents_after_portal = rig.automation.intents.len();

    // Out of portal space the follow steers again and asks nothing of the
    // client until it is stuck.
    leader_at(&mut rig, 0.0, 25.0);
    for _ in 0..40 {
        rig.automation.navigation_snapshot.position.north_south += 0.1 / 240.0;
        rig.step_frames(0.1);
        let _ = rig.claim(true);
    }
    assert_eq!(rig.automation.go_to_requests.len(), 1);
    assert!(rig.automation.intents.len() > intents_after_portal);
}
