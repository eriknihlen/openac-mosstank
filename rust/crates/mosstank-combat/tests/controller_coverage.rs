//! Which elements the weapons on the Items page leave out
//! (`CombatController::search_element_coverage`), held to what the fight then does.
//! New behaviour (owner, 2026-12-20), not a port.

mod common;

use std::cell::Cell;

use ac_plugin_abi::character::Training;
use ac_plugin_abi::items::EquipmentItem;
use common::{
    FakeAutomation, Fight, Gear, equipment, inventory_item, missile_skill, only_rule, peaceful,
    rule_with, skill, target, wand,
};
use mosstank_automation::Automation;
use mosstank_combat::controller::{
    AmmunitionCrafting, CoverageSearch, ElementCoverage, ForeseenAttack, Look,
};
use mosstank_data::damage::MonsterDamageType as Element;
use mosstank_formats::gameinfo::VtankGameInfoDatabase;
use mosstank_formats::usd::{VtankCell, VtankDatabase, VtankRow};
use mosstank_settings::model::CombatSettings;
use mosstank_settings::monster::{MonsterActionFlags, MonsterRuleActions, secondary_equip};

/// The elements, with the game database's number of each.
const ELEMENTS: [(Element, &str); 7] = [
    (Element::Slash, "2"),
    (Element::Pierce, "0"),
    (Element::Bludgeon, "1"),
    (Element::Cold, "5"),
    (Element::Fire, "6"),
    (Element::Acid, "3"),
    (Element::Electric, "4"),
];

const WAR: u32 = 34;
const VOID: u32 = 43;
const LIFE: u32 = 33;

/// The fixture database with one more monster for each element, weak to
/// that one alone.
fn database() -> VtankGameInfoDatabase {
    let text = mosstank_formats::fixtures::read_vtank("gameinfodb-excerpt.ugd");
    let mut document = VtankDatabase::parse(&text).unwrap();
    let mut fire_arrow = vec![VtankCell::string("Deadly Fire Arrow")];
    fire_arrow.extend([5, 230, 6, 20, 0, 0, 0].map(VtankCell::int));
    let arrows = document.find_mut("AmmunitionOptions").unwrap();
    arrows.rows.push(VtankRow { cells: fire_arrow });
    let weak = document.find_mut("MonsterDamageOverrides").unwrap();
    for (element, number) in ELEMENTS {
        weak.rows.push(VtankRow {
            cells: vec![
                VtankCell::string(&format!("Weak to {element:?}")),
                VtankCell::string(number),
            ],
        });
    }
    VtankGameInfoDatabase::parse(&document.render()).unwrap()
}

fn bow(id: u32, name: &'static str, damage_type: i32) -> Gear {
    Gear::new(id, name, damage_type).item_type(0x100).ammo(1, 1)
}

/// A character with this gear, all of it on the Items page, and these
/// skills; its rule leaves the element to the fight.
fn fighter(gear: Vec<EquipmentItem>, trained: &[u32]) -> Fight {
    let mut settings = only_rule(
        CombatSettings::default(),
        rule_with(
            "DEFAULT",
            MonsterRuleActions {
                flags: MonsterActionFlags::ATTACK,
                damage_type: Element::Auto,
                secondary_equip_raw: secondary_equip::NONE,
                ..MonsterRuleActions::default()
            },
        ),
    );
    for item in &gear {
        settings.combat_item_object_ids.insert(item.object_id);
        settings.combat_item_order.push(item.name.clone());
    }
    let mut skills = vec![missile_skill()];
    skills.extend(
        trained
            .iter()
            .map(|id| skill(*id, "Magic", Training::Trained, 300)),
    );
    let surface = FakeAutomation {
        combat_snapshot: peaceful(),
        equipment_items: gear,
        character_skills: skills,
        ..FakeAutomation::default()
    };
    Fight::with_game_info(surface, settings, database())
}

fn built(gear: Vec<Gear>) -> Vec<EquipmentItem> {
    gear.into_iter().map(Gear::build).collect()
}

fn step(fight: &mut Fight, search: &mut CoverageSearch) -> Option<ElementCoverage> {
    fight.controller.search_element_coverage(
        &mut Look {
            automation: &mut fight.surface,
            settings: &fight.settings,
            crafting: None,
        },
        search,
    )
}

/// The answer: at most the weapons looked at, three types of launcher asked
/// for seven elements, and a last step.
fn coverage(fight: &mut Fight) -> Option<ElementCoverage> {
    let mut search = CoverageSearch::default();
    (0..23).find_map(|_| step(fight, &mut search))
}

fn missing(fight: &mut Fight) -> Vec<Element> {
    match coverage(fight) {
        Some(ElementCoverage::Missing(elements)) => elements,
        other => panic!("{other:?}"),
    }
}

/// Every element but these.
fn all_but(covered: &[Element]) -> Vec<Element> {
    ELEMENTS
        .iter()
        .map(|(element, _)| *element)
        .filter(|element| !covered.contains(element))
        .collect()
}

/// The elements the fight does not strike with against a monster weak to
/// that element alone.
fn not_struck_with(fight: &mut Fight) -> Vec<Element> {
    fight.controller.warm_spell_catalogs(&mut fight.surface);
    let actions = fight.settings.rules[0].actions().clone();
    ELEMENTS
        .iter()
        .map(|(element, _)| *element)
        .filter(|wanted| {
            let monster = target(10, &format!("Weak to {wanted:?}"), 4.0, 0.0);
            let seen = fight
                .controller
                .foresee(
                    &mut Look {
                        automation: &mut fight.surface,
                        settings: &fight.settings,
                        crafting: None,
                    },
                    &actions,
                    &monster,
                )
                .expect("the spells are sorted");
            !matches!(seen.attack, ForeseenAttack::With { element, .. } if element == *wanted)
        })
        .collect()
}

fn arrows(fight: &mut Fight, names: &[&str]) {
    fight.surface.item_entries = names
        .iter()
        .zip(5000..)
        .map(|(name, id)| inventory_item(id, name, 0x100, 0, false))
        .collect();
}

#[test]
fn the_elements_no_listed_weapon_strikes_with_are_missing() {
    let mut fight = fighter(
        built(vec![
            equipment(1, "Fire Sword", 0x10),
            equipment(2, "Ice Sword", 0x08),
            // Slash or pierce: the fight takes it for a slashing one.
            equipment(3, "Plain Sword", 0x03),
        ]),
        &[],
    );
    assert_eq!(
        missing(&mut fight),
        all_but(&[Element::Slash, Element::Cold, Element::Fire])
    );
}

/// An imbue is the weapon's element, whatever damage it deals.
#[test]
fn a_rend_covers_its_element_and_not_the_damage_under_it() {
    let rending = EquipmentItem {
        imbued_effect: 0x0040,
        ..equipment(1, "Acid Rending Sword", 0x10).build()
    };
    let mut fight = fighter(vec![rending], &[]);
    assert_eq!(missing(&mut fight), all_but(&[Element::Acid]));
}

#[test]
fn with_every_element_covered_nothing_is_missing() {
    let gear = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40]
        .into_iter()
        .zip(1..)
        .map(|(damage, id)| equipment(id, "Sword", damage))
        .collect();
    assert_eq!(missing(&mut fighter(built(gear), &[])), []);
}

/// A plain bow covers what there are arrows of, until they run out.
#[test]
fn a_bow_covers_what_it_has_arrows_of() {
    let mut fight = fighter(built(vec![bow(1, "Plain Bow", 0)]), &[]);
    assert_eq!(missing(&mut fight), all_but(&[]));
    arrows(&mut fight, &["Deadly Fire Arrow"]);
    assert_eq!(missing(&mut fight), all_but(&[Element::Fire]));
    fight.surface.item_entries.clear();
    assert_eq!(missing(&mut fight), all_but(&[]));
}

/// A bow with an element of its own is chosen for that one only, and needs
/// arrows of it.
#[test]
fn an_elemental_bow_covers_its_own_element_while_it_has_arrows_of_it() {
    let mut fight = fighter(built(vec![bow(1, "Fire Bow", 0x10)]), &[]);
    assert_eq!(missing(&mut fight), all_but(&[]));
    arrows(&mut fight, &["Deadly Fire Arrow"]);
    assert_eq!(missing(&mut fight), all_but(&[Element::Fire]));
}

#[test]
fn a_weapon_the_automatic_choice_may_not_use_covers_nothing() {
    let mut fight = fighter(
        built(vec![
            equipment(1, "Fire Sword", 0x10),
            equipment(2, "Off-hand Ice Sword", 0x08),
            equipment(3, "Unused Acid Sword", 0x20),
            equipment(4, "Unlisted Club", 0x04),
        ]),
        &[],
    );
    fight.settings.item_use_specifiers.insert(2, 2);
    fight.settings.item_use_specifiers.insert(3, 0);
    fight.settings.combat_item_object_ids.remove(&4);
    assert_eq!(missing(&mut fight), all_but(&[Element::Fire]));
}

/// A fighter's wand is for its buffs: the fight never picks it while
/// something can strike.
#[test]
fn a_wand_covers_nothing_beside_a_weapon_that_strikes() {
    let mut fight = fighter(
        built(vec![
            equipment(1, "Fire Sword", 0x10),
            wand(2, "Plain Wand"),
        ]),
        &[WAR],
    );
    assert_eq!(missing(&mut fight), all_but(&[Element::Fire]));
}

/// A war mage's spell takes the wand's element; a plain wand leaves it to
/// the monster.
#[test]
fn a_war_mages_wands_cover_their_elements_and_a_plain_one_covers_all() {
    let fire = Gear {
        damage_type: 0x10,
        ..wand(1, "Fire Wand")
    };
    let mut fight = fighter(built(vec![fire]), &[WAR]);
    assert_eq!(missing(&mut fight), all_but(&[Element::Fire]));
    let mut fight = fighter(built(vec![wand(1, "Plain Wand")]), &[WAR]);
    assert_eq!(missing(&mut fight), []);
}

#[test]
fn a_mage_whose_spells_have_no_element_misses_none() {
    for school in [VOID, LIFE] {
        let mut fight = fighter(built(vec![wand(1, "Plain Wand")]), &[school]);
        assert_eq!(
            coverage(&mut fight),
            Some(ElementCoverage::SpellsWithoutElement),
            "{school}"
        );
        // One that fights with a sword does.
        let mut fight = fighter(
            built(vec![
                wand(1, "Plain Wand"),
                equipment(2, "Fire Sword", 0x10),
            ]),
            &[school],
        );
        assert_eq!(missing(&mut fight), all_but(&[Element::Fire]));
        // And so does one with nothing to cast with.
        assert_eq!(
            missing(&mut fighter(Vec::new(), &[school])),
            all_but(&[]),
            "{school}"
        );
    }
}

#[test]
fn nothing_is_claimed_until_every_listed_weapon_is_appraised() {
    let mut fight = fighter(
        built(vec![
            equipment(1, "Fire Sword", 0x10),
            equipment(2, "New Sword", 0),
        ]),
        &[],
    );
    fight.surface.unassessed_ids = vec![2];
    assert_eq!(coverage(&mut fight), Some(ElementCoverage::Checking));
    // One the main hand may not use is not waited for.
    fight.settings.item_use_specifiers.insert(2, 2);
    assert_eq!(missing(&mut fight), all_but(&[Element::Fire]));
    fight.settings.item_use_specifiers.remove(&2);
    fight.surface.unassessed_ids.clear();
    assert_eq!(missing(&mut fight), all_but(&[Element::Fire]));
}

/// Without the game database nobody knows an arrow's element.
#[test]
fn a_bow_without_the_game_database_is_not_called_a_gap() {
    let mut fight = fighter(
        built(vec![
            equipment(1, "Fire Sword", 0x10),
            bow(2, "Plain Bow", 0),
        ]),
        &[],
    );
    fight
        .controller
        .replace_game_info(VtankGameInfoDatabase::default());
    assert_eq!(
        coverage(&mut fight),
        Some(ElementCoverage::NoAmmunitionTable)
    );
    // It matters only where the bow might have helped.
    fight.settings.item_use_specifiers.insert(2, 0);
    assert_eq!(missing(&mut fight), all_but(&[Element::Fire]));
}

/// The page and the fight agree: what is called missing is what the fight
/// does not strike with, when the monster is weak to that alone.
#[test]
fn what_is_missing_is_what_the_fight_cannot_strike_with() {
    let rending = |id, imbued_effect| EquipmentItem {
        imbued_effect,
        ..equipment(id, "Rending Sword", 0x01).build()
    };
    let plain_bow = || bow(7, "Plain Bow", 0).build();
    let fire_wand = || EquipmentItem {
        damage_type: 0x10,
        ..wand(8, "Fire Wand").build()
    };
    let plain_wand = || wand(9, "Plain Wand").build();
    let sword = |id, damage| equipment(id, "Sword", damage).build();
    for (case, gear, trained) in [
        ("swords", vec![sword(1, 0x10), sword(2, 0x20)], &[][..]),
        ("rends", vec![rending(1, 0x80), rending(2, 0x100)], &[]),
        ("a bow", vec![plain_bow()], &[]),
        ("a bow and a sword", vec![plain_bow(), sword(1, 0x04)], &[]),
        (
            "a sword and a wand",
            vec![sword(1, 0x10), plain_wand()],
            &[WAR],
        ),
        ("a fire wand", vec![fire_wand()], &[WAR]),
        ("a plain wand", vec![plain_wand()], &[WAR]),
    ] {
        let mut fight = fighter(gear, trained);
        arrows(&mut fight, &["Deadly Fire Arrow"]);
        assert_eq!(missing(&mut fight), not_struck_with(&mut fight), "{case}");
    }
}

/// What changed while the answer was worked out counts in the next one.
#[test]
fn a_search_starts_over_once_it_is_answered() {
    let mut fight = fighter(built(vec![bow(1, "Plain Bow", 0)]), &[]);
    let mut search = CoverageSearch::default();
    let mut answer = |fight: &mut Fight| loop {
        if let Some(answer) = step(fight, &mut search) {
            return answer;
        }
    };
    assert_eq!(answer(&mut fight), ElementCoverage::Missing(all_but(&[])));
    arrows(&mut fight, &["Deadly Fire Arrow"]);
    assert_eq!(
        answer(&mut fight),
        ElementCoverage::Missing(all_but(&[Element::Fire]))
    );
}

/// Whether an arrow could be made is dear to find out: one name a step, and
/// the answer is the same.
#[test]
fn a_step_asks_the_crafting_about_one_arrow_at_most() {
    struct Bench {
        looked: Cell<usize>,
        makes: &'static str,
    }
    impl AmmunitionCrafting for Bench {
        fn resolve(
            &mut self,
            _: &mut dyn Automation,
            _: &CombatSettings,
            _: &str,
            _: i32,
        ) -> Option<u32> {
            panic!("only looked at")
        }
        fn can_make(&self, _: &mut dyn Automation, _: &CombatSettings, name: &str, _: i32) -> bool {
            self.looked.set(self.looked.get() + 1);
            name == self.makes
        }
        fn was_asked(&mut self, _: &mut dyn Automation) {
            panic!("only looked at")
        }
        fn request(&mut self, _: &mut dyn Automation, _: &CombatSettings, _: u32) -> bool {
            panic!("only looked at")
        }
    }
    for (makes, missing) in [
        ("Deadly Fire Arrow", all_but(&[Element::Fire])),
        ("nothing", all_but(&[])),
    ] {
        let mut fight = fighter(built(vec![bow(1, "Plain Bow", 0)]), &[]);
        let bench = Bench {
            looked: Cell::new(0),
            makes,
        };
        let mut search = CoverageSearch::default();
        let mut total = 0;
        let answer = loop {
            bench.looked.set(0);
            let answer = fight.controller.search_element_coverage(
                &mut Look {
                    automation: &mut fight.surface,
                    settings: &fight.settings,
                    crafting: Some(&bench),
                },
                &mut search,
            );
            assert!(bench.looked.get() <= 1);
            total += bench.looked.get();
            if let Some(answer) = answer {
                break answer;
            }
        };
        assert!(total > 1);
        assert_eq!(answer, ElementCoverage::Missing(missing), "{makes}");
    }
}

/// Asking is free of consequences.
#[test]
fn asking_says_nothing_and_asks_the_crafting_nothing_aloud() {
    let mut fight = fighter(built(vec![bow(1, "Plain Bow", 0)]), &[]);
    let _ = missing(&mut fight);
    assert!(fight.surface.posted_system_messages.is_empty());
    assert!(fight.surface.call_log.is_empty());
}
