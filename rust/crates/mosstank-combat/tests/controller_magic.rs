//! The fight's magic arm: debuff receipts, rings, drains, ghosts, arcs,
//! the flight check and the streak (`CombatControllerTests`, third part).

mod common;

use ac_plugin_abi::combat::{AttackHeight, CombatMode, CombatTarget};
use ac_plugin_abi::items::ItemUseCompletion;
use ac_plugin_abi::magic::{CastCompletion, CastGate, SpellInfo};
use ac_plugin_abi::projectile::{ProjectilePathKind, ProjectilePathResult, ProjectilePathStatus};
use ac_plugin_abi::types::ChatLine;
use common::{
    FakeAutomation, Fight, debuff_only, equipment, fire_attack_rule, fixture_facts, game_info,
    in_mode, inventory_item, learned_debuff, magic_spell, only_rule, single_rule, skill, spell,
    target, target_with_health, wielded_caster,
};
use mosstank_automation::cast_tracker::{CastRequest, SpellCastTracker, SpellCastTrackerState};
use mosstank_automation::locks::item_use_lock;
use mosstank_data::damage::MonsterDamageType;
use mosstank_formats::gameinfo::VtankGameInfoDatabase;
use mosstank_settings::model::{CombatSettings, MeleeAttackHeight, UseArcsMode};
use mosstank_settings::monster::MonsterActionFlags;

use ac_plugin_abi::character::Training;

fn magic(targets: Vec<CombatTarget>, known: Vec<SpellInfo>) -> FakeAutomation {
    FakeAutomation {
        combat_snapshot: in_mode(CombatMode::Magic),
        targets,
        known_combat_spells: known,
        equipment_items: vec![wielded_caster(990)],
        ..FakeAutomation::default()
    }
}

fn ranged(maximum_range: f64) -> CombatSettings {
    CombatSettings {
        maximum_range,
        ..CombatSettings::default()
    }
}

fn completion(revision: i64, spell_id: u32, target_id: u32, error: u32) -> CastCompletion {
    CastCompletion {
        revision,
        spell_id,
        target_id,
        weenie_error: error,
    }
}

/// The imperil-then-bolt fight the receipt cases share.
fn imperil_then_bolt() -> Fight {
    let mut surface = magic(
        vec![target(10, "Drudge", 5.0, 0.0)],
        vec![learned_debuff(90, "Imperil Other VII")],
    );
    surface.known_attack_spells = vec![spell(100, "Incantation of Flame Bolt")];
    Fight::new(
        surface,
        only_rule(
            CombatSettings::default(),
            single_rule(
                MonsterActionFlags::IMPERIL | MonsterActionFlags::ATTACK,
                MonsterDamageType::Fire,
            ),
        ),
    )
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: MagicRuleDebuffsAndWaitsForServerReceiptBeforeAttack
#[test]
fn magic_rule_debuffs_and_waits_for_server_receipt_before_attack() {
    let mut fight = imperil_then_bolt();

    fight.toggle();
    fight.tick(0.25);
    assert_eq!(fight.surface.last_targeted_cast, (90, 10));
    assert!(!fight.surface.cast_spell_ids.contains(&100));

    fight.surface.last_cast_completion = completion(1, 90, 10, 0);
    fight.tick(0.25);
    assert!(fight.surface.cast_spell_ids.contains(&100));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: ALearnedDebuffCastIsReportedInFlightUntilTheServerAnswers
#[test]
fn a_learned_debuff_cast_is_reported_in_flight_until_the_server_answers() {
    let mut fight = imperil_then_bolt();
    assert!(!fight.controller.learned_debuff_cast_in_flight());

    fight.toggle();
    fight.tick(0.25);
    assert_eq!(fight.surface.last_targeted_cast, (90, 10));
    assert!(fight.controller.learned_debuff_cast_in_flight());

    fight.surface.last_cast_completion = completion(1, 90, 10, 0);
    fight.tick(0.25);
    assert!(!fight.controller.learned_debuff_cast_in_flight());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: TheServersAnswerToALearnedDebuffIsReadOnTheFrameWithoutATurn
#[test]
fn the_servers_answer_to_a_learned_debuff_is_read_on_the_frame_without_a_turn() {
    let mut fight = imperil_then_bolt();

    fight.toggle();
    fight.tick(0.25);
    assert!(fight.controller.learned_debuff_cast_in_flight());

    // No tick from here: the pass is held, only frames run.
    fight.surface.last_cast_completion = completion(1, 90, 10, 0);
    fight
        .controller
        .observe_learned_debuff_receipt(&mut fight.surface, 0.05);

    assert!(!fight.controller.learned_debuff_cast_in_flight());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: ABusyRefusalHoldsTheNextDebuffRequestForItsWait
#[test]
fn a_busy_refusal_holds_the_next_debuff_request_for_its_wait() {
    let mut fight = imperil_then_bolt();

    fight.toggle();
    fight.tick(0.25);
    assert_eq!(fight.surface.last_targeted_cast, (90, 10));
    let issued = fight.surface.cast_spell_ids.len();

    // The server's answer: refused, 0x1D, "You're too busy!".
    fight.surface.last_cast_completion = completion(1, 90, 10, 0x1D);
    fight
        .controller
        .observe_learned_debuff_receipt(&mut fight.surface, 0.05);
    assert!(!fight.controller.learned_debuff_cast_in_flight());

    // The next pass, a frame later: nothing new goes out.
    fight.tick(0.05);
    assert_eq!(fight.surface.cast_spell_ids.len(), issued);

    // Once the wait is up, the macro is free to try again.
    fight.tick(0.3);
    assert_eq!(fight.surface.cast_spell_ids.len(), issued + 1);
}

fn ring_of_fire() -> SpellInfo {
    SpellInfo {
        target_mask: 0,
        is_untargeted: true,
        ..magic_spell(110, "Cassius' Ring of Fire", 300)
    }
}

/// `CastRingScenario`.
fn cast_ring_scenario(
    known: &[SpellInfo],
    flags: MonsterActionFlags,
    distance: f32,
    ring_distance: f64,
) -> (u32, (u32, u32)) {
    let mut fight = Fight::new(
        magic(vec![target(10, "Drudge", distance, 0.0)], known.to_vec()),
        only_rule(
            CombatSettings {
                maximum_range: 40.0,
                ring_distance,
                ..CombatSettings::default()
            },
            single_rule(flags, MonsterDamageType::Fire),
        ),
    );
    fight.toggle();
    fight.tick(0.25);
    (
        fight.surface.last_untargeted_cast,
        fight.surface.last_targeted_cast,
    )
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: RingArmAlsoRequiresNoStreakColumnAndANonZeroTally
#[test]
fn ring_arm_also_requires_no_streak_column_and_a_non_zero_tally() {
    let known = [
        ring_of_fire(),
        magic_spell(102, "Flame Streak VII", 350),
        magic_spell(100, "Flame Bolt VII", 300),
    ];

    let (untargeted, targeted) = cast_ring_scenario(
        &known,
        MonsterActionFlags::RING | MonsterActionFlags::STREAK,
        3.0,
        5.0,
    );
    assert_eq!(untargeted, 0);
    assert_eq!(targeted.0, 102);

    // Ring only, but the monster is beyond RingDistance so the tally is
    // zero: the ring arm fails and the pass bolts.
    let (untargeted, targeted) = cast_ring_scenario(&known, MonsterActionFlags::RING, 12.0, 5.0);
    assert_eq!(untargeted, 0);
    assert_eq!(targeted.0, 100);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: TheRingArmAsksForComponentsAndNothingElse
#[test]
fn the_ring_arm_asks_for_components_and_nothing_else() {
    let mut surface = magic(
        vec![target(10, "Drudge", 3.0, 0.0)],
        vec![ring_of_fire(), magic_spell(100, "Flame Bolt VII", 300)],
    );
    // The client is not ready to start the ring this instant.
    surface.cast_gates.insert(110, CastGate::Refused);
    let mut fight = Fight::new(
        surface,
        only_rule(
            CombatSettings {
                maximum_range: 40.0,
                ring_distance: 5.0,
                minimum_ring_targets: 1,
                ..CombatSettings::default()
            },
            single_rule(MonsterActionFlags::RING, MonsterDamageType::Fire),
        ),
    );

    fight.toggle();
    fight.tick(0.25);

    assert_eq!(fight.surface.last_untargeted_cast, 0);
    assert_eq!(fight.surface.last_targeted_cast, (0, 0));
    assert!(fight.status().contains("Cassius' Ring of Fire"));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: OnlyAMonsterThePassFollowsAndHasNotGivenUpOnIsPointable
#[test]
fn only_a_monster_the_pass_follows_and_has_not_given_up_on_is_pointable() {
    let mut fight = Fight::new(
        magic(
            vec![target(10, "Drudge", 5.0, 0.0)],
            vec![magic_spell(100, "Flame Bolt VII", 300)],
        ),
        ranged(40.0),
    );

    // Nothing has been scanned yet, so nothing is pointable.
    assert!(!fight.controller.is_tracked_and_not_blacklisted(10));

    fight.toggle();
    fight.tick(0.25);

    assert!(fight.controller.is_tracked_and_not_blacklisted(10));
    assert!(!fight.controller.is_tracked_and_not_blacklisted(11));
    assert!(!fight.controller.is_tracked_and_not_blacklisted(0));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: WithNoEquipmentProjectionTheAttackStillWaitsForCombatMode
#[test]
fn with_no_equipment_projection_the_attack_still_waits_for_combat_mode() {
    let surface = FakeAutomation {
        combat_snapshot: in_mode(CombatMode::Peace),
        equipment_available: false,
        targets: vec![target(10, "Drudge", 5.0, 0.0)],
        known_combat_spells: vec![magic_spell(100, "Flame Bolt VII", 300)],
        ..FakeAutomation::default()
    };
    let mut fight = Fight::new(surface, fire_attack_rule(ranged(40.0)));
    fight.toggle();
    fight.tick(0.25);

    // Nothing is cast out of peace mode, and the mode is asked for.
    assert!(fight.surface.cast_spell_ids.is_empty());
    assert!(
        fight
            .surface
            .call_log
            .iter()
            .any(|call| call == "EnterMode:Magic"),
        "{:?}",
        fight.surface.call_log
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: TheDrainArmCastsWhatThePlannerChose
#[test]
fn the_drain_arm_casts_what_the_planner_chose() {
    let surface = magic(
        vec![CombatTarget {
            weenie_class_id: 1010,
            health_revision: 4,
            ..target_with_health(10, "Olthoi Slasher", 5.0, 0.0, 0.05)
        }],
        vec![
            magic_spell(1237, "Drain Health Other I", 100),
            magic_spell(1238, "Drain Health Other II", 150),
            magic_spell(1239, "Drain Health Other III", 200),
            magic_spell(2760, "Martyr's Hecatomb I", 100),
            magic_spell(2761, "Martyr's Hecatomb II", 150),
            magic_spell(2762, "Martyr's Hecatomb III", 200),
        ],
    );
    let settings = only_rule(
        CombatSettings {
            maximum_range: 40.0,
            monster_facts: fixture_facts(),
            ..CombatSettings::default()
        },
        single_rule(MonsterActionFlags::ATTACK, MonsterDamageType::DrainAuto),
    );
    let mut fight = Fight::with_game_info(surface, settings, game_info());
    fight.toggle();
    fight.tick(0.25);

    // The database lists this monster as unaffectable by magic, so no
    // drain may be planned at all; among the martyrs the plan takes the
    // best monster health taken off per millisecond spent.
    assert_eq!(fight.surface.last_targeted_cast, (2761, 10));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: CastsNoOneEverAnswersGetTheMonsterDeleted
#[test]
fn casts_no_one_ever_answers_get_the_monster_deleted() {
    let settings = fire_attack_rule(CombatSettings {
        maximum_range: 40.0,
        ghost_monster_spell_attempt_count: 3,
        delete_ghost_monsters: true,
        monster_facts: fixture_facts(),
        ..CombatSettings::default()
    });
    let mut fight = Fight::new(
        magic(
            vec![target(10, "Olthoi Slasher", 5.0, 0.0)],
            vec![magic_spell(100, "Flame Bolt VII", 300)],
        ),
        settings,
    );
    fight.toggle();

    // One pass issues the cast; the rule track is then held while it is in
    // flight, which is what the whole re-issue mechanism exists for.
    fight.tick(0.25);
    assert!(fight.surface.cast_spell_ids.contains(&100));
    assert_eq!(
        fight.controller.cast_tracker().borrow().state(),
        SpellCastTrackerState::AwaitingLaunch
    );

    // The server never acknowledges it: the tracker re-sends every 200 ms,
    // and each re-send is one more unanswered attempt. (The tracker's
    // events reach the fight when it next reads them.)
    let tracker = fight.controller.cast_tracker();
    for _ in 0..10 {
        tracker.borrow_mut().advance(0.1);
        fight.with(|controller, cx| controller.drain_cast_events(cx));
    }

    assert_eq!(fight.surface.dismissed_ghosts, [10]);
    assert!(
        fight
            .surface
            .posted_system_messages
            .iter()
            .any(|line| line.contains("Deleting ghost monster Olthoi Slasher"))
    );

    // Deleting it is the whole consequence. There is no permanent verdict
    // on the monster, so the very next pass picks it again.
    fight.surface.cast_spell_ids.clear();
    fight.tick(0.25);
    assert!(fight.surface.cast_spell_ids.contains(&100));
}

/// The host's frames for this long: the cast tracker moves on each of them.
fn frames(fight: &mut Fight, seconds: f64) {
    let tracker = fight.controller.cast_tracker();
    let mut left = seconds;
    while left > 0.0 {
        tracker.borrow_mut().advance(0.25);
        fight.with(|controller, cx| controller.drain_cast_events(cx));
        left -= 0.25;
    }
}

/// The attack holds the turn for this long, after a break this long. As the
/// scheduler has it, a cast in flight holds the pass, and each turn is
/// handed all the time since the last one, the break included.
fn attack_after_break(fight: &mut Fight, idle: f64, seconds: f64) {
    fight.set_paused(false);
    let mut since_asked = idle;
    let mut left = seconds;
    while left > 0.0 {
        if !fight.controller.cast_tracker().borrow().is_busy() {
            fight.tick(since_asked);
            since_asked = 0.0;
        }
        frames(fight, 0.25);
        since_asked += 0.25;
        left -= 0.25;
    }
    // The last cast's end is the end of the attack.
    while fight.controller.cast_tracker().borrow().is_busy() {
        frames(fight, 0.25);
    }
}

/// Something else has the turn for this long: the character casts on itself.
fn casts_on_itself(fight: &mut Fight, seconds: f64) {
    fight.set_paused(true);
    let tracker = fight.controller.cast_tracker();
    let mut left = seconds;
    while left > 0.0 {
        tracker.borrow_mut().begin(&CastRequest::new(
            500,
            "Heal Self VII",
            1,
            "yourself",
            false,
        ));
        frames(fight, 5.0);
        left -= 5.0;
    }
}

fn stalled_fight(name: &str, by_health_tracker: bool, stale_seconds: f64) -> Fight {
    let surface = magic(
        vec![CombatTarget {
            health_revision: 3,
            ..target(10, name, 5.0, 0.0)
        }],
        vec![magic_spell(100, "Flame Bolt VII", 300)],
    );
    let settings = fire_attack_rule(CombatSettings {
        maximum_range: 40.0,
        // Only the health rule is under test, not the unanswered casts'.
        delete_ghost_monsters: false,
        delete_ghost_monsters_by_health_tracker: by_health_tracker,
        ghost_delete_health_tracker_seconds: stale_seconds,
        monster_facts: fixture_facts(),
        ..CombatSettings::default()
    });
    let mut fight = Fight::new(surface, settings);
    fight.toggle();
    fight
}

/// `StalledHealthScenario`: half a minute of attacks nothing comes of.
fn stalled_health_scenario(
    name: &str,
    by_health_tracker: bool,
    stale_seconds: f64,
) -> FakeAutomation {
    let mut fight = stalled_fight(name, by_health_tracker, stale_seconds);
    attack_after_break(&mut fight, 0.0, 30.0);
    fight.tick(7.0);
    fight.surface
}

fn wound(fight: &mut Fight, health: f32) {
    let monster = &mut fight.surface.targets[0];
    monster.is_health_known = true;
    monster.health_fraction = health;
    monster.health_revision += 1;
}

#[test]
fn a_break_from_the_attack_does_not_make_a_wounded_monster_a_ghost() {
    let mut fight = stalled_fight("Olthoi Slasher", true, 30.0);
    attack_after_break(&mut fight, 0.0, 5.0);
    wound(&mut fight, 0.24);
    attack_after_break(&mut fight, 0.0, 5.0);

    // Longer than the stall time, spent on the character itself.
    casts_on_itself(&mut fight, 45.0);
    assert!(fight.surface.dismissed_ghosts.is_empty());

    // The turn that comes back is handed the whole break, and sweeps.
    attack_after_break(&mut fight, 45.0, 10.0);
    fight.tick(7.0);
    assert!(fight.surface.dismissed_ghosts.is_empty());
    assert_eq!(fight.controller.target_id(), 10);
}

#[test]
fn attack_time_before_and_after_a_break_adds_up() {
    let mut fight = stalled_fight("Olthoi Slasher", true, 30.0);
    attack_after_break(&mut fight, 0.0, 15.0);
    casts_on_itself(&mut fight, 60.0);
    attack_after_break(&mut fight, 60.0, 10.0);
    fight.tick(7.0);
    assert!(fight.surface.dismissed_ghosts.is_empty(), "25 s of attacks");
    // That tick cast once more: ten seconds in all.
    attack_after_break(&mut fight, 0.0, 10.0);
    fight.tick(7.0);
    assert_eq!(fight.surface.dismissed_ghosts, [10], "past 30 s");
}

#[test]
fn a_health_report_newer_than_the_last_scan_keeps_the_monster() {
    let mut fight = stalled_fight("Olthoi Slasher", true, 10.0);
    fight.settings.scan_interval_seconds = 1000.0;
    attack_after_break(&mut fight, 0.0, 5.0);
    // Reported between two scans.
    wound(&mut fight, 0.5);
    attack_after_break(&mut fight, 0.0, 10.0);
    // The scan is not due: the sweep has to ask the client.
    fight.tick(7.0);
    assert!(fight.surface.dismissed_ghosts.is_empty());
}

#[test]
fn a_cast_nothing_more_is_sent_of_is_no_attack() {
    let mut fight = stalled_fight("Olthoi Slasher", true, 10.0);
    for _ in 0..6 {
        fight.set_paused(false);
        fight.tick(7.0);
        assert!(fight.controller.cast_tracker().borrow().is_busy());
        fight.controller.on_world_hold_began(&mut fight.surface);
        frames(&mut fight, 5.0);
    }
    assert!(fight.surface.dismissed_ghosts.is_empty());
}

#[test]
fn a_cast_that_took_the_attacks_place_is_no_attack() {
    let mut fight = stalled_fight("Olthoi Slasher", true, 10.0);
    for _ in 0..6 {
        fight.set_paused(false);
        fight.tick(7.0);
        assert!(fight.controller.cast_tracker().borrow().is_busy());
        casts_on_itself(&mut fight, 5.0);
    }
    assert!(fight.surface.dismissed_ghosts.is_empty());
}

// The ring goes off for the monsters around the character; the one fought
// is attacked by it only when it stands among them.
#[test]
fn a_ring_is_an_attack_only_at_what_stands_inside_it() {
    for (distance, forgets) in [(3.0, true), (12.0, false)] {
        let mut settings = only_rule(
            CombatSettings {
                maximum_range: 40.0,
                ring_distance: 5.0,
                minimum_ring_targets: 1,
                delete_ghost_monsters: false,
                ghost_delete_health_tracker_seconds: 10.0,
                monster_facts: fixture_facts(),
                ..CombatSettings::default()
            },
            single_rule(MonsterActionFlags::RING, MonsterDamageType::Fire),
        );
        let first = common::rule_with(
            "name#^Olthoi",
            mosstank_settings::monster::MonsterRuleActions {
                priority: 4,
                ..settings.rules[0].actions().clone()
            },
        );
        settings.rules.insert(0, first);
        let mut fight = Fight::new(
            magic(
                vec![
                    target(20, "Drudge", 3.0, 0.0),
                    target(10, "Olthoi Slasher", distance, 0.0),
                ],
                vec![ring_of_fire(), magic_spell(100, "Flame Bolt VII", 300)],
            ),
            settings,
        );
        fight.toggle();
        attack_after_break(&mut fight, 0.0, 30.0);
        fight.tick(7.0);
        assert_eq!(fight.controller.target_id(), 10, "{distance}");
        assert_eq!(fight.surface.last_untargeted_cast, 110, "{distance}");
        assert_eq!(
            fight.surface.dismissed_ghosts.contains(&10),
            forgets,
            "{distance}"
        );
    }
}

/// What a debuff goes out from.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Source {
    Learned,
    Wand,
    /// A weapon that casts it when it strikes.
    Weapon,
    /// A phial, thrown.
    Thrown,
}

/// What comes of it, a second after it went out.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Answer {
    Silent,
    Refused(u32),
    Lands,
    /// Answered as done, and the monster resisted.
    Resisted,
    /// Answered as done, and not a word of the debuff.
    NothingCame,
    /// The swing never starts its charge.
    NeverSent,
}

const TOO_BUSY: u32 = 0x1D;

impl Source {
    /// The debuff's own name.
    fn spell_name(self) -> &'static str {
        if self == Self::Thrown {
            "Imperil Other I"
        } else {
            "Imperil Other VII"
        }
    }
}

fn debuff_fight(source: Source, attacks: bool) -> Fight {
    let imperil = learned_debuff(90, "Imperil Other VII");
    let mut surface = if source == Source::Thrown {
        FakeAutomation {
            tracks_attack_requests: true,
            ..imperil_phial_surface()
        }
    } else {
        FakeAutomation {
            spell_lookup: vec![imperil.clone()],
            ..magic(Vec::new(), Vec::new())
        }
    };
    surface.targets = vec![target(10, "Olthoi Slasher", 2.0, 0.0)];
    surface.known_attack_spells = vec![spell(100, "Incantation of Flame Bolt")];
    let mut flags = MonsterActionFlags::IMPERIL;
    if attacks {
        flags |= MonsterActionFlags::ATTACK;
    }
    let mut settings = only_rule(
        CombatSettings {
            monster_facts: fixture_facts(),
            ..CombatSettings::default()
        },
        single_rule(flags, MonsterDamageType::Fire),
    );
    match source {
        Source::Learned => surface.known_combat_spells = vec![imperil],
        Source::Wand => {
            let mut lens = inventory_item(800, "Imperil Lens", 0x8000, 90, true);
            lens.item_spellcraft = 400;
            surface.item_entries = vec![lens];
            settings.combat_item_object_ids.insert(800);
        }
        Source::Weapon => {
            let mut sword = inventory_item(800, "Imperil Sword", 1, 0, true);
            sword.item_spellcraft = 400;
            sword.appraised_spell_ids = vec![90];
            surface.item_entries = vec![sword];
            surface.combat_snapshot = in_mode(CombatMode::Melee);
            surface.tracks_attack_requests = true;
            settings.combat_item_object_ids.insert(800);
        }
        Source::Thrown => {
            // In hand already.
            surface.item_entries[0].equipped_location = 0x0010_0000;
            surface.equipment_items.push(wielded_caster(990));
            settings
                .consumable_names
                .insert("Iron Phial of Imperil".to_owned());
        }
    }
    let mut fight = Fight::with_game_info(surface, settings, game_info());
    fight.toggle();
    fight
}

/// The server's word on the debuff in flight.
fn answer_debuff(fight: &mut Fight, source: Source, answer: Answer) {
    let error = match answer {
        Answer::Silent | Answer::NeverSent => return,
        Answer::Refused(error) => error,
        _ => 0,
    };
    let surface = &mut fight.surface;
    match source {
        Source::Learned => {
            let revision = surface.last_cast_completion.revision + 1;
            surface.last_cast_completion = completion(revision, 90, 10, error);
        }
        Source::Wand => {
            surface.last_item_completion = ItemUseCompletion {
                revision: surface.last_item_completion.revision + 1,
                source_id: 800,
                target_id: 10,
                weenie_error: error,
            };
        }
        Source::Weapon | Source::Thrown => {
            surface.combat_snapshot.server_response_pending = false;
            surface.combat_snapshot.completion_revision += 1;
            surface.combat_snapshot.completion_weenie_error = error;
        }
    }
    let text = match answer {
        Answer::Lands => format!("You cast {} on Olthoi Slasher", source.spell_name()),
        Answer::Resisted => "Olthoi Slasher resists your spell".to_owned(),
        _ => return,
    };
    let sequence = surface.chat_messages.len() as u64 + 1;
    surface.chat_messages.push(ChatLine {
        sequence,
        text,
        log_text_type: 0x07,
        ..ChatLine::default()
    });
}

/// The attack has the turn for this long, after a break this long, or until
/// the monster is deleted; how long that was. As the scheduler has it, a
/// learned debuff and a wand's hold the pass and only frames run.
fn debuff_after_break(
    fight: &mut Fight,
    source: Source,
    answer: Answer,
    idle: f64,
    seconds: f64,
) -> f64 {
    const FRAME: f64 = 0.25;
    fight.set_paused(false);
    let mut since_turn = idle;
    let mut age = 0.0;
    let mut spent = 0.0;
    while spent < seconds && fight.surface.dismissed_ghosts.is_empty() {
        let held = fight.controller.learned_debuff_cast_in_flight()
            || fight.controller.held_item_cast_in_flight();
        if held || fight.controller.has_pending_item_debuff() {
            age += FRAME;
            if answer == Answer::NeverSent {
                fight.surface.combat_snapshot.build_in_progress = false;
            } else if fight.surface.combat_snapshot.request_in_progress {
                fight.surface.fill_power_bar();
            }
            if (age - 1.0_f64).abs() < 0.01 {
                answer_debuff(fight, source, answer);
            }
        } else {
            age = 0.0;
        }
        since_turn += FRAME;
        if held {
            fight
                .controller
                .observe_learned_debuff_receipt(&mut fight.surface, FRAME);
            fight.with(|controller, cx| controller.observe_held_item_cast(cx, FRAME));
        } else {
            fight.tick(since_turn);
            since_turn = 0.0;
        }
        spent += FRAME;
    }
    spent
}

fn debuffs_sent(fight: &Fight, source: Source) -> usize {
    match source {
        Source::Learned => fight.surface.cast_spell_ids.len(),
        Source::Wand => usize::try_from(fight.surface.apply_count).unwrap(),
        Source::Weapon | Source::Thrown => usize::try_from(fight.surface.begin_count).unwrap(),
    }
}

fn failing_debuffs_forget_the_monster(source: Source, answers: &[Answer]) {
    for &answer in answers {
        for attacks in [false, true] {
            let mut fight = debuff_fight(source, attacks);
            let spent = debuff_after_break(&mut fight, source, answer, 0.0, 300.0);
            let case = format!("{source:?} {answer:?}, attacks: {attacks}, {spent} s");
            assert_eq!(fight.surface.dismissed_ghosts, [10], "{case}");
            // The stall time of 30 s, the turns between and the sweep's.
            assert!((30.0..60.0).contains(&spent), "{case}");
            assert!(!fight.surface.cast_spell_ids.contains(&100), "{case}");
            assert!(
                fight
                    .surface
                    .posted_system_messages
                    .iter()
                    .any(|line| line.ends_with("due to HP tracker notification.")),
                "{case}"
            );
        }
    }
}

#[test]
fn learned_debuffs_that_fail_make_the_monster_a_ghost() {
    failing_debuffs_forget_the_monster(Source::Learned, &[Answer::Refused(0x4), Answer::Silent]);
}

#[test]
fn wand_debuffs_that_fail_make_the_monster_a_ghost() {
    failing_debuffs_forget_the_monster(
        Source::Wand,
        &[Answer::Refused(0x4), Answer::Silent, Answer::NothingCame],
    );
}

#[test]
fn weapon_debuffs_that_fail_make_the_monster_a_ghost() {
    failing_debuffs_forget_the_monster(
        Source::Weapon,
        &[Answer::Refused(0x4), Answer::Silent, Answer::NothingCame],
    );
}

#[test]
fn thrown_debuffs_that_fail_make_the_monster_a_ghost() {
    failing_debuffs_forget_the_monster(
        Source::Thrown,
        &[Answer::Refused(0x4), Answer::Silent, Answer::NothingCame],
    );
}

/// Debuffs answered this way, a minute's break after each.
fn debuffs_and_breaks_keep_the_monster(source: Source, answer: Answer, seconds: f64) {
    // The attack keeps the monster as the target once the debuff is up. (Its
    // own casts never end here, so none of their time counts.)
    let mut fight = debuff_fight(source, true);
    for _ in 0..100 {
        debuff_after_break(&mut fight, source, answer, 61.0, seconds);
        fight.set_paused(true);
    }
    assert!(debuffs_sent(&fight, source) >= 45, "{source:?} {answer:?}");
    assert!(
        fight.surface.dismissed_ghosts.is_empty(),
        "{source:?} {answer:?}"
    );
}

#[test]
fn debuffs_that_land_never_make_the_monster_a_ghost() {
    for source in [
        Source::Learned,
        Source::Wand,
        Source::Weapon,
        Source::Thrown,
    ] {
        debuffs_and_breaks_keep_the_monster(source, Answer::Lands, 3.0);
    }
}

#[test]
fn too_busy_to_debuff_never_makes_the_monster_a_ghost() {
    for source in [
        Source::Learned,
        Source::Wand,
        Source::Weapon,
        Source::Thrown,
    ] {
        debuffs_and_breaks_keep_the_monster(source, Answer::Refused(TOO_BUSY), 3.0);
    }
}

// The use a resist answered runs to its timeout all the same.
#[test]
fn a_monster_that_resists_an_items_debuff_is_no_ghost() {
    for source in [Source::Wand, Source::Weapon, Source::Thrown] {
        let mut fight = debuff_fight(source, false);
        debuff_after_break(&mut fight, source, Answer::Resisted, 0.0, 300.0);
        assert!(debuffs_sent(&fight, source) > 10, "{source:?}");
        assert!(fight.surface.dismissed_ghosts.is_empty(), "{source:?}");
    }
}

#[test]
fn a_weapon_debuff_that_never_leaves_the_client_is_no_attack() {
    for source in [Source::Weapon, Source::Thrown] {
        let mut fight = debuff_fight(source, false);
        debuff_after_break(&mut fight, source, Answer::NeverSent, 0.0, 300.0);
        assert!(debuffs_sent(&fight, source) > 10, "{source:?}");
        assert!(fight.surface.dismissed_ghosts.is_empty(), "{source:?}");
    }
}

#[test]
fn a_break_in_a_weapon_debuff_is_no_attack() {
    for source in [Source::Weapon, Source::Thrown] {
        let mut fight = debuff_fight(source, false);
        for _ in 0..10 {
            // The turn is lost with the swing sent and not yet answered.
            debuff_after_break(&mut fight, source, Answer::Silent, 61.0, 1.0);
            fight.set_paused(true);
        }
        assert!(debuffs_sent(&fight, source) >= 5, "{source:?}");
        assert!(fight.surface.dismissed_ghosts.is_empty(), "{source:?}");
    }
}

#[test]
fn a_debuff_unanswered_while_the_world_is_held_is_no_attack() {
    let mut fight = debuff_fight(Source::Learned, false);
    for _ in 0..5 {
        debuff_after_break(&mut fight, Source::Learned, Answer::Silent, 0.0, 0.5);
        assert!(fight.controller.learned_debuff_cast_in_flight());
        fight.controller.on_world_hold_began(&mut fight.surface);
        fight
            .controller
            .observe_learned_debuff_receipt(&mut fight.surface, 20.0);
    }
    fight.set_paused(false);
    fight.tick(7.0);
    assert!(fight.surface.dismissed_ghosts.is_empty());
}

/// A fight with one weapon that also casts Imperil when it strikes.
fn weapon_fight() -> Fight {
    let mut fight = debuff_fight(Source::Weapon, true);
    fight.surface.equipment_items = vec![common::wielded_planned_weapon(800)];
    fight.settings.scan_interval_seconds = 0.05;
    fight
}

/// The attack holds the turn this long, or until the monster is deleted;
/// how long that was. The swing steps on every frame, the pass every
/// quarter second. An ordinary swing is answered in a quarter second with
/// nothing to show for it, a debuff this long after it went out; one that
/// lands says so `line_lead` seconds before that.
fn fight_with_weapon(
    fight: &mut Fight,
    debuffs: Option<Answer>,
    answered_after: f64,
    line_lead: f64,
    seconds: f64,
) -> f64 {
    const FRAME: f64 = 0.05;
    let mut flags = MonsterActionFlags::ATTACK;
    if debuffs.is_some() {
        flags |= MonsterActionFlags::IMPERIL;
    }
    fight.settings.rules = vec![single_rule(flags, MonsterDamageType::Auto)];
    let mut spent = 0.0;
    let mut waited = 0.0;
    let mut is_debuff = false;
    let mut line_said = false;
    let mut frame = 0;
    while spent < seconds && fight.surface.dismissed_ghosts.is_empty() {
        if fight.surface.combat_snapshot.request_in_progress {
            fight.surface.fill_power_bar();
            is_debuff = fight.controller.has_pending_item_debuff();
            waited = 0.0;
            line_said = false;
        }
        fight
            .controller
            .drive_swing_executor(&mut fight.surface, FRAME);
        if fight.surface.combat_snapshot.server_response_pending {
            waited += FRAME;
            let (answer, after) = if is_debuff {
                (debuffs.unwrap_or(Answer::Silent), answered_after)
            } else {
                (Answer::NothingCame, 0.25)
            };
            if answer == Answer::Lands && !line_said && waited + 0.01 >= after - line_lead {
                line_said = true;
                let sequence = fight.surface.chat_messages.len() as u64 + 1;
                fight.surface.chat_messages.push(ChatLine {
                    sequence,
                    text: "You cast Imperil Other VII on Olthoi Slasher".to_owned(),
                    log_text_type: 0x07,
                    ..ChatLine::default()
                });
            }
            if waited + 0.01 >= after {
                let answer = if answer == Answer::Lands {
                    Answer::NothingCame
                } else {
                    answer
                };
                answer_debuff(fight, Source::Weapon, answer);
            }
        }
        frame += 1;
        if frame % 5 == 0 {
            fight.tick(5.0 * FRAME);
        }
        spent += FRAME;
    }
    spent
}

/// One ordinary swing, sent and answered.
fn one_swing(fight: &mut Fight) {
    let released = fight.surface.release_count;
    fight_with_weapon(fight, None, 0.0, 0.0, 1.0);
    assert!(fight.surface.release_count > released);
}

#[test]
fn a_weapon_debuff_that_lands_after_a_swing_is_no_attack() {
    // Said as the swing ends, and well before it.
    for line_lead in [0.0, 3.0] {
        let mut fight = weapon_fight();
        for round in 0..12 {
            fight.set_paused(false);
            fight.settings.rules = vec![single_rule(
                MonsterActionFlags::ATTACK,
                MonsterDamageType::Auto,
            )];
            fight.tick(61.0);
            assert!(
                fight.surface.dismissed_ghosts.is_empty(),
                "round {round}, line {line_lead} s early"
            );
            one_swing(&mut fight);
            let sent = fight.surface.chat_messages.len();
            fight_with_weapon(&mut fight, Some(Answer::Lands), 4.0, line_lead, 5.0);
            assert_eq!(fight.surface.chat_messages.len(), sent + 1, "{round}");
            assert!(
                fight.surface.dismissed_ghosts.is_empty(),
                "round {round}, line {line_lead} s early"
            );
            fight.set_paused(true);
        }
    }
}

#[test]
fn a_weapon_debuff_unanswered_after_a_swing_counts_once() {
    let mut fight = weapon_fight();
    one_swing(&mut fight);
    let spent = fight_with_weapon(&mut fight, Some(Answer::Silent), 0.0, 0.0, 300.0);
    assert_eq!(fight.surface.dismissed_ghosts, [10]);
    // Two of fifteen seconds, and the sweep's turn.
    assert!((29.0..38.0).contains(&spent), "{spent}");
}

#[test]
fn a_weapon_debuff_refused_as_busy_or_resisted_after_a_swing_is_no_attack() {
    for answer in [Answer::Refused(TOO_BUSY), Answer::Resisted] {
        let mut fight = weapon_fight();
        one_swing(&mut fight);
        // Swings also go out between the debuffs, and their time does
        // count: this is short enough for those.
        let sent = fight.surface.peers.attempts.len();
        fight_with_weapon(&mut fight, Some(answer), 2.0, 0.0, 90.0);
        assert!(fight.surface.dismissed_ghosts.is_empty(), "{answer:?}");
        let sent = fight.surface.peers.attempts.len() - sent;
        assert!(sent >= 8, "{answer:?}: {sent}");
    }
}

#[test]
fn swings_alone_still_make_the_monster_a_ghost_on_time() {
    for debuffed_first in [false, true] {
        let mut fight = weapon_fight();
        one_swing(&mut fight);
        if debuffed_first {
            fight_with_weapon(&mut fight, Some(Answer::Lands), 1.0, 0.0, 1.75);
        }
        let spent = fight_with_weapon(&mut fight, None, 0.0, 0.0, 300.0);
        assert_eq!(fight.surface.dismissed_ghosts, [10]);
        assert!((25.0..45.0).contains(&spent), "{debuffed_first}: {spent}");
    }
}

// A fellow hits the monster late in a debuff nobody answers. The time from
// before that says nothing: the stall time runs from the report.
#[test]
fn a_failed_debuff_counts_only_from_the_last_health_report() {
    const FRAME: f64 = 0.25;
    let mut wrong = Vec::new();
    for source in [
        Source::Learned,
        Source::Wand,
        Source::Weapon,
        Source::Thrown,
    ] {
        // How long the debuff keeps the attack's turn away.
        let held_for = match source {
            Source::Learned => SpellCastTracker::WORST_CASE_BUSY_SECONDS,
            Source::Wand => item_use_lock::HELD_ITEM_CAST_SECONDS,
            _ => 0.0,
        };
        for hurt_at in [12.0, 13.0, 14.0] {
            let mut fight = debuff_fight(source, false);
            let (mut spent, mut since_turn, mut age) = (0.0, 0.0, 0.0);
            while spent < 120.0 && fight.surface.dismissed_ghosts.is_empty() {
                spent += FRAME;
                since_turn += FRAME;
                if fight.controller.learned_debuff_cast_in_flight()
                    || fight.controller.has_pending_item_debuff()
                {
                    age += FRAME;
                } else {
                    age = 0.0;
                }
                if (spent - hurt_at).abs() < 0.01 {
                    wound(&mut fight, 0.5);
                }
                if fight.surface.combat_snapshot.request_in_progress {
                    fight.surface.fill_power_bar();
                }
                fight
                    .controller
                    .observe_learned_debuff_receipt(&mut fight.surface, FRAME);
                if age == 0.0 || age > held_for {
                    fight.tick(since_turn);
                    since_turn = 0.0;
                }
                fight.with(|controller, cx| controller.observe_held_item_cast(cx, FRAME));
            }
            let after = spent - hurt_at;
            if !(29.5..48.0).contains(&after) {
                wrong.push(format!(
                    "{source:?}, hurt at {hurt_at} s: deleted {after} s later"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_cast_counts_only_from_the_last_health_report() {
    let mut fight = stalled_fight("Olthoi Slasher", true, 3.0);
    fight.tick(0.25);
    assert!(fight.controller.cast_tracker().borrow().is_busy());
    frames(&mut fight, 4.0);
    wound(&mut fight, 0.5);
    // A pass that leaves the cast in flight alone.
    fight.surface.cast_gates.insert(100, CastGate::Busy);
    fight.tick(0.25);
    // It ends unanswered a second later.
    frames(&mut fight, 1.0);
    assert!(!fight.controller.cast_tracker().borrow().is_busy());
    fight.tick(7.0);
    assert!(fight.surface.dismissed_ghosts.is_empty());
}

// The swing's frame driver keeps running through a held wand's cast.
#[test]
fn a_wand_debuff_after_a_swing_takes_its_own_time_once() {
    const FRAME: f64 = 0.05;
    let mut fight = debuff_fight(Source::Wand, true);
    fight.surface.equipment_items = vec![common::wielded_planned_weapon(991)];
    fight.surface.combat_snapshot = in_mode(CombatMode::Melee);
    fight.surface.tracks_attack_requests = true;
    fight.settings.scan_interval_seconds = 0.05;
    // The swing is the weapon's; the lens is listed after it.
    fight.settings.combat_item_object_ids.clear();
    common::profile_fixture_weapon(&mut fight.settings);
    one_swing(&mut fight);

    fight.settings.combat_item_object_ids.insert(800);
    fight.settings.rules = vec![single_rule(
        MonsterActionFlags::ATTACK | MonsterActionFlags::IMPERIL,
        MonsterDamageType::Auto,
    )];
    let started = fight.controller.clock_seconds();
    let mut since_turn = 0.0;
    let mut spent = 0.0;
    while spent < 60.0 && fight.surface.dismissed_ghosts.is_empty() {
        spent += FRAME;
        since_turn += FRAME;
        // The host's order; a cast in flight holds the pass.
        fight
            .controller
            .drive_swing_executor(&mut fight.surface, FRAME);
        if !fight.controller.held_item_cast_in_flight() {
            fight.tick(since_turn);
            since_turn = 0.0;
        }
        fight.with(|controller, cx| controller.observe_held_item_cast(cx, FRAME));
    }
    let clock = fight.controller.clock_seconds() - started;
    assert!(
        fight.surface.dismissed_ghosts == [10]
            && (29.0..38.0).contains(&spent)
            && (clock - spent).abs() < 0.5,
        "{:?} after {spent:.1} s, {clock:.1} s on the fight's clock, {} casts: {}",
        fight.surface.dismissed_ghosts,
        fight.surface.apply_count,
        fight.status()
    );
}

#[test]
fn one_long_wait_for_a_debuff_is_no_long_attack() {
    let mut fight = debuff_fight(Source::Learned, false);
    fight.tick(0.25);
    assert!(fight.controller.learned_debuff_cast_in_flight());
    fight.tick(120.0);
    assert!(!fight.surface.cast_spell_ids.is_empty());
    assert!(fight.surface.dismissed_ghosts.is_empty());
}

#[test]
fn one_long_frame_is_no_long_attack() {
    let mut fight = stalled_fight("Olthoi Slasher", true, 30.0);
    fight.tick(0.25);
    let tracker = fight.controller.cast_tracker();
    assert!(tracker.borrow().is_busy());
    tracker.borrow_mut().advance(120.0);
    fight.tick(120.0);
    assert!(fight.surface.dismissed_ghosts.is_empty());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: OnlyAMonsterWithAKnownHealthCeilingCanGoStaleIntoAGhost
#[test]
fn only_a_monster_with_a_known_health_ceiling_can_go_stale_into_a_ghost() {
    let listed = stalled_health_scenario("Olthoi Slasher", true, 10.0);
    assert!(!listed.dismissed_ghosts.is_empty());
    assert!(listed.dismissed_ghosts.iter().all(|&id| id == 10));
    assert!(
        listed
            .posted_system_messages
            .iter()
            .any(|line| line.contains("due to HP tracker notification"))
    );

    // The database does not list "Drudge", so the client is never told
    // this monster's health in points and its silence means nothing.
    assert!(
        stalled_health_scenario("Drudge", true, 10.0)
            .dismissed_ghosts
            .is_empty()
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: ForgettingASilentMonsterIsAProfileChoice
#[test]
fn forgetting_a_silent_monster_is_a_profile_choice() {
    for (by_health_tracker, forgets) in [(true, true), (false, false)] {
        let surface = stalled_health_scenario("Olthoi Slasher", by_health_tracker, 10.0);
        assert_eq!(
            !surface.dismissed_ghosts.is_empty(),
            forgets,
            "{by_health_tracker}"
        );
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: TheSilenceThatMakesAMonsterAGhostIsTheProfilesOwnLength
#[test]
fn the_silence_that_makes_a_monster_a_ghost_is_the_profiles_own_length() {
    for (stale_seconds, forgets) in [(10.0, true), (60.0, false)] {
        let surface = stalled_health_scenario("Olthoi Slasher", true, stale_seconds);
        assert_eq!(
            !surface.dismissed_ghosts.is_empty(),
            forgets,
            "{stale_seconds}"
        );
    }
}

/// `RingTallyScenario`.
fn ring_tally_scenario(
    known: &[SpellInfo],
    targets: Vec<CombatTarget>,
    minimum_range: f64,
) -> (u32, (u32, u32)) {
    let mut fight = Fight::new(
        magic(targets, known.to_vec()),
        only_rule(
            CombatSettings {
                maximum_range: 40.0,
                ring_distance: 5.0,
                minimum_range,
                minimum_ring_targets: 2,
                ..CombatSettings::default()
            },
            single_rule(
                MonsterActionFlags::RING | MonsterActionFlags::ATTACK,
                MonsterDamageType::Fire,
            ),
        ),
    );
    fight.toggle();
    fight.tick(0.25);
    (
        fight.surface.last_untargeted_cast,
        fight.surface.last_targeted_cast,
    )
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: TheRingTallyCountsOnlyValidCandidatesStrictlyInsideTheRing
#[test]
fn the_ring_tally_counts_only_valid_candidates_strictly_inside_the_ring() {
    let known = [ring_of_fire(), magic_spell(100, "Flame Bolt VII", 300)];

    // One monster exactly ON the ring boundary, which the strict comparison
    // excludes, so the tally is one and the pass bolts instead.
    assert_eq!(
        ring_tally_scenario(
            &known,
            vec![
                target(10, "Drudge", 3.0, 0.0),
                target(11, "Drudge", 5.0, 0.0)
            ],
            0.0
        )
        .1
        .0,
        100
    );

    // The second monster is nearer than the minimum distance, so it is not
    // a candidate at all and cannot be tallied.
    assert_eq!(
        ring_tally_scenario(
            &known,
            vec![
                target(10, "Drudge", 3.0, 0.0),
                target(11, "Drudge", 0.5, 0.0)
            ],
            1.0
        )
        .1
        .0,
        100
    );

    // Two valid candidates strictly inside the ring: the ring fires.
    assert_eq!(
        ring_tally_scenario(
            &known,
            vec![
                target(10, "Drudge", 3.0, 0.0),
                target(11, "Drudge", 4.0, 0.0)
            ],
            0.0
        )
        .0,
        110
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: StrongerBoltBeatsTheArcEvenWithUseArcsYes
#[test]
fn stronger_bolt_beats_the_arc_even_with_use_arcs_yes() {
    let mut fight = Fight::new(
        magic(
            vec![target(10, "Drudge", 20.0, 0.0)],
            vec![
                magic_spell(100, "Flame Bolt VII", 300),
                magic_spell(101, "Flame Arc IV", 150),
            ],
        ),
        fire_attack_rule(CombatSettings {
            use_arcs: UseArcsMode::YES,
            arc_range: 1.0,
            maximum_range: 40.0,
            ..CombatSettings::default()
        }),
    );

    fight.toggle();
    fight.tick(0.25);

    assert_eq!(fight.surface.last_targeted_cast, (100, 10));
}

/// `CastWithUseArcs`.
fn cast_with_use_arcs(
    known: &[SpellInfo],
    mode: UseArcsMode,
    distance: f64,
    arc_range: f64,
) -> (u32, u32) {
    #[allow(clippy::cast_possible_truncation)]
    let distance = distance as f32;
    let mut fight = Fight::new(
        magic(vec![target(10, "Drudge", distance, 0.0)], known.to_vec()),
        fire_attack_rule(CombatSettings {
            use_arcs: mode,
            arc_range,
            maximum_range: 40.0,
            ..CombatSettings::default()
        }),
    );
    fight.toggle();
    fight.tick(0.25);
    fight.surface.last_targeted_cast
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: UseArcsDecidesOnlyAnExactQualityTie
#[test]
fn use_arcs_decides_only_an_exact_quality_tie() {
    let known = [
        magic_spell(100, "Flame Bolt VII", 300),
        magic_spell(101, "Flame Arc VII", 300),
    ];

    assert_eq!(
        cast_with_use_arcs(&known, UseArcsMode::YES, 20.0, 1.0),
        (101, 10)
    );
    assert_eq!(
        cast_with_use_arcs(&known, UseArcsMode::NO, 20.0, 1.0),
        (100, 10)
    );
    // "At range" arcs only from the arc range outwards; inside it the bolt
    // still wins.
    assert_eq!(
        cast_with_use_arcs(&known, UseArcsMode::AT_RANGE, 20.0, 10.0),
        (101, 10)
    );
    assert_eq!(
        cast_with_use_arcs(&known, UseArcsMode::AT_RANGE, 5.0, 10.0),
        (100, 10)
    );
}

fn blocked() -> ProjectilePathResult {
    ProjectilePathResult {
        status: ProjectilePathStatus::Blocked,
        collision_checks: 3,
        blocking_object_id: 0x5000_0001,
        ..ProjectilePathResult::default()
    }
}

fn four_drudges() -> Vec<CombatTarget> {
    vec![
        target(10, "Drudge", 5.0, 0.0),
        target(11, "Drudge", 6.0, 0.0),
        target(12, "Drudge", 7.0, 0.0),
        target(13, "Drudge", 8.0, 0.0),
    ]
}

fn streak_rule(settings: CombatSettings) -> CombatSettings {
    only_rule(
        settings,
        single_rule(MonsterActionFlags::STREAK, MonsterDamageType::Fire),
    )
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: ThePerTickBudgetCapsHowManyMonstersOnePassEvaluates
#[test]
fn the_per_tick_budget_caps_how_many_monsters_one_pass_evaluates() {
    for (budget, attempts) in [(2, 2), (4, 4)] {
        let mut surface = magic(
            four_drudges(),
            vec![magic_spell(102, "Flame Streak VII", 350)],
        );
        surface.projectile_path = blocked();
        let mut fight = Fight::new(
            surface,
            streak_rule(CombatSettings {
                maximum_range: 40.0,
                use_projectile_awareness: true,
                maximum_collision_checks_per_tick: budget,
                ..CombatSettings::default()
            }),
        );

        fight.toggle();
        fight.tick(0.25);

        let wanted = format!("Loop iterations: {attempts}");
        assert!(
            fight.log_texts().iter().any(|line| line.ends_with(&wanted)),
            "{budget}: {:?}",
            fight.log_texts()
        );
        assert!(fight.surface.cast_spell_ids.is_empty());
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: TheBudgetIsIgnoredWhileTheFlightCheckIsOff
#[test]
fn the_budget_is_ignored_while_the_flight_check_is_off() {
    let mut fight = Fight::new(
        magic(four_drudges(), Vec::new()),
        streak_rule(CombatSettings {
            maximum_range: 40.0,
            use_projectile_awareness: false,
            maximum_collision_checks_per_tick: 4,
            ..CombatSettings::default()
        }),
    );

    fight.toggle();
    fight.tick(0.25);

    assert!(
        fight
            .log_texts()
            .iter()
            .any(|line| line.ends_with("Loop iterations: 1")),
        "{:?}",
        fight.log_texts()
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: AStreakIntoCoverIsRefusedAndTakesItsColumnWithIt
#[test]
fn a_streak_into_cover_is_refused_and_takes_its_column_with_it() {
    let mut surface = magic(
        vec![target(10, "Drudge", 5.0, 0.0)],
        vec![magic_spell(102, "Flame Streak VII", 350)],
    );
    surface.projectile_path = blocked();
    let mut fight = Fight::new(
        surface,
        streak_rule(CombatSettings {
            maximum_range: 40.0,
            use_projectile_awareness: true,
            ..CombatSettings::default()
        }),
    );

    fight.toggle();
    fight.tick(0.25);

    assert!(fight.surface.cast_spell_ids.is_empty());
    // The monster stops being a candidate once its only column is off, so
    // the pass stops rather than spinning against it.
    assert!(!fight.has_target());
    assert!((1..=4).contains(&fight.surface.projectile_path_checks));
}

/// `ClearanceHeightFor`.
fn clearance_height_for(known: &[SpellInfo], mode: UseArcsMode) -> AttackHeight {
    let mut fight = Fight::new(
        magic(vec![target(10, "Drudge", 5.0, 0.0)], known.to_vec()),
        fire_attack_rule(CombatSettings {
            maximum_range: 40.0,
            use_projectile_awareness: true,
            use_arcs: mode,
            // Deliberately neither of the two shape heights.
            attack_height: MeleeAttackHeight::LOW,
            ..CombatSettings::default()
        }),
    );
    fight.toggle();
    fight.tick(0.25);
    fight.surface.last_projectile_height
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: BoltAndArcClearanceUseTheShapesOwnHeight
#[test]
fn bolt_and_arc_clearance_use_the_shapes_own_height() {
    let known = [
        SpellInfo {
            is_projectile: true,
            ..magic_spell(100, "Flame Bolt VII", 300)
        },
        SpellInfo {
            is_projectile: true,
            ..magic_spell(101, "Flame Arc VII", 300)
        },
    ];

    assert_eq!(
        clearance_height_for(&known, UseArcsMode::NO),
        AttackHeight::Medium
    );
    assert_eq!(
        clearance_height_for(&known, UseArcsMode::YES),
        AttackHeight::High
    );
}

fn imperil_phial_surface() -> FakeAutomation {
    let imperil = mosstank_combat::testing::in_debuff_line(SpellInfo {
        is_debuff: true,
        is_offensive: true,
        duration_seconds: 60.0,
        ..spell(1323, "Imperil Other I")
    });
    let mut phial = inventory_item(200, "Iron Phial of Imperil", 0x100, 0, false);
    phial.combat_use = 0;
    FakeAutomation {
        combat_snapshot: in_mode(CombatMode::Missile),
        targets: vec![target(10, "Drudge", 5.0, 0.0)],
        spell_lookup: vec![imperil],
        item_entries: vec![phial],
        equipment_items: vec![
            equipment(200, "Iron Phial of Imperil", 0)
                .item_type(0x100)
                .build(),
        ],
        character_skills: vec![skill(38, "Alchemy", Training::Trained, 400)],
        ..FakeAutomation::default()
    }
}

fn phial_settings() -> CombatSettings {
    let mut settings = debuff_only(MonsterActionFlags::IMPERIL);
    settings
        .consumable_names
        .insert("Iron Phial of Imperil".to_owned());
    settings.use_projectile_awareness = true;
    settings
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: GrenadesComeFromTheGameDatabaseInUse
#[test]
fn grenades_come_from_the_game_database_in_use() {
    let mut fight = Fight::with_game_info(
        imperil_phial_surface(),
        phial_settings(),
        VtankGameInfoDatabase::load_default(),
    );

    fight.toggle();
    fight.tick(0.25);
    assert_eq!(fight.surface.last_projectile_target, 0);

    fight.controller.replace_game_info(game_info());
    fight.tick(0.25);

    assert_eq!(fight.surface.last_projectile_target, 10);
    assert_eq!(
        fight.surface.last_projectile_kind,
        ProjectilePathKind::Missile
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: ADebuffsClearanceUsesItsOwnFlightHeight
#[test]
fn a_debuffs_clearance_uses_its_own_flight_height() {
    let mut settings = phial_settings();
    // Deliberately neither of the two shape heights.
    settings.attack_height = MeleeAttackHeight::LOW;
    let mut fight = Fight::with_game_info(imperil_phial_surface(), settings, game_info());

    fight.toggle();
    fight.tick(0.25);

    assert_eq!(
        fight.surface.last_projectile_kind,
        ProjectilePathKind::Missile
    );
    assert_eq!(fight.surface.last_projectile_height, AttackHeight::Low);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: TheFlightCheckIsAskedForInTheProfilesOwnShape
#[test]
fn the_flight_check_is_asked_for_in_the_profiles_own_shape() {
    for (radius, step) in [(0.4_f64, 0.7_f64), (1.25, 0.2)] {
        let mut surface = magic(
            vec![target(10, "Drudge", 5.0, 0.0)],
            vec![magic_spell(102, "Flame Streak VII", 350)],
        );
        surface.projectile_path = blocked();
        let mut fight = Fight::new(
            surface,
            streak_rule(CombatSettings {
                maximum_range: 40.0,
                use_projectile_awareness: true,
                collision_projectile_radius: radius,
                collision_step_distance: step,
                ..CombatSettings::default()
            }),
        );

        fight.toggle();
        fight.tick(0.25);

        assert!(fight.surface.projectile_path_checks > 0);
        #[allow(clippy::cast_possible_truncation)]
        let (radius, step) = (radius as f32, step as f32);
        assert_eq!(fight.surface.last_projectile_radius, radius);
        assert_eq!(fight.surface.last_projectile_step_distance, step);
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: JumpingClearOfAWandCastIsAProfileChoice
#[test]
fn jumping_clear_of_a_wand_cast_is_a_profile_choice() {
    for jumps in [true, false] {
        let imperil = mosstank_combat::testing::in_debuff_line(SpellInfo {
            is_debuff: true,
            is_offensive: true,
            duration_seconds: 60.0,
            ..spell(1323, "Imperil Other VI")
        });
        let surface = FakeAutomation {
            combat_snapshot: in_mode(CombatMode::Magic),
            targets: vec![target(10, "Drudge", 5.0, 0.0)],
            item_entries: vec![inventory_item(
                200,
                "Wand of Imperil",
                0x8000,
                imperil.spell_id,
                true,
            )],
            spell_lookup: vec![imperil],
            equipment_items: vec![
                equipment(200, "Wand of Imperil", 0)
                    .item_type(0x8000)
                    .build(),
            ],
            ..FakeAutomation::default()
        };
        let mut settings = debuff_only(MonsterActionFlags::IMPERIL);
        settings.maximum_range = 40.0;
        settings.jump_out_wand_casting = jumps;
        settings
            .combat_item_names
            .insert("Wand of Imperil".to_owned());
        let mut fight = Fight::new(surface, settings);

        fight.toggle();
        for _ in 0..8 {
            fight.tick(0.25);
        }

        assert_eq!(
            fight
                .surface
                .movement_intents
                .iter()
                .any(|intent| intent.jump),
            jumps,
            "{jumps}"
        );
    }
}

/// `CastAgainstHealth`.
fn cast_against_health(known: &[SpellInfo], health_fraction: f32, name: &str) -> (u32, u32) {
    let surface = magic(
        vec![CombatTarget {
            weenie_class_id: 1010,
            health_revision: 7,
            ..target_with_health(10, name, 5.0, 0.0, health_fraction)
        }],
        known.to_vec(),
    );
    let mut fight = Fight::new(
        surface,
        only_rule(
            CombatSettings {
                maximum_range: 40.0,
                monster_facts: fixture_facts(),
                ..CombatSettings::default()
            },
            single_rule(
                MonsterActionFlags::ATTACK | MonsterActionFlags::STREAK,
                MonsterDamageType::Fire,
            ),
        ),
    );
    fight.toggle();
    fight.tick(0.25);
    fight.surface.last_targeted_cast
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: AttackPlusStreakUsesTheStreakOnlyAsAFinishingBlow
#[test]
fn attack_plus_streak_uses_the_streak_only_as_a_finishing_blow() {
    let known = [
        magic_spell(100, "Flame Bolt VII", 300),
        magic_spell(102, "Flame Streak VII", 350),
    ];

    // "Olthoi Slasher" is listed in the fixture database at 2000 health,
    // and the streak's difficulty of 350 sets the bar at 50 points until a
    // real blow is seen: 1800 left bolts, 20 left finishes.
    assert_eq!(cast_against_health(&known, 0.9, "Olthoi Slasher").0, 100);
    assert_eq!(cast_against_health(&known, 0.01, "Olthoi Slasher").0, 102);

    // A monster the database does not list has no health in points at all,
    // so the finishing move can never be chosen for it.
    assert_eq!(cast_against_health(&known, 0.01, "Drudge").0, 100);
}

#[test]
fn a_weapon_debuff_on_a_better_monster_sends_no_swing_back_to_the_old_one() {
    const FRAME: f64 = 1.0 / 60.0;
    for answer in [Answer::Lands, Answer::Resisted, Answer::NothingCame] {
        let mut fight = weapon_fight();
        fight.settings.rules = vec![
            common::rule_with(
                "name#^Better",
                mosstank_settings::monster::MonsterRuleActions {
                    flags: MonsterActionFlags::ATTACK | MonsterActionFlags::IMPERIL,
                    priority: 4,
                    ..mosstank_settings::monster::MonsterRuleActions::default()
                },
            ),
            single_rule(MonsterActionFlags::ATTACK, MonsterDamageType::Auto),
        ];
        fight.set_paused(false);
        fight.tick(1.0);
        assert_eq!(fight.surface.last_begin_target, 10);
        fight
            .surface
            .targets
            .push(target(20, "Better Slasher", 2.0, 0.0));
        fight.surface.begin_targets.clear();

        let (mut charged, mut waited) = (0, 0);
        for frame in 1..=25 * 60 {
            let combat = &fight.surface.combat_snapshot;
            if combat.request_in_progress {
                charged += 1;
                if charged >= 43 {
                    charged = 0;
                    fight.surface.fill_power_bar();
                }
            } else if combat.server_response_pending {
                waited += 1;
                if waited >= 37 {
                    waited = 0;
                    answer_debuff(&mut fight, Source::Weapon, answer);
                }
            }
            fight
                .controller
                .drive_swing_executor(&mut fight.surface, FRAME);
            if frame % 18 == 0 {
                fight.tick(18.0 * FRAME);
            }
        }

        let asked = &fight.surface.begin_targets;
        assert!(asked.len() > 1, "{answer:?}: {asked:?}");
        assert!(asked.iter().all(|&id| id == 20), "{answer:?}: {asked:?}");
    }
}
