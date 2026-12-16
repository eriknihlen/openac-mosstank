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

const HUNT: &str = r#"{"op":"hunt","names":["drudge"],"distance":30,"kills":2,"seconds":600}"#;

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
            "unknown member \"range\"; hunt takes names, distance, kills, seconds, loot",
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
    ask(
        &mut world,
        &mut plugin,
        r#"{"op":"option.set","name":"RechargeHandlerSet","value":"/vt start"}"#,
    );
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
        r#"{"op":"hunt","distance":30,"seconds":4}"#,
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
    let (mut world, mut plugin) = far_drudge();
    let none = done(&mut world, &mut plugin, r#"{"op":"hunt.stop"}"#);
    assert_eq!(word(&none, "notice"), "no hunt runs");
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
        r#"{"op":"hunt","names":["SLINK"],"seconds":60}"#,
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
    let why = refused(
        &mut world,
        &mut plugin,
        r#"{"op":"hunt","kills":1,"distance":10}"#,
    );
    assert!(why.contains("AttackMinimumDistance"), "{why}");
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
        r#"{"op":"hunt","distance":30,"kills":1,"loot":true}"#,
    );
    let warnings = at(&answer, "warnings").as_array().unwrap();
    assert!(
        warnings[0].as_str().unwrap().contains("only within reach"),
        "{warnings:?}"
    );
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
    let mut world = World::with_automation(FakeAutomation::combat_capable());
    world.set_reply::<calls::StatusPublish>(&true);
    let mut plugin = world.enable();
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
