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
    FakeAutomation, Fight, Gear, ammo_game_info, equipment, in_mode, inventory_item,
    learned_debuff, missile_skill, only_rule, peaceful, rule_with, skill, spell, target,
    wielded_caster,
};
use mosstank_automation::Automation;
use mosstank_combat::controller::{
    AmmunitionCrafting, ForeseenAttack, ForeseenSpell, Foresight, Look, WeaponChoice,
};
use mosstank_combat::item_debuff::CombatDebuffSourceKind;
use mosstank_data::damage::MonsterDamageType;
use mosstank_data::weapon::ladder::{Beaten, Step};
use mosstank_settings::model::CombatSettings;
use mosstank_settings::monster::{MonsterActionFlags, MonsterRuleActions, secondary_equip};

const MONSTER: u32 = 10;

/// Asks about the monster by the rule it gets, with no crafting.
fn foresee(fight: &mut Fight, monster: &CombatTarget) -> Option<Foresight> {
    let actions = fight.settings.resolve_rule(monster).actions().clone();
    fight.controller.foresee(
        &mut Look {
            automation: &mut fight.surface,
            settings: &fight.settings,
            crafting: None,
        },
        &actions,
        monster,
    )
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

/// A bow with no arrows at all.
fn empty_bow() -> Fight {
    let mut fight = fighter(
        vec![Gear::new(700, "Plain Bow", 0).item_type(0x100).ammo(1, 1)],
        MonsterDamageType::Auto,
    );
    fight.surface.character_skills = vec![missile_skill()];
    fight
}

/// One tick, the server answering the last cast at once.
fn step(fight: &mut Fight) {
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
    assert_eq!(weapon, None);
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

/// The same fight twice, one of them asked about each monster before and
/// after every tick: every tick leaves both alike.
fn asking_changes_nothing(name: &str, start: impl Fn() -> Fight) {
    let (mut alone, mut asked) = (start(), start());
    // The order a hash map prints in is its own: none here holds two.
    for fight in [&mut alone, &mut asked] {
        fight.surface.assessments.clear();
        fight.toggle();
    }
    let mut answers = 0;
    for tick in 0..12 {
        for fight in [&mut alone, &mut asked] {
            step(fight);
        }
        for monster in asked.surface.targets.clone() {
            answers += usize::from(foresee(&mut asked, &monster).is_some());
        }
        assert_eq!(trace(&mut asked), trace(&mut alone), "{name}, tick {tick}");
    }
    assert!(answers > 0, "{name}: never answered");
}

#[test]
fn the_fight_goes_on_as_if_nobody_had_asked() {
    asking_changes_nothing("casts", caster);
    asking_changes_nothing("swings", two_swords);
    asking_changes_nothing("a bow without arrows", empty_bow);
    asking_changes_nothing("a rolled element", || {
        let mut fight = caster();
        fight.settings.rules =
            settings(MonsterActionFlags::ATTACK, MonsterDamageType::Random).rules;
        fight
    });
    asking_changes_nothing("a streak it has not", || {
        let mut fight = caster();
        fight.settings.rules = settings(MonsterActionFlags::STREAK, MonsterDamageType::Fire).rules;
        fight
    });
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

/// A crafting that counts what the fight does with it.
#[derive(Default)]
struct Bench {
    looked: Cell<usize>,
    told: usize,
}

impl AmmunitionCrafting for Bench {
    fn resolve(
        &mut self,
        _: &mut dyn Automation,
        _: &CombatSettings,
        _: &str,
        _: i32,
    ) -> Option<u32> {
        self.told += 1;
        None
    }

    fn can_make(&self, _: &mut dyn Automation, _: &CombatSettings, name: &str, _: i32) -> bool {
        self.looked.set(self.looked.get() + 1);
        name == "Deadly Fire Arrow"
    }

    fn was_asked(&mut self, _: &mut dyn Automation) {
        self.told += 1;
    }

    fn request(&mut self, _: &mut dyn Automation, _: &CombatSettings, _: u32) -> bool {
        self.told += 1;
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
    let mut bench = Bench::default();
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
    assert_eq!(bench.told, 0);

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
    assert!(bench.told > 0, "the fight does");
}
