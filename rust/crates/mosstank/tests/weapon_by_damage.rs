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

// ---- Asking again for a weapon whose strength is not known. ----

/// Blood Thirst: an own damage spell the effect tables lack.
const UNREADABLE: u32 = 2486;

/// The swordsman's client takes appraisal requests from here on. The mana
/// refill, which appraises worn gear for its own ends, is off.
fn appraising() -> (World, MossTank) {
    let (mut world, mut plugin) = swordsman();
    world.vt(&mut plugin, "opt set RefillWornMana false");
    world.automation().appraises = true;
    (world, plugin)
}

/// Both swords known, the strong one stronger, and nothing asked for.
fn both_known() -> (World, MossTank) {
    let (mut world, mut plugin) = appraising();
    appraised(&mut world, &mut plugin, STRONG, 60, &[], false);
    appraised(&mut world, &mut plugin, WEAK, 50, &[], false);
    wait(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), []);
    (world, plugin)
}

/// Half a minute passes: several times what any request waits.
fn wait(world: &mut World, plugin: &mut MossTank) {
    for _ in 0..100 {
        world.with_tank(plugin, |tank, client| tank.on_tick(client, 0.3));
    }
}

/// Time for one request to go out, and no more.
fn wait_a_moment(world: &mut World, plugin: &mut MossTank) {
    for _ in 0..9 {
        world.with_tank(plugin, |tank, client| tank.on_tick(client, 0.3));
    }
}

/// The appraisals asked for since the last look.
fn asked(world: &mut World) -> Vec<u32> {
    std::mem::take(&mut world.automation().identified)
}

/// The server sends the sword again, as it does when it is tinkered or
/// imbued: the client tells of one gone and one come, and keeps the time of
/// the last appraisal.
fn recreated(world: &mut World, plugin: &mut MossTank, id: u32) {
    for kind in [ObjectChangeKind::Released, ObjectChangeKind::Created] {
        let current = (kind == ObjectChangeKind::Created).then(|| WorldObject {
            object_id: id,
            object_class: ObjectClass::MeleeWeapon,
            is_owned: true,
            last_id_time: 1,
            ..WorldObject::default()
        });
        let change = ObjectChange {
            object_id: id,
            kind,
            revision: 1,
            changed_fields: kind.fields(),
            current,
        };
        world.send(plugin, Event::ObjectChanged(change));
    }
}

/// The client shows the sword in hand, or in the pack, before any event.
fn shown_in_hand(world: &mut World, id: u32, on: bool) {
    let location = if on { 0x0010_0000 } else { 0 };
    let automation = world.automation();
    for item in &mut automation.item_entries {
        if item.object_id == id {
            item.equipped_location = location;
            item.wielder_id = u32::from(on);
        }
    }
    for item in &mut automation.equipment {
        if item.object_id == id {
            item.equipped_location = location;
            item.wielder_id = u32::from(on);
        }
    }
}

fn hold(world: &mut World, plugin: &mut MossTank, id: u32, on: bool) {
    shown_in_hand(world, id, on);
    placed(world, plugin, id, on);
    if on {
        mana_list_asks(world, plugin, id);
    }
}

/// The Mag tab's mana list appraises what goes on, once. A request for the
/// strength would come again every ten seconds, so it would still show.
fn mana_list_asks(world: &mut World, plugin: &mut MossTank, id: u32) {
    wait_a_moment(world, plugin);
    assert_eq!(asked(world), [id]);
}

#[test]
fn a_tinkered_sword_is_appraised_again_and_gets_its_strength_back() {
    let (mut world, mut plugin) = both_known();
    recreated(&mut world, &mut plugin, WEAK);
    wait_a_moment(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), [WEAK]);
    // Better than the strong one now.
    appraised(&mut world, &mut plugin, WEAK, 70, &[], false);
    wait(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), []);
    // It is the last listed, which the ladder takes anyway; so the other
    // is tinkered past it too.
    assert_eq!(readied(&mut world, &mut plugin), WEAK);
    recreated(&mut world, &mut plugin, STRONG);
    wait_a_moment(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), [STRONG]);
    appraised(&mut world, &mut plugin, STRONG, 80, &[], false);
    assert_eq!(readied(&mut world, &mut plugin), STRONG);
}

#[test]
fn an_answer_that_stays_unreadable_is_not_asked_for_again() {
    let (mut world, mut plugin) = both_known();
    recreated(&mut world, &mut plugin, STRONG);
    wait_a_moment(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), [STRONG]);
    appraised(&mut world, &mut plugin, STRONG, 60, &[UNREADABLE], false);
    wait(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), []);
    // The next occasion is worth one more.
    hold(&mut world, &mut plugin, STRONG, true);
    wait(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), []);
    hold(&mut world, &mut plugin, STRONG, false);
    wait_a_moment(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), [STRONG]);
    appraised(&mut world, &mut plugin, STRONG, 60, &[UNREADABLE], false);
    wait(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), []);
}

/// The server's refusal is an answer too.
#[test]
fn a_refused_appraisal_is_not_asked_for_again() {
    let (mut world, mut plugin) = both_known();
    recreated(&mut world, &mut plugin, STRONG);
    wait_a_moment(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), [STRONG]);
    world.automation().unappraisable.insert(STRONG);
    wait(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), []);
}

/// Logged in with the sword in hand under an aura: the number from the hand
/// does until the sword can be appraised in the pack, which is asked once.
#[test]
fn a_sword_read_only_in_hand_is_appraised_when_it_comes_off() {
    let (mut world, mut plugin) = appraising();
    world
        .automation()
        .active_enchantments
        .push(common::automation::active(BLOOD_DRINKER_VI, 154, 6, 600.0));
    appraised(&mut world, &mut plugin, WEAK, 50, &[], false);
    hold(&mut world, &mut plugin, STRONG, true);
    appraised(&mut world, &mut plugin, STRONG, 80, &[], true);
    wait(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), []);
    hold(&mut world, &mut plugin, STRONG, false);
    wait_a_moment(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), [STRONG]);
    appraised(&mut world, &mut plugin, STRONG, 60, &[], false);
    assert_eq!(readied(&mut world, &mut plugin), STRONG);
    // Known from the pack, it is not asked about again.
    shown_in_hand(&mut world, STRONG, true);
    placed(&mut world, &mut plugin, STRONG, true);
    hold(&mut world, &mut plugin, STRONG, false);
    wait(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), []);
}

/// The plugin was enabled after the client had appraised the swords.
#[test]
fn swords_appraised_before_the_plugin_started_are_appraised_once_one_at_a_time() {
    let (mut world, mut plugin) = appraising();
    wait_a_moment(&mut world, &mut plugin);
    let first = asked(&mut world);
    assert_eq!(first.len(), 1, "{first:?}");
    appraised(&mut world, &mut plugin, first[0], 60, &[], false);
    wait_a_moment(&mut world, &mut plugin);
    let second = asked(&mut world);
    assert_eq!(second.len(), 1, "{second:?}");
    assert_ne!(second, first);
    appraised(&mut world, &mut plugin, second[0], 50, &[], false);
    wait(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), []);
    assert_eq!(readied(&mut world, &mut plugin), first[0]);
}

#[test]
fn nothing_is_asked_for_while_the_switch_is_off() {
    let (mut world, mut plugin) = swordsman();
    world.act(&mut plugin, "ToggleWeaponByDamage");
    world.automation().appraises = true;
    wait(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), []);
    world.act(&mut plugin, "ToggleWeaponByDamage");
    wait_a_moment(&mut world, &mut plugin);
    assert_eq!(asked(&mut world).len(), 1);
}

/// The pack's appraisal and the wield reach the plugin together: the client
/// already shows the sword in hand, so the answer is read as one from there
/// and loses an aura it never had. It comes right by itself when the sword
/// comes off.
#[test]
fn an_appraisal_that_arrives_with_the_wield_comes_right_when_the_sword_comes_off() {
    let (mut world, mut plugin) = appraising();
    world
        .automation()
        .active_enchantments
        .push(common::automation::active(BLOOD_DRINKER_VI, 154, 6, 600.0));
    appraised(&mut world, &mut plugin, WEAK, 50, &[], false);
    shown_in_hand(&mut world, STRONG, true);
    appraised(&mut world, &mut plugin, STRONG, 60, &[], true);
    placed(&mut world, &mut plugin, STRONG, true);
    mana_list_asks(&mut world, &mut plugin, STRONG);
    wait(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), []);
    // 60 less the 20 of the aura: for now the weak one's 50 is more.
    assert_eq!(readied(&mut world, &mut plugin), WEAK);

    hold(&mut world, &mut plugin, STRONG, false);
    wait_a_moment(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), [STRONG]);
    appraised(&mut world, &mut plugin, STRONG, 60, &[], false);
    assert_eq!(readied(&mut world, &mut plugin), STRONG);

    // One known before it loses nothing to such an answer.
    shown_in_hand(&mut world, STRONG, true);
    appraised(&mut world, &mut plugin, STRONG, 60, &[], true);
    placed(&mut world, &mut plugin, STRONG, true);
    hold(&mut world, &mut plugin, STRONG, false);
    wait(&mut world, &mut plugin);
    assert_eq!(asked(&mut world), []);
}
