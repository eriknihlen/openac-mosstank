//! What the Items page says of the weapons: their element, strength and
//! special qualities, and the elements none of them covers. New behaviour
//! (owner, 2026-12-20), not a port.

mod common;

use ac_plugin_abi::Event;
use ac_plugin_abi::items::{EquipmentItem, InventoryItem};
use ac_plugin_abi::world::{
    ItemProperties, ObjectChange, ObjectChangeKind, ObjectClass, WeaponProfile, WorldObject,
};
use common::World;
use common::automation::{FakeAutomation, equipment_item, skill};
use mosstank::MossTank;
use mosstank_formats::gameinfo::FILE_NAME;

const SWORD: u32 = 0x5000_0001;
const CLUB: u32 = 0x5000_0002;
const BOW: u32 = 0x5000_0003;
const WAND: u32 = 0x5000_0004;
const SHIELD: u32 = 0x5000_0005;
const PET: u32 = 0x5000_0006;
const ARROWS: u32 = 0x5000_0007;
const FOUND: u32 = 0x5000_0008;

/// One kind of arrow: fire, for a bow.
const DATABASE: &str = "2\nDBVersion\n1\nVersionInt\nn\n1\ni\n9\n\
     AmmunitionOptions\n8\nAmmoName\nLauncherType\nWieldReq\nElement\nQuality\n\
     Special\nWieldReq2Skill\nWieldReq2Value\nn\nn\nn\nn\nn\nn\nn\nn\n1\n\
     s\nFire Arrow\ni\n5\ni\n0\ni\n6\ni\n20\ni\n0\ni\n0\ni\n0\n";

/// Puts an item in the character's pack; what the client knows of it as a
/// weapon comes with `gear`.
fn carry(automation: &mut FakeAutomation, item: InventoryItem, gear: EquipmentItem) {
    automation.equipment.push(EquipmentItem {
        object_id: item.object_id,
        name: item.name.clone(),
        valid_locations: item.valid_locations,
        object_class: item.object_class,
        ammo_type: item.ammo_type,
        weapon_skill: 0,
        ..gear
    });
    automation.item_entries.push(item);
}

fn weapon(id: u32, name: &str, item_type: u32, damage_type: i32) -> EquipmentItem {
    EquipmentItem {
        damage_type,
        ..equipment_item(id, name, item_type)
    }
}

fn bow() -> InventoryItem {
    InventoryItem {
        ammo_type: 1,
        ..common::item(BOW, "Plain Bow", 0x100)
    }
}

/// A character carrying a fire sword, a club, a bow, a wand, a shield and a
/// pet.
fn pack() -> FakeAutomation {
    let mut automation = FakeAutomation::combat_capable();
    let a = &mut automation;
    carry(
        a,
        common::item(SWORD, "Fire Sword", 1),
        weapon(SWORD, "", 1, 0x10),
    );
    carry(a, common::item(CLUB, "Club", 1), weapon(CLUB, "", 1, 0x04));
    carry(a, bow(), weapon(BOW, "", 0x100, 0));
    carry(
        a,
        common::item(WAND, "Plain Wand", 0x8000),
        weapon(WAND, "", 0x8000, 0),
    );
    let shield = InventoryItem {
        valid_locations: 0x0020_0000,
        object_class: ObjectClass::Armor,
        ..common::item(SHIELD, "Round Shield", 2)
    };
    carry(a, shield, weapon(SHIELD, "", 2, 0));
    let pet = InventoryItem {
        pet_class: 1,
        ..common::item(PET, "Wasp Essence", 0x80)
    };
    a.item_entries.push(pet);
    a.skills = vec![skill(47, "Missile Weapons", 300)];
    automation
}

/// All of it but the club on the Items page, which is shown.
fn armed() -> (World, MossTank) {
    let mut world = World::with_automation(pack());
    world.profiles.insert(FILE_NAME, DATABASE);
    let mut plugin = world.enable();
    let p = &mut plugin;
    world.ticks(p, 5);
    for id in [SWORD, BOW, WAND, SHIELD, PET] {
        world.select_object(id);
        world.act(p, "AddSelectedItem");
    }
    world.act(p, "ShowItems");
    world.act(p, "ShowMainWindow");
    look(&mut world, p);
    (world, plugin)
}

/// Time for the page to look again (a test's tick is a sixtieth of a
/// second): two seconds after its last answer, then some ticks to find it.
fn look(world: &mut World, p: &mut MossTank) {
    world.ticks(p, 170);
}

/// One row: its name, then the new columns.
fn row(world: &mut World, p: &mut MossTank, name: &str) -> [String; 3] {
    let names = world.ui_list(p, "ItemNameColumn");
    let at = names
        .iter()
        .position(|shown| shown.trim_end_matches(" (NO BUFFS)") == name)
        .unwrap_or_else(|| panic!("{name} is not in {names:?}"));
    [
        "ItemElementColumn",
        "ItemStrengthColumn",
        "ItemSpecialColumn",
    ]
    .map(|column| {
        let cells = world.ui_list(p, column);
        assert_eq!(cells.len(), names.len(), "{column}");
        cells[at].clone()
    })
}

fn gap(world: &mut World, p: &mut MossTank) -> String {
    look(world, p);
    let rows = ["ItemElementGap1", "ItemElementGap2"].map(|row| world.ui_text(p, row));
    assert!(rows.iter().all(|row| row.len() <= 40), "{rows:?}");
    rows.join(" ").trim_end().to_owned()
}

fn profile(damage: i32, damage_mod: f64) -> ItemProperties {
    ItemProperties {
        weapon: Some(WeaponProfile {
            weapon_skill: 44,
            damage,
            damage_variance: 0.5,
            damage_mod,
            ..WeaponProfile::default()
        }),
        ..ItemProperties::default()
    }
}

fn change(world: &mut World, p: &mut MossTank, id: u32, kind: ObjectChangeKind) {
    let item = world
        .automation()
        .item_entries
        .iter()
        .find(|item| item.object_id == id)
        .cloned();
    let current = item
        .filter(|_| kind != ObjectChangeKind::Released)
        .map(|item| WorldObject {
            object_id: id,
            name: item.name,
            object_class: item.object_class,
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
    world.send(p, Event::ObjectChanged(change));
    world.tick(p);
}

/// The server answers an appraisal.
fn appraised(world: &mut World, p: &mut MossTank, id: u32, properties: ItemProperties) {
    world.automation().properties.insert(id, properties);
    change(world, p, id, ObjectChangeKind::IdentReceived);
}

/// The client knows this of a weapon from now on.
fn known(world: &mut World, id: u32, learn: impl FnOnce(&mut EquipmentItem)) {
    let equipment = &mut world.automation().equipment;
    learn(
        equipment
            .iter_mut()
            .find(|item| item.object_id == id)
            .unwrap(),
    );
}

const EMPTY: [&str; 3] = ["", "", ""];

// ── The columns ─────────────────────────────────────────────────────────

#[test]
fn each_kind_of_weapon_shows_its_element_and_its_own_kind_of_strength() {
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    let mut sword = profile(60, 1.0);
    sword.ints = vec![(47, 0x0020)]; // two slashes a swing
    appraised(&mut world, p, SWORD, sword);
    let mut plain_bow = profile(10, 2.3);
    plain_bow.ints = vec![(204, 12)];
    appraised(&mut world, p, BOW, plain_bow);
    let wand = ItemProperties {
        floats: vec![(152, 1.12)],
        ..ItemProperties::default()
    };
    appraised(&mut world, p, WAND, wand);
    assert_eq!(row(&mut world, p, "Fire Sword"), ["Fire", "90.0", ""]);
    assert_eq!(row(&mut world, p, "Plain Bow"), ["Ammunition", "65.3", ""]);
    assert_eq!(row(&mut world, p, "Plain Wand"), ["Spell", "+12%", ""]);
    // What is no weapon has none of it.
    assert_eq!(row(&mut world, p, "Round Shield"), EMPTY);
    // An essence has its pet's: the element, and a score only for a pet
    // the table knows.
    assert_eq!(
        row(&mut world, p, "Wasp Essence"),
        ["Bludgeon", "?", "No bonuses"]
    );
}

#[test]
fn a_strength_is_unknown_until_the_appraisal_comes_and_after_a_tinker() {
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    assert_eq!(row(&mut world, p, "Fire Sword"), ["Fire", "?", ""]);
    appraised(&mut world, p, SWORD, profile(60, 1.0));
    assert_eq!(row(&mut world, p, "Fire Sword"), ["Fire", "45.0", ""]);
    // Imbued: the server sends it anew, then answers another appraisal.
    known(&mut world, SWORD, |sword| sword.imbued_effect = 0x0040);
    change(&mut world, p, SWORD, ObjectChangeKind::Released);
    change(&mut world, p, SWORD, ObjectChangeKind::Created);
    assert_eq!(
        row(&mut world, p, "Fire Sword"),
        ["Acid", "?", "Acid rending"]
    );
    appraised(&mut world, p, SWORD, profile(64, 1.0));
    assert_eq!(
        row(&mut world, p, "Fire Sword"),
        ["Acid", "48.0", "Acid rending"]
    );
}

/// Before its appraisal the client knows nothing of a weapon.
#[test]
fn a_weapon_not_appraised_yet_is_unknown_throughout() {
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    world.automation().unassessed.insert(SWORD);
    known(&mut world, SWORD, |sword| sword.damage_type = 0);
    change(&mut world, p, SWORD, ObjectChangeKind::Created);
    assert_eq!(row(&mut world, p, "Fire Sword"), ["?", "?", "?"]);
}

#[test]
fn a_weapon_given_away_shows_nothing() {
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    appraised(&mut world, p, SWORD, profile(60, 1.0));
    let automation = world.automation();
    automation
        .item_entries
        .retain(|item| item.object_id != SWORD);
    automation.equipment.retain(|item| item.object_id != SWORD);
    change(&mut world, p, SWORD, ObjectChangeKind::Released);
    let invalid = format!("<INVALID {SWORD}>");
    assert_eq!(row(&mut world, p, &invalid), EMPTY);
}

#[test]
fn a_weapons_special_qualities_are_named_in_the_order_the_choice_weighs_them() {
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    let mut special = |learn: fn(&mut EquipmentItem)| {
        known(&mut world, SWORD, |sword| {
            *sword = EquipmentItem {
                imbued_effect: 0,
                resistance_cleaving: 0,
                slayer_creature_type: 0,
                armor_cleaving: false,
                crushing_blow: false,
                biting_strike: false,
                ..sword.clone()
            };
            learn(sword);
        });
        change(&mut world, p, SWORD, ObjectChangeKind::IdentReceived);
        row(&mut world, p, "Fire Sword")[2].clone()
    };
    assert_eq!(special(|_| ()), "");
    assert_eq!(
        special(|sword| sword.imbued_effect = 0x0100),
        "Lightning rending"
    );
    assert_eq!(
        special(|sword| sword.imbued_effect = 0x0004),
        "Armor rending"
    );
    assert_eq!(
        special(|sword| sword.imbued_effect = 0x0001),
        "Critical strike"
    );
    assert_eq!(
        special(|sword| sword.imbued_effect = 0x0002),
        "Crippling blow"
    );
    assert_eq!(
        special(|sword| {
            sword.resistance_cleaving = 0x08;
            sword.armor_cleaving = true;
            sword.crushing_blow = true;
            sword.biting_strike = true;
        }),
        "Cold cleaving, armor cleaving, crushing blow, biting strike"
    );
    assert_eq!(
        special(|sword| {
            sword.imbued_effect = 0x0200;
            sword.slayer_creature_type = 14;
        }),
        "Undead slayer, fire rending"
    );
    assert_eq!(
        special(|sword| sword.slayer_creature_type = 38),
        "Fire Elemental slayer"
    );
    // A kind nobody has named.
    assert_eq!(special(|sword| sword.slayer_creature_type = 999), "Slayer");
}

/// A profile of old that lists its items by name alone shows them as well.
#[test]
fn an_item_listed_by_name_shows_the_one_carried() {
    let mut automation = pack();
    automation.name = "Barris".to_owned();
    let mut world = World::with_automation(automation);
    let key = mosstank_stores::recovery::sha256_hex("char:BARRIS");
    world.plugin_data.insert(
        &format!("profiles/macro/{key}.json"),
        "{ \"ItemNames\": [\"Fire Sword\", \"Lost Sword\"] }",
    );
    let mut plugin = world.enable();
    let p = &mut plugin;
    world.act(p, "ShowItems");
    world.ticks(p, 5);
    assert_eq!(row(&mut world, p, "Fire Sword"), ["Fire", "?", ""]);
    assert_eq!(row(&mut world, p, "Lost Sword"), EMPTY);
    let lost = common::item(FOUND, "Lost Sword", 1);
    carry(world.automation(), lost, weapon(FOUND, "", 1, 0x01));
    change(&mut world, p, FOUND, ObjectChangeKind::Created);
    assert_eq!(row(&mut world, p, "Lost Sword"), ["Slash", "?", ""]);
    appraised(&mut world, p, SWORD, profile(60, 1.0));
    assert_eq!(row(&mut world, p, "Fire Sword"), ["Fire", "45.0", ""]);
}

/// One in hand that was appraised before the plugin was enabled is not
/// appraised again in the hand, where auras are on it: its number comes once
/// it is put away.
#[test]
fn a_weapon_in_hand_when_the_plugin_was_enabled_waits_to_be_put_away() {
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    world.vt(p, "opt set RefillWornMana false");
    let hold = |world: &mut World, slot: u32| {
        known(world, SWORD, |sword| sword.equipped_location = slot);
        let entries = &mut world.automation().item_entries;
        let sword = entries.iter_mut().find(|item| item.object_id == SWORD);
        sword.unwrap().equipped_location = slot;
    };
    hold(&mut world, 0x0010_0000);
    world.automation().identified.clear();
    world.automation().appraises = true;
    look(&mut world, p);
    assert_eq!(row(&mut world, p, "Fire Sword"), ["Fire", "?", ""]);
    assert!(!world.automation().identified.contains(&SWORD));
    hold(&mut world, 0);
    look(&mut world, p);
    assert!(world.automation().identified.contains(&SWORD));
}

/// The page shows the number whether or not the choice uses it.
#[test]
fn the_page_asks_for_a_strength_it_lacks_also_with_the_choice_off() {
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    world.vt(p, "opt set RefillWornMana false");
    for id in [SWORD, BOW, WAND] {
        appraised(&mut world, p, id, profile(60, 1.0));
    }
    world.vt(p, "opt set WeaponByDamage false");
    change(&mut world, p, SWORD, ObjectChangeKind::Released);
    change(&mut world, p, SWORD, ObjectChangeKind::Created);
    world.automation().identified.clear();
    world.act(p, "ShowRoute");
    world.automation().appraises = true;
    world.ticks(p, 60);
    assert_eq!(world.automation().identified, []);
    world.act(p, "ShowItems");
    world.ticks(p, 60);
    assert_eq!(world.automation().identified, [SWORD]);
}

/// A name in the colour for a dark window cannot be read on a light one. An
/// item kept without buffs stays red.
#[test]
fn the_names_are_in_the_text_colour_of_the_theme() {
    use ac_plugin_abi::ui::{Color, ThemeInfo, ThemePalette};
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    let theme = |world: &mut World, text: Option<Color>| {
        world.set_reply::<ac_plugin_abi::calls::UiTheme>(&ThemeInfo {
            palette: text.map(|text| ThemePalette {
                text,
                ..ThemePalette::default()
            }),
            ..ThemeInfo::default()
        });
    };
    let ink = Color {
        r: 0x2A,
        g: 0x25,
        b: 0x20,
        a: 0xFF,
    };
    // The fake names no buffs, so every item is kept without; an essence is
    // never buffed, so its row says nothing of buffs.
    theme(&mut world, Some(ink));
    assert_eq!(
        world.ui_uints(p, "ItemNameColors"),
        [
            0x00FF_0000,
            0x00FF_0000,
            0x00FF_0000,
            0x00FF_0000,
            0xFF2A_2520
        ]
    );
    world
        .automation()
        .catalog_spells
        .push(ac_plugin_abi::magic::SpellInfo {
            name: "Aura of Defender Self I".to_owned(),
            ..common::spell(501, 501, "")
        });
    world.select_object(CLUB);
    world.act(p, "AddSelectedItem");
    assert_eq!(world.ui_uints(p, "ItemNameColors")[5], 0xFF2A_2520);
    theme(&mut world, None);
    assert_eq!(world.ui_uints(p, "ItemNameColors")[5], 0x00E8_DEC3);
}

// ── The elements nothing covers ─────────────────────────────────────────

const ARROW_GAP: &str = "No weapon for: Slash, Pierce, Bludgeon, Cold, Acid, Lightning";

#[test]
fn the_elements_no_weapon_covers_are_named_and_follow_the_list() {
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    assert_eq!(gap(&mut world, p), ARROW_GAP);
    world.select_object(CLUB);
    world.act(p, "AddSelectedItem");
    assert_eq!(
        gap(&mut world, p),
        "No weapon for: Slash, Pierce, Cold, Acid, Lightning"
    );
    // One the main hand may not use does not count.
    let names = world.ui_list(p, "ItemNameColumn");
    let club = names.iter().position(|name| name.starts_with("Club"));
    let club = i32::try_from(club.unwrap()).unwrap();
    world.act_int(p, "CycleItemHandsAt", club);
    assert_eq!(gap(&mut world, p), ARROW_GAP);
}

/// Only the bow can do fire, and only while it has arrows.
#[test]
fn a_bow_counts_for_its_arrows_until_they_run_out() {
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    world.act_int(p, "DeleteItemRowAt", 0);
    assert_eq!(gap(&mut world, p), "No weapon for: any element");
    let arrows = common::item(ARROWS, "Fire Arrow", 0x100);
    world.automation().item_entries.push(arrows);
    change(&mut world, p, ARROWS, ObjectChangeKind::Created);
    assert_eq!(gap(&mut world, p), ARROW_GAP);
    world.automation().item_entries.pop();
    change(&mut world, p, ARROWS, ObjectChangeKind::Released);
    assert_eq!(gap(&mut world, p), "No weapon for: any element");
}

#[test]
fn no_gap_is_claimed_while_a_weapon_is_being_appraised() {
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    world.automation().unassessed.insert(SWORD);
    assert_eq!(gap(&mut world, p), "Checking weapons...");
    world.automation().unassessed.clear();
    assert_eq!(gap(&mut world, p), ARROW_GAP);
}

/// A mage whose plain wand takes any war spell misses nothing.
#[test]
fn a_mage_with_a_plain_wand_is_told_nothing() {
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    assert_eq!(gap(&mut world, p), ARROW_GAP);
    world.automation().skills = vec![skill(34, "War Magic", 400)];
    for _ in 0..2 {
        world.act_int(p, "DeleteItemRowAt", 0);
    }
    assert!(world.ui_list(p, "ItemNameColumn")[0].starts_with("Plain Wand"));
    assert_eq!(gap(&mut world, p), "");
}

/// Nobody reads it while the page is hidden, so nobody works it out.
#[test]
fn the_gap_is_worked_out_only_while_the_page_is_shown() {
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    world.act(p, "ShowRoute");
    world.automation().unassessed.insert(SWORD);
    assert_eq!(gap(&mut world, p), ARROW_GAP);
    world.act(p, "ShowItems");
    assert_eq!(gap(&mut world, p), "Checking weapons...");
}

// ── Summoning essences (register COMBAT-11) ─────────────────────────────

const KNATH: u32 = 0x5000_0010;
const SPARE_KNATH: u32 = 0x5000_0011;
const KNATH_NAME: &str = "Acid K'nath Essence (180)";

/// A level-180 K'nath essence that asks for Summoning 400.
fn knath(id: u32) -> InventoryItem {
    InventoryItem {
        pet_class: 1,
        weenie_class_id: 49287,
        structure: 50,
        maximum_structure: 50,
        use_requires_skill: 54,
        use_requires_skill_level: 400,
        ..common::item(id, KNATH_NAME, 0x80)
    }
}

/// An essence's appraisal: its level and its pet's damage, critical and
/// critical damage ratings.
fn essence_appraisal(level: i32, [damage, critical, critical_damage]: [i32; 3]) -> ItemProperties {
    ItemProperties {
        ints: vec![
            (92, 50),
            (91, 50),
            (369, level),
            (370, damage),
            (372, critical),
            (374, critical_damage),
        ],
        ..ItemProperties::default()
    }
}

fn set_summoning(world: &mut World, current: u32) {
    let skills = &mut world.automation().skills;
    skills.retain(|skill| skill.skill_id != 54);
    skills.push(skill(54, "Summoning", current));
}

#[test]
fn add_my_summons_lists_every_essence_carried_once() {
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    world.automation().item_entries.push(knath(KNATH));
    world.automation().item_entries.push(knath(SPARE_KNATH));
    world.act(p, "AddMySummons");
    let names = world.ui_list(p, "ItemNameColumn");
    let count = |start: &str| names.iter().filter(|name| name.starts_with(start)).count();
    assert_eq!(count("Acid K'nath"), 2, "{names:?}");
    assert_eq!(count("Wasp Essence"), 1, "{names:?}");
    // One notice for all of them (this world has no profile to save to).
    let notice = world.ui_text(p, "ProfileNotice");
    assert!(notice.starts_with("Added 2 summoning essences"), "{notice}");
    world.act(p, "AddMySummons");
    assert_eq!(
        world.ui_text(p, "ProfileNotice"),
        "Every summoning essence you carry is already listed."
    );
}

#[test]
fn an_essence_row_shows_its_pet_score_and_bonuses_or_why_it_is_passed_over() {
    let (mut world, mut plugin) = armed();
    let p = &mut plugin;
    world.automation().level = 200;
    set_summoning(&mut world, 450);
    world.automation().item_entries.push(knath(KNATH));
    world.act(p, "AddMySummons");
    appraised(&mut world, p, KNATH, essence_appraisal(180, [12, 9, 14]));
    look(&mut world, p);
    assert_eq!(
        row(&mut world, p, KNATH_NAME),
        ["Acid", "Score 542", "Dmg 12, Crit 9, Crit dmg 14"]
    );
    let at = world
        .ui_list(p, "ItemNameColumn")
        .iter()
        .position(|name| name == KNATH_NAME)
        .unwrap();
    assert_eq!(world.ui_uints(p, "ItemNameColors")[at], 0x00E8_DEC3);
    // The skill falls short: the row turns grey and says why.
    set_summoning(&mut world, 300);
    look(&mut world, p);
    assert_eq!(
        row(&mut world, p, KNATH_NAME),
        ["Acid", "Score 542", "Can't use: needs Summoning 400"]
    );
    assert_eq!(world.ui_uints(p, "ItemNameColors")[at], 0x007A_7466);
    // Nothing has been summoned yet.
    assert_eq!(world.ui_text(p, "ItemSummonLine"), "");
}
