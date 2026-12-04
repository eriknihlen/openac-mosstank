//! The experience and luminance meters (VirindiReporter's, beside VTank):
//! the window's values, its buttons and `/vt xpmeter`.

mod common;

use ac_plugin_abi::calls;
use ac_plugin_abi::world::ItemProperties;
use common::World;
use mosstank::MossTank;

/// The character shows `experience` total experience, `luminance`
/// available luminance and level `level`. As in the client, the
/// character's own properties are the world's: the owned-items read
/// answers only for what the character carries, never the character.
fn show(world: &mut World, experience: i64, luminance: i64, level: i32) {
    world.set_reply::<calls::ItemsProperties>(&None);
    world.set_reply::<calls::WorldProperties>(&Some(ItemProperties {
        int64s: vec![(1, experience), (6, luminance)],
        ..ItemProperties::default()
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
    assert_eq!(world.ui_text(&mut plugin, "LevelEta"), "never");

    show(&mut world, 1_150_000, 500, 100);
    wait(&mut world, &mut plugin, 10);
    assert_eq!(world.ui_text(&mut plugin, "ExperienceEarned"), "50,000");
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
