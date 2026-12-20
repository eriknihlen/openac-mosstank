//! What the fight would do to a monster, asked from outside
//! (`CombatController::foresee`): it is what the fight then does, and asking
//! changes nothing. New behaviour (owner, 2026-12-20), not a port.

mod common;

use std::cell::Cell;

use ac_plugin_abi::character::Training;
use ac_plugin_abi::combat::{CombatMode, CombatTarget};
use ac_plugin_abi::items::EquipmentItem;
use ac_plugin_abi::magic::CastCompletion;
use ac_plugin_abi::world::{ItemProperties, ObjectChange, ObjectChangeKind, WeaponProfile};
use common::{
    AMMUNITION_SLOT, FakeAutomation, Fight, Gear, ammo_game_info, equipment, in_mode,
    inventory_item, learned_debuff, missile_skill, only_rule, peaceful, rule_with, skill, spell,
    target, wielded_caster,
};
use mosstank_automation::Automation;
use mosstank_combat::controller::{
    AmmunitionCrafting, CombatTurn, ForeseenAmmunition, ForeseenAttack, ForeseenSpell, Foresight,
    Look, Meeting, Reach, WeaponChoice,
};
use mosstank_combat::debuff::DebuffIdentity;
use mosstank_combat::hunt::HuntScope;
use mosstank_combat::item_debuff::CombatDebuffSourceKind;
use mosstank_data::damage::MonsterDamageType;
use mosstank_data::weapon::ladder::{Beaten, Step};
use mosstank_settings::model::CombatSettings;
use mosstank_settings::monster::{
    MonsterActionFlags, MonsterRuleActions, PatternCache, secondary_equip,
};

const MONSTER: u32 = 10;

/// Where and by which rule the fight takes the monster up.
fn meet(fight: &Fight, monster: &CombatTarget) -> Meeting {
    let patterns = PatternCache::default();
    fight.controller.meet(&fight.settings, monster, &patterns)
}

/// Asks about the monster as the window does.
fn foresee_with(
    fight: &mut Fight,
    bench: Option<&dyn AmmunitionCrafting>,
    monster: &CombatTarget,
) -> Option<Foresight> {
    let met = meet(fight, monster);
    fight.controller.foresee(
        &mut Look {
            automation: &mut fight.surface,
            settings: &fight.settings,
            crafting: bench,
        },
        met.rule.actions(),
        &met.target,
    )
}

/// The same with no crafting.
fn foresee(fight: &mut Fight, monster: &CombatTarget) -> Option<Foresight> {
    foresee_with(fight, None, monster)
}

/// The same once the fight has sorted the character's spells.
fn foreseen(fight: &mut Fight) -> Foresight {
    fight.controller.warm_spell_catalogs(&mut fight.surface);
    let monster = fight.surface.targets[0].clone();
    foresee(fight, &monster).expect("the spells are sorted")
}

fn settings(flags: MonsterActionFlags, damage_type: MonsterDamageType) -> CombatSettings {
    let mut settings = only_rule(
        CombatSettings::default(),
        rule_with(
            "DEFAULT",
            MonsterRuleActions {
                flags,
                damage_type,
                secondary_equip_raw: secondary_equip::NONE,
                ..MonsterRuleActions::default()
            },
        ),
    );
    settings.scan_interval_seconds = 0.05;
    settings
}

/// A caster with two debuffs and a fire bolt against one monster.
fn caster() -> Fight {
    let surface = FakeAutomation {
        combat_snapshot: in_mode(CombatMode::Magic),
        targets: vec![target(MONSTER, "Drudge", 4.0, 0.0)],
        known_combat_spells: vec![
            learned_debuff(90, "Imperil Other VII"),
            learned_debuff(91, "Magic Yield Other VII"),
        ],
        known_attack_spells: vec![spell(100, "Incantation of Flame Bolt")],
        equipment_items: vec![wielded_caster(990)],
        ..FakeAutomation::default()
    };
    Fight::new(
        surface,
        settings(
            MonsterActionFlags::IMPERIL | MonsterActionFlags::YIELD | MonsterActionFlags::ATTACK,
            MonsterDamageType::Fire,
        ),
    )
}

/// A fighter with this gear, all of it on the Items page in this order.
fn fighter(gear: Vec<Gear>, damage_type: MonsterDamageType) -> Fight {
    let mut settings = settings(MonsterActionFlags::ATTACK, damage_type);
    for item in &gear {
        settings.combat_item_object_ids.insert(item.id);
        settings.combat_item_order.push(item.name.to_owned());
    }
    let surface = FakeAutomation {
        combat_snapshot: peaceful(),
        targets: vec![target(MONSTER, "Drudge", 4.0, 0.0)],
        equipment_items: gear
            .into_iter()
            .map(|item| EquipmentItem {
                weapon_skill: 0,
                ..item.build()
            })
            .collect(),
        ..FakeAutomation::default()
    };
    Fight::with_game_info(surface, settings, ammo_game_info())
}

/// The server answers an appraisal of a weapon with this damage.
fn appraise(fight: &mut Fight, id: u32, damage: i32) {
    let properties = ItemProperties {
        weapon: Some(WeaponProfile {
            weapon_skill: 44,
            damage,
            ..WeaponProfile::default()
        }),
        ..ItemProperties::default()
    };
    fight
        .surface
        .assessments
        .insert(id, (properties, Vec::new()));
    let kind = ObjectChangeKind::IdentReceived;
    let change = ObjectChange {
        object_id: id,
        kind,
        revision: 1,
        changed_fields: kind.fields(),
        current: fight.surface.object(id),
    };
    fight
        .controller
        .weapon_assessments()
        .on_object_changed(&mut fight.surface, &change);
}

fn two_swords() -> Fight {
    let mut fight = fighter(
        vec![
            equipment(1, "Strong Sword", 0x10),
            equipment(2, "Weak Sword", 0x10),
        ],
        MonsterDamageType::Fire,
    );
    appraise(&mut fight, 1, 60);
    appraise(&mut fight, 2, 50);
    fight
}

/// A Fire Rending sword, an Armor Rending one and a wand, against a rule that
/// casts the fire vulnerability first.
fn two_imbues() -> Fight {
    let mut fight = fighter(
        vec![
            equipment(1, "Fire Rend Sword", 0x10),
            equipment(2, "Armor Rend Sword", 0x10),
            common::wand(3, "Plain Wand"),
        ],
        MonsterDamageType::Fire,
    );
    fight.surface.equipment_items[0].imbued_effect = 0x200;
    fight.surface.equipment_items[1].imbued_effect = 0x4;
    fight.settings.combat_item_order_ids = vec![1, 2, 3];
    fight.surface.known_combat_spells = vec![learned_debuff(92, "Fire Vulnerability Other VII")];
    fight.settings.rules = settings(
        MonsterActionFlags::ATTACK | MonsterActionFlags::VULNERABILITY,
        MonsterDamageType::Fire,
    )
    .rules;
    fight
}

/// A Frost Bow and a stack of fire arrows.
fn frost_bow() -> Fight {
    let mut fight = fighter(
        vec![
            Gear::new(700, "Frost Bow", 0x08)
                .item_type(0x100)
                .ammo(1, 1),
        ],
        MonsterDamageType::Fire,
    );
    fight.surface.character_skills = vec![missile_skill()];
    let arrows = equipment(701, "Fixture Fire Arrow", 0x10)
        .item_type(0x100)
        .valid(AMMUNITION_SLOT)
        .ammo(0x40, 50);
    fight.surface.equipment_items.push(arrows.build());
    let mut stack = inventory_item(701, "Fixture Fire Arrow", 0x100, 0, false);
    stack.stack_size = 50;
    fight.surface.item_entries.push(stack);
    fight
}

/// A bow with no arrows at all.
fn empty_bow() -> Fight {
    let mut fight = fighter(
        vec![Gear::new(700, "Plain Bow", 0).item_type(0x100).ammo(1, 1)],
        MonsterDamageType::Auto,
    );
    fight.surface.character_skills = vec![missile_skill()];
    fight
}

/// The server answers the last cast, and the gate's clocks go on.
fn answer_and_advance(fight: &mut Fight) {
    let cast = fight.surface.last_targeted_cast;
    if cast.0 != 0 && fight.surface.last_cast_completion.spell_id != cast.0 {
        fight.surface.last_cast_completion = CastCompletion {
            revision: fight.surface.last_cast_completion.revision + 1,
            spell_id: cast.0,
            target_id: cast.1,
            weenie_error: 0,
        };
    }
    fight
        .controller
        .gate()
        .borrow_mut()
        .advance_pass(&mut fight.surface, 0.25);
}

/// One tick, the server answering the last cast at once.
fn step(fight: &mut Fight) {
    answer_and_advance(fight);
    fight.tick(0.25);
}

// ── It is what the fight does ───────────────────────────────────────────

#[test]
fn the_debuffs_and_the_spell_foreseen_are_the_ones_cast_in_that_order() {
    let mut fight = caster();
    let seen = foreseen(&mut fight);
    let mut expected: Vec<u32> = seen
        .debuffs
        .iter()
        .inspect(|source| assert_eq!(source.kind, CombatDebuffSourceKind::LearnedSpell))
        .map(|source| source.spell.spell_id)
        .collect();
    assert_eq!(expected.len(), 2);
    let ForeseenAttack::With {
        weapon,
        element,
        spell,
        ..
    } = seen.attack
    else {
        panic!("{seen:?}");
    };
    assert_eq!(
        weapon.map(|wand| wand.object_id),
        Some(990),
        "the wand in hand"
    );
    assert_eq!(element, MonsterDamageType::Fire);
    assert_eq!(
        spell,
        Some(ForeseenSpell::Cast("Incantation of Flame Bolt".to_owned()))
    );
    expected.push(100);

    fight.toggle();
    for _ in 0..3 {
        step(&mut fight);
    }
    assert_eq!(fight.surface.cast_spell_ids, expected);
}

#[test]
fn a_debuff_that_landed_is_not_foreseen_again() {
    let mut fight = caster();
    let first = foreseen(&mut fight).debuffs[0].spell.spell_id;
    fight.toggle();
    step(&mut fight);
    step(&mut fight);
    let left: Vec<u32> = foreseen(&mut fight)
        .debuffs
        .iter()
        .map(|source| source.spell.spell_id)
        .collect();
    assert_eq!(left.len(), 1);
    assert!(!left.contains(&first));
}

#[test]
fn the_weapon_foreseen_comes_with_why_and_is_the_one_wielded() {
    let mut fight = two_swords();
    let ForeseenAttack::With {
        weapon,
        choice: WeaponChoice::Automatic(why),
        spell: None,
        ..
    } = foreseen(&mut fight).attack
    else {
        panic!("a sword that casts nothing");
    };
    assert_eq!((weapon.unwrap().object_id, why.object_id), (1, 1));
    assert_eq!(why.step, Step::Element);
    assert_eq!(why.element, MonsterDamageType::Fire);
    assert_eq!(
        why.beat,
        Some(Beaten {
            object_id: 2,
            strength: 50.0
        })
    );

    fight.toggle();
    for _ in 0..8 {
        step(&mut fight);
    }
    assert_eq!(fight.surface.last_equip_object_id, 1);
}

/// With its own element, whatever the rule asks for.
#[test]
fn a_weapon_named_on_the_rule_is_foreseen_as_named() {
    let mut fight = two_swords();
    fight.surface.equipment_items[1].damage_type = 0x08;
    let named = MonsterRuleActions {
        weapon_object_id: 2,
        weapon_name: "Weak Sword".to_owned(),
        ..fight.settings.rules[0].actions().clone()
    };
    fight.settings.rules[0] = rule_with("DEFAULT", named);
    let ForeseenAttack::With {
        weapon,
        choice,
        element,
        ..
    } = foreseen(&mut fight).attack
    else {
        panic!("an attack");
    };
    assert_eq!(
        (weapon.unwrap().object_id, choice, element),
        (2, WeaponChoice::Named, MonsterDamageType::Cold)
    );
}

#[test]
fn a_rule_without_an_attack_foresees_none() {
    let mut fight = caster();
    let actions = MonsterRuleActions {
        flags: MonsterActionFlags::IMPERIL,
        ..fight.settings.rules[0].actions().clone()
    };
    fight.settings.rules[0] = rule_with("DEFAULT", actions);
    let seen = foreseen(&mut fight);
    assert_eq!(seen.debuffs.len(), 1);
    assert_eq!(seen.attack, ForeseenAttack::None);
}

/// The attack foreseen, and the weapon's id.
fn attack(fight: &mut Fight) -> (u32, ForeseenAttack) {
    let attack = foreseen(fight).attack;
    let weapon = match &attack {
        ForeseenAttack::With { weapon, .. } => weapon.as_ref().map_or(0, |item| item.object_id),
        _ => 0,
    };
    (weapon, attack)
}

/// The vulnerability is up when the weapon is chosen, and then the Armor
/// Rending sword is the better one.
#[test]
fn the_weapon_is_the_one_for_after_the_debuffs() {
    let mut fight = two_imbues();
    assert_eq!(foreseen(&mut fight).debuffs.len(), 1);
    assert_eq!(attack(&mut fight).0, 2);
    fight.toggle();
    for _ in 0..16 {
        step(&mut fight);
    }
    assert_eq!(fight.surface.cast_spell_ids, [92]);
    assert!(fight.surface.begin_count > 0);
    assert_eq!(fight.surface.last_equip_object_id, 2);
    // Without the debuff it is the other.
    fight = two_imbues();
    fight.settings.rules = settings(MonsterActionFlags::ATTACK, MonsterDamageType::Fire).rules;
    assert_eq!(attack(&mut fight).0, 1);
}

/// A bow strikes with what it shoots.
#[test]
fn the_element_of_a_launcher_is_its_ammunitions() {
    let ForeseenAttack::With {
        element,
        ammunition,
        ..
    } = attack(&mut frost_bow()).1
    else {
        panic!("an attack");
    };
    assert_eq!(element, MonsterDamageType::Fire);
    assert_eq!(
        ammunition,
        Some(ForeseenAmmunition::Carried("Fixture Fire Arrow".to_owned()))
    );
}

/// With none of the wanted ammunition the fight warns and shoots on with
/// what the quiver holds.
#[test]
fn ammunition_that_is_missing_is_said_to_be() {
    let missing = |fight: &mut Fight| match attack(fight).1 {
        ForeseenAttack::With {
            element,
            ammunition: Some(ForeseenAmmunition::Missing { wanted, quiver }),
            ..
        } => (element, wanted, quiver),
        other => panic!("{other:?}"),
    };
    let cold = |fight: &mut Fight| {
        fight.settings.rules = settings(MonsterActionFlags::ATTACK, MonsterDamageType::Cold).rules;
    };
    let mut fight = frost_bow();
    cold(&mut fight);
    let none = MonsterDamageType::None;
    assert_eq!(missing(&mut fight), (none, MonsterDamageType::Cold, None));
    fight.surface.equipment_items[1].equipped_location = AMMUNITION_SLOT;
    assert_eq!(
        missing(&mut fight),
        (
            MonsterDamageType::Fire,
            MonsterDamageType::Cold,
            Some("Fixture Fire Arrow".to_owned())
        )
    );
    fight.toggle();
    for _ in 0..8 {
        step(&mut fight);
    }
    assert!(fight.surface.begin_count > 0, "it shoots on");
    assert!(
        fight
            .surface
            .posted_system_messages
            .iter()
            .any(|line| line.contains("No Cold ammunition is available"))
    );
}

/// A learned debuff takes a wand, and so does a spell: without one the fight
/// asks for one and the macro stops.
#[test]
fn a_wand_that_is_not_there_is_not_promised() {
    let mut fight = two_imbues();
    fight.settings.combat_item_order_ids.clear();
    let seen = foreseen(&mut fight);
    assert!(seen.debuffs.is_empty());
    let debuff = Some(DebuffIdentity::new(
        MonsterActionFlags::VULNERABILITY,
        MonsterDamageType::Fire,
    ));
    assert_eq!(seen.attack, ForeseenAttack::NoWand { debuff });
    fight.toggle();
    step(&mut fight);
    assert!(!fight.controller.enabled());
    assert!(fight.surface.cast_spell_ids.is_empty());

    let mut fight = caster();
    fight.surface.equipment_items.clear();
    fight.settings.rules = settings(MonsterActionFlags::ATTACK, MonsterDamageType::Fire).rules;
    assert_eq!(
        foreseen(&mut fight).attack,
        ForeseenAttack::NoWand { debuff: None }
    );
    // Nor is one that is in hand missed.
    fight.surface.equipment_items = vec![wielded_caster(990)];
    assert_eq!(attack(&mut fight).0, 990);
    // A rolled element's vulnerability takes one too.
    let mut fight = two_imbues();
    fight.settings.combat_item_order_ids.clear();
    let both = MonsterActionFlags::ATTACK | MonsterActionFlags::VULNERABILITY;
    fight.settings.rules = settings(both, MonsterDamageType::Random).rules;
    assert!(matches!(
        attack(&mut fight).1,
        ForeseenAttack::NoWand { debuff: Some(_) }
    ));
}

/// What rests on the monsters about, on both healths or on a roll is not
/// told before the fight; neither is a spell that cannot be cast.
#[test]
fn a_spell_settled_only_in_the_fight_is_not_guessed() {
    let spell_for = |flags, damage_type, skills| {
        let mut fight = caster();
        fight.settings.rules = settings(flags, damage_type).rules;
        fight.surface.character_skills = skills;
        match foreseen(&mut fight).attack {
            ForeseenAttack::With { spell, .. } => spell.unwrap(),
            other => panic!("{other:?}"),
        }
    };
    let fire = MonsterDamageType::Fire;
    for (flags, damage) in [
        (MonsterActionFlags::RING, fire),
        (MonsterActionFlags::ATTACK, MonsterDamageType::Random),
        (MonsterActionFlags::ATTACK, MonsterDamageType::DrainAuto),
    ] {
        assert_eq!(
            spell_for(flags, damage, Vec::new()),
            ForeseenSpell::SettledInTheFight,
            "{damage:?}"
        );
    }
    let unskilled = vec![skill(34, "War Magic", Training::Trained, 10)];
    assert_eq!(
        spell_for(MonsterActionFlags::ATTACK, fire, unskilled),
        ForeseenSpell::Unusable(
            "No usable attack spell (Incantation of Flame Bolt: skill too low)".to_owned()
        )
    );
}

/// A monster far off is judged as the fight will judge it: once in reach.
#[test]
fn a_monster_out_of_reach_is_foreseen_as_if_it_had_come() {
    let mut fight = caster();
    for known in &mut fight.surface.known_combat_spells {
        known.base_range_constant = 8.0;
    }
    let near = foreseen(&mut fight);
    fight.surface.targets[0].distance = 60.0;
    assert_eq!(foreseen(&mut fight), near);
    assert_eq!(near.debuffs.len(), 2);
}

/// The rule is the one for the distance where the fight takes the monster
/// up, by the species it will have learned by then.
#[test]
fn the_rule_is_the_one_for_where_the_monster_is_met() {
    let mut fight = caster();
    fight.settings.maximum_range = 12.0;
    fight.settings.minimum_range = 2.0;
    fight.settings.monster_facts = common::fixture_facts();
    let named = |spec| rule_with(spec, fight.settings.rules[0].actions().clone());
    fight.settings.rules = vec![
        named("range>20"),
        named("range<3"),
        named("species==Rabbit && range<12"),
        named("DEFAULT"),
    ];
    let mut rabbit = target(MONSTER, "Black Rabbit", 60.0, 0.0);
    rabbit.species_id = 25;
    "Rabbit".clone_into(&mut rabbit.species_name);
    for (distance, rule, reach) in [
        (60.0, 2, Reach::TooFar),
        (12.0, 3, Reach::InReach),
        (8.0, 2, Reach::InReach),
        (1.0, 1, Reach::TooClose),
    ] {
        rabbit.distance = distance;
        let met = meet(&fight, &rabbit);
        assert_eq!(
            (met.rule.index, met.reach),
            (Some(rule), reach),
            "{distance}"
        );
        let at = f64::from(met.target.distance);
        assert!((2.0..=12.0).contains(&at), "{distance} met at {at}");
    }
    // Asking taught the fight nothing.
    assert_eq!(fight.settings.monster_facts.species_word(25), None);
    // A hunt has a distance of its own, and leaves what it does not seek.
    let hunt = |name: &str, defend| HuntScope::new(&[name.to_owned()], Some(30.0), defend, true);
    rabbit.distance = 25.0;
    for (scope, reach, rule) in [
        (hunt("rabbit", 0.0), Reach::InReach, 0),
        (hunt("drudge", 0.0), Reach::LeftAlone, 0),
        (hunt("drudge", 4.0), Reach::TooFar, 2),
    ] {
        fight.controller.set_hunt(Some(scope));
        let met = meet(&fight, &rabbit);
        assert_eq!((met.reach, met.rule.index), (reach, Some(rule)));
    }
}

#[test]
fn nothing_is_foreseen_until_the_spells_are_sorted() {
    let mut fight = caster();
    let monster = fight.surface.targets[0].clone();
    assert_eq!(foresee(&mut fight, &monster), None);
    fight.controller.warm_spell_catalogs(&mut fight.surface);
    assert!(foresee(&mut fight, &monster).is_some());
}

// ── Asking changes nothing ──────────────────────────────────────────────

/// Everything the client was told or did, apart from how often it was read.
fn trace(fight: &mut Fight) -> String {
    let surface = &mut fight.surface;
    surface.known_combat_spell_reads = 0;
    surface.capture_owned_equipment_count = 0;
    surface.capture_owned_items_count = 0;
    let surface = format!("{surface:?}");
    format!(
        "{surface}\n{}\n{}\n{:?}",
        fight.controller.status(),
        fight.controller.target_text(),
        fight.log_texts()
    )
}

/// A fight beside a crafting, and what happens in the world as it goes on.
struct Play {
    fight: Fight,
    bench: Bench,
    /// Called before each tick.
    world: fn(&mut Fight, usize),
}

impl Play {
    fn of(fight: Fight) -> Self {
        Self {
            fight,
            bench: Bench::default(),
            world: |_, _| {},
        }
    }

    fn ask(&mut self) -> bool {
        let monster = self.fight.surface.targets[0].clone();
        foresee_with(&mut self.fight, Some(&self.bench), &monster).is_some()
    }

    fn tick(&mut self) {
        answer_and_advance(&mut self.fight);
        self.fight.controller.on_tick(
            &mut CombatTurn {
                automation: &mut self.fight.surface,
                settings: &mut self.fight.settings,
                vitals: &self.fight.vitals,
                crafting: Some(&mut self.bench),
            },
            0.25,
        );
    }

    fn trace(&mut self) -> String {
        format!("{}\n{:?}", trace(&mut self.fight), self.bench.told)
    }
}

/// The same fight twice, one of them asked about the monster before and
/// after every tick: every tick leaves both alike. What was posted.
fn asking_changes_nothing(name: &str, start: impl Fn() -> Play) -> Vec<String> {
    let (mut alone, mut asked) = (start(), start());
    let mut answers = 0;
    for play in [&mut alone, &mut asked] {
        // The order a hash map prints in is its own: none here holds two.
        play.fight.surface.assessments.clear();
        play.fight.toggle();
    }
    for tick in 0..16 {
        for play in [&mut alone, &mut asked] {
            (play.world)(&mut play.fight, tick);
            // As the plugin does between its ticks.
            let fight = &mut play.fight;
            fight.controller.warm_spell_catalogs(&mut fight.surface);
        }
        answers += usize::from(asked.ask());
        alone.tick();
        asked.tick();
        answers += usize::from(asked.ask());
        assert_eq!(asked.trace(), alone.trace(), "{name}, tick {tick}");
    }
    assert!(answers > 16, "{name}: {answers} answers");
    asked.fight.surface.posted_system_messages
}

#[test]
fn the_fight_goes_on_as_if_nobody_had_asked() {
    let by_rule = |flags, damage_type| {
        move || {
            let mut fight = caster();
            fight.settings.rules = settings(flags, damage_type).rules;
            Play::of(fight)
        }
    };
    asking_changes_nothing("casts", || Play::of(caster()));
    asking_changes_nothing("swings", || Play::of(two_swords()));
    asking_changes_nothing(
        "a rolled element",
        by_rule(MonsterActionFlags::ATTACK, MonsterDamageType::Random),
    );
    asking_changes_nothing(
        "a streak it has not",
        by_rule(MonsterActionFlags::STREAK, MonsterDamageType::Fire),
    );
    asking_changes_nothing("a vulnerability first", || Play::of(two_imbues()));
    asking_changes_nothing("no wand", || {
        let mut fight = two_imbues();
        fight.settings.combat_item_order_ids.clear();
        Play::of(fight)
    });
}

/// The crafting makes arrows for a bow with an empty quiver: asking hands
/// out no plan and says nothing.
#[test]
fn asking_changes_nothing_for_the_crafting() {
    let start = || {
        let mut play = Play::of(empty_bow());
        play.bench.makes = "Deadly Fire Arrow";
        play
    };
    asking_changes_nothing("arrows to make", start);
    let mut play = start();
    play.fight.toggle();
    play.tick();
    assert!(!play.bench.told.is_empty(), "the fight does use it");
}

/// The server takes a while over every change of hands, so the window asks
/// while one is under way.
#[test]
fn asking_changes_nothing_in_the_middle_of_a_change_of_hands() {
    asking_changes_nothing("slow hands", || {
        let mut fight = two_imbues();
        fight.surface.simulate_async_equip = true;
        Play {
            world: |fight, tick| {
                if tick % 4 == 3 {
                    fight.surface.confirm_pending_equip();
                }
            },
            ..Play::of(fight)
        }
    });
}

/// The arrows run out in the fight: the window sees it first, and the
/// warning is still the fight's to give.
#[test]
fn asking_does_not_use_up_a_warning_that_is_still_to_come() {
    let posted = asking_changes_nothing("the arrows run out", || Play {
        world: |fight, tick| {
            if tick == 6 {
                fight.surface.item_entries.clear();
                fight.surface.equipment_items.truncate(1);
            }
        },
        ..Play::of(frost_bow())
    });
    let of = |text: &str| posted.iter().filter(|line| line.contains(text)).count();
    assert_eq!(of("No Fire ammunition is available"), 1, "{posted:?}");
}

/// A warning is said once a run: asking first must not use it up.
#[test]
fn a_warning_is_still_said_by_the_fight_after_asking() {
    let warned = |fight: &Fight| {
        fight
            .surface
            .posted_system_messages
            .iter()
            .filter(|text| text.contains("no weapons found that can be autoselected"))
            .count()
    };
    let mut fight = fighter(
        vec![equipment(1, "Ice Sword", 0x08)],
        MonsterDamageType::Fire,
    );
    for _ in 0..3 {
        let _ = foreseen(&mut fight);
    }
    assert!(fight.surface.posted_system_messages.is_empty());
    fight.toggle();
    for _ in 0..4 {
        step(&mut fight);
    }
    assert_eq!(warned(&fight), 1);
}

/// A crafting that keeps what the fight does with it.
#[derive(Default)]
struct Bench {
    /// The one thing it can make, if any.
    makes: &'static str,
    looked: Cell<usize>,
    told: Vec<String>,
}

impl AmmunitionCrafting for Bench {
    fn resolve(
        &mut self,
        _: &mut dyn Automation,
        _: &CombatSettings,
        name: &str,
        _: i32,
    ) -> Option<u32> {
        self.told.push(format!("plan {name}"));
        (name == self.makes).then_some(7)
    }

    fn can_make(&self, _: &mut dyn Automation, _: &CombatSettings, name: &str, _: i32) -> bool {
        self.looked.set(self.looked.get() + 1);
        name == self.makes
    }

    fn was_asked(&mut self, _: &mut dyn Automation) {
        self.told.push("asked".to_owned());
    }

    fn request(&mut self, _: &mut dyn Automation, _: &CombatSettings, _: u32) -> bool {
        self.told.push("make".to_owned());
        false
    }
}

/// Arrows that could be made count for the fight and for who asks; only the
/// fight lets the crafting say something about it.
#[test]
fn arrows_that_could_be_made_are_only_looked_for() {
    let mut fight = empty_bow();
    fight
        .surface
        .item_entries
        .push(inventory_item(5, "Pyreal Mote", 0x80, 0, false));
    let mut bench = Bench {
        makes: "Deadly Fire Arrow",
        ..Bench::default()
    };
    fight.controller.warm_spell_catalogs(&mut fight.surface);
    let monster = fight.surface.targets[0].clone();
    let actions = fight.settings.rules[0].actions().clone();
    let seen = fight
        .controller
        .foresee(
            &mut Look {
                automation: &mut fight.surface,
                settings: &fight.settings,
                crafting: Some(&bench),
            },
            &actions,
            &monster,
        )
        .unwrap();
    assert!(matches!(
        seen.attack,
        ForeseenAttack::With {
            element: MonsterDamageType::Fire,
            ..
        }
    ));
    assert!(bench.looked.get() > 0);
    assert!(bench.told.is_empty());

    let element = fight.controller.attack_element_for(
        &mut mosstank_combat::controller::Ctx {
            automation: &mut fight.surface,
            settings: &fight.settings,
            vitals: &fight.vitals,
            crafting: Some(&mut bench),
        },
        &monster,
    );
    assert_eq!(element, MonsterDamageType::Fire);
    assert!(!bench.told.is_empty(), "the fight does");
}
