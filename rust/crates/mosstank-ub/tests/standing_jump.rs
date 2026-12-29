//! The command jumps on a character with a real body: a standing one stays
//! on its spot through the charge and leaves as the client's own standing
//! jump does, whatever the client's frame rate; a moving one jumps on the
//! run; and a jump that never left the ground is not counted as done.

#[path = "../../mosstank-nav/tests/common/body.rs"]
mod body;
mod common;

use ac_nav::motor;
use ac_plugin_abi::navigation::{MoveDirection, MovePace, NavigationStatus};
use body::{Asked, BodyClient};
use common::Rig;
use glam::Vec2;
use mosstank_ub::commands::jumper::JumpRequest;

/// How long a client's passes take, seconds: many passes to a tick, about
/// one, and many ticks to a pass.
const PASSES: [f32; 8] = [0.004, 0.010, 0.015, 0.016, 0.033, 0.05, 0.1, 0.18];

/// One plugin tick: the rig's client answers for the body, and what the tick
/// asked for goes to the body.
fn tick(rig: &mut Rig, client: &mut BodyClient, seconds: f64) {
    ask(rig, client, |rig| {
        rig.tick(seconds);
    });
}

/// `/ub <line>`, and what it asks for at once goes to the body.
fn say(rig: &mut Rig, client: &mut BodyClient, line: &str) {
    ask(rig, client, |rig| rig.ub(line));
}

fn ask(rig: &mut Rig, client: &mut BodyClient, call: impl FnOnce(&mut Rig)) {
    let refuses = client.is_charging();
    rig.host.meta.navigation = client.snapshot();
    rig.host.move_report = client.report();
    rig.host.jump_status = if refuses {
        NavigationStatus::Rejected
    } else {
        NavigationStatus::Accepted
    };
    rig.host.moves.clear();
    rig.host.jumps.clear();
    rig.host.stopped_moves.clear();
    rig.host.faced_headings.clear();
    // The rig's own tick adds the same to it every time.
    rig.services.passed_ms = client.wall_ms;
    call(rig);
    for heading in rig.host.faced_headings.clone() {
        client.face(heading);
    }
    let refused = refuses && !rig.host.jumps.is_empty();
    client.carry_out(&Asked {
        stops: rig.host.stopped_moves.clone(),
        // Moves begun with a refused jump are stopped again in the same tick.
        moves: rig
            .host
            .moves
            .iter()
            .filter(|_| !refused)
            .map(|asked| (asked.0, asked.1))
            .collect(),
        jump: rig.host.jumps.first().copied().filter(|_| !refused),
    });
}

fn run(rig: &mut Rig, client: &mut BodyClient, pass: f32, seconds: f32) {
    for _ in 0..(seconds / pass).ceil() as usize {
        client.pass(pass, |client, seconds| tick(rig, client, seconds));
    }
}

/// Passes of `pass` seconds until `done`, and no more than twenty seconds of
/// them.
fn until(
    rig: &mut Rig,
    client: &mut BodyClient,
    pass: f32,
    what: &str,
    done: impl Fn(&BodyClient) -> bool,
) {
    for _ in 0..(20.0 / pass) as usize {
        if done(client) {
            return;
        }
        run(rig, client, pass, pass);
    }
    panic!("at {pass}: no {what} within twenty seconds");
}

/// `/ub <line>` said to a standing character, until it is long over.
fn jumped(line: &str, pass: f32) -> (BodyClient, Rig) {
    let mut client = BodyClient::new();
    let mut rig = Rig::new();
    rig.host.meta.navigation = client.snapshot();
    rig.ub(line);
    run(&mut rig, &mut client, pass, 5.0);
    (client, rig)
}

/// Whether the jumper told itself it jumped (Jumper.ThinkComplete).
fn thought_it_jumped(rig: &Rig) -> bool {
    rig.submitted()
        .iter()
        .any(|line| line.contains("Jumper Success"))
}

fn assert_near(actual: Vec2, expected: Vec2, what: &str) {
    assert!(
        actual.distance(expected) < 0.02,
        "{what}: {actual} instead of {expected}"
    );
}

#[test]
fn a_standing_jump_stands_until_it_leaves_and_flies_as_the_clients_own() {
    for pass in PASSES {
        for (verb, pace) in [
            ("jumpsw", motor::MovePace::Walk),
            ("jumpw", motor::MovePace::Run),
        ] {
            for (hold, power) in [
                (30, 0.03f32),
                (45, 0.045),
                (100, 0.1),
                (300, 0.3),
                (500, 0.5),
            ] {
                let what = format!("{verb} {hold} at {pass} s a pass");
                let mut own = BodyClient::new();
                own.jump_leaving_at(power, pace);
                for _ in 0..(5.0 / pass) as usize {
                    own.pass(pass, |_, _| {});
                }

                let (client, _) = jumped(&format!("{verb} {hold}"), pass);

                assert!(client.took_off.is_some(), "{what}: left the ground");
                assert!(client.ground_covered() < 0.01, "{what}: walked");
                assert!((client.height - own.height).abs() < 0.01, "{what}");
                assert_near(client.flight(), own.flight(), &what);
                assert_eq!(client.jumps_begun(), 1, "{what}");
            }
        }
    }
}

#[test]
fn every_direction_leaves_from_the_spot() {
    for pass in PASSES {
        for shift in ["", "s"] {
            for (keys, ahead, aside) in [
                ("w", 1.0, 0.0),
                ("x", -1.0, 0.0),
                ("z", 0.0, -1.0),
                ("c", 0.0, 1.0),
                ("wz", 1.0, -1.0),
                ("wc", 1.0, 1.0),
                ("zx", -1.0, -1.0),
                ("xc", -1.0, 1.0),
            ] {
                let line = format!("jump{shift}{keys} 300");
                let (client, _) = jumped(&line, pass);
                assert!(client.ground_covered() < 0.01, "{line} at {pass}");
                // Heading 0: north is ahead and east to the right.
                let flight = client.flight();
                for (went, asked) in [(flight.y, ahead), (flight.x, aside)] {
                    assert!(
                        if asked == 0.0 {
                            went.abs() < 0.01
                        } else {
                            went * asked > 1.0
                        },
                        "{line} at {pass}: {flight}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_jump_after_a_turn_waits_for_the_turn_to_land() {
    // Not slower: the turn is asked for again every tenth of a second, which
    // there is before the body has turned at all.
    for pass in PASSES.into_iter().filter(|pass| *pass < 0.1) {
        for heading in (3..360).step_by(21) {
            let line = format!("jumpsw {heading} 300");
            let (client, _) = jumped(&line, pass);
            assert!(client.took_off.is_some(), "{line} at {pass}");
            assert!(client.ground_covered() < 0.01, "{line} at {pass}: walked");
            let off = (client.heading() - heading as f32).abs();
            assert!(off < 0.05, "{line} at {pass}: {off} off");
        }
    }
}

#[test]
fn a_vt_jump_stands_through_its_charge_too() {
    for pass in [0.004, 0.016, 0.1] {
        let mut client = BodyClient::new();
        let mut rig = Rig::new();
        rig.host.meta.navigation = client.snapshot();
        rig.with_call(|call, commands| {
            commands.jump_mut().start(call, &JumpRequest::new(0.0, 450));
        });
        run(&mut rig, &mut client, pass, 5.0);
        assert!(client.ground_covered() < 0.01, "at {pass}: walked");
        assert!(client.flight().y > 5.0, "at {pass}");
        assert_eq!(client.jumps_begun(), 1, "at {pass}");
    }
}

#[test]
fn a_moving_character_jumps_on_the_run() {
    for pass in PASSES {
        // What a move and a jump asked for together do.
        let mut expected = BodyClient::new();
        let mut client = BodyClient::new();
        let mut rig = Rig::new();
        for body in [&mut expected, &mut client] {
            body.hold(MoveDirection::Forward, MovePace::Run);
            for _ in 0..20 {
                body.pass(pass, |_, _| {});
            }
            body.mark();
        }

        expected.hold(MoveDirection::Forward, MovePace::Run);
        assert!(expected.jump(0.3));
        for _ in 0..(5.0 / pass) as usize {
            expected.pass(pass, |_, _| {});
        }
        rig.host.meta.navigation = client.snapshot();
        rig.ub("jumpw 300");
        // Asked for before the next pass, as the other was.
        tick(&mut rig, &mut client, 0.015);
        run(&mut rig, &mut client, pass, 5.0);

        assert!(client.ground_covered() > 1.0, "ran through the charge");
        assert!((client.ground_covered() - expected.ground_covered()).abs() < 0.01);
        assert_near(client.flight(), expected.flight(), "the running jump");
    }
}

/// Refused as it is let go: the character stood through the charge, so the
/// jump can be tried again from the spot.
#[test]
fn a_jump_the_body_refuses_is_tried_again_and_then_reported() {
    let mut client = BodyClient::new();
    let mut rig = Rig::new();
    rig.ub("opt set Jumper.ThinkComplete true");
    rig.clear_messages();
    rig.host.meta.navigation = client.snapshot();
    rig.ub("jumpsw 300");
    for _ in 0..300 {
        client.pass(0.016, |client, seconds| {
            tick(&mut rig, client, seconds);
            client.overburden(client.body_charges());
        });
    }

    assert!(client.took_off.is_none());
    assert_eq!(client.jumps_begun(), 3);
    assert!(client.distance() < 0.5, "walked {}", client.distance());
    assert_eq!(
        rig.messages(),
        ["[UB] You have failed to jump too many times."]
    );
    assert!(!thought_it_jumped(&rig));
}

/// Refused from the start, the charge does not hold the character: it has
/// walked off, and the jump is not made from there.
#[test]
fn a_jump_that_walked_off_is_reported_and_not_tried_from_there() {
    let mut client = BodyClient::new();
    client.overburden(true);
    let mut rig = Rig::new();
    rig.ub("opt set Jumper.ThinkComplete true");
    rig.clear_messages();
    rig.host.meta.navigation = client.snapshot();
    rig.ub("jumpw 300");
    run(&mut rig, &mut client, 0.016, 5.0);

    assert!(client.took_off.is_none());
    assert!(client.distance() > 0.5);
    assert_eq!(client.jumps_begun(), 1);
    assert_eq!(
        rig.messages(),
        ["[UB] You have failed to jump too many times."]
    );
    assert!(!thought_it_jumped(&rig));
}

/// One long pass of the client carries the character up and down again
/// between two looks: it has jumped, and does not leap on from there.
#[test]
fn a_jump_hidden_in_a_long_pass_is_not_made_again() {
    let mut hidden = 0;
    for hitch in [0.6f32, 0.7, 0.8, 1.0] {
        for before in 1..14 {
            let what = format!("a pass of {hitch} s after {before}");
            let mut client = BodyClient::new();
            let mut rig = Rig::new();
            rig.ub("opt set Jumper.ThinkComplete true");
            rig.clear_messages();
            rig.host.meta.navigation = client.snapshot();
            rig.ub("jumpw 100");
            let mut seen = false;
            for pass in 0..200 {
                let seconds = if pass == before { hitch } else { 0.016 };
                client.pass(seconds, |client, seconds| {
                    seen |= client.is_airborne();
                    tick(&mut rig, client, seconds);
                });
            }
            hidden += i32::from(!seen);
            assert_eq!(client.jumps_begun(), 1, "{what}");
            assert!(client.distance() > 2.0, "{what}: leapt");
            assert!(thought_it_jumped(&rig), "{what}");
            assert!(rig.messages().is_empty(), "{what}: {:?}", rig.messages());
        }
    }
    assert!(hidden > 0, "no pass hid a jump");
}

/// The client's own clock for a charge stands still once the character has
/// been in the world for days, and the charge then never ends. Only the
/// client can end it; the command says that no jump came of it, and does not
/// walk the character meanwhile.
#[test]
fn a_charge_the_client_never_ends_is_reported_and_not_counted_as_a_jump() {
    let mut client = BodyClient::new();
    client.age(262_144.0);
    let mut rig = Rig::new();
    rig.ub("opt set Jumper.ThinkComplete true");
    rig.clear_messages();
    rig.host.meta.navigation = client.snapshot();
    rig.ub("jumpsw 300");
    run(&mut rig, &mut client, 0.010, 10.0);

    assert!(client.is_charging());
    assert!(client.took_off.is_none());
    assert!(client.ground_covered() < 0.01);
    assert_eq!(
        rig.messages(),
        ["[UB] Jump command was refused by the host."]
    );
    assert!(!thought_it_jumped(&rig));

    // The command itself is free again: the next one waits for the client as
    // long, and says so too.
    rig.clear_messages();
    rig.ub("jump 300");
    run(&mut rig, &mut client, 0.010, 4.0);
    assert_eq!(
        rig.messages(),
        ["[UB] Jump command was refused by the host."]
    );
}

/// A tap is too weak to lift the character: over once the client let it go.
#[test]
fn a_tap_is_over_without_leaving_the_ground() {
    let (client, rig) = jumped("jump", 0.016);
    assert!(client.took_off.is_none());
    assert_eq!(client.jumps_begun(), 1);
    assert!(rig.messages().is_empty(), "{:?}", rig.messages());
}

/// The client's own running standing jump at 300 ms.
fn own_jump(pass: f32) -> BodyClient {
    let mut own = BodyClient::new();
    own.jump_leaving_at(0.3, motor::MovePace::Run);
    for _ in 0..(5.0 / pass) as usize {
        own.pass(pass, |_, _| {});
    }
    own
}

/// Autorun cannot be told from coming to a stop, so its jump is a standing
/// one: it ends the run and leaves from there, as far as any other.
#[test]
fn a_jump_on_autorun_is_a_standing_one() {
    for pass in [0.010, 0.016, 0.033] {
        let mut client = BodyClient::new();
        let mut rig = Rig::new();
        client.auto_run = true;
        run(&mut rig, &mut client, pass, 1.0);
        assert!(client.distance() > 5.0, "at {pass}: runs");
        assert!(!client.snapshot().is_moving, "the client does not say so");
        rig.ub("jumpw 300");
        until(
            &mut rig,
            &mut client,
            pass,
            "charge",
            BodyClient::is_charging,
        );
        client.mark();
        run(&mut rig, &mut client, pass, 5.0);
        assert!(client.ground_covered() < 0.01, "at {pass}");
        assert_near(client.flight(), own_jump(pass).flight(), "autorun");
    }
}

#[test]
fn a_jump_right_after_a_landing_stands_too() {
    for pass in PASSES {
        let mut client = BodyClient::new();
        let mut rig = Rig::new();
        rig.host.meta.navigation = client.snapshot();
        rig.ub("jumpw 300");
        until(&mut rig, &mut client, pass, "landing", |client| {
            client.landed.is_some()
        });
        rig.ub("jumpw 300");
        until(&mut rig, &mut client, pass, "second jump", |client| {
            client.jumps_begun() == 2
        });
        client.mark();
        run(&mut rig, &mut client, pass, 5.0);
        // The last of the slide; the charge walked through is over 2 m.
        let ground = client.ground_covered();
        assert!(ground < 0.5, "at {pass}: {ground}");
        assert!(client.flight().y > 10.0, "at {pass}");
        assert_eq!(client.jumps_begun(), 2, "at {pass}");
    }
}

/// On keys the plugin holds the jump is on the run, its keys down with it.
#[test]
fn a_jump_on_held_keys_is_a_running_one() {
    let mut rig = Rig::new().at_heading(0.0);
    rig.host.meta.navigation.is_moving = true;
    rig.host.meta.moves_on_held_keys = true;
    rig.ub("jumpw 300");
    rig.tick(0.015);
    assert_eq!(rig.host.jumps, [0.3]);
    assert_eq!(rig.host.moves.len(), 1);
}

/// Off a ledge a jump can come down right below where it was asked for.
#[test]
fn an_unseen_jump_that_came_down_lower_is_not_made_again() {
    for (drop_meters, jumps) in [(0.0, 2), (3.0, 1)] {
        let mut rig = Rig::new().at_heading(0.0);
        rig.ub("jumpw 100");
        rig.tick(0.015);
        rig.tick(0.015);
        // One long pass, and the character is down again.
        rig.services.passed_ms += 1_500;
        rig.host.meta.navigation.position.north_south += 0.3 / 240.0;
        rig.host.meta.navigation.position.elevation -= drop_meters / 240.0;
        rig.host.move_report.jump_sequence = 1;
        for _ in 0..40 {
            rig.tick(0.015);
        }
        assert_eq!(rig.host.jumps.len(), jumps, "{drop_meters} m lower");
    }
}

/// The macro's own jump lets go of the plugin's movement keys to turn on its
/// own, so it stands even then: its key goes down a pass after the jump.
#[test]
fn a_vt_jump_on_held_keys_is_a_standing_one() {
    let mut rig = Rig::new().at_heading(0.0);
    rig.host.meta.navigation.is_moving = true;
    rig.host.meta.moves_on_held_keys = true;
    rig.with_call(|call, commands| commands.jump_mut().start(call, &JumpRequest::new(0.0, 300)));
    rig.tick(0.015);
    assert_eq!(rig.host.jumps, [0.3]);
    assert!(rig.host.moves.is_empty());
    rig.tick(0.015);
    assert_eq!(rig.host.moves.len(), 1);
}

/// `/ub face` puts a jump under way aside, and its keys with it.
#[test]
fn a_face_in_a_jump_lets_go_of_its_keys() {
    // In the charge with the key down, and in the air.
    for after in [0.1f32, 0.5] {
        let mut client = BodyClient::new();
        let mut rig = Rig::new();
        rig.host.meta.navigation = client.snapshot();
        rig.ub("jumpw 300");
        run(&mut rig, &mut client, 0.016, after);
        say(&mut rig, &mut client, "face 0");
        run(&mut rig, &mut client, 0.016, 10.0);
        let went = client.distance();
        assert!(went < 16.0, "face after {after} s: ran on for {went:.1} m");
    }
}

/// One long pass hides a whole jump straight up, which comes down where it
/// left: it has jumped, and is not made again.
#[test]
fn a_straight_jump_hidden_in_a_long_pass_is_not_made_again() {
    let mut hidden = 0;
    let mut twice = Vec::new();
    for (line, last) in [("jump 100", 14), ("jump 200", 20), ("jump 300", 26)] {
        for hitch in [0.6f32, 0.7, 0.8, 0.9, 1.0, 1.05, 1.1, 1.15, 1.2] {
            for before in 1..last {
                let mut client = BodyClient::new();
                let mut rig = Rig::new();
                rig.host.meta.navigation = client.snapshot();
                rig.ub(line);
                let mut seen = false;
                for pass in 0..250 {
                    let seconds = if pass == before { hitch } else { 0.016 };
                    client.pass(seconds, |client, seconds| {
                        seen |= client.is_airborne();
                        tick(&mut rig, client, seconds);
                    });
                }
                hidden += i32::from(!seen);
                if client.jumps_begun() != 1 {
                    twice.push(format!("{line}, a pass of {hitch} s after {before}"));
                }
            }
        }
    }
    assert!(twice.is_empty(), "made twice: {twice:?}");
    assert!(hidden > 0, "no pass hid a jump");
}

/// The client still charges a jump somebody else asked for: the command waits
/// for it to be over, and its flight is not the command's.
#[test]
fn a_jump_asked_for_in_another_jumps_charge_waits_for_it() {
    for (line, leap) in [("jumpw 300", true), ("jump 300", false)] {
        let mut client = BodyClient::new();
        let mut rig = Rig::new();
        rig.ub("opt set Jumper.ThinkComplete true");
        rig.clear_messages();
        assert!(client.jump(0.6));
        run(&mut rig, &mut client, 0.016, 0.1);
        rig.ub(line);
        run(&mut rig, &mut client, 0.016, 8.0);
        assert!(rig.messages().is_empty(), "{line}: {:?}", rig.messages());
        assert_eq!(client.jumps_begun(), 2, "{line}");
        assert_eq!(client.distance() > 10.0, leap, "{line}");
        assert!(thought_it_jumped(&rig), "{line}");
    }
}
