//! `WeaponByDamage`: of the weapons the automatic choice treats as equal,
//! the one that hits hardest, by what its appraisal says without the
//! character's buffs. New behaviour (owner, 2026-12-20), not a port.

mod common;

use ac_plugin_abi::character::{ActiveEnchantment, Training};
use ac_plugin_abi::items::{EquipmentItem, EquipmentObservation};
use ac_plugin_abi::world::{ItemProperties, ObjectChange, ObjectChangeKind, WeaponProfile};
use common::{
    AMMUNITION_SLOT, FakeAutomation, Fight, Gear, ammo_game_info, equipment, inventory_item,
    missile_skill, peaceful, rule_with, skill, wand,
};
use mosstank_automation::Automation;
use mosstank_data::damage::MonsterDamageType;
use mosstank_data::item_spells::ACTIVE_ON_ITEM;
use mosstank_settings::model::CombatSettings;
use mosstank_settings::monster::{MonsterActionFlags, MonsterRuleActions, secondary_equip};

const HAND: u32 = 0x0010_0000;
const BLOOD_DRINKER_VI: u32 = 1616;

/// The stronger sword comes first on the Items page and the weaker last, so
/// the ladder alone takes the weaker.
const STRONG: u32 = 1;
const WEAK: u32 = 2;

fn sword(id: u32, name: &'static str) -> Gear {
    equipment(id, name, 0x0010)
}

/// A fight over this gear, all of it listed in this order, against a rule
/// that wants fire.
fn fight_with(gear: Vec<Gear>, actions: MonsterRuleActions) -> Fight {
    let mut settings = common::only_rule(
        CombatSettings::default(),
        rule_with(
            "DEFAULT",
            MonsterRuleActions {
                flags: MonsterActionFlags::ATTACK,
                damage_type: MonsterDamageType::Fire,
                secondary_equip_raw: secondary_equip::NONE,
                ..actions
            },
        ),
    );
    for item in &gear {
        settings.combat_item_object_ids.insert(item.id);
        settings.combat_item_order.push(item.name.to_owned());
    }
    let surface = FakeAutomation {
        combat_snapshot: peaceful(),
        equipment_items: gear
            .into_iter()
            .map(|item| EquipmentItem {
                weapon_skill: 0,
                ..item.build()
            })
            .collect(),
        ..FakeAutomation::default()
    };
    Fight::new(surface, settings)
}

fn swords(strong: Gear, weak: Gear) -> Fight {
    fight_with(vec![strong, weak], MonsterRuleActions::default())
}

fn two_swords() -> Fight {
    swords(sword(STRONG, "Strong Sword"), sword(WEAK, "Weak Sword"))
}

/// The server answers an appraisal of a weapon: its damage as reported, and
/// the spells listed on it.
fn appraise(fight: &mut Fight, id: u32, damage: i32, spells: &[u32]) {
    appraise_skill(fight, id, 44, damage, spells);
}

/// The same for a weapon of this skill, which only the appraisal's weapon
/// profile tells: the equipment list has 0 for it.
fn appraise_skill(fight: &mut Fight, id: u32, skill: u32, damage: i32, spells: &[u32]) {
    let properties = ItemProperties {
        weapon: Some(WeaponProfile {
            weapon_skill: skill,
            damage,
            ..WeaponProfile::default()
        }),
        ..ItemProperties::default()
    };
    fight
        .surface
        .assessments
        .insert(id, (properties, spells.to_vec()));
    tell(fight, id, ObjectChangeKind::IdentReceived);
}

/// The client says an object changed, as it is now.
fn tell(fight: &mut Fight, id: u32, kind: ObjectChangeKind) {
    let wielded = fight
        .surface
        .equipment_items
        .iter()
        .any(|item| item.object_id == id && item.equipped_location != 0);
    let current = fight.surface.object(id).map(|mut object| {
        object.wielder_id = u32::from(wielded);
        object
    });
    let change = ObjectChange {
        object_id: id,
        kind,
        revision: 1,
        changed_fields: kind.fields(),
        current,
    };
    fight
        .controller
        .weapon_assessments()
        .on_object_changed(&mut fight.surface, &change);
}

fn place(fight: &mut Fight, id: u32, on: bool) {
    let observation = EquipmentObservation {
        object_id: id,
        equipped_location: if on { HAND } else { 0 },
        is_removal: !on,
        is_initial_placement: false,
    };
    fight
        .controller
        .weapon_assessments()
        .on_placement(&observation);
    for item in &mut fight.surface.equipment_items {
        if item.object_id == id {
            item.equipped_location = if on { HAND } else { 0 };
        }
    }
}

fn blood_drinker() -> ActiveEnchantment {
    ActiveEnchantment {
        spell_id: BLOOD_DRINKER_VI,
        family: 154,
        ..ActiveEnchantment::default()
    }
}

/// The weapon the fight has in hand once it is ready.
fn weapon_chosen(fight: &mut Fight) -> u32 {
    for _ in 0..12 {
        if fight.equip_one_step("Fixture") {
            break;
        }
        fight
            .controller
            .gate()
            .borrow_mut()
            .advance_pass(&mut fight.surface, 0.1);
    }
    fight
        .surface
        .equipment_items
        .iter()
        .find(|item| item.equipped_location & HAND != 0)
        .map_or(0, |item| item.object_id)
}

#[test]
fn the_stronger_of_two_equal_swords_is_wielded() {
    let mut fight = two_swords();
    appraise(&mut fight, STRONG, 60, &[]);
    appraise(&mut fight, WEAK, 50, &[]);
    assert_eq!(weapon_chosen(&mut fight), STRONG);
}

#[test]
fn a_stronger_weapon_of_another_skill_is_not_preferred() {
    let mut fight = two_swords();
    appraise_skill(&mut fight, STRONG, 45, 60, &[]);
    appraise_skill(&mut fight, WEAK, 44, 50, &[]);
    assert_eq!(weapon_chosen(&mut fight), WEAK);
    // Nor one whose skill the server does not tell.
    appraise_skill(&mut fight, STRONG, 0, 60, &[]);
    appraise_skill(&mut fight, WEAK, 0, 50, &[]);
    assert_eq!(weapon_chosen(&mut fight), WEAK);
}

#[test]
fn with_the_switch_off_the_last_listed_is_wielded() {
    let mut fight = two_swords();
    fight.settings.weapon_by_damage = false;
    appraise(&mut fight, STRONG, 60, &[]);
    appraise(&mut fight, WEAK, 50, &[]);
    assert_eq!(weapon_chosen(&mut fight), WEAK);
}

/// The weak sword is in hand with Blood Drinker running, so the server
/// reports 70 for it: more than the 60 of the better one in the pack.
#[test]
fn a_held_weapon_does_not_win_by_its_aura() {
    let mut fight = swords(
        sword(STRONG, "Strong Sword"),
        sword(WEAK, "Weak Sword").equipped(HAND),
    );
    fight.surface.active_enchantments = vec![blood_drinker()];
    appraise(&mut fight, STRONG, 60, &[]);
    appraise(&mut fight, WEAK, 70, &[ACTIVE_ON_ITEM | BLOOD_DRINKER_VI]);
    assert_eq!(weapon_chosen(&mut fight), STRONG);
}

/// The same the other way round: the aura comes off the held weapon's
/// number and it is still the better one.
#[test]
fn a_held_weapon_that_is_stronger_without_its_aura_is_kept() {
    let mut fight = swords(
        sword(STRONG, "Strong Sword").equipped(HAND),
        sword(WEAK, "Weak Sword"),
    );
    fight.surface.active_enchantments = vec![blood_drinker()];
    appraise(&mut fight, STRONG, 80, &[ACTIVE_ON_ITEM | BLOOD_DRINKER_VI]);
    appraise(&mut fight, WEAK, 50, &[]);
    assert_eq!(weapon_chosen(&mut fight), STRONG);
    let log = &fight.surface.call_log;
    assert!(!log.iter().any(|call| call.starts_with("Equip")), "{log:?}");
}

/// A server that does not list the aura: the held sword's number cannot be
/// told, so it neither wins by it nor loses, and the ladder decides.
#[test]
fn an_aura_the_appraisal_does_not_list_leaves_the_choice_to_the_ladder() {
    let mut fight = swords(
        sword(STRONG, "Strong Sword").equipped(HAND),
        sword(WEAK, "Weak Sword"),
    );
    fight.surface.active_enchantments = vec![blood_drinker()];
    appraise(&mut fight, STRONG, 80, &[]);
    appraise(&mut fight, WEAK, 50, &[]);
    // The aura ends; what the client holds was still taken under it.
    fight.surface.active_enchantments.clear();
    assert_eq!(weapon_chosen(&mut fight), WEAK);
}

/// The number from the pack counts, whatever a later look in hand says.
#[test]
fn the_appraisal_from_the_pack_comes_first() {
    let mut fight = swords(
        sword(STRONG, "Strong Sword").equipped(HAND),
        sword(WEAK, "Weak Sword"),
    );
    place(&mut fight, STRONG, false);
    appraise(&mut fight, STRONG, 60, &[]);
    appraise(&mut fight, WEAK, 50, &[]);
    place(&mut fight, STRONG, true);
    fight.surface.active_enchantments = vec![blood_drinker()];
    // Unlisted: alone it would say nothing.
    appraise(&mut fight, STRONG, 80, &[]);
    assert_eq!(weapon_chosen(&mut fight), STRONG);
    // Nor does a lower number from the hand take its place.
    appraise(&mut fight, STRONG, 60, &[ACTIVE_ON_ITEM | BLOOD_DRINKER_VI]);
    assert_eq!(weapon_chosen(&mut fight), STRONG);
}

/// The answer and the weapon coming off reach the plugin together: the
/// client already shows it in the pack when the answer is heard.
#[test]
fn an_appraisal_taken_just_before_the_weapon_came_off_is_one_in_hand() {
    let mut fight = two_swords();
    fight.surface.active_enchantments = vec![blood_drinker()];
    place(&mut fight, WEAK, true);
    for item in &mut fight.surface.equipment_items {
        item.equipped_location = 0;
    }
    appraise(&mut fight, STRONG, 60, &[]);
    appraise(&mut fight, WEAK, 70, &[ACTIVE_ON_ITEM | BLOOD_DRINKER_VI]);
    place(&mut fight, WEAK, false);
    let strength = |fight: &mut Fight, id: u32| {
        let items = fight.surface.owned_equipment();
        let item = items.iter().find(|item| item.object_id == id).unwrap();
        fight
            .controller
            .weapon_assessments()
            .strength(item)
            .map(|strength| strength.value)
    };
    assert_eq!(strength(&mut fight, WEAK), Some(50.0));
    // And one the list does not explain is not taken for one from the pack.
    place(&mut fight, WEAK, true);
    fight.surface.equipment_items[1].equipped_location = 0;
    appraise(&mut fight, WEAK, 70, &[]);
    assert_eq!(strength(&mut fight, WEAK), Some(50.0));
}

#[test]
fn a_weapon_whose_appraisal_was_not_heard_leaves_the_ladders_pick() {
    let mut fight = two_swords();
    appraise(&mut fight, STRONG, 60, &[]);
    assert_eq!(weapon_chosen(&mut fight), WEAK);
}

#[test]
fn a_released_weapon_is_forgotten() {
    let mut fight = two_swords();
    appraise(&mut fight, STRONG, 60, &[]);
    appraise(&mut fight, WEAK, 50, &[]);
    tell(&mut fight, STRONG, ObjectChangeKind::Released);
    assert_eq!(weapon_chosen(&mut fight), WEAK);
}

/// A rule that swings prefers something that strikes over a wand, and the
/// second walk weighs the swords as the first does.
#[test]
fn the_walk_past_a_wand_takes_the_stronger_sword_too() {
    let mut fight = fight_with(
        vec![
            sword(STRONG, "Strong Sword"),
            sword(WEAK, "Weak Sword"),
            Gear {
                damage_type: 0x0010,
                ..wand(3, "Fire Wand")
            },
        ],
        MonsterRuleActions::default(),
    );
    fight.surface.character_skills = vec![skill(34, "War Magic", Training::Trained, 300)];
    appraise(&mut fight, STRONG, 60, &[]);
    appraise(&mut fight, WEAK, 50, &[]);
    assert_eq!(weapon_chosen(&mut fight), STRONG);
}

#[test]
fn a_weapon_named_on_the_rule_wins_over_a_stronger_one() {
    let mut fight = fight_with(
        vec![
            sword(STRONG, "Strong Sword"),
            sword(WEAK, "Weak Sword"),
            sword(3, "Named Sword"),
        ],
        MonsterRuleActions {
            weapon_object_id: 3,
            ..MonsterRuleActions::default()
        },
    );
    appraise(&mut fight, STRONG, 60, &[]);
    appraise(&mut fight, WEAK, 50, &[]);
    appraise(&mut fight, 3, 10, &[]);
    assert_eq!(weapon_chosen(&mut fight), 3);
}

/// The off hand's automatic pick is the first that fits, as before.
#[test]
fn the_off_hands_automatic_pick_does_not_weigh_strength() {
    let mut fight = fight_with(
        vec![
            sword(3, "Named Sword"),
            sword(WEAK, "Weak Sword"),
            sword(STRONG, "Strong Sword"),
        ],
        MonsterRuleActions {
            weapon_object_id: 3,
            ..MonsterRuleActions::default()
        },
    );
    fight.settings.rules = vec![rule_with(
        "DEFAULT",
        MonsterRuleActions {
            flags: MonsterActionFlags::ATTACK,
            damage_type: MonsterDamageType::Fire,
            secondary_equip_raw: secondary_equip::AUTO_WEAPON,
            weapon_object_id: 3,
            ..MonsterRuleActions::default()
        },
    )];
    appraise(&mut fight, STRONG, 60, &[]);
    appraise(&mut fight, WEAK, 50, &[]);
    weapon_chosen(&mut fight);
    let log = &fight.surface.call_log;
    assert!(
        log.iter().any(|call| call == "EquipSecondary:00000002"),
        "{log:?}"
    );
}

/// An answer that cannot be read says nothing about the weapon, so what an
/// earlier one said of it still holds, wherever either was taken.
#[test]
fn an_unreadable_appraisal_does_not_erase_a_readable_one() {
    // In hand: listed first, then not.
    let mut fight = swords(
        sword(STRONG, "Strong Sword").equipped(HAND),
        sword(WEAK, "Weak Sword"),
    );
    fight.surface.active_enchantments = vec![blood_drinker()];
    appraise(&mut fight, WEAK, 50, &[]);
    appraise(&mut fight, STRONG, 80, &[ACTIVE_ON_ITEM | BLOOD_DRINKER_VI]);
    appraise(&mut fight, STRONG, 80, &[]);
    assert_eq!(weapon_chosen(&mut fight), STRONG);

    // In the pack: a monster's Blood Loather VI is on it for a while.
    let mut fight = two_swords();
    appraise(&mut fight, WEAK, 50, &[]);
    appraise(&mut fight, STRONG, 60, &[]);
    appraise(&mut fight, STRONG, 40, &[ACTIVE_ON_ITEM | 1621]);
    assert_eq!(weapon_chosen(&mut fight), STRONG);
    // A profile without a damage is no reading either.
    appraise(&mut fight, STRONG, -1, &[]);
    assert_eq!(weapon_chosen(&mut fight), STRONG);
    // The server sent the weapon again: what was read was of the old one.
    tell(&mut fight, STRONG, ObjectChangeKind::Released);
    assert_eq!(weapon_chosen(&mut fight), WEAK);
}

/// The client hears an appraisal with these properties.
fn appraise_as(fight: &mut Fight, id: u32, properties: ItemProperties) {
    fight
        .surface
        .assessments
        .insert(id, (properties, Vec::new()));
    tell(fight, id, ObjectChangeKind::IdentReceived);
}

fn bow(damage_mod: f64, elemental_bonus: Option<i32>) -> ItemProperties {
    ItemProperties {
        weapon: Some(WeaponProfile {
            weapon_skill: 47,
            damage_mod,
            ..WeaponProfile::default()
        }),
        ints: elemental_bonus
            .map(|bonus| (204, bonus))
            .into_iter()
            .collect(),
        ..ItemProperties::default()
    }
}

/// Two fire bows and a full quiver.
fn bows() -> Fight {
    let fire_bow = |id, name| sword(id, name).item_type(0x100).ammo(1, 1);
    let mut fight = fight_with(
        vec![fire_bow(STRONG, "Strong Bow"), fire_bow(WEAK, "Weak Bow")],
        MonsterRuleActions::default(),
    );
    fight.surface.character_skills = vec![missile_skill()];
    let arrows = sword(801, "Deadly Fire Arrow")
        .combat_use(3)
        .ammo(1, 20)
        .valid(AMMUNITION_SLOT)
        .equipped(AMMUNITION_SLOT);
    fight.surface.equipment_items.push(arrows.build());
    let mut pack = inventory_item(801, "Deadly Fire Arrow", 0x100, 0, false);
    pack.stack_size = 20;
    fight.surface.item_entries = vec![pack];
    fight.controller.replace_game_info(ammo_game_info());
    fight
}

#[test]
fn the_stronger_of_two_equal_bows_is_wielded() {
    let mut fight = bows();
    appraise_as(&mut fight, STRONG, bow(2.3, Some(8)));
    appraise_as(&mut fight, WEAK, bow(2.4, Some(2)));
    assert_eq!(weapon_chosen(&mut fight), STRONG);
}

/// The plain bows: their appraisal has no elemental bonus at all.
#[test]
fn bows_without_an_elemental_bonus_are_compared_by_the_rest() {
    let mut fight = bows();
    appraise_as(&mut fight, STRONG, bow(2.4, None));
    appraise_as(&mut fight, WEAK, bow(2.3, None));
    assert_eq!(weapon_chosen(&mut fight), STRONG);
}

#[test]
fn a_bow_whose_appraisal_has_no_profile_is_unknown() {
    let mut fight = bows();
    appraise_as(&mut fight, STRONG, bow(2.5, Some(8)));
    appraise_as(&mut fight, WEAK, ItemProperties::default());
    assert_eq!(weapon_chosen(&mut fight), WEAK);
}

/// Two war wands of fire.
fn wands() -> Fight {
    let fire = |id, name| Gear {
        damage_type: 0x0010,
        ..wand(id, name)
    };
    let mut fight = fight_with(
        vec![fire(STRONG, "Strong Wand"), fire(WEAK, "Weak Wand")],
        MonsterRuleActions::default(),
    );
    fight.surface.character_skills = vec![skill(34, "War Magic", Training::Trained, 300)];
    fight
}

fn modifier(value: f64) -> ItemProperties {
    ItemProperties {
        floats: vec![(152, value)],
        ..ItemProperties::default()
    }
}

#[test]
fn the_stronger_of_two_equal_wands_is_wielded() {
    let mut fight = wands();
    appraise_as(&mut fight, STRONG, modifier(1.12));
    appraise_as(&mut fight, WEAK, modifier(1.05));
    assert_eq!(weapon_chosen(&mut fight), STRONG);
}

/// The server multiplies by 1 for a wand without a modifier.
#[test]
fn a_wand_without_a_modifier_is_weaker_than_one_with() {
    let mut fight = wands();
    appraise_as(&mut fight, STRONG, modifier(1.01));
    appraise_as(&mut fight, WEAK, ItemProperties::default());
    assert_eq!(weapon_chosen(&mut fight), STRONG);
}

/// A missing property says something only in an appraisal that succeeded:
/// the client tells of a refused one as a plain change.
#[test]
fn a_wand_whose_appraisal_failed_is_unknown() {
    let mut fight = wands();
    appraise_as(&mut fight, STRONG, modifier(1.01));
    // What the client knows of it has no modifier either.
    let described = (ItemProperties::default(), Vec::new());
    fight.surface.assessments.insert(WEAK, described);
    tell(&mut fight, WEAK, ObjectChangeKind::Updated);
    assert_eq!(weapon_chosen(&mut fight), WEAK);
}
