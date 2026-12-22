//! The Monster Rules window, driven through its bindings: the box that
//! completes a monster's name, the list and the chosen rule. New behaviour
//! (owner, 2026-12-20), not a port.

mod common;

use ac_plugin_abi::Event;
use ac_plugin_abi::calls;
use ac_plugin_abi::combat::CombatTarget;
use ac_plugin_abi::net::{HttpReply, NetEvent};
use ac_plugin_abi::ui::{Color, ThemeInfo, ThemePalette};
use common::{World, item};
use mosstank::MossTank;
use mosstank_formats::gameinfo::FILE_NAME;

/// A game database with these monsters (name, species, health), what hurts
/// a Tusker (8) as a species, and Snow Tuskers on their own.
fn database(monsters: &[(&str, i32, i32)]) -> String {
    use std::fmt::Write as _;
    let mut text = format!(
        "5\nDBVersion\n1\nVersionInt\nn\n1\ni\n9\n\
         DBLastUpdateTime\n2\nZero\nTime\nn\nn\n1\ni\n0\ni\n7\n\
         MonsterDamageOverrides\n2\nMonster\nDamageString\ny\nn\n1\ns\nSnow Tusker\ns\n6;4;3;0\n\
         SpeciesDamages\n2\nSpecies\nDamageString\ny\nn\n1\ni\n8\ns\n5;1\n\
         SpeciesMembers\n3\nMonster\nSpecies\nMaximumHealth\ny\nn\nn\n{}\n",
        monsters.len()
    );
    for (name, species, health) in monsters {
        let _ = write!(text, "s\n{name}\ni\n{species}\ni\n{health}\n");
    }
    text
}

/// Longer than the box has room for.
const LONG_NAME: &str = "Grand Exarch of the Everlasting Northern Wastes Garrison";

const MONSTERS: [(&str, i32, i32); 11] = [
    (LONG_NAME, 31, 900),
    ("Armored Tusker", 8, 435),
    ("Snow Tusker", 8, 2215),
    ("Tusker Guard", 8, 400),
    ("Tusker Slave", 8, 400),
    ("Olthoi Slasher", 1, 2000),
    ("Olthoi Ripper", 1, 0),
    ("Mu-miyah Lord", 39, 100),
    ("Emote Test Drudge 2", 3, 50),
    ("Ice Golem (NEW)", 13, 80),
    ("Boo!", 77, 10),
];

/// The window open on a fresh character, with the game database.
fn opened(name: &str) -> (World, MossTank) {
    let mut world = World::with_character(name);
    world.profiles.insert(FILE_NAME, &database(&MONSTERS));
    let mut plugin = world.enable();
    world.act(&mut plugin, "OpenMonsterRules");
    (world, plugin)
}

/// The monsters near the character, each with its species and distance, as
/// the window reads them.
fn near(world: &mut World, plugin: &mut MossTank, monsters: &[(&str, i32, &str, f32)]) {
    let targets: Vec<CombatTarget> = monsters
        .iter()
        .zip(30..)
        .map(
            |(&(name, species_id, species_name, distance), object_id)| CombatTarget {
                object_id,
                name: name.to_owned(),
                species_id,
                species_name: species_name.to_owned(),
                weenie_class_id: 700,
                distance,
                is_health_known: true,
                health_fraction: 1.0,
                ..CombatTarget::default()
            },
        )
        .collect();
    world.set_reply::<calls::CombatHostileTargets>(&targets);
    world.ticks(plugin, 60);
}

fn type_text(world: &mut World, plugin: &mut MossTank, text: &str) {
    world.act_text(plugin, "SetMonsterRulesDraft", text);
}

/// Types a text and presses Enter; a moment goes by.
fn enter(world: &mut World, plugin: &mut MossTank, text: &str) {
    press_enter(world, plugin, text);
    world.ticks(plugin, 20);
}

/// Types a text and presses Enter, as the client tells of it: the line, then
/// that it emptied the box.
fn press_enter(world: &mut World, plugin: &mut MossTank, text: &str) {
    type_text(world, plugin, text);
    world.act_text(plugin, "SubmitMonsterRulesDraft", text);
    type_text(world, plugin, "");
}

/// What the client was told the box holds, each time that changed.
fn told_of_the_box(world: &mut World, plugin: &mut MossTank, ticks: usize) -> Vec<String> {
    let mut told = vec![world.ui_text(plugin, "MonsterRulesDraft")];
    for _ in 0..ticks {
        world.tick(plugin);
        let text = world.ui_text(plugin, "MonsterRulesDraft");
        if told.last() != Some(&text) {
            told.push(text);
        }
    }
    told
}

/// Types a text and presses the Add button.
fn add_as_typed(world: &mut World, plugin: &mut MossTank, text: &str) {
    type_text(world, plugin, text);
    world.act(plugin, "AddMonsterRulesDraft");
}

fn line(world: &mut World, plugin: &mut MossTank) -> String {
    world.ui_text(plugin, "MonsterRulesSuggestionText")
}

/// The line below it.
fn also(world: &mut World, plugin: &mut MossTank) -> String {
    world.ui_text(plugin, "MonsterRulesAlsoText")
}

/// The rules as the Monsters page lists them: their specs, in order.
fn specs(world: &mut World, plugin: &mut MossTank) -> Vec<String> {
    world.ui_list(plugin, "MonsterNameColumn")
}

/// The rules as the window lists them.
fn shown(world: &mut World, plugin: &mut MossTank) -> Vec<String> {
    world.ui_list(plugin, "MonsterRulesNames")
}

/// Chooses the rule in a row, then presses a button under the list.
fn on_rule(world: &mut World, plugin: &mut MossTank, row: i32, button: &str) {
    world.act_int(plugin, "SelectMonsterRulesRow", row);
    world.act(plugin, button);
}

const DELETE: &str = "DeleteChosenMonsterRule";
const UNDO: &str = "UndoMonsterRuleDelete";
const MOVE_UP: &str = "MoveChosenMonsterRuleUp";
const MOVE_DOWN: &str = "MoveChosenMonsterRuleDown";

/// Which of the four buttons can be pressed: Delete, Undo delete, Move up,
/// Move down.
fn can_press(world: &mut World, plugin: &mut MossTank) -> [bool; 4] {
    [
        "MonsterRuleCanDelete",
        "MonsterRulesCanUndo",
        "MonsterRuleCanMoveUp",
        "MonsterRuleCanMoveDown",
    ]
    .map(|name| world.ui_bool(plugin, name))
}

// ── The box ─────────────────────────────────────────────────────────────

#[test]
fn typing_chooses_the_first_match_and_says_what_enter_adds() {
    let (mut world, mut plugin) = opened("Typist");
    let p = &mut plugin;
    type_text(&mut world, p, "armored tu");
    assert_eq!(
        line(&mut world, p),
        "Enter adds: Armored Tusker \u{B7} 435 health \u{B7} weak to cold, bludgeon"
    );
    assert_eq!(
        world.ui_text(p, "MonsterRulesGhostText"),
        "armored tusker",
        "the typed letters as typed, then the rest"
    );
    assert_eq!(world.ui_text(p, "MonsterRulesAlsoText"), "");

    // The monster's own elements, the first three; the species once met.
    near(&mut world, p, &[("Drudge", 8, "Tusker", 9.0)]);
    type_text(&mut world, p, "snow");
    assert_eq!(
        line(&mut world, p),
        "Enter adds: Snow Tusker \u{B7} Tusker \u{B7} 2,215 health \u{B7} weak to fire, lightning, acid"
    );
    // Grey text only for a name the box has room for; Enter adds it still.
    type_text(&mut world, p, "grand");
    assert_eq!(world.ui_text(p, "MonsterRulesGhostText"), "");
    assert_eq!(
        line(&mut world, p),
        format!("Enter adds: {LONG_NAME} \u{B7} 900 health")
    );
    // What the database does not have is left out.
    type_text(&mut world, p, "olthoi r");
    assert_eq!(line(&mut world, p), "Enter adds: Olthoi Ripper");
}

#[test]
fn up_and_down_choose_a_match_and_stop_at_the_ends() {
    let (mut world, mut plugin) = opened("Stepper");
    let p = &mut plugin;
    type_text(&mut world, p, "tusker");
    let chosen = |world: &mut World, p: &mut MossTank| {
        let line = line(world, p);
        let name = line.strip_prefix("Enter adds: ").unwrap().to_owned();
        name.split(" \u{B7} ").next().unwrap().to_owned()
    };
    assert_eq!(chosen(&mut world, p), "Tusker Guard");
    assert_eq!(
        world.ui_text(p, "MonsterRulesAlsoText"),
        "Also: Tusker Slave \u{B7} Snow Tusker \u{B7} Armored Tusker"
    );
    world.act(p, "PreviousMonsterSuggestion");
    assert_eq!(chosen(&mut world, p), "Tusker Guard");
    for expected in [
        "Tusker Slave",
        "Snow Tusker",
        "Armored Tusker",
        "Armored Tusker",
    ] {
        world.act(p, "NextMonsterSuggestion");
        assert_eq!(chosen(&mut world, p), expected);
    }
    assert_eq!(
        world.ui_text(p, "MonsterRulesGhostText"),
        "",
        "the name does not start with the text"
    );
    world.act(p, "PreviousMonsterSuggestion");
    assert_eq!(chosen(&mut world, p), "Snow Tusker");
    world.act_text(p, "SubmitMonsterRulesDraft", "tusker");
    assert_eq!(specs(&mut world, p), ["DEFAULT", "Snow Tusker"]);
    // Typing starts over at the first match.
    type_text(&mut world, p, "tusker ");
    assert_eq!(chosen(&mut world, p), "Tusker Guard");
}

#[test]
fn enter_adds_the_match_shown_and_empties_the_box() {
    let (mut world, mut plugin) = opened("Enterer");
    let p = &mut plugin;
    enter(&mut world, p, "armored tu");
    assert_eq!(specs(&mut world, p), ["DEFAULT", "Armored Tusker"]);
    assert_eq!(world.ui_text(p, "MonsterRulesDraft"), "");
    assert_eq!(world.ui_text(p, "MonsterRulesGhostText"), "");
    assert_eq!(line(&mut world, p), "Added Armored Tusker.");
    assert_eq!(world.ui_text(p, "MonsterRuleTitle"), "Armored Tusker");
    assert_eq!(world.ui_int(p, "SelectedMonsterRulesRow"), 0);
    world.disable(p);
    let mut again = world.enable();
    assert_eq!(
        specs(&mut world, &mut again),
        ["<DEFAULT>", "Armored Tusker"],
        "saved"
    );
}

#[test]
fn a_name_with_a_hyphen_a_digit_or_a_bracket_is_added_safely() {
    let (mut world, mut plugin) = opened("Escaper");
    let p = &mut plugin;
    for text in ["mu-miyah l", "emote", "ice golem", "boo"] {
        enter(&mut world, p, text);
    }
    assert_eq!(
        specs(&mut world, p),
        [
            "DEFAULT",
            "Mu\\-miyah Lord",
            "Emote Test Drudge \\2",
            "Ice Golem \\(NEW\\)",
            "Boo\\!"
        ]
    );
    assert_eq!(
        shown(&mut world, p),
        [
            "Mu-miyah Lord",
            "Emote Test Drudge 2",
            "Ice Golem (NEW)",
            "Boo!",
            "Everything else"
        ]
    );
    assert_eq!(line(&mut world, p), "Added Boo!.");
}

#[test]
fn enter_adds_an_expression_as_typed_and_shows_why_one_does_not_read() {
    let (mut world, mut plugin) = opened("Expresser");
    let p = &mut plugin;
    type_text(&mut world, p, "species==gromnie && range<10");
    assert_eq!(line(&mut world, p), "Enter adds this expression as typed.");
    enter(&mut world, p, "species==gromnie && range<10");
    assert_eq!(
        specs(&mut world, p),
        ["DEFAULT", "species==gromnie && range<10"]
    );
    type_text(&mut world, p, "species==");
    assert_eq!(
        line(&mut world, p),
        "Operand expected at offset 9; found ''."
    );
    enter(&mut world, p, "species==");
    assert_eq!(specs(&mut world, p).len(), 2);
    assert_eq!(world.ui_text(p, "MonsterRulesDraft"), "species==");
}

/// Enter on a text that cannot be added says so and puts the text back, by a
/// change the client sees: empty first, as the client emptied the box, then
/// the text as it was typed.
#[test]
fn enter_that_adds_nothing_says_why_and_puts_the_text_back() {
    let (mut world, mut plugin) = opened("Corrector");
    let p = &mut plugin;
    press_enter(&mut world, p, "armored tu");
    for (text, said) in [
        (" zzqq ", "No monster matches \"zzqq\". Nothing was added."),
        (
            "armored tusker",
            "Armored Tusker is already listed. Nothing was added.",
        ),
        (
            "species==",
            "Operand expected at offset 9; found ''. Nothing was added.",
        ),
    ] {
        let before = specs(&mut world, p);
        press_enter(&mut world, p, text);
        assert_eq!(line(&mut world, p), said);
        assert_eq!(told_of_the_box(&mut world, p, 30), ["", text]);
        assert_eq!(line(&mut world, p), said, "and still says so");
        assert_eq!(specs(&mut world, p), before);
        // Enter again: the same once more.
        world.act_text(p, "SubmitMonsterRulesDraft", text);
        type_text(&mut world, p, "");
        assert_eq!(told_of_the_box(&mut world, p, 30), ["", text]);
        assert_eq!(line(&mut world, p), said);
    }
    // Typing on replaces the message.
    type_text(&mut world, p, "snow");
    assert!(line(&mut world, p).starts_with("Enter adds: Snow Tusker"));
    // What was typed right after Enter stands.
    press_enter(&mut world, p, "zzqq");
    type_text(&mut world, p, "s");
    assert_eq!(told_of_the_box(&mut world, p, 30), ["s"]);
    // After Enter that adds, the box stays empty.
    press_enter(&mut world, p, "snow");
    assert_eq!(line(&mut world, p), "Added Snow Tusker.");
    assert_eq!(told_of_the_box(&mut world, p, 30), [""]);
    // And what the player deletes stays deleted.
    press_enter(&mut world, p, "zzqq");
    told_of_the_box(&mut world, p, 30);
    type_text(&mut world, p, "");
    assert_eq!(told_of_the_box(&mut world, p, 30), [""]);
}

/// A game database asked for before arrives, the `version`th.
fn download(world: &mut World, plugin: &mut MossTank, database: &str, version: i32) {
    let downloaded = database.replace("\ni\n7\n", &format!("\ni\n{}\n", 7 + version));
    world.send(
        plugin,
        Event::Net(NetEvent::HttpCompleted(HttpReply {
            handle: 41,
            status: 200,
            reason: "OK".to_owned(),
            body: downloaded.into_bytes(),
            ..HttpReply::default()
        })),
    );
}

/// A world whose plugin can download a game database.
fn online(name: &str) -> World {
    let mut world = World::with_character(name);
    world.fake.clock.utc_unix_ms = 1_790_000_000_000;
    world.set_reply::<calls::NetHttpRequest>(&Ok(41));
    world
}

/// A refused Enter brings the text back with the match it was refused for:
/// the next Enter is about that one still.
#[test]
fn the_match_chosen_stays_chosen_while_the_text_comes_back() {
    let (mut world, mut plugin) = opened("Chooser");
    let p = &mut plugin;
    enter(&mut world, p, "tusker slave");
    type_text(&mut world, p, "tusker");
    while !line(&mut world, p).contains("Tusker Slave") {
        world.act(p, "NextMonsterSuggestion");
    }
    let before = specs(&mut world, p);
    for _ in 0..3 {
        world.act_text(p, "SubmitMonsterRulesDraft", "tusker");
        type_text(&mut world, p, "");
        // The values the client gets while the box is empty.
        let _ = world.ui_text(p, "MonsterRulesGhostText");
        world.ticks(p, 30);
        assert_eq!(world.ui_text(p, "MonsterRulesDraft"), "tusker");
        assert_eq!(
            line(&mut world, p),
            "Tusker Slave is already listed. Nothing was added."
        );
        assert_eq!(specs(&mut world, p), before);
    }
    // Its rule goes: the old notice is not true any more.
    world.act(p, "DeleteChosenMonsterRule");
    assert!(line(&mut world, p).starts_with("Enter adds: Tusker Slave"));
}

/// The list of monsters arrives after an Enter that had to be refused: the
/// line says what the next one adds.
#[test]
fn a_refusal_for_want_of_the_list_goes_when_the_list_arrives() {
    for ticks in [0, 1, 5, 30] {
        let mut world = online("Early");
        let mut plugin = world.enable();
        let p = &mut plugin;
        world.act(p, "OpenMonsterRules");
        world.ticks(p, 5);
        press_enter(&mut world, p, "tusker");
        assert_eq!(
            line(&mut world, p),
            "The monster list is not downloaded yet. Nothing was added."
        );
        world.ticks(p, ticks);
        download(&mut world, p, &database(&MONSTERS), 1);
        world.ticks(p, 30);
        assert_eq!(world.ui_text(p, "MonsterRulesDraft"), "tusker");
        let said = line(&mut world, p);
        assert!(said.starts_with("Enter adds: Tusker Guard"), "{said}");
        enter(&mut world, p, "tusker");
        assert_eq!(line(&mut world, p), "Added Tusker Guard.");
    }
}

/// What another button did is said beside what Enter adds, not over it.
#[test]
fn a_notice_does_not_hide_what_enter_adds() {
    let (mut world, mut plugin) = opened("Busy");
    let p = &mut plugin;
    near(&mut world, p, &[("Olthoi Ripper", 1, "Olthoi", 5.0)]);
    type_text(&mut world, p, "tusker");
    world.act_text(p, "AddNearbyToMonsterRules", "Olthoi Ripper");
    assert!(line(&mut world, p).starts_with("Enter adds: "));
    assert_eq!(
        world.ui_text(p, "MonsterRulesAlsoText"),
        "Added Olthoi Ripper."
    );
    world.act(p, "NextMonsterSuggestion");
    assert!(
        world
            .ui_text(p, "MonsterRulesAlsoText")
            .starts_with("Also: ")
    );
}

/// Any keys in any order, with the world going on beside them: Enter adds
/// what the line says it adds, and nothing when it says nothing of it.
#[test]
fn enter_adds_only_what_the_line_says() {
    /// The box as the client has it.
    #[derive(Default)]
    struct TheBox {
        text: String,
        /// The value last heard of the plugin.
        heard: String,
    }
    impl TheBox {
        fn hear(&mut self, world: &mut World, p: &mut MossTank) {
            let value = world.ui_text(p, "MonsterRulesDraft");
            if value != self.heard {
                self.text.clone_from(&value);
                self.heard = value;
            }
        }
        fn type_in(&mut self, world: &mut World, p: &mut MossTank, text: &str) {
            text.clone_into(&mut self.text);
            type_text(world, p, text);
            self.hear(world, p);
        }
    }
    const TEXTS: [&str; 10] = [
        "tusker",
        "t",
        "o",
        "olthoi",
        "tusker slave",
        "species==",
        "range>5",
        "zz",
        "every",
        " snow tusker ",
    ];
    let (mut added, mut refused) = (0, 0);
    for seed in 1..=30_u64 {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut roll = |sides: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from(state >> 33).unwrap() % sides
        };
        let mut world = online("Roller");
        if roll(2) == 0 {
            world.profiles.insert(FILE_NAME, &database(&MONSTERS));
        }
        let mut plugin = world.enable();
        let p = &mut plugin;
        world.act(p, "OpenMonsterRules");
        world.ticks(p, 5);
        let mut the_box = TheBox::default();
        let mut did = Vec::new();
        let mut version = 0;
        for _ in 0..60 {
            let op = roll(16);
            did.push(op);
            match op {
                0 | 1 => {
                    let text = TEXTS[roll(TEXTS.len())];
                    the_box.type_in(&mut world, p, text);
                }
                2 => {
                    let mut text = the_box.text.clone();
                    text.pop();
                    the_box.type_in(&mut world, p, &text);
                }
                3..=5 => world.act(p, "NextMonsterSuggestion"),
                6 => world.act(p, "PreviousMonsterSuggestion"),
                7 => {
                    version += 1;
                    let from = roll(3);
                    download(&mut world, p, &database(&MONSTERS[from..]), version);
                    world.ticks(p, roll(12));
                    // The next one is asked for.
                    world.vt(p, "gamedb update");
                }
                8 => {
                    let spec = ["Tusker Slave", "Tusker Guard", "range>5"][roll(3)];
                    world.act_text(p, "SetMonsterExpressionDraft", spec);
                    world.act(p, "AddMonsterRule");
                }
                9 => {
                    let last = world.ui_list(p, "MonsterRulesNames").len();
                    let row = i32::try_from(roll(last)).unwrap();
                    world.act_int(p, "SelectMonsterRulesRow", row);
                    world.act(p, "DeleteChosenMonsterRule");
                }
                10 => {
                    let species = [("Snow Tusker", 8, "Tusker"), ("Olthoi Ripper", 1, "Olthoi")];
                    let (name, id, word) = species[roll(2)];
                    near(&mut world, p, &[(name, id, word, 5.0)]);
                }
                11 => world.ticks(p, 1 + roll(30)),
                _ => {
                    let text = the_box.text.clone();
                    if text.trim().is_empty() {
                        continue;
                    }
                    let said = line(&mut world, p);
                    let before = specs(&mut world, p);
                    world.act_text(p, "SubmitMonsterRulesDraft", &text);
                    let after = specs(&mut world, p);
                    let name = said
                        .strip_prefix("Enter adds: ")
                        .map(|rest| rest.split(" \u{b7} ").next().unwrap().to_owned());
                    let expected = if said == "Enter adds this expression as typed." {
                        Some(text.trim().to_owned())
                    } else {
                        name
                    };
                    let now = line(&mut world, p);
                    if let Some(expected) = expected {
                        added += 1;
                        assert_eq!(after.len(), before.len() + 1, "{seed} {did:?}: {said}");
                        let spec = expected.replace("every ", "species==");
                        let last = after.last().unwrap().replace('\\', "");
                        assert_eq!(last, spec, "{seed} {did:?}: {said}");
                        let start: String = expected.chars().take(40).collect();
                        assert!(now.starts_with(&format!("Added {start}")), "{now}");
                    } else {
                        refused += 1;
                        assert_eq!(after, before, "{seed} {did:?}: {said}");
                        assert!(
                            now.ends_with(" Nothing was added."),
                            "{seed} {did:?}: {now}"
                        );
                    }
                    the_box.type_in(&mut world, p, "");
                }
            }
            // The client draws, or does not yet.
            if roll(4) != 0 {
                for name in ["MonsterRulesGhostText", "MonsterRulesAlsoText"] {
                    let _ = world.ui_text(p, name);
                }
            }
            the_box.hear(&mut world, p);
        }
    }
    assert!(added > 50 && refused > 70, "{added} {refused}");
}

/// A long text is shortened, so that the line has room for what matters.
#[test]
fn a_long_text_leaves_room_for_nothing_was_added() {
    let (mut world, mut plugin) = opened("Longwinded");
    let p = &mut plugin;
    let long = format!("maxhp>{}", "1".repeat(80));
    add_as_typed(&mut world, p, &long);
    for text in ["q".repeat(120), long] {
        enter(&mut world, p, &text);
        let said = line(&mut world, p);
        assert!(said.ends_with(". Nothing was added."), "{said}");
        assert!(
            said.contains('\u{2026}') && said.chars().count() < 100,
            "{said}"
        );
        assert_eq!(world.ui_text(p, "MonsterRulesDraft"), text);
        type_text(&mut world, p, "");
    }
}

#[test]
fn enter_adds_nothing_when_no_monster_matches_but_add_does() {
    let (mut world, mut plugin) = opened("Nobody");
    let p = &mut plugin;
    enter(&mut world, p, "Gromnie Hatchling");
    assert_eq!(specs(&mut world, p), ["DEFAULT"]);
    assert_eq!(world.ui_text(p, "MonsterRulesDraft"), "Gromnie Hatchling");
    assert_eq!(
        line(&mut world, p),
        "No monster matches \"Gromnie Hatchling\". Nothing was added."
    );
    world.act(p, "AddMonsterRulesDraft");
    assert_eq!(specs(&mut world, p), ["DEFAULT", "Gromnie Hatchling"]);
    assert_eq!(world.ui_text(p, "MonsterRulesDraft"), "");
}

#[test]
fn add_takes_the_text_as_typed_even_when_a_monster_matches() {
    let (mut world, mut plugin) = opened("Literal");
    let p = &mut plugin;
    add_as_typed(&mut world, p, " tusker ");
    assert_eq!(specs(&mut world, p), ["DEFAULT", "tusker"]);
    // A text that does not read stays, with the reason.
    add_as_typed(&mut world, p, "Emote Test Drudge 2");
    assert_eq!(specs(&mut world, p).len(), 2);
    assert_eq!(world.ui_text(p, "MonsterRulesDraft"), "Emote Test Drudge 2");
    assert!(also(&mut world, p).contains("Unexpected token '2'"));
    // Enter takes the match instead, and the line goes on saying so.
    assert!(line(&mut world, p).starts_with("Enter adds: Emote Test Drudge 2"));
    type_text(&mut world, p, "Emote Test");
    assert!(line(&mut world, p).starts_with("Enter adds: Emote Test Drudge 2"));
    assert_eq!(also(&mut world, p), "");
}

#[test]
fn add_with_an_empty_box_and_add_selected_take_the_monster_selected() {
    let (mut world, mut plugin) = opened("Selector");
    let p = &mut plugin;
    world.act(p, "AddMonsterRulesDraft");
    assert_eq!(line(&mut world, p), "Select a monster in the world first.");
    near(
        &mut world,
        p,
        &[
            ("Mu-miyah Lord", 39, "Mumiyah", 4.0),
            ("Olthoi Ripper", 1, "Olthoi", 5.0),
        ],
    );
    world.select_object(30);
    world.act(p, "AddMonsterRulesDraft");
    world.select_object(31);
    type_text(&mut world, p, "snow");
    world.act(p, "AddSelectedToMonsterRules");
    assert_eq!(
        specs(&mut world, p),
        ["DEFAULT", "Mu\\-miyah Lord", "Olthoi Ripper"]
    );
    assert_eq!(also(&mut world, p), "Added Olthoi Ripper.");
    assert!(line(&mut world, p).starts_with("Enter adds: Snow Tusker"));
    assert_eq!(world.ui_text(p, "MonsterRulesDraft"), "snow");
}

#[test]
fn a_monster_already_listed_is_said_to_be_and_not_added() {
    let (mut world, mut plugin) = opened("Twice");
    let p = &mut plugin;
    // Spelled without the escapes the box writes.
    world.act_text(p, "SetMonsterExpressionDraft", "mu-miyah lord");
    world.act(p, "AddMonsterRule");
    type_text(&mut world, p, "mu-miyah");
    assert_eq!(line(&mut world, p), "Mu-miyah Lord is already listed.");
    enter(&mut world, p, "mu-miyah");
    assert_eq!(specs(&mut world, p), ["DEFAULT", "mu-miyah lord"]);
    assert_eq!(world.ui_text(p, "MonsterRulesDraft"), "mu-miyah");
    assert_eq!(
        world.ui_text(p, "MonsterRuleTitle"),
        "mu-miyah lord",
        "the rule that lists it is chosen"
    );
    add_as_typed(&mut world, p, "default");
    assert_eq!(line(&mut world, p), "Everything else is already listed.");
}

#[test]
fn a_species_met_is_offered_as_the_second_match() {
    let (mut world, mut plugin) = opened("Species");
    let p = &mut plugin;
    type_text(&mut world, p, "tus");
    assert!(
        !world
            .ui_text(p, "MonsterRulesAlsoText")
            .contains("every Tusker"),
        "no word is guessed"
    );
    near(&mut world, p, &[("Snow Tusker", 8, "Tusker", 9.0)]);
    assert!(
        world
            .ui_text(p, "MonsterRulesAlsoText")
            .starts_with("Also: every Tusker")
    );
    world.act(p, "NextMonsterSuggestion");
    assert_eq!(
        line(&mut world, p),
        "Enter adds: every Tusker \u{B7} weak to cold, bludgeon"
    );
    world.act_text(p, "SubmitMonsterRulesDraft", "tus");
    assert_eq!(specs(&mut world, p), ["DEFAULT", "species==Tusker"]);
    assert_eq!(shown(&mut world, p), ["every Tusker", "Everything else"]);
}

#[test]
fn the_monsters_near_come_first_and_do_not_change_the_choice_made() {
    let (mut world, mut plugin) = opened("Neighbour");
    let p = &mut plugin;
    type_text(&mut world, p, "tusker");
    assert!(line(&mut world, p).starts_with("Enter adds: Tusker Guard"));
    near(&mut world, p, &[("Tusker Slave", 0, "", 9.0)]);
    assert!(
        line(&mut world, p).starts_with("Enter adds: Tusker Guard"),
        "what Enter adds does not change under the player"
    );
    type_text(&mut world, p, "tuske");
    assert!(line(&mut world, p).starts_with("Enter adds: Tusker Slave"));
}

#[test]
fn without_a_monster_list_enter_adds_nothing_and_add_still_works() {
    let mut world = World::with_character("Offline");
    let mut plugin = world.enable();
    let p = &mut plugin;
    world.act(p, "OpenMonsterRules");
    type_text(&mut world, p, "range>5");
    assert_eq!(
        line(&mut world, p),
        "Monster list not downloaded yet. Add uses your text as typed."
    );
    enter(&mut world, p, "range>5");
    assert_eq!(specs(&mut world, p), ["DEFAULT"]);
    assert_eq!(
        line(&mut world, p),
        "The monster list is not downloaded yet. Nothing was added."
    );
    world.act(p, "AddMonsterRulesDraft");
    assert_eq!(specs(&mut world, p), ["DEFAULT", "range>5"]);
    add_as_typed(&mut world, p, "No Such Monster");
    assert_eq!(world.ui_list(p, "MonsterRulesMarks"), ["", "", ""]);
}

#[test]
fn a_database_downloaded_meanwhile_is_searched() {
    let mut world = World::with_character("Updater");
    world.fake.clock.utc_unix_ms = 1_790_000_000_000;
    world.set_reply::<calls::NetHttpRequest>(&Ok(41));
    let before = [MONSTERS[3]];
    world.profiles.insert(FILE_NAME, &database(&before));
    let mut plugin = world.enable();
    let p = &mut plugin;
    add_as_typed(&mut world, p, "Olthoi Ripper");
    type_text(&mut world, p, "tusker");
    assert!(line(&mut world, p).starts_with("Enter adds: Tusker Guard"));
    assert_eq!(world.ui_list(p, "MonsterRulesMarks"), ["?", ""]);

    world.ticks(p, 5);
    let after = [("Olthoi Ripper", 1, 10), ("Tusker Redeemer", 8, 250)];
    let downloaded = database(&after).replace("\ni\n7\n", "\ni\n8\n");
    world.send(
        p,
        Event::Net(NetEvent::HttpCompleted(HttpReply {
            handle: 41,
            status: 200,
            reason: "OK".to_owned(),
            body: downloaded.into_bytes(),
            ..HttpReply::default()
        })),
    );
    world.ticks(p, 30);
    assert!(line(&mut world, p).starts_with("Enter adds: Tusker Redeemer"));
    assert_eq!(world.ui_list(p, "MonsterRulesMarks"), ["", ""]);
}

#[test]
fn the_nearby_menu_lists_the_unlisted_nearest_first_and_adds_one() {
    let (mut world, mut plugin) = opened("Scout");
    let p = &mut plugin;
    assert_eq!(world.ui_text(p, "MonsterRulesNearbyCaption"), "None nearby");
    assert!(!world.ui_bool(p, "MonsterRulesHasNearby"));
    add_as_typed(&mut world, p, "olthoi slasher");
    add_as_typed(&mut world, p, "species==Tusker");
    near(
        &mut world,
        p,
        &[
            ("Mu-miyah Lord", 39, "Mumiyah", 4.0),
            ("Snow Tusker", 8, "Tusker", 9.0),
            ("Olthoi Slasher", 1, "Olthoi", 2.0),
            ("Snow Tusker", 8, "Tusker", 3.0),
        ],
    );
    assert_eq!(
        world.ui_list(p, "MonsterRulesNearbyNames"),
        ["Snow Tusker", "Mu-miyah Lord"],
        "only a plain name lists a monster"
    );
    assert_eq!(world.ui_text(p, "MonsterRulesNearbyCaption"), "Nearby (2)");
    world.act_text(p, "AddNearbyToMonsterRules", "Mu-miyah Lord");
    assert_eq!(specs(&mut world, p).last().unwrap(), "Mu\\-miyah Lord");
    assert_eq!(world.ui_list(p, "MonsterRulesNearbyNames"), ["Snow Tusker"]);
}

#[test]
fn the_nearby_are_read_only_while_the_window_is_shown_and_twice_a_second() {
    let mut world = World::with_character("Watcher");
    let mut plugin = world.enable();
    let reads = |world: &World| world.requests::<calls::CombatHostileTargets>().len();
    // A tick of a test is a sixtieth of a second.
    world.ticks(&mut plugin, 120);
    assert_eq!(reads(&world), 0, "hidden");
    world.act(&mut plugin, "OpenMonsterRules");
    world.ticks(&mut plugin, 120);
    assert!((3..=4).contains(&reads(&world)), "{} shown", reads(&world));
}

// ── The list ────────────────────────────────────────────────────────────

/// Four rules, DEFAULT first in the file.
fn listed(name: &str) -> (World, MossTank) {
    let (mut world, mut plugin) = opened(name);
    for spec in ["Snow Tusker", "Olthoi Ripper", "Tusker Guard"] {
        add_as_typed(&mut world, &mut plugin, spec);
    }
    (world, plugin)
}

#[test]
fn default_is_shown_last_and_stays_where_it_is() {
    let (mut world, mut plugin) = listed("Lister");
    let p = &mut plugin;
    assert_eq!(
        shown(&mut world, p),
        [
            "Snow Tusker",
            "Olthoi Ripper",
            "Tusker Guard",
            "Everything else"
        ]
    );
    assert_eq!(
        specs(&mut world, p),
        ["DEFAULT", "Snow Tusker", "Olthoi Ripper", "Tusker Guard"]
    );
    // A click chooses the rule shown there, and only chooses it.
    world.act_int(p, "SelectMonsterRulesRow", 3);
    assert_eq!(world.ui_text(p, "MonsterRuleTitle"), "Everything else");
    assert_eq!(
        world.ui_text(p, "MonsterRuleNote"),
        "Used for every monster no other rule matches."
    );
    world.act_int(p, "SelectMonsterRulesRow", 1);
    assert_eq!(world.ui_text(p, "MonsterRuleTitle"), "Olthoi Ripper");
    world.act_text(p, "SetMonsterRuleDamage", "Fire");
    assert_eq!(
        world.ui_list(p, "MonsterRulesDamages"),
        ["Automatic", "Fire", "Automatic", "Automatic"]
    );
    assert_eq!(
        world.ui_list(p, "MonsterDamageColumn"),
        ["Auto", "Auto", "Fire", "Auto"]
    );
    assert_eq!(specs(&mut world, p).len(), 4);
}

#[test]
fn delete_is_undone_at_its_place_once() {
    let (mut world, mut plugin) = listed("Deleter");
    let p = &mut plugin;
    assert!(!world.ui_bool(p, "MonsterRulesCanUndo"));
    assert_eq!(
        world.ui_text(p, "MonsterRulesUndoHint"),
        "No rule was deleted in this window yet."
    );
    world.act_int(p, "SelectMonsterRulesRow", 1);
    world.act_text(p, "SetMonsterRuleDamage", "Fire");
    world.act(p, DELETE);
    assert_eq!(
        specs(&mut world, p),
        ["DEFAULT", "Snow Tusker", "Tusker Guard"]
    );
    assert_eq!(
        line(&mut world, p),
        "Deleted Olthoi Ripper. Undo delete puts it back."
    );
    assert_eq!(
        world.ui_text(p, "MonsterRuleTitle"),
        "Tusker Guard",
        "the rule now in its place is chosen"
    );
    assert!(world.ui_bool(p, "MonsterRulesCanUndo"));
    assert_eq!(
        world.ui_text(p, "MonsterRulesUndoHint"),
        "Put Olthoi Ripper back in its place."
    );
    // Whatever rule is chosen meanwhile.
    on_rule(&mut world, p, 2, UNDO);
    assert_eq!(
        specs(&mut world, p),
        ["DEFAULT", "Snow Tusker", "Olthoi Ripper", "Tusker Guard"]
    );
    assert_eq!(
        world.ui_list(p, "MonsterDamageColumn")[2],
        "Fire",
        "with what it did"
    );
    assert_eq!(world.ui_text(p, "MonsterRuleTitle"), "Olthoi Ripper");
    assert!(!world.ui_bool(p, "MonsterRulesCanUndo"));
    world.act(p, UNDO);
    assert_eq!(specs(&mut world, p).len(), 4);
}

/// Deleting the last of the named rules chooses the one before it, not
/// "Everything else", so Delete can be pressed again.
#[test]
fn after_a_delete_a_neighbour_is_chosen() {
    let (mut world, mut plugin) = listed("Neighbours");
    let p = &mut plugin;
    let title = |world: &mut World, p: &mut MossTank| world.ui_text(p, "MonsterRuleTitle");
    on_rule(&mut world, p, 2, DELETE);
    assert_eq!(title(&mut world, p), "Olthoi Ripper");
    world.act_int(p, "SelectMonsterRulesRow", 0);
    world.act(p, DELETE);
    assert_eq!(title(&mut world, p), "Olthoi Ripper");
    world.act(p, DELETE);
    assert_eq!(title(&mut world, p), "Everything else");
    assert_eq!(specs(&mut world, p), ["DEFAULT"]);
}

#[test]
fn undo_ends_when_the_profile_changes_or_the_session_ends() {
    let (mut world, mut plugin) = listed("Changer");
    let p = &mut plugin;
    on_rule(&mut world, p, 0, DELETE);
    world.act(p, "ClearProfile");
    assert!(!world.ui_bool(p, "MonsterRulesCanUndo"));
    world.act(p, UNDO);
    assert!(!shown(&mut world, p).contains(&"Snow Tusker".to_owned()));

    let (mut world, mut plugin) = listed("Leaver");
    let p = &mut plugin;
    world.ticks(p, 2);
    on_rule(&mut world, p, 0, DELETE);
    world.fake.character = None;
    world.ticks(p, 2);
    assert!(!world.ui_bool(p, "MonsterRulesCanUndo"));
}

/// What was deleted comes back as it was, also beside another rule for the
/// same monster: undo never drops it.
#[test]
fn undo_puts_back_a_rule_that_is_listed_twice() {
    let (mut world, mut plugin) = with_rows(
        "Doubles",
        &[("Olthoi", -1, 0), ("Drudge", -1, 0), ("olthoi", -1, 0)],
    );
    let p = &mut plugin;
    let before = specs(&mut world, p);
    on_rule(&mut world, p, 0, DELETE);
    world.act(p, UNDO);
    assert_eq!(specs(&mut world, p), before);
    assert_eq!(line(&mut world, p), "Put back Olthoi.");
    assert!(!world.ui_bool(p, "MonsterRulesCanUndo"));
    // Also when it was added again meanwhile.
    on_rule(&mut world, p, 1, DELETE);
    add_as_typed(&mut world, p, "drudge");
    world.act(p, UNDO);
    assert_eq!(
        specs(&mut world, p),
        ["Olthoi", "Drudge", "olthoi", "<DEFAULT>", "drudge"]
    );
    assert_eq!(world.ui_text(p, "MonsterRuleTitle"), "Drudge");
}

/// The place to put a rule back to follows what the Monsters page does to
/// the list meanwhile.
#[test]
fn undo_finds_the_place_again_after_the_other_page_deleted_a_rule() {
    let rows = [("a", -1, 0), ("b", -1, 0), ("c", -1, 0), ("name#c", -1, 0)];
    let (mut world, mut plugin) = with_rows("Places", &rows);
    let p = &mut plugin;
    on_rule(&mut world, p, 2, DELETE);
    world.act_int(p, "DeleteMonsterRuleAt", 0);
    world.act(p, UNDO);
    assert_eq!(specs(&mut world, p), ["b", "c", "name#c", "<DEFAULT>"]);
    // One below it does not move it.
    on_rule(&mut world, p, 0, DELETE);
    world.act_int(p, "DeleteMonsterRuleAt", 1);
    world.act(p, UNDO);
    assert_eq!(specs(&mut world, p), ["b", "c", "<DEFAULT>"]);
}

/// The last rule is chosen and the Monsters page deletes it: the choice goes
/// to a rule that is there, and does not jump to one added later.
#[test]
fn the_choice_does_not_jump_to_a_rule_added_after_the_chosen_one_was_deleted() {
    let (mut world, mut plugin) = listed("Jumper");
    let p = &mut plugin;
    world.act_int(p, "SelectMonsterRulesRow", 2);
    assert_eq!(world.ui_text(p, "MonsterRuleTitle"), "Tusker Guard");
    world.act_int(p, "DeleteMonsterRuleAt", 3);
    assert_eq!(world.ui_text(p, "MonsterRuleTitle"), "Olthoi Ripper");
    world.act_text(p, "SetMonsterExpressionDraft", "drudge");
    world.act(p, "AddMonsterRule");
    assert_eq!(world.ui_text(p, "MonsterRuleTitle"), "Olthoi Ripper");
    world.act(p, "ToggleMonsterRuleImperil");
    assert_eq!(
        world.ui_bools(p, "MonsterImperilColumn"),
        [false, false, true, false]
    );
}

#[test]
fn rules_move_among_themselves_and_everything_else_does_not() {
    let (mut world, mut plugin) = listed("Mover");
    let p = &mut plugin;
    on_rule(&mut world, p, 2, MOVE_UP);
    assert_eq!(
        specs(&mut world, p),
        ["DEFAULT", "Snow Tusker", "Tusker Guard", "Olthoi Ripper"]
    );
    assert_eq!(
        world.ui_text(p, "MonsterRuleTitle"),
        "Tusker Guard",
        "the choice goes with the rule"
    );
    assert_eq!(world.ui_int(p, "SelectedMonsterRulesRow"), 1);
    // So pressing it again moves the same rule on.
    world.act(p, MOVE_UP);
    assert_eq!(
        specs(&mut world, p),
        ["DEFAULT", "Tusker Guard", "Snow Tusker", "Olthoi Ripper"]
    );
    on_rule(&mut world, p, 1, MOVE_DOWN);
    assert_eq!(
        specs(&mut world, p),
        ["DEFAULT", "Tusker Guard", "Olthoi Ripper", "Snow Tusker"]
    );
}

#[test]
fn a_button_that_cannot_act_is_off_and_says_why() {
    let (mut world, mut plugin) = listed("Presser");
    let p = &mut plugin;
    for (row, expected) in [
        (0, [true, false, false, true]),
        (1, [true, false, true, true]),
        (2, [true, false, true, false]),
        (3, [false, false, false, false]),
    ] {
        world.act_int(p, "SelectMonsterRulesRow", row);
        assert_eq!(can_press(&mut world, p), expected, "row {row}");
    }
    let before = specs(&mut world, p);
    for (row, button, hint, why) in [
        (
            0,
            MOVE_UP,
            "MonsterRuleMoveUpHint",
            "Snow Tusker is already first.",
        ),
        (
            2,
            MOVE_DOWN,
            "MonsterRuleMoveDownHint",
            "Tusker Guard is already last.",
        ),
        (
            3,
            MOVE_UP,
            "MonsterRuleMoveUpHint",
            "Everything else is always last.",
        ),
        (
            3,
            MOVE_DOWN,
            "MonsterRuleMoveDownHint",
            "Everything else is always last.",
        ),
        (
            3,
            DELETE,
            "MonsterRuleDeleteHint",
            "Everything else cannot be deleted.",
        ),
    ] {
        on_rule(&mut world, p, row, button);
        assert_eq!(specs(&mut world, p), before, "{why}");
        assert_eq!(world.ui_text(p, hint), why);
    }
    world.act_int(p, "SelectMonsterRulesRow", 1);
    assert_eq!(
        world.ui_text(p, "MonsterRuleDeleteHint"),
        "Delete the rule for Olthoi Ripper."
    );
}

/// A character with a settings profile whose rules are these (name, weapon
/// and off hand as the file has them), DEFAULT last, and the window open.
fn with_rows(name: &str, rules: &[(&str, i32, i32)]) -> (World, MossTank) {
    use mosstank_formats::usd::VtankCell;
    let mut database = mosstank_settings::defaults::create();
    let table = database.find_mut("MyMonsters").unwrap();
    let default = table.rows[0].clone();
    table.rows = rules
        .iter()
        .map(|&(spec, weapon, offhand)| {
            let mut row = default.clone();
            row.cells[0] = VtankCell::string(spec);
            row.cells[3] = VtankCell::int(weapon);
            row.cells[19] = VtankCell::int(offhand);
            row
        })
        .chain([default.clone()])
        .collect();
    let mut world = World::with_character(name);
    world.profiles.insert(FILE_NAME, &self::database(&MONSTERS));
    world
        .profiles
        .insert("mosstank/profiles/Rows.usd", &database.render());
    let mut plugin = world.enable();
    world.act(&mut plugin, "OpenMonsterRules");
    world.vt(&mut plugin, "settings load Rows");
    world.ticks(&mut plugin, 5);
    (world, plugin)
}

/// The weapon and the off hand of the rule in this row of the file, after
/// the plugin was stopped and started again.
fn saved(world: &mut World, plugin: &mut MossTank, row: usize) -> (i32, i32) {
    world.disable(plugin);
    let text = world
        .profiles
        .get("mosstank/profiles/Rows.usd")
        .expect("the profile");
    let database = mosstank_formats::usd::VtankDatabase::parse(text).unwrap();
    let cells = &database.find("MyMonsters").unwrap().rows[row].cells;
    let saved = (cells[3].as_int().unwrap(), cells[19].as_int().unwrap());
    *plugin = world.enable();
    world.act(plugin, "OpenMonsterRules");
    world.ticks(plugin, 5);
    saved
}

// A profile whose DEFAULT row stands between two rules.
#[test]
fn rules_move_past_a_default_row_that_keeps_its_place() {
    let mut database = mosstank_settings::defaults::create();
    let table = database.find_mut("MyMonsters").unwrap();
    let default = table.rows[0].clone();
    let named = |name: &str| {
        let mut row = default.clone();
        row.cells[0] = mosstank_formats::usd::VtankCell::string(name);
        row
    };
    table.rows = vec![
        named("Snow Tusker"),
        default.clone(),
        named("Olthoi Ripper"),
    ];
    let mut world = World::with_character("Between");
    world
        .profiles
        .insert("mosstank/profiles/Between.usd", &database.render());
    let mut plugin = world.enable();
    let p = &mut plugin;
    world.vt(p, "settings load Between");
    world.ticks(p, 5);
    assert_eq!(
        specs(&mut world, p),
        ["Snow Tusker", "<DEFAULT>", "Olthoi Ripper"]
    );
    assert_eq!(
        shown(&mut world, p),
        ["Snow Tusker", "Olthoi Ripper", "Everything else"]
    );
    on_rule(&mut world, p, 0, MOVE_DOWN);
    assert_eq!(
        specs(&mut world, p),
        ["Olthoi Ripper", "<DEFAULT>", "Snow Tusker"]
    );
    on_rule(&mut world, p, 1, DELETE);
    assert_eq!(specs(&mut world, p), ["Olthoi Ripper", "<DEFAULT>"]);
    on_rule(&mut world, p, 0, UNDO);
    assert_eq!(
        specs(&mut world, p),
        ["Olthoi Ripper", "<DEFAULT>", "Snow Tusker"]
    );
}

#[test]
fn an_edit_in_either_window_shows_in_the_other() {
    let (mut world, mut plugin) = listed("Both");
    let p = &mut plugin;
    world.act_int(p, "SelectMonsterRulesRow", 1);
    world.act(p, "ToggleMonsterRuleImperil");
    assert_eq!(
        world.ui_bools(p, "MonsterImperilColumn"),
        [false, false, true, false]
    );
    world.act_int(p, "CycleMonsterPriorityAt", 2);
    assert_eq!(world.ui_text(p, "MonsterRulePriority"), "2");
    // The page's click on a name deletes; the choice stays on its rule.
    world.act_int(p, "DeleteMonsterRuleAt", 1);
    assert_eq!(world.ui_text(p, "MonsterRuleTitle"), "Olthoi Ripper");
    assert_eq!(world.ui_int(p, "SelectedMonsterRulesRow"), 0);
    world.act_int(p, "MoveMonsterRuleDownAt", 1);
    assert_eq!(world.ui_text(p, "MonsterRuleTitle"), "Olthoi Ripper");
    assert_eq!(world.ui_int(p, "SelectedMonsterRulesRow"), 1);
    world.act_text(p, "SetMonsterExpressionDraft", "drudge");
    world.act(p, "AddMonsterRule");
    assert_eq!(
        shown(&mut world, p),
        ["Tusker Guard", "Olthoi Ripper", "drudge", "Everything else"]
    );
}

// ── The chosen rule ─────────────────────────────────────────────────────

#[test]
fn every_switch_turns_its_own_column_on_and_off() {
    let (mut world, mut plugin) = listed("Switcher");
    let p = &mut plugin;
    world.act_int(p, "SelectMonsterRulesRow", 1);
    for name in [
        "Attack",
        "Streak",
        "Ring",
        "Imperil",
        "Vulnerability",
        "Yield",
        "Fester",
        "Broadside",
        "GravityWell",
        "Weakening",
        "Festering",
        "Corruption",
        "Destructive",
        "Corrosion",
    ] {
        let column = format!("Monster{name}Column");
        let (value, toggle) = (
            format!("MonsterRule{name}"),
            format!("ToggleMonsterRule{name}"),
        );
        let before = world.ui_bools(p, &column);
        assert_eq!(world.ui_bool(p, &value), before[2], "{name}");
        world.act(p, &toggle);
        let mut expected = before.clone();
        expected[2] = !before[2];
        assert_eq!(world.ui_bools(p, &column), expected, "{name}");
        assert_eq!(world.ui_bool(p, &value), expected[2], "{name}");
        world.act(p, &toggle);
        assert_eq!(world.ui_bools(p, &column), before, "{name}");
    }
}

#[test]
fn the_menus_offer_what_the_grid_cycles_through_in_words() {
    let (mut world, mut plugin) = listed("Menus");
    let p = &mut plugin;
    world.act_int(p, "SelectMonsterRulesRow", 0);
    for (value, names, set, column, cycle) in [
        (
            "MonsterRuleDamage",
            "MonsterRuleDamageNames",
            "SetMonsterRuleDamage",
            "MonsterDamageColumn",
            "CycleMonsterDamageAt",
        ),
        (
            "MonsterRuleExtraVulnerability",
            "MonsterRuleExtraVulnerabilityNames",
            "SetMonsterRuleExtraVulnerability",
            "MonsterExtraVulnColumn",
            "CycleMonsterExtraVulnerabilityAt",
        ),
        (
            "MonsterRulePetDamage",
            "MonsterRulePetDamageNames",
            "SetMonsterRulePetDamage",
            "MonsterPetDamageColumn",
            "CycleMonsterPetDamageAt",
        ),
        (
            "MonsterRulePriority",
            "MonsterRulePriorityNames",
            "SetMonsterRulePriority",
            "MonsterPriorityColumn",
            "CycleMonsterPriorityAt",
        ),
    ] {
        let offered = world.ui_list(p, names);
        // Every value the cell cycles through is one of the menu's.
        let mut cycled = Vec::new();
        for _ in 0..offered.len() {
            cycled.push((world.ui_list(p, column)[1].clone(), world.ui_text(p, value)));
            world.act_int(p, cycle, 1);
        }
        assert_eq!(cycled[0].0, world.ui_list(p, column)[1], "{column}");
        for (cell, words) in &cycled {
            assert!(offered.contains(words), "{column}: {words}");
            // And picking it sets the cell.
            world.act_text(p, set, words);
            assert_eq!(&world.ui_list(p, column)[1], cell, "{set} {words}");
            assert_eq!(&world.ui_text(p, value), words);
        }
        world.act_text(p, set, "nothing it offers");
        assert_eq!(world.ui_list(p, column)[1], cycled.last().unwrap().0);
    }
}

#[test]
fn the_weapon_and_off_hand_menus_offer_the_items_page() {
    let (mut world, mut plugin) = listed("Armed");
    let p = &mut plugin;
    world.act_int(p, "SelectMonsterRulesRow", 0);
    assert_eq!(
        world.ui_list(p, "MonsterRuleWeaponNames"),
        ["Automatic", "None (use a wand)"],
        "an empty Items page"
    );
    world.own_items(vec![
        item(10, "Fire Sword", 1),
        item(11, "Fire Sword", 1),
        item(12, "Ice Axe", 1),
    ]);
    for id in [10, 11, 12] {
        world.select_object(id);
        world.act(p, "AddSelectedItem");
    }
    assert_eq!(
        world.ui_list(p, "MonsterRuleWeaponNames"),
        [
            "Automatic",
            "None (use a wand)",
            "Fire Sword",
            "Fire Sword (2)",
            "Ice Axe"
        ],
        "two items of one name can be told apart"
    );
    assert_eq!(
        world.ui_list(p, "MonsterRuleOffhandNames"),
        [
            "Automatic",
            "Automatic shield",
            "Automatic weapon",
            "Empty",
            "Fire Sword",
            "Fire Sword (2)",
            "Ice Axe"
        ]
    );
    assert_eq!(world.ui_text(p, "MonsterRuleWeapon"), "Automatic");
    world.act_text(p, "SetMonsterRuleWeapon", "Ice Axe");
    world.act_text(p, "SetMonsterRuleOffhand", "Fire Sword (2)");
    assert_eq!(world.ui_text(p, "MonsterRuleWeapon"), "Ice Axe");
    assert_eq!(world.ui_text(p, "MonsterRuleOffhand"), "Fire Sword (2)");
    assert_eq!(world.ui_list(p, "MonsterWeaponColumn")[1], "Ice Axe");
    assert_eq!(world.ui_list(p, "MonsterOffhandColumn")[1], "Fire Sword");
    world.act_text(p, "SetMonsterRuleWeapon", "Automatic");
    assert_eq!(world.ui_list(p, "MonsterWeaponColumn")[1], "<AUTO>");
}

/// A summoning essence on the Items page is held in no hand: the weapon and
/// off hand menus pass it over and still offer the weapons.
#[test]
fn the_weapon_and_off_hand_menus_leave_out_summoning_essences() {
    let (mut world, mut plugin) = listed("Summoner");
    let p = &mut plugin;
    world.act_int(p, "SelectMonsterRulesRow", 0);
    let essence = ac_plugin_abi::items::InventoryItem {
        pet_class: 1,
        ..item(20, "Acid K'nath Essence (180)", 0x80)
    };
    world.own_items(vec![item(10, "Fire Sword", 1), essence]);
    for id in [10, 20] {
        world.select_object(id);
        world.act(p, "AddSelectedItem");
    }
    let names = world.ui_list(p, "ItemNameColumn");
    assert!(
        names.iter().any(|name| name.starts_with("Acid K'nath")),
        "the essence is on the Items page: {names:?}"
    );
    assert_eq!(
        world.ui_list(p, "MonsterRuleWeaponNames"),
        ["Automatic", "None (use a wand)", "Fire Sword"]
    );
    assert_eq!(
        world.ui_list(p, "MonsterRuleOffhandNames"),
        [
            "Automatic",
            "Automatic shield",
            "Automatic weapon",
            "Empty",
            "Fire Sword"
        ]
    );
}

/// A rule that already holds an essence says what it is, not that it is
/// missing from the Items page.
#[test]
fn a_rule_that_holds_a_summoning_essence_says_so() {
    let (mut world, mut plugin) = with_rows("Old Summoner", &[("Snow Tusker", 20, 0)]);
    let p = &mut plugin;
    let essence = ac_plugin_abi::items::InventoryItem {
        pet_class: 1,
        ..item(20, "Acid K'nath Essence (180)", 0x80)
    };
    world.own_items(vec![essence]);
    world.select_object(20);
    world.act(p, "AddSelectedItem");
    world.act_int(p, "SelectMonsterRulesRow", 0);
    assert_eq!(
        world.ui_text(p, "MonsterRuleWeapon"),
        "Acid K'nath Essence (180) (a summoning essence)"
    );
}

/// The server numbers what a character carries from 0x80000000 up, so in the
/// file's signed numbers those items are negative.
#[test]
fn a_weapon_and_an_off_hand_set_back_to_automatic_stay_so_after_a_reload() {
    const AXE: u32 = 0x8000_1234;
    const DAGGER: u32 = 0x8000_1235;
    let (mut world, mut plugin) = with_rows("Resetter", &[("Snow Tusker", -1, 0)]);
    let p = &mut plugin;
    world.own_items(vec![item(AXE, "Ice Axe", 1), item(DAGGER, "Dagger", 1)]);
    for id in [AXE, DAGGER] {
        world.select_object(id);
        world.act(p, "AddSelectedItem");
    }
    world.act_int(p, "SelectMonsterRulesRow", 0);
    world.act_text(p, "SetMonsterRuleWeapon", "Ice Axe");
    world.act_text(p, "SetMonsterRuleOffhand", "Dagger");
    assert_eq!(
        saved(&mut world, p, 0),
        (AXE.cast_signed(), DAGGER.cast_signed())
    );
    world.act_int(p, "SelectMonsterRulesRow", 0);
    assert_eq!(world.ui_text(p, "MonsterRuleWeapon"), "Ice Axe");
    world.act_text(p, "SetMonsterRuleWeapon", "Automatic");
    world.act_text(p, "SetMonsterRuleOffhand", "Automatic");
    assert_eq!(saved(&mut world, p, 0), (-1, 0));
    world.act_int(p, "SelectMonsterRulesRow", 0);
    assert_eq!(world.ui_text(p, "MonsterRuleWeapon"), "Automatic");
    assert_eq!(world.ui_text(p, "MonsterRuleOffhand"), "Automatic");
}

/// VTank's own modes: no weapon, and the off hand's shield, weapon and
/// nothing.
#[test]
fn the_special_weapon_and_off_hand_modes_are_shown_set_and_kept() {
    let rows = [
        ("Snow Tusker", 0, 1),
        ("Tusker Guard", -1, 2),
        ("Olthoi Ripper", -1, 3),
    ];
    let (mut world, mut plugin) = with_rows("Modes", &rows);
    let p = &mut plugin;
    let words = |world: &mut World, p: &mut MossTank, row: i32| {
        world.act_int(p, "SelectMonsterRulesRow", row);
        (
            world.ui_text(p, "MonsterRuleWeapon"),
            world.ui_text(p, "MonsterRuleOffhand"),
        )
    };
    let expected = [
        ("None (use a wand)", "Automatic shield"),
        ("Automatic", "Automatic weapon"),
        ("Automatic", "Empty"),
    ];
    for (row, (weapon, offhand)) in (0..).zip(expected) {
        assert_eq!(
            words(&mut world, p, row),
            (weapon.to_owned(), offhand.to_owned())
        );
    }
    // The Monsters page tells the modes apart too (issue #87).
    assert_eq!(
        world.ui_list(p, "MonsterWeaponColumn"),
        ["<WAND>", "<AUTO>", "<AUTO>", "<AUTO>"]
    );
    assert_eq!(
        world.ui_list(p, "MonsterOffhandColumn"),
        ["<SHIELD>", "<WEAPON>", "<NONE>", "<AUTO>"]
    );
    // So does its summary of the DEFAULT rule, the last row.
    assert_eq!(
        world.ui_text(p, "MonsterEquipmentText"),
        "Weapon <AUTO>   Offhand <AUTO>"
    );
    world.act_int(p, "SelectMonsterRulesRow", 3);
    world.act_text(p, "SetMonsterRuleWeapon", "None (use a wand)");
    world.act_text(p, "SetMonsterRuleOffhand", "Automatic shield");
    assert_eq!(
        world.ui_text(p, "MonsterEquipmentText"),
        "Weapon <WAND>   Offhand <SHIELD>"
    );
    // An edit of something else leaves them alone.
    world.act_int(p, "SelectMonsterRulesRow", 0);
    world.act(p, "ToggleMonsterRuleImperil");
    world.act_text(p, "SetMonsterRuleDamage", "Cold");
    assert_eq!(saved(&mut world, p, 0), (0, 1));
    world.act_int(p, "SelectMonsterRulesRow", 0);
    assert!(world.ui_bool(p, "MonsterRuleImperil"));
    // Automatic really is, and each mode can be picked.
    world.act_text(p, "SetMonsterRuleWeapon", "Automatic");
    world.act_text(p, "SetMonsterRuleOffhand", "Automatic");
    assert_eq!(saved(&mut world, p, 0), (-1, 0));
    for (word, value) in [
        ("Automatic shield", 1),
        ("Automatic weapon", 2),
        ("Empty", 3),
    ] {
        world.act_int(p, "SelectMonsterRulesRow", 0);
        world.act_text(p, "SetMonsterRuleWeapon", "None (use a wand)");
        world.act_text(p, "SetMonsterRuleOffhand", word);
        assert_eq!(world.ui_text(p, "MonsterRuleOffhand"), word);
        assert_eq!(saved(&mut world, p, 0), (0, value), "{word}");
    }
}

/// A blank name counts as one more row for everything else, and only the
/// first such row is ever used; a rule that cannot be read never is.
#[test]
fn a_blank_and_a_broken_rule_are_marked_and_say_why() {
    let rows = [
        ("<DEFAULT>", -1, 0),
        ("  ", -1, 0),
        ("species==", -1, 0),
        ("Snow Tusker", -1, 0),
    ];
    let (mut world, mut plugin) = with_rows("Blank", &rows);
    let p = &mut plugin;
    assert_eq!(
        shown(&mut world, p),
        [
            "species==",
            "Snow Tusker",
            "Everything else",
            "Everything else",
            "Everything else"
        ]
    );
    assert_eq!(
        world.ui_list(p, "MonsterRulesMarks"),
        ["!", "", "", "!", "!"]
    );
    let note = |world: &mut World, p: &mut MossTank, row: i32| {
        world.act_int(p, "SelectMonsterRulesRow", row);
        world.ui_text(p, "MonsterRuleNote")
    };
    assert_eq!(
        note(&mut world, p, 0),
        "Never used: this expression cannot be read."
    );
    assert_eq!(
        note(&mut world, p, 2),
        "Used for every monster no other rule matches."
    );
    for row in [3, 4] {
        assert_eq!(
            note(&mut world, p, row),
            "Never used: the rule for everything else above it is."
        );
    }
    // They can be changed, and the broken one deleted and put back.
    world.act_int(p, "SelectMonsterRulesRow", 0);
    world.act(p, "ToggleMonsterRuleImperil");
    let before = specs(&mut world, p);
    world.act(p, DELETE);
    assert_eq!(specs(&mut world, p).len(), 4);
    world.act(p, UNDO);
    assert_eq!(specs(&mut world, p), before);
    assert!(world.ui_bool(p, "MonsterRuleImperil"));
}

#[test]
fn a_rule_never_used_is_red_and_names_the_rule_that_hides_it() {
    let (mut world, mut plugin) = opened("Hidden");
    let p = &mut plugin;
    near(&mut world, p, &[("Olthoi Ripper", 1, "Olthoi", 9.0)]);
    for spec in [
        "species==Tusker && range<5",
        "species==olthoi",
        "Olthoi Slasher",
        "Snow Tusker",
    ] {
        add_as_typed(&mut world, p, spec);
    }
    assert_eq!(
        world.ui_list(p, "MonsterRulesMarks"),
        ["", "", "!", "", ""],
        "a rule that reads the range is never blamed"
    );
    let colors = world.ui_uints(p, "MonsterRulesNameColors");
    assert_ne!(colors[2], colors[0]);
    assert_eq!(colors[3], colors[0]);
    world.act_int(p, "SelectMonsterRulesRow", 2);
    assert_eq!(
        world.ui_text(p, "MonsterRuleNote"),
        "Never used: every olthoi, above it, always matches first."
    );
    // Moved above it, it is used.
    on_rule(&mut world, p, 2, MOVE_UP);
    assert_eq!(world.ui_list(p, "MonsterRulesMarks"), ["", "", "", "", ""]);
    assert_eq!(
        world.ui_text(p, "MonsterRuleNote"),
        "Olthoi \u{B7} 2,000 health"
    );
    world.act_int(p, "SelectMonsterRulesRow", 0);
    assert_eq!(
        world.ui_text(p, "MonsterRuleNote"),
        "Used when species==Tusker && range<5"
    );
}

// Regexes are dear to compile, so one is compiled at each push: the mark
// follows within some pushes.
#[test]
fn a_rule_hidden_by_the_last_of_many_patterns_is_marked_after_some_pushes() {
    let (mut world, mut plugin) = opened("Patterns");
    let p = &mut plugin;
    for pattern in [
        "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "^snow",
    ] {
        let spec = format!("name#{pattern}.\\*tusker$");
        world.act_text(p, "SetMonsterExpressionDraft", &spec);
        world.act(p, "AddMonsterRule");
    }
    world.act_text(p, "SetMonsterExpressionDraft", "Snow Tusker");
    world.act(p, "AddMonsterRule");
    let marked =
        |world: &mut World, p: &mut MossTank| world.ui_list(p, "MonsterRulesMarks")[12] == "!";
    let reads = (1..20).find(|_| marked(&mut world, p));
    assert_eq!(reads, Some(12), "twelve patterns, one a push");
    assert!(marked(&mut world, p), "and stays");
}

#[test]
fn a_name_the_database_lacks_is_marked_and_kept() {
    let (mut world, mut plugin) = opened("Typo");
    let p = &mut plugin;
    add_as_typed(&mut world, p, "Snow Tuskr");
    assert_eq!(world.ui_list(p, "MonsterRulesMarks"), ["?", ""]);
    assert_eq!(
        world.ui_text(p, "MonsterRuleNote"),
        "Not in the monster list: this rule may never match."
    );
    assert_eq!(specs(&mut world, p), ["DEFAULT", "Snow Tuskr"]);
}

#[test]
fn the_names_take_the_colours_of_the_players_theme() {
    let (mut world, mut plugin) = opened("Painter");
    let p = &mut plugin;
    let color = |r, g, b| Color { r, g, b, a: 255 };
    let theme = |face: &Color, text: &Color, muted: &Color| ThemeInfo {
        palette: Some(ThemePalette {
            background: face.clone(),
            field: face.clone(),
            border: muted.clone(),
            text: text.clone(),
            muted: muted.clone(),
            accent: text.clone(),
            selected: face.clone(),
        }),
        ..ThemeInfo::default()
    };
    add_as_typed(&mut world, p, "Snow Tuskr");
    let mut seen = Vec::new();
    for (face, text, muted) in [
        (color(237, 231, 220), color(42, 37, 32), color(101, 92, 80)),
        (
            color(23, 29, 27),
            color(224, 232, 226),
            color(154, 169, 158),
        ),
    ] {
        world.set_reply::<calls::UiTheme>(&theme(&face, &text, &muted));
        let colors = world.ui_uints(p, "MonsterRulesNameColors");
        assert_eq!(
            colors[1],
            u32::from_be_bytes([255, text.r, text.g, text.b]),
            "everything else, in the theme's text"
        );
        seen.push(colors[0]);
    }
    assert_ne!(seen[0], seen[1], "a mark dark enough for a light theme");
}
