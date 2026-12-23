//! The Items, Consumables and Buffs pages and the buff picker window, and
//! the item admission behind their Add buttons (`MossTankPanel`'s item
//! editors, `MossTankPanel.ItemAdmission`, `ItemEnchantDefaults`).

use ac_plugin_abi::items::{InventoryItem, ItemResult, ItemStatus};
use ac_plugin_abi::ui::UiValue;
use ac_plugin_abi::world::{ItemProperties, ObjectClass};
use mosstank_automation::Automation;
use mosstank_buffs::buff_rule::is_melee_attack_buff;
use mosstank_combat::pets::is_pet_device;
use mosstank_loot::crafting::{ALL_PEAS, classify, classify_name};
use mosstank_settings::items::item_use_specifiers;
use mosstank_settings::model::{AssistItem, BuffItemEnchantRow, ConsumableCategory};

use super::{Arg, b, clamp_row, f, follow_row, i, row, t, tl};
use mosstank_meta::scheduler::MacroLogChannel;

use crate::tank::TankCx;

/// An Items row's name, as the page's text; a theme with colours of its own
/// has its text colour instead.
const ITEM_NAME_COLOR: u32 = 0x00E8_DEC3;
/// An Items row's name when the item is kept without buffs.
const NO_BUFFS_ITEM_NAME_COLOR: u32 = 0x00FF_0000;
/// The Hands cell of a summoning essence's row.
const PET_HANDS: &str = "Pet";
/// The int property holding where an item may be wielded.
const VALID_LOCATIONS_PROPERTY: u32 = 9;
/// The `MaterialType` int property.
const MATERIAL_TYPE_PROPERTY: u32 = 131;
/// How the excluded scarab list is joined (`ExcludedComponentDelimiter`).
const EXCLUDED_COMPONENT_DELIMITER: &str = "; ";

/// Where an item is worn, by kind (`ItemEnchantDefaults`).
const MELEE_WEAPON: u32 = 0x0010_0000;
const SHIELD: u32 = 0x0020_0000;
const MISSILE_WEAPON: u32 = 0x0040_0000;
const WAND: u32 = 0x0100_0000;
const TWO_HANDED: u32 = 0x0200_0000;

const MELEE_AURAS: [&str; 4] = [
    "Aura of Defender Self I",
    "Aura of Blood Drinker Self I",
    "Aura of Swift Killer Self I",
    "Aura of Heart Seeker Self I",
];
const MISSILE_AURAS: [&str; 3] = [
    "Aura of Defender Self I",
    "Aura of Blood Drinker Self I",
    "Aura of Swift Killer Self I",
];
const WAND_AURAS: [&str; 3] = [
    "Aura of Defender Self I",
    "Aura of Hermetic Link Self I",
    "Aura of Spirit Drinker Self I",
];
/// The banes in the damage element order, then Impenetrability.
const SHIELD_BANES: [&str; 8] = [
    "Piercing Bane I",
    "Bludgeon Bane I",
    "Blade Bane I",
    "Acid Bane I",
    "Lightning Bane I",
    "Frost Bane I",
    "Flame Bane I",
    "Impenetrability I",
];

/// The defaults an item worn in `valid_locations` gets (`DefaultsFor`).
fn defaults_for(valid_locations: u32) -> &'static [&'static str] {
    match valid_locations {
        MELEE_WEAPON | TWO_HANDED => &MELEE_AURAS,
        MISSILE_WEAPON => &MISSILE_AURAS,
        WAND => &WAND_AURAS,
        SHIELD => &SHIELD_BANES,
        _ => &[],
    }
}

/// `ItemEnchantDefaults.IsProfileEligible`.
fn is_profile_eligible(item: &InventoryItem, pet_device: bool) -> bool {
    pet_device || !defaults_for(item.valid_locations).is_empty()
}

/// `ItemEnchantDefaults.Rows`: a pet device and a no-buffs item have none.
fn default_rows(item: &InventoryItem, no_buffs: bool, pet_device: bool) -> &'static [&'static str] {
    if pet_device || no_buffs {
        &[]
    } else {
        defaults_for(item.valid_locations)
    }
}

/// What the Items page lists an item for, in words.
fn item_purpose(item: &InventoryItem) -> &'static str {
    if is_pet_device(item) {
        return "pet essence";
    }
    match item.valid_locations {
        MELEE_WEAPON => "melee weapon",
        TWO_HANDED => "two-handed weapon",
        MISSILE_WEAPON => "missile weapon",
        WAND => "wand",
        SHIELD => "shield",
        _ => "item",
    }
}

/// What the Consumables page lists an item for, in words.
fn consumable_purpose(category: ConsumableCategory) -> &'static str {
    use ConsumableCategory as C;
    match category {
        C::Other => "consumable",
        C::HealthKit => "healing kit",
        C::HealthFood => "health food",
        C::StaminaKit => "stamina kit",
        C::StaminaFood => "stamina food",
        C::ManaKit => "mana kit",
        C::ManaFood => "mana food",
        C::Pea | C::AllPeas => "peas to split",
        C::Lockpick => "lockpick",
        C::ManaStone => "mana stone",
        C::ManaSource => "mana for worn items",
        C::Grenade => "grenade",
        C::SplitComponent => "spell component",
        C::BuffConsumable => "buff",
    }
}

/// Whether the Items page takes an item; the Consumables page may take any
/// other.
fn is_for_items_page(item: &InventoryItem) -> bool {
    is_profile_eligible(item, is_pet_device(item))
        && !(item.valid_locations == MISSILE_WEAPON && item.ammo_type == 0)
}

/// The Items and Consumables pages' rows as last built
/// (`RefreshItemEditors`).
#[derive(Debug, Clone, Default)]
pub(crate) struct ItemRows {
    /// One row per profiled item: its name, with " (NO BUFFS)" when the
    /// item is kept without buffs.
    pub(crate) rows: Vec<String>,
    /// Each row's name alone.
    pub(crate) names: Vec<String>,
    /// Each row's name as the page shows it (its material in front),
    /// without the " (NO BUFFS)" mark; none for an item the character does
    /// not hold.
    pub(crate) held_names: Vec<Option<String>>,
    /// Each row's name colour.
    pub(crate) name_colors: Vec<u32>,
    /// Each row's item; none for an item the profile lists by name alone.
    pub(crate) object_ids: Vec<Option<u32>>,
    /// Each row's Hands cell (empty where the page shows none).
    pub(crate) hands: Vec<String>,
    /// The gems and food first, then the other consumables.
    pub(crate) consumables: Vec<String>,
    /// What each of those rows is.
    consumable_rows: Vec<ConsumableRow>,
    pub(crate) excluded_components: Vec<String>,
    pub(crate) excluded_component_icons: Vec<u32>,
}

/// A row of the Consumables page, which shows two of the profile's lists: a
/// name can be in both.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ConsumableRow {
    name: String,
    /// Of the gems and food, not of the other consumables.
    gem: bool,
}

/// What tells the Items rows apart: an item's id, whatever it is called now,
/// or its name where the profile lists it by that alone.
fn item_keys<'a>(object_ids: &[Option<u32>], names: &'a [String]) -> Vec<(Option<u32>, &'a str)> {
    let rows = object_ids.iter().zip(names);
    rows.map(|(id, name)| (*id, if id.is_some() { "" } else { name.as_str() }))
        .collect()
}

/// An item the profile lists, on either page.
#[derive(Debug, Clone)]
pub(crate) struct ListedItem {
    /// None for one listed by name that the character does not carry.
    pub(crate) object_id: Option<u32>,
    pub(crate) name: String,
    /// What it is listed for, in words.
    pub(crate) purpose: String,
    pub(crate) carried: bool,
}

/// The Items page as one build makes it.
#[derive(Debug, Default)]
struct ItemPage {
    rows: Vec<String>,
    names: Vec<String>,
    held_names: Vec<Option<String>>,
    colors: Vec<u32>,
    object_ids: Vec<Option<u32>>,
    hands: Vec<String>,
}

/// An item add waiting for its appraisal (`PendingProfileAddition`).
#[derive(Debug, Clone)]
struct PendingAddition {
    object_id: u32,
    consumable: bool,
    no_buffs: bool,
    profile: String,
    elapsed: f64,
}

/// What the item admission keeps between frames
/// (`MossTankPanel.ItemAdmission`).
#[derive(Debug, Clone, Default)]
pub(crate) struct ItemAdmission {
    pending: Option<PendingAddition>,
    /// How the last add ended, and of what: done, or why not.
    outcome: Option<(u32, Result<(), String>)>,
    retries: Vec<(u32, f64)>,
    notes: Vec<(u32, String)>,
    time: f64,
    next_assessment: f64,
    next_scan: f64,
}

impl ItemAdmission {
    /// Forgets the waiting add of `object_id`.
    pub(crate) fn give_up(&mut self, object_id: u32) {
        self.pending
            .take_if(|pending| pending.object_id == object_id);
    }

    fn retry_at(&self, object_id: u32) -> Option<f64> {
        self.retries
            .iter()
            .find(|(id, _)| *id == object_id)
            .map(|(_, at)| *at)
    }

    fn set_retry(&mut self, object_id: u32, at: f64) {
        self.retries.retain(|(id, _)| *id != object_id);
        self.retries.push((object_id, at));
    }
}

/// `ProfileText`: a heading and up to eight names, alphabetically.
fn profile_text(heading: &str, names: &mosstank_dotnet::collections::OrdinalStringSet) -> String {
    let mut entries: Vec<&String> = names.iter().collect();
    entries.sort_by(|a, b| mosstank_dotnet::text::ordinal::compare(a, b));
    entries.truncate(8);
    if entries.is_empty() {
        format!("{heading}: [None]")
    } else {
        let joined: Vec<&str> = entries.iter().map(|name| name.as_str()).collect();
        format!("{heading}: {}", joined.join("  |  "))
    }
}

/// `ParseExcludedComponents`.
fn parse_excluded_components(setting: &str) -> Vec<String> {
    if mosstank_dotnet::text::casing::is_white_space_only(setting) {
        return Vec::new();
    }
    setting
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect()
}

fn int_property(properties: &ItemProperties, id: u32) -> Option<i32> {
    properties.int(id)
}

fn float_property(properties: &ItemProperties, id: u32) -> Option<f64> {
    properties
        .floats
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, value)| *value)
}

/// `ProfileItemAdmission.TryConsumable`: what kind of consumable an
/// assessed item is, if it is one the Consumables page takes.
fn try_consumable(
    item: &InventoryItem,
    properties: &ItemProperties,
    automation: &mut dyn Automation,
) -> Option<ConsumableCategory> {
    let kind = item.object_class;
    if matches!(
        kind,
        ObjectClass::Food | ObjectClass::Gem | ObjectClass::HealingKit | ObjectClass::ManaStone
    ) {
        if kind == ObjectClass::ManaStone {
            #[allow(clippy::float_cmp)]
            let category = if float_property(properties, 137).unwrap_or(0.0) != 1.0 {
                ConsumableCategory::ManaStone
            } else if int_property(properties, 108).unwrap_or(-1) <= 0
                && int_property(properties, 107).unwrap_or(0) > 0
            {
                ConsumableCategory::ManaSource
            } else {
                ConsumableCategory::Other
            };
            return (category != ConsumableCategory::Other).then_some(category);
        }
        if kind == ObjectClass::HealingKit {
            return Some(classify(item));
        }
        let category = match item.booster_vital {
            2 => ConsumableCategory::HealthFood,
            4 => ConsumableCategory::StaminaFood,
            6 => ConsumableCategory::ManaFood,
            _ => ConsumableCategory::Other,
        };
        if category != ConsumableCategory::Other {
            return Some(category);
        }
        return try_buff(item, automation);
    }
    let category =
        if kind == ObjectClass::MissileWeapon && item.ammo_type == 0 && item.name.contains("Phial")
        {
            ConsumableCategory::Grenade
        } else if kind == ObjectClass::SpellComponent && !item.name.ends_with(" Pea") {
            ConsumableCategory::SplitComponent
        } else if kind == ObjectClass::Lockpick {
            ConsumableCategory::Lockpick
        } else if kind == ObjectClass::Misc {
            return try_buff(item, automation);
        } else {
            ConsumableCategory::Other
        };
    (category != ConsumableCategory::Other).then_some(category)
}

/// `TryBuff`: an item whose spell lasts five minutes or more is a buff
/// consumable, unless its spell is an item enchantment (school 32): the
/// client cannot see an enchantment on an item, so whether it is on could
/// never be told. The one exception is the melee attack buff the server
/// puts on the character instead (divergence BUFF-6).
fn try_buff(item: &InventoryItem, automation: &mut dyn Automation) -> Option<ConsumableCategory> {
    let spell_id = *item.appraised_spell_ids.first()?;
    let spell = automation.spells().try_get(spell_id)?;
    if (spell.school == 32 && !is_melee_attack_buff(&spell)) || spell.duration_seconds < 300.0 {
        return None;
    }
    Some(ConsumableCategory::BuffConsumable)
}

/// What a Consumables row shows after a name whose buff only melee
/// attacks use.
const MELEE_ONLY_MARK: &str = " (Melee only)";

pub(super) fn value(cx: &mut TankCx<'_>, name: &str) -> Option<UiValue> {
    let panel = &cx.core.panel;
    let rows = &panel.items;
    match name {
        "ItemRows" | "ItemNameColumn" => tl(rows.rows.clone()),
        "ItemNameColors" => {
            let mut colors = rows.name_colors.clone();
            let pets = cx.pet_name_colors();
            for (color, pet) in colors.iter_mut().zip(pets) {
                if let Some(pet) = pet {
                    *color = pet;
                }
            }
            if let Some(palette) = cx.client.theme().palette {
                let text = super::monster_rules::argb(&palette.text);
                for color in &mut colors {
                    if *color == ITEM_NAME_COLOR {
                        *color = text;
                    }
                }
            }
            Some(UiValue::UintList(colors))
        }
        "ItemHandsColumn" => tl(rows.hands.clone()),
        "SelectedItemRowIndex" => i(panel.selected_item_row),
        "ConsumableRows" => tl(rows.consumables.clone()),
        "SelectedConsumableRowIndex" => i(panel.selected_consumable_row),
        "ExcludedComponentRows" => tl(rows.excluded_components.clone()),
        "ExcludedComponentIcons" => Some(UiValue::UintList(rows.excluded_component_icons.clone())),
        "SelectedExcludedComponentIndex" => i(panel.selected_excluded_component_row),
        "ProfileNotice" => t(panel.profile_notice.clone()),
        "ItemProfileText" => t(profile_text(
            "Weapons / Wands / Shields / Pets",
            &cx.core.settings.combat.combat_item_names,
        )),
        "ConsumableProfileText" => t(profile_text(
            "Gems / Food / Kits / Potions / Charges / Grenades / Lockpicks",
            &cx.core.settings.combat.consumable_names,
        )),
        "RefillWornManaEnabled" => b(cx.core.settings.inventory.refill_worn_mana),
        #[allow(clippy::cast_precision_loss)]
        "RefillWornManaValue" => {
            f(cx.core.settings.inventory.refill_worn_mana_percent as f32 / 100.0)
        }
        "RefillWornManaText" => t(format!(
            "Refill worn mana below {}%",
            cx.core.settings.inventory.refill_worn_mana_percent
        )),
        "ExtraBuffRows" => tl(cx.buff_rows(false)),
        "BlacklistedBuffFamilyRows" => tl(cx.buff_rows(true)),
        "SelectedExtraBuffIndex" => i(cx.selected_buff_row(false)),
        "SelectedBlacklistedBuffIndex" => i(cx.selected_buff_row(true)),
        "BuffPickerVisible" => b(panel.buff_picker_visible),
        "BuffPickerSearchText" => t(panel.buff_picker_search_text.clone()),
        "BuffPickerRows" => tl(cx.buff_picker_rows()),
        "SelectedBuffPickerIndex" => i(panel.selected_buff_picker_row),
        _ => None,
    }
}

/// The selected row of a Buffs list. The list is sorted by name and worked
/// out anew each time it is shown, so the buff is kept beside its number.
#[derive(Debug, Clone, Default)]
pub(crate) struct BuffSelection {
    row: i32,
    /// None until a row is chosen, and on an empty list.
    name: Option<String>,
}

impl BuffSelection {
    fn at(index: i32, rows: &[String]) -> Self {
        let at = clamp_row(index, rows.len());
        Self {
            row: at,
            name: row(at, rows.len()).map(|at| rows[at].clone()),
        }
    }

    /// The buff's row, or, with it gone, the one in its place.
    fn row_in(&self, rows: &[String]) -> i32 {
        rows.iter()
            .position(|name| Some(name) == self.name.as_ref())
            .and_then(|at| i32::try_from(at).ok())
            .unwrap_or_else(|| clamp_row(self.row, rows.len()))
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn act(cx: &mut TankCx<'_>, name: &str, arg: &Arg) -> bool {
    match name {
        "AddSelectedItem" => cx.begin_profile_item_addition(false, false),
        "AddSelectedItemNoBuffs" => cx.begin_profile_item_addition(false, true),
        "AddMySummons" => cx.add_my_summons(),
        "AddSelectedConsumable" => cx.begin_profile_item_addition(true, false),
        "AddAllPeas" => cx.add_all_peas(),
        "SelectItemRow" => cx.select_item_row(arg.int()),
        "SelectConsumableRow" => {
            let count = cx.core.panel.items.consumables.len();
            cx.core.panel.selected_consumable_row = clamp_row(arg.int(), count);
        }
        "RemoveSelectedItem" => {
            let count = cx.core.panel.items.object_ids.len();
            if count == 0 {
                cx.announce_profile_notice("The Items profile is empty.");
                return true;
            }
            let selected = clamp_row(cx.core.panel.selected_item_row, count);
            cx.delete_item_row_at(selected);
        }
        "RemoveSelectedConsumable" => {
            let count = cx.core.panel.items.consumables.len();
            if count == 0 {
                "The Consumables profile is empty.".clone_into(&mut cx.core.panel.profile_notice);
                return true;
            }
            let selected = clamp_row(cx.core.panel.selected_consumable_row, count);
            cx.delete_consumable_row_at(selected);
        }
        "DeleteItemRowAt" => cx.delete_item_row_at(arg.int()),
        "DeleteConsumableRowAt" => cx.delete_consumable_row_at(arg.int()),
        "CycleItemHandsAt" => {
            cx.select_item_row(arg.int());
            cx.cycle_item_hands_at(arg.int());
        }
        "SelectExcludedComponentRow" => {
            let count = cx.core.panel.items.excluded_components.len();
            cx.core.panel.selected_excluded_component_row = clamp_row(arg.int(), count);
        }
        "DeleteExcludedComponentAt" => {
            let mut updated = cx.core.panel.items.excluded_components.clone();
            let Some(at) = row(arg.int(), updated.len()) else {
                return true;
            };
            let removed = updated.remove(at);
            cx.set_excluded_components(&updated);
            cx.core.panel.profile_notice = format!("Removed {removed}.");
            cx.refresh_item_editors();
            cx.core.request_profile_save();
        }
        "AddSelectedComponent" => {
            let Some(item) = cx.selected_inventory_item() else {
                "Select an owned spell component first."
                    .clone_into(&mut cx.core.panel.profile_notice);
                return true;
            };
            let current = cx.core.panel.items.excluded_components.clone();
            if current
                .iter()
                .any(|entry| mosstank_dotnet::text::ordinal::equals_ignore_case(entry, &item.name))
            {
                "That blacklist entry is already in the list."
                    .clone_into(&mut cx.core.panel.profile_notice);
                return true;
            }
            let mut updated = current;
            updated.push(item.name.clone());
            cx.set_excluded_components(&updated);
            cx.core.panel.profile_notice = format!("Added {}.", item.name);
            cx.refresh_item_editors();
            cx.core.request_profile_save();
        }
        "SelectExtraBuffRow" => cx.select_buff_row(false, arg.int()),
        "SelectBlacklistedBuffRow" => cx.select_buff_row(true, arg.int()),
        "DeleteExtraBuffAt" => cx.delete_buff_row(false, arg.int()),
        "DeleteBlacklistedBuffFamilyAt" => cx.delete_buff_row(true, arg.int()),
        "ShowExtraBuffPicker" => cx.show_buff_picker(false),
        "ShowBlacklistedBuffPicker" => cx.show_buff_picker(true),
        "SetBuffPickerSearchText" => {
            arg.text()
                .clone_into(&mut cx.core.panel.buff_picker_search_text);
        }
        "SelectBuffPickerRow" => cx.core.panel.selected_buff_picker_row = arg.int(),
        "PickBuffAt" => cx.pick_buff_at(arg.int()),
        "HideBuffPicker" => cx.core.panel.buff_picker_visible = false,
        "ToggleRefillWornMana" => {
            let inventory = &mut cx.core.settings.inventory;
            inventory.refill_worn_mana = !inventory.refill_worn_mana;
            cx.core.item_mana.reset();
            cx.core.request_profile_save();
        }
        "SetRefillWornMana" => {
            #[allow(clippy::cast_possible_truncation)]
            let percent = (arg.float() * 100.0).round() as i32;
            cx.core.settings.inventory.refill_worn_mana_percent = percent.clamp(0, 99);
            cx.core.request_profile_save();
        }
        _ => return false,
    }
    true
}

impl TankCx<'_> {
    /// `RefreshItemEditors`: the consumables' kinds, then every row of the
    /// Items and Consumables pages. The selections stay on their rows.
    pub(crate) fn refresh_item_editors(&mut self) {
        self.refresh_consumable_categories();
        let owned = self.client.rules().owned_items_shared();
        let page = self.item_rows(&owned);
        let consumable_rows = self.consumable_rows();
        let consumables = self.shown_consumable_rows(&consumable_rows, &owned);
        let excluded =
            parse_excluded_components(&self.core.settings.buffs.blacklisted_spell_components);
        let icons: Vec<u32> = excluded
            .iter()
            .map(|name| {
                owned
                    .iter()
                    .find(|item| {
                        mosstank_dotnet::text::ordinal::equals_ignore_case(&item.name, name)
                    })
                    .map_or(0, |item| item.icon_id)
            })
            .collect();
        let panel = &mut self.core.panel;
        let before = &panel.items;
        panel.selected_item_row = follow_row(
            panel.selected_item_row,
            &item_keys(&before.object_ids, &before.names),
            &item_keys(&page.object_ids, &page.names),
        );
        panel.selected_consumable_row = follow_row(
            panel.selected_consumable_row,
            &before.consumable_rows,
            &consumable_rows,
        );
        panel.selected_excluded_component_row = follow_row(
            panel.selected_excluded_component_row,
            &before.excluded_components,
            &excluded,
        );
        panel.items = ItemRows {
            rows: page.rows,
            names: page.names,
            held_names: page.held_names,
            name_colors: page.colors,
            object_ids: page.object_ids,
            hands: page.hands,
            consumables,
            consumable_rows,
            excluded_components: excluded,
            excluded_component_icons: icons,
        };
        panel.item_weapons.rows_changed();
        panel.items_dirty = false;
    }

    /// The Items page: one row per profiled item, in the order the profile
    /// first names each, never the "any item" entry or the character
    /// itself. The first spell the profile gives an item decides whether it
    /// is kept without buffs. A profile that lists its items by name alone
    /// has them used by name, so they stay listed where they can be removed.
    fn item_rows(&mut self, owned: &[InventoryItem]) -> ItemPage {
        let character_id = self.client.rules().character().id;
        let order = self.core.settings.combat.combat_item_order_ids.clone();
        let mut page = ItemPage::default();
        let mut listed: Vec<u32> = Vec::new();
        for object_id in order {
            if object_id == u32::MAX
                || (character_id != 0 && object_id == character_id)
                || listed.contains(&object_id)
            {
                continue;
            }
            listed.push(object_id);
            let held = owned.iter().any(|item| item.object_id == object_id);
            // An essence is never buffed, so its row says nothing of buffs.
            let pet = owned
                .iter()
                .find(|item| item.object_id == object_id)
                .is_some_and(is_pet_device);
            let (name, shown, show_hands) = match self.known_item(owned, object_id) {
                Some((name, valid_locations)) => {
                    self.core
                        .settings
                        .combat
                        .combat_item_names_by_id
                        .insert(object_id, name.clone());
                    // Shown with its material in front ("Silver Acid
                    // Mazule"), as VTank lists it; combat keeps the name.
                    let shown = self.with_material(object_id, &name);
                    (name, shown, valid_locations & MELEE_WEAPON != 0)
                }
                None => {
                    let invalid = format!("<INVALID {}>", object_id.cast_signed());
                    (invalid.clone(), invalid, true)
                }
            };
            let hand = if pet {
                PET_HANDS
            } else if show_hands {
                let uses = item_use_specifiers::uses_for(&self.core.settings.combat, object_id);
                item_use_specifiers::label(uses).unwrap_or_default()
            } else {
                ""
            };
            let no_buffs = self
                .core
                .settings
                .buffs
                .item_enchant_rows
                .iter()
                .find(|row| row.is_profiled_item_row() && row.object_id == Some(object_id))
                .is_some_and(|row| row.spell_id == Some(u32::MAX))
                && !pet;
            page.held_names.push(held.then(|| shown.clone()));
            page.rows.push(if no_buffs {
                format!("{shown} (NO BUFFS)")
            } else {
                shown
            });
            page.names.push(name);
            page.colors.push(if no_buffs {
                NO_BUFFS_ITEM_NAME_COLOR
            } else {
                ITEM_NAME_COLOR
            });
            page.object_ids.push(Some(object_id));
            page.hands.push(hand.to_owned());
        }
        if self.core.settings.combat.combat_item_object_ids.is_empty() {
            let mut names: Vec<String> = self
                .core
                .settings
                .combat
                .combat_item_names
                .iter()
                .cloned()
                .collect();
            names.sort_by(|a, b| mosstank_dotnet::text::ordinal::compare(a, b));
            for name in names {
                page.rows.push(name.clone());
                page.names.push(name);
                page.held_names.push(None);
                page.colors.push(ITEM_NAME_COLOR);
                page.object_ids.push(None);
                page.hands.push(String::new());
            }
        }
        page
    }

    /// `name` with the object's material in front when its properties name
    /// one (property 131), else `name` as it is.
    fn with_material(&mut self, object_id: u32, name: &str) -> String {
        self.client
            .rules()
            .item_properties(object_id)
            .and_then(|properties| properties.int(MATERIAL_TYPE_PROPERTY))
            .and_then(mosstank_data::material::material_name)
            .map_or_else(|| name.to_owned(), |material| format!("{material} {name}"))
    }

    /// An object the client knows: its name and where it may be wielded,
    /// from the inventory when the character holds it, else from the object
    /// table; `None` for an object the client does not know.
    fn known_item(&mut self, owned: &[InventoryItem], object_id: u32) -> Option<(String, u32)> {
        if let Some(item) = owned.iter().find(|item| item.object_id == object_id) {
            return Some((item.name.clone(), item.valid_locations));
        }
        let object = self
            .client
            .rules()
            .object(object_id)
            .filter(|object| object.object_id == object_id)?;
        let valid_locations = self
            .client
            .rules()
            .item_properties(object_id)
            .and_then(|properties| properties.int(VALID_LOCATIONS_PROPERTY))
            .unwrap_or(0);
        Some((object.name, valid_locations.cast_unsigned()))
    }

    /// The Consumables page: the gems and food, then the other consumables
    /// (the profile's own rows in their order, then any added since), each
    /// name once per part.
    fn consumable_rows(&self) -> Vec<ConsumableRow> {
        let mut rows: Vec<ConsumableRow> = Vec::new();
        let mut add = |name: &str, gem: bool| {
            let name = name.to_owned();
            let row = ConsumableRow { name, gem };
            if !rows.contains(&row) {
                rows.push(row);
            }
        };
        for entry in &self.core.settings.buffs.gem_food_items {
            add(&entry.name, true);
        }
        let combat = &self.core.settings.combat;
        for name in combat
            .imported_assist_items
            .iter()
            .map(|item| &item.name)
            .filter(|name| combat.consumable_names.contains(name.as_str()))
            .chain(combat.consumable_names.iter())
        {
            add(name, false);
        }
        rows
    }

    /// The Consumables rows as the page shows them: a name whose buff only
    /// melee attacks use is marked so. The names stored stay as they are.
    fn shown_consumable_rows(
        &mut self,
        rows: &[ConsumableRow],
        owned: &[InventoryItem],
    ) -> Vec<String> {
        let mut rows: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
        for row in &mut rows {
            let spell_id = self
                .core
                .settings
                .buffs
                .gem_food_items
                .iter()
                .find(|entry| entry.name == *row)
                .map(|entry| entry.spell_id)
                .or_else(|| {
                    owned
                        .iter()
                        .find(|item| item.name == *row)
                        .and_then(|item| item.appraised_spell_ids.first().copied())
                });
            let melee_only = spell_id
                .filter(|&spell_id| spell_id != 0)
                .and_then(|spell_id| self.client.rules().spells().try_get(spell_id))
                .is_some_and(|spell| is_melee_attack_buff(&spell));
            if melee_only {
                row.push_str(MELEE_ONLY_MARK);
            }
        }
        rows
    }

    /// `RefreshConsumableCategories`.
    fn refresh_consumable_categories(&mut self) {
        let combat = &mut self.core.settings.combat;
        let stale: Vec<String> = combat
            .consumable_categories
            .keys()
            .filter(|name| !combat.consumable_names.contains(name.as_str()))
            .cloned()
            .collect();
        for name in stale {
            combat.consumable_categories.remove(name.as_str());
        }
        let names: Vec<String> = combat.consumable_names.iter().cloned().collect();
        for name in names {
            if !combat.consumable_categories.contains_key(name.as_str()) {
                let category = classify_name(&name);
                combat.consumable_categories.insert(name, category);
            }
        }
        let owned = self.client.rules().owned_items_shared();
        for item in owned.iter() {
            let combat = &self.core.settings.combat;
            if !combat.consumable_names.contains(item.name.as_str())
                || combat
                    .imported_assist_items
                    .iter()
                    .any(|imported| imported.name == item.name)
            {
                continue;
            }
            let Some(properties) = self.client.rules().item_properties(item.object_id) else {
                continue;
            };
            if let Some(category) = try_consumable(item, &properties, self.client.rules()) {
                self.core
                    .settings
                    .combat
                    .consumable_categories
                    .insert(item.name.clone(), category);
            }
        }
    }

    /// `TryGetSelectedInventoryItem`.
    pub(crate) fn selected_inventory_item(&mut self) -> Option<InventoryItem> {
        let selected = self.client.rules().selected_object().unwrap_or(0);
        if selected == 0 {
            return None;
        }
        self.client
            .rules()
            .owned_items_shared()
            .iter()
            .find(|item| item.object_id == selected)
            .cloned()
    }

    /// `AnnounceProfileNotice`: the Items page has no notice line, so a
    /// refusal there is said in chat too.
    fn announce_profile_notice(&mut self, notice: &str) {
        notice.clone_into(&mut self.core.panel.profile_notice);
        crate::tank::Core::write_vtank(self.client, &format!("[MossTank] {notice}"));
    }

    /// `UnsavedProfileNotice`.
    fn unsaved_profile_notice(&self, change: &str) -> String {
        if let Some(failure) = self
            .core
            .profiles
            .save_failure_notice()
            .filter(|n| !n.is_empty())
        {
            return format!("{change}, but the changes could not be fully saved: {failure}");
        }
        if let Some(failure) = self
            .core
            .profiles
            .load_failure_notice()
            .filter(|n| !n.is_empty())
        {
            return format!("{change}, but nothing was saved: {failure}");
        }
        format!(
            "{change}, but nothing was saved: no character profile is active yet. Try again once you are in the world."
        )
    }

    /// A click on an Items row: the row is the selected one.
    fn select_item_row(&mut self, index: i32) {
        let panel = &mut self.core.panel;
        panel.selected_item_row = clamp_row(index, panel.items.rows.len());
    }

    /// A right click on an Items row, or Remove on the selected one: the
    /// whole item leaves the profile, every spell row it had and its Hands
    /// choice with it, and the profile is saved.
    fn delete_item_row_at(&mut self, index: i32) {
        let items = &self.core.panel.items;
        let Some(at) = row(index, items.rows.len()) else {
            return;
        };
        let (object_id, removed) = (items.object_ids[at], items.names[at].clone());
        self.remove_item_from_page(object_id, &removed);
    }

    /// An item off the Items page, by its id or, for one listed by name
    /// alone, its name; whether the profile was saved.
    fn remove_item_from_page(&mut self, object_id: Option<u32>, removed: &str) -> bool {
        match object_id {
            Some(object_id) => self.remove_listed_item(object_id),
            None => self.remove_named_item(removed),
        }
        self.refresh_item_editors();
        self.finish_item_notice(&format!("Removed {removed}"))
    }

    /// One item out of the profile: every spell row it has, its Hands
    /// choice, and what is kept about it by name beside the profile unless
    /// another listed item carries the same name.
    fn remove_listed_item(&mut self, object_id: u32) {
        self.core
            .settings
            .buffs
            .item_enchant_rows
            .retain(|row| !(row.is_profiled_item_row() && row.object_id == Some(object_id)));
        let combat = &mut self.core.settings.combat;
        combat.combat_item_object_ids.remove(&object_id);
        combat.combat_item_order_ids.retain(|id| *id != object_id);
        combat.removed_combat_item_object_ids.insert(object_id);
        combat.item_use_specifiers.remove(&object_id);
        let Some(name) = combat.combat_item_names_by_id.remove(&object_id) else {
            return;
        };
        if mosstank_dotnet::text::casing::is_white_space_only(&name)
            || combat
                .combat_item_names_by_id
                .values()
                .any(|other| *other == name)
        {
            return;
        }
        self.remove_named_item(&name);
    }

    /// What MossTank keeps about an item by its name.
    fn remove_named_item(&mut self, name: &str) {
        let combat = &mut self.core.settings.combat;
        combat.combat_item_names.remove(name);
        combat.combat_item_order.retain(|listed| listed != name);
        self.core.no_buff_item_names.remove(name);
        self.clear_item_enchant_rows(name);
    }

    /// A click on an Items row's Hands cell (only where it shows one): the
    /// item's use moves to the next one, and the profile is saved.
    fn cycle_item_hands_at(&mut self, index: i32) {
        let items = &self.core.panel.items;
        let Some(at) = row(index, items.rows.len()) else {
            return;
        };
        let (false, Some(object_id)) = (items.hands[at].is_empty(), items.object_ids[at]) else {
            return;
        };
        // An essence is used by no hand: its cell only says it is a pet.
        if items.hands[at] == PET_HANDS {
            return;
        }
        let combat = &mut self.core.settings.combat;
        let next =
            item_use_specifiers::cycle_next(item_use_specifiers::uses_for(combat, object_id));
        combat.item_use_specifiers.insert(object_id, next);
        self.refresh_item_editors();
        self.core.save_profile(self.client);
    }

    /// Saves, then says what was done, or that it was not saved.
    fn finish_item_notice(&mut self, change: &str) -> bool {
        let saved = self.core.save_profile(self.client);
        self.core.panel.profile_notice = if saved {
            format!("{change}.")
        } else {
            self.unsaved_profile_notice(change)
        };
        saved
    }

    /// `ClearItemEnchantRows`: every authored row for one item.
    fn clear_item_enchant_rows(&mut self, item_name: &str) {
        self.core
            .settings
            .buffs
            .item_enchant_rows
            .retain(|row| row.item_name != item_name);
    }

    /// A right click on a Consumables row, or Remove on the selected one: the
    /// row leaves the profile, which is saved.
    fn delete_consumable_row_at(&mut self, index: i32) {
        let rows = &self.core.panel.items.consumable_rows;
        let Some(at) = row(index, rows.len()) else {
            return;
        };
        let removed = rows[at].clone();
        self.remove_consumable(&removed);
    }

    /// A row off the Consumables page, out of the list it is from; whether
    /// the profile was saved.
    fn remove_consumable(&mut self, removed: &ConsumableRow) -> bool {
        let name = removed.name.as_str();
        if removed.gem {
            let gems = &mut self.core.settings.buffs.gem_food_items;
            gems.retain(|entry| entry.name != name);
        } else {
            let combat = &mut self.core.settings.combat;
            combat.consumable_names.remove(name);
            combat.consumable_categories.remove(name);
            combat
                .imported_assist_items
                .retain(|item| item.name != name);
        }
        self.core.panel.profile_notice = format!("Removed {name}.");
        self.refresh_item_editors();
        self.core.save_profile(self.client)
    }

    /// `SetConsumableCategory`: the explicit choice is also the last word
    /// on the kind the profile was loaded with; true when anything changed.
    fn set_consumable_category(&mut self, name: &str, category: ConsumableCategory) -> bool {
        let combat = &mut self.core.settings.combat;
        let mut changed = combat.consumable_categories.get(name) != Some(&category);
        combat
            .consumable_categories
            .insert(name.to_owned(), category);
        for loaded in &mut combat.imported_assist_items {
            if loaded.name != name || loaded.category == category {
                continue;
            }
            *loaded = AssistItem {
                name: loaded.name.clone(),
                category,
            };
            changed = true;
        }
        changed
    }

    /// `AddAllPeasCore`.
    fn add_all_peas(&mut self) {
        let added = self
            .core
            .settings
            .combat
            .consumable_names
            .insert(ALL_PEAS.to_owned());
        let changed = self.set_consumable_category(ALL_PEAS, ConsumableCategory::AllPeas) || added;
        self.core.panel.profile_notice = if added {
            "Added [All Peas].".to_owned()
        } else {
            "[All Peas] is already in this profile.".to_owned()
        };
        if changed {
            self.refresh_item_editors();
            self.core.request_profile_save();
        }
    }

    /// "Add my summons": every summoning essence carried that the page does
    /// not list yet, without buffs, as Add takes one; then one save. The
    /// summoner itself passes over an essence the character cannot use, so
    /// none is left out here; the scan of listed items appraises them.
    fn add_my_summons(&mut self) {
        let owned = self.client.rules().owned_items_shared();
        let essences: Vec<InventoryItem> = owned
            .iter()
            .filter(|item| is_pet_device(item) && !self.is_on_page(item, false))
            .cloned()
            .collect();
        if essences.is_empty() {
            let any = owned.iter().any(is_pet_device);
            self.announce_profile_notice(if any {
                "Every summoning essence you carry is already listed."
            } else {
                "You carry no summoning essence."
            });
            return;
        }
        for essence in &essences {
            self.stage_profile_item(essence, true);
        }
        self.refresh_item_editors();
        let added = match essences.as_slice() {
            [one] => format!("Added {}", one.name),
            many => format!("Added {} summoning essences", many.len()),
        };
        let notice = if self.core.save_profile(self.client) {
            format!("{added}.")
        } else {
            self.unsaved_profile_notice(&added)
        };
        self.announce_profile_notice(&notice);
    }

    /// `CommitProfileItem`: written first, reported second.
    fn commit_profile_item(&mut self, item: &InventoryItem, no_buffs: bool) -> Result<(), String> {
        self.stage_profile_item(item, no_buffs);
        self.refresh_item_editors();
        let added = if no_buffs {
            format!("Added {} (no buffs)", item.name)
        } else {
            format!("Added {}", item.name)
        };
        let saved = self.core.save_profile(self.client);
        let notice = if saved {
            format!("{added}.")
        } else {
            self.unsaved_profile_notice(&added)
        };
        self.announce_profile_notice(&notice);
        if saved { Ok(()) } else { Err(notice) }
    }

    /// The profile's lists take an item, unsaved.
    fn stage_profile_item(&mut self, item: &InventoryItem, no_buffs: bool) {
        let combat = &mut self.core.settings.combat;
        if combat.combat_item_object_ids.insert(item.object_id) {
            combat.combat_item_order_ids.push(item.object_id);
        }
        combat
            .combat_item_names_by_id
            .insert(item.object_id, item.name.clone());
        combat
            .removed_combat_item_object_ids
            .remove(&item.object_id);
        if combat.combat_item_names.insert(item.name.clone()) {
            combat.combat_item_order.push(item.name.clone());
        }
        if no_buffs {
            self.core.no_buff_item_names.insert(item.name.clone());
        } else {
            self.core.no_buff_item_names.remove(item.name.as_str());
        }
        self.populate_item_enchant_rows(item, no_buffs);
        // An item no buff is kept on by spell id is kept as the profile
        // writes it: the item with the "no spell" entry.
        let rows = &mut self.core.settings.buffs.item_enchant_rows;
        if !rows
            .iter()
            .any(|row| row.is_profiled_item_row() && row.object_id == Some(item.object_id))
        {
            rows.push(BuffItemEnchantRow {
                item_name: String::new(),
                spell_name: String::new(),
                object_id: Some(item.object_id),
                spell_id: Some(u32::MAX),
            });
        }
    }

    /// `PopulateItemEnchantRows`.
    fn populate_item_enchant_rows(&mut self, item: &InventoryItem, no_buffs: bool) {
        self.clear_item_enchant_rows(&item.name);
        let pet_device = is_pet_device(item);
        if !is_profile_eligible(item, pet_device) {
            return;
        }
        let defaults = default_rows(item, no_buffs, pet_device);
        if defaults.is_empty() {
            self.core
                .settings
                .buffs
                .item_enchant_rows
                .push(BuffItemEnchantRow {
                    item_name: item.name.clone(),
                    spell_name: String::new(),
                    object_id: None,
                    spell_id: None,
                });
            return;
        }
        // Each buff is kept by spell id, the way the profile itself lists an
        // item's buffs, so the saved profile reads the same in VTank. A name
        // the client's spell table cannot place is kept by name instead.
        for spell_name in defaults {
            let row = match self.find_spell_id_by_name(spell_name) {
                Some(spell_id) => BuffItemEnchantRow {
                    item_name: String::new(),
                    spell_name: String::new(),
                    object_id: Some(item.object_id),
                    spell_id: Some(spell_id),
                },
                None => BuffItemEnchantRow {
                    item_name: item.name.clone(),
                    spell_name: (*spell_name).to_owned(),
                    object_id: None,
                    spell_id: None,
                },
            };
            self.core.settings.buffs.item_enchant_rows.push(row);
        }
    }

    /// A spell's id by its exact name: from the client's spell table, else
    /// from the character's known self buffs (any case).
    fn find_spell_id_by_name(&mut self, name: &str) -> Option<u32> {
        let spells = self.client.rules().spells();
        if let Some(found) = spells.try_find_by_name(name, false) {
            return Some(found.spell_id);
        }
        spells
            .known_self_buffs_shared()
            .iter()
            .find(|known| mosstank_dotnet::text::ordinal::equals_ignore_case(&known.name, name))
            .map(|known| known.spell_id)
    }

    /// `CommitConsumable`.
    fn commit_consumable(
        &mut self,
        item: &InventoryItem,
        category: ConsumableCategory,
    ) -> Result<(), String> {
        self.core
            .settings
            .combat
            .consumable_names
            .insert(item.name.clone());
        self.set_consumable_category(&item.name, category);
        self.refresh_item_editors();
        if self.finish_item_notice(&format!("Added {}", item.name)) {
            Ok(())
        } else {
            Err(self.core.panel.profile_notice.clone())
        }
    }

    /// `BeginProfileItemAddition`: the item waits for its appraisal.
    fn begin_profile_item_addition(&mut self, consumable: bool, no_buffs: bool) {
        let Some(item) = self.selected_inventory_item() else {
            self.announce_profile_notice("Select an owned inventory item first.");
            return;
        };
        if self.is_on_page(&item, consumable) {
            self.announce_profile_notice(&format!("{} is already in this list.", item.name));
            return;
        }
        self.begin_item_addition(&item, Some((consumable, no_buffs)));
    }

    /// Whether the Items page, or the Consumables page, lists an item.
    fn is_on_page(&self, item: &InventoryItem, consumable: bool) -> bool {
        let combat = &self.core.settings.combat;
        if consumable {
            // The page lists the profile's gems and food too; a name already
            // there, in any case, would only be listed twice.
            let listed = |name: &String| {
                mosstank_dotnet::text::ordinal::equals_ignore_case(name, &item.name)
            };
            combat.consumable_names.iter().any(listed)
                || self
                    .core
                    .settings
                    .buffs
                    .gem_food_items
                    .iter()
                    .any(|entry| listed(&entry.name))
        } else {
            combat.combat_item_object_ids.contains(&item.object_id)
        }
    }

    /// Whether the profile lists a carried item, on either page: by its id,
    /// or by its name where the page goes by names.
    pub(crate) fn is_listed(&self, item: &InventoryItem) -> bool {
        let combat = &self.core.settings.combat;
        self.is_on_page(item, false)
            || (combat.combat_item_object_ids.is_empty()
                && combat.combat_item_names.contains(item.name.as_str()))
            || self.is_on_page(item, true)
    }

    /// Takes a carried item off the page that lists it, as its Remove does.
    ///
    /// # Errors
    /// The profile was not saved: why.
    pub(crate) fn remove_carried_item(&mut self, item: &InventoryItem) -> Result<(), String> {
        let same = |row: &ConsumableRow| {
            mosstank_dotnet::text::ordinal::equals_ignore_case(&row.name, &item.name)
        };
        let saved = if self.is_on_page(item, false) {
            self.remove_item_from_page(Some(item.object_id), &item.name)
        } else if let Some(listed) = self.consumable_rows().into_iter().find(same) {
            // The page's own spelling of the name; a gem's row comes first.
            self.remove_consumable(&listed)
        } else {
            self.remove_item_from_page(None, &item.name)
        };
        if saved {
            return Ok(());
        }
        Err(self.unsaved_profile_notice(&format!("Removed {}", item.name)))
    }

    /// Everything the Items page lists, then the Consumables page.
    pub(crate) fn listed_items(&mut self) -> Vec<ListedItem> {
        let owned = self.client.rules().owned_items_shared();
        let page = self.item_rows(&owned);
        let mut listed: Vec<ListedItem> = Vec::new();
        for (at, name) in page.names.iter().enumerate() {
            let object_id = page.object_ids[at];
            let item = owned.iter().find(|item| match object_id {
                Some(id) => item.object_id == id,
                None => item.name == *name,
            });
            let mut purpose = item.map_or("item", item_purpose).to_owned();
            if page.colors[at] == NO_BUFFS_ITEM_NAME_COLOR {
                purpose.push_str(", without buffs");
            }
            listed.push(ListedItem {
                object_id: object_id.or(item.map(|item| item.object_id)),
                name: page.held_names[at].clone().unwrap_or_else(|| name.clone()),
                purpose,
                carried: item.is_some(),
            });
        }
        let categories = &self.core.settings.combat.consumable_categories;
        for ConsumableRow { name, .. } in self.consumable_rows() {
            let item = owned
                .iter()
                .find(|item| mosstank_dotnet::text::ordinal::equals_ignore_case(&item.name, &name));
            let is_gem = self
                .core
                .settings
                .buffs
                .gem_food_items
                .iter()
                .any(|entry| entry.name == name);
            let category = if is_gem {
                ConsumableCategory::BuffConsumable
            } else {
                categories
                    .get(name.as_str())
                    .copied()
                    .unwrap_or_else(|| classify_name(&name))
            };
            listed.push(ListedItem {
                object_id: item.map(|item| item.object_id),
                name,
                purpose: consumable_purpose(category).to_owned(),
                carried: item.is_some(),
            });
        }
        listed
    }

    /// The item whose add waits for its appraisal.
    pub(crate) fn item_addition_under_way(&self) -> Option<u32> {
        self.core
            .panel
            .admission
            .pending
            .as_ref()
            .map(|pending| pending.object_id)
    }

    /// How the add of `object_id` ended, once.
    pub(crate) fn take_item_addition_outcome(
        &mut self,
        object_id: u32,
    ) -> Option<Result<(), String>> {
        let outcome = &mut self.core.panel.admission.outcome;
        outcome
            .take_if(|(id, _)| *id == object_id)
            .map(|(_, result)| result)
    }

    /// Adds a carried item: to the page asked for (`consumable`, and
    /// `no_buffs` on the Items page), or to the one that takes it.
    pub(crate) fn begin_item_addition(&mut self, item: &InventoryItem, page: Option<(bool, bool)>) {
        let (consumable, no_buffs) = page.unwrap_or((!is_for_items_page(item), false));
        self.core.panel.admission.outcome = None;
        self.core.panel.admission.pending = Some(PendingAddition {
            object_id: item.object_id,
            consumable,
            no_buffs,
            profile: self.core.profiles.selected(),
            elapsed: 0.0,
        });
        self.tick_profile_item_addition(0.0);
    }

    /// `EnsureItemAssessed`: true once the item has been appraised; asks for
    /// one appraisal at a time otherwise.
    fn ensure_item_assessed(&mut self, object_id: u32) -> bool {
        if self
            .client
            .rules()
            .object(object_id)
            .is_some_and(|world| world.last_id_time != 0)
        {
            self.core
                .panel
                .admission
                .retries
                .retain(|(id, _)| *id != object_id);
            return true;
        }
        self.request_assessment(object_id);
        false
    }

    /// Asks for an item's appraisal when the pace allows: one at a time, and
    /// the same item again only after a wait.
    fn request_assessment(&mut self, object_id: u32) {
        let admission = &self.core.panel.admission;
        if admission
            .retry_at(object_id)
            .is_some_and(|at| admission.time < at)
        {
            return;
        }
        if admission.time < admission.next_assessment || self.client.rules().items_busy() {
            return;
        }
        let result = self.client.rules().identify(object_id);
        self.note_assessment_request(object_id, &result);
        let admission = &mut self.core.panel.admission;
        if result.accepted() {
            // One appraisal in flight at a time; its answer ends the wait,
            // the ten seconds only bound a lost one.
            admission.next_assessment = admission.time + 2.0;
            let at = admission.time + 10.0;
            admission.set_retry(object_id, at);
        } else {
            // A request the client did not send must not hold the others.
            let at = admission.time
                + if result.status == ItemStatus::Busy {
                    1.0
                } else {
                    10.0
                };
            admission.set_retry(object_id, at);
        }
    }

    /// Whether a listed weapon already appraised is to be appraised again
    /// for its strength: the automatic choice compares it (`WeaponByDamage`),
    /// and the Items page shows it. A refusal is an answer.
    fn strength_wants_assessment(&mut self, item: &InventoryItem) -> bool {
        let wanted = self.core.settings.combat.weapon_by_damage || self.items_page_shown();
        let combat = &self.core.settings.combat;
        wanted
            && mosstank_combat::controller::is_profiled(combat, item.object_id, &item.name)
            && self.core.combat.weapon_assessments().wants_appraisal(item)
            && self
                .client
                .rules()
                .object(item.object_id)
                .is_some_and(|world| world.last_id_time != 0 && !world.last_appraisal_unsuccessful)
    }

    /// `NoteAssessmentRequest`: said once per item and outcome.
    fn note_assessment_request(&mut self, object_id: u32, result: &ItemResult) {
        let note = mosstank_automation::surface::item_status_name(result.status).to_owned();
        let notes = &mut self.core.panel.admission.notes;
        if notes
            .iter()
            .any(|(id, previous)| *id == object_id && *previous == note)
        {
            return;
        }
        notes.retain(|(id, _)| *id != object_id);
        notes.push((object_id, note.clone()));
        let name = self
            .client
            .rules()
            .owned_items_shared()
            .iter()
            .find(|item| item.object_id == object_id)
            .cloned()
            .map(|item| item.name)
            .unwrap_or_default();
        self.core.emit_macro_log(
            self.client,
            MacroLogChannel::Misc,
            &format!("Assessing {name} (0x{object_id:08X}): {note}"),
            true,
        );
    }

    /// `TickConfiguredItemAssessment`: every profile item is appraised once
    /// (a weapon again when its strength is not known), and a consumable
    /// nobody gave a kind takes the kind it is.
    pub(crate) fn tick_configured_item_assessment(&mut self, elapsed: f64) {
        let admission = &mut self.core.panel.admission;
        admission.time += elapsed.max(0.0);
        if admission.time < admission.next_scan {
            return;
        }
        admission.next_scan = admission.time + 0.5;
        let owned = self.client.rules().owned_items_shared();
        self.core
            .panel
            .admission
            .retries
            .retain(|(id, _)| owned.iter().any(|item| item.object_id == *id));
        for item in owned.iter() {
            let combat = &self.core.settings.combat;
            if !combat.consumable_names.contains(item.name.as_str())
                && !combat.combat_item_names.contains(item.name.as_str())
                && !combat.combat_item_object_ids.contains(&item.object_id)
            {
                continue;
            }
            if self.strength_wants_assessment(item) {
                self.request_assessment(item.object_id);
            } else if !self.ensure_item_assessed(item.object_id) {
                continue;
            }
            let combat = &self.core.settings.combat;
            if !combat.consumable_names.contains(item.name.as_str())
                || combat
                    .imported_assist_items
                    .iter()
                    .any(|loaded| loaded.name == item.name)
            {
                continue;
            }
            let Some(properties) = self.client.rules().item_properties(item.object_id) else {
                continue;
            };
            if let Some(category) = try_consumable(item, &properties, self.client.rules()) {
                self.core
                    .settings
                    .combat
                    .consumable_categories
                    .insert(item.name.clone(), category);
            }
        }
    }

    /// `TickProfileItemAddition`: the waiting add, once its item is
    /// appraised.
    pub(crate) fn tick_profile_item_addition(&mut self, elapsed: f64) {
        let Some(pending) = self.core.panel.admission.pending.take() else {
            return;
        };
        let object_id = pending.object_id;
        if let Some(result) = self.step_item_addition(pending, elapsed) {
            self.core.panel.admission.outcome = Some((object_id, result));
        }
    }

    /// A step of the waiting add: how it ended, or none while it waits.
    fn step_item_addition(
        &mut self,
        mut pending: PendingAddition,
        elapsed: f64,
    ) -> Option<Result<(), String>> {
        pending.elapsed += elapsed.max(0.0);
        if pending.profile != self.core.profiles.selected() {
            return Some(Err("the settings profile changed meanwhile".to_owned()));
        }
        let item = self
            .client
            .rules()
            .owned_items_shared()
            .iter()
            .find(|value| value.object_id == pending.object_id)
            .cloned();
        let Some(item) = item.filter(|_| pending.elapsed < 30.0) else {
            let owned = self
                .client
                .rules()
                .owned_items_shared()
                .iter()
                .any(|value| value.object_id == pending.object_id);
            return Some(self.refuse_item_addition(if owned {
                "Assessment did not complete. Select the item and try again."
            } else {
                "The selected item is no longer owned."
            }));
        };
        if !self.ensure_item_assessed(item.object_id) {
            self.core.panel.profile_notice =
                format!("Assessing {} before adding it\u{2026}", item.name);
            self.core.panel.admission.pending = Some(pending);
            return None;
        }
        let Some(properties) = self.client.rules().item_properties(item.object_id) else {
            return Some(self.refuse_item_addition("Item properties are unavailable. Try again."));
        };
        if pending.consumable {
            return Some(
                match try_consumable(&item, &properties, self.client.rules()) {
                    Some(category) => self.commit_consumable(&item, category),
                    None => self.refuse_item_addition(&format!(
                        "{} is not a supported consumable.",
                        item.name
                    )),
                },
            );
        }
        if !is_for_items_page(&item) {
            let notice = format!("{} is not supported in Items.", item.name);
            return Some(self.refuse_item_addition(&notice));
        }
        let pet_device = is_pet_device(&item);
        let added = self.commit_profile_item(
            &item,
            pending.no_buffs || pet_device || int_property(&properties, 36).is_some(),
        );
        let mastery = self.client.rules().character().summoning_mastery;
        if pet_device && item.summoning_mastery != 0 && item.summoning_mastery != mastery {
            self.core.panel.profile_notice = format!(
                "Added {} without buffs. Warning: different summoning mastery.",
                item.name
            );
        }
        Some(added)
    }

    /// An add that is not made: said as any refusal of the page is.
    fn refuse_item_addition(&mut self, notice: &str) -> Result<(), String> {
        self.announce_profile_notice(notice);
        Err(notice.to_owned())
    }

    /// The excluded scarab list written to both owners.
    fn set_excluded_components(&mut self, entries: &[String]) {
        let joined = entries.join(EXCLUDED_COMPONENT_DELIMITER);
        self.core.settings.buffs.blacklisted_spell_components = joined.clone();
        self.core.settings.combat.blacklisted_spell_components = joined;
    }

    /// `BuffRows`: the names and the spells by id of one of the Buffs
    /// page's lists, once each, alphabetically.
    fn buff_rows(&mut self, blacklist: bool) -> Vec<String> {
        let buffs = &self.core.settings.buffs;
        let (names, ids) = if blacklist {
            (
                &buffs.blacklisted_buff_family_names,
                &buffs.anti_extra_buff_spell_ids,
            )
        } else {
            (&buffs.extra_buff_spell_names, &buffs.extra_buff_spell_ids)
        };
        let (names, ids) = (names.clone(), ids.clone());
        let mut rows: Vec<String> = Vec::new();
        for name in names.iter() {
            if !rows.contains(name) {
                rows.push(name.clone());
            }
        }
        for id in ids {
            let name = self.buff_row_name(id);
            if !rows.contains(&name) {
                rows.push(name);
            }
        }
        rows.sort_by(|a, b| mosstank_dotnet::text::ordinal::compare(a, b));
        rows
    }

    fn buff_selection(&mut self, blacklist: bool) -> &mut BuffSelection {
        let panel = &mut self.core.panel;
        if blacklist {
            &mut panel.selected_blacklisted_buff
        } else {
            &mut panel.selected_extra_buff
        }
    }

    /// Where the selection stands: on its buff, wherever the list has it now.
    fn selected_buff_row(&mut self, blacklist: bool) -> i32 {
        // Nothing chosen yet: the first row, whatever the list holds.
        if self.buff_selection(blacklist).name.is_none() {
            return 0;
        }
        let rows = self.buff_rows(blacklist);
        self.buff_selection(blacklist).row_in(&rows)
    }

    /// A left click on a row of a Buffs list.
    fn select_buff_row(&mut self, blacklist: bool, index: i32) {
        let rows = self.buff_rows(blacklist);
        *self.buff_selection(blacklist) = BuffSelection::at(index, &rows);
    }

    /// `BuffRowName`.
    fn buff_row_name(&mut self, spell_id: u32) -> String {
        self.client
            .rules()
            .spells()
            .try_get(spell_id)
            .map_or_else(|| format!("Spell {spell_id}"), |spell| spell.name)
    }

    /// A right click on a row of a Buffs list (`DeleteBuffRow`): the buff
    /// leaves the list, by name and by id, and the profile is saved.
    fn delete_buff_row(&mut self, blacklist: bool, index: i32) {
        let rows = self.buff_rows(blacklist);
        let Some(at) = row(index, rows.len()) else {
            return;
        };
        let chosen = self.buff_selection(blacklist).row_in(&rows);
        let buffs = &self.core.settings.buffs;
        let ids = if blacklist {
            buffs.anti_extra_buff_spell_ids.clone()
        } else {
            buffs.extra_buff_spell_ids.clone()
        };
        let selected = rows[at].clone();
        let mut keep: Vec<u32> = Vec::new();
        for id in ids.iter().rev() {
            if self.buff_row_name(*id) != selected {
                keep.push(*id);
            }
        }
        keep.reverse();
        let buffs = &mut self.core.settings.buffs;
        if blacklist {
            buffs
                .blacklisted_buff_family_names
                .remove(selected.as_str());
            buffs.anti_extra_buff_spell_ids = keep;
        } else {
            buffs.extra_buff_spell_names.remove(selected.as_str());
            buffs.extra_buff_spell_ids = keep;
        }
        let left = self.buff_rows(blacklist);
        let chosen = follow_row(chosen, &rows, &left);
        *self.buff_selection(blacklist) = BuffSelection::at(chosen, &left);
        self.core.request_profile_save();
    }

    /// `ShowBuffPickerCore`.
    fn show_buff_picker(&mut self, for_blacklist: bool) {
        let panel = &mut self.core.panel;
        panel.buff_picker_for_blacklist = for_blacklist;
        panel.buff_picker_search_text.clear();
        panel.selected_buff_picker_row = 0;
        panel.buff_picker_visible = true;
    }

    /// `BuffPickerRows`: the known self buffs matching the search, once
    /// each, alphabetically.
    /// Kept with the list and search they came from: the same shared list
    /// and search give the same rows.
    fn buff_picker_rows(&mut self) -> Vec<String> {
        let known = self.client.rules().spells().known_self_buffs_shared();
        let search = &self.core.panel.buff_picker_search_text;
        if let Some((kept_known, kept_search, rows)) = &self.core.memo.buff_picker_rows
            && std::rc::Rc::ptr_eq(kept_known, &known)
            && kept_search == search
        {
            return rows.clone();
        }
        let any = mosstank_dotnet::text::casing::is_white_space_only(search);
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut rows: Vec<String> = Vec::new();
        for spell in known.iter() {
            if !any && !mosstank_dotnet::text::ordinal::contains_ignore_case(&spell.name, search) {
                continue;
            }
            if seen.insert(&spell.name) {
                rows.push(spell.name.clone());
            }
        }
        rows.sort_by(|a, b| mosstank_dotnet::text::ordinal::compare(a, b));
        self.core.memo.buff_picker_rows =
            Some((std::rc::Rc::clone(&known), search.clone(), rows.clone()));
        rows
    }

    /// `PickBuffAtCore`.
    fn pick_buff_at(&mut self, index: i32) {
        let rows = self.buff_picker_rows();
        let Some(at) = row(index, rows.len()) else {
            return;
        };
        let name = rows[at].clone();
        let spell_id = self
            .client
            .rules()
            .spells()
            .known_self_buffs()
            .into_iter()
            .find(|candidate| candidate.name == name)
            .map_or(0, |spell| spell.spell_id);
        let buffs = &mut self.core.settings.buffs;
        if self.core.panel.buff_picker_for_blacklist {
            buffs.blacklisted_buff_family_names.insert(name);
            add_exemplar(&mut buffs.anti_extra_buff_spell_ids, spell_id);
        } else {
            buffs.extra_buff_spell_names.insert(name);
            add_exemplar(&mut buffs.extra_buff_spell_ids, spell_id);
        }
        self.core.panel.buff_picker_visible = false;
        self.core.request_profile_save();
    }
}

/// `AddExemplar`.
fn add_exemplar(ids: &mut Vec<u32>, spell_id: u32) {
    if spell_id != 0 && !ids.contains(&spell_id) {
        ids.push(spell_id);
    }
}
