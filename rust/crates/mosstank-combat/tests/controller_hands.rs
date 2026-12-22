//! Which hand holds what: signed ids, imported hand-use flags, the off
//! hand's automatic picks, and the peace-when-idle rule
//! (`CombatControllerTests`, sixth part).

mod common;

use ac_plugin_abi::character::Training;
use ac_plugin_abi::combat::CombatMode;
use ac_plugin_abi::items::EquipmentItem;
use ac_plugin_abi::world::ObjectClass;
use common::{
    FakeAutomation, Fight, OFF_HAND_SLOT, equipment, inventory_item, only_rule, peaceful, physical,
    rule_with, single_rule, skill, target,
};
use mosstank_combat::CombatModeGate;
use mosstank_combat::gate::{GateTurn, Prepare};
use mosstank_data::damage::MonsterDamageType;
use mosstank_formats::gameinfo::VtankGameInfoDatabase;
use mosstank_formats::usd::{VtankCell, VtankDatabase, VtankRow};
use mosstank_meta::host::MetaHost;
use mosstank_meta::scheduler::{
    IdlePeaceContext, IdlePeaceRule, MACRO_RULE_TABLE, MacroContext, MacroFamily, MacroPassContext,
    MacroRule, MacroRuleSlot,
};
use mosstank_meta::testing::FakeHost;
use mosstank_settings::model::{AllSettings, CombatSettings, VitalSettings};
use mosstank_settings::monster::{MonsterActionFlags, MonsterRuleActions, secondary_equip};

/// `DriveEquipPasses`: one equipment step per pass, the gate's clock moved
/// between them; true once the gate reports the character ready.
fn drive_equip_passes(fight: &mut Fight) -> bool {
    for _ in 0..12 {
        if fight.equip_one_step("Fixture") {
            return true;
        }
        fight
            .controller
            .gate()
            .borrow_mut()
            .advance_pass(&mut fight.surface, 0.1);
    }
    false
}

fn fire_row(actions: MonsterRuleActions) -> CombatSettings {
    only_rule(
        CombatSettings::default(),
        rule_with(
            "DEFAULT",
            MonsterRuleActions {
                flags: MonsterActionFlags::ATTACK,
                damage_type: MonsterDamageType::Fire,
                ..actions
            },
        ),
    )
}

/// `SecondarySettings`.
fn secondary_settings(primary: u32, secondary: i32) -> CombatSettings {
    let mut settings = fire_row(MonsterRuleActions {
        weapon_object_id: primary,
        secondary_equip_raw: secondary,
        ..MonsterRuleActions::default()
    });
    // A rule may only name a weapon the Items page carries.
    settings.combat_item_object_ids.insert(primary);
    settings
}

/// `SecondarySkills`.
fn secondary_skills(
    shield_trained: bool,
    dual_wield_trained: bool,
) -> Vec<ac_plugin_abi::character::Skill> {
    let mut skills = Vec::new();
    if shield_trained {
        skills.push(skill(48, "Shield", Training::Trained, 300));
    }
    if dual_wield_trained {
        skills.push(skill(49, "Dual Wield", Training::Trained, 300));
    }
    skills
}

fn shield(id: u32) -> EquipmentItem {
    let mut shield = equipment(id, "Shield", 0).valid(0x0020_0000).build();
    shield.object_class = ObjectClass::Armor;
    shield
}

fn secondary_calls(log: &[String]) -> Vec<&String> {
    log.iter()
        .filter(|call| call.starts_with("EquipSecondary:"))
        .collect()
}

fn has(log: &[String], entry: &str) -> bool {
    log.iter().any(|call| call == entry)
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: SignedMonsterEquipmentIdsReachPrimaryAndOneHandSecondaryDispatch
#[test]
fn signed_monster_equipment_ids_reach_primary_and_one_hand_secondary_dispatch() {
    const PRIMARY: u32 = 0x8001_AC87;
    const SECONDARY: u32 = 0x8001_B291;
    let mut profile = mosstank_settings::defaults::create();
    {
        let monsters = profile
            .find_mut(mosstank_settings::monster_table::TABLE_NAME)
            .unwrap();
        #[allow(clippy::cast_possible_wrap)]
        {
            monsters.rows[0].cells[3] = VtankCell::int(PRIMARY as i32);
            monsters.rows[0].cells[19] = VtankCell::int(SECONDARY as i32);
        }
    }
    let rules = mosstank_settings::monster_table::try_read(&profile, None)
        .unwrap()
        .unwrap();
    assert_eq!(rules.len(), 1);
    let actions = rules[0].actions().clone();
    let mut surface = FakeAutomation {
        combat_snapshot: common::in_mode(CombatMode::Peace),
        equipment_items: vec![
            equipment(PRIMARY, "Primary", 1).build(),
            equipment(SECONDARY, "Secondary", 1).build(),
        ],
        ..FakeAutomation::default()
    };
    let combat = CombatSettings::default();
    let vitals = VitalSettings::default();
    let mut gate = CombatModeGate::new();
    let request = || Prepare {
        override_item_id: actions.weapon_object_id,
        auto_select: false,
        secondary_item_id: Some(actions.offhand_object_id),
        ..Prepare::mode(CombatMode::Melee)
    };

    let mut turn = GateTurn {
        automation: &mut surface,
        combat: &combat,
        vitals: &vitals,
    };
    assert!(!gate.try_prepare(&mut turn, request(), None));
    gate.advance_pass(&mut surface, 0.1);
    let mut turn = GateTurn {
        automation: &mut surface,
        combat: &combat,
        vitals: &vitals,
    };
    assert!(!gate.try_prepare(&mut turn, request(), None));

    assert_eq!(
        surface.call_log,
        ["Equip:8001AC87", "EquipSecondary:8001B291"]
    );
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: AutomaticPrimaryHonorsImportedHandUseFlagsIncludingSignedIds
#[test]
fn automatic_primary_honors_imported_hand_use_flags_including_signed_ids() {
    const SIGNED_SWORD: u32 = 0x8001_AC87;
    // No imported row (-1) defaults to both hands.
    for (imported_uses, expects_equip) in [(0, false), (1, true), (2, false), (3, true), (-1, true)]
    {
        let surface = FakeAutomation {
            combat_snapshot: peaceful(),
            equipment_items: vec![equipment(SIGNED_SWORD, "Signed Fire Sword", 0x0010).build()],
            ..FakeAutomation::default()
        };
        let mut settings = fire_row(MonsterRuleActions::default());
        settings.combat_item_object_ids.insert(SIGNED_SWORD);
        settings.combat_item_order_ids.push(SIGNED_SWORD);
        if imported_uses >= 0 {
            settings
                .item_use_specifiers
                .insert(SIGNED_SWORD, imported_uses);
        }
        let mut fight = Fight::new(surface, settings);

        fight.equip_one_step("Fixture");

        assert_eq!(
            has(&fight.surface.call_log, "Equip:8001AC87"),
            expects_equip,
            "{imported_uses}"
        );
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: DisabledHeldWeaponIsNotTheAutomaticPrimaryFallback
#[test]
fn disabled_held_weapon_is_not_the_automatic_primary_fallback() {
    const SIGNED_SWORD: u32 = 0x8001_B291;
    let surface = FakeAutomation {
        combat_snapshot: peaceful(),
        targets: vec![target(10, "Drudge", 5.0, 0.0)],
        character_skills: vec![skill(33, "Life Magic", Training::Trained, 300)],
        equipment_items: vec![
            equipment(SIGNED_SWORD, "Disabled Held Sword", 0x0010)
                .equipped(0x0010_0000)
                .build(),
        ],
        ..FakeAutomation::default()
    };
    let mut settings = only_rule(
        CombatSettings {
            maximum_range: 40.0,
            ..CombatSettings::default()
        },
        single_rule(MonsterActionFlags::ATTACK, MonsterDamageType::Auto),
    );
    settings.combat_item_object_ids.insert(SIGNED_SWORD);
    settings.item_use_specifiers.insert(SIGNED_SWORD, 0);
    let mut fight = Fight::new(surface, settings);

    fight.toggle();
    fight.tick(0.25);

    assert!(
        fight
            .surface
            .posted_system_messages
            .iter()
            .any(|message| message.contains("autoselecting drain")),
        "{:?}",
        fight.surface.posted_system_messages
    );
    assert!(!has(&fight.surface.call_log, "Equip:8001B291"));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: ExplicitEquipmentIdsBypassImportedHandUseFlags
#[test]
fn explicit_equipment_ids_bypass_imported_hand_use_flags() {
    const PRIMARY: u32 = 0x8000_DEB2;
    const SECONDARY: u32 = 0x8001_AC87;
    let surface = FakeAutomation {
        combat_snapshot: peaceful(),
        equipment_items: vec![
            equipment(PRIMARY, "Explicit Primary", 0x0010).build(),
            equipment(SECONDARY, "Explicit Secondary", 0x0010).build(),
        ],
        ..FakeAutomation::default()
    };
    let mut settings = fire_row(MonsterRuleActions {
        weapon_object_id: PRIMARY,
        offhand_object_id: SECONDARY,
        ..MonsterRuleActions::default()
    });
    settings.combat_item_object_ids.insert(PRIMARY);
    settings.item_use_specifiers.insert(PRIMARY, 0);
    settings.item_use_specifiers.insert(SECONDARY, 0);
    let mut fight = Fight::new(surface, settings);

    drive_equip_passes(&mut fight);

    assert!(has(&fight.surface.call_log, "Equip:8000DEB2"));
    assert!(has(&fight.surface.call_log, "EquipSecondary:8001AC87"));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: NamedOffhandSkipsPackItemThatCannotBeHeld
#[test]
fn named_offhand_skips_pack_item_that_cannot_be_held() {
    const PRIMARY: u32 = 700;
    const PACK_ITEM: u32 = 0x8001_B292;
    let mut surface = FakeAutomation {
        combat_snapshot: peaceful(),
        equipment_items: vec![equipment(PRIMARY, "Primary", 0x0010).build()],
        // A trophy sharing the shield's name: worn nowhere at all.
        item_entries: vec![inventory_item(PACK_ITEM, "Shield of Souls", 1, 0, false)],
        ..FakeAutomation::default()
    };
    surface.world_only_object_ids.insert(PACK_ITEM);
    let mut settings = fire_row(MonsterRuleActions {
        weapon_object_id: PRIMARY,
        offhand_name: "Shield of Souls".to_owned(),
        ..MonsterRuleActions::default()
    });
    settings.combat_item_object_ids.insert(PRIMARY);
    let mut fight = Fight::new(surface, settings);

    assert!(drive_equip_passes(&mut fight));
    assert!(!has(&fight.surface.call_log, "EquipSecondary:8001B292"));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: MissingEquipmentViewOffhandRetainsInventoryFallback
#[test]
fn missing_equipment_view_offhand_retains_inventory_fallback() {
    const PRIMARY: u32 = 700;
    const INVENTORY_ONLY_SECONDARY: u32 = 0x8001_B291;
    let mut surface = FakeAutomation {
        combat_snapshot: peaceful(),
        equipment_items: vec![equipment(PRIMARY, "Primary", 0x0010).build()],
        item_entries: vec![inventory_item(
            INVENTORY_ONLY_SECONDARY,
            "Inventory Offhand",
            1,
            0,
            false,
        )],
        ..FakeAutomation::default()
    };
    surface
        .world_only_object_ids
        .insert(INVENTORY_ONLY_SECONDARY);
    let mut settings = fire_row(MonsterRuleActions {
        weapon_object_id: PRIMARY,
        offhand_object_id: INVENTORY_ONLY_SECONDARY,
        ..MonsterRuleActions::default()
    });
    settings.combat_item_object_ids.insert(PRIMARY);
    let mut fight = Fight::new(surface, settings);

    drive_equip_passes(&mut fight);

    assert!(has(&fight.surface.call_log, "EquipSecondary:8001B291"));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: AutoWeaponExcludesPrimaryCasterTwoHandAndPrimaryOnlyRows
#[test]
fn auto_weapon_excludes_primary_caster_two_hand_and_primary_only_rows() {
    const PRIMARY: u32 = 100;
    const CASTER: u32 = 200;
    const TWO_HAND: u32 = 300;
    const PRIMARY_ONLY: u32 = 400;
    const LEFT_HAND: u32 = 500;
    let surface = FakeAutomation {
        combat_snapshot: peaceful(),
        equipment_items: vec![
            equipment(PRIMARY, "Primary", 0x0010).build(),
            equipment(CASTER, "Caster", 0).item_type(0x8000).build(),
            equipment(TWO_HAND, "Two hand", 0x0010)
                .valid(0x0210_0000)
                .build(),
            equipment(PRIMARY_ONLY, "Primary only", 0x0010).build(),
            equipment(LEFT_HAND, "Left hand", 0x0010).build(),
        ],
        ..FakeAutomation::default()
    };
    let mut settings = secondary_settings(PRIMARY, secondary_equip::AUTO_WEAPON);
    for id in [PRIMARY, CASTER, TWO_HAND, PRIMARY_ONLY, LEFT_HAND] {
        settings.combat_item_object_ids.insert(id);
        settings.combat_item_order_ids.push(id);
    }
    settings.item_use_specifiers.insert(PRIMARY_ONLY, 1);
    settings.item_use_specifiers.insert(LEFT_HAND, 2);
    let mut fight = Fight::new(surface, settings);

    drive_equip_passes(&mut fight);

    let log = &fight.surface.call_log;
    assert!(has(log, "EquipSecondary:000001F4"), "{log:?}");
    for absent in [
        "EquipSecondary:00000064",
        "EquipSecondary:000000C8",
        "EquipSecondary:0000012C",
        "EquipSecondary:00000190",
    ] {
        assert!(!has(log, absent), "{absent}: {log:?}");
    }
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: SecondaryEquipModesDispatchByTrainedSkills
#[test]
fn secondary_equip_modes_dispatch_by_trained_skills() {
    const PRIMARY: u32 = 100;
    const WEAPON: u32 = 200;
    const SHIELD: u32 = 300;
    for (mode, shield_trained, dual_wield_trained, expected_secondary) in [
        (secondary_equip::AUTO_SHIELD, false, false, 300),
        (secondary_equip::AUTO_WEAPON, false, false, 200),
        (secondary_equip::NONE, false, false, 0),
        (secondary_equip::AUTO, true, false, 300),
        (secondary_equip::AUTO, false, true, 200),
        (secondary_equip::AUTO, true, true, 300),
        (secondary_equip::AUTO, false, false, 300),
    ] {
        let surface = FakeAutomation {
            combat_snapshot: peaceful(),
            character_skills: secondary_skills(shield_trained, dual_wield_trained),
            equipment_items: vec![
                equipment(PRIMARY, "Primary", 0x0010).build(),
                equipment(WEAPON, "Secondary Weapon", 0x0010).build(),
                shield(SHIELD),
            ],
            ..FakeAutomation::default()
        };
        let mut settings = secondary_settings(PRIMARY, mode);
        settings.combat_item_object_ids.insert(WEAPON);
        settings.combat_item_object_ids.insert(SHIELD);
        settings.combat_item_order_ids.push(WEAPON);
        settings.combat_item_order_ids.push(SHIELD);
        settings.item_use_specifiers.insert(WEAPON, 2);
        let mut fight = Fight::new(surface, settings);

        drive_equip_passes(&mut fight);

        let secondary = secondary_calls(&fight.surface.call_log);
        let case = format!("{mode} {shield_trained} {dual_wield_trained}");
        if expected_secondary == 0 {
            assert!(secondary.is_empty(), "{case}: {secondary:?}");
        } else {
            let wanted = format!("EquipSecondary:{expected_secondary:08X}");
            assert!(
                secondary.iter().any(|call| **call == wanted),
                "{case}: {secondary:?}"
            );
        }
    }
}

const MAIN_HAND: u32 = 0x0010_0000;
const FIRE_MONSTER: &str = "Weak to fire";
const SLASH_MONSTER: &str = "Weak to slash";
const COLD_MONSTER: &str = "Weak to cold";

/// One-handed weapons (id, name, damage bits), listed in this order, and one
/// rule for every monster: weapon and element automatic.
fn dual_wield_fight(weapons: &[(u32, &'static str, i32)], secondary: i32) -> Fight {
    let text = mosstank_formats::fixtures::read_vtank("gameinfodb-excerpt.ugd");
    let mut document = VtankDatabase::parse(&text).unwrap();
    let weak = document.find_mut("MonsterDamageOverrides").unwrap();
    for (monster, element) in [
        (FIRE_MONSTER, "6"),
        (SLASH_MONSTER, "2"),
        (COLD_MONSTER, "5"),
    ] {
        weak.rows.push(VtankRow {
            cells: vec![VtankCell::string(monster), VtankCell::string(element)],
        });
    }
    let mut settings = only_rule(
        CombatSettings {
            maximum_range: 40.0,
            ..CombatSettings::default()
        },
        rule_with(
            "DEFAULT",
            MonsterRuleActions {
                flags: MonsterActionFlags::ATTACK,
                damage_type: MonsterDamageType::Auto,
                secondary_equip_raw: secondary,
                ..MonsterRuleActions::default()
            },
        ),
    );
    for &(id, name, _) in weapons {
        settings.combat_item_object_ids.insert(id);
        settings.combat_item_order_ids.push(id);
        settings.combat_item_order.push(name.to_owned());
    }
    let surface = FakeAutomation {
        combat_snapshot: peaceful(),
        character_skills: secondary_skills(false, true),
        equipment_items: weapons
            .iter()
            .map(|&(id, name, damage)| equipment(id, name, damage).build())
            .collect(),
        ..FakeAutomation::default()
    };
    let database = VtankGameInfoDatabase::parse(&document.render()).unwrap();
    let mut fight = Fight::with_game_info(surface, settings, database);
    fight.toggle();
    fight
}

/// Fights this monster alone until the attack begins; what the main hand and
/// the off hand then hold.
fn hands_against(fight: &mut Fight, id: u32, monster: &str) -> (u32, u32) {
    fight.surface.targets = vec![target(id, monster, 5.0, 0.0)];
    for _ in 0..40 {
        fight.tick(0.25);
        fight
            .controller
            .gate()
            .borrow_mut()
            .advance_pass(&mut fight.surface, 0.25);
        if fight.surface.last_begin_target == id {
            break;
        }
    }
    assert_eq!(fight.surface.last_begin_target, id, "{}", fight.status());
    let held = |slot: u32| {
        (fight.surface.equipment_items.iter())
            .find(|item| item.equipped_location == slot)
            .map_or(0, |item| item.object_id)
    };
    (held(MAIN_HAND), held(OFF_HAND_SLOT))
}

/// A fire monster, then one weak to slash: both hands change.
#[test]
fn both_hands_follow_the_element_from_one_fight_to_the_next() {
    for secondary in [secondary_equip::AUTO, secondary_equip::AUTO_WEAPON] {
        let mut fight = dual_wield_fight(
            &[
                (1, "Fire Dagger", 0x10),
                (2, "Fire Sword", 0x10),
                (3, "Slash Dagger", 0x01),
                (4, "Slash Sword", 0x01),
            ],
            secondary,
        );
        assert_eq!(hands_against(&mut fight, 11, FIRE_MONSTER), (2, 1));
        assert_eq!(hands_against(&mut fight, 12, SLASH_MONSTER), (4, 3));
        assert_eq!(hands_against(&mut fight, 13, FIRE_MONSTER), (2, 1));
    }
}

/// Without a second weapon of the element that the off hand may use, it keeps
/// the one it holds while that one fits, and takes the first that does when it
/// has none.
#[test]
fn the_off_hand_keeps_its_weapon_when_none_has_the_element() {
    let start = || {
        let mut fight = dual_wield_fight(
            &[
                (1, "Fire Dagger", 0x10),
                (2, "Cold Dagger", 0x08),
                (3, "Slash Dagger", 0x01),
                (4, "Slash Sword", 0x01),
                (5, "Cold Sword", 0x08),
            ],
            secondary_equip::AUTO_WEAPON,
        );
        // The main hand alone may use it.
        fight.settings.item_use_specifiers.insert(3, 1);
        fight
    };
    let mut fight = start();
    assert_eq!(hands_against(&mut fight, 14, SLASH_MONSTER), (4, 1));

    let mut fight = start();
    assert_eq!(hands_against(&mut fight, 14, COLD_MONSTER), (5, 2));
    fight.surface.call_log.clear();
    assert_eq!(hands_against(&mut fight, 15, SLASH_MONSTER), (4, 2));
    let asked = secondary_calls(&fight.surface.call_log);
    assert!(asked.is_empty(), "{asked:?}");

    // The player takes it from the off hand between two fights.
    let mut fight = start();
    assert_eq!(hands_against(&mut fight, 14, COLD_MONSTER), (5, 2));
    fight.settings.item_use_specifiers.insert(2, 1);
    assert_eq!(hands_against(&mut fight, 15, SLASH_MONSTER), (4, 1));
}

/// The weapon in the off hand is the one the main hand needs next: the off
/// hand takes another.
#[test]
fn the_off_hand_gives_its_weapon_up_to_the_main_hand() {
    let mut fight = dual_wield_fight(
        &[
            (1, "Fire Dagger", 0x10),
            (2, "Slash Dagger", 0x01),
            (3, "Cold Dagger", 0x08),
        ],
        secondary_equip::AUTO_WEAPON,
    );
    assert_eq!(hands_against(&mut fight, 14, FIRE_MONSTER), (1, 2));
    assert_eq!(hands_against(&mut fight, 15, SLASH_MONSTER), (2, 1));
    assert_eq!(hands_against(&mut fight, 16, COLD_MONSTER), (3, 1));
}

/// An element the rule names is the off hand's too, whatever the weapon the
/// rule puts in the main hand strikes with.
#[test]
fn the_off_hand_follows_the_element_the_rule_names() {
    let mut fight = dual_wield_fight(
        &[
            (1, "Fire Dagger", 0x10),
            (2, "Cold Dagger", 0x08),
            (3, "Fire Sword", 0x10),
        ],
        secondary_equip::AUTO_WEAPON,
    );
    fight.settings.rules = vec![rule_with(
        "DEFAULT",
        MonsterRuleActions {
            flags: MonsterActionFlags::ATTACK,
            damage_type: MonsterDamageType::Cold,
            weapon_object_id: 3,
            secondary_equip_raw: secondary_equip::AUTO_WEAPON,
            ..MonsterRuleActions::default()
        },
    )];
    assert_eq!(hands_against(&mut fight, 16, FIRE_MONSTER), (3, 2));
}

/// A rule may still hold a summoning essence in its off hand, from when the
/// menus offered them. No hand holds one: the fight goes on without it.
#[test]
fn an_essence_in_a_rules_off_hand_does_not_stop_the_fight() {
    const ESSENCE: u32 = 0x8001_B293;
    let mut fight = dual_wield_fight(&[(1, "Fire Sword", 0x10)], secondary_equip::AUTO);
    let essence = ac_plugin_abi::items::InventoryItem {
        pet_class: 1,
        ..inventory_item(ESSENCE, "Acid K'nath Essence (180)", 0x80, 0, false)
    };
    fight.settings.rules = vec![rule_with(
        "DEFAULT",
        MonsterRuleActions {
            flags: MonsterActionFlags::ATTACK,
            damage_type: MonsterDamageType::Auto,
            offhand_object_id: ESSENCE,
            offhand_name: essence.name.clone(),
            ..MonsterRuleActions::default()
        },
    )];
    fight.surface.world_only_object_ids.insert(ESSENCE);
    fight.surface.item_entries.push(essence);
    assert_eq!(hands_against(&mut fight, 17, FIRE_MONSTER), (1, 0));
    let asked = secondary_calls(&fight.surface.call_log);
    assert!(asked.is_empty(), "{asked:?}");
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: LoadingAProfileWithoutHandRulesReleasesTheEarlierRestriction
#[test]
fn loading_a_profile_without_hand_rules_releases_the_earlier_restriction() {
    const SWORD: u32 = 0x8001_AC87;
    let surface = || FakeAutomation {
        combat_snapshot: peaceful(),
        equipment_items: vec![equipment(SWORD, "Signed Fire Sword", 0x0010).build()],
        ..FakeAutomation::default()
    };
    let mut restricted = mosstank_settings::defaults::create();
    #[allow(clippy::cast_possible_wrap)]
    restricted
        .find_mut("ItemUseSpecifiers")
        .unwrap()
        .rows
        .push(VtankRow {
            cells: vec![VtankCell::int(SWORD as i32), VtankCell::int(0)],
        });
    let mut unrestricted = mosstank_settings::defaults::create();
    unrestricted
        .tables
        .retain(|(name, _)| name != "ItemUseSpecifiers");

    let mut all = AllSettings::default();
    let arm = |all: &mut AllSettings| {
        let settings = &mut all.combat;
        settings.combat_item_object_ids.insert(SWORD);
        settings.combat_item_order_ids.push(SWORD);
        settings.rules.clear();
        settings.rules.push(single_rule(
            MonsterActionFlags::ATTACK,
            MonsterDamageType::Fire,
        ));
    };
    mosstank_settings::profile::load(&restricted.render(), &mut all, None).unwrap();
    arm(&mut all);

    let mut restricted_fight = Fight::new(surface(), all.combat.clone());
    drive_equip_passes(&mut restricted_fight);
    assert!(!has(&restricted_fight.surface.call_log, "Equip:8001AC87"));

    mosstank_settings::profile::load(&unrestricted.render(), &mut all, None).unwrap();
    arm(&mut all);
    // The C# shares one fake between the two fights; the log carries on.
    let mut released = Fight::new(restricted_fight.surface, all.combat.clone());
    drive_equip_passes(&mut released);

    assert!(has(&released.surface.call_log, "Equip:8001AC87"));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: ShieldSelectionIgnoresWeaponHandRestrictions
#[test]
fn shield_selection_ignores_weapon_hand_restrictions() {
    const PRIMARY: u32 = 100;
    const SHIELD: u32 = 300;
    let surface = FakeAutomation {
        combat_snapshot: peaceful(),
        equipment_items: vec![
            equipment(PRIMARY, "Primary", 0x0010).build(),
            shield(SHIELD),
        ],
        ..FakeAutomation::default()
    };
    let mut settings = secondary_settings(PRIMARY, secondary_equip::AUTO);
    settings.combat_item_object_ids.insert(SHIELD);
    settings.combat_item_order_ids.push(SHIELD);
    // Right hand only: meaningless for a shield, and it must be ignored.
    settings.item_use_specifiers.insert(SHIELD, 1);
    let mut fight = Fight::new(surface, settings);

    drive_equip_passes(&mut fight);

    assert!(has(&fight.surface.call_log, "EquipSecondary:0000012C"));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: CasterSelectionIgnoresWeaponHandRestrictions
#[test]
fn caster_selection_ignores_weapon_hand_restrictions() {
    const WAND: u32 = 990;
    let surface = FakeAutomation {
        combat_snapshot: peaceful(),
        equipment_items: vec![equipment(WAND, "Fixture Wand", 0).item_type(0x8000).build()],
        ..FakeAutomation::default()
    };
    let mut settings = fire_row(MonsterRuleActions {
        weapon_to_use_raw: 0,
        ..MonsterRuleActions::default()
    });
    settings.combat_item_object_ids.insert(WAND);
    settings.combat_item_order_ids.push(WAND);
    settings.item_use_specifiers.insert(WAND, 2);
    let mut fight = Fight::new(surface, settings);

    drive_equip_passes(&mut fight);

    assert!(has(&fight.surface.call_log, "Equip:000003DE"));
    assert!(
        !fight
            .surface
            .posted_system_messages
            .iter()
            .any(|message| message.contains("add at least one wand"))
    );
}

/// Issue #49: a rule named after a monster whose name has a hyphen
/// (`Mu-miyah Lord`) matched nothing, so the default row's "no weapon"
/// kept the wand in hand instead of the rule's staff.
#[test]
fn a_hyphenated_monster_name_rule_equips_its_weapon_over_the_wielded_wand() {
    const OTHER_WAND: u32 = 0x8000_0B0B;
    const FIRE_STAFF: u32 = 0x8000_0F1E;
    let surface = FakeAutomation {
        combat_snapshot: peaceful(),
        equipment_items: vec![
            equipment(OTHER_WAND, "Other Wand", 0)
                .item_type(0x8000)
                .equipped(0x0100_0000)
                .build(),
            equipment(FIRE_STAFF, "Fire Staff", 0x0010)
                .item_type(0x8000)
                .build(),
        ],
        ..FakeAutomation::default()
    };
    let attack = MonsterRuleActions {
        flags: MonsterActionFlags::ATTACK,
        damage_type: MonsterDamageType::Fire,
        ..MonsterRuleActions::default()
    };
    let mut settings = CombatSettings {
        rules: vec![
            rule_with(
                "Mu-miyah Lord",
                MonsterRuleActions {
                    weapon_to_use_raw: FIRE_STAFF.cast_signed(),
                    weapon_object_id: FIRE_STAFF,
                    ..attack.clone()
                },
            ),
            rule_with(
                "DEFAULT",
                MonsterRuleActions {
                    weapon_to_use_raw: 0,
                    ..attack
                },
            ),
        ],
        ..CombatSettings::default()
    };
    for id in [OTHER_WAND, FIRE_STAFF] {
        settings.combat_item_object_ids.insert(id);
        settings.combat_item_order_ids.push(id);
    }
    let mut fight = Fight::new(surface, settings);

    fight.equip_one_step("Mu-miyah Lord");

    assert!(
        has(&fight.surface.call_log, "Equip:80000F1E"),
        "{:?}",
        fight.surface.call_log
    );
}

// ---- Peace when idle ----

/// The rule's view of the client: the scheduler's fake host and the
/// profile's switch.
struct Idle {
    host: FakeHost,
    idle_peace_mode: bool,
    requests: usize,
}

impl Idle {
    fn new(mode: CombatMode, idle_peace_mode: bool) -> Self {
        let mut host = FakeHost::default();
        host.combat_mode = mode;
        Self {
            host,
            idle_peace_mode,
            requests: 0,
        }
    }

    /// The C# fake's mode-change count, read off the host's last request.
    fn count_requests(&mut self) -> usize {
        if self.host.requested_mode.take().is_some() {
            self.requests += 1;
        }
        self.requests
    }
}

impl MacroContext for Idle {}

impl MacroFamily for Idle {
    type Cx<'a> = Idle;
}

impl IdlePeaceContext for Idle {
    fn meta_host(&mut self) -> &mut dyn MetaHost {
        &mut self.host
    }

    fn idle_peace_mode(&mut self) -> bool {
        self.idle_peace_mode
    }
}

/// `IdleTurn`.
fn idle_turn(can_act: bool) -> MacroPassContext {
    MacroPassContext::new(0.3, can_act)
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: IdlePeaceRequestsOnEveryPassItWins
#[test]
fn idle_peace_requests_on_every_pass_it_wins() {
    // The host ignores the mode change, so the rule stays valid.
    let mut cx = Idle::new(CombatMode::Melee, true);
    let mut rule = IdlePeaceRule::default();

    assert!(MacroRule::<Idle>::valid_now(
        &mut rule,
        &mut cx,
        idle_turn(true)
    ));
    MacroRule::<Idle>::set_running(&mut rule, &mut cx, true);
    assert_eq!(cx.count_requests(), 1);
    assert!(
        rule.status
            .as_deref()
            .unwrap()
            .to_lowercase()
            .contains("peace")
    );

    assert!(MacroRule::<Idle>::valid_now(
        &mut rule,
        &mut cx,
        idle_turn(true)
    ));
    MacroRule::<Idle>::set_running(&mut rule, &mut cx, true);
    assert_eq!(cx.count_requests(), 2);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: IdlePeaceIsLastInTheListAndIsInertWhenAskedWithCanActFalse
#[test]
fn idle_peace_is_last_in_the_list_and_is_inert_when_asked_with_can_act_false() {
    let mut cx = Idle::new(CombatMode::Melee, true);
    let mut rule = IdlePeaceRule::default();

    let last = MACRO_RULE_TABLE.len() - 1;
    assert_eq!(
        MACRO_RULE_TABLE[last].slot(),
        Some(MacroRuleSlot::IdlePeace)
    );
    assert!(
        !MACRO_RULE_TABLE[..last]
            .iter()
            .any(|entry| entry.slot() == Some(MacroRuleSlot::IdlePeace))
    );

    assert!(!MacroRule::<Idle>::valid_now(
        &mut rule,
        &mut cx,
        idle_turn(false)
    ));

    MacroRule::<Idle>::set_running(&mut rule, &mut cx, false);
    assert_eq!(cx.count_requests(), 0);
    assert!(rule.status.is_none());
    assert_eq!(cx.host.combat_mode, CombatMode::Melee);
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: IdlePeaceModeOffNeverRequests
#[test]
fn idle_peace_mode_off_never_requests() {
    let mut cx = Idle::new(CombatMode::Melee, false);
    let mut rule = IdlePeaceRule::default();

    assert!(!MacroRule::<Idle>::valid_now(
        &mut rule,
        &mut cx,
        idle_turn(true)
    ));
    assert_eq!(cx.count_requests(), 0);
    assert!(rule.status.is_none());
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: IdlePeaceIsInvalidWhenAlreadyInPeace
#[test]
fn idle_peace_is_invalid_when_already_in_peace() {
    let mut cx = Idle::new(CombatMode::Peace, true);
    let mut rule = IdlePeaceRule::default();

    assert!(!MacroRule::<Idle>::valid_now(
        &mut rule,
        &mut cx,
        idle_turn(true)
    ));
}

// Source: tests/AcDream.Plugins.MossTank.Tests/CombatControllerTests.cs :: IdlePeaceStillFiresWhenCombatPolicyIsDisabled
#[test]
fn idle_peace_still_fires_when_combat_policy_is_disabled() {
    let settings = CombatSettings {
        idle_peace_mode: true,
        enabled: false,
        ..CombatSettings::default()
    };
    let surface = FakeAutomation {
        combat_snapshot: physical(),
        ..FakeAutomation::default()
    };
    let mut fight = Fight::new(surface, settings.clone());

    fight.toggle();
    fight.tick(0.25);
    assert!(!fight.has_target());
    assert!(fight.status().to_lowercase().contains("disabled"));

    // The rule reads the same client (here the scheduler's fake, in melee)
    // and the same profile.
    let mut cx = Idle::new(fight.surface.combat_snapshot.mode, settings.idle_peace_mode);
    let mut rule = IdlePeaceRule::default();
    assert!(MacroRule::<Idle>::valid_now(
        &mut rule,
        &mut cx,
        idle_turn(true)
    ));
    MacroRule::<Idle>::set_running(&mut rule, &mut cx, true);

    assert_eq!(cx.host.requested_mode, Some(CombatMode::Peace));
    assert_eq!(cx.count_requests(), 1);
}
