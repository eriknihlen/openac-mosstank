//! The experience and luminance meters: the window's values, its buttons and `/vt xpmeter`.

mod common;

use ac_plugin_abi::calls;
use ac_plugin_abi::character::CharacterExperience;
use common::World;
use mosstank::MossTank;

/// The total experience the tests' character reaches its next level at.
const NEXT_LEVEL_AT: i64 = 6_000_000;

/// The character shows `experience` total experience, `luminance`
/// available luminance and level `level`, with the next level at
/// [`NEXT_LEVEL_AT`]. The client counts what the next level still needs
/// on the game's own level table.
fn show(world: &mut World, experience: i64, luminance: i64, level: i32) {
    show_toward(
        world,
        experience,
        luminance,
        level,
        Some(NEXT_LEVEL_AT - experience),
    );
}

/// The same, with the experience the next level still needs as the client
/// counts it (none at the top of the level table).
fn show_toward(
    world: &mut World,
    experience: i64,
    luminance: i64,
    level: i32,
    to_next_level: Option<i64>,
) {
    world.set_reply::<calls::CharacterExperience>(&Some(CharacterExperience {
        total: experience,
        to_next_level,
        available_luminance: luminance,
        ..CharacterExperience::default()
    }));
    if let Some(character) = world.fake.character.as_mut() {
        character.level = level;
    }
}

/// `seconds` pass and a frame runs.
fn wait(world: &mut World, plugin: &mut MossTank, seconds: u64) {
    world.fake.clock.monotonic_ms += seconds * 1_000;
    world.tick(plugin);
}

fn in_world() -> (World, MossTank) {
    let mut world = World::with_character("Tester");
    world.attach_window();
    world.fake.clock.monotonic_ms = 1_000;
    show(&mut world, 1_000_000, 500, 100);
    let mut plugin = world.enable();
    world.tick(&mut plugin);
    (world, plugin)
}

#[test]
fn the_window_counts_from_the_login() {
    let (mut world, mut plugin) = in_world();
    assert!(!world.ui_bool(&mut plugin, "ExperienceVisible"));
    world.act(&mut plugin, "ShowExperience");
    assert!(world.ui_bool(&mut plugin, "ExperienceVisible"));
    assert_eq!(world.ui_text(&mut plugin, "ExperienceEarned"), "0");

    show(&mut world, 1_600_000, 800, 100);
    wait(&mut world, &mut plugin, 1_800);
    assert_eq!(world.ui_text(&mut plugin, "ExperienceEarned"), "600,000");
    assert_eq!(world.ui_text(&mut plugin, "LuminanceEarned"), "300");
    assert_eq!(
        world.ui_text(&mut plugin, "ExperiencePerHour"),
        "1,200,000 xp/h"
    );
    assert_eq!(world.ui_text(&mut plugin, "LuminancePerHour"), "600 lum/h");
    assert_eq!(world.ui_text(&mut plugin, "ExperienceRunTime"), "00:30:00");
    // One frame is one record: the ring has not gone round.
    assert_eq!(
        world.ui_text(&mut plugin, "ExperiencePerHourFiveMinutes"),
        "---"
    );
    assert_ne!(world.ui_text(&mut plugin, "LevelEta"), "never");

    world.act(&mut plugin, "HideExperience");
    assert!(!world.ui_bool(&mut plugin, "ExperienceVisible"));
}

/// Every text the windows were handed for binding `name`.
fn pushed_texts(world: &World, name: &str) -> Vec<String> {
    world
        .requests::<calls::UiPanelSet>()
        .into_iter()
        .flat_map(|set| set.values)
        .filter(|value| value.name == name)
        .filter_map(|value| match value.value {
            ac_plugin_abi::ui::UiValue::Text(text) => Some(text),
            _ => None,
        })
        .collect()
}

#[test]
fn the_meters_are_worked_out_only_while_their_window_is_shown() {
    let (mut world, mut plugin) = in_world();
    for _ in 0..30 {
        wait(&mut world, &mut plugin, 1);
    }
    // Hidden, the window is handed its empty values once and nothing more.
    assert!(
        pushed_texts(&world, "ExperienceRunTime")
            .iter()
            .all(String::is_empty),
        "{:?}",
        pushed_texts(&world, "ExperienceRunTime")
    );

    world.act(&mut plugin, "ShowExperience");
    for _ in 0..10 {
        wait(&mut world, &mut plugin, 1);
    }
    assert!(
        pushed_texts(&world, "ExperienceRunTime")
            .iter()
            .any(|text| text.starts_with("00:00:")),
        "{:?}",
        pushed_texts(&world, "ExperienceRunTime")
    );
}

#[test]
fn the_next_level_is_the_clients_own_count() {
    let (mut world, mut plugin) = in_world();
    show_toward(&mut world, 1_002_000, 500, 100, Some(4_000));
    wait(&mut world, &mut plugin, 3_600);
    // 2,000 XP an hour; 4,000 more is two hours.
    assert_eq!(world.ui_text(&mut plugin, "LevelEta"), "02:00:00");
    world.clear_chat();
    world.act(&mut plugin, "ReportExperience");
    let said = world.chat().join("\n");
    assert!(
        said.contains(". 4,000 XP to level 101, ETA 02:00:00."),
        "{said}"
    );
}

#[test]
fn the_top_of_the_level_table_has_no_next_level() {
    let (mut world, mut plugin) = in_world();
    show_toward(&mut world, 1_002_000, 500, 275, None);
    wait(&mut world, &mut plugin, 3_600);
    assert_eq!(world.ui_text(&mut plugin, "LevelEta"), "no next level");
    world.clear_chat();
    world.act(&mut plugin, "ReportExperience");
    let said = world.chat().join("\n");
    assert!(said.contains(", 2,000 XP/h. No next level."), "{said}");
    assert!(!said.contains("to level"), "{said}");
}
#[test]
fn the_five_minute_rate_follows_the_last_five_minutes() {
    let (mut world, mut plugin) = in_world();
    for minute in 1..=5 {
        show(&mut world, 1_000_000 + minute * 10_000, 500, 100);
        wait(&mut world, &mut plugin, 60);
    }
    assert_eq!(
        world.ui_text(&mut plugin, "ExperiencePerHourFiveMinutes"),
        "600,000 xp/h"
    );
    assert_eq!(
        world.ui_text(&mut plugin, "LuminancePerHourFiveMinutes"),
        "0 lum/h"
    );
}

#[test]
fn reset_starts_over_from_now() {
    let (mut world, mut plugin) = in_world();
    show(&mut world, 1_100_000, 500, 100);
    wait(&mut world, &mut plugin, 60);
    world.act(&mut plugin, "ResetExperience");
    assert_eq!(world.ui_text(&mut plugin, "ExperienceEarned"), "0");
    assert_eq!(world.ui_text(&mut plugin, "ExperienceRunTime"), "00:00:00");
    // No time since the reset: no rate to judge the next level by yet.
    assert_eq!(world.ui_text(&mut plugin, "LevelEta"), "---");

    show(&mut world, 1_150_000, 500, 100);
    wait(&mut world, &mut plugin, 10);
    assert_eq!(world.ui_text(&mut plugin, "ExperienceEarned"), "50,000");
    // 50,000 XP in 10 seconds is 18,000,000 XP/h; 4,850,000 XP more takes
    // 970 seconds.
    assert_eq!(world.ui_text(&mut plugin, "LevelEta"), "00:16:10");
}

#[test]
fn a_new_session_starts_the_meters_over() {
    let (mut world, mut plugin) = in_world();
    show(&mut world, 1_100_000, 500, 100);
    wait(&mut world, &mut plugin, 60);
    assert_eq!(world.ui_text(&mut plugin, "ExperienceEarned"), "100,000");

    let character = world.fake.character.take();
    wait(&mut world, &mut plugin, 1);
    world.fake.character = character;
    show(&mut world, 2_000_000, 500, 100);
    wait(&mut world, &mut plugin, 1);
    assert_eq!(world.ui_text(&mut plugin, "ExperienceEarned"), "0");
}

#[test]
fn reports_go_to_the_player_or_to_a_channel() {
    let (mut world, mut plugin) = in_world();
    show(&mut world, 1_002_000, 700, 100);
    wait(&mut world, &mut plugin, 3_600);
    world.clear_chat();
    world.act(&mut plugin, "ReportExperience");
    let said = world.chat().join("\n");
    assert!(
        said.contains("Earned 2,000 XP in 01:00:00, 2,000 XP/h."),
        "{said}"
    );
    assert!(said.contains("Luminance 200 at 200 lum/h."), "{said}");

    world.act(&mut plugin, "ReportExperienceAllegiance");
    world.vt(&mut plugin, "xpmeter f");
    let submitted = world.requests::<calls::ChatSubmit>();
    assert!(
        submitted
            .iter()
            .any(|line| line.starts_with("/a Earned 2,000 XP")),
        "{submitted:?}"
    );
    assert!(
        submitted
            .iter()
            .any(|line| line.starts_with("/f Earned 2,000 XP")),
        "{submitted:?}"
    );
}

#[test]
fn vt_xpmeter_opens_resets_and_explains() {
    let (mut world, mut plugin) = in_world();
    world.vt(&mut plugin, "xpmeter show");
    assert!(world.ui_bool(&mut plugin, "ExperienceVisible"));
    world.vt(&mut plugin, "xpmeter hide");
    assert!(!world.ui_bool(&mut plugin, "ExperienceVisible"));

    show(&mut world, 1_100_000, 500, 100);
    wait(&mut world, &mut plugin, 60);
    world.clear_chat();
    world.vt(&mut plugin, "xpmeter reset");
    assert!(world.chat().join("\n").contains("Experience meters reset."));
    assert_eq!(world.ui_text(&mut plugin, "ExperienceEarned"), "0");

    world.clear_chat();
    world.vt(&mut plugin, "xpmeter sideways");
    assert!(
        world
            .chat()
            .join("\n")
            .contains("Syntax: /vt xpmeter [reset | show | hide | a | f]")
    );
}
