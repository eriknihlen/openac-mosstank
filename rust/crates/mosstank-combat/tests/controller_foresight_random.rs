//! What the fight is foreseen to do against what it then does, over random
//! profiles, packs and monsters: the rule, the debuffs in order, the weapon,
//! its ammunition, the element and the spell. New behaviour (owner,
//! 2026-12-20), not a port.
//!
//! Left out, as the window leaves them out: all but the rule's place when a
//! rule casts a vulnerability to each element it rolls, as it attacks in
//! between; the spell of a rolled element, of a drain and of a rule that only
//! casts rings. Every flight is clear, no monster dies, and a short debuff the
//! fight casts again counts once.

mod common;

use std::collections::HashSet;

use ac_plugin_abi::character::{Skill, Training};
use ac_plugin_abi::items::{EquipmentItem, InventoryItem};
use ac_plugin_abi::magic::{CastCompletion, SpellInfo};
use ac_plugin_abi::types::ChatLine;
use ac_plugin_abi::world::{
    ItemProperties, ObjectChange, ObjectChangeKind, ObjectClass, WeaponProfile,
};
use common::{AMMUNITION_SLOT, FakeAutomation, Fight, peaceful, rule_with, skill, target};
use mosstank_automation::Automation;
use mosstank_automation::combat_text::log_text_type;
use mosstank_combat::controller::{AmmunitionCrafting, CombatTurn};
use mosstank_combat::gate::NO_WAND_NOTICE;
use mosstank_data::damage::MonsterDamageType;
use mosstank_data::weapon::{element, launcher_type};
use mosstank_formats::gameinfo::VtankGameInfoDatabase;
use mosstank_formats::usd::{VtankCell, VtankDatabase, VtankRow};
use mosstank_settings::model::{CombatSettings, DebuffSelectionMethod, UseArcsMode};
use mosstank_settings::monster::{
    MonsterActionFlags, MonsterRuleActions, secondary_equip, weapon_to_use,
};

const CASES: u64 = 800;
const MONSTER: u32 = 10;
const MAIN_HAND: u32 = 0x0010_0000;
const OFF_HAND: u32 = 0x0020_0000;

/// A small random number generator (xorshift), the same on every machine.
struct Dice(u64);

impl Dice {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn below(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 33).unwrap() % sides
    }

    /// True once in `times`.
    fn once_in(&mut self, times: usize) -> bool {
        self.below(times) == 0
    }

    fn pick<T: Clone>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())].clone()
    }
}

// ── The world ───────────────────────────────────────────────────────────

/// Elements as the equipment has them: the damage bit, the rend bit, the
/// ammunition table's number, the word, and the bolt's and the arc's names.
const ELEMENTS: [(i32, i32, i32, &str, &str, &str); 7] = [
    (0x01, 0x0008, 2, "Slash", "Whirling Blade", "Blade Arc"),
    (0x02, 0x0010, 0, "Pierce", "Force Bolt", "Force Arc"),
    (0x04, 0x0020, 1, "Bludgeon", "Shock Wave", "Shock Arc"),
    (0x08, 0x0080, 5, "Cold", "Frost Bolt", "Frost Arc"),
    (0x10, 0x0200, 6, "Fire", "Flame Bolt", "Flame Arc"),
    (0x20, 0x0040, 3, "Acid", "Acid Stream", "Acid Arc"),
    (
        0x40,
        0x0100,
        4,
        "Lightning",
        "Lightning Bolt",
        "Lightning Arc",
    ),
];

/// The launchers: their ammunition type, the table's number, what they and
/// what they shoot are called.
const LAUNCHERS: [(u32, i32, &str, &str); 2] =
    [(1, 5, "Bow", "Arrow"), (2, 6, "Crossbow", "Quarrel")];

/// The fixture's database with ammunition of every element for two
/// launchers.
fn database() -> VtankGameInfoDatabase {
    let mut document = VtankDatabase::parse(&mosstank_formats::fixtures::read_vtank(
        "gameinfodb-excerpt.ugd",
    ))
    .unwrap();
    let mut rows = Vec::new();
    for (_, launcher, _, word) in LAUNCHERS {
        let elements = ELEMENTS.map(|(_, _, number, name, _, _)| (number, name));
        for (number, name) in elements.into_iter().chain([(11, "Prismatic")]) {
            let mut cells = vec![VtankCell::string(&format!("{name} {word}"))];
            cells.extend([launcher, 0, number, 20 + number, 0, 0, 0].map(VtankCell::int));
            rows.push(VtankRow { cells });
        }
    }
    document.find_mut("AmmunitionOptions").unwrap().rows = rows;
    VtankGameInfoDatabase::parse(&document.render()).unwrap()
}

fn is_weapon(item: &EquipmentItem) -> bool {
    item.valid_locations == MAIN_HAND && item.combat_use != 0
}

/// Two times in three the case's favourite element, so that weapons, rules and
/// spells of one element meet.
fn some_element(
    dice: &mut Dice,
    favourite: usize,
) -> (i32, i32, i32, &'static str, &'static str, &'static str) {
    if dice.once_in(3) {
        dice.pick(&ELEMENTS)
    } else {
        ELEMENTS[favourite]
    }
}

/// Everything the character has in hand or pack.
fn pack(dice: &mut Dice, favourite: usize) -> Vec<EquipmentItem> {
    let weapon = EquipmentItem {
        valid_locations: MAIN_HAND,
        combat_use: 1,
        damage_variance: 0.25,
        stack_size: 1,
        ..EquipmentItem::default()
    };
    let mut items: Vec<EquipmentItem> = Vec::new();
    for _ in 0..dice.below(6) {
        let (damage_type, rend, _, name, _, _) = some_element(dice, favourite);
        let imbued_effect = dice.pick(&[0, rend, rend, 0x4, 0x1]);
        items.push(EquipmentItem {
            name: format!("{name} Sword {imbued_effect:x}"),
            item_type: 0x1,
            object_class: ObjectClass::MeleeWeapon,
            damage_type: if dice.once_in(12) { 0 } else { damage_type },
            imbued_effect,
            slayer_creature_type: i32::from(dice.once_in(8)),
            biting_strike: dice.once_in(8),
            ..weapon.clone()
        });
    }
    for _ in 0..dice.below(3) {
        let (ammo_type, _, word, _) = dice.pick(&LAUNCHERS);
        let (damage_type, rend, _, name, _, _) = some_element(dice, favourite);
        let plain = dice.once_in(2);
        items.push(EquipmentItem {
            name: format!("{} {word}", if plain { "Plain" } else { name }),
            item_type: 0x100,
            object_class: ObjectClass::MissileWeapon,
            weapon_type: i32::try_from(ammo_type).unwrap(),
            ammo_type,
            combat_use: 2,
            damage_type: if plain { 0 } else { damage_type },
            imbued_effect: dice.pick(&[0, 0, rend, 0x4]),
            ..weapon.clone()
        });
    }
    for _ in 0..dice.pick(&[0, 1, 1, 2]) {
        let (damage_type, rend, _, name, _, _) = some_element(dice, favourite);
        let plain = dice.once_in(2);
        items.push(EquipmentItem {
            name: format!("{} Wand", if plain { "Plain" } else { name }),
            item_type: 0x8000,
            object_class: ObjectClass::WandStaffOrb,
            damage_type: if plain { 0 } else { damage_type },
            imbued_effect: dice.pick(&[0, 0, rend, 0x1]),
            ..weapon.clone()
        });
    }
    if dice.once_in(3) {
        items.push(EquipmentItem {
            name: "Shield".to_owned(),
            item_type: 0x2,
            object_class: ObjectClass::Armor,
            valid_locations: OFF_HAND,
            stack_size: 1,
            ..EquipmentItem::default()
        });
    }
    if dice.once_in(5) {
        items.push(EquipmentItem {
            name: "Iron Phial of Imperil".to_owned(),
            item_type: 0x100,
            object_class: ObjectClass::MissileWeapon,
            combat_use: 0,
            ..weapon
        });
    }
    // Ammunition, one stack of it in the quiver at most.
    let mut loaded = false;
    for (_, _, _, word) in LAUNCHERS {
        let elements = ELEMENTS.map(|(damage_type, _, _, name, _, _)| (damage_type, name));
        for (damage_type, name) in elements.into_iter().chain([(0x1000_0000, "Prismatic")]) {
            if !dice.once_in(6) {
                continue;
            }
            let in_quiver = !loaded && dice.once_in(2);
            loaded |= in_quiver;
            items.push(EquipmentItem {
                equipped_location: if in_quiver { AMMUNITION_SLOT } else { 0 },
                ..ammunition(&format!("{name} {word}"), damage_type)
            });
        }
    }
    for (id, item) in (0x8000_0000..).zip(&mut items) {
        item.object_id = id;
        item.container_id = 1;
    }
    // One weapon in hand, or none.
    let weapons: Vec<usize> = (0..items.len())
        .filter(|at| is_weapon(&items[*at]))
        .collect();
    if !weapons.is_empty() && !dice.once_in(4) {
        items[dice.pick(&weapons)].equipped_location = MAIN_HAND;
    }
    items
}

fn ammunition(name: &str, damage_type: i32) -> EquipmentItem {
    EquipmentItem {
        name: name.to_owned(),
        item_type: 0x100,
        object_class: ObjectClass::MissileWeapon,
        valid_locations: AMMUNITION_SLOT,
        combat_use: 3,
        ammo_type: 0x40,
        stack_size: 50,
        damage_type,
        ..EquipmentItem::default()
    }
}

/// The spells the character knows: debuffs, bolts and arcs, few or many.
fn spellbook(dice: &mut Dice) -> (Vec<SpellInfo>, Vec<SpellInfo>) {
    let scarce = 1 + dice.below(3);
    let debuffs = mosstank_combat::testing::debuff_spells()
        .into_iter()
        // Those that last ten seconds are no character's: the fight would
        // cast them for ever.
        .filter(|spell| !(1.0..14.0).contains(&spell.duration_seconds))
        .filter(|_| dice.once_in(scarce))
        .collect();
    let mut attacks = Vec::new();
    let lines = ELEMENTS.iter().flat_map(|line| [line.4, line.5]);
    let lines = lines.chain(["Nether Bolt", "Nether Arc"]);
    for (id, line) in (9000..).step_by(2).zip(lines) {
        for (spell_id, level, tier, difficulty) in [(id, "I", 1, 50), (id + 1, "VII", 7, 300)] {
            if dice.once_in(scarce) {
                attacks.push(SpellInfo {
                    spell_id,
                    name: format!("{line} {level}"),
                    family: spell_id,
                    tier,
                    difficulty,
                    school: if line.starts_with("Nether") { 43 } else { 34 },
                    base_range_constant: 80.0,
                    is_offensive: true,
                    is_projectile: true,
                    target_mask: 0x10,
                    ..SpellInfo::default()
                });
            }
        }
    }
    (debuffs, attacks)
}

fn skills(dice: &mut Dice) -> Vec<Skill> {
    let mut skills = vec![
        skill(48, "Shield", Training::Trained, 300),
        skill(47, "Missile Weapons", Training::Trained, 300),
        skill(38, "Alchemy", Training::Trained, 300),
    ];
    for (id, name) in [
        (31, "Creature Enchantment"),
        (33, "Life Magic"),
        (34, "War Magic"),
        (43, "Void Magic"),
    ] {
        if !dice.once_in(3) {
            let current = dice.pick(&[60, 340, 460, 460]);
            skills.push(skill(id, name, Training::Trained, current));
        }
    }
    skills
}

const DAMAGES: [MonsterDamageType; 13] = [
    MonsterDamageType::Auto,
    MonsterDamageType::Auto,
    MonsterDamageType::Slash,
    MonsterDamageType::Pierce,
    MonsterDamageType::Bludgeon,
    MonsterDamageType::Cold,
    MonsterDamageType::Fire,
    MonsterDamageType::Acid,
    MonsterDamageType::Electric,
    MonsterDamageType::VoidBasic,
    MonsterDamageType::Prismatic,
    MonsterDamageType::Random,
    MonsterDamageType::DrainAuto,
];

const DEBUFFS: [MonsterActionFlags; 10] = [
    MonsterActionFlags::IMPERIL,
    MonsterActionFlags::YIELD,
    MonsterActionFlags::FESTER,
    MonsterActionFlags::BROADSIDE,
    MonsterActionFlags::GRAVITY_WELL,
    MonsterActionFlags::WEAKENING_CURSE,
    MonsterActionFlags::FESTERING_CURSE,
    MonsterActionFlags::CORRUPTION,
    MonsterActionFlags::DESTRUCTIVE_CURSE,
    MonsterActionFlags::CORROSION,
];

fn actions(dice: &mut Dice, items: &[EquipmentItem], favourite: usize) -> MonsterRuleActions {
    let mut flags = MonsterActionFlags::NONE;
    if !dice.once_in(8) {
        flags |= MonsterActionFlags::ATTACK;
    }
    for (flag, times) in [
        (MonsterActionFlags::STREAK, 3),
        (MonsterActionFlags::RING, 6),
    ] {
        if dice.once_in(times) {
            flags |= flag;
        }
    }
    if !dice.once_in(3) {
        flags |= MonsterActionFlags::VULNERABILITY;
    }
    for _ in 0..dice.below(3) {
        flags |= dice.pick(&DEBUFFS);
    }
    let mut actions = MonsterRuleActions {
        flags,
        priority: if dice.once_in(15) { -1 } else { 1 },
        damage_type: if dice.once_in(2) {
            element::resolve(0, 0, ELEMENTS[favourite].0)
        } else {
            dice.pick(&DAMAGES)
        },
        extra_vulnerability: if dice.once_in(4) {
            dice.pick(&DAMAGES[..9])
        } else {
            MonsterDamageType::None
        },
        secondary_equip_raw: dice.pick(&[
            secondary_equip::AUTO,
            secondary_equip::AUTO_SHIELD,
            secondary_equip::NONE,
        ]),
        ..MonsterRuleActions::default()
    };
    if dice.once_in(10) {
        actions.set_weapon_mode(weapon_to_use::NONE);
    } else if dice.once_in(4) && !items.is_empty() {
        let item = dice.pick(items);
        if is_weapon(&item) {
            actions.set_weapon(item.object_id, item.name);
        }
    }
    actions
}

fn settings(dice: &mut Dice, items: &[EquipmentItem], favourite: usize) -> CombatSettings {
    let mut settings = CombatSettings {
        maximum_range: dice.pick(&[4.5, 12.0, 30.0]),
        minimum_range: dice.pick(&[0.0, 0.0, 0.0, 2.0]),
        scan_interval_seconds: 0.05,
        switch_wands_to_debuff: dice.once_in(3),
        weapon_by_damage: dice.once_in(2),
        allow_debuff_fallback: dice.once_in(3),
        use_projectile_awareness: dice.once_in(2),
        use_arcs: dice.pick(&[UseArcsMode::NO, UseArcsMode::YES, UseArcsMode::AT_RANGE]),
        debuff_selection_method: dice.pick(&[
            DebuffSelectionMethod::SKILL,
            DebuffSelectionMethod::SPELL_LEVEL,
        ]),
        delete_ghost_monsters_by_health_tracker: false,
        monster_facts: mosstank_settings::monster::MonsterFactTable::new(database()),
        ..CombatSettings::default()
    };
    // The Items page: most of the pack, in any order.
    let mut listed: Vec<&EquipmentItem> = Vec::new();
    for item in items {
        if item.valid_locations != AMMUNITION_SLOT && !dice.once_in(5) {
            listed.insert(dice.below(listed.len() + 1), item);
        }
    }
    for item in listed {
        if item.valid_locations == MAIN_HAND && !is_weapon(item) {
            settings.consumable_names.insert(item.name.clone());
            continue;
        }
        settings.combat_item_object_ids.insert(item.object_id);
        settings.combat_item_order_ids.push(item.object_id);
        settings.combat_item_order.push(item.name.clone());
        settings.combat_item_names.insert(item.name.clone());
    }
    // Without any id a profile lists its items by name.
    settings.combat_item_object_ids.insert(1);
    settings.rules.clear();
    let specs = [
        "Black Rabbit",
        "species==Rabbit",
        "species==Olthoi && range<10",
        "range<6",
        "range>20",
        "typeid==700",
    ];
    for _ in 0..dice.below(4) {
        let spec = dice.pick(&specs);
        settings
            .rules
            .push(rule_with(spec, actions(dice, items, favourite)));
    }
    let at = dice.below(settings.rules.len() + 1);
    let default = rule_with("DEFAULT", actions(dice, items, favourite));
    settings.rules.insert(at, default);
    settings
}

/// The pack as the inventory lists it, some items with a debuff of their
/// own.
fn inventory(dice: &mut Dice, items: &[EquipmentItem]) -> Vec<InventoryItem> {
    let debuffs = [1327, 1108, 1065, 285];
    items
        .iter()
        .map(|item| {
            let spell = if dice.once_in(6) {
                dice.pick(&debuffs)
            } else {
                0
            };
            InventoryItem {
                object_id: item.object_id,
                name: item.name.clone(),
                item_type: item.item_type,
                container_id: 1,
                stack_size: item.stack_size,
                combat_use: i32::from(item.combat_use),
                damage_type: item.damage_type,
                spell_id: if item.item_type == 0x8000 { spell } else { 0 },
                appraised_spell_ids: (spell != 0 && item.item_type == 0x1)
                    .then_some(spell)
                    .into_iter()
                    .collect(),
                item_spellcraft: dice.pick(&[100, 500]),
                ..InventoryItem::default()
            }
        })
        .collect()
}

/// A crafting that can make some ammunition.
#[derive(Default)]
struct Bench {
    makes: HashSet<String>,
    planned: Vec<String>,
    made: Vec<String>,
}

impl AmmunitionCrafting for Bench {
    fn resolve(
        &mut self,
        _: &mut dyn Automation,
        _: &CombatSettings,
        name: &str,
        _: i32,
    ) -> Option<u32> {
        self.makes.contains(name).then(|| {
            self.planned.push(name.to_owned());
            u32::try_from(self.planned.len() - 1).unwrap()
        })
    }

    fn can_make(&self, _: &mut dyn Automation, _: &CombatSettings, name: &str, _: i32) -> bool {
        self.makes.contains(name)
    }

    fn was_asked(&mut self, _: &mut dyn Automation) {}

    fn request(&mut self, _: &mut dyn Automation, _: &CombatSettings, plan: u32) -> bool {
        let name = self.planned[usize::try_from(plan).unwrap()].clone();
        self.made.push(name);
        true
    }
}

struct Case {
    fight: Fight,
    bench: Bench,
}

fn case(seed: u64) -> Case {
    let dice = &mut Dice::new(seed);
    let favourite = dice.below(ELEMENTS.len());
    let items = pack(dice, favourite);
    let settings = settings(dice, &items, favourite);
    let (name, species_id, word) = dice.pick(&[
        ("Black Rabbit", 25, "Rabbit"),
        ("Olthoi Slasher", 1, "Olthoi"),
        ("Magma Golem", 13, "Golem"),
    ]);
    let distance = dice.pick(&[1.0, 4.0, 8.0, 15.0, 25.0, 60.0]);
    let mut monster = target(MONSTER, name, distance, 0.0);
    monster.species_id = species_id;
    word.clone_into(&mut monster.species_name);
    monster.weenie_class_id = dice.pick(&[700, 701]);
    let (debuffs, attacks) = spellbook(dice);
    let phial = mosstank_combat::testing::in_debuff_line(SpellInfo {
        is_debuff: true,
        is_offensive: true,
        duration_seconds: 60.0,
        ..common::spell(1323, "Imperil Other I")
    });
    let mut lookup = mosstank_combat::testing::debuff_spells();
    lookup.push(phial);
    let surface = FakeAutomation {
        combat_snapshot: peaceful(),
        targets: vec![monster],
        known_attack_spells: attacks,
        known_combat_spells: debuffs,
        spell_lookup: lookup,
        item_entries: inventory(dice, &items),
        equipment_items: items,
        character_skills: skills(dice),
        ..FakeAutomation::default()
    };
    let mut fight = Fight::with_game_info(surface, settings, database());
    for item in fight.surface.equipment_items.clone() {
        let damage = dice.pick(&[0, 40, 50, 60]);
        if is_weapon(&item) && damage != 0 {
            appraise(&mut fight, item.object_id, damage);
        }
    }
    let makes = ELEMENTS
        .iter()
        .filter(|_| dice.once_in(8))
        .map(|line| format!("{} Arrow", line.3))
        .collect();
    let bench = Bench {
        makes,
        ..Bench::default()
    };
    Case { fight, bench }
}

fn appraise(fight: &mut Fight, id: u32, damage: i32) {
    let properties = ItemProperties {
        weapon: Some(WeaponProfile {
            weapon_skill: 44,
            damage,
            ..WeaponProfile::default()
        }),
        ..ItemProperties::default()
    };
    let kind = ObjectChangeKind::IdentReceived;
    fight
        .surface
        .assessments
        .insert(id, (properties, Vec::new()));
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

// ── What is said and what is done ───────────────────────────────────────

/// How it ends.
#[derive(Debug, Clone, PartialEq)]
enum End {
    /// Nothing more is done to the monster.
    Nothing,
    /// The macro stops and asks for a wand.
    NoWand,
    /// A swing or a shot: the weapon, what is in a launcher's quiver, and
    /// the element.
    Swing(u32, Option<String>, MonsterDamageType),
    /// A spell, by name, with this wand.
    Cast(String, u32),
    /// It goes on and on without an attack.
    Restless,
    /// Not told.
    Untold,
}

/// A fight with one monster.
#[derive(Debug, Clone, PartialEq)]
struct Course {
    /// The rule's place; none when the monster is not taken up.
    rule: Option<usize>,
    /// The debuffs: the spell, and the item it is cast from or 0.
    debuffs: Vec<(u32, u32)>,
    end: End,
}

fn element_in(quiver: Option<&EquipmentItem>) -> MonsterDamageType {
    match quiver {
        Some(stack) if stack.name.starts_with("Prismatic") => MonsterDamageType::Prismatic,
        Some(stack) => element::resolve(0, 0, stack.damage_type),
        None => MonsterDamageType::None,
    }
}

/// What the world does between two turns: the ammunition made arrives, and
/// the inventory shows what is worn as the equipment does.
fn settle(fight: &mut Fight, bench: &mut Bench) {
    let surface = &mut fight.surface;
    for name in bench.made.drain(..) {
        let made = ELEMENTS.iter().find(|line| name.starts_with(line.3));
        let object_id = 0x9000_0000 + u32::try_from(surface.item_entries.len()).unwrap();
        surface.equipment_items.push(EquipmentItem {
            object_id,
            ..ammunition(&name, made.map_or(0, |line| line.0))
        });
        surface.item_entries.push(InventoryItem {
            object_id,
            name,
            item_type: 0x100,
            container_id: 1,
            stack_size: 50,
            combat_use: 3,
            ..InventoryItem::default()
        });
    }
    for entry in &mut surface.item_entries {
        entry.equipped_location = surface
            .equipment_items
            .iter()
            .find(|item| item.object_id == entry.object_id)
            .map_or(0, |item| item.equipped_location);
    }
}

/// The attack just made with a weapon.
fn swing(surface: &FakeAutomation) -> End {
    let at = |slot: u32| {
        surface
            .equipment_items
            .iter()
            .find(|item| item.equipped_location == slot)
    };
    let held = at(MAIN_HAND).expect("a swing with a weapon");
    if launcher_type(held) == 0 {
        let own = element::resolve(
            held.imbued_effect,
            held.resistance_cleaving,
            held.damage_type,
        );
        return End::Swing(held.object_id, None, own);
    }
    let quiver = at(AMMUNITION_SLOT);
    let name = quiver.map(|stack| stack.name.clone());
    End::Swing(held.object_id, name, element_in(quiver))
}

/// Fights the monster until the first attack, or until nothing happens any
/// more.
fn fought(case: &mut Case) -> Course {
    const NO_WEAPON: &str = "No weapon in the profile's item list can be used";
    let Case { fight, bench } = case;
    let mut course = Course {
        rule: None,
        debuffs: Vec::new(),
        end: End::Nothing,
    };
    fight.toggle();
    let mut seen = (0, 0, 0, 0);
    let mut still = 0;
    for tick in 0.. {
        if still >= 40 {
            // As it does at once when nothing can be fought with.
            let posted = &fight.surface.posted_system_messages;
            if posted.iter().any(|line| line.contains(NO_WEAPON)) {
                course.rule = fight.settings.resolve_rule(&fight.surface.targets[0]).index;
            }
            break;
        }
        if tick == 400 {
            course.end = End::Restless;
            break;
        }
        settle(fight, bench);
        let gate = fight.controller.gate();
        gate.borrow_mut().advance_pass(&mut fight.surface, 0.25);
        let mut turn = CombatTurn {
            automation: &mut fight.surface,
            settings: &mut fight.settings,
            vitals: &fight.vitals,
            crafting: Some(&mut *bench),
        };
        fight.controller.on_tick(&mut turn, 0.25);
        course.rule = fight.controller.target_rule_index().or(course.rule);

        let surface = &mut fight.surface;
        let posted = &surface.posted_system_messages;
        if posted.iter().any(|line| line.contains(NO_WAND_NOTICE)) {
            // The stop lets go of the monster in the same turn.
            course.rule = fight.settings.resolve_rule(&surface.targets[0]).index;
            course.end = End::NoWand;
            return course;
        }
        let hand = surface
            .equipment_items
            .iter()
            .find(|item| item.equipped_location == MAIN_HAND)
            .map_or(0, |item| item.object_id);
        let now = (
            surface.cast_spell_ids.len(),
            surface.apply_count,
            surface.begin_count,
            surface.call_log.len() + bench.planned.len(),
        );
        let last = std::mem::replace(&mut seen, now);
        still = if now == last { still + 1 } else { 0 };

        // An attack ends it; a debuff the server answers at once.
        let debuff = if now.0 > last.0 {
            let spell_id = *surface.cast_spell_ids.last().unwrap();
            if !fight.controller.learned_debuff_cast_in_flight() {
                let spell = surface.spells().try_get(spell_id).unwrap();
                course.end = End::Cast(spell.name, hand);
                return course;
            }
            surface.last_cast_completion = CastCompletion {
                revision: surface.last_cast_completion.revision + 1,
                spell_id,
                target_id: MONSTER,
                weenie_error: 0,
            };
            (spell_id, 0)
        } else if now.1 > last.1 || now.2 > last.2 {
            if !fight.controller.has_pending_item_debuff() {
                course.end = swing(surface);
                return course;
            }
            let entries = &surface.item_entries;
            let item = entries.iter().find(|item| item.object_id == hand).unwrap();
            let own = item.appraised_spell_ids.first().copied();
            let spell_id = match item.spell_id {
                0 => own.unwrap_or(1323),
                cast => cast,
            };
            (spell_id, hand)
        } else {
            continue;
        };
        let spell = surface.spells().try_get(debuff.0).unwrap();
        let sequence = surface.chat_messages.last().map_or(0, |line| line.sequence) + 1;
        surface.chat_messages = vec![ChatLine {
            sequence,
            text: format!("You cast {} on {}", spell.name, surface.targets[0].name),
            log_text_type: log_text_type::MAGIC,
            ..ChatLine::default()
        }];
        if !course.debuffs.contains(&debuff) {
            course.debuffs.push(debuff);
        }
    }
    course
}

/// What is said before the fight. The monster is then put where the fight is
/// said to take it up.
fn foreseen(case: &mut Case) -> Course {
    use mosstank_combat::controller::{
        ForeseenAmmunition, ForeseenAttack, ForeseenSpell, Look, Reach,
    };
    use mosstank_settings::monster::PatternCache;
    let Case { fight, bench } = case;
    settle(fight, bench);
    fight.controller.warm_spell_catalogs(&mut fight.surface);
    let monster = fight.surface.targets[0].clone();
    let met = fight
        .controller
        .meet(&fight.settings, &monster, &PatternCache::default());
    let distance = f64::from(monster.distance);
    let in_reach =
        (fight.settings.minimum_range..=fight.settings.maximum_range).contains(&distance);
    assert_eq!(met.reach == Reach::InReach, in_reach, "{:?}", met.reach);
    fight.surface.targets[0] = met.target.clone();
    let mut course = Course {
        rule: None,
        debuffs: Vec::new(),
        end: End::Nothing,
    };
    let actions = met.rule.actions();
    if actions.priority < 0 {
        return course;
    }
    let mut look = Look {
        automation: &mut fight.surface,
        settings: &fight.settings,
        crafting: Some(&*bench),
    };
    let seen = fight
        .controller
        .foresee(&mut look, actions, &met.target)
        .expect("the spells are sorted");
    course.debuffs = seen
        .debuffs
        .iter()
        .map(|source| (source.spell.spell_id, source.item_object_id))
        .collect();
    let has_nothing_to_do = course.debuffs.is_empty() && seen.attack == ForeseenAttack::None;
    course.rule = met.rule.index.filter(|_| !has_nothing_to_do);
    course.end = match seen.attack {
        ForeseenAttack::None | ForeseenAttack::NoWeapon => End::Nothing,
        ForeseenAttack::NoWand { .. } => End::NoWand,
        ForeseenAttack::With {
            weapon,
            element,
            ammunition,
            spell,
            ..
        } => {
            let weapon = weapon.map_or(0, |item| item.object_id);
            let quiver = match ammunition {
                None => None,
                Some(ForeseenAmmunition::Carried(name) | ForeseenAmmunition::Made(name)) => {
                    Some(name)
                }
                Some(
                    ForeseenAmmunition::Missing { quiver, .. }
                    | ForeseenAmmunition::NoDatabase { quiver },
                ) => quiver,
            };
            match spell {
                None => End::Swing(weapon, quiver, element),
                Some(ForeseenSpell::Cast(name)) => End::Cast(name, weapon),
                Some(ForeseenSpell::Unusable(_)) => End::Nothing,
                Some(ForeseenSpell::SettledInTheFight) => End::Untold,
            }
        }
    };
    course
}

// ── The comparison ──────────────────────────────────────────────────────

#[test]
fn the_fight_does_what_it_is_foreseen_to_do() {
    let mut wrong = Vec::new();
    let mut ends = [0; 5];
    let mut with_debuffs = 0;
    for seed in 1..=CASES {
        let mut case = case(seed);
        let said = foreseen(&mut case);
        let mut done = fought(&mut case);
        ends[match said.end {
            End::Nothing => 0,
            End::NoWand => 1,
            End::Swing(_, None, _) => 2,
            End::Swing(..) => 3,
            End::Cast(..) | End::Untold | End::Restless => 4,
        }] += 1;
        with_debuffs += usize::from(!said.debuffs.is_empty());
        let rolls_vulnerabilities = |rule: usize| {
            let actions = case.fight.settings.rules[rule].actions();
            actions.damage_type == MonsterDamageType::Random
                && actions.flags.intersects(MonsterActionFlags::VULNERABILITY)
        };
        if done.rule.is_some_and(rolls_vulnerabilities) {
            assert_eq!(said.rule, done.rule, "seed {seed}");
            continue;
        }
        if said.end == End::Untold {
            done.end = End::Untold;
        }
        if said != done {
            wrong.push(format!("seed {seed}:\n  said {said:?}\n  done {done:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {CASES} fights went otherwise, the first of them:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(12)].join("\n")
    );
    // Every kind of fight came up often enough to say something.
    assert!(ends.iter().all(|count| *count > 25), "{ends:?}");
    assert!(with_debuffs > 250, "{with_debuffs}");
}
