//! "What the bot will do" in the Monster Rules window: what it says of the
//! monster selected in the world, when it follows the selection, and that
//! asking changes nothing in the fight. New behaviour (owner, 2026-12-20),
//! not a port.

mod common;

use ac_plugin_abi::Event;
use ac_plugin_abi::calls;
use ac_plugin_abi::combat::CombatTarget;
use ac_plugin_abi::items::EquipmentItem;
use ac_plugin_abi::magic::SpellInfo;
use ac_plugin_abi::navigation::NavigationObject;
use ac_plugin_abi::social::SelectionState;
use ac_plugin_abi::world::{
    ItemProperties, ObjectChange, ObjectChangeKind, ObjectClass, SelectionChange, WeaponProfile,
    WorldObject, selection_source,
};
use common::World;
use common::automation::{FakeAutomation, combat_target, equipment_item, navigation_at, skill};
use mosstank::MossTank;
use mosstank::client::SessionClient;
use mosstank_formats::gameinfo::FILE_NAME;

const DRUDGE: u32 = 0x8000_0010;
const TUSKER: u32 = 0x8000_0011;
const CHEST: u32 = 0x8000_0012;
const STRONG: u32 = 0x5000_0001;
const WEAK: u32 = 0x5000_0002;

const HINT: &str = "Select a monster to see what the bot will do.";

/// The species of the two monsters about.
const DATABASE: &str = "3\nDBVersion\n1\nVersionInt\nn\n1\ni\n9\n\
     DBLastUpdateTime\n2\nZero\nTime\nn\nn\n1\ni\n0\ni\n7\n\
     SpeciesMembers\n3\nMonster\nSpecies\nMaximumHealth\ny\nn\nn\n2\n\
     s\nDrudge Skulker\ni\n3\ni\n50\ns\nSnow Tusker\ni\n8\ni\n2215\n";

/// The plugin in a world with this client and the database.
fn enabled(automation: FakeAutomation) -> (World, MossTank) {
    let mut world = World::with_automation(automation);
    world.profiles.insert(FILE_NAME, DATABASE);
    let mut plugin = world.enable();
    world.ticks(&mut plugin, 5);
    (world, plugin)
}

fn monster(id: u32, name: &str, species: (i32, &str), distance: f32) -> CombatTarget {
    CombatTarget {
        species_id: species.0,
        species_name: species.1.to_owned(),
        ..combat_target(id, name, 7, distance)
    }
}

/// A fighter with two fire swords on the Items page, the weaker one last,
/// two monsters about, and the window open.
fn fighter() -> (World, MossTank) {
    let mut automation = FakeAutomation::combat_capable();
    for (id, name) in [(STRONG, "Silver Fire Sword"), (WEAK, "Iron Fire Sword")] {
        automation.item_entries.push(common::item(id, name, 1));
        automation.equipment.push(EquipmentItem {
            damage_type: 0x0010,
            weapon_skill: 0,
            ..equipment_item(id, name, 1)
        });
    }
    automation.hostile_targets = vec![
        monster(DRUDGE, "Drudge Skulker", (3, "Drudge"), 4.0),
        monster(TUSKER, "Snow Tusker", (8, "Tusker"), 12.0),
    ];
    let (mut world, mut plugin) = enabled(automation);
    let p = &mut plugin;
    for id in [STRONG, WEAK] {
        world.select_object(id);
        world.act(p, "AddSelectedItem");
    }
    world.select_object(0);
    world.act(p, "OpenMonsterRules");
    world.act_text(p, "SetMonsterRuleDamage", "Fire");
    (world, plugin)
}

fn add(world: &mut World, p: &mut MossTank, spec: &str) {
    world.act_text(p, "SetMonsterRulesDraft", spec);
    world.act(p, "AddMonsterRulesDraft");
}

fn appraised(world: &mut World, p: &mut MossTank, id: u32, damage: i32) {
    let properties = ItemProperties {
        weapon: Some(WeaponProfile {
            weapon_skill: 44,
            damage,
            ..WeaponProfile::default()
        }),
        ..ItemProperties::default()
    };
    world.automation().properties.insert(id, properties);
    let kind = ObjectChangeKind::IdentReceived;
    let change = ObjectChange {
        object_id: id,
        kind,
        revision: 1,
        changed_fields: kind.fields(),
        current: Some(WorldObject {
            object_id: id,
            object_class: ObjectClass::MeleeWeapon,
            is_owned: true,
            last_id_time: 1,
            ..WorldObject::default()
        }),
    };
    world.send(p, Event::ObjectChanged(change));
}

/// Time for the window to ask again (a test's tick is a sixtieth of a
/// second).
fn look(world: &mut World, p: &mut MossTank) {
    world.ticks(p, 40);
}

fn select(world: &mut World, p: &mut MossTank, id: u32) {
    world.select_object(id);
    look(world, p);
}

/// The rows shown, each "caption: text".
fn rows(world: &mut World, p: &mut MossTank) -> Vec<String> {
    (1..=5)
        .map(|row| {
            let caption = world.ui_text(p, &format!("MonsterPlanCaption{row}"));
            let text = world.ui_text(p, &format!("MonsterPlanText{row}"));
            if caption.is_empty() {
                text
            } else {
                format!("{caption}: {text}")
            }
        })
        .filter(|row| !row.is_empty())
        .collect()
}

fn title(world: &mut World, p: &mut MossTank) -> String {
    world.ui_text(p, "MonsterRuleTitle")
}

// ── What it says ────────────────────────────────────────────────────────

#[test]
fn the_rule_the_weapon_and_why_are_said_in_plain_words() {
    let (mut world, mut plugin) = fighter();
    let p = &mut plugin;
    appraised(&mut world, p, STRONG, 52);
    appraised(&mut world, p, WEAK, 47);
    look(&mut world, p);
    assert_eq!(world.ui_text(p, "MonsterPlanHint"), HINT);
    assert!(rows(&mut world, p).is_empty());

    select(&mut world, p, DRUDGE);
    assert_eq!(world.ui_text(p, "MonsterPlanHint"), "");
    assert_eq!(
        rows(&mut world, p),
        [
            "Monster: Drudge Skulker, by the rule for everything else",
            "Debuffs: None",
            "Attack: Silver Fire Sword, fire, 52 per hit; next best Iron Fire Sword, 47",
        ]
    );
    // Another monster, by a rule of its own that names the weapon.
    add(&mut world, p, "Snow Tusker");
    world.act_text(p, "SetMonsterRuleWeapon", "Iron Fire Sword");
    select(&mut world, p, TUSKER);
    assert_eq!(
        rows(&mut world, p),
        [
            "Monster: Snow Tusker, by its own rule; out of reach now",
            "Debuffs: None",
            "Attack: Iron Fire Sword, fire, named by the rule",
        ]
    );
    select(&mut world, p, 0);
    assert_eq!(world.ui_text(p, "MonsterPlanHint"), HINT);
    assert!(rows(&mut world, p).is_empty());
}

/// A weapon picked on a rule that asked for a wand is fought with at once,
/// and an off hand set back to Automatic is chosen automatically again: the
/// fight reads the modes, not only the items.
#[test]
fn a_weapon_picked_over_a_mode_takes_its_place_at_once() {
    let (mut world, mut plugin) = fighter();
    let p = &mut plugin;
    let attack = |world: &mut World, p: &mut MossTank| {
        look(world, p);
        rows(world, p)[2].clone()
    };
    world.act_text(p, "SetMonsterRuleWeapon", "None (use a wand)");
    select(&mut world, p, DRUDGE);
    assert_eq!(
        attack(&mut world, p),
        "Attack: None: it needs a wand, and none you carry is on the Items page; the macro stops"
    );
    world.act_text(p, "SetMonsterRuleWeapon", "Iron Fire Sword");
    assert_eq!(
        attack(&mut world, p),
        "Attack: Iron Fire Sword, fire, named by the rule"
    );
    // The Monsters page's click goes on to the next item, then to automatic.
    for _ in 0..2 {
        world.act_int(p, "CycleMonsterWeaponAt", 0);
    }
    assert!(!attack(&mut world, p).contains("named"));
}

#[test]
fn a_rule_that_does_not_fight_says_so() {
    let (mut world, mut plugin) = fighter();
    let p = &mut plugin;
    add(&mut world, p, "species==Drudge");
    for switch in ["Attack", "Streak", "Ring"] {
        if world.ui_bool(p, &format!("MonsterRule{switch}")) {
            world.act(p, &format!("ToggleMonsterRule{switch}"));
        }
    }
    select(&mut world, p, DRUDGE);
    assert_eq!(
        rows(&mut world, p),
        [
            "Monster: Drudge Skulker, by the rule every Drudge",
            "Debuffs: None",
            "Attack: None: Attack, Streak and Ring are off in this rule",
        ]
    );
    world.act_text(p, "SetMonsterRulePriority", "-1 (ignore)");
    look(&mut world, p);
    assert_eq!(
        rows(&mut world, p),
        [
            "Monster: Drudge Skulker, by the rule every Drudge",
            "Attack: None: priority -1 leaves these monsters alone",
        ]
    );
}

/// The debuffs the character can cast, in the order they go out, then the
/// spell; a long list goes on in a second row.
#[test]
fn a_caster_is_told_its_debuffs_in_order_and_its_spell() {
    let (mut world, mut plugin) = caster();
    let p = &mut plugin;
    for switch in ["Imperil", "Yield", "Vulnerability"] {
        world.act(p, &format!("ToggleMonsterRule{switch}"));
    }
    select(&mut world, p, DRUDGE);
    assert_eq!(
        rows(&mut world, p),
        [
            "Monster: Drudge Skulker, by the rule for everything else",
            "Debuffs: Yield, Imperil, fire vulnerability",
            "Attack: Flame Bolt VI with Plain Wand, fire, nothing listed suits it better",
        ]
    );
    // One the character has no spell for is not cast, so it is not listed.
    for switch in ["Imperil", "Yield", "Vulnerability", "Fester"] {
        world.act(p, &format!("ToggleMonsterRule{switch}"));
    }
    look(&mut world, p);
    assert_eq!(
        rows(&mut world, p)[1],
        "Debuffs: None to cast now: it has them already, or no usable spell does it"
    );
}

/// A mage with a plain wand, three debuffs and a fire bolt.
fn caster() -> (World, MossTank) {
    let mut automation = FakeAutomation::combat_capable();
    let wand = 0x5000_0009;
    automation
        .item_entries
        .push(common::item(wand, "Plain Wand", 0x8000));
    automation
        .equipment
        .push(equipment_item(wand, "Plain Wand", 0x8000));
    automation.skills = vec![
        skill(34, "War Magic", 400),
        skill(31, "Creature Enchantment", 400),
        skill(33, "Life Magic", 400),
    ];
    automation.catalog_spells = mosstank_combat::testing::debuff_spells();
    automation.known_combat_spells = mosstank_combat::testing::debuff_spells()
        .into_iter()
        .filter(|spell| {
            [
                "Imperil Other VI",
                "Magic Yield Other VI",
                "Fire Vulnerability Other VI",
            ]
            .contains(&spell.name.as_str())
        })
        .chain([SpellInfo {
            spell_id: 85,
            name: "Flame Bolt VI".to_owned(),
            family: 1,
            tier: 6,
            difficulty: 200,
            school: 34,
            base_range_constant: 80.0,
            is_offensive: true,
            is_projectile: true,
            ..SpellInfo::default()
        }])
        .collect();
    automation.hostile_targets = vec![monster(DRUDGE, "Drudge Skulker", (3, "Drudge"), 4.0)];
    let (mut world, mut plugin) = enabled(automation);
    let p = &mut plugin;
    world.select_object(wand);
    world.act(p, "AddSelectedItem");
    world.select_object(0);
    world.act(p, "OpenMonsterRules");
    world.act_text(p, "SetMonsterRuleDamage", "Fire");
    (world, plugin)
}

/// What stands in the way of the attack is said instead of promising it.
#[test]
fn missing_ammunition_and_a_missing_wand_are_said() {
    let (mut world, mut plugin) = fighter();
    let p = &mut plugin;
    let bow = 0x5000_0007;
    let automation = world.automation();
    automation
        .item_entries
        .push(ac_plugin_abi::items::InventoryItem {
            valid_locations: 0x0040_0000,
            ammo_type: 1,
            ..common::item(bow, "Frost Bow", 0x100)
        });
    automation.equipment.push(EquipmentItem {
        damage_type: 0x08,
        ammo_type: 1,
        weapon_type: 1,
        ..equipment_item(bow, "Frost Bow", 0x100)
    });
    world.select_object(bow);
    world.act(p, "AddSelectedItem");
    world.act_text(p, "SetMonsterRuleWeapon", "Frost Bow");
    select(&mut world, p, DRUDGE);
    let attack = |world: &mut World, p: &mut MossTank| {
        look(world, p);
        rows(world, p).pop().unwrap()
    };
    assert_eq!(
        attack(&mut world, p),
        "Attack: Frost Bow, but no fire ammunition and an empty quiver"
    );
    let quiver = 0x5000_0008;
    world.automation().equipment.push(EquipmentItem {
        damage_type: 0x08,
        valid_locations: 0x0080_0000,
        equipped_location: 0x0080_0000,
        stack_size: 20,
        ..equipment_item(quiver, "Frost Arrow", 0x100)
    });
    assert_eq!(
        attack(&mut world, p),
        "Attack: Frost Bow, but no fire ammunition: it shoots the Frost Arrow in the quiver"
    );

    let (mut world, mut plugin) = caster();
    let p = &mut plugin;
    world.act(p, "ToggleMonsterRuleImperil");
    world.act(p, "RemoveSelectedItem");
    select(&mut world, p, DRUDGE);
    assert_eq!(
        rows(&mut world, p)[1..],
        [
            "Debuffs: Imperil needs a wand, and none you carry is on the Items page",
            "Attack: None: the macro stops until you add a wand",
        ]
    );
}

/// The words the window learns of monsters far off stay its own: whether the
/// fight walks up to one by a rule on its species does not depend on the
/// window being open.
#[test]
fn the_window_teaches_the_fight_no_species() {
    let walks = |open: bool| {
        let here = navigation_at(0.0);
        let mut there = here.position.clone();
        there.north_south += 12.0 / 240.0;
        let mut automation = FakeAutomation::default();
        automation.hostile_targets = vec![monster(TUSKER, "Snow Tusker", (8, "Tusker"), 12.0)];
        automation.navigation = here;
        let (mut world, mut plugin) = enabled(automation);
        let p = &mut plugin;
        world.act_text(p, "SetMonsterExpressionDraft", "species==Tusker");
        world.act(p, "AddMonsterRule");
        // Everything else is left alone.
        while world.ui_list(p, "MonsterPriorityColumn")[0] != "-1" {
            world.act_int(p, "CycleMonsterPriorityAt", 0);
        }
        world.vt(p, "opt set EnableCombat true");
        world.vt(p, "opt set ApproachDistance 0.25");
        world.vt(p, "opt set EnableNav true");
        world.set_reply::<calls::NavigationObject>(&Some(NavigationObject {
            object_id: TUSKER,
            name: "Snow Tusker".to_owned(),
            position: there,
            ..NavigationObject::default()
        }));
        if open {
            world.act(p, "OpenMonsterRules");
            select(&mut world, p, TUSKER);
            assert_eq!(
                rows(&mut world, p)[0],
                "Monster: Snow Tusker, by the rule every Tusker; out of reach now"
            );
        }
        world.vt(p, "start");
        world.ticks(p, 360);
        world.automation().movement_intents.len()
    };
    assert_eq!(walks(true), walks(false));
}

// ── The selection ───────────────────────────────────────────────────────

#[test]
fn a_monster_selected_chooses_its_rule_once() {
    let (mut world, mut plugin) = fighter();
    let p = &mut plugin;
    add(&mut world, p, "species==Drudge");
    add(&mut world, p, "Snow Tusker");
    select(&mut world, p, DRUDGE);
    assert_eq!(title(&mut world, p), "every Drudge");
    // The player's click stays, while the monster does and after it.
    world.act_int(p, "SelectMonsterRulesRow", 2);
    look(&mut world, p);
    assert_eq!(title(&mut world, p), "Everything else");
    for same in [0, CHEST, DRUDGE] {
        select(&mut world, p, same);
        assert_eq!(title(&mut world, p), "Everything else");
    }
    select(&mut world, p, TUSKER);
    assert_eq!(title(&mut world, p), "Snow Tusker");
}

/// The fight selects each monster it attacks: the plan goes with it, the
/// rule the player is looking at does not.
#[test]
fn a_monster_the_bot_selected_does_not_take_the_rule_away() {
    let (mut world, mut plugin) = fighter();
    let p = &mut plugin;
    add(&mut world, p, "Snow Tusker");
    world.act_int(p, "SelectMonsterRulesRow", 1);
    let changed = |source| {
        Event::SelectionChanged(SelectionChange {
            selected: Some(TUSKER),
            source,
            ..SelectionChange::default()
        })
    };
    world.select_object(TUSKER);
    world.send(p, changed(selection_source::PLUGIN));
    look(&mut world, p);
    assert_eq!(title(&mut world, p), "Everything else");
    assert_eq!(
        rows(&mut world, p)[0],
        "Monster: Snow Tusker, by its own rule; out of reach now"
    );
    // The player clicks the same monster.
    world.send(p, changed(selection_source::MOUSE));
    look(&mut world, p);
    assert_eq!(title(&mut world, p), "Snow Tusker");
}

// ── Asking ──────────────────────────────────────────────────────────────

#[test]
fn it_is_worked_out_only_while_shown_and_twice_a_second() {
    let mut world = World::with_character("Asker");
    let mut plugin = world.enable();
    let p = &mut plugin;
    world.set_reply::<calls::SelectionState>(&SelectionState {
        selected: Some(DRUDGE),
        previous: None,
    });
    world.set_reply::<calls::CombatHostileTargets>(&vec![monster(
        DRUDGE,
        "Drudge Skulker",
        (3, "Drudge"),
        4.0,
    )]);
    let reads = |world: &World| world.requests::<calls::EquipmentOwned>().len();
    world.ticks(p, 120);
    assert_eq!(reads(&world), 0, "hidden");
    world.act(p, "OpenMonsterRules");
    let before = reads(&world);
    world.ticks(p, 120);
    let asked = reads(&world) - before;
    assert!((3..=5).contains(&asked), "{asked} in two seconds");
}

/// The answer is worked out over some ticks: what changes meanwhile never
/// makes one that is half of the old settings and half of the new, and the
/// new one is there half a second later.
#[test]
fn a_change_in_the_middle_never_mixes_two_answers() {
    let start = || {
        let (mut world, mut plugin) = caster();
        for switch in ["Imperil", "Yield", "Vulnerability"] {
            world.act(&mut plugin, &format!("ToggleMonsterRule{switch}"));
        }
        select(&mut world, &mut plugin, DRUDGE);
        (world, plugin)
    };
    let (mut world, mut plugin) = start();
    let with_wand = rows(&mut world, &mut plugin);
    assert!(with_wand[1].contains("peril"), "{with_wand:?}");
    world.act(&mut plugin, "RemoveSelectedItem");
    look(&mut world, &mut plugin);
    let without = rows(&mut world, &mut plugin);
    assert!(without[1].contains("needs a wand"), "{without:?}");
    for tick in 0..40 {
        let (mut world, mut plugin) = start();
        let p = &mut plugin;
        world.ticks(p, tick);
        world.act(p, "RemoveSelectedItem");
        let mut waited = 0;
        loop {
            let shown = rows(&mut world, p);
            if shown == without {
                break;
            }
            assert_eq!(shown, with_wand, "{tick} ticks on");
            waited += 1;
            assert!(waited < 45, "{tick} ticks on");
            world.tick(p);
        }
    }
}

/// The same fight with the window closed and with it open on the monster:
/// the same casts and swings, the same chat, the same warnings.
#[test]
fn the_fight_is_the_same_with_the_window_asking() {
    let run =
        |open: bool, start: fn() -> (World, MossTank), setup: fn(&mut World, &mut MossTank)| {
            let (mut world, mut plugin) = start();
            let p = &mut plugin;
            setup(&mut world, p);
            if !open {
                world.with_tank(p, |_, client| client.show_window("monster-rules", false));
            }
            assert_eq!(world.ui_bool(p, "MonsterRulesShown"), open);
            select(&mut world, p, DRUDGE);
            assert_eq!(rows(&mut world, p).is_empty(), !open, "{open}");
            world.clear_chat();
            world.vt(p, "opt set EnableCombat true");
            world.vt(p, "start");
            world.ticks(p, 600);
            let chat = world.chat();
            let automation = world.automation();
            (
                automation.call_log.clone(),
                automation.cast_spell_ids.clone(),
                chat,
            )
        };
    type Start = fn() -> (World, MossTank);
    type Setup = fn(&mut World, &mut MossTank);
    let cases: [(&str, Start, Setup); 4] = [
        ("swords", fighter, |_, _| {}),
        ("nothing suits it", fighter, |world, p| {
            world.act_text(p, "SetMonsterRuleDamage", "Cold");
        }),
        ("debuffs and bolts", caster, |world, p| {
            world.act(p, "ToggleMonsterRuleImperil");
            world.act(p, "ToggleMonsterRuleYield");
        }),
        ("a spell nobody knows", caster, |world, p| {
            world.act_text(p, "SetMonsterRuleDamage", "Acid");
        }),
    ];
    for (name, start, setup) in cases {
        let closed = run(false, start, setup);
        let open = run(true, start, setup);
        assert!(
            !closed.0.is_empty() || !closed.1.is_empty(),
            "{name}: no fight: {closed:?}"
        );
        assert_eq!(open, closed, "{name}");
    }
}
