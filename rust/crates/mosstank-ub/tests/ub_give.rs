//! The item giver, against `ProfileGiveControllerTests` and the panel's
//! `/ub ig` tests.

mod common;

use std::cell::RefMut;

use ac_plugin_abi::ChatLine;
use ac_plugin_abi::items::{InventoryCommandKind, InventoryCompletion, InventoryItem, ItemStatus};
use ac_plugin_abi::world::{ItemProperties, ObjectClass, Position, WorldObject};
use common::Rig;
use mosstank_formats::utl::{LootAction, LootRule};
use mosstank_ub::commands::GiveNameMatch;
use mosstank_ub::tools::give::{
    CANNOT_BE_GIVEN, PAGE_BY_ITEM, ProfileGiveController, REFUSED_BY_EMOTE,
};

const MULE: u32 = 100;

fn standing(name: &str, object_id: u32, east_west: f64, elevation: f64) -> WorldObject {
    WorldObject {
        object_id,
        name: name.to_owned(),
        object_class: ObjectClass::Player,
        position: Some(Position {
            cell_id: 0x0001_0001,
            east_west,
            elevation,
            is_outdoor: true,
            ..Position::default()
        }),
        ..WorldObject::default()
    }
}

fn item(id: u32, name: &str) -> InventoryItem {
    InventoryItem {
        object_id: id,
        name: name.to_owned(),
        container_id: 1,
        stack_size: 1,
        ..InventoryItem::default()
    }
}

fn stack(id: u32, name: &str, size: i32) -> InventoryItem {
    InventoryItem {
        stack_size: size,
        ..item(id, name)
    }
}

fn rule(name: &str, expression: &str, action: LootAction) -> LootRule {
    let mut rule = LootRule::default();
    name.clone_into(&mut rule.name);
    rule.action = action;
    rule.set_expression(expression);
    rule
}

/// "Tester" (id 1) at the origin, with one target of that name so many
/// metres east (`Nearby`); the inventory settings at their defaults.
fn nearby(name: &str, meters: f64) -> Rig {
    let mut rig = Rig::new().at_heading(0.0);
    {
        let character = rig.host.meta.character_mut();
        character.id = 1;
        "Tester".clone_into(&mut character.name);
    }
    rig.live.give_delay.set(0.0);
    rig.host.meta.objects = vec![standing(name, MULE, meters / 240.0, 0.0)];
    rig
}

fn owned(rig: &mut Rig, items: Vec<InventoryItem>) {
    rig.host.meta.owned_items = items;
}

fn give(rig: &mut Rig) -> RefMut<'_, ProfileGiveController> {
    rig.commands.tools_mut().give.borrow_mut()
}

fn by_name(
    rig: &mut Rig,
    pattern: &str,
    matching: GiveNameMatch,
    count: i32,
    target: &str,
    partial: bool,
) -> bool {
    rig.with_call(|call, commands| {
        commands
            .tools_mut()
            .give
            .borrow_mut()
            .try_start_by_name(call, pattern, matching, count, target, partial)
    })
}

fn by_profile(rig: &mut Rig, profile: &str, target: &str, partial: bool) -> bool {
    rig.with_call(|call, commands| {
        commands
            .tools_mut()
            .give
            .borrow_mut()
            .try_start(call, profile, target, partial)
    })
}

fn tick(rig: &mut Rig, seconds: f64) -> bool {
    rig.with_call(|call, commands| {
        commands
            .tools_mut()
            .give
            .borrow_mut()
            .tick(call, seconds, true)
    })
}

fn gives(rig: &Rig) -> Vec<u32> {
    rig.host.gives.iter().map(|(item, ..)| *item).collect()
}

fn complete(rig: &mut Rig, revision: i64, source_id: u32, weenie_error: u32) {
    rig.host.meta.item_state.last_inventory_completion = InventoryCompletion {
        revision,
        kind: InventoryCommandKind::Give,
        source_id,
        weenie_error,
        refused: weenie_error != 0,
    };
}

/// The ids a start queued, read out by running the queue dry with every
/// give answered at once.
fn queued(rig: &mut Rig) -> Vec<u32> {
    rig.host.gives.clear();
    let owned_before = rig.host.meta.owned_items.clone();
    for _ in 0..20 {
        if !give(rig).is_running() {
            break;
        }
        tick(rig, 0.1);
        if let Some(&(last, ..)) = rig.host.gives.last() {
            rig.host
                .meta
                .owned_items
                .retain(|item| item.object_id != last);
        }
    }
    rig.host.meta.owned_items = owned_before;
    gives(rig)
}

fn trade_profile() -> Vec<LootRule> {
    vec![
        rule("Trade", "name ~= trade", LootAction::Keep),
        rule("Rest", "*", LootAction::NoLoot),
    ]
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: NamedProfileGivesOnlyKeepMatchesAndWaitsForCompletion
#[test]
fn named_profile_gives_only_keep_matches_and_waits_for_completion() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![item(10, "Trade Pyreal"), item(11, "Personal Note")],
    );
    rig.services
        .loot_profiles
        .push(("Mule Items".to_owned(), trade_profile()));

    assert!(by_profile(&mut rig, "Mule Items.utl", "Mule", false));
    assert!(tick(&mut rig, 0.1));
    assert_eq!(vec![(10, MULE, 0)], rig.host.gives);

    assert!(tick(&mut rig, 0.1));
    assert_eq!(1, rig.host.gives.len());
    // A give that went through takes the item out of the packs as the
    // answer comes.
    rig.host
        .meta
        .owned_items
        .retain(|item| item.object_id != 10);
    complete(&mut rig, 1, 10, 0);
    // The answer and the end of the run arrive on the same step.
    assert!(!tick(&mut rig, 0.1));
    assert!(!give(&mut rig).is_running());
    assert!(give(&mut rig).status().contains("1 item(s)"));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: StartRejectsBusyMissingProfileAndMissingTarget
#[test]
fn start_rejects_busy_missing_profile_and_missing_target() {
    let mut rig = nearby("Mule", 1.0);
    rig.host.meta.objects[0].object_class = ObjectClass::Npc;

    assert!(!by_profile(&mut rig, "Missing", "Mule", false));
    rig.services
        .loot_profiles
        .push(("Empty".to_owned(), Vec::new()));
    assert!(!by_profile(&mut rig, "Empty", "Missing", false));
    assert!(by_profile(&mut rig, "Empty", "Mule", false));
    assert!(!by_profile(&mut rig, "Empty", "Mule", false));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: NameGiveTakesTheWholeNameAPartOfItOrAPattern
#[test]
fn name_give_takes_the_whole_name_a_part_of_it_or_a_pattern() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![
            item(10, "Personal Note"),
            item(11, "Personal Note, Sealed"),
            item(12, "Prismatic Taper"),
        ],
    );

    assert!(by_name(
        &mut rig,
        "personal note",
        GiveNameMatch::Exact,
        0,
        "Mule",
        false
    ));
    assert_eq!(vec![10], queued(&mut rig));

    assert!(by_name(
        &mut rig,
        "personal",
        GiveNameMatch::Partial,
        0,
        "Mule",
        false
    ));
    assert_eq!(vec![10, 11], queued(&mut rig));

    assert!(by_name(
        &mut rig,
        "^pri.*taper$",
        GiveNameMatch::Pattern,
        0,
        "Mule",
        false
    ));
    assert_eq!(vec![12], queued(&mut rig));

    assert!(!by_name(
        &mut rig,
        "(unclosed",
        GiveNameMatch::Pattern,
        0,
        "Mule",
        false
    ));
    assert!(give(&mut rig).status().to_lowercase().contains("pattern"));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: NameGiveSplitsTheStackThatTheCountRunsOutIn
#[test]
fn name_give_splits_the_stack_that_the_count_runs_out_in() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![
            stack(10, "Prismatic Taper", 10),
            stack(11, "Prismatic Taper", 10),
        ],
    );

    assert!(by_name(
        &mut rig,
        "Prismatic Taper",
        GiveNameMatch::Exact,
        14,
        "Mule",
        false
    ));
    assert!(tick(&mut rig, 0.1));
    assert_eq!((10, MULE, 0), rig.host.gives[0]);
    rig.host.meta.owned_items.remove(0);
    assert!(tick(&mut rig, 0.1));
    assert!(tick(&mut rig, 0.1));
    assert_eq!((11, MULE, 4), rig.host.gives[1]);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: NameGiveRefusesATargetBeyondTheRangeMeasuredFlat
#[test]
fn name_give_refuses_a_target_beyond_the_range_measured_flat() {
    let mut rig = nearby("Mule", 20.0);
    owned(&mut rig, vec![item(10, "Trade Pyreal")]);

    assert!(!by_name(
        &mut rig,
        "Trade Pyreal",
        GiveNameMatch::Exact,
        0,
        "Mule",
        false
    ));
    assert!(give(&mut rig).status().to_lowercase().contains("range"));

    // One metre off but fifty overhead is in range: height is not measured.
    rig.host.meta.objects = vec![standing("Mule", MULE, 1.0 / 240.0, 50.0)];
    assert!(by_name(
        &mut rig,
        "Trade Pyreal",
        GiveNameMatch::Exact,
        0,
        "Mule",
        false
    ));
}

fn rares(rig: &mut Rig) {
    rig.services.item_giver_profiles.push((
        "rares".to_owned(),
        vec![rule("Rule", "*", LootAction::Keep)],
    ));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: BothHandOversRefuseATargetOutOfRangeInTheReferencesWords
#[test]
fn both_hand_overs_refuse_a_target_out_of_range_in_the_references_words() {
    let mut rig = nearby("Mule", 20.0);
    owned(&mut rig, vec![item(10, "Trade Pyreal")]);
    rares(&mut rig);

    assert!(!by_profile(&mut rig, "rares", "mul", true));
    assert_eq!(
        "ItemGiver mul is 20.00 meters away. IGRange is set to 15",
        give(&mut rig).refusal()
    );

    assert!(!by_name(
        &mut rig,
        "Trade Pyreal",
        GiveNameMatch::Exact,
        0,
        "mul",
        true
    ));
    assert_eq!(
        "mul is 20.00 meters away, IGRange is set to 15. bailing.",
        give(&mut rig).refusal()
    );
    assert!(rig.host.gives.is_empty());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: TheFinishedLineNamesTheRunAsTheReferenceDoes
#[test]
fn the_finished_line_names_the_run_as_the_reference_does() {
    let mut rig = nearby("Mule", 1.0);
    rares(&mut rig);

    assert!(by_profile(&mut rig, "rares", "mul", true));
    give(&mut rig).stop_requested();
    assert_eq!(
        "ItemGiver finished: rares.utl to mul. took 0s to give 0 item(s). 0",
        give(&mut rig).finished_line()
    );

    assert!(by_name(
        &mut rig,
        "Trade PYREAL",
        GiveNameMatch::Partial,
        0,
        "Mule",
        false
    ));
    give(&mut rig).stop_requested();
    assert_eq!(
        "ItemGiver finished: trade pyreal to Mule. took 0s to give 0 item(s). 0",
        give(&mut rig).finished_line()
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: TheFinishedLineCountsTheAsksThatGaveNothing
#[test]
fn the_finished_line_counts_the_asks_that_gave_nothing() {
    let mut rig = nearby("Mule", 1.0);
    owned(&mut rig, vec![item(10, "Trade Pyreal")]);
    rig.host.give_status = ItemStatus::Busy;

    assert!(by_name(
        &mut rig,
        "Trade Pyreal",
        GiveNameMatch::Exact,
        0,
        "Mule",
        false
    ));
    for _ in 0..3 {
        tick(&mut rig, 0.1);
    }
    rig.host.give_status = ItemStatus::Started;
    tick(&mut rig, 0.1);
    rig.host.meta.owned_items.clear();
    for _ in 0..3 {
        if !give(&mut rig).is_running() {
            break;
        }
        tick(&mut rig, 0.1);
    }

    assert!(!give(&mut rig).is_running());
    assert_eq!(4, rig.host.gives.len());
    assert!(
        give(&mut rig)
            .finished_line()
            .ends_with("to give 1 item(s). 3")
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: AnItemIsAskedForOnceMoreThanTheBusyCountThenWrittenOff
#[test]
fn an_item_is_asked_for_once_more_than_the_busy_count_then_written_off() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        (10..15).map(|id| item(id, "Trade Pyreal")).collect(),
    );
    rig.host.give_status = ItemStatus::Refused;
    rig.live.give_busy_retry_limit.set(2);
    rig.live.give_failure_limit.set(1);

    assert!(by_name(
        &mut rig,
        "Trade Pyreal",
        GiveNameMatch::Exact,
        0,
        "Mule",
        false
    ));
    for _ in 0..20 {
        if !give(&mut rig).is_running() {
            break;
        }
        tick(&mut rig, 0.1);
    }

    assert!(!give(&mut rig).is_running());
    assert_eq!(vec![10, 10, 10, 11, 11, 11], gives(&rig));
    assert!(give(&mut rig).status().to_lowercase().contains("gave up"));
    assert!(
        give(&mut rig)
            .finished_line()
            .ends_with("to give 0 item(s). 6")
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: AGiveTheServerRefusesIsAskedForAgain
#[test]
fn a_give_the_server_refuses_is_asked_for_again() {
    let mut rig = nearby("Mule", 1.0);
    owned(&mut rig, vec![item(10, "Trade Pyreal")]);

    assert!(by_name(
        &mut rig,
        "Trade Pyreal",
        GiveNameMatch::Exact,
        0,
        "Mule",
        false
    ));
    tick(&mut rig, 0.1);
    complete(&mut rig, 1, 10, 0x2B);
    tick(&mut rig, 0.1);
    tick(&mut rig, 0.1);

    assert!(give(&mut rig).is_running());
    assert_eq!(vec![10, 10], gives(&rig));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: AGiveDelayLongerThanTheBailClockDoesNotBail
#[test]
fn a_give_delay_longer_than_the_bail_clock_does_not_bail() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![item(10, "Trade Pyreal"), item(11, "Trade Pyreal")],
    );
    rig.live.give_delay.set(15.0);

    assert!(by_name(
        &mut rig,
        "Trade Pyreal",
        GiveNameMatch::Exact,
        0,
        "Mule",
        false
    ));
    tick(&mut rig, 0.1);
    rig.host.meta.owned_items.remove(0);
    for _ in 0..20 {
        if rig.host.gives.len() >= 2 {
            break;
        }
        tick(&mut rig, 1.0);
    }

    assert!(give(&mut rig).is_running());
    assert_eq!("", give(&mut rig).end_error());
    assert_eq!(vec![10, 11], gives(&rig));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: StopRequestedEndsARunAndReportsWhenThereIsNoneToEnd
#[test]
fn stop_requested_ends_a_run_and_reports_when_there_is_none_to_end() {
    let mut rig = nearby("Mule", 1.0);
    owned(&mut rig, vec![item(10, "Trade Pyreal")]);

    assert!(!give(&mut rig).stop_requested());
    assert!(by_name(
        &mut rig,
        "Trade Pyreal",
        GiveNameMatch::Exact,
        0,
        "Mule",
        false
    ));
    assert!(give(&mut rig).stop_requested());
    assert!(!give(&mut rig).is_running());
    assert!(!give(&mut rig).stop_requested());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: AGiveDelayWaitsBetweenHandOversAndNotBeforeTheFirst
#[test]
fn a_give_delay_waits_between_hand_overs_and_not_before_the_first() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![item(10, "Trade Pyreal"), item(11, "Trade Pyreal")],
    );
    rig.live.give_delay.set(1.0);

    assert!(by_name(
        &mut rig,
        "Trade Pyreal",
        GiveNameMatch::Exact,
        0,
        "Mule",
        false
    ));
    assert!(tick(&mut rig, 0.1));
    assert_eq!(1, rig.host.gives.len());

    rig.host.meta.owned_items.remove(0);
    assert!(tick(&mut rig, 0.1));
    assert!(tick(&mut rig, 0.5));
    assert_eq!(1, rig.host.gives.len());
    assert!(tick(&mut rig, 0.6));
    assert_eq!(2, rig.host.gives.len());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: AGiveWithNoTargetNamedIsRefusedRatherThanMatchingEverybody
#[test]
fn a_give_with_no_target_named_is_refused_rather_than_matching_everybody() {
    let mut rig = nearby("Mule", 1.0);
    owned(&mut rig, vec![item(10, "Prismatic Taper")]);
    rig.services.loot_profiles.push((
        "Mule Items".to_owned(),
        vec![rule("Rule", "*", LootAction::Keep)],
    ));

    assert!(!by_profile(&mut rig, "Mule Items.utl", "", true));
    assert!(give(&mut rig).status().contains("Syntax:"));
    assert!(give(&mut rig).status().contains("/ub ig"));
    assert!(!give(&mut rig).is_running());

    assert!(!by_name(
        &mut rig,
        "Prismatic Taper",
        GiveNameMatch::Exact,
        0,
        "   ",
        false
    ));
    assert!(give(&mut rig).status().contains("Syntax:"));
    assert!(give(&mut rig).status().contains("/ub give"));
    assert!(!give(&mut rig).is_running());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: AProfileInTheItemGiverFolderIsFoundByName
#[test]
fn a_profile_in_the_item_giver_folder_is_found_by_name() {
    let mut rig = nearby("Town Crier", 1.0);
    owned(&mut rig, vec![item(10, "Prismatic Taper")]);
    rares(&mut rig);

    assert!(
        by_profile(&mut rig, "rares", "Town Crier", false),
        "{}",
        give(&mut rig).status()
    );
    assert!(give(&mut rig).is_running());
    give(&mut rig).stop_requested();
    assert!(
        by_profile(&mut rig, "rares.utl", "Town Crier", false),
        "{}",
        give(&mut rig).status()
    );
    assert_eq!(
        "mosstank/ub/itemgiver/rares.utl",
        mosstank_stores::layout::item_giver_profile_key("rares.utl")
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: TheTargetIsFoundByIdHexIdSelectedOrNearestName
#[test]
fn the_target_is_found_by_id_hex_id_selected_or_nearest_name() {
    for (typed, expected) in [
        ("100", 100),
        ("0x64", 100),
        ("64", 100),
        ("selected", 100),
        ("Mule", 90),
    ] {
        let mut rig = nearby("Mule", 5.0);
        rig.host.meta.objects = vec![
            standing("Mule", 100, 5.0 / 240.0, 0.0),
            standing("Mule", 90, 2.0 / 240.0, 0.0),
            standing("Tester", 1, 0.0, 0.0),
        ];
        owned(&mut rig, vec![item(10, "Prismatic Taper")]);
        rig.host.meta.selection.selected = Some(100);

        assert!(
            by_name(
                &mut rig,
                "Prismatic Taper",
                GiveNameMatch::Exact,
                0,
                typed,
                false
            ),
            "{typed}: {}",
            give(&mut rig).refusal()
        );
        tick(&mut rig, 0.1);
        assert_eq!(1, rig.host.gives.len(), "{typed}");
        assert_eq!(expected, rig.host.gives[0].1, "{typed}");
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: GivingToYourselfIsRefusedInTheReferencesWords
#[test]
fn giving_to_yourself_is_refused_in_the_references_words() {
    let mut rig = nearby("Mule", 5.0);
    rig.host.meta.objects.push(standing("Tester", 1, 0.0, 0.0));
    owned(&mut rig, vec![item(10, "Prismatic Taper")]);
    rig.host.meta.selection.selected = Some(1);

    assert!(!by_name(
        &mut rig,
        "Prismatic Taper",
        GiveNameMatch::Exact,
        0,
        "selected",
        false
    ));
    assert_eq!("You can't give to yourself", give(&mut rig).refusal());
    assert!(rig.host.gives.is_empty());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/ProfileGiveControllerTests.cs :: ARefusedStartNeverReportsTheReasonBeforeIt
#[test]
fn a_refused_start_never_reports_the_reason_before_it() {
    let mut rig = nearby("Mule", 1.0);
    owned(&mut rig, vec![item(10, "Prismatic Taper")]);

    assert!(!by_name(
        &mut rig,
        "Prismatic Taper",
        GiveNameMatch::Exact,
        0,
        "Nobody",
        false
    ));
    assert_eq!("player Nobody not found", give(&mut rig).refusal());

    rig.host.meta.character = None;
    assert!(!by_name(
        &mut rig,
        "Prismatic Taper",
        GiveNameMatch::Exact,
        0,
        "Mule",
        false
    ));
    assert_eq!(
        "Item giver refused: not in the world.",
        give(&mut rig).refusal()
    );
    assert!(!by_profile(&mut rig, "rares", "Mule", false));
    assert_eq!(
        "Item giver refused: not in the world.",
        give(&mut rig).refusal()
    );
}

// ---- MossTankPanelTests.UbCommands: /ub ig -------------------------------------

fn zero_cool() -> Rig {
    let mut rig = Rig::new().at_heading(0.0);
    rig.host.meta.objects = vec![common::player(40, "Zero Cool")];
    rig
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.UbCommands.cs :: TheItemGiverFindsItsTargetByTheWholeName
#[test]
fn the_item_giver_finds_its_target_by_the_whole_name() {
    let mut rig = zero_cool();
    rig.ub("ig muledItems to Zero Cool");
    // The target is resolved before the profile is read, so a missing
    // profile is proof the target was found.
    assert!(rig.messages().contains(
        &"[UB] Error: InventoryManager: ItemGiver Profile does not exist: muledItems".to_owned()
    ));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.UbCommands.cs :: TheItemGiversPartialFlagMatchesPartOfTheTargetName
#[test]
fn the_item_givers_partial_flag_matches_part_of_the_target_name() {
    let mut rig = zero_cool();
    rig.ub("igp muledItems to Zero");
    assert!(rig.messages().contains(
        &"[UB] Error: InventoryManager: ItemGiver Profile does not exist: muledItems".to_owned()
    ));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.UbCommands.cs :: TheItemGiverWithoutThePartialFlagRefusesAHalfName
#[test]
fn the_item_giver_without_the_partial_flag_refuses_a_half_name() {
    let mut rig = zero_cool();
    rig.ub("ig muledItems to Zero");
    assert!(
        rig.messages()
            .contains(&"[UB] Error: InventoryManager: player Zero not found".to_owned())
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/MossTankPanelTests.UbCommands.cs :: TheItemGiverWithoutATargetPrintsItsUsage
#[test]
fn the_item_giver_without_a_target_prints_its_usage() {
    let mut rig = Rig::new();
    rig.ub("ig muledItems");
    assert_eq!(
        vec![
            "[UB] Error: Bad command syntax".to_owned(),
            "[UB] Usage: /ub ig[p] <lootProfile> to <target>".to_owned()
        ],
        rig.messages()[..2].to_vec()
    );
}

// ---- Not a port of a C# test: names outside ASCII ------------------------------
//
// Regression tests for the line split. The ignore-case search answers in
// UTF-16 units, as .NET does; cutting the line at that number as a byte
// offset panicked on "Épée" (a cut inside "é") and cut "🍰 Cake" in the
// wrong place (one emoji is two UTF-16 units and four bytes).

#[test]
fn give_splits_a_line_with_accented_names_at_the_first_to() {
    let mut rig = nearby("Zéro", 1.0);
    owned(&mut rig, vec![item(10, "Épée"), item(11, "Personal Note")]);
    rig.ub("give Épée to Zéro");
    assert!(give(&mut rig).is_running());
    assert_eq!(vec![10], queued(&mut rig));
}

#[test]
fn give_splits_a_line_with_an_emoji_name_at_the_first_to() {
    let mut rig = nearby("Mule", 1.0);
    owned(&mut rig, vec![item(10, "🍰 Cake"), item(11, "Cake")]);
    rig.ub("give 🍰 Cake to Mule");
    assert!(give(&mut rig).is_running());
    assert_eq!(vec![10], queued(&mut rig));
}

#[test]
fn the_item_giver_splits_a_line_with_an_accented_profile_name() {
    let mut rig = nearby("Zéro", 1.0);
    rig.ub("ig Épées to Zéro");
    // The target is resolved before the profile is read: the missing
    // profile, named whole, is proof both halves were cut right.
    assert!(rig.messages().contains(
        &"[UB] Error: InventoryManager: ItemGiver Profile does not exist: Épées".to_owned()
    ));
}

// Attuned items can't be handed to another player, but any non-player
// character can be given them; bonded items go to anyone.

/// Gives an item an integer property, as its appraisal would.
fn mark(rig: &mut Rig, object_id: u32, property: u32) {
    rig.host.meta.properties.insert(
        object_id,
        ItemProperties {
            ints: vec![(property, 1)],
            ..ItemProperties::default()
        },
    );
}

const BONDED: u32 = 33;
const ATTUNED: u32 = 114;

#[test]
fn a_name_give_passes_over_attuned_items_but_gives_bonded_ones() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![
            item(10, "Prismatic Taper"),
            item(11, "Prismatic Taper"),
            item(12, "Prismatic Taper"),
        ],
    );
    mark(&mut rig, 10, ATTUNED);
    mark(&mut rig, 11, BONDED);

    assert!(by_name(
        &mut rig,
        "prismatic taper",
        GiveNameMatch::Exact,
        0,
        "Mule",
        false
    ));
    assert_eq!(vec![11, 12], queued(&mut rig));
}

#[test]
fn a_counted_name_give_spends_its_count_on_items_that_can_go() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![item(10, "Prismatic Taper"), item(11, "Prismatic Taper")],
    );
    mark(&mut rig, 10, ATTUNED);

    assert!(by_name(
        &mut rig,
        "prismatic taper",
        GiveNameMatch::Exact,
        1,
        "Mule",
        false
    ));
    assert_eq!(vec![11], queued(&mut rig));
}

#[test]
fn a_profile_give_passes_over_attuned_items_but_gives_bonded_ones() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![
            item(10, "Trade Pyreal"),
            item(11, "Trade Note"),
            item(12, "Trade Scarab"),
        ],
    );
    mark(&mut rig, 10, BONDED);
    mark(&mut rig, 12, ATTUNED);
    rig.services
        .loot_profiles
        .push(("Mule Items".to_owned(), trade_profile()));

    assert!(by_profile(&mut rig, "Mule Items", "Mule", false));
    assert_eq!(vec![10, 11], queued(&mut rig));
}

#[test]
fn a_non_player_character_is_given_attuned_and_bonded_items() {
    let mut rig = nearby("Collector", 1.0);
    rig.host.meta.objects[0].object_class = ObjectClass::Npc;
    owned(
        &mut rig,
        vec![item(10, "Trade Pyreal"), item(11, "Trade Note")],
    );
    mark(&mut rig, 10, BONDED);
    mark(&mut rig, 11, ATTUNED);
    rig.services
        .loot_profiles
        .push(("Mule Items".to_owned(), trade_profile()));

    assert!(by_profile(&mut rig, "Mule Items", "collector", false));
    assert_eq!(vec![10, 11], queued(&mut rig));
    assert!(by_name(
        &mut rig,
        "trade",
        GiveNameMatch::Partial,
        0,
        "Collector",
        false
    ));
    assert_eq!(vec![10, 11], queued(&mut rig));
}

#[test]
fn a_player_named_town_crier_takes_no_attuned_item() {
    let mut rig = nearby("Town Crier", 1.0);
    owned(
        &mut rig,
        vec![item(10, "Prismatic Taper"), item(11, "Prismatic Taper")],
    );
    mark(&mut rig, 10, ATTUNED);

    assert!(by_name(
        &mut rig,
        "prismatic taper",
        GiveNameMatch::Exact,
        0,
        "Town Crier",
        false
    ));
    assert_eq!(vec![11], queued(&mut rig));
}

// An item the client never appraised carries no Attuned property, so the
// server's refusal is what marks it: it leaves the run at once and later
// gives to players this session pass over it.

/// Starts a name give of every "Prismatic Taper" to `target`.
fn give_tapers(rig: &mut Rig, target: &str) {
    assert!(by_name(
        rig,
        "prismatic taper",
        GiveNameMatch::Exact,
        0,
        target,
        false
    ));
}

/// Runs a refusal of item 10, then hands item 11 over: the give asks for 10
/// once, is refused, asks for 11 on the next frame and finishes when it
/// leaves the packs.
fn refuse_ten_then_give_eleven(rig: &mut Rig) {
    tick(rig, 0.1);
    complete(rig, 1, 10, CANNOT_BE_GIVEN);
    tick(rig, 0.1);
    rig.host
        .meta
        .owned_items
        .retain(|item| item.object_id != 11);
    tick(rig, 0.1);
}

#[test]
fn an_item_the_server_refuses_leaves_the_run_and_the_next_one_goes() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![item(10, "Prismatic Taper"), item(11, "Prismatic Taper")],
    );
    rig.live.give_busy_retry_limit.set(4);
    rig.live.give_failure_limit.set(0);

    give_tapers(&mut rig, "Mule");
    refuse_ten_then_give_eleven(&mut rig);

    assert!(!give(&mut rig).is_running());
    assert_eq!(vec![10, 11], gives(&rig));
    assert!(give(&mut rig).status().contains("finished"));
    assert!(
        give(&mut rig)
            .finished_line()
            .ends_with("to give 1 item(s). 1")
    );
}

#[test]
fn a_later_give_passes_over_an_item_the_server_refused() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![item(10, "Prismatic Taper"), item(11, "Prismatic Taper")],
    );
    give_tapers(&mut rig, "Mule");
    refuse_ten_then_give_eleven(&mut rig);
    assert!(!give(&mut rig).is_running());

    owned(
        &mut rig,
        vec![item(10, "Prismatic Taper"), item(12, "Prismatic Taper")],
    );
    give_tapers(&mut rig, "Mule");
    assert_eq!(vec![12], queued(&mut rig));

    // A counted give spends its count on an item that can go.
    assert!(by_name(
        &mut rig,
        "prismatic taper",
        GiveNameMatch::Exact,
        1,
        "Mule",
        false
    ));
    assert_eq!(vec![12], queued(&mut rig));

    // A profile give passes over it too.
    owned(
        &mut rig,
        vec![item(10, "Trade Pyreal"), item(12, "Trade Note")],
    );
    rig.services
        .loot_profiles
        .push(("Mule Items".to_owned(), trade_profile()));
    assert!(by_profile(&mut rig, "Mule Items", "Mule", false));
    assert_eq!(vec![12], queued(&mut rig));
}

#[test]
fn a_non_player_character_still_gets_an_item_refused_for_a_player() {
    let mut rig = nearby("Mule", 1.0);
    rig.host
        .meta
        .objects
        .push(standing("Collector", MULE + 1, 2.0 / 240.0, 0.0));
    rig.host.meta.objects[1].object_class = ObjectClass::Npc;
    owned(
        &mut rig,
        vec![item(10, "Prismatic Taper"), item(11, "Prismatic Taper")],
    );
    give_tapers(&mut rig, "Mule");
    refuse_ten_then_give_eleven(&mut rig);
    assert!(!give(&mut rig).is_running());

    owned(&mut rig, vec![item(10, "Prismatic Taper")]);
    give_tapers(&mut rig, "Collector");
    assert_eq!(vec![10], queued(&mut rig));
}

#[test]
fn a_new_session_forgets_the_items_the_server_refused() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![item(10, "Prismatic Taper"), item(11, "Prismatic Taper")],
    );
    give_tapers(&mut rig, "Mule");
    refuse_ten_then_give_eleven(&mut rig);
    give(&mut rig).reset();

    owned(&mut rig, vec![item(10, "Prismatic Taper")]);
    give_tapers(&mut rig, "Mule");
    assert_eq!(vec![10], queued(&mut rig));
}

#[test]
fn a_refusal_that_answers_another_ask_leaves_the_item_waited_on() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![item(10, "Prismatic Taper"), item(11, "Prismatic Taper")],
    );
    // A refusal of item 10 left over from before the run.
    complete(&mut rig, 1, 10, CANNOT_BE_GIVEN);
    give_tapers(&mut rig, "Mule");
    tick(&mut rig, 0.1);
    tick(&mut rig, 0.1);
    // Another item's refusal, then a refusal of item 10 for another command.
    complete(&mut rig, 2, 11, CANNOT_BE_GIVEN);
    tick(&mut rig, 0.1);
    rig.host.meta.item_state.last_inventory_completion = InventoryCompletion {
        revision: 3,
        kind: InventoryCommandKind::Move,
        source_id: 10,
        weenie_error: CANNOT_BE_GIVEN,
        refused: true,
    };
    tick(&mut rig, 0.1);
    assert!(give(&mut rig).is_running());
    assert_eq!(vec![10], gives(&rig));

    // Item 10 is still the one waited on, and a later give still asks for it.
    rig.host
        .meta
        .owned_items
        .retain(|item| item.object_id != 10);
    tick(&mut rig, 0.1);
    assert_eq!(vec![10, 11], gives(&rig));
    rig.host.meta.owned_items.clear();
    tick(&mut rig, 0.1);
    assert!(!give(&mut rig).is_running());

    owned(&mut rig, vec![item(10, "Prismatic Taper")]);
    give_tapers(&mut rig, "Mule");
    assert_eq!(vec![10], queued(&mut rig));
}

// The server answers a give of a pet device whose pet is out with the same
// refusal as an attuned item, right after a status-line notice. That item can
// go once the pet is put away, so it leaves this run only.

const PET_OUT: &str = "You must unsummon your pet before you can transfer this item!";

#[test]
fn a_pet_device_refused_while_its_pet_is_out_leaves_this_run_only() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![item(10, "Prismatic Taper"), item(11, "Prismatic Taper")],
    );
    give_tapers(&mut rig, "Mule");
    tick(&mut rig, 0.1);
    give(&mut rig).observe_status_text(PET_OUT);
    complete(&mut rig, 1, 10, CANNOT_BE_GIVEN);
    tick(&mut rig, 0.1);
    rig.host
        .meta
        .owned_items
        .retain(|item| item.object_id != 11);
    tick(&mut rig, 0.1);
    assert!(!give(&mut rig).is_running());
    assert_eq!(vec![10, 11], gives(&rig));

    owned(&mut rig, vec![item(10, "Prismatic Taper")]);
    give_tapers(&mut rig, "Mule");
    assert_eq!(vec![10], queued(&mut rig));
}

#[test]
fn a_pet_notice_heard_before_the_ask_does_not_spare_an_attuned_refusal() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![item(10, "Prismatic Taper"), item(11, "Prismatic Taper")],
    );
    give(&mut rig).observe_status_text(PET_OUT);
    give_tapers(&mut rig, "Mule");
    refuse_ten_then_give_eleven(&mut rig);
    assert!(!give(&mut rig).is_running());

    owned(
        &mut rig,
        vec![item(10, "Prismatic Taper"), item(12, "Prismatic Taper")],
    );
    give_tapers(&mut rig, "Mule");
    assert_eq!(vec![12], queued(&mut rig));
}

// Source: MossTank's own line (a UB tool says which profile file it read).
#[test]
fn a_profile_give_says_which_file_it_read() {
    let mut rig = nearby("Mule", 1.0);
    owned(&mut rig, vec![item(10, "Trade Pyreal")]);
    rig.services
        .loot_profiles
        .push(("Mule Items".to_owned(), trade_profile()));

    assert!(by_profile(&mut rig, "Mule Items.utl", "Mule", false));

    let messages = rig.messages();
    assert!(
        messages
            .iter()
            .any(|line| line == "[UB] InventoryManager: Loaded profile: Mule Items.utl"),
        "{messages:?}"
    );
}

// A give the server answers with no error code can still leave the item in
// the packs: a non-player character that has no use for the item, or one
// busy with something else, answers that way, each with a system line
// naming it. Only an item that left the packs, or a stack it took part of,
// counts as given.

/// A non-player character called "Collector" beside the character, with
/// the items to give.
fn collector(items: Vec<InventoryItem>) -> Rig {
    let mut rig = nearby("Collector", 1.0);
    rig.host.meta.objects[0].object_class = ObjectClass::Npc;
    owned(&mut rig, items);
    rig
}

/// A system line in chat, as the client writes the server's message.
fn hear(rig: &mut Rig, text: &str) {
    let line = ChatLine {
        kind: 4,
        text: text.to_owned(),
        ..ChatLine::default()
    };
    give(rig).observe_chat_line(&line);
}

const DOES_NOT_WANT: &str = "Collector doesn't know what to do with that.";
const TOO_BUSY: &str = "Collector is too busy to accept gifts right now.";

/// Ticks a tenth of a second at a time until the give has asked `asks`
/// times in all or `seconds` have gone by.
fn tick_until_asked(rig: &mut Rig, asks: usize, seconds: f64) {
    let mut left = seconds;
    while rig.host.gives.len() < asks && left > 0.0 {
        tick(rig, 0.1);
        left -= 0.1;
    }
}

/// Hands over item 11 and runs the give to its end.
fn give_eleven_and_finish(rig: &mut Rig) {
    rig.host
        .meta
        .owned_items
        .retain(|item| item.object_id != 11);
    complete(rig, 9, 11, 0);
    tick(rig, 0.1);
    assert!(!give(rig).is_running());
}

#[test]
fn an_answer_without_an_error_that_leaves_the_item_does_not_count_it_given() {
    let mut rig = collector(vec![
        item(10, "Prismatic Taper"),
        item(11, "Prismatic Taper"),
    ]);
    rig.live.give_failure_limit.set(0);
    give_tapers(&mut rig, "Collector");
    tick(&mut rig, 0.1);
    complete(&mut rig, 1, 10, 0);

    // No line says why yet: the give waits a moment for one before it asks
    // for anything else.
    tick(&mut rig, 0.1);
    tick(&mut rig, 0.1);
    assert_eq!(vec![10], gives(&rig));

    // None comes: the item leaves this run, not given and not a failure.
    tick_until_asked(&mut rig, 2, 2.0);
    assert_eq!(vec![10, 11], gives(&rig));
    give_eleven_and_finish(&mut rig);
    assert!(
        give(&mut rig)
            .finished_line()
            .ends_with("to give 1 item(s). 1"),
        "{}",
        give(&mut rig).finished_line()
    );
    assert!(give(&mut rig).status().contains("finished"));
    assert!(give(&mut rig).status().contains("1 not taken"));
}

#[test]
fn a_stack_the_target_took_part_of_counts_as_given_and_is_asked_for_again() {
    let mut rig = collector(vec![stack(10, "Prismatic Taper", 5)]);
    give_tapers(&mut rig, "Collector");
    tick(&mut rig, 0.1);
    // A character that takes items one at a time takes one of the stack.
    rig.host.meta.owned_items[0].stack_size = 4;
    complete(&mut rig, 1, 10, 0);
    tick(&mut rig, 0.1);

    // The rest of the stack is still to go: it is asked for again.
    assert!(give(&mut rig).is_running());
    assert_eq!(vec![10, 10], gives(&rig));
    assert!(give(&mut rig).status().contains("Giving item 2"));
}

#[test]
fn an_item_the_target_does_not_want_leaves_the_run_at_once() {
    let mut rig = collector(vec![
        item(10, "Prismatic Taper"),
        item(11, "Prismatic Taper"),
    ]);
    rig.live.give_failure_limit.set(0);
    give_tapers(&mut rig, "Collector");
    tick(&mut rig, 0.1);
    // The server names the character before it answers the give.
    hear(&mut rig, DOES_NOT_WANT);
    complete(&mut rig, 1, 10, 0);
    tick(&mut rig, 0.1);

    assert_eq!(vec![10, 11], gives(&rig));
    give_eleven_and_finish(&mut rig);
    assert!(
        give(&mut rig)
            .finished_line()
            .ends_with("to give 1 item(s). 1"),
        "{}",
        give(&mut rig).finished_line()
    );
    assert!(give(&mut rig).status().contains("1 not taken"));
}

#[test]
fn every_item_the_target_does_not_want_ends_the_run_with_nothing_given() {
    let mut rig = collector((10..14).map(|id| item(id, "Prismatic Taper")).collect());
    rig.live.give_failure_limit.set(0);
    give_tapers(&mut rig, "Collector");
    for (revision, id) in (10..14).enumerate() {
        tick_until_asked(&mut rig, revision + 1, 1.0);
        hear(&mut rig, DOES_NOT_WANT);
        complete(&mut rig, i64::try_from(revision).unwrap() + 1, id, 0);
    }
    tick(&mut rig, 0.1);

    assert!(!give(&mut rig).is_running());
    assert_eq!(vec![10, 11, 12, 13], gives(&rig));
    assert!(give(&mut rig).status().contains("finished"));
    assert!(give(&mut rig).status().contains("0 item(s)"));
    assert!(give(&mut rig).status().contains("4 not taken"));
}

#[test]
fn a_target_too_busy_for_a_gift_is_asked_again_after_a_pause() {
    let mut rig = collector(vec![item(10, "Prismatic Taper")]);
    give_tapers(&mut rig, "Collector");
    tick(&mut rig, 0.1);
    // The line naming the busy character can come with the answer...
    complete(&mut rig, 1, 10, 0);
    hear(&mut rig, TOO_BUSY);
    tick(&mut rig, 0.1);
    tick(&mut rig, 0.1);
    assert_eq!(vec![10], gives(&rig), "asked again without a pause");
    tick_until_asked(&mut rig, 2, 1.5);
    assert_eq!(vec![10, 10], gives(&rig));

    // ...or just after it.
    complete(&mut rig, 2, 10, 0);
    tick(&mut rig, 0.1);
    hear(&mut rig, TOO_BUSY);
    tick(&mut rig, 0.1);
    assert_eq!(vec![10, 10], gives(&rig), "asked again without a pause");
    tick_until_asked(&mut rig, 3, 1.5);
    assert_eq!(vec![10, 10, 10], gives(&rig));

    rig.host.meta.owned_items.clear();
    complete(&mut rig, 3, 10, 0);
    tick(&mut rig, 0.1);
    assert!(!give(&mut rig).is_running());
    assert!(
        give(&mut rig)
            .finished_line()
            .ends_with("to give 1 item(s). 2"),
        "{}",
        give(&mut rig).finished_line()
    );
}

#[test]
fn a_refusal_by_the_targets_own_answer_leaves_the_run_on_the_first_answer() {
    let mut rig = collector(vec![
        item(10, "Prismatic Taper"),
        item(11, "Prismatic Taper"),
    ]);
    rig.live.give_busy_retry_limit.set(4);
    rig.live.give_failure_limit.set(0);
    give_tapers(&mut rig, "Collector");
    tick(&mut rig, 0.1);
    complete(&mut rig, 1, 10, REFUSED_BY_EMOTE);
    tick(&mut rig, 0.1);

    assert_eq!(vec![10, 11], gives(&rig));
    give_eleven_and_finish(&mut rig);
    assert!(give(&mut rig).status().contains("finished"));
    assert!(give(&mut rig).status().contains("1 not taken"));
}

#[test]
fn an_item_that_leaves_the_packs_while_the_give_waits_for_a_line_counts_as_given() {
    let mut rig = collector(vec![
        item(10, "Prismatic Taper"),
        item(11, "Prismatic Taper"),
    ]);
    give_tapers(&mut rig, "Collector");
    tick(&mut rig, 0.1);
    complete(&mut rig, 1, 10, 0);
    tick(&mut rig, 0.1);
    // The item goes a frame after the answer.
    rig.host
        .meta
        .owned_items
        .retain(|item| item.object_id != 10);
    tick(&mut rig, 0.1);

    assert_eq!(vec![10, 11], gives(&rig));
    give_eleven_and_finish(&mut rig);
    assert!(
        give(&mut rig)
            .finished_line()
            .ends_with("to give 2 item(s). 0"),
        "{}",
        give(&mut rig).finished_line()
    );
    assert!(!give(&mut rig).status().contains("not taken"));
}

#[test]
fn a_stack_that_grew_while_the_give_waited_is_not_counted_as_given() {
    let mut rig = collector(vec![stack(10, "Prismatic Taper", 5)]);
    give_tapers(&mut rig, "Collector");
    tick(&mut rig, 0.1);
    // More of the same arrives in the stack; none of it went.
    rig.host.meta.owned_items[0].stack_size = 6;
    complete(&mut rig, 1, 10, 0);
    tick(&mut rig, 0.1);
    assert!(give(&mut rig).is_running());

    tick_until_asked(&mut rig, 2, 1.5);
    assert!(!give(&mut rig).is_running());
    assert_eq!(vec![10], gives(&rig));
    assert!(give(&mut rig).status().contains("0 item(s)"));
    assert!(give(&mut rig).status().contains("1 not taken"));
}

/// Runs one give of item 10 that is answered without an error, hears
/// `line` with it, and runs a second and a half on.
fn answer_with(rig: &mut Rig, line: ChatLine) {
    give_tapers(rig, "Collector");
    tick(rig, 0.1);
    complete(rig, 1, 10, 0);
    give(rig).observe_chat_line(&line);
    tick_until_asked(rig, 2, 1.5);
}

#[test]
fn a_busy_line_that_is_not_a_system_line_is_not_heard() {
    let mut rig = collector(vec![item(10, "Prismatic Taper")]);
    answer_with(
        &mut rig,
        ChatLine {
            kind: 0,
            sender: "Prankster".to_owned(),
            text: TOO_BUSY.to_owned(),
            ..ChatLine::default()
        },
    );

    // Not asked again: the item left the run as one the target did not take.
    assert_eq!(vec![10], gives(&rig));
    assert!(!give(&mut rig).is_running());
    assert!(give(&mut rig).status().contains("1 not taken"));
}

#[test]
fn a_busy_line_naming_another_character_is_not_heard() {
    let mut rig = collector(vec![item(10, "Prismatic Taper")]);
    answer_with(
        &mut rig,
        ChatLine {
            kind: 4,
            text: "Other Collector is too busy to accept gifts right now.".to_owned(),
            ..ChatLine::default()
        },
    );

    assert_eq!(vec![10], gives(&rig));
    assert!(!give(&mut rig).is_running());
    assert!(give(&mut rig).status().contains("1 not taken"));
}

#[test]
fn a_stack_that_shrinks_while_the_give_waits_for_a_line_counts_as_given() {
    let mut rig = collector(vec![
        stack(10, "Prismatic Taper", 5),
        item(11, "Prismatic Taper"),
    ]);
    give_tapers(&mut rig, "Collector");
    tick(&mut rig, 0.1);
    complete(&mut rig, 1, 10, 0);
    tick(&mut rig, 0.1);
    // The target's share of the stack goes a frame after the answer.
    rig.host.meta.owned_items[0].stack_size = 4;
    tick(&mut rig, 0.1);

    // The rest of the stack is asked for again; this time all of it goes.
    assert_eq!(vec![10, 10], gives(&rig));
    rig.host
        .meta
        .owned_items
        .retain(|item| item.object_id != 10);
    complete(&mut rig, 2, 10, 0);
    tick(&mut rig, 0.1);
    assert_eq!(vec![10, 10, 11], gives(&rig));
    give_eleven_and_finish(&mut rig);
    assert!(
        give(&mut rig)
            .finished_line()
            .ends_with("to give 3 item(s). 0"),
        "{}",
        give(&mut rig).finished_line()
    );
    assert!(!give(&mut rig).status().contains("not taken"));
}

// ---- the UB page's item giver ---------------------------------------------

/// Sets the page's item and receiver from the selection.
fn set_page(rig: &mut Rig, item: u32, receiver: u32) {
    rig.host.meta.selection.selected = Some(item);
    rig.with_call(|call, commands| commands.tools().give.borrow_mut().set_page_item(call));
    rig.host.meta.selection.selected = Some(receiver);
    rig.with_call(|call, commands| commands.tools().give.borrow_mut().set_page_receiver(call));
}

fn press(rig: &mut Rig) {
    rig.with_call(|call, commands| commands.tools().give.borrow_mut().press_page_button(call));
}

#[test]
fn the_page_gives_every_item_of_the_set_name_to_the_one_selected() {
    let mut rig = nearby("Mule", 5.0);
    // A nearer character of the same name is not the one that was selected.
    rig.host
        .meta
        .objects
        .push(standing("Mule", 101, 1.0 / 240.0, 0.0));
    owned(
        &mut rig,
        vec![
            stack(10, "Prismatic Taper", 10),
            item(11, "Personal Note"),
            stack(12, "Prismatic Taper", 3),
        ],
    );
    set_page(&mut rig, 10, MULE);
    assert_eq!("Prismatic Taper", give(&mut rig).page_item());
    assert_eq!("Mule", give(&mut rig).page_receiver());
    assert_eq!("Start", give(&mut rig).page_button_text());

    press(&mut rig);
    assert_eq!("Stop", give(&mut rig).page_button_text());
    assert_eq!(vec![10, 12], queued(&mut rig));
    assert!(rig.host.gives.iter().all(|give| give.1 == MULE));
    assert_eq!("Start", give(&mut rig).page_button_text());

    press(&mut rig);
    assert!(give(&mut rig).is_running());
    press(&mut rig);
    assert!(!give(&mut rig).is_running());
}

#[test]
fn the_page_delay_is_milliseconds_for_its_own_run_only() {
    let mut rig = nearby("Mule", 1.0);
    owned(&mut rig, vec![item(10, "Note"), item(11, "Note")]);
    set_page(&mut rig, 10, MULE);
    give(&mut rig).set_page_delay("500");
    press(&mut rig);
    tick(&mut rig, 0.1);
    assert_eq!(vec![10], gives(&rig));
    rig.host.meta.owned_items.remove(0);
    tick(&mut rig, 0.3);
    assert_eq!(vec![10], gives(&rig));
    tick(&mut rig, 0.3);
    assert_eq!(vec![10, 11], gives(&rig));
    press(&mut rig);

    // A run a command starts, and a blank field, keep to the setting (none
    // here).
    for by_page in [false, true] {
        rig.host.gives.clear();
        owned(&mut rig, vec![item(10, "Note"), item(11, "Note")]);
        if by_page {
            give(&mut rig).set_page_delay(" ");
            press(&mut rig);
        } else {
            rig.ub("give Note to Mule");
        }
        tick(&mut rig, 0.1);
        rig.host.meta.owned_items.remove(0);
        tick(&mut rig, 0.1);
        assert_eq!(vec![10, 11], gives(&rig), "{by_page}");
        press(&mut rig);
    }
}

#[test]
fn the_page_says_what_is_missing_or_wrong() {
    let mut rig = nearby("Mule", 1.0);
    owned(&mut rig, vec![item(10, "Note")]);
    press(&mut rig);
    // The mule is not an item that is carried.
    set_page(&mut rig, MULE, MULE);
    set_page(&mut rig, 10, MULE);
    for delay in ["fast", "-1", "60001"] {
        give(&mut rig).set_page_delay(delay);
        press(&mut rig);
        assert!(!give(&mut rig).is_running(), "{delay}");
    }
    give(&mut rig).set_page_delay("");
    rig.host.meta.objects.clear();
    press(&mut rig);
    let delay =
        "[UB] Error: ItemGiver: the delay must be a whole number of milliseconds, 0 to 60000";
    assert_eq!(
        vec![
            "[UB] Error: ItemGiver: no item set",
            "[UB] Error: ItemGiver: target is not an item you carry",
            delay,
            delay,
            delay,
            "[UB] Error: InventoryManager: player Mule not found",
        ],
        rig.messages()
    );
}

#[test]
fn the_page_gives_by_a_picked_profile_until_an_item_is_set() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![item(10, "Trade Pyreal"), item(11, "Personal Note")],
    );
    rig.services
        .item_giver_profiles
        .push(("trade".to_owned(), trade_profile()));
    assert_eq!(PAGE_BY_ITEM, give(&mut rig).page_profile());
    set_page(&mut rig, 11, MULE);

    give(&mut rig).set_page_profile("trade");
    press(&mut rig);
    assert_eq!(vec![10], queued(&mut rig));

    // Back to the item, by the picker or by setting one.
    give(&mut rig).set_page_profile(PAGE_BY_ITEM);
    press(&mut rig);
    assert_eq!(vec![11], queued(&mut rig));
    give(&mut rig).set_page_profile("trade");
    set_page(&mut rig, 11, MULE);
    assert_eq!(PAGE_BY_ITEM, give(&mut rig).page_profile());

    // A profile deleted since it was picked.
    give(&mut rig).set_page_profile("gone");
    press(&mut rig);
    assert!(!give(&mut rig).is_running());
    assert_eq!(
        "ItemGiver Profile does not exist: gone",
        give(&mut rig).refusal()
    );
}

#[test]
fn the_page_quantity_splits_a_stack_and_a_profile_does_not_read_it() {
    let mut rig = nearby("Mule", 1.0);
    let packs = vec![
        stack(10, "Trade Taper", 10),
        stack(11, "Trade Taper", 10),
        stack(12, "Trade Taper", 10),
    ];
    owned(&mut rig, packs);
    set_page(&mut rig, 10, MULE);
    give(&mut rig).set_page_count("14");
    press(&mut rig);
    queued(&mut rig);
    assert_eq!(vec![(10, MULE, 0), (11, MULE, 4)], rig.host.gives);

    for count in ["0", "-3", "some"] {
        rig.clear_messages();
        give(&mut rig).set_page_count(count);
        press(&mut rig);
        assert!(!give(&mut rig).is_running(), "{count}");
        assert_eq!(
            vec!["[UB] Error: ItemGiver: the quantity must be a whole number above 0"],
            rig.messages()
        );
    }

    // The profile gives everything it keeps, whatever the field says.
    rig.services
        .item_giver_profiles
        .push(("trade".to_owned(), trade_profile()));
    give(&mut rig).set_page_profile("trade");
    press(&mut rig);
    assert_eq!(vec![10, 11, 12], queued(&mut rig));
}

/// Another server's character may have the id of the one that was selected.
#[test]
fn the_page_gives_nothing_to_somebody_else_with_the_receivers_id() {
    let mut rig = nearby("Mule", 1.0);
    owned(&mut rig, vec![item(10, "Note")]);
    set_page(&mut rig, 10, MULE);
    rig.host.meta.objects = vec![standing("Stranger", MULE, 1.0 / 240.0, 0.0)];

    press(&mut rig);

    assert!(!give(&mut rig).is_running());
    assert_eq!("player Mule not found", give(&mut rig).refusal());
}

// ---- a target that takes one from a stack per give ------------------------

/// Runs the give to its end with every ask answered at once: the target
/// takes one from the stack asked for, however many were asked for, as a
/// non-player character that accepts an item by an emote does.
fn run_taking_one_at_a_time(rig: &mut Rig) {
    let mut revision = rig.host.meta.item_state.last_inventory_completion.revision;
    for _ in 0..500 {
        if !give(rig).is_running() {
            return;
        }
        let asked_before = rig.host.gives.len();
        tick(rig, 0.1);
        if rig.host.gives.len() > asked_before {
            let (asked, ..) = *rig.host.gives.last().expect("an ask");
            let packs = &mut rig.host.meta.owned_items;
            if let Some(index) = packs.iter().position(|item| item.object_id == asked) {
                packs[index].stack_size -= 1;
                if packs[index].stack_size == 0 {
                    packs.remove(index);
                }
            }
            revision += 1;
            complete(rig, revision, asked, 0);
        }
    }
    panic!("the give did not end");
}

/// Runs the give to its end with every ask answered at once: the target
/// takes what was asked for, the whole item for an amount of 0.
fn run_taking_what_is_asked(rig: &mut Rig) {
    let mut revision = rig.host.meta.item_state.last_inventory_completion.revision;
    for _ in 0..500 {
        if !give(rig).is_running() {
            return;
        }
        let asked_before = rig.host.gives.len();
        tick(rig, 0.1);
        if rig.host.gives.len() > asked_before {
            let (asked, _, amount) = *rig.host.gives.last().expect("an ask");
            let packs = &mut rig.host.meta.owned_items;
            if let Some(index) = packs.iter().position(|item| item.object_id == asked) {
                let size = packs[index].stack_size;
                let amount = i32::try_from(amount).expect("a small amount");
                if amount == 0 || amount >= size {
                    packs.remove(index);
                } else {
                    packs[index].stack_size = size - amount;
                }
            }
            revision += 1;
            complete(rig, revision, asked, 0);
        }
    }
    panic!("the give did not end");
}

fn stack_left(rig: &Rig, id: u32) -> Option<i32> {
    rig.host
        .meta
        .owned_items
        .iter()
        .find(|item| item.object_id == id)
        .map(|item| item.stack_size)
}

#[test]
fn the_page_with_no_quantity_gives_every_stack_whole_to_one_that_takes_one_at_a_time() {
    let mut rig = collector(vec![
        stack(10, "Prismatic Taper", 4),
        item(11, "Personal Note"),
        stack(12, "Prismatic Taper", 3),
        stack(13, "Prismatic Taper", 2),
    ]);
    set_page(&mut rig, 10, MULE);
    press(&mut rig);
    run_taking_one_at_a_time(&mut rig);

    let asked: Vec<(u32, u32)> = rig.host.gives.iter().map(|&(id, _, n)| (id, n)).collect();
    let mut expected = vec![(10, 0); 4];
    expected.extend([(12, 0); 3]);
    expected.extend([(13, 0); 2]);
    assert_eq!(expected, asked);
    assert!(rig.host.gives.iter().all(|give| give.1 == MULE));
    assert_eq!(
        vec![11],
        rig.host
            .meta
            .owned_items
            .iter()
            .map(|item| item.object_id)
            .collect::<Vec<_>>()
    );
    assert!(
        give(&mut rig)
            .finished_line()
            .ends_with("to give 9 item(s). 0"),
        "{}",
        give(&mut rig).finished_line()
    );
    assert!(give(&mut rig).status().contains("9 item(s) given"));
}

#[test]
fn the_page_quantity_gives_exactly_that_many_to_one_that_takes_one_at_a_time() {
    let mut rig = collector(vec![stack(10, "Trade Taper", 10)]);
    set_page(&mut rig, 10, MULE);
    give(&mut rig).set_page_count("4");
    press(&mut rig);
    run_taking_one_at_a_time(&mut rig);

    // The amount asked for comes down by what each give took.
    assert_eq!(
        vec![(10, MULE, 4), (10, MULE, 3), (10, MULE, 2), (10, MULE, 1)],
        rig.host.gives
    );
    assert_eq!(Some(6), stack_left(&rig, 10));
    assert!(
        give(&mut rig)
            .finished_line()
            .ends_with("to give 4 item(s). 0"),
        "{}",
        give(&mut rig).finished_line()
    );

    // A quantity that runs over a whole stack into the next.
    rig.host.gives.clear();
    owned(
        &mut rig,
        vec![stack(10, "Trade Taper", 3), stack(11, "Trade Taper", 10)],
    );
    give(&mut rig).set_page_count("5");
    press(&mut rig);
    run_taking_one_at_a_time(&mut rig);
    assert_eq!(
        vec![
            (10, MULE, 0),
            (10, MULE, 0),
            (10, MULE, 0),
            (11, MULE, 2),
            (11, MULE, 1)
        ],
        rig.host.gives
    );
    assert_eq!(None, stack_left(&rig, 10));
    assert_eq!(Some(8), stack_left(&rig, 11));
    assert!(
        give(&mut rig)
            .finished_line()
            .ends_with("to give 5 item(s). 0")
    );
}

#[test]
fn a_target_that_takes_whole_stacks_is_asked_once_per_stack() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![
            stack(10, "Prismatic Taper", 10),
            stack(11, "Prismatic Taper", 3),
        ],
    );
    set_page(&mut rig, 10, MULE);
    press(&mut rig);
    run_taking_what_is_asked(&mut rig);

    assert_eq!(vec![(10, MULE, 0), (11, MULE, 0)], rig.host.gives);
    assert!(rig.host.meta.owned_items.is_empty());
    assert!(
        give(&mut rig)
            .finished_line()
            .ends_with("to give 2 item(s). 0")
    );
}

#[test]
fn a_player_given_part_of_a_stack_is_asked_once() {
    let mut rig = nearby("Mule", 1.0);
    owned(
        &mut rig,
        vec![stack(10, "Trade Taper", 10), stack(11, "Trade Taper", 10)],
    );
    set_page(&mut rig, 10, MULE);
    give(&mut rig).set_page_count("14");
    press(&mut rig);
    run_taking_what_is_asked(&mut rig);

    assert_eq!(vec![(10, MULE, 0), (11, MULE, 4)], rig.host.gives);
    assert_eq!(Some(6), stack_left(&rig, 11));
    assert!(
        give(&mut rig)
            .finished_line()
            .ends_with("to give 5 item(s). 0"),
        "{}",
        give(&mut rig).finished_line()
    );
}

#[test]
fn a_stack_asked_for_again_waits_the_give_delay_between_asks() {
    let mut rig = collector(vec![stack(10, "Prismatic Taper", 3)]);
    rig.live.give_delay.set(0.5);
    give_tapers(&mut rig, "Collector");
    tick(&mut rig, 0.1);
    assert_eq!(vec![10], gives(&rig));
    rig.host.meta.owned_items[0].stack_size = 2;
    complete(&mut rig, 1, 10, 0);
    tick(&mut rig, 0.2);
    assert_eq!(vec![10], gives(&rig));
    tick(&mut rig, 0.4);
    assert_eq!(vec![10, 10], gives(&rig));
}

#[test]
fn a_stack_asked_for_again_that_gives_nothing_more_ends_the_run() {
    let mut rig = collector(vec![stack(10, "Prismatic Taper", 5)]);
    give_tapers(&mut rig, "Collector");
    tick(&mut rig, 0.1);
    rig.host.meta.owned_items[0].stack_size = 4;
    complete(&mut rig, 1, 10, 0);
    tick(&mut rig, 0.1);
    assert_eq!(vec![10, 10], gives(&rig));

    // The second ask is answered without an error but takes nothing.
    complete(&mut rig, 2, 10, 0);
    tick_until_asked(&mut rig, 3, 3.0);
    assert!(!give(&mut rig).is_running());
    assert_eq!(vec![10, 10], gives(&rig));
    assert_eq!(Some(4), stack_left(&rig, 10));
    assert!(give(&mut rig).status().contains("1 item(s) given"));
    assert!(give(&mut rig).status().contains("1 not taken"));
    assert!(
        give(&mut rig)
            .finished_line()
            .ends_with("to give 1 item(s). 1")
    );
}
