//! What the Items page says of the weapons and summoning essences it lists:
//! the Element, Strength and Special columns, an essence row's colour, the
//! summoning line, and the line that names the elements none of the weapons
//! covers. The strength is the one the automatic choice compares
//! (`WeaponAssessments`), and the line is the fight's own answer
//! (`CombatController::search_element_coverage`); nothing is decided here.

use std::collections::HashMap;

use ac_plugin_abi::items::{EquipmentItem, InventoryItem};
use ac_plugin_abi::ui::UiValue;
use ac_plugin_abi::world::{ObjectChange, ObjectChangeKind, WorldObject};
use mosstank_automation::surface::is_assessed;
use mosstank_combat::controller::{CoverageSearch, ElementCoverage, Look};
use mosstank_combat::pets::{device_element, is_pet_device, summoning_level, unusable_reason};
use mosstank_data::damage::MonsterDamageType;
use mosstank_data::pet_damage::{essence_score, ratings_of};
use mosstank_data::weapon::strength::Kind;
use mosstank_data::weapon::{element as weapon_element, ladder};
use mosstank_settings::model::CombatSettings;
use mosstank_ub::tools::item_info::slayer_species;
use openac_plugin_compat::number::format_f64;

use super::monster_plan::{bonus_words, imbue_words, strength_words};
use super::monster_rules::damage_words;
use super::{TankTab, t, tl};
use crate::tank::TankCx;
use crate::tank::rules::CraftingHook;

/// How long after an answer the fight is asked again, seconds.
const ASK_SECONDS: f64 = 2.0;

/// The window the page is in.
const WINDOW: &str = "main";

/// How many elements the first row takes, after its words.
const GAP_FIRST_ROW: usize = 3;

/// What nobody knows yet.
const UNKNOWN: &str = "?";

/// An essence row's name when the summoner would pass the essence over.
const UNUSABLE_PET_COLOR: u32 = 0x007A_7466;
/// An essence row's name when its pet was the last one summoned.
const PET_IN_USE_COLOR: u32 = 0x009F_D28A;

/// What the page keeps of its weapons.
#[derive(Debug, Clone, Default)]
pub(crate) struct ItemWeapons {
    columns: Option<Columns>,
    /// Seconds until the fight is asked again.
    due: f64,
    /// The answer being worked out is of other rows.
    outdated: bool,
    /// What is said of the elements nothing covers, in two rows.
    gap: [String; 2],
    /// What the essence rows were worked out against: the last summon, the
    /// character's level, Summoning and mastery, and the essence types
    /// refused.
    pet_state: PetState,
}

/// What an essence row depends on beyond the essence itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct PetState {
    last_summon: u32,
    level: i32,
    summoning: u32,
    mastery: i32,
    refused: usize,
}

/// The three columns, a cell for each of the page's rows.
#[derive(Debug, Clone, Default)]
struct Columns {
    elements: Vec<String>,
    strengths: Vec<String>,
    specials: Vec<String>,
    /// A row's name colour where an essence row has its own.
    name_colors: Vec<Option<u32>>,
    /// The items the cells are of.
    object_ids: Vec<u32>,
    /// The summoning line under the buttons.
    summon_line: String,
}

impl ItemWeapons {
    /// The page's rows are others, or may be.
    pub(super) fn rows_changed(&mut self) {
        self.columns = None;
        self.outdated = true;
        self.due = 0.0;
    }

    /// The character left the world, and with it what was known.
    pub(crate) fn session_ended(&mut self) {
        *self = Self {
            outdated: true,
            ..Self::default()
        };
    }

    /// An object changed. The rows of a profile that lists its items by name
    /// alone stay as they are, but what they say of the item carried may not.
    pub(crate) fn on_object_changed(&mut self, combat: &CombatSettings, change: &ObjectChange) {
        if change.kind == ObjectChangeKind::Moved {
            return;
        }
        let is_named = |object: &WorldObject| {
            combat.combat_item_object_ids.is_empty()
                && combat.combat_item_names.contains(object.name.as_str())
        };
        self.columns.take_if(|columns| {
            columns.object_ids.contains(&change.object_id)
                || change.current.as_ref().is_some_and(is_named)
        });
    }
}

pub(super) fn value(cx: &mut TankCx<'_>, name: &str) -> Option<UiValue> {
    match name {
        "ItemElementColumn" => tl(cx.weapon_columns().elements.clone()),
        "ItemStrengthColumn" => tl(cx.weapon_columns().strengths.clone()),
        "ItemSpecialColumn" => tl(cx.weapon_columns().specials.clone()),
        "ItemElementGap1" => t(cx.core.panel.item_weapons.gap[0].clone()),
        "ItemElementGap2" => t(cx.core.panel.item_weapons.gap[1].clone()),
        "ItemSummonLine" => t(cx.weapon_columns().summon_line.clone()),
        _ => None,
    }
}

impl TankCx<'_> {
    /// The columns, worked out again only when a row or its item changed.
    fn weapon_columns(&mut self) -> &Columns {
        let kept = self.core.panel.item_weapons.columns.take();
        let columns = kept.unwrap_or_else(|| self.read_weapon_columns());
        self.core.panel.item_weapons.columns.insert(columns)
    }

    fn read_weapon_columns(&mut self) -> Columns {
        let owned = self.client.rules().owned_equipment();
        let carried = self.client.rules().owned_items_shared();
        let by_id: HashMap<u32, &EquipmentItem> =
            owned.iter().map(|item| (item.object_id, item)).collect();
        let rows = &self.core.panel.items;
        let shown: Vec<(Option<&EquipmentItem>, Option<&InventoryItem>)> = rows
            .object_ids
            .iter()
            .zip(&rows.names)
            .map(|(object_id, name)| match object_id {
                Some(object_id) => (
                    by_id.get(object_id).copied(),
                    carried.iter().find(|item| item.object_id == *object_id),
                ),
                None => (
                    owned.iter().find(|item| item.name == *name),
                    carried.iter().find(|item| item.name == *name),
                ),
            })
            .collect();
        let state = self.pet_state();
        self.core.panel.item_weapons.pet_state = state;
        let mut columns = Columns::default();
        for (equipment, item) in shown {
            if let Some(essence) = item.filter(|item| is_pet_device(item)) {
                columns.object_ids.push(essence.object_id);
                let (cells, color) = self.pet_cells(essence, state);
                let [element, strength, special] = cells;
                columns.elements.push(element);
                columns.strengths.push(strength);
                columns.specials.push(special);
                columns.name_colors.push(color);
                continue;
            }
            columns
                .object_ids
                .extend(equipment.map(|item| item.object_id));
            let [element, strength, special] = equipment
                .map(|item| self.weapon_cells(item))
                .unwrap_or_default();
            columns.elements.push(element);
            columns.strengths.push(strength);
            columns.specials.push(special);
            columns.name_colors.push(None);
        }
        columns.summon_line = self.summon_line();
        columns
    }

    /// What the essence rows depend on now, beyond the essences.
    fn pet_state(&mut self) -> PetState {
        let automation = self.client.rules();
        PetState {
            last_summon: self
                .core
                .summon_pet
                .last_summon()
                .map_or(0, |choice| choice.device.object_id),
            level: automation.character().level,
            summoning: summoning_level(automation),
            mastery: automation.character().summoning_mastery,
            refused: self.core.summon_pet.refused_types().len(),
        }
    }

    /// An essence's element, pet score and bonuses, or why the summoner
    /// would pass it over; and its name's colour: grey when passed over,
    /// green when its pet was the last summoned.
    fn pet_cells(
        &mut self,
        essence: &InventoryItem,
        state: PetState,
    ) -> ([String; 3], Option<u32>) {
        let element = damage_words(device_element(essence.weenie_class_id));
        let in_use = state.last_summon == essence.object_id;
        let properties = is_assessed(self.client.rules(), essence.object_id)
            .then(|| self.client.rules().item_properties(essence.object_id))
            .flatten();
        let Some(properties) = properties else {
            return ([element, UNKNOWN.to_owned(), UNKNOWN.to_owned()], None);
        };
        let score = essence_score(essence.weenie_class_id, &properties).map_or_else(
            || UNKNOWN.to_owned(),
            |score| format!("Score {}", score_cell(score)),
        );
        let character = self.client.rules().character();
        let reason = unusable_reason(
            essence,
            &properties,
            &character,
            state.summoning,
            self.core.summon_pet.refused_types(),
        );
        if let Some(reason) = reason {
            return (
                [element, score, format!("Can't use: {reason}")],
                Some(UNUSABLE_PET_COLOR),
            );
        }
        let ratings = ratings_of(&properties);
        let bonuses: Vec<String> = [
            ("Dmg", ratings.damage),
            ("Crit", ratings.critical),
            ("Crit dmg", ratings.critical_damage),
        ]
        .into_iter()
        .filter(|(_, rating)| *rating > 0)
        .map(|(label, rating)| format!("{label} {rating}"))
        .collect();
        let mut special = if bonuses.is_empty() {
            "No bonuses".to_owned()
        } else {
            bonuses.join(", ")
        };
        if in_use {
            special = format!("In use. {special}");
        }
        (
            [element, score, special],
            in_use.then_some(PET_IN_USE_COLOR),
        )
    }

    /// The summoning line under the page's buttons: the essence the last
    /// summon went out with and the monster it was for.
    fn summon_line(&mut self) -> String {
        let Some(choice) = self.core.summon_pet.last_summon().cloned() else {
            return String::new();
        };
        let score = self
            .client
            .rules()
            .item_properties(choice.device.object_id)
            .and_then(|properties| essence_score(choice.device.weenie_class_id, &properties))
            .map(|score| format!(", score {}", score_cell(score)))
            .unwrap_or_default();
        format!(
            "Summoning: {}{score}, for {}",
            choice.device.name, choice.target.name
        )
    }

    /// The colour an essence row's name takes over the page's own, by row.
    pub(super) fn pet_name_colors(&mut self) -> Vec<Option<u32>> {
        self.weapon_columns().name_colors.clone()
    }

    /// An item's element, strength and special qualities, empty for one that
    /// is no weapon.
    fn weapon_cells(&mut self, item: &EquipmentItem) -> [String; 3] {
        let Some(kind) = Kind::of(item) else {
            return Default::default();
        };
        if !is_assessed(self.client.rules(), item.object_id) {
            return [UNKNOWN; 3].map(str::to_owned);
        }
        let strength = self.core.combat.weapon_assessments().strength(item);
        [
            element_cell(item, kind),
            strength.map_or_else(
                || UNKNOWN.to_owned(),
                |strength| strength_cell(kind, strength.value),
            ),
            self.special_cell(item),
        ]
    }

    /// What the choice prefers the weapon for or rates it by, what it weighs
    /// most first.
    fn special_cell(&self, item: &EquipmentItem) -> String {
        let slayer = (item.slayer_creature_type > 0).then(|| {
            let facts = &self.core.settings.combat.monster_facts;
            slayer_species(item.slayer_creature_type)
                .map(spaced)
                .or_else(|| {
                    facts
                        .species_word(item.slayer_creature_type)
                        .map(str::to_owned)
                })
                .map_or_else(
                    || "slayer".to_owned(),
                    |species| format!("{species} slayer"),
                )
        });
        let mut text = slayer
            .into_iter()
            .chain(imbue_words(item))
            .chain(ladder::bonuses_of(item).map(|bonus| bonus_words(bonus).to_owned()))
            .collect::<Vec<_>>()
            .join(", ");
        if let Some(first) = text.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        text
    }

    /// Whether the Items page is in front of the player.
    pub(super) fn items_page_shown(&mut self) -> bool {
        self.core.panel.active_tab == TankTab::Items && self.client.mag().ui_view_visible(WINDOW)
    }

    /// Asks the fight which elements the listed weapons leave out, while the
    /// page is shown: again some time after each answer, as arrows run out
    /// and skills change without a word about any listed item.
    pub(crate) fn look_for_missing_elements(&mut self, elapsed_seconds: f64) {
        let shown = self.items_page_shown();
        if shown && self.core.panel.item_weapons.columns.is_some() {
            let state = self.pet_state();
            if state != self.core.panel.item_weapons.pet_state {
                self.core.panel.item_weapons.columns = None;
            }
        }
        let weapons = &mut self.core.panel.item_weapons;
        if !shown {
            // Asked afresh, and at once, when the page comes back.
            weapons.outdated = true;
            weapons.due = 0.0;
            return;
        }
        weapons.due -= elapsed_seconds.max(0.0);
        if weapons.due > 0.0 {
            return;
        }
        let core = &mut *self.core;
        if std::mem::take(&mut core.panel.item_weapons.outdated) {
            core.memo.coverage = CoverageSearch::default();
        }
        let answer = core.combat.search_element_coverage(
            &mut Look {
                automation: self.client.rules(),
                settings: &core.settings.combat,
                crafting: Some(&CraftingHook {
                    crafting: &mut core.crafting,
                    inventory: &core.settings.inventory,
                    vitals: &core.settings.vitals,
                }),
            },
            &mut core.memo.coverage,
        );
        if let Some(answer) = answer {
            core.panel.item_weapons.due = ASK_SECONDS;
            core.panel.item_weapons.gap = gap_words(&answer);
        }
    }
}

/// The element a weapon strikes with. A launcher without one has its
/// ammunition's, and a wand the spell's.
fn element_cell(item: &EquipmentItem, kind: Kind) -> String {
    let element = weapon_element::resolve(
        item.imbued_effect,
        item.resistance_cleaving,
        item.damage_type,
    );
    match (element, kind) {
        (MonsterDamageType::None, Kind::Launcher) => "Ammunition".to_owned(),
        (MonsterDamageType::None, Kind::Caster) => "Spell".to_owned(),
        (MonsterDamageType::None, _) => String::new(),
        (element, _) => damage_words(element),
    }
}

/// A pet score in a column: a whole number.
#[allow(clippy::cast_possible_truncation)]
fn score_cell(score: f64) -> String {
    format!("{}", score.round() as i64)
}

/// A strength in a column, where a fixed number of decimals compares best.
fn strength_cell(kind: Kind, value: f64) -> String {
    match kind {
        Kind::Caster => strength_words(kind, value, false),
        Kind::Melee { .. } | Kind::Thrown | Kind::Launcher => {
            format_f64(value, "0.0").unwrap_or_default()
        }
    }
}

/// A species' name with its words apart ("FireElemental").
fn spaced(name: &str) -> String {
    let mut text = String::with_capacity(name.len() + 1);
    for letter in name.chars() {
        if letter.is_uppercase() && !text.is_empty() {
            text.push(' ');
        }
        text.push(letter);
    }
    text
}

/// What is said of the elements nothing covers, in the two rows beside the
/// buttons.
fn gap_words(coverage: &ElementCoverage) -> [String; 2] {
    let one_row = |text: &str| [text.to_owned(), String::new()];
    match coverage {
        ElementCoverage::Checking => one_row("Checking weapons..."),
        ElementCoverage::NoAmmunitionTable => one_row("Ammunition list not downloaded yet."),
        ElementCoverage::SpellsWithoutElement => one_row(""),
        ElementCoverage::Missing(missing) if missing.is_empty() => one_row(""),
        ElementCoverage::Missing(missing) if missing.len() == ElementCoverage::ELEMENTS => {
            one_row("No weapon for: any element")
        }
        ElementCoverage::Missing(missing) => {
            let names: Vec<String> = missing.iter().copied().map(damage_words).collect();
            let (first, second) = names.split_at(names.len().min(GAP_FIRST_ROW));
            let mut rows = [
                format!("No weapon for: {}", first.join(", ")),
                second.join(", "),
            ];
            if !second.is_empty() {
                rows[0].push(',');
            }
            rows
        }
    }
}
