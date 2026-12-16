//! The control service, `acdream.mosstank/control`: what another plugin or
//! an AI agent asks of the macro, and the bounded hunt, whose settings end
//! with it. Not a port: neither the C# plugin nor the reference has it.

mod common;

use ac_plugin_abi::callback::{Callback, CallbackAnswer};
use ac_plugin_abi::combat::CombatMode;
use ac_plugin_abi::services::ServiceRequest;
use ac_plugin_abi::{Event, calls};
use common::automation::{FakeAutomation, combat_target, equipment_item};
use common::{FrameLootSurface, World};
use mosstank::MossTank;
use mosstank_formats::utl::{self, LootAction, LootRule};
use mosstank_settings::options;
use openac_plugin::Plugin;
use openac_plugin::testing::FakeHost;
use openac_plugin_compat::json::{self, JsonValue};

const DRUDGE: u32 = 30;
const MOSSWART: u32 = 31;

/// What a service's answer may come to (`ac_plugin_abi::services`).
const MAX_ANSWER: usize = ac_plugin_abi::services::MAX_PAYLOAD;

/// Sends a request as the client does for an agent: the answer.
fn ask(world: &mut World, plugin: &mut MossTank, request: &str) -> JsonValue {
    let handle = *world.fake.services.keys().next().expect("a service");
    let callback = Callback::ServiceRequest(ServiceRequest {
        handle,
        caller_id: "openac.agent".to_owned(),
        payload: request.as_bytes().to_vec(),
    });
    match world.with_host(|host| plugin.callback(host, callback)) {
        CallbackAnswer::Service(Ok(reply)) => {
            assert!(reply.len() < MAX_ANSWER, "{} bytes", reply.len());
            json::parse(std::str::from_utf8(&reply).unwrap()).unwrap()
        }
        other => panic!("{request}: {other:?}"),
    }
}

/// [`ask`], for a request that must be taken.
fn done(world: &mut World, plugin: &mut MossTank, request: &str) -> JsonValue {
    let answer = ask(world, plugin, request);
    assert_eq!(at(&answer, "ok"), &JsonValue::Bool(true), "{request}");
    answer
}

/// [`ask`], for a request that must be refused: why.
fn refused(world: &mut World, plugin: &mut MossTank, request: &str) -> String {
    let answer = ask(world, plugin, request);
    assert_eq!(at(&answer, "ok"), &JsonValue::Bool(false), "{request}");
    word(&answer, "notice")
}

fn status(world: &mut World, plugin: &mut MossTank) -> JsonValue {
    done(world, plugin, r#"{"op":"status"}"#)
}

/// The member at `path` (`hunt.state`).
fn at<'a>(value: &'a JsonValue, path: &str) -> &'a JsonValue {
    path.split('.').fold(value, |value, name| {
        value
            .get(name)
            .unwrap_or_else(|| panic!("no {path} in {value:?}"))
    })
}

fn word(value: &JsonValue, path: &str) -> String {
    at(value, path)
        .as_str()
        .unwrap_or_else(|| panic!("{path} is no text in {value:?}"))
        .to_owned()
}

/// `seconds` of frames, a tenth of a second each.
fn run(world: &mut World, plugin: &mut MossTank, seconds: u32) {
    for _ in 0..seconds * 10 {
        world.fake.clock.monotonic_ms += 100;
        world.frame(plugin, 0.1);
    }
}

/// `count` of the client's own ticks.
fn ticks(world: &mut World, plugin: &mut MossTank, count: usize) {
    for _ in 0..count {
        world.fake.clock.monotonic_ms += 33;
        world.tick(plugin);
    }
}

fn runs(plugin: &MossTank) -> bool {
    plugin.tank().unwrap().macro_running()
}

/// The monsters swung at, in order.
fn swings(world: &mut World) -> Vec<u32> {
    let log = &world.automation().call_log;
    log.iter()
        .filter_map(|line| line.strip_prefix("Attack:"))
        .map(|id| u32::from_str_radix(id, 16).unwrap())
        .collect()
}

/// A fighter with an axe, the attack distance at the shipped 5 m, and these
/// monsters about: id, name, metres.
fn fighter(monsters: &[(u32, &str, f32)]) -> (World, MossTank) {
    let mut automation = FakeAutomation::combat_capable();
    automation.name = "Fighter".to_owned();
    automation.health = (100, 100);
    automation.stamina = (100, 100);
    automation.mana = (100, 100);
    automation.item_entries = vec![common::item(20, "Battle Axe", 1)];
    automation.equipment = vec![equipment_item(20, "Battle Axe", 1)];
    automation.hostile_targets = monsters
        .iter()
        .map(|(id, name, distance)| combat_target(*id, name, 700, *distance))
        .collect();
    automation.combat.mode = CombatMode::Melee;
    let mut world = World::with_automation(automation);
    let mut plugin = world.enable();
    world.select_object(20);
    world.act(&mut plugin, "AddSelectedItem");
    world.act_int(&mut plugin, "CycleMonsterWeaponAt", 0);
    run(&mut world, &mut plugin, 2);
    (world, plugin)
}

/// A drudge past the profile's attack distance and inside the hunts'.
fn far_drudge() -> (World, MossTank) {
    fighter(&[(DRUDGE, "Drudge Slinker", 20.0)])
}

/// Every file of both folders.
fn files(world: &World) -> Vec<(String, String)> {
    let mut all = Vec::new();
    for storage in [&world.profiles, &world.plugin_data] {
        for key in storage.keys() {
            all.push((key.to_owned(), storage.get(key).unwrap().to_owned()));
        }
    }
    all.sort();
    all
}

/// Whatever the hunt laid over the settings is gone: the macro, run on the
/// player's own, leaves the far drudge alone.
fn assert_own_settings(world: &mut World, plugin: &mut MossTank) {
    if !runs(plugin) {
        world.vt(plugin, "start");
    }
    assert!(runs(plugin));
    run(world, plugin, 1);
    let before = swings(world).len();
    run(world, plugin, 5);
    assert_eq!(swings(world).len(), before, "the hunt's distance is left");
    let distance = done(
        world,
        plugin,
        r#"{"op":"option.get","name":"attackdistance"}"#,
    );
    let meters = at(&distance, "value").as_f64().unwrap() * 240.0;
    assert!((meters - 5.0).abs() < 1e-6, "{meters}");
}

const HUNT: &str =
    r#"{"op":"hunt","names":["drudge"],"distance":30,"kills":2,"seconds":600,"guard":0}"#;

/// The far drudge hunted until it is swung at.
fn hunting() -> (World, MossTank) {
    let (mut world, mut plugin) = far_drudge();
    let answer = done(&mut world, &mut plugin, HUNT);
    assert_eq!(word(&answer, "notice"), "on the next tick");
    run(&mut world, &mut plugin, 5);
    assert!(swings(&mut world).contains(&DRUDGE), "the hunt never swung");
    let status = status(&mut world, &mut plugin);
    assert_eq!(word(&status, "hunt.state"), "running");
    (world, plugin)
}

// ---- The service -----------------------------------------------------------

#[test]
fn the_service_is_offered_from_enable_to_disable_and_answers_any_caller() {
    let mut host = FakeHost::new("acdream.mosstank");
    let mut plugin = MossTank::default();
    host.enable(&mut plugin).unwrap();
    let offered: Vec<&str> = host.services.values().map(|s| s.name.as_str()).collect();
    assert_eq!(offered, ["control"]);

    for caller in ["openac.agent", "example.other"] {
        let reply = host
            .request_service(&mut plugin, "control", caller, br#"{"op":"status"}"#)
            .unwrap();
        let reply = json::parse(std::str::from_utf8(&reply).unwrap()).unwrap();
        assert_eq!(at(&reply, "ok"), &JsonValue::Bool(true));
        assert_eq!(word(&reply, "activity_kind"), "offline");
    }

    host.disable(&mut plugin);
    assert!(host.services.is_empty());
}

#[test]
fn help_tells_every_op_and_its_example_is_a_request() {
    let (mut world, mut plugin) = far_drudge();
    let help = done(&mut world, &mut plugin, r#"{"op":"help"}"#);
    let ops: Vec<String> = at(&help, "ops")
        .as_array()
        .unwrap()
        .iter()
        .map(|op| {
            assert!(!word(op, "does").is_empty());
            assert!(at(op, "members").as_object().is_some());
            word(op, "op")
        })
        .collect();
    assert_eq!(
        ops,
        [
            "help",
            "status",
            "start",
            "stop",
            "hunt",
            "hunt.stop",
            "items",
            "items.add",
            "items.remove",
            "buff",
            "buff.cancel",
            "option.get",
            "option.set",
            "options",
            "profiles",
            "profile.load"
        ]
    );
    let example =
        json::newtonsoft::to_string(at(&help, "example"), &json::newtonsoft::Options::COMPACT);
    done(&mut world, &mut plugin, &example);
}

#[test]
fn what_is_not_a_request_is_refused_by_name() {
    let (mut world, mut plugin) = far_drudge();
    for (request, says) in [
        ("nonsense", "not valid JSON"),
        ("[]", "JSON object"),
        ("{}", "needs op"),
        (r#"{"op":5}"#, "op is text"),
        (r#"{"op":"dance"}"#, "unknown op \"dance\""),
        (r#"{"op":"start","now":true}"#, "unknown member \"now\""),
        (
            r#"{"op":"hunt","kills":1,"range":9}"#,
            "unknown member \"range\"; hunt takes names, distance, kills, seconds, loot, defend, guard",
        ),
        (
            r#"{"op":"hunt","kills":1,"kills":2}"#,
            "\"kills\" is given twice",
        ),
        (r#"{"op":"hunt"}"#, "give kills, seconds or both"),
        (r#"{"op":"hunt","kills":0}"#, "whole number from 1"),
        (r#"{"op":"hunt","kills":1.5}"#, "whole number from 1"),
        (r#"{"op":"hunt","seconds":0}"#, "seconds from 1 to 86400"),
        (
            r#"{"op":"hunt","kills":1,"distance":500}"#,
            "metres from 1 to 100",
        ),
        (
            r#"{"op":"hunt","kills":1,"names":"drudge"}"#,
            "names is a list",
        ),
        (
            r#"{"op":"hunt","kills":1,"names":[" "]}"#,
            "none of them blank",
        ),
        (
            r#"{"op":"hunt","kills":1,"loot":"yes"}"#,
            "loot is true or false",
        ),
        (r#"{"op":"option.get"}"#, "option.get needs name"),
        (r#"{"op":"option.set","name":"EnableNav"}"#, "needs value"),
        (
            r#"{"op":"option.set","name":"EnableNav","value":[1]}"#,
            "value is true or false",
        ),
        (r#"{"op":"profiles"}"#, "profiles needs kind"),
        (
            r#"{"op":"profiles","kind":"macros"}"#,
            "unknown kind \"macros\"",
        ),
    ] {
        let why = refused(&mut world, &mut plugin, request);
        assert!(why.contains(says), "{request}: {why}");
    }
    run(&mut world, &mut plugin, 1);
    assert!(!runs(&plugin), "a refused request changed something");
}

#[test]
fn nothing_runs_a_chat_line_a_command_or_an_expression() {
    let (mut world, mut plugin) = far_drudge();
    // What the plugin asks of itself at a login.
    let submitted = world.fake.submitted.clone();
    for op in [
        "chat", "say", "tell", "command", "vt", "ub", "mexec", "eval", "exec", "echo",
    ] {
        let request = format!(r#"{{"op":"{op}","text":"/vt start"}}"#);
        let why = refused(&mut world, &mut plugin, &request);
        assert!(why.starts_with("unknown op"), "{why}");
    }
    let kept = done(
        &mut world,
        &mut plugin,
        r#"{"op":"option.set","name":"RechargeHandlerSet","value":"/vt start"}"#,
    );
    assert_eq!(word(&kept, "value"), "/vt start", "kept as text, not run");
    run(&mut world, &mut plugin, 1);
    assert!(!runs(&plugin));
    assert_eq!(world.fake.submitted, submitted);
    assert!(world.fake.told.is_empty());
}

// ---- Start, stop and status --------------------------------------------------

#[test]
fn start_and_stop_run_on_the_next_tick_and_status_tells() {
    let (mut world, mut plugin) = fighter(&[]);
    let before = status(&mut world, &mut plugin);
    assert_eq!(at(&before, "running"), &JsonValue::Bool(false));
    assert_eq!(word(&before, "activity_kind"), "stopped");
    assert_eq!(at(&before, "hunt"), &JsonValue::Null);

    let answer = done(&mut world, &mut plugin, r#"{"op":"start"}"#);
    assert_eq!(word(&answer, "notice"), "on the next tick");
    assert!(!runs(&plugin), "a callback does not start the macro itself");
    assert_eq!(
        at(&status(&mut world, &mut plugin), "pending").as_i64(),
        Some(1)
    );
    run(&mut world, &mut plugin, 2);
    assert!(runs(&plugin));
    let running = status(&mut world, &mut plugin);
    assert_eq!(at(&running, "running"), &JsonValue::Bool(true));
    assert_eq!(at(&running, "pending").as_i64(), Some(0));
    assert_eq!(at(&running, "switches.combat"), &JsonValue::Bool(true));
    assert_eq!(at(&running, "switches.looting"), &JsonValue::Bool(false));
    assert_eq!(word(&running, "profiles.settings"), "By char");
    assert_eq!(word(&running, "meta_state"), "Default");

    let again = done(&mut world, &mut plugin, r#"{"op":"start"}"#);
    assert_eq!(word(&again, "notice"), "the macro already runs");

    done(&mut world, &mut plugin, r#"{"op":"stop"}"#);
    run(&mut world, &mut plugin, 1);
    assert!(!runs(&plugin));
}

#[test]
fn a_start_that_fails_on_its_tick_is_told_by_status() {
    let (mut world, mut plugin) = fighter(&[]);
    done(&mut world, &mut plugin, r#"{"op":"start"}"#);
    // The character leaves before the tick.
    world.automation().is_available = false;
    run(&mut world, &mut plugin, 1);
    assert!(!runs(&plugin));
    let status = status(&mut world, &mut plugin);
    assert_eq!(word(&status, "last_error.op"), "start");
    assert_eq!(word(&status, "last_error.text"), "Not in world");
    let why = refused(&mut world, &mut plugin, r#"{"op":"start"}"#);
    assert_eq!(why, "no character is in the world");
}

#[test]
fn status_names_the_target_and_why_the_macro_is_idle() {
    let (mut world, mut plugin) = fighter(&[(DRUDGE, "Drudge Slinker", 2.0)]);
    done(&mut world, &mut plugin, r#"{"op":"start"}"#);
    run(&mut world, &mut plugin, 5);
    let fighting = status(&mut world, &mut plugin);
    assert_eq!(word(&fighting, "activity_kind"), "fighting");
    assert_eq!(at(&fighting, "target.id").as_i64(), Some(i64::from(DRUDGE)));
    assert_eq!(word(&fighting, "target.name"), "Drudge Slinker");

    world.automation().hostile_targets[0].distance = 20.0;
    run(&mut world, &mut plugin, 5);
    let idle = status(&mut world, &mut plugin);
    assert_eq!(word(&idle, "activity_kind"), "idle");
    assert_eq!(at(&idle, "target"), &JsonValue::Null);
    let why = word(&idle, "activity");
    assert!(
        why.contains("no creature within 5.0 m (the nearest is Drudge Slinker at 20.0 m)"),
        "{why}"
    );

    done(
        &mut world,
        &mut plugin,
        r#"{"op":"option.set","name":"EnableCombat","value":false}"#,
    );
    run(&mut world, &mut plugin, 2);
    let why = word(&status(&mut world, &mut plugin), "activity");
    assert!(why.contains("combat is off"), "{why}");
}

// ---- The hunt ----------------------------------------------------------------

#[test]
fn a_hunt_ends_on_its_kills_and_leaves_the_profile_as_it_was() {
    let (mut world, mut plugin) = far_drudge();
    let before = files(&world);
    done(&mut world, &mut plugin, HUNT);
    // Not yet begun, but already the caller's own.
    let queued = status(&mut world, &mut plugin);
    assert_eq!(word(&queued, "hunt.state"), "running");
    run(&mut world, &mut plugin, 5);
    assert!(runs(&plugin));
    assert!(swings(&mut world).contains(&DRUDGE));

    world.post_chat(&mut plugin, "You killed Drudge Slinker!");
    // Not one of the hunted: a kill of the character's, not the hunt's.
    world.post_chat(&mut plugin, "You killed Mosswart Gibberer!");
    run(&mut world, &mut plugin, 1);
    let one = status(&mut world, &mut plugin);
    assert_eq!(word(&one, "hunt.state"), "running");
    assert_eq!(at(&one, "hunt.kills").as_i64(), Some(1));
    assert_eq!(at(&one, "kills").as_i64(), Some(2));

    world.post_chat(&mut plugin, "You killed Drudge Slinker!");
    run(&mut world, &mut plugin, 1);
    let over = status(&mut world, &mut plugin);
    assert_eq!(word(&over, "hunt.state"), "done");
    assert_eq!(word(&over, "hunt.reason"), "killed 2");
    assert_eq!(at(&over, "hunt.goal.distance").as_i64(), Some(30));
    assert!(!runs(&plugin), "the hunt started the macro, so it stops it");
    assert_eq!(files(&world), before);
    assert_own_settings(&mut world, &mut plugin);
}

#[test]
fn a_hunt_ends_when_its_time_is_up() {
    let (mut world, mut plugin) = far_drudge();
    let before = files(&world);
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"hunt","distance":30,"seconds":4,"guard":0}"#,
    );
    run(&mut world, &mut plugin, 3);
    assert!(runs(&plugin));
    run(&mut world, &mut plugin, 2);
    let over = status(&mut world, &mut plugin);
    assert_eq!(word(&over, "hunt.state"), "done");
    assert_eq!(word(&over, "hunt.reason"), "the time is up");
    assert_eq!(at(&over, "hunt.seconds").as_i64(), Some(4));
    assert!(!runs(&plugin));
    assert_eq!(files(&world), before);
    assert_own_settings(&mut world, &mut plugin);
}

#[test]
fn every_stop_ends_the_hunt_and_its_settings() {
    for (stop, reason) in [
        (r#"{"op":"hunt.stop"}"#, "hunt.stop"),
        (r#"{"op":"stop"}"#, "the macro was stopped"),
        ("/vt stop", "the macro was stopped"),
    ] {
        let (mut world, mut plugin) = hunting();
        match stop.strip_prefix("/vt ") {
            Some(line) => world.vt(&mut plugin, line),
            None => drop(done(&mut world, &mut plugin, stop)),
        }
        run(&mut world, &mut plugin, 1);
        let over = status(&mut world, &mut plugin);
        assert_eq!(word(&over, "hunt.state"), "stopped", "{stop}");
        assert_eq!(word(&over, "hunt.reason"), reason, "{stop}");
        assert!(!runs(&plugin), "{stop}");
        assert_own_settings(&mut world, &mut plugin);
    }
}

#[test]
fn a_death_ends_the_hunt_and_the_players_switches_stay() {
    let (mut world, mut plugin) = hunting();
    let before = files(&world);
    world.automation().health.0 = 0;
    run(&mut world, &mut plugin, 1);
    let died = status(&mut world, &mut plugin);
    assert_eq!(word(&died, "hunt.state"), "died");
    assert!(!runs(&plugin));
    // The death setting turns the four switches off to stop a macro; the
    // hunt stopped its own, so the player's profile stays as it was.
    assert_eq!(at(&died, "switches.combat"), &JsonValue::Bool(true));
    assert_eq!(at(&died, "switches.buffing"), &JsonValue::Bool(true));
    assert_eq!(files(&world), before);
}

#[test]
fn a_death_with_the_players_own_macro_running_is_handled_as_ever() {
    let (mut world, mut plugin) = far_drudge();
    world.vt(&mut plugin, "start");
    done(&mut world, &mut plugin, HUNT);
    run(&mut world, &mut plugin, 2);
    world.automation().health.0 = 0;
    run(&mut world, &mut plugin, 1);
    let died = status(&mut world, &mut plugin);
    assert_eq!(word(&died, "hunt.state"), "died");
    assert!(runs(&plugin));
    assert_eq!(at(&died, "switches.combat"), &JsonValue::Bool(false));
    world.vt(&mut plugin, "deathrestore");
    assert_eq!(world.option_text(&mut plugin, "EnableCombat"), "True");
    assert_eq!(world.option_text(&mut plugin, "EnableLooting"), "False");
}

#[test]
fn leaving_the_world_ends_the_hunt() {
    // The client says the character logs off, or it is simply gone.
    for announced in [true, false] {
        let (mut world, mut plugin) = hunting();
        if announced {
            world.send(&mut plugin, Event::Logoff);
            assert!(!runs(&plugin));
        }
        world.automation().is_available = false;
        run(&mut world, &mut plugin, 1);
        let over = status(&mut world, &mut plugin);
        assert_eq!(word(&over, "hunt.state"), "stopped");
        assert_eq!(word(&over, "hunt.reason"), "the character left the world");
        world.automation().is_available = true;
        run(&mut world, &mut plugin, 1);
        assert!(!runs(&plugin));
        assert_own_settings(&mut world, &mut plugin);
    }
}

#[test]
fn a_plugin_stopped_during_a_hunt_saves_the_players_own_settings() {
    // The same calls with the hunt and without it write the same files.
    let written = |hunt: bool| {
        let (mut world, mut plugin) = far_drudge();
        if hunt {
            done(
                &mut world,
                &mut plugin,
                r#"{"op":"hunt","names":["drudge"],"distance":30,"kills":5,"loot":true}"#,
            );
        } else {
            done(&mut world, &mut plugin, r#"{"op":"start"}"#);
        }
        run(&mut world, &mut plugin, 2);
        assert!(runs(&plugin));
        // A save of the whole profile while the hunt runs, and one by the
        // plugin's end.
        world.vt(&mut plugin, "setattackbar 0.7");
        run(&mut world, &mut plugin, 3);
        let during = files(&world);
        done(
            &mut world,
            &mut plugin,
            r#"{"op":"option.set","name":"MinimumRingTargets","value":7}"#,
        );
        world.disable(&mut plugin);
        (during, files(&world))
    };
    let (during, after) = written(true);
    assert_ne!(during, after, "the last change was saved");
    assert_eq!((during, after), written(false));
}

#[test]
fn only_the_creatures_named_are_attacked_while_the_hunt_lasts() {
    let (mut world, mut plugin) = fighter(&[
        (DRUDGE, "Drudge Slinker", 4.0),
        (MOSSWART, "Mosswart Gibberer", 2.0),
    ]);
    world.vt(&mut plugin, "start");
    run(&mut world, &mut plugin, 5);
    assert!(swings(&mut world).contains(&MOSSWART), "the nearer one");

    done(
        &mut world,
        &mut plugin,
        r#"{"op":"hunt","names":["SLINK"],"seconds":60,"defend":0}"#,
    );
    run(&mut world, &mut plugin, 2);
    world.automation().call_log.clear();
    run(&mut world, &mut plugin, 5);
    let hunted = swings(&mut world);
    assert!(!hunted.is_empty());
    assert!(hunted.iter().all(|id| *id == DRUDGE), "{hunted:?}");

    // With none of them left, the other is still left alone, and said so.
    world.automation().hostile_targets.remove(0);
    run(&mut world, &mut plugin, 2);
    world.automation().call_log.clear();
    run(&mut world, &mut plugin, 5);
    assert!(swings(&mut world).is_empty());
    let why = word(&status(&mut world, &mut plugin), "activity");
    assert!(why.contains("no creature named like SLINK"), "{why}");

    // The macro ran before the hunt, so it goes on after it, as before.
    done(&mut world, &mut plugin, r#"{"op":"hunt.stop"}"#);
    run(&mut world, &mut plugin, 5);
    assert!(runs(&plugin));
    assert!(swings(&mut world).contains(&MOSSWART));
}

#[test]
fn a_hunt_fights_with_combat_switched_off_in_the_profile() {
    let (mut world, mut plugin) = fighter(&[(DRUDGE, "Drudge Slinker", 2.0)]);
    world.vt(&mut plugin, "opt set EnableCombat false");
    world.vt(&mut plugin, "start");
    run(&mut world, &mut plugin, 4);
    assert!(swings(&mut world).is_empty());

    done(&mut world, &mut plugin, r#"{"op":"hunt","seconds":60}"#);
    run(&mut world, &mut plugin, 4);
    assert!(!swings(&mut world).is_empty());
    assert_eq!(world.option_text(&mut plugin, "EnableCombat"), "False");

    done(&mut world, &mut plugin, r#"{"op":"hunt.stop"}"#);
    run(&mut world, &mut plugin, 1);
    let before = swings(&mut world).len();
    run(&mut world, &mut plugin, 4);
    assert_eq!(swings(&mut world).len(), before);
}

#[test]
fn an_option_set_during_a_hunt_is_saved_and_applies_after_it() {
    let (mut world, mut plugin) = hunting();
    let answer = done(
        &mut world,
        &mut plugin,
        r#"{"op":"option.set","name":"AttackDistance","value":0.0125}"#,
    );
    assert!(word(&answer, "notice").contains("until it ends"));
    run(&mut world, &mut plugin, 1);
    let before = swings(&mut world).len();
    run(&mut world, &mut plugin, 4);
    assert!(swings(&mut world).len() > before, "still the hunt's 30 m");
    done(&mut world, &mut plugin, r#"{"op":"hunt.stop"}"#);
    run(&mut world, &mut plugin, 1);
    assert_eq!(world.option_text(&mut plugin, "AttackDistance"), "0.0125");
}

#[test]
fn a_second_hunt_takes_the_place_of_the_first() {
    let (mut world, mut plugin) = hunting();
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"hunt","names":["olthoi"],"kills":1}"#,
    );
    run(&mut world, &mut plugin, 2);
    let second = status(&mut world, &mut plugin);
    assert_eq!(word(&second, "hunt.state"), "running");
    assert_eq!(at(&second, "hunt.goal.distance"), &JsonValue::Null);
    done(&mut world, &mut plugin, r#"{"op":"hunt.stop"}"#);
    run(&mut world, &mut plugin, 1);
    assert!(!runs(&plugin), "the first started the macro");
    assert_own_settings(&mut world, &mut plugin);
}

#[test]
fn a_distance_inside_the_profiles_minimum_is_refused() {
    let (mut world, mut plugin) = far_drudge();
    world.vt(&mut plugin, "opt set AttackMinimumDistance 0.05");
    // Asked for after an option that makes room for it, it is worked out
    // once the steps before it have run.
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"hunt","kills":1,"distance":10}"#,
    );
    run(&mut world, &mut plugin, 1);
    let told = status(&mut world, &mut plugin);
    assert_eq!(word(&told, "last_error.op"), "hunt");
    assert!(word(&told, "last_error.text").contains("AttackMinimumDistance"));
    assert_eq!(word(&told, "hunt.state"), "stopped");
    assert!(!runs(&plugin));

    done(
        &mut world,
        &mut plugin,
        r#"{"op":"hunt","kills":1,"distance":10}"#,
    );
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"option.set","name":"AttackMinimumDistance","value":0}"#,
    );
    run(&mut world, &mut plugin, 1);
    assert!(runs(&plugin));

    // One that cannot be leaves the one under way alone.
    world.vt(&mut plugin, "opt set AttackMinimumDistance 0.05");
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"hunt","kills":9,"distance":10}"#,
    );
    run(&mut world, &mut plugin, 1);
    let told = status(&mut world, &mut plugin);
    assert_eq!(word(&told, "last_error.op"), "hunt");
    assert_eq!(at(&told, "hunt.goal.kills").as_i64(), Some(1));
    assert_eq!(word(&told, "hunt.state"), "running");
}

/// A loot profile that keeps everything.
fn keep_all() -> String {
    let mut rule = LootRule::named("All", "*");
    rule.action = LootAction::Keep;
    utl::serialize_rules(&[rule])
}

#[test]
fn a_hunt_loots_as_asked_and_waits_for_the_last_kills_corpse() {
    let (mut world, mut plugin) = far_drudge();
    world
        .profiles
        .insert("mosstank/loot/Everything.utl", &keep_all());
    world.loot = Some(FrameLootSurface::default());
    world.vt(&mut plugin, "loot load Everything");
    run(&mut world, &mut plugin, 1);
    let before = files(&world);

    let answer = done(
        &mut world,
        &mut plugin,
        r#"{"op":"hunt","distance":30,"kills":1,"loot":true,"guard":0}"#,
    );
    assert_eq!(answer.get("warnings"), None, "they are in status.hunt");
    run(&mut world, &mut plugin, 1);
    let warnings = format!(
        "{:?}",
        at(&status(&mut world, &mut plugin), "hunt.warnings")
    );
    assert!(warnings.contains("only within reach"), "{warnings}");
    run(&mut world, &mut plugin, 3);
    world.post_chat(&mut plugin, "You killed Drudge Slinker!");
    run(&mut world, &mut plugin, 1);
    // The corpse appears a moment after the kill.
    world.loot().corpses = vec![ac_plugin_abi::items::LootContainer {
        object_id: FrameLootSurface::CORPSE_ID,
        weenie_class_id: 1,
        name: "Corpse of Drudge Slinker".to_owned(),
        distance: 2.0,
        is_identified: true,
        long_description: "Killed by Fighter.".to_owned(),
        ..ac_plugin_abi::items::LootContainer::default()
    }];
    world.automation().call_log.clear();
    run(&mut world, &mut plugin, 2);
    let looting = status(&mut world, &mut plugin);
    assert_eq!(word(&looting, "hunt.state"), "running");
    assert_eq!(word(&looting, "hunt.reason"), "looting the last kill");
    assert_eq!(
        world.loot().opened,
        FrameLootSurface::CORPSE_ID,
        "the corpse was not opened: {looting:?}"
    );
    assert!(
        swings(&mut world).is_empty(),
        "the kills are done: no further monster is attacked"
    );

    world.loot().corpses.clear();
    run(&mut world, &mut plugin, 31);
    assert!(
        swings(&mut world).is_empty(),
        "attacked while the last kill was looted"
    );
    let over = status(&mut world, &mut plugin);
    assert_eq!(word(&over, "hunt.state"), "done");
    assert!(!runs(&plugin));
    assert_eq!(world.option_text(&mut plugin, "EnableLooting"), "False");
    assert_eq!(files(&world), before);

    // Looting is off again: the next corpse stays shut.
    world.loot().opened = 0;
    world.loot().corpses = vec![ac_plugin_abi::items::LootContainer {
        object_id: FrameLootSurface::CORPSE_ID + 1,
        weenie_class_id: 1,
        name: "Corpse of Drudge Slinker".to_owned(),
        distance: 2.0,
        is_identified: true,
        long_description: "Killed by Fighter.".to_owned(),
        ..ac_plugin_abi::items::LootContainer::default()
    }];
    world.vt(&mut plugin, "start");
    run(&mut world, &mut plugin, 4);
    assert_eq!(world.loot().opened, 0);
}

// ---- Buffs -------------------------------------------------------------------

#[test]
fn a_buff_round_is_forced_and_cancelled() {
    let (mut world, mut plugin) = fighter(&[]);
    world.clear_chat();
    let answer = done(&mut world, &mut plugin, r#"{"op":"buff"}"#);
    let warnings = at(&answer, "warnings").as_array().unwrap();
    assert!(warnings[0].as_str().unwrap().contains("macro is stopped"));
    ticks(&mut world, &mut plugin, 5);
    let said = |world: &World, text: &str| world.chat().iter().any(|line| line.contains(text));
    assert!(said(&world, "Force buff enabled."));
    assert!(!said(&world, "Force buff canceled."));
    done(&mut world, &mut plugin, r#"{"op":"buff.cancel"}"#);
    ticks(&mut world, &mut plugin, 5);
    assert!(said(&world, "Force buff canceled."));
}

// ---- Options -------------------------------------------------------------------

#[test]
fn options_are_read_and_written_as_the_command_does() {
    let (mut world, mut plugin) = fighter(&[]);
    let set = |world: &mut World, plugin: &mut MossTank, name: &str, value: &str| {
        ask(
            world,
            plugin,
            &format!(r#"{{"op":"option.set","name":"{name}","value":{value}}}"#),
        )
    };
    // A switch, a number past its limit, a number as text.
    let looting = set(&mut world, &mut plugin, "enablelooting", "true");
    assert_eq!(word(&looting, "name"), "EnableLooting");
    assert_eq!(at(&looting, "value"), &JsonValue::Bool(true));
    let targets = set(&mut world, &mut plugin, "MinimumRingTargets", "99");
    assert_eq!(at(&targets, "value").as_i64(), Some(25));
    let distance = set(&mut world, &mut plugin, "AttackDistance", "\"0.125\"");
    assert_eq!(at(&distance, "value").as_f64(), Some(0.125));
    assert_eq!(world.option_text(&mut plugin, "AttackDistance"), "0.125");

    for (name, value, says) in [
        ("EnableLooting", "\"perhaps\"", "takes a System.Boolean"),
        ("MinimumRingTargets", "1.5", "takes a System.Int32"),
        ("NoSuchOption", "1", "Invalid option"),
    ] {
        let answer = set(&mut world, &mut plugin, name, value);
        assert_eq!(at(&answer, "ok"), &JsonValue::Bool(false));
        let why = word(&answer, "notice");
        assert!(why.contains(says), "{why}");
    }
    assert!(
        refused(
            &mut world,
            &mut plugin,
            r#"{"op":"option.get","name":"Nope"}"#
        )
        .contains("Invalid option")
    );

    // Saved, as the command saves it.
    ticks(&mut world, &mut plugin, 20);
    world.disable(&mut plugin);
    let mut again = world.enable();
    assert_eq!(world.option_text(&mut again, "AttackDistance"), "0.125");
    assert_eq!(world.option_text(&mut again, "EnableLooting"), "True");
}

#[test]
fn options_are_listed_whole_or_by_a_part_of_their_name() {
    let (mut world, mut plugin) = fighter(&[]);
    let all = done(&mut world, &mut plugin, r#"{"op":"options"}"#);
    assert_eq!(
        at(&all, "options").as_array().unwrap().len(),
        options::COMMAND_NAMES.len()
    );
    let some = done(
        &mut world,
        &mut plugin,
        r#"{"op":"options","filter":"attackdist"}"#,
    );
    let some = at(&some, "options").as_array().unwrap();
    assert_eq!(some.len(), 1);
    assert_eq!(word(&some[0], "name"), "AttackDistance");
    assert_eq!(word(&some[0], "type"), "number");
    assert!(!word(&some[0], "does").is_empty());
}

// ---- Profiles ------------------------------------------------------------------

const ROUTE: &str = "NAV: nav Loop ~~ {\n~~ }\n";

#[test]
fn saved_profiles_are_listed_and_loaded_by_name() {
    let (mut world, mut plugin) = fighter(&[]);
    common::write_session_proof_fixture(&mut world);
    world
        .profiles
        .insert("mosstank/loot/Everything.utl", &keep_all());
    world.profiles.insert(
        "mosstank/metas/Bella.met",
        &mosstank_formats::fixtures::read_vtank("met/bella.met"),
    );
    for (kind, listed, asked) in [
        ("settings", "vt-proof-settings.usd", "vt-proof-settings"),
        ("loot", "Everything", "everything.utl"),
        ("nav", "vt-proof-route", "vt-proof-route"),
        ("meta", "Bella", "bella"),
    ] {
        let list = done(
            &mut world,
            &mut plugin,
            &format!(r#"{{"op":"profiles","kind":"{kind}"}}"#),
        );
        let names: Vec<&str> = at(&list, "names")
            .as_array()
            .unwrap()
            .iter()
            .filter_map(JsonValue::as_str)
            .collect();
        if kind == "settings" {
            // Another character's: not on the page, and loaded all the same.
            assert_eq!(names, ["By char"]);
            assert!(word(&list, "notice").contains("only this character's"));
        } else {
            assert!(names.contains(&listed), "{kind}: {names:?}");
        }
        assert!(!names.contains(&"No active loot profile"));

        let answer = done(
            &mut world,
            &mut plugin,
            &format!(r#"{{"op":"profile.load","kind":"{kind}","name":"{asked}"}}"#),
        );
        assert_eq!(word(&answer, "notice"), "on the next tick");
        ticks(&mut world, &mut plugin, 30);
        let status = status(&mut world, &mut plugin);
        assert_eq!(at(&status, "last_error"), &JsonValue::Null, "{kind}");
        assert_eq!(word(&status, &format!("profiles.{kind}")), listed);
    }
}

#[test]
fn a_profile_that_does_not_read_is_told_by_status() {
    let (mut world, mut plugin) = fighter(&[]);
    world
        .profiles
        .insert("mosstank/loot/Broken.utl", "UTL\nnot a profile");
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"profile.load","kind":"loot","name":"Broken"}"#,
    );
    ticks(&mut world, &mut plugin, 30);
    let told = status(&mut world, &mut plugin);
    assert_eq!(word(&told, "last_error.op"), "profile.load");
    assert!(!word(&told, "last_error.text").is_empty());
    // The next step begins with a clean slate.
    done(&mut world, &mut plugin, r#"{"op":"stop"}"#);
    assert_eq!(
        at(&status(&mut world, &mut plugin), "last_error"),
        &JsonValue::Null
    );
}

#[test]
fn a_name_that_is_not_listed_loads_and_makes_nothing() {
    let (mut world, mut plugin) = fighter(&[]);
    world.profiles.insert("secret.met", "not yours");
    world.profiles.insert("mosstank/navs/Loop.af", ROUTE);
    let before = files(&world);
    for kind in ["settings", "loot", "nav", "meta"] {
        for name in [
            "../../secret",
            "..\\\\..\\\\secret.met",
            "C:/secret.met",
            "mosstank/navs/../../secret",
            "Nowhere",
        ] {
            let why = refused(
                &mut world,
                &mut plugin,
                &format!(r#"{{"op":"profile.load","kind":"{kind}","name":"{name}"}}"#),
            );
            assert!(why.contains("there is no"), "{why}");
        }
    }
    ticks(&mut world, &mut plugin, 10);
    assert_eq!(files(&world), before);
}

// ---- The status line -------------------------------------------------------------

/// The `agentState` lines published, each with the second it came in.
fn agent_states(world: &World) -> Vec<JsonValue> {
    world
        .requests::<calls::StatusPublish>()
        .into_iter()
        .filter(|(key, _)| key == "agentState")
        .map(|(_, value)| json::parse(&value.unwrap()).unwrap())
        .collect()
}

#[test]
fn the_state_is_published_when_it_changes_and_once_a_second_at_most() {
    let (mut world, mut plugin) = fighter(&[]);
    world.set_reply::<calls::StatusPublish>(&true);
    world.fake.requests.clear();
    run(&mut world, &mut plugin, 5);
    let first = agent_states(&world);
    assert_eq!(first.len(), 1, "nothing changed since: {first:?}");
    assert_eq!(word(&first[0], "activity"), "stopped");
    assert_eq!(at(&first[0], "running"), &JsonValue::Bool(false));
    assert_eq!(at(&first[0], "hunt"), &JsonValue::Null);

    done(&mut world, &mut plugin, r#"{"op":"hunt","kills":50}"#);
    run(&mut world, &mut plugin, 1);
    let last = agent_states(&world).pop().unwrap();
    assert_eq!(at(&last, "running"), &JsonValue::Bool(true));
    assert_eq!(word(&last, "hunt.state"), "running");

    // A kill each tenth of a second is ten changes a second.
    run(&mut world, &mut plugin, 2);
    let before = agent_states(&world).len();
    for _ in 0..30 {
        world.post_chat(&mut plugin, "You killed Drudge Slinker!");
        world.fake.clock.monotonic_ms += 100;
        world.frame(&mut plugin, 0.1);
    }
    let during = agent_states(&world).len() - before;
    assert!((2..=4).contains(&during), "{during} lines in 3 s");
    run(&mut world, &mut plugin, 2);
    let last = agent_states(&world).pop().unwrap();
    assert_eq!(at(&last, "hunt.kills").as_i64(), Some(30));
}

// ---- The combat switch, defence and the guard ---------------------------------

/// The macro's `hunt` as it stands, the request taken and run for a second.
fn hunt_for(world: &mut World, plugin: &mut MossTank, request: &str) -> JsonValue {
    done(world, plugin, request);
    run(world, plugin, 1);
    at(&status(world, plugin), "hunt").clone()
}

#[test]
fn combat_switched_off_ends_the_hunt() {
    for how in ["option.set", "/vt opt", "the panel"] {
        let (mut world, mut plugin) = hunting();
        match how {
            "option.set" => {
                let answer = done(
                    &mut world,
                    &mut plugin,
                    r#"{"op":"option.set","name":"EnableCombat","value":false}"#,
                );
                assert!(word(&answer, "notice").contains("ends the hunt"));
            }
            "/vt opt" => world.vt(&mut plugin, "opt set EnableCombat false"),
            _ => world.act(&mut plugin, "ToggleCombatEnabled"),
        }
        world.automation().call_log.clear();
        run(&mut world, &mut plugin, 2);
        assert!(swings(&mut world).is_empty(), "{how}: it fought on");
        let over = status(&mut world, &mut plugin);
        assert_eq!(word(&over, "hunt.state"), "stopped", "{how}");
        assert_eq!(word(&over, "hunt.reason"), "combat was switched off");
        assert_eq!(at(&over, "hunt.guarding"), &JsonValue::Bool(false));
        assert!(!runs(&plugin));
    }
}

#[test]
fn a_hunt_begun_with_combat_off_heeds_the_switch_once_it_was_on() {
    let (mut world, mut plugin) = far_drudge();
    world.vt(&mut plugin, "opt set EnableCombat false");
    hunt_for(&mut world, &mut plugin, HUNT);
    run(&mut world, &mut plugin, 4);
    assert!(swings(&mut world).contains(&DRUDGE));
    // Off again says nothing new.
    world.vt(&mut plugin, "opt set EnableCombat false");
    run(&mut world, &mut plugin, 1);
    assert_eq!(
        word(&status(&mut world, &mut plugin), "hunt.state"),
        "running"
    );
    world.vt(&mut plugin, "opt set EnableCombat true");
    run(&mut world, &mut plugin, 1);
    world.vt(&mut plugin, "opt set EnableCombat false");
    run(&mut world, &mut plugin, 1);
    assert_eq!(
        word(&status(&mut world, &mut plugin), "hunt.reason"),
        "combat was switched off"
    );
}

#[test]
fn a_creature_that_is_near_is_fought_after_the_ones_sought() {
    let (mut world, mut plugin) = fighter(&[
        (DRUDGE, "Drudge Slinker", 20.0),
        (MOSSWART, "Mosswart Gibberer", 2.0),
    ]);
    let hunt = hunt_for(
        &mut world,
        &mut plugin,
        r#"{"op":"hunt","names":["drudge"],"distance":30,"kills":5}"#,
    );
    assert_eq!(at(&hunt, "goal.defend").as_i64(), Some(5));
    run(&mut world, &mut plugin, 5);
    let first = swings(&mut world);
    assert!(!first.is_empty());
    assert!(first.iter().all(|id| *id == DRUDGE), "{first:?}");

    // Nothing sought is left: the one at its heels is fought.
    world.automation().hostile_targets.remove(0);
    run(&mut world, &mut plugin, 6);
    assert!(swings(&mut world).contains(&MOSSWART));
    world.post_chat(&mut plugin, "You killed Mosswart Gibberer!");
    run(&mut world, &mut plugin, 1);
    let after = status(&mut world, &mut plugin);
    assert_eq!(at(&after, "hunt.kills").as_i64(), Some(0));
    assert_eq!(at(&after, "kills").as_i64(), Some(1));

    // Past the distance it is left alone.
    world.automation().hostile_targets[0].distance = 8.0;
    run(&mut world, &mut plugin, 2);
    world.automation().call_log.clear();
    run(&mut world, &mut plugin, 5);
    assert!(swings(&mut world).is_empty());
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"hunt","names":["drudge"],"kills":5,"defend":10}"#,
    );
    run(&mut world, &mut plugin, 6);
    assert!(swings(&mut world).contains(&MOSSWART), "defend says 10 m");
}

#[test]
fn a_creature_the_monster_rules_leave_alone_is_not_attacked_even_when_named() {
    let (mut world, mut plugin) = fighter(&[
        (DRUDGE, "Drudge Slinker", 2.0),
        (MOSSWART, "Mosswart Gibberer", 3.0),
    ]);
    world.act_text(&mut plugin, "SetMonsterExpressionDraft", "Drudge Slinker");
    world.act(&mut plugin, "AddMonsterRule");
    let row = i32::try_from(world.ui_list(&mut plugin, "MonsterPriorityColumn").len()).unwrap() - 1;
    for _ in 0..8 {
        if world.ui_list(&mut plugin, "MonsterPriorityColumn").pop() == Some("-1".to_owned()) {
            break;
        }
        world.act_int(&mut plugin, "CycleMonsterPriorityAt", row);
    }
    assert_eq!(
        world.ui_list(&mut plugin, "MonsterPriorityColumn").pop(),
        Some("-1".to_owned())
    );
    hunt_for(
        &mut world,
        &mut plugin,
        r#"{"op":"hunt","names":["drudge"],"distance":30,"kills":5}"#,
    );
    run(&mut world, &mut plugin, 6);
    let swung = swings(&mut world);
    assert!(swung.contains(&MOSSWART), "in defence: {swung:?}");
    assert!(!swung.contains(&DRUDGE), "{swung:?}");
    world.automation().hostile_targets.truncate(1);
    run(&mut world, &mut plugin, 3);
    let why = word(&status(&mut world, &mut plugin), "activity");
    assert!(
        why.contains("1 of them left alone by the monster rules"),
        "{why}"
    );
}

const GUARDED: &str =
    r#"{"op":"hunt","names":["drudge"],"distance":30,"kills":1,"loot":false,"guard":20}"#;

/// A hunt done, its guard begun, with the far drudge still there.
fn guarding() -> (World, MossTank) {
    let (mut world, mut plugin) = far_drudge();
    done(&mut world, &mut plugin, GUARDED);
    run(&mut world, &mut plugin, 4);
    world.post_chat(&mut plugin, "You killed Drudge Slinker!");
    run(&mut world, &mut plugin, 1);
    let over = status(&mut world, &mut plugin);
    assert_eq!(word(&over, "hunt.state"), "done");
    assert_eq!(at(&over, "hunt.guarding"), &JsonValue::Bool(true));
    assert!(runs(&plugin));
    world.automation().call_log.clear();
    (world, plugin)
}

#[test]
fn the_guard_after_a_hunt_defends_and_seeks_nothing_then_stops() {
    let (mut world, mut plugin) = guarding();
    let before = files(&world);
    run(&mut world, &mut plugin, 5);
    assert!(swings(&mut world).is_empty(), "it sought the far drudge");
    let idle = status(&mut world, &mut plugin);
    assert!(word(&idle, "activity").contains("guarding"), "{idle:?}");

    world.automation().hostile_targets = vec![combat_target(MOSSWART, "Mosswart", 700, 3.0)];
    run(&mut world, &mut plugin, 5);
    assert!(swings(&mut world).contains(&MOSSWART));
    world.post_chat(&mut plugin, "You killed Mosswart!");
    world.post_chat(&mut plugin, "You killed Drudge Slinker!");
    run(&mut world, &mut plugin, 10);
    let over = status(&mut world, &mut plugin);
    assert_eq!(word(&over, "hunt.state"), "done");
    assert_eq!(word(&over, "hunt.reason"), "killed 1");
    assert_eq!(at(&over, "hunt.kills").as_i64(), Some(1));
    assert_eq!(at(&over, "hunt.guarding"), &JsonValue::Bool(false));
    assert!(!runs(&plugin), "the guard's 20 s are over");
    assert_eq!(files(&world), before);
    world.automation().hostile_targets = vec![combat_target(DRUDGE, "Drudge Slinker", 700, 20.0)];
    assert_own_settings(&mut world, &mut plugin);
}

#[test]
fn every_stop_and_start_and_a_new_hunt_end_the_guard() {
    for (how, keeps_running) in [
        (r#"{"op":"stop"}"#, false),
        (r#"{"op":"hunt.stop"}"#, false),
        ("/vt stop", false),
        ("/vt start", true),
        (r#"{"op":"start"}"#, true),
        (r#"{"op":"hunt","names":["olthoi"],"kills":1}"#, true),
    ] {
        let (mut world, mut plugin) = guarding();
        match how.strip_prefix("/vt ") {
            Some(line) => world.vt(&mut plugin, line),
            None => drop(done(&mut world, &mut plugin, how)),
        }
        run(&mut world, &mut plugin, 1);
        let after = status(&mut world, &mut plugin);
        assert_eq!(
            at(&after, "hunt.guarding"),
            &JsonValue::Bool(false),
            "{how}"
        );
        assert_eq!(runs(&plugin), keeps_running, "{how}");
        if how.contains("\"hunt\"") {
            assert_eq!(word(&after, "hunt.state"), "running");
            continue;
        }
        assert_eq!(word(&after, "hunt.state"), "done", "{how}");
        run(&mut world, &mut plugin, 25);
        assert_eq!(runs(&plugin), keeps_running, "{how}: 25 s later");
        assert_own_settings(&mut world, &mut plugin);
    }
}

#[test]
fn the_guard_walks_no_route_and_lets_the_meta_wait() {
    let (mut world, mut plugin) = fighter(&[]);
    // Two states that send each other on at every look.
    let hop = |from: &str, to: &str| {
        format!(
            "STATE: {{{from}}} ~~ {{\r\n\tIF:\tAlways\r\n\t\tDO:\tSetState {{{to}}}\r\n~~ }}\r\n"
        )
    };
    world.profiles.insert(
        "mosstank/metas/Hop.af",
        &format!("{}{}", hop("Default", "Other"), hop("Other", "Default")),
    );
    world.vt(&mut plugin, "meta load Hop");
    world.vt(&mut plugin, "opt set EnableMeta true");
    let place = |world: &mut World, north_south: f64| {
        let position = ac_plugin_abi::world::Position {
            cell_id: 0x0001_0001,
            north_south,
            is_outdoor: true,
            ..ac_plugin_abi::world::Position::default()
        };
        let navigation = &mut world.automation().navigation;
        navigation.position = position.clone();
        navigation.confirmed_position = position;
    };
    place(&mut world, 0.5);
    world.act(&mut plugin, "AddRoutePoint");
    place(&mut world, 0.0);
    world.act(&mut plugin, "ToggleNavigation");

    done(
        &mut world,
        &mut plugin,
        r#"{"op":"hunt","seconds":5,"guard":30}"#,
    );
    // How many times the meta moved and the route pressed forward, in 3 s.
    let watch = |world: &mut World, plugin: &mut MossTank| {
        world.automation().movement_intents.clear();
        let mut moves = 0;
        let mut state = plugin.tank().unwrap().meta_state().to_owned();
        for _ in 0..30 {
            world.fake.clock.monotonic_ms += 100;
            world.frame(plugin, 0.1);
            let now = plugin.tank().unwrap().meta_state().to_owned();
            moves += usize::from(now != state);
            state = now;
        }
        let intents = &world.automation().movement_intents;
        (moves, intents.iter().filter(|i| i.forward).count())
    };
    run(&mut world, &mut plugin, 1);
    let (moves, steps) = watch(&mut world, &mut plugin);
    assert!(moves > 0 && steps > 0, "{moves} {steps}");
    let warnings = format!(
        "{:?}",
        at(&status(&mut world, &mut plugin), "hunt.warnings")
    );
    assert!(warnings.contains("also walks its route"), "{warnings}");
    assert!(warnings.contains("chat and commands"), "{warnings}");
    run(&mut world, &mut plugin, 3);
    assert_eq!(
        at(&status(&mut world, &mut plugin), "hunt.guarding"),
        &JsonValue::Bool(true)
    );
    assert_eq!(watch(&mut world, &mut plugin), (0, 0));
}

#[test]
fn a_macro_the_player_starts_during_a_hunt_is_the_players() {
    let (mut world, mut plugin) = hunting();
    world.clear_chat();
    world.vt(&mut plugin, "start");
    assert!(
        world
            .chat()
            .iter()
            .any(|line| line.contains("keeps running after it")),
        "{:?}",
        world.chat()
    );
    assert_eq!(
        word(&status(&mut world, &mut plugin), "hunt.state"),
        "running"
    );
    world.post_chat(&mut plugin, "You killed Drudge Slinker!");
    world.post_chat(&mut plugin, "You killed Drudge Slinker!");
    run(&mut world, &mut plugin, 2);
    let over = status(&mut world, &mut plugin);
    assert_eq!(word(&over, "hunt.state"), "done");
    assert_eq!(at(&over, "hunt.guarding"), &JsonValue::Bool(false));
    assert!(runs(&plugin));
    assert_own_settings(&mut world, &mut plugin);

    // A start by the shell's own switch does the same (the panel's).
    let (mut world, mut plugin) = hunting();
    world.with_tank(&mut plugin, |tank, client| {
        tank.set_macro_running(client, true)
    });
    done(&mut world, &mut plugin, r#"{"op":"hunt.stop"}"#);
    run(&mut world, &mut plugin, 1);
    assert!(runs(&plugin));
}

#[test]
fn no_guard_follows_a_hunt_on_the_players_own_macro() {
    let (mut world, mut plugin) = far_drudge();
    world.vt(&mut plugin, "start");
    done(&mut world, &mut plugin, GUARDED);
    run(&mut world, &mut plugin, 2);
    world.post_chat(&mut plugin, "You killed Drudge Slinker!");
    run(&mut world, &mut plugin, 1);
    let over = status(&mut world, &mut plugin);
    assert_eq!(word(&over, "hunt.state"), "done");
    assert_eq!(at(&over, "hunt.guarding"), &JsonValue::Bool(false));
    run(&mut world, &mut plugin, 25);
    assert!(runs(&plugin));
}

#[test]
fn a_hunt_with_kills_alone_ends_after_half_an_hour() {
    let (mut world, mut plugin) = fighter(&[]);
    let hunt = hunt_for(
        &mut world,
        &mut plugin,
        r#"{"op":"hunt","kills":3,"guard":0}"#,
    );
    assert_eq!(at(&hunt, "goal.seconds").as_i64(), Some(1800));
    let warnings = format!("{:?}", at(&hunt, "warnings"));
    assert!(warnings.contains("after 1800 seconds"), "{warnings}");
    world.fake.clock.monotonic_ms += 1_790_000;
    run(&mut world, &mut plugin, 1);
    assert!(runs(&plugin));
    world.fake.clock.monotonic_ms += 10_000;
    run(&mut world, &mut plugin, 1);
    assert_eq!(
        word(&status(&mut world, &mut plugin), "hunt.reason"),
        "the time is up"
    );

    let hunt = hunt_for(
        &mut world,
        &mut plugin,
        r#"{"op":"hunt","kills":3,"seconds":60,"defend":0}"#,
    );
    assert_eq!(at(&hunt, "warnings"), &JsonValue::Array(Vec::new()));
}

#[test]
fn a_profile_loaded_during_a_hunt_leaves_the_hunt_its_settings() {
    let (mut world, mut plugin) = hunting();
    common::write_session_proof_fixture(&mut world);
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"profile.load","kind":"loot","name":"vt-proof-loot"}"#,
    );
    ticks(&mut world, &mut plugin, 30);
    let loaded = status(&mut world, &mut plugin);
    assert_eq!(word(&loaded, "profiles.loot"), "vt-proof-loot");
    assert_eq!(word(&loaded, "hunt.state"), "running");
    // The character's own settings, read again in the middle of it.
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"profile.load","kind":"settings","name":"By char"}"#,
    );
    ticks(&mut world, &mut plugin, 30);
    let loaded = status(&mut world, &mut plugin);
    assert_eq!(at(&loaded, "last_error"), &JsonValue::Null);
    assert_eq!(word(&loaded, "hunt.state"), "running");
    world.automation().call_log.clear();
    run(&mut world, &mut plugin, 6);
    assert!(swings(&mut world).contains(&DRUDGE), "the hunt's 30 m");
    done(&mut world, &mut plugin, r#"{"op":"hunt.stop"}"#);
    run(&mut world, &mut plugin, 1);
    assert_own_settings(&mut world, &mut plugin);
}

// ---- The queue ------------------------------------------------------------------

#[test]
fn a_step_that_fails_drops_the_ones_after_it() {
    let (mut world, mut plugin) = fighter(&[]);
    world
        .profiles
        .insert("mosstank/loot/Broken.utl", "UTL\nnot a profile");
    for request in [
        r#"{"op":"profile.load","kind":"loot","name":"Broken"}"#,
        r#"{"op":"hunt","kills":1}"#,
        r#"{"op":"buff"}"#,
    ] {
        done(&mut world, &mut plugin, request);
    }
    ticks(&mut world, &mut plugin, 30);
    assert!(!runs(&plugin), "the hunt began without its loot profile");
    let told = status(&mut world, &mut plugin);
    assert_eq!(word(&told, "last_error.op"), "profile.load");
    let text = word(&told, "last_error.text");
    assert!(text.ends_with("queued after it: hunt, buff"), "{text}");
    assert_eq!(at(&told, "pending").as_i64(), Some(0));
    assert_eq!(at(&told, "hunt"), &JsonValue::Null);
}

#[test]
fn stops_are_taken_at_once_and_clear_the_queue() {
    use mosstank_formats::fixtures;
    let (mut world, mut plugin) = hunting();
    let mut big = utl::try_read(Some(&fixtures::read_vtank("loot-c.utl"))).unwrap();
    let rules = big.rules.clone();
    while big.rules.len() < 3000 {
        big.rules.extend(rules.iter().cloned());
    }
    world
        .profiles
        .insert("mosstank/loot/Big.utl", &utl::write(&big));
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"profile.load","kind":"loot","name":"Big"}"#,
    );
    for _ in 0..40 {
        if plugin.tank().unwrap().is_loading_profiles() {
            break;
        }
        ticks(&mut world, &mut plugin, 1);
    }
    assert!(plugin.tank().unwrap().is_loading_profiles());

    // As many steps as may wait, and one more.
    for _ in 0..16 {
        done(&mut world, &mut plugin, r#"{"op":"buff"}"#);
    }
    let why = refused(&mut world, &mut plugin, r#"{"op":"buff"}"#);
    assert!(why.contains("too many steps"), "{why}");
    let stop = done(&mut world, &mut plugin, r#"{"op":"hunt.stop"}"#);
    assert_eq!(at(&stop, "dropped").as_array().unwrap().len(), 16);
    done(&mut world, &mut plugin, r#"{"op":"stop"}"#);
    ticks(&mut world, &mut plugin, 1);
    assert!(
        plugin.tank().unwrap().is_loading_profiles(),
        "the load is long over, so this proves nothing"
    );
    assert!(!runs(&plugin), "the stop waited for the load");
    let told = status(&mut world, &mut plugin);
    assert_eq!(word(&told, "hunt.state"), "stopped");
    assert_eq!(at(&told, "pending").as_i64(), Some(0));

    // Not refused with nobody in the world either.
    world.automation().is_available = false;
    done(&mut world, &mut plugin, r#"{"op":"stop"}"#);
    done(&mut world, &mut plugin, r#"{"op":"hunt.stop"}"#);
}

#[test]
fn what_needs_the_character_is_refused_without_one() {
    let (mut world, mut plugin) = fighter(&[]);
    world
        .profiles
        .insert("mosstank/loot/Everything.utl", &keep_all());
    world.automation().is_available = false;
    for request in [
        r#"{"op":"start"}"#,
        r#"{"op":"hunt","kills":1}"#,
        r#"{"op":"buff"}"#,
        r#"{"op":"option.set","name":"EnableNav","value":true}"#,
        r#"{"op":"profile.load","kind":"loot","name":"Everything"}"#,
    ] {
        assert_eq!(
            refused(&mut world, &mut plugin, request),
            "no character is in the world",
            "{request}"
        );
    }
    assert_eq!(world.option_text(&mut plugin, "EnableNav"), "False");
}

// ---- The size of an answer ---------------------------------------------------------

#[test]
fn no_answer_outgrows_what_a_service_may_send() {
    let (mut world, mut plugin) = fighter(&[]);
    // `ask` holds every answer to the limit.
    let long = "x".repeat(60_000);
    for name in ["RechargeHandlerSet", "BlacklistedSpellComps"] {
        let answer = done(
            &mut world,
            &mut plugin,
            &format!(r#"{{"op":"option.set","name":"{name}","value":"{long}"}}"#),
        );
        assert!(word(&answer, "value").chars().count() <= 4_001);
    }
    assert_eq!(
        world
            .option_text(&mut plugin, "BlacklistedSpellComps")
            .len(),
        60_000,
        "only the answer is cut"
    );
    for request in [
        r#"{"op":"options"}"#.to_owned(),
        r#"{"op":"options","filter":"e"}"#.to_owned(),
        r#"{"op":"option.get","name":"RechargeHandlerSet"}"#.to_owned(),
        r#"{"op":"status"}"#.to_owned(),
    ] {
        done(&mut world, &mut plugin, &request);
    }
    for request in [
        format!(r#"{{"op":"{long}"}}"#),
        format!(r#"{{"op":"stop","{long}":1}}"#),
        format!(r#"{{"op":"profiles","kind":"{long}"}}"#),
        format!(r#"{{"op":"profile.load","kind":"nav","name":"{long}"}}"#),
    ] {
        assert!(refused(&mut world, &mut plugin, &request).len() < 1_000);
    }

    let names = |count: usize, chars: usize| {
        let name = format!("\"{}\"", "\\u0001y".repeat(chars / 2));
        format!(
            r#"{{"op":"hunt","kills":1,"names":[{}]}}"#,
            vec![name; count].join(",")
        )
    };
    for request in [names(33, 64), names(1, 66)] {
        let why = refused(&mut world, &mut plugin, &request);
        assert!(why.contains("at most 32 names"), "{why}");
    }
    done(&mut world, &mut plugin, &names(32, 64));
    run(&mut world, &mut plugin, 1);
    status(&mut world, &mut plugin);
}

#[test]
fn help_says_what_a_caller_would_otherwise_get_wrong() {
    let (mut world, mut plugin) = fighter(&[]);
    let help = done(&mut world, &mut plugin, r#"{"op":"help"}"#);
    let op = |name: &str| {
        at(&help, "ops")
            .as_array()
            .unwrap()
            .iter()
            .find(|op| word(op, "op") == name)
            .unwrap()
            .clone()
    };
    let hunt = op("hunt");
    for (path, says) in [
        ("members.names", "what the hunt seeks"),
        ("members.defend", "0 turns it off"),
        ("members.guard", "guarding the character"),
        ("members.kills", "own killing blows"),
        ("does", "ends the hunt"),
        ("does", "send chat and commands by itself"),
    ] {
        assert!(word(&hunt, path).contains(says), "{path}");
    }
    assert!(word(&op("option.set"), "members.value").contains("240 metres"));
    assert!(word(&op("profile.load"), "does").contains("chat and commands by itself"));
}

// ---- The profile's items --------------------------------------------------------

const WAND: u32 = 10;
const AXE: u32 = 20;
const KIT: u32 = 40;
const ROCK: u32 = 41;

/// A new character: it knows a buff and carries a wand, an axe, a healing
/// kit and a rock, and its profile lists nothing.
fn newcomer() -> (World, MossTank) {
    let mut automation = FakeAutomation::combat_capable();
    automation.name = "Newcomer".to_owned();
    automation.health = (100, 100);
    automation.stamina = (100, 100);
    automation.mana = (100, 100);
    automation.skills = vec![common::automation::skill(1, "Life Magic", 300)];
    automation.set_known_self_buffs(vec![common::spell(
        1,
        10,
        "Increases the caster's Life Magic skill by 10 points.",
    )]);
    // The buffs the pages keep on a wand and a weapon, by the spell table.
    automation.catalog_spells = [
        "Defender",
        "Blood Drinker",
        "Swift Killer",
        "Heart Seeker",
        "Hermetic Link",
        "Spirit Drinker",
    ]
    .iter()
    .zip(100..)
    .map(|(name, id)| {
        common::automation::named_spell(id, id, &format!("Aura of {name} Self I"), 32)
    })
    .collect();
    let mut kit = common::item(KIT, "Plentiful Healing Kit", 0x80);
    kit.object_class = ac_plugin_abi::world::ObjectClass::HealingKit;
    automation.item_entries = vec![
        common::item(WAND, "War Wand", 0x8000),
        common::item(AXE, "Battle Axe", 1),
        kit,
        common::item(ROCK, "Rock", 0x80),
    ];
    automation.equipment = vec![
        equipment_item(WAND, "War Wand", 0x8000),
        equipment_item(AXE, "Battle Axe", 1),
    ];
    automation.hostile_targets = vec![combat_target(DRUDGE, "Drudge Slinker", 700, 20.0)];
    let mut world = World::with_automation(automation);
    let mut plugin = world.enable();
    ticks(&mut world, &mut plugin, 20);
    (world, plugin)
}

/// What `items` lists of what the character carries: id, name, what for.
/// Every profile starts with two gems of a buff listed by name.
fn listed(world: &mut World, plugin: &mut MossTank) -> Vec<(i64, String, String)> {
    let answer = done(world, plugin, r#"{"op":"items"}"#);
    let items = at(&answer, "items").as_array().unwrap();
    items
        .iter()
        .filter(|item| {
            let carried = at(item, "carried") == &JsonValue::Bool(true);
            assert_eq!(carried, at(item, "id") != &JsonValue::Null);
            carried
        })
        .map(|item| {
            (
                at(item, "id").as_i64().unwrap(),
                word(item, "name"),
                word(item, "for"),
            )
        })
        .collect()
}

fn lacking(answer: &JsonValue) -> Vec<String> {
    let missing = at(answer, "missing").as_array().unwrap();
    missing
        .iter()
        .map(|line| line.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_new_character_is_set_up_and_hunts() {
    let (mut world, mut plugin) = newcomer();
    let empty = done(&mut world, &mut plugin, r#"{"op":"items"}"#);
    assert!(listed(&mut world, &mut plugin).is_empty());
    let missing = lacking(&empty);
    assert_eq!(missing.len(), 2, "{missing:?}");
    assert!(missing[0].starts_with("a wand"), "{missing:?}");
    assert!(missing[1].starts_with("a weapon"), "{missing:?}");

    // Refused at once: the macro is not started to find it out.
    world.clear_chat();
    let answer = ask(&mut world, &mut plugin, HUNT);
    assert_eq!(at(&answer, "ok"), &JsonValue::Bool(false));
    assert_eq!(lacking(&answer), missing);
    ticks(&mut world, &mut plugin, 20);
    assert!(
        !world.chat().iter().any(|line| line.contains("Macro")),
        "{:?}",
        world.chat()
    );
    assert_eq!(
        at(&status(&mut world, &mut plugin), "hunt"),
        &JsonValue::Null
    );

    // The hunt asked for right behind the add is judged after it.
    let before = files(&world);
    let added = done(
        &mut world,
        &mut plugin,
        r#"{"op":"items.add","ids":[10,20,40,10]}"#,
    );
    assert_eq!(word(&added, "notice"), "on the next tick");
    assert_eq!(word(&added, "profile"), "By char");
    assert_eq!(at(&added, "items").as_array().unwrap().len(), 3);
    done(&mut world, &mut plugin, HUNT);
    ticks(&mut world, &mut plugin, 60);
    let told = status(&mut world, &mut plugin);
    assert_eq!(at(&told, "last_error"), &JsonValue::Null, "{told:?}");
    assert_eq!(word(&told, "hunt.state"), "running");
    assert_ne!(files(&world), before, "the profile is saved");
    let expected = vec![
        (i64::from(WAND), "War Wand".to_owned(), "wand".to_owned()),
        (
            i64::from(AXE),
            "Battle Axe".to_owned(),
            "melee weapon".to_owned(),
        ),
        (
            i64::from(KIT),
            "Plentiful Healing Kit".to_owned(),
            "healing kit".to_owned(),
        ),
    ];
    assert_eq!(listed(&mut world, &mut plugin), expected);
    let items = done(&mut world, &mut plugin, r#"{"op":"items"}"#);
    assert_eq!(lacking(&items), Vec::<String>::new());

    // The panel's own pages have them, and so does the next start.
    assert_eq!(
        world.ui_list(&mut plugin, "ItemNameColumn"),
        ["War Wand", "Battle Axe"]
    );
    assert_eq!(
        world.ui_list(&mut plugin, "ConsumableRows"),
        [
            "Asheron's Benediction",
            "Blackmoor's Favor",
            "Plentiful Healing Kit"
        ]
    );
    world.disable(&mut plugin);
    let mut again = world.enable();
    ticks(&mut world, &mut again, 20);
    assert_eq!(listed(&mut world, &mut again), expected);
}

#[test]
fn only_what_a_hunt_really_lacks_is_missing() {
    let (mut world, mut plugin) = newcomer();
    let missing = |world: &mut World, plugin: &mut MossTank| {
        lacking(&done(world, plugin, r#"{"op":"items"}"#))
    };
    // A weapon and no wand: the buffs need one.
    done(&mut world, &mut plugin, r#"{"op":"items.add","ids":[20]}"#);
    ticks(&mut world, &mut plugin, 20);
    let lacks = missing(&mut world, &mut plugin);
    assert_eq!(lacks.len(), 1, "{lacks:?}");
    assert!(lacks[0].starts_with("a wand"));
    // It does stop the macro, which is why it is asked for.
    world.vt(&mut plugin, "start");
    run(&mut world, &mut plugin, 5);
    assert!(!runs(&plugin));
    assert!(
        world
            .chat()
            .iter()
            .any(|line| line.contains("Add at least one wand")),
        "{:?}",
        world.chat()
    );
    // Without buffing nothing is cast.
    world.vt(&mut plugin, "opt set EnableBuffing false");
    assert!(missing(&mut world, &mut plugin).is_empty());
    world.vt(&mut plugin, "opt set EnableBuffing true");

    // A wand and no weapon: enough for who attacks with magic.
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"items.remove","ids":[20]}"#,
    );
    done(&mut world, &mut plugin, r#"{"op":"items.add","ids":[10]}"#);
    ticks(&mut world, &mut plugin, 20);
    let magic = |trained: bool| {
        [33, 34, 43].map(|id| {
            let mut skill = common::automation::skill(id, "Magic", 100);
            if !trained {
                skill.training = ac_plugin_abi::character::Training::Untrained;
            }
            skill
        })
    };
    world.automation().skills = magic(true).to_vec();
    assert!(missing(&mut world, &mut plugin).is_empty());
    world.automation().skills = magic(false).to_vec();
    let lacks = missing(&mut world, &mut plugin);
    assert_eq!(lacks.len(), 1, "{lacks:?}");
    assert!(lacks[0].starts_with("a weapon"));
}

#[test]
fn a_hunt_queued_behind_an_add_is_judged_when_the_whole_list_is_added() {
    // The wand comes last, and the hunt waits for it.
    let (mut world, mut plugin) = newcomer();
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"items.add","ids":[20,10]}"#,
    );
    done(&mut world, &mut plugin, HUNT);
    ticks(&mut world, &mut plugin, 60);
    let told = status(&mut world, &mut plugin);
    assert_eq!(at(&told, "last_error"), &JsonValue::Null, "{told:?}");
    assert_eq!(word(&told, "hunt.state"), "running");

    // What was added is not enough: told, and the macro not started.
    let (mut world, mut plugin) = newcomer();
    world.clear_chat();
    done(&mut world, &mut plugin, r#"{"op":"items.add","ids":[20]}"#);
    done(&mut world, &mut plugin, HUNT);
    ticks(&mut world, &mut plugin, 60);
    let told = status(&mut world, &mut plugin);
    assert_eq!(word(&told, "last_error.op"), "hunt");
    assert!(word(&told, "last_error.text").contains("lacks a wand"));
    assert_eq!(word(&told, "hunt.state"), "stopped");
    assert!(!world.chat().iter().any(|line| line.contains("Macro")));
}

#[test]
fn items_are_removed_as_the_pages_do() {
    let (mut world, mut plugin) = newcomer();
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"items.add","ids":[10,20,40]}"#,
    );
    ticks(&mut world, &mut plugin, 40);
    assert_eq!(listed(&mut world, &mut plugin).len(), 3);
    let removed = done(
        &mut world,
        &mut plugin,
        r#"{"op":"items.remove","ids":[40,10]}"#,
    );
    assert_eq!(word(&removed, "profile"), "By char");
    ticks(&mut world, &mut plugin, 10);
    let left = listed(&mut world, &mut plugin);
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0].1, "Battle Axe");
    assert_eq!(world.ui_list(&mut plugin, "ConsumableRows").len(), 2);

    // One that is not listed: none of them goes.
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"items.remove","ids":[20,10]}"#,
    );
    ticks(&mut world, &mut plugin, 10);
    let told = status(&mut world, &mut plugin);
    assert_eq!(word(&told, "last_error.op"), "items.remove");
    assert!(word(&told, "last_error.text").contains("War Wand is not in the profile"));
    assert_eq!(listed(&mut world, &mut plugin).len(), 1);

    world.disable(&mut plugin);
    let mut again = world.enable();
    ticks(&mut world, &mut again, 20);
    assert_eq!(listed(&mut world, &mut again).len(), 1);
}

#[test]
fn only_items_the_character_carries_and_the_pages_take_are_added() {
    let (mut world, mut plugin) = newcomer();
    for op in ["items.add", "items.remove"] {
        for (ids, says) in [
            ("[10,99]", "does not carry an item 99"),
            ("[]", "ids is a list"),
            ("10", "ids is a list"),
            ("[0]", "ids is a list"),
            ("[-1]", "ids is a list"),
            ("[\"10\"]", "ids is a list"),
        ] {
            let why = refused(
                &mut world,
                &mut plugin,
                &format!(r#"{{"op":"{op}","ids":{ids}}}"#),
            );
            assert!(why.contains(says), "{op} {ids}: {why}");
        }
        let many: Vec<String> = (1..=33).map(|id| id.to_string()).collect();
        let why = refused(
            &mut world,
            &mut plugin,
            &format!(r#"{{"op":"{op}","ids":[{}]}}"#, many.join(",")),
        );
        assert!(why.contains("1 to 32"), "{why}");
    }
    ticks(&mut world, &mut plugin, 10);
    assert!(listed(&mut world, &mut plugin).is_empty());

    // The rock is no item for either page: what comes after it is dropped.
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"items.add","ids":[10,41,20]}"#,
    );
    done(&mut world, &mut plugin, r#"{"op":"buff"}"#);
    ticks(&mut world, &mut plugin, 40);
    let told = status(&mut world, &mut plugin);
    assert_eq!(word(&told, "last_error.op"), "items.add");
    let text = word(&told, "last_error.text");
    assert!(
        text.contains("Rock is not a supported consumable"),
        "{text}"
    );
    assert!(text.ends_with("queued after it: buff"), "{text}");
    let names: Vec<String> = listed(&mut world, &mut plugin)
        .into_iter()
        .map(|(_, name, _)| name)
        .collect();
    assert_eq!(names, ["War Wand"]);

    world.automation().is_available = false;
    for request in [
        r#"{"op":"items"}"#,
        r#"{"op":"items.add","ids":[20]}"#,
        r#"{"op":"items.remove","ids":[10]}"#,
    ] {
        assert_eq!(
            refused(&mut world, &mut plugin, request),
            "no character is in the world"
        );
    }
}

#[test]
fn an_add_waits_for_the_appraisal_and_a_stop_gives_it_up() {
    for stopped in [false, true] {
        let mut automation = FakeAutomation::with_full_vitals();
        automation.name = "Newcomer".to_owned();
        automation.item_entries = vec![common::item(WAND, "War Wand", 0x8000)];
        automation.unassessed.insert(WAND);
        // The appraisal does not come.
        automation.identify_refusals.insert(WAND);
        let mut world = World::with_automation(automation);
        let mut plugin = world.enable();
        ticks(&mut world, &mut plugin, 20);
        done(&mut world, &mut plugin, r#"{"op":"items.add","ids":[10]}"#);
        ticks(&mut world, &mut plugin, 10);
        assert_eq!(
            at(&status(&mut world, &mut plugin), "pending").as_i64(),
            Some(1)
        );
        assert!(listed(&mut world, &mut plugin).is_empty());
        if stopped {
            let stop = done(&mut world, &mut plugin, r#"{"op":"stop"}"#);
            let dropped = at(&stop, "dropped").as_array().unwrap();
            assert_eq!(dropped[0].as_str(), Some("items.add"));
        }
        world.automation().unassessed.clear();
        ticks(&mut world, &mut plugin, 10);
        assert_eq!(listed(&mut world, &mut plugin).is_empty(), stopped);
        let told = status(&mut world, &mut plugin);
        assert_eq!(at(&told, "pending").as_i64(), Some(0));
        assert_eq!(at(&told, "last_error"), &JsonValue::Null);
    }
}

#[test]
fn help_tells_how_to_set_up_a_new_character() {
    let (mut world, mut plugin) = newcomer();
    let help = done(&mut world, &mut plugin, r#"{"op":"help"}"#);
    let first = word(&help, "first_time");
    for says in ["items.add", "wand", "weapon", "object ids", "buff", "hunt"] {
        assert!(first.contains(says), "{says}: {first}");
    }
    let ops = at(&help, "ops").as_array().unwrap();
    let add = ops.iter().find(|op| word(op, "op") == "items.add").unwrap();
    assert!(word(add, "does").contains("settings profile, for good"));
}

// ---- The opening buffs --------------------------------------------------------------

/// A new character with its wand and axe listed, nothing about to fight.
fn set_up() -> (World, MossTank) {
    let (mut world, mut plugin) = newcomer();
    world.automation().hostile_targets.clear();
    done(
        &mut world,
        &mut plugin,
        r#"{"op":"items.add","ids":[10,20]}"#,
    );
    ticks(&mut world, &mut plugin, 40);
    (world, plugin)
}

const SHORT: &str = r#"{"op":"hunt","seconds":5,"distance":30,"guard":0}"#;

fn preparing(world: &mut World, plugin: &mut MossTank) -> bool {
    let told = status(world, plugin);
    assert_eq!(word(&told, "hunt.state"), "running", "{told:?}");
    at(&told, "hunt.preparing").as_bool().unwrap()
}

#[test]
fn a_hunts_seconds_count_once_its_opening_buffs_are_on() {
    let (mut world, mut plugin) = set_up();
    // The server is slow to answer the casts.
    world.automation().suppress_cast_completion = true;
    done(&mut world, &mut plugin, SHORT);
    assert!(preparing(&mut world, &mut plugin), "still queued");
    run(&mut world, &mut plugin, 30);
    assert!(!world.cast_spell_ids().is_empty(), "no buff was cast");
    assert!(preparing(&mut world, &mut plugin), "30 s of buffing");
    assert_eq!(
        at(&status(&mut world, &mut plugin), "hunt.seconds").as_i64(),
        Some(0)
    );

    world.automation().suppress_cast_completion = false;
    for _ in 0..30 {
        if !preparing(&mut world, &mut plugin) {
            break;
        }
        run(&mut world, &mut plugin, 1);
    }
    assert!(!preparing(&mut world, &mut plugin), "the buff is on");
    run(&mut world, &mut plugin, 3);
    assert!(!preparing(&mut world, &mut plugin), "its 5 s are not over");
    run(&mut world, &mut plugin, 3);
    let over = status(&mut world, &mut plugin);
    assert_eq!(word(&over, "hunt.state"), "done");
    assert_eq!(at(&over, "hunt.preparing"), &JsonValue::Bool(false));
    assert_eq!(at(&over, "hunt.seconds").as_i64(), Some(5));
}

#[test]
fn a_hunt_that_cannot_finish_its_buffs_prepares_ten_minutes_at_most() {
    let (mut world, mut plugin) = set_up();
    world.automation().suppress_cast_completion = true;
    done(&mut world, &mut plugin, SHORT);
    run(&mut world, &mut plugin, 1);
    world.fake.clock.monotonic_ms += 590_000;
    run(&mut world, &mut plugin, 1);
    assert!(preparing(&mut world, &mut plugin));
    world.fake.clock.monotonic_ms += 9_000;
    run(&mut world, &mut plugin, 1);
    assert!(!preparing(&mut world, &mut plugin));
    run(&mut world, &mut plugin, 6);
    let over = status(&mut world, &mut plugin);
    assert_eq!(word(&over, "hunt.state"), "done");
    assert_eq!(word(&over, "hunt.reason"), "the time is up");
}

#[test]
fn the_first_fight_ends_the_preparing() {
    // Asked for while the macro already fights: it is not looked at first.
    let (mut world, mut plugin) = fighter(&[(DRUDGE, "Drudge Slinker", 2.0)]);
    world.vt(&mut plugin, "start");
    run(&mut world, &mut plugin, 5);
    let told = status(&mut world, &mut plugin);
    assert_eq!(word(&told, "activity_kind"), "fighting");
    done(&mut world, &mut plugin, SHORT);
    // A frame too short for a pass.
    world.frame(&mut plugin, 0.001);
    assert!(!preparing(&mut world, &mut plugin));

    // So does a kill while the buffs are cast.
    let (mut world, mut plugin) = set_up();
    world.automation().suppress_cast_completion = true;
    done(&mut world, &mut plugin, SHORT);
    run(&mut world, &mut plugin, 5);
    assert!(preparing(&mut world, &mut plugin));
    world.post_chat(&mut plugin, "You killed Drudge Slinker!");
    run(&mut world, &mut plugin, 1);
    assert!(!preparing(&mut world, &mut plugin));
}

#[test]
fn only_the_buffs_due_as_the_hunt_begins_are_waited_for() {
    // An earlier run had every buff on; now they are due again.
    let (mut world, mut plugin) = set_up();
    done(&mut world, &mut plugin, SHORT);
    run(&mut world, &mut plugin, 15);
    let first = status(&mut world, &mut plugin);
    assert_eq!(word(&first, "hunt.state"), "done", "{first:?}");
    world.automation().active_enchantments.clear();
    world.automation().suppress_cast_completion = true;
    done(&mut world, &mut plugin, SHORT);
    run(&mut world, &mut plugin, 5);
    assert!(preparing(&mut world, &mut plugin));

    // With buffing off there is nothing to wait for.
    done(&mut world, &mut plugin, r#"{"op":"stop"}"#);
    run(&mut world, &mut plugin, 1);
    world.vt(&mut plugin, "opt set EnableBuffing false");
    done(&mut world, &mut plugin, SHORT);
    run(&mut world, &mut plugin, 2);
    assert!(!preparing(&mut world, &mut plugin));
}
