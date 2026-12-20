//! What the Items page says of the weapons it lists: the Element, Strength
//! and Special columns, and the line that names the elements none of them
//! covers. The strength is the one the automatic choice compares
//! (`WeaponAssessments`), and the line is the fight's own answer
//! (`CombatController::search_element_coverage`); nothing is decided here.

use std::collections::HashMap;

use ac_plugin_abi::items::EquipmentItem;
use ac_plugin_abi::ui::UiValue;
use ac_plugin_abi::world::{ObjectChange, ObjectChangeKind, WorldObject};
use mosstank_automation::surface::is_assessed;
use mosstank_combat::controller::{CoverageSearch, ElementCoverage, Look};
use mosstank_data::damage::MonsterDamageType;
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
}

/// The three columns, a cell for each of the page's rows.
#[derive(Debug, Clone, Default)]
struct Columns {
    elements: Vec<String>,
    strengths: Vec<String>,
    specials: Vec<String>,
    /// The items the cells are of.
    object_ids: Vec<u32>,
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
        let by_id: HashMap<u32, &EquipmentItem> =
            owned.iter().map(|item| (item.object_id, item)).collect();
        let rows = &self.core.panel.items;
        let shown: Vec<Option<&EquipmentItem>> = rows
            .object_ids
            .iter()
            .zip(&rows.names)
            .map(|(object_id, name)| match object_id {
                Some(object_id) => by_id.get(object_id).copied(),
                None => owned.iter().find(|item| item.name == *name),
            })
            .collect();
        let mut columns = Columns::default();
        for item in shown {
            columns.object_ids.extend(item.map(|item| item.object_id));
            let [element, strength, special] =
                item.map(|item| self.weapon_cells(item)).unwrap_or_default();
            columns.elements.push(element);
            columns.strengths.push(strength);
            columns.specials.push(special);
        }
        columns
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
