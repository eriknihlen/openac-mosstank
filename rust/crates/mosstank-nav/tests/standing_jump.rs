//! A route's jump points on a character with a real body, the route driven
//! as the plugin drives it: its mover is stepped on every tick and takes a
//! frame every 47 ms, and its rule claims a pass every 293 ms. The character
//! stands on the point until the jump leaves; a jump is made again only when
//! nothing came of it and it would leave from the same spot.

#[path = "common/body.rs"]
mod body;
mod common;

use ac_nav::motor;
use ac_plugin_abi::TICK_SECONDS;
use ac_plugin_abi::navigation::{
    GoToState, MoveDirection, MovePace, MoveProgress, MoveReport, MoveState, NavigationStatus,
};
use body::{Asked, BodyClient};
use common::{FakeAutomation, Rig, position, rig, waypoint};
use mosstank_formats::route::{
    ClientPathing, RouteJumpDirection, RouteMode, RouteWaypoint, RouteWaypointType,
};

const PASSES: [f32; 7] = [0.004, 0.010, 0.016, 0.033, 0.05, 0.1, 0.18];
const RULE_PASS_SECONDS: f64 = 0.293;

/// A route, the character on it, and whose turn it is.
struct Walk {
    rig: Rig,
    client: BodyClient,
    since_rule_pass: f64,
    /// Another rule has the turn of the pass.
    lost: bool,
    /// The cooldown slots hold navigation off.
    blocked: bool,
    /// The client's own walk was stopped, which it takes up a pass later.
    walk_ends: bool,
    /// The character was in the air at some tick.
    seen_airborne: bool,
}

fn jump_here(client: &BodyClient, charge_milliseconds: i32, shift: bool) -> RouteWaypoint {
    let mut jump = waypoint(RouteWaypointType::Jump, client.snapshot().position);
    jump.jump_heading_degrees = 0.0;
    jump.jump_charge_milliseconds = charge_milliseconds;
    jump.jump_hold_shift = shift;
    jump
}

impl Walk {
    fn new(client: BodyClient, route: Vec<RouteWaypoint>) -> Self {
        Self {
            rig: rig(
                FakeAutomation::at(client.snapshot()),
                RouteMode::Once,
                route,
            ),
            client,
            since_rule_pass: RULE_PASS_SECONDS,
            lost: false,
            blocked: false,
            walk_ends: false,
            seen_airborne: false,
        }
    }

    fn jump(charge_milliseconds: i32, shift: bool) -> Self {
        let client = BodyClient::new();
        let route = vec![jump_here(&client, charge_milliseconds, shift)];
        Self::new(client, route)
    }

    /// Another rule takes the turn, or gives it back.
    fn lose_turn(&mut self, lost: bool) {
        self.lost = lost;
        if lost {
            self.call(|rig| rig.stop_for_lost_turn());
        }
    }

    /// One call into the route, what it asks for carried out.
    fn call(&mut self, ask: impl FnOnce(&mut Rig)) {
        let refuses = self.client.is_charging();
        let automation = &mut self.rig.automation;
        automation.navigation_snapshot = self.client.snapshot();
        automation.move_report = self.client.report();
        automation.jump_status = if refuses {
            NavigationStatus::Rejected
        } else {
            NavigationStatus::Accepted
        };
        automation.moves.clear();
        automation.jumps.clear();
        automation.stopped_moves.clear();
        let stops = automation.stop_go_to_calls;
        ask(&mut self.rig);
        let automation = &self.rig.automation;
        self.walk_ends |= automation.stop_go_to_calls != stops;
        self.client.carry_out(&Asked {
            stops: automation.stopped_moves.iter().copied().flatten().collect(),
            moves: automation.moves.iter().map(|m| (m.0, m.1)).collect(),
            jump: automation.jumps.first().copied().filter(|_| !refuses),
        });
    }

    /// One plugin tick: the armed mover's frame, then the rule pass.
    fn tick(&mut self) {
        self.seen_airborne |= self.client.is_airborne();
        // The rig's step adds the same to it every time.
        self.rig.automation.pass_ms = self.client.wall_ms;
        let clear = !self.blocked;
        self.call(|rig| rig.step(TICK_SECONDS, clear));
        self.since_rule_pass += TICK_SECONDS;
        if self.since_rule_pass >= RULE_PASS_SECONDS {
            self.since_rule_pass = 0.0;
            if !self.lost && !self.blocked {
                self.call(|rig| {
                    rig.claim(true);
                });
            }
        }
    }

    fn pass(&mut self, seconds: f32) {
        if std::mem::take(&mut self.walk_ends) {
            self.client.let_go();
        }
        let mut due = 0;
        self.client.pass(seconds, |_, _| due += 1);
        for _ in 0..due {
            self.tick();
        }
    }

    fn run(&mut self, pass: f32, seconds: f32) {
        for _ in 0..(seconds / pass).ceil() as usize {
            self.pass(pass);
        }
    }

    fn said(&self) -> &[String] {
        &self.rig.automation.posted_system_messages
    }

    fn is_done(&self) -> bool {
        self.rig.index() == i32::try_from(self.rig.settings.waypoints.len()).unwrap()
    }
}

/// The client's own standing jump.
fn own_jump(power: f32, pace: motor::MovePace, pass: f32) -> BodyClient {
    let mut own = BodyClient::new();
    own.jump_leaving_at(power, pace);
    for _ in 0..(4.0 / pass) as usize {
        own.pass(pass, |_, _| {});
    }
    own
}

fn assert_flew_as(client: &BodyClient, own: &BodyClient, what: &str) {
    assert!(client.took_off.is_some(), "{what}: never left");
    assert!(client.ground_covered() < 0.01, "{what}: walked");
    assert!((client.height - own.height).abs() < 0.01, "{what}");
    let (went, asked) = (client.flight(), own.flight());
    assert!(went.distance(asked) < 0.02, "{what}: {went} for {asked}");
    assert_eq!(client.jumps_begun(), 1, "{what}");
}

#[test]
fn a_route_jump_leaves_from_its_point_as_the_clients_own_jump_does() {
    for pass in PASSES {
        for (hold, power) in [
            (30, 0.03f32),
            (40, 0.04),
            (50, 0.05),
            (70, 0.07),
            (100, 0.1),
            (450, 0.45),
        ] {
            for (shift, pace) in [(true, motor::MovePace::Walk), (false, motor::MovePace::Run)] {
                let what = format!("{hold} ms, shift {shift}, {pass} s a pass");
                let mut walk = Walk::jump(hold, shift);
                walk.run(pass, 4.0);
                assert_flew_as(&walk.client, &own_jump(power, pace, pass), &what);
                assert!(walk.is_done(), "{what}");
                assert!(walk.said().is_empty(), "{what}: {:?}", walk.said());
            }
        }
    }
}

#[test]
fn a_route_jump_strafes_from_its_point() {
    let mut walk = Walk::jump(300, false);
    walk.rig.settings.waypoints[0].jump_direction = RouteJumpDirection::StrafeRight;
    walk.run(0.016, 4.0);
    assert!(walk.client.ground_covered() < 0.01);
    let flight = walk.client.flight();
    assert!(flight.x > 1.0 && flight.y.abs() < 0.01, "{flight}");
}

/// A character bounces and slides on after a landing: the second jump waits
/// for it to stand, and then stands too.
#[test]
fn a_jump_right_after_another_stands_too() {
    for pass in PASSES {
        let client = BodyClient::new();
        let route = vec![
            jump_here(&client, 300, false),
            jump_here(&client, 300, false),
        ];
        let mut walk = Walk::new(client, route);
        while walk.client.jumps_begun() < 2 {
            walk.pass(pass);
        }
        walk.client.mark();
        walk.run(pass, 4.0);
        let ground = walk.client.ground_covered();
        // The last of the slide; the charge walked through is over 2 m.
        assert!(ground < 0.5, "at {pass}: {ground}");
        assert_eq!(walk.client.jumps_begun(), 2);
        assert!(walk.is_done());
    }
}

/// A route that walks up to its jump point lets go of the walk first, so the
/// jump is a standing one, also while the client has yet to end the walk.
#[test]
fn a_route_that_arrives_walking_jumps_from_a_standstill() {
    for pass in PASSES {
        let client = BodyClient::new();
        let mut ahead = client.snapshot().position;
        ahead.north_south += 10.0 / 240.0;
        let mut jump = jump_here(&client, 300, false);
        jump.position = ahead.clone();
        let point = waypoint(RouteWaypointType::Point, ahead);
        let mut walk = Walk::new(client, vec![point, jump]);
        walk.rig.settings.client_pathing = ClientPathing::Always;
        while walk.rig.automation.go_to_requests.is_empty() {
            walk.pass(pass);
        }
        walk.client.hold(MoveDirection::Forward, MovePace::Run);
        while !walk.client.is_charging() {
            assert_eq!(
                walk.rig.automation.go_to_report.state == GoToState::Stopped,
                walk.walk_ends || walk.rig.index() == 1
            );
            walk.pass(pass);
        }
        assert_eq!(walk.rig.automation.stop_go_to_calls, 1, "at {pass}");
        walk.client.mark();
        walk.run(pass, 4.0);
        let own = own_jump(0.3, motor::MovePace::Run, pass);
        assert_flew_as(&walk.client, &own, &format!("at {pass}"));
    }
}

/// A character something other than the route moves takes that along.
#[test]
fn a_route_jump_of_a_character_moved_by_something_else_is_a_running_one() {
    for pass in PASSES {
        let mut walk = Walk::jump(300, false);
        walk.client.hold(MoveDirection::Forward, MovePace::Run);
        while !walk.client.is_charging() {
            walk.pass(pass);
        }
        walk.client.mark();
        walk.run(pass, 4.0);
        let ground = walk.client.ground_covered();
        assert!(ground > 2.0, "at {pass}: ran only {ground}");
        assert!(walk.client.flight().y > 10.0, "at {pass}");
        assert_eq!(walk.client.jumps_begun(), 1);
    }
}

/// On the run the key goes down with the jump, on the spot a pass after it.
#[test]
fn the_key_goes_down_with_a_running_jump_and_after_a_standing_one() {
    for (state, keys) in [(MoveState::Moving, 1), (MoveState::Stopped, 0)] {
        let mut jump = waypoint(RouteWaypointType::Jump, position(0.0, 0.0));
        jump.jump_charge_milliseconds = 300;
        let mut client = FakeAutomation::at(common::snapshot(position(0.0, 0.0)));
        client.move_report.travel = MoveProgress {
            state,
            ..MoveProgress::default()
        };
        let mut route = rig(client, RouteMode::Once, vec![jump]);
        route.frame(0.05);
        assert_eq!(route.automation.jumps, [0.3]);
        assert_eq!(route.automation.moves.len(), keys, "{state:?}");
        route.frame(0.05);
        assert_eq!(route.automation.moves.len(), 1, "{state:?}");
    }
}

/// Another rule takes the turn just after take-off, or a cooldown slot shuts
/// the route out: the route has jumped and does not leap on from where it
/// came down.
#[test]
fn a_turn_lost_in_the_air_does_not_jump_again() {
    for pass in [0.004f32, 0.010, 0.016, 0.033] {
        for after in [0.0f32, 0.02, 0.05, 0.07] {
            for blocked in [false, true] {
                for hold in [50, 300] {
                    let what = format!("{hold} ms, {pass} a pass, lost after {after}, {blocked}");
                    let mut walk = Walk::jump(hold, false);
                    while !walk.client.is_airborne() {
                        walk.pass(pass);
                    }
                    walk.run(pass, after);
                    if blocked {
                        walk.blocked = true;
                    } else {
                        walk.lose_turn(true);
                    }
                    walk.run(pass, 3.0);
                    // Lost as it leaves, the key can take the leap with it;
                    // still on the spot, the character may then jump again.
                    let leapt = walk.client.distance() > 0.5;
                    walk.blocked = false;
                    walk.lose_turn(false);
                    walk.run(pass, 5.0);
                    // The body's own first step in the air is up to 33 ms off.
                    assert!(leapt || after < 0.04, "{what}");
                    let most = if leapt { 1 } else { 2 };
                    assert!(walk.client.jumps_begun() <= most, "{what}");
                    assert!(walk.is_done(), "{what}");
                    assert!(walk.said().is_empty(), "{what}: {:?}", walk.said());
                }
            }
        }
    }
}

/// The turn lost while the jump charges takes its key away: it goes straight
/// up, and is made again from the spot, once, as asked.
#[test]
fn a_turn_lost_in_the_charge_leaps_at_most_once() {
    for blocked in [false, true] {
        let mut walk = Walk::jump(300, false);
        while !walk.client.body_charges() {
            walk.pass(0.016);
        }
        if blocked {
            walk.blocked = true;
        } else {
            walk.lose_turn(true);
        }
        walk.run(0.016, 3.0);
        assert!(walk.client.distance() < 0.01, "straight up");
        walk.blocked = false;
        walk.lose_turn(false);
        walk.run(0.016, 6.0);
        assert!(walk.client.jumps_begun() <= 2);
        // One leap and its slide; two would come to more than 20 m.
        assert!(walk.client.distance() < 16.0, "one leap at most");
        assert!(walk.is_done());
    }
}

/// One long pass carries the character up and down again between two looks.
#[test]
fn a_route_jump_hidden_in_a_long_pass_is_not_made_again() {
    let mut hidden = 0;
    for hitch in [0.6f32, 0.7, 0.8, 1.0] {
        for before in 1..14 {
            let what = format!("a pass of {hitch} s after {before}");
            let mut walk = Walk::jump(100, false);
            for pass in 0..400 {
                walk.pass(if pass == before { hitch } else { 0.016 });
            }
            hidden += i32::from(!walk.seen_airborne);
            assert!(walk.client.distance() > 2.0, "{what}: leapt");
            assert_eq!(walk.client.jumps_begun(), 1, "{what}");
            assert!(walk.is_done(), "{what}");
            assert!(walk.said().is_empty(), "{what}: {:?}", walk.said());
        }
    }
    assert!(hidden > 0, "no pass hid a jump");
}

#[test]
fn a_route_jump_refused_once_works_the_second_time() {
    for pass in PASSES {
        let mut walk = Walk::jump(300, false);
        while walk.client.jumps_begun() < 2 {
            walk.pass(pass);
            // Too much to carry as the first jump is let go of, and only then.
            let first = walk.client.jumps_begun() == 1;
            walk.client.overburden(first && walk.client.body_charges());
        }
        walk.client.overburden(false);
        assert!(walk.client.took_off.is_none(), "at {pass}: refused");
        assert!(walk.client.distance() < 0.5, "at {pass}: on its spot");
        walk.run(pass, 4.0);

        assert!(walk.client.flight().y > 10.0, "at {pass}");
        assert_eq!(walk.client.jumps_begun(), 2, "at {pass}");
        assert!(walk.is_done());
        assert!(walk.said().is_empty(), "{:?}", walk.said());
    }
}

#[test]
fn a_route_jump_the_body_refuses_is_tried_again_and_then_said() {
    let mut walk = Walk::jump(300, true);
    for _ in 0..400 {
        walk.pass(0.016);
        walk.client.overburden(walk.client.body_charges());
    }
    assert!(walk.client.took_off.is_none());
    assert_eq!(walk.client.jumps_begun(), 3);
    assert!(walk.client.distance() < 0.5);
    assert_eq!(walk.said().len(), 1, "{:?}", walk.said());
    assert!(walk.said()[0].contains("did not leave the ground after 3"));
    assert!(walk.is_done());
}

#[test]
fn a_route_jump_that_walked_off_is_said_and_not_made_from_there() {
    let mut walk = Walk::jump(300, false);
    walk.client.overburden(true);
    walk.run(0.016, 6.0);
    assert!(walk.client.took_off.is_none());
    assert!(walk.client.distance() > 0.5);
    assert_eq!(walk.client.jumps_begun(), 1);
    assert_eq!(walk.said().len(), 1, "{:?}", walk.said());
    assert!(walk.is_done());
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

/// Off a ledge a jump can come down right below its point.
#[test]
fn an_unseen_route_jump_that_came_down_lower_is_not_made_again() {
    for (rise_meters, jumps) in [(0.0, 2), (-3.0, 1), (2.0, 1)] {
        let mut jump = waypoint(RouteWaypointType::Jump, position(0.0, 0.0));
        jump.jump_charge_milliseconds = 100;
        let client = FakeAutomation::at(common::snapshot(position(0.0, 0.0)));
        let mut route = rig(client, RouteMode::Once, vec![jump]);
        route.frame(0.05);
        route.frame(0.05);
        // One long pass, and the character is down again.
        route.automation.pass_ms += 1_500;
        let position = &mut route.automation.navigation_snapshot.position;
        position.north_south += 0.3 / 240.0;
        position.elevation += rise_meters / 240.0;
        route.automation.move_report.jump_sequence = 1;
        for _ in 0..12 {
            route.frame(0.05);
        }
        assert_eq!(route.automation.jumps.len(), jumps, "{rise_meters} m up");
        assert!(route.automation.posted_system_messages.is_empty());
    }
}
