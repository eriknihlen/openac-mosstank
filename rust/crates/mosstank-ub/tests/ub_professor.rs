//! `/ub professor` (UtilityBelt's `Professors`): the command's grammar, the
//! professor it finds, the tell by object id and its repeat, the answers
//! that end a request, the professor's offer, the timeout, the end of the
//! queue and `cancel`.

mod common;

use ac_plugin_abi::ChatLine;
use ac_plugin_abi::world::{Confirmation, ObjectClass};
use common::{Rig, landscape};

const CREATURE: u32 = 0x8000_1234;
const FARTHER_CREATURE: u32 = 0x8000_1235;
const LIFE: u32 = 0x8000_2000;

const CREATURE_NAME: &str = "Professor of Creature Magic";

const USAGE: &str = "[UB] Usage: /ub professor <creature|item|life|war|void> <level>";

/// The character at the origin, the creature professor one map unit east,
/// another one two units east, and the life professor nearby.
fn rig() -> Rig {
    let mut rig = Rig::new().at_heading(0.0);
    rig.host.meta.objects = vec![
        landscape(FARTHER_CREATURE, CREATURE_NAME, ObjectClass::Npc, 0.02),
        landscape(CREATURE, CREATURE_NAME, ObjectClass::Npc, 0.01),
        landscape(LIFE, "Professor of Life Magic", ObjectClass::Npc, 0.01),
    ];
    rig
}

/// One frame of the tools that never own the character.
fn frame(rig: &mut Rig, seconds: f64) {
    rig.with_call(|call, commands| commands.tools_mut().tick_after_prologue(call, seconds));
}

fn tells(rig: &Rig) -> Vec<(u32, String)> {
    rig.host.tells.clone()
}

fn tell(object_id: u32, text: &str) -> (u32, String) {
    (object_id, text.to_owned())
}

/// A tell from the professor, as the server sends it.
fn professor_says(rig: &mut Rig, text: &str) {
    rig.host.meta.add_chat(ChatLine {
        kind: 3,
        log_text_type: 3,
        sender: CREATURE_NAME.to_owned(),
        sender_id: CREATURE,
        text: text.to_owned(),
        ..ChatLine::default()
    });
}

/// A plain server line in the broadcast class.
fn server_says(rig: &mut Rig, text: &str) {
    rig.host.meta.add_chat(ChatLine {
        kind: 4,
        log_text_type: 0,
        text: text.to_owned(),
        ..ChatLine::default()
    });
}

fn confirm(rig: &mut Rig, context_id: u32, kind: i32, text: &str) {
    let confirmation = Confirmation {
        context_id,
        kind,
        text: text.to_owned(),
    };
    rig.with_call(|call, commands| commands.on_confirmation(call, &confirmation));
}

fn running(rig: &Rig) -> bool {
    rig.commands.tools().professor.is_running()
}

fn assert_bad_syntax(rig: &Rig) {
    let messages = rig.messages();
    assert_eq!(
        Some("[UB] Error: Bad command syntax"),
        messages.first().map(String::as_str),
        "{messages:?}"
    );
    assert_eq!(Some(USAGE), messages.get(1).map(String::as_str));
}

// ---- the grammar --------------------------------------------------------

#[test]
fn each_school_and_a_level_is_told_to_its_professor() {
    let mut rig = rig();
    rig.ub("professor creature 1");
    assert_eq!(vec![tell(CREATURE, "level 1")], tells(&rig));
    assert!(running(&rig));
    assert!(rig.messages().is_empty(), "{:?}", rig.messages());

    let mut rig = rig_with_every_school();
    for (school, id) in [
        ("item", 0x8000_3001),
        ("war", 0x8000_3002),
        ("void", 0x8000_3003),
    ] {
        rig.host.tells.clear();
        rig.ub("professor cancel");
        rig.ub(&format!("professor {school} 7"));
        assert_eq!(vec![tell(id, "level 7")], tells(&rig), "{school}");
    }
}

fn rig_with_every_school() -> Rig {
    let mut rig = Rig::new().at_heading(0.0);
    rig.host.meta.objects = vec![
        landscape(
            0x8000_3001,
            "Professor of Item Magic",
            ObjectClass::Npc,
            0.01,
        ),
        landscape(
            0x8000_3002,
            "Professor of War Magic",
            ObjectClass::Npc,
            0.01,
        ),
        landscape(
            0x8000_3003,
            "Professor of Void Magic",
            ObjectClass::Npc,
            0.01,
        ),
    ];
    rig
}

#[test]
fn the_school_is_read_whatever_its_letter_case() {
    let mut rig = rig();
    rig.ub("professor LIFE 4");
    assert_eq!(vec![tell(LIFE, "level 4")], tells(&rig));
}

#[test]
fn a_school_it_does_not_know_is_bad_syntax() {
    let mut rig = rig();
    rig.ub("professor arcane 1");
    assert_bad_syntax(&rig);
    assert!(tells(&rig).is_empty());
    assert!(!running(&rig));
}

#[test]
fn a_level_of_more_than_one_digit_or_not_a_number_is_bad_syntax() {
    for line in [
        "professor creature 10",
        "professor creature x",
        "professor creature -1",
        "professor",
    ] {
        let mut rig = rig();
        rig.ub(line);
        assert_bad_syntax(&rig);
        assert!(tells(&rig).is_empty(), "{line}");
    }
}

/// The level is optional in UtilityBelt's grammar; without one the tell
/// is "level " and the professor is left to answer it.
#[test]
fn a_school_without_a_level_tells_level_and_nothing_after_it() {
    let mut rig = rig();
    rig.ub("professor creature");
    assert_eq!(vec![tell(CREATURE, "level ")], tells(&rig));
}

#[test]
fn help_prints_the_usage_and_the_examples() {
    let mut rig = rig();
    rig.ub("help professor");
    assert_eq!(
        vec![
            USAGE.to_owned(),
            "Description: Attempts to talk to a nearby spell professor to learn a certain school/level of spells".to_owned(),
            "Examples:".to_owned(),
            " /ub professor creature 1".to_owned(),
            "  Attempts to learn level 1 creature spells".to_owned(),
            " /ub professor void 7".to_owned(),
            "  Attempts to learn level 7 void spells".to_owned(),
            " /ub professor cancel".to_owned(),
            "  Cancels all current attempts to use spell professors".to_owned(),
        ],
        rig.messages()
    );
}

// ---- finding the professor ---------------------------------------------

#[test]
fn the_nearest_professor_of_that_name_is_told() {
    let mut rig = rig();
    // A player with the professor's name, nearer still, is not one.
    rig.host.meta.objects.push(landscape(
        0x5000_0009,
        CREATURE_NAME,
        ObjectClass::Player,
        0.0,
    ));
    rig.ub("professor creature 2");
    assert_eq!(vec![tell(CREATURE, "level 2")], tells(&rig));
}

#[test]
fn no_professor_in_sight_says_so_and_queues_nothing() {
    let mut rig = rig();
    rig.ub("professor void 3");
    assert_eq!(
        vec!["[UB] Error: Spells: Unable to find object with name: Professor of Void Magic"],
        rig.messages()
    );
    assert!(tells(&rig).is_empty());
    assert!(!running(&rig));
    assert_eq!(0, rig.commands.tools().professor.queued());
    frame(&mut rig, 20.0);
    assert!(tells(&rig).is_empty());
}

// ---- the tell and its repeat -------------------------------------------

#[test]
fn the_tell_is_repeated_once_fifteen_seconds_have_passed() {
    let mut rig = rig();
    rig.ub("professor creature 1");
    frame(&mut rig, 10.0);
    frame(&mut rig, 5.0);
    assert_eq!(1, tells(&rig).len(), "15 s is not yet past 15 s");
    frame(&mut rig, 0.1);
    assert_eq!(
        vec![tell(CREATURE, "level 1"), tell(CREATURE, "level 1")],
        tells(&rig)
    );
    frame(&mut rig, 15.1);
    assert_eq!(3, tells(&rig).len());
}

#[test]
fn the_tell_is_said_in_the_debug_output_while_debug_is_on() {
    let mut rig = rig();
    rig.ub("opt set Plugin.Debug true");
    rig.clear_messages();
    rig.ub("professor creature 1");
    assert_eq!(
        vec![
            "[UB] Sending tell to 80001234, level 1.  Will try again in 15 seconds if no response. `/ub professor cancel` to cancel"
        ],
        rig.messages()
    );
}

/// A tell the client did not send is not said to have gone; it is tried
/// again 15 seconds later, and the request's clock runs on regardless.
#[test]
fn a_tell_the_client_did_not_send_is_not_claimed_and_is_tried_again() {
    let mut rig = rig();
    rig.host.tell_result = false;
    rig.ub("opt set Plugin.Debug true");
    rig.ub("opt set Spells.Timeout 30");
    rig.clear_messages();
    rig.ub("professor creature 1");
    assert_eq!(vec![tell(CREATURE, "level 1")], tells(&rig));
    assert_eq!(
        vec![
            "[UB] Could not send tell to 80001234, level 1.  Will try again in 15 seconds. `/ub professor cancel` to cancel"
        ],
        rig.messages()
    );
    frame(&mut rig, 15.0);
    assert_eq!(1, tells(&rig).len());
    frame(&mut rig, 0.1);
    assert_eq!(2, tells(&rig).len());
    rig.clear_messages();
    frame(&mut rig, 15.0);
    assert_eq!(
        vec![
            "[UB] Error: Spells: Professor command timed out",
            "[UB] Spells: Finished"
        ],
        rig.messages()
    );
}

#[test]
fn a_second_command_waits_behind_the_first() {
    let mut rig = rig();
    rig.ub("professor creature 1");
    rig.ub("professor life 2");
    frame(&mut rig, 1.0);
    assert_eq!(vec![tell(CREATURE, "level 1")], tells(&rig));
    assert_eq!(1, rig.commands.tools().professor.queued());
}

// ---- the answers that end a request -------------------------------------

fn two_queued() -> Rig {
    let mut rig = rig();
    rig.ub("professor creature 1");
    rig.ub("professor life 2");
    rig
}

#[test]
fn lacking_funds_moves_to_the_next_request() {
    let mut rig = two_queued();
    professor_says(&mut rig, "I'm afraid you're lacking in funds.");
    frame(&mut rig, 0.1);
    assert_eq!(
        vec![tell(CREATURE, "level 1"), tell(LIFE, "level 2")],
        tells(&rig)
    );
    assert!(rig.messages().is_empty(), "{:?}", rig.messages());
}

#[test]
fn not_skilled_enough_moves_to_the_next_request() {
    let mut rig = two_queued();
    professor_says(
        &mut rig,
        "I'm afraid you are not skilled enough in Creature Enchantment.",
    );
    frame(&mut rig, 0.1);
    assert_eq!(Some(&tell(LIFE, "level 2")), tells(&rig).last());
}

#[test]
fn handing_over_the_fee_moves_to_the_next_request() {
    let mut rig = two_queued();
    server_says(&mut rig, "You hand over 10,000 of your Pyreals.");
    frame(&mut rig, 0.1);
    assert_eq!(Some(&tell(LIFE, "level 2")), tells(&rig).last());
}

#[test]
fn the_last_answer_finishes() {
    let mut rig = rig();
    rig.ub("professor creature 1");
    server_says(&mut rig, "You hand over 10,000 of your Pyreals.");
    frame(&mut rig, 0.1);
    assert_eq!(vec!["[UB] Spells: Finished"], rig.messages());
    assert!(!running(&rig));
    frame(&mut rig, 20.0);
    assert_eq!(1, tells(&rig).len());
}

#[test]
fn an_answer_in_another_class_or_from_before_the_start_ends_nothing() {
    let mut rig = rig();
    professor_says(&mut rig, "I'm afraid you're lacking in funds.");
    rig.ub("professor creature 1");
    // The words, but not as a tell; and a line that reads as the
    // hand-over, but in the tell class.
    server_says(
        &mut rig,
        "Professor of Creature Magic tells you, \"I'm afraid you're lacking in funds.\"",
    );
    rig.host.meta.add_chat(ChatLine {
        kind: 3,
        log_text_type: 3,
        sender: CREATURE_NAME.to_owned(),
        sender_id: CREATURE,
        text: "You hand over 10,000 of your Pyreals.".to_owned(),
        display_text: "You hand over 10,000 of your Pyreals.".to_owned(),
        ..ChatLine::default()
    });
    frame(&mut rig, 0.1);
    assert!(running(&rig));
    assert!(rig.messages().is_empty(), "{:?}", rig.messages());
}

#[test]
fn finished_is_said_once_however_many_answers_come() {
    let mut rig = rig();
    rig.ub("professor creature 1");
    server_says(&mut rig, "You hand over 10,000 of your Pyreals.");
    server_says(&mut rig, "You hand over 10,000 of your Pyreals.");
    frame(&mut rig, 0.1);
    assert_eq!(vec!["[UB] Spells: Finished"], rig.messages());
}

// ---- the professor's offer ----------------------------------------------

#[test]
fn the_offer_to_teach_is_answered_yes() {
    let mut rig = rig();
    rig.ub("professor creature 1");
    confirm(
        &mut rig,
        42,
        7,
        "I can teach you Creature Enchantment level 1 for 10,000 pyreals. Do you accept?",
    );
    assert_eq!(vec![(42, true)], rig.host.answered);
}

#[test]
fn another_question_or_one_while_idle_is_left_alone() {
    let mut rig = rig();
    confirm(
        &mut rig,
        1,
        7,
        "I can teach you Creature Enchantment level 1.",
    );
    rig.ub("professor creature 1");
    confirm(&mut rig, 2, 7, "Do you want to swap places?");
    confirm(
        &mut rig,
        3,
        5,
        "I can teach you Creature Enchantment level 1.",
    );
    assert!(rig.host.answered.is_empty(), "{:?}", rig.host.answered);
}

// ---- the timeout ---------------------------------------------------------

#[test]
fn a_request_unanswered_for_ten_minutes_times_out() {
    let mut rig = rig();
    rig.ub("professor creature 1");
    for _ in 0..40 {
        frame(&mut rig, 15.0);
    }
    assert!(rig.messages().is_empty(), "600 s is not yet past 600 s");
    frame(&mut rig, 0.1);
    assert_eq!(
        vec![
            "[UB] Error: Spells: Professor command timed out",
            "[UB] Spells: Finished"
        ],
        rig.messages()
    );
    assert!(!running(&rig));
}

#[test]
fn the_timeout_is_a_setting_and_the_next_request_follows_it() {
    let mut rig = two_queued();
    rig.ub("opt set Spells.Timeout 30");
    rig.clear_messages();
    frame(&mut rig, 30.0);
    assert!(rig.messages().is_empty(), "{:?}", rig.messages());
    frame(&mut rig, 0.1);
    assert_eq!(
        vec!["[UB] Error: Spells: Professor command timed out"],
        rig.messages()
    );
    assert_eq!(Some(&tell(LIFE, "level 2")), tells(&rig).last());
    assert!(running(&rig));
}

// ---- cancel ---------------------------------------------------------------

#[test]
fn cancel_empties_the_queue_and_finishes() {
    let mut rig = two_queued();
    rig.ub("professor cancel");
    assert_eq!(vec!["[UB] Spells: Finished"], rig.messages());
    assert!(!running(&rig));
    assert_eq!(0, rig.commands.tools().professor.queued());
    frame(&mut rig, 20.0);
    assert_eq!(1, tells(&rig).len());
    confirm(
        &mut rig,
        9,
        7,
        "I can teach you Creature Enchantment level 1.",
    );
    assert!(rig.host.answered.is_empty());
}

#[test]
fn cancel_while_idle_says_nothing() {
    let mut rig = rig();
    rig.ub("professor cancel");
    assert!(rig.messages().is_empty(), "{:?}", rig.messages());
}

/// The request cancelled is not told again when the next command starts.
#[test]
fn a_command_after_cancel_starts_afresh() {
    let mut rig = rig();
    rig.ub("professor creature 1");
    rig.ub("professor cancel");
    rig.ub("professor life 5");
    assert_eq!(
        vec![tell(CREATURE, "level 1"), tell(LIFE, "level 5")],
        tells(&rig)
    );
}

#[test]
fn the_end_of_the_session_drops_it_without_a_word() {
    let mut rig = two_queued();
    rig.with_call(|call, commands| commands.tools_mut().reset_session(call));
    assert!(!running(&rig));
    assert!(rig.messages().is_empty(), "{:?}", rig.messages());
    frame(&mut rig, 20.0);
    assert_eq!(1, tells(&rig).len());
}
