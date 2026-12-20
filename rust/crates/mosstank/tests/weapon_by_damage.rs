//! `WeaponByDamage`, from the shell: the option, the Items page's switch
//! and what the fight hears of the client's appraisals. New behaviour
//! (owner, 2026-12-20), not a port.

mod common;

use ac_plugin_abi::Event;
use ac_plugin_abi::items::EquipmentObservation;
use ac_plugin_abi::world::{
    ItemProperties, ObjectChange, ObjectChangeKind, ObjectClass, WeaponProfile, WorldObject,
};
use common::World;
use common::automation::{FakeAutomation, equipment_item};
use mosstank::MossTank;

fn fresh(name: &str) -> (World, MossTank) {
    let mut world = World::with_character(name);
    let plugin = world.enable();
    world.clear_chat();
    (world, plugin)
}

fn said(world: &World, text: &str) -> bool {
    world.chat().iter().any(|line| line.contains(text))
}

#[test]
fn the_switch_is_an_option_on_by_default() {
    let (mut world, mut plugin) = fresh("Chooser");

    world.vt(&mut plugin, "opt list");
    assert!(said(&world, "WeaponByDamage"));
    world.vt(&mut plugin, "opt get WeaponByDamage");
    assert!(said(&world, "Option WeaponByDamage = True"));
    world.vt(&mut plugin, "opt set weaponbydamage false");
    world.vt(&mut plugin, "opt get WeaponByDamage");
    assert!(said(&world, "Option WeaponByDamage = False"));
}

#[test]
fn the_items_page_switch_is_the_option_and_survives_a_reload() {
    let (mut world, mut plugin) = fresh("Chooser");
    assert!(world.ui_bool(&mut plugin, "WeaponByDamageEnabled"));

    world.act(&mut plugin, "ToggleWeaponByDamage");
    assert!(!world.ui_bool(&mut plugin, "WeaponByDamageEnabled"));
    world.vt(&mut plugin, "opt get WeaponByDamage");
    assert!(said(&world, "Option WeaponByDamage = False"));

    world.disable(&mut plugin);
    let mut restarted = world.enable();
    assert!(!world.ui_bool(&mut restarted, "WeaponByDamageEnabled"));
    world.act(&mut restarted, "ToggleWeaponByDamage");
    assert!(world.ui_bool(&mut restarted, "WeaponByDamageEnabled"));
}

const STRONG: u32 = 0x5000_0001;
const WEAK: u32 = 0x5000_0002;
const BLOOD_DRINKER_VI: u32 = 1616;

/// The character owns two fire swords, both on the Items page, the weaker
/// one last; the DEFAULT rule wants fire.
fn swordsman() -> (World, MossTank) {
    let mut automation = FakeAutomation::combat_capable();
    for (id, name) in [(STRONG, "A Strong Sword"), (WEAK, "B Weak Sword")] {
        automation.item_entries.push(common::item(id, name, 1));
        automation
            .equipment
            .push(ac_plugin_abi::items::EquipmentItem {
                damage_type: 0x0010,
                // What the client's list has for an appraised weapon.
                weapon_skill: 0,
                ..equipment_item(id, name, 1)
            });
    }
    let mut world = World::with_automation(automation);
    let mut plugin = world.enable();
    world.ticks(&mut plugin, 5);
    for id in [STRONG, WEAK] {
        world.select_object(id);
        world.act(&mut plugin, "AddSelectedItem");
    }
    for _ in 0..20 {
        if world.ui_list(&mut plugin, "MonsterDamageColumn")[0] == "Fire" {
            return (world, plugin);
        }
        world.act_int(&mut plugin, "CycleMonsterDamageAt", 0);
    }
    panic!("no Fire in the damage column");
}

/// The client hears the answer to an appraisal of a sword: `damage`, and
/// these spells on it.
fn appraised(
    world: &mut World,
    plugin: &mut MossTank,
    id: u32,
    damage: i32,
    spells: &[u32],
    wielded: bool,
) {
    world.automation().properties.insert(
        id,
        ItemProperties {
            weapon: Some(WeaponProfile {
                weapon_skill: 44,
                damage,
                ..WeaponProfile::default()
            }),
            ..ItemProperties::default()
        },
    );
    let change = ObjectChange {
        object_id: id,
        kind: ObjectChangeKind::IdentReceived,
        revision: 1,
        changed_fields: ObjectChangeKind::IdentReceived.fields(),
        current: Some(WorldObject {
            object_id: id,
            object_class: ObjectClass::MeleeWeapon,
            is_owned: true,
            wielder_id: u32::from(wielded),
            spell_ids: spells.to_vec(),
            last_id_time: 1,
            ..WorldObject::default()
        }),
    };
    world.send(plugin, Event::ObjectChanged(change));
}

fn placed(world: &mut World, plugin: &mut MossTank, id: u32, on: bool) {
    let observation = EquipmentObservation {
        object_id: id,
        equipped_location: if on { 0x0010_0000 } else { 0 },
        is_removal: !on,
        is_initial_placement: false,
    };
    world.send(plugin, Event::EquipmentPlacement(observation));
}

/// The sword the macro readies for a monster.
fn readied(world: &mut World, plugin: &mut MossTank) -> u32 {
    for _ in 0..6 {
        world.vt(plugin, "equipitemsfor Drudge");
        world.ticks(plugin, 10);
    }
    world
        .automation()
        .equipment
        .iter()
        .find(|item| item.equipped_location != 0)
        .map_or(0, |item| item.object_id)
}

#[test]
fn the_fight_hears_the_appraisals_the_client_tells_of() {
    let (mut world, mut plugin) = swordsman();
    appraised(&mut world, &mut plugin, STRONG, 60, &[], false);
    appraised(&mut world, &mut plugin, WEAK, 50, &[], false);
    assert_eq!(readied(&mut world, &mut plugin), STRONG);

    world.act(&mut plugin, "ToggleWeaponByDamage");
    assert_eq!(readied(&mut world, &mut plugin), WEAK);
}

/// The weaker sword was appraised in hand and came off in the same breath:
/// the client already shows it in the pack when the plugin hears of either.
#[test]
fn the_fight_hears_what_was_in_hand_when_the_appraisal_came() {
    let (mut world, mut plugin) = swordsman();
    world
        .automation()
        .active_enchantments
        .push(common::automation::active(BLOOD_DRINKER_VI, 154, 6, 600.0));
    appraised(&mut world, &mut plugin, STRONG, 60, &[], false);
    appraised(&mut world, &mut plugin, WEAK, 30, &[], false);
    placed(&mut world, &mut plugin, WEAK, true);
    // Were this one from the pack, 70 would beat the 60.
    appraised(&mut world, &mut plugin, WEAK, 70, &[], false);
    placed(&mut world, &mut plugin, WEAK, false);
    assert_eq!(readied(&mut world, &mut plugin), STRONG);
}

#[test]
fn logging_off_forgets_the_appraisals() {
    let (mut world, mut plugin) = swordsman();
    appraised(&mut world, &mut plugin, STRONG, 60, &[], false);
    appraised(&mut world, &mut plugin, WEAK, 50, &[], false);
    world.send(&mut plugin, Event::Logoff);
    assert_eq!(readied(&mut world, &mut plugin), WEAK);
}
