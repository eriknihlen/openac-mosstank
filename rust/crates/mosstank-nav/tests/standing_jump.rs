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
use mosstank_nav::standing_jump::{JumpWatch, KeylessJump, Outcome};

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

    /// Passes of `pass` seconds until `done`, and no more than twenty seconds
    /// of them.
    fn until(&mut self, pass: f32, what: &str, done: impl Fn(&Self) -> bool) {
        for _ in 0..(20.0 / pass) as usize {
            if done(self) {
                return;
            }
            self.pass(pass);
        }
        panic!("at {pass}: no {what} within twenty seconds");
    }

    /// The macro is stopped, or started again.
    fn stop_macro(&mut self, stopped: bool) {
        self.lost = stopped;
        if stopped {
            self.call(|rig| rig.stop_for_macro_stop());
        } else {
            self.call(|rig| {
                rig.anchor();
            });
            // A macro that starts takes its first pass at once.
            self.since_rule_pass = RULE_PASS_SECONDS;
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
        walk.until(pass, "second jump", |walk| walk.client.jumps_begun() == 2);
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
        walk.until(pass, "walk", |walk| {
            !walk.rig.automation.go_to_requests.is_empty()
        });
        walk.client.hold(MoveDirection::Forward, MovePace::Run);
        walk.until(pass, "charge", |walk| {
            assert_eq!(
                walk.rig.automation.go_to_report.state == GoToState::Stopped,
                walk.walk_ends || walk.rig.index() == 1
            );
            walk.client.is_charging()
        });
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
        walk.until(pass, "charge", |walk| walk.client.is_charging());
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
                    walk.until(pass, "take-off", |walk| walk.client.is_airborne());
                    walk.run(pass, after);
                    if blocked {
                        walk.blocked = true;
                    } else {
                        walk.lose_turn(true);
                    }
                    walk.run(pass, 3.0);
                    walk.blocked = false;
                    walk.lose_turn(false);
                    walk.run(pass, 5.0);
                    assert_one_leap(&walk, hold, pass, after < 0.04, &what);
                    assert!(walk.is_done(), "{what}");
                }
            }
        }
    }
}

/// The character has made the route's leap, and made it once. Its key let go
/// of right after take-off (`early`), before the body's own first step in the
/// air, up to 33 ms later, takes the leap with it: that one comes down on the
/// spot, and the leap is a second jump.
fn assert_one_leap(walk: &Walk, hold: i32, pass: f32, early: bool, what: &str) {
    let power = hold as f32 / 1000.0;
    let own = own_jump(power, motor::MovePace::Run, pass).flight().y;
    let went = walk.client.distance();
    // The slide after the landing comes on top; a second leap would too.
    assert!(
        went > own * 0.75 && went < own * 1.7,
        "{what}: went {went:.2} m for {own:.2}, {} jumps",
        walk.client.jumps_begun()
    );
    let most = if early { 2 } else { 1 };
    assert!(walk.client.jumps_begun() <= most, "{what}");
    assert!(walk.said().is_empty(), "{what}: {:?}", walk.said());
}

/// The macro stopped once the jump has left, and started again: the jump
/// point is done, and the route goes on from the far side.
#[test]
fn a_macro_stopped_in_the_leap_does_not_leap_again() {
    let mut wrong = Vec::new();
    for hold in [300, 600, 1000] {
        // How long the character is in the air.
        let mut air = Walk::jump(hold, false);
        air.until(0.010, "take-off", |walk| walk.client.is_airborne());
        let up = air.client.wall_ms;
        air.until(0.010, "landing", |walk| walk.client.landed.is_some());
        let air = (air.client.wall_ms - up) as f32 / 1000.0;
        for pass in [0.004f32, 0.010, 0.016, 0.033, 0.1] {
            for stop in [
                0.0,
                0.02,
                0.05,
                air / 2.0,
                air - 0.05,
                air + 0.03,
                air + 0.1,
            ] {
                for gap in [0.03f32, 0.1, 0.5, 3.0] {
                    let what =
                        format!("{hold} ms, {pass}, stopped {stop:.2} s after take-off, gap {gap}");
                    let mut walk = Walk::jump(hold, false);
                    let mut far = walk.client.snapshot().position;
                    far.north_south += 60.0 / 240.0;
                    walk.rig
                        .settings
                        .waypoints
                        .push(waypoint(RouteWaypointType::Point, far));
                    walk.until(pass, "take-off", |walk| walk.client.is_airborne());
                    walk.run(pass, stop);
                    walk.stop_macro(true);
                    walk.run(pass, gap);
                    walk.stop_macro(false);
                    walk.run(pass, 10.0);
                    let own = own_jump(hold as f32 / 1000.0, motor::MovePace::Run, pass)
                        .flight()
                        .y;
                    let went = walk.client.distance();
                    let most = if stop < 0.04 { 2 } else { 1 };
                    if went < own * 0.75
                        || went > own * 1.7
                        || walk.client.jumps_begun() > most
                        || walk.rig.index() != 1
                        || !walk.said().is_empty()
                    {
                        wrong.push(format!(
                            "{what}: went {went:.2} m for {own:.2}, {} jumps, at waypoint {}, {:?}",
                            walk.client.jumps_begun(),
                            walk.rig.index(),
                            walk.said()
                        ));
                    }
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of 420:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// A circular or back-and-forth route starts at its nearest point whatever
/// it did before: a stop in the leap leaves its place and its way as they
/// are.
#[test]
fn a_macro_stopped_in_the_leap_leaves_other_routes_where_they_are() {
    for mode in [RouteMode::Circular, RouteMode::Linear] {
        for stop in [0.0f32, 0.3, 1.5] {
            let client = BodyClient::new();
            let here = client.snapshot().position;
            let route = vec![
                waypoint(RouteWaypointType::Point, here),
                jump_here(&client, 300, false),
            ];
            let mut walk = Walk::new(client, route);
            walk.rig.settings.mode = mode;
            walk.until(0.016, "take-off", |walk| walk.client.is_airborne());
            assert_eq!(walk.rig.index(), 1);
            walk.run(0.016, stop);
            // Landed, the jump point is done before the stop.
            let before = (walk.rig.index(), walk.rig.controller.reversing());
            walk.stop_macro(true);
            walk.run(0.016, 3.0);
            let after = (walk.rig.index(), walk.rig.controller.reversing());
            assert_eq!(before, after, "{mode:?}, stopped after {stop}");
            walk.stop_macro(false);
            assert_eq!(walk.rig.index(), 0, "{mode:?}: the nearest point");
        }
    }
}

/// The turn lost while the jump charges takes its key away, and the character
/// goes straight up. That was not the route's jump: with the turn back it
/// jumps from its spot, once.
#[test]
fn a_turn_lost_in_the_charge_jumps_once_it_is_back() {
    for pass in [0.010, 0.016, 0.033] {
        // Back while the client still charges, in the hop, and long after.
        for back in [0.05f32, 0.5, 3.0] {
            for blocked in [false, true] {
                let what = format!("{pass} s a pass, back after {back}, {blocked}");
                let mut walk = Walk::jump(300, false);
                walk.until(pass, "charge", |walk| walk.client.body_charges());
                if blocked {
                    walk.blocked = true;
                } else {
                    walk.lose_turn(true);
                }
                walk.run(pass, back);
                assert!(walk.client.distance() < 0.01, "{what}: no leap yet");
                walk.blocked = false;
                walk.lose_turn(false);
                walk.run(pass, 8.0);
                assert_leapt_once(&walk, 0.3, pass, &what);
            }
        }
    }
}

/// The second of the client's jumps, after one that went straight up, took
/// the character as far as its own standing jump does; the route is done and
/// has nothing to say.
fn assert_leapt_once(walk: &Walk, power: f32, pass: f32, what: &str) {
    let own = own_jump(power, motor::MovePace::Run, pass).flight().y;
    let went = walk.client.distance();
    // The slide after the landing comes on top; a second leap would too.
    assert!(
        went > own - 0.1 && went < own * 1.7,
        "{what}: went {went:.2} m for {own:.2}"
    );
    assert_eq!(walk.client.jumps_begun(), 2, "{what}");
    assert!(walk.is_done(), "{what}");
    assert!(walk.said().is_empty(), "{what}: {:?}", walk.said());
}

/// The macro stopped and started again while the client still charges the
/// route's jump: that one has lost its key and goes straight up, and is not
/// taken for the one the route asks for after it.
#[test]
fn a_macro_started_again_in_the_charge_still_leaps() {
    let mut wrong = Vec::new();
    for (hold, power) in [(300, 0.3f32), (600, 0.6), (1000, 1.0)] {
        for gap in [0.05f32, 0.1, 0.2] {
            let mut walk = Walk::jump(hold, false);
            walk.until(0.016, "charge", |walk| walk.client.body_charges());
            walk.run(0.016, 0.1);
            walk.stop_macro(true);
            walk.run(0.016, gap);
            walk.stop_macro(false);
            walk.run(0.016, 12.0);
            let own = own_jump(power, motor::MovePace::Run, 0.016).flight().y;
            let went = walk.client.distance();
            if went < own - 0.1 || walk.client.jumps_begun() != 2 || !walk.is_done() {
                wrong.push(format!(
                    "{hold} ms, gap {gap}: went {went:.2} m for {own:.2}, {} jumps, done {}, {:?}",
                    walk.client.jumps_begun(),
                    walk.is_done(),
                    walk.said()
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of 9:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// The client's clock for a charge stands still on a character that has been
/// in the world for days. The route does not wait for such a charge for ever:
/// it says so and goes on, whether the charge is its own or an earlier one.
#[test]
fn a_charge_the_client_never_ends_is_said_and_does_not_hold_the_route() {
    for earlier in [false, true] {
        let mut client = BodyClient::new();
        client.age(262_144.0);
        let route = vec![jump_here(&client, 300, false)];
        if earlier {
            assert!(client.jump(0.3));
        }
        let mut walk = Walk::new(client, route);
        walk.run(0.010, 12.0);
        assert!(walk.client.is_charging());
        assert!(walk.client.took_off.is_none());
        assert_eq!(walk.client.jumps_begun(), 1, "earlier {earlier}");
        assert!(walk.is_done(), "earlier {earlier}: {}", walk.rig.status());
        assert_eq!(walk.said().len(), 1, "{:?}", walk.said());
        assert!(
            walk.said()[0].contains("still charges"),
            "{:?}",
            walk.said()
        );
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
        // Too much to carry as the first jump is let go of, and only then.
        for _ in 0..(20.0 / pass) as usize {
            if walk.client.jumps_begun() == 2 {
                break;
            }
            walk.pass(pass);
            let first = walk.client.jumps_begun() == 1;
            walk.client.overburden(first && walk.client.body_charges());
        }
        assert_eq!(walk.client.jumps_begun(), 2, "at {pass}: tried again");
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

/// A refused ask is no attempt: it is asked again for as long as the client
/// is waited for, no key is pressed, and one that never comes is said.
#[test]
fn a_route_jump_the_client_refuses_presses_no_key() {
    let mut jump = waypoint(RouteWaypointType::Jump, position(0.0, 0.0));
    jump.jump_charge_milliseconds = 300;
    let mut client = FakeAutomation::at(common::snapshot(position(0.0, 0.0)));
    client.jump_status = NavigationStatus::Rejected;
    let mut route = rig(client, RouteMode::Once, vec![jump]);
    // More refusals than the route has attempts, and then a jump after all.
    for _ in 0..10 {
        route.frame(0.1);
    }
    assert!(route.automation.jumps.len() > 3);
    assert!(route.automation.moves.is_empty());
    assert!(route.automation.posted_system_messages.is_empty());
    for _ in 0..40 {
        route.frame(0.1);
    }
    assert!(route.automation.moves.is_empty());
    assert_eq!(route.automation.posted_system_messages.len(), 1);
    assert_eq!(route.index(), 1);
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
        route.automation.move_report.jump_charging = false;
        for _ in 0..12 {
            route.frame(0.05);
        }
        assert_eq!(route.automation.jumps.len(), jumps, "{rise_meters} m up");
        assert!(route.automation.posted_system_messages.is_empty());
    }
}

/// Only the flight of the jump the client counted for the ask is the ask's,
/// however long ago the plugin's own count of the charge ran out.
#[test]
fn the_flight_of_another_jump_is_not_the_jumps_own() {
    let here = position(0.0, 0.0);
    let mut air = common::snapshot(here.clone());
    air.is_airborne = true;
    let report = |jump_sequence, jump_charging| MoveReport {
        jump_sequence,
        jump_charging,
        ..MoveReport::default()
    };
    // The jump is the client's fifth.
    let watch = JumpWatch::new(here.clone(), &report(4, false), 0, false);
    for (flight, outcome) in [
        (report(4, false), Outcome::Charging),
        (report(5, true), Outcome::Charging),
        (report(5, false), Outcome::Jumped),
        (report(6, false), Outcome::OnTheSpot),
    ] {
        let mut watch = watch.clone();
        watch.look(&air, &flight, 10, true);
        assert_eq!(watch.outcome(&here), outcome, "{flight:?}");
    }
}

/// A leap well on its way when its key is let go of, and stopped by a wall
/// then, has leapt all the same; only one that never got going has not.
#[test]
fn a_leap_that_hits_a_wall_is_not_taken_for_a_hop() {
    let before = MoveReport::default();
    let after = MoveReport {
        jump_sequence: 1,
        ..MoveReport::default()
    };
    for (meters, leapt) in [(3.0, true), (0.3, false)] {
        let mut watch = JumpWatch::new(position(0.0, 0.0), &before, 0, false);
        let mut there = common::snapshot(position(0.0, meters / 240.0));
        there.is_airborne = true;
        watch.look(&there, &after, 10, true);
        let mut jump = KeylessJump::new(watch, &there.position, 10);
        // The wall: it goes no further, and drops down.
        let mut seen = None;
        for pass in 1..60 {
            there.is_airborne = pass < 50;
            seen = seen.or(jump.leapt(&there, 10 + pass * 16));
        }
        assert_eq!(seen, Some(leapt), "{meters} m");
    }
}
