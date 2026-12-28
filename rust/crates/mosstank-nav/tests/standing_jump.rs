//! A route's jump points on a character with a real body: it stands on the
//! point until the jump leaves, and a jump that never left the ground is
//! tried again and then said.

#[path = "common/body.rs"]
mod body;
mod common;

use ac_plugin_abi::navigation::{MoveReport, NavigationStatus};
use body::{Asked, BodyClient};
use common::{FakeAutomation, Rig, position, rig, waypoint};
use mosstank_formats::route::{RouteJumpDirection, RouteMode, RouteWaypointType};

fn jump_route(client: &BodyClient, charge_milliseconds: i32, shift: bool) -> Rig {
    let mut jump = waypoint(RouteWaypointType::Jump, client.snapshot().position);
    jump.jump_heading_degrees = 0.0;
    jump.jump_charge_milliseconds = charge_milliseconds;
    jump.jump_hold_shift = shift;
    rig(
        FakeAutomation::at(client.snapshot()),
        RouteMode::Once,
        vec![jump],
    )
}

fn frame(rig: &mut Rig, client: &mut BodyClient, seconds: f64) {
    let refuses = client.is_charging();
    let automation = &mut rig.automation;
    automation.navigation_snapshot = client.snapshot();
    automation.move_report = client.report();
    automation.jump_status = if refuses {
        NavigationStatus::Rejected
    } else {
        NavigationStatus::Accepted
    };
    automation.moves.clear();
    automation.jumps.clear();
    automation.stopped_moves.clear();
    // The rig's own call adds the same to it every time.
    automation.pass_ms = client.wall_ms;
    rig.frame(seconds);
    let automation = &rig.automation;
    client.carry_out(&Asked {
        stops: automation.stopped_moves.iter().copied().flatten().collect(),
        moves: automation.moves.iter().map(|m| (m.0, m.1)).collect(),
        jump: automation.jumps.first().copied().filter(|_| !refuses),
    });
}

fn run(rig: &mut Rig, client: &mut BodyClient, pass: f32, seconds: f32) {
    for _ in 0..(seconds / pass).ceil() as usize {
        client.pass(pass, |client, seconds| frame(rig, client, seconds));
    }
}

#[test]
fn a_route_jump_leaves_from_its_point_as_the_clients_own_jump_does() {
    for pass in [0.004f32, 0.010, 0.016, 0.033, 0.1, 0.18] {
        for (shift, pace) in [
            (true, ac_nav::motor::MovePace::Walk),
            (false, ac_nav::motor::MovePace::Run),
        ] {
            let mut own = BodyClient::new();
            own.jump_leaving_at(0.45, pace);
            for _ in 0..(4.0 / pass) as usize {
                own.pass(pass, |_, _| {});
            }

            let mut client = BodyClient::new();
            let mut route = jump_route(&client, 450, shift);
            run(&mut route, &mut client, pass, 4.0);

            assert!(client.took_off.is_some(), "at {pass}");
            assert!(client.ground_covered() < 0.01, "at {pass}: walked");
            assert!((client.height - own.height).abs() < 0.01, "at {pass}");
            let (went, asked) = (client.flight(), own.flight());
            assert!(went.distance(asked) < 0.02, "at {pass}: {went} for {asked}");
            assert_eq!(client.jumps_begun(), 1);
            assert!(route.automation.posted_system_messages.is_empty());
        }
    }
}

#[test]
fn a_route_jump_strafes_from_its_point() {
    let mut client = BodyClient::new();
    let mut route = jump_route(&client, 300, false);
    route.settings.waypoints[0].jump_direction = RouteJumpDirection::StrafeRight;
    run(&mut route, &mut client, 0.016, 4.0);
    assert!(client.ground_covered() < 0.01);
    assert!(client.flight().x > 1.0 && client.flight().y.abs() < 0.01);
}

#[test]
fn a_route_jump_the_body_refuses_is_tried_again_and_then_said() {
    let mut client = BodyClient::new();
    client.overburden();
    let mut route = jump_route(&client, 300, true);
    run(&mut route, &mut client, 0.016, 6.0);

    assert!(client.took_off.is_none());
    assert_eq!(client.jumps_begun(), 3);
    let said = &route.automation.posted_system_messages;
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("did not leave the ground"), "{said:?}");
}

#[test]
fn a_route_jump_the_client_refuses_presses_no_key() {
    let mut jump = waypoint(RouteWaypointType::Jump, position(0.0, 0.0));
    jump.jump_charge_milliseconds = 300;
    let mut client = FakeAutomation::at(common::snapshot(position(0.0, 0.0)));
    client.jump_status = NavigationStatus::Rejected;
    client.move_report = MoveReport {
        jump_sequence: 4,
        jump_charging: true,
        ..MoveReport::default()
    };
    let mut route = rig(client, RouteMode::Once, vec![jump]);
    for _ in 0..200 {
        route.frame(0.1);
    }
    assert_eq!(route.automation.jumps.len(), 3);
    assert!(route.automation.moves.is_empty());
    assert_eq!(route.automation.posted_system_messages.len(), 1);
}
