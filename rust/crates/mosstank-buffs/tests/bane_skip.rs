//! The buff rule's banes and Impenetrability that cannot be cast: the
//! reason is said in the log at info level, once, and again when it
//! changes, instead of the rule passing over them silently.

use ac_plugin_abi::CharacterInfo;
use ac_plugin_abi::character::{ActiveEnchantment, Skill, Training};
use ac_plugin_abi::combat::{CombatMode, CombatResult, CombatStatus};
use ac_plugin_abi::items::{InventoryItem, ItemResult, ItemStatus};
use ac_plugin_abi::magic::{CastGate, SpellInfo};
use mosstank_automation::locks::ActionLockTable;
use mosstank_automation::{Automation, SpellCatalog};
use mosstank_buffs::buff_rule::{BuffRuleHost, BuffSelfRule, BuffTurn};
use mosstank_combat::MacroLogChannel;
use mosstank_settings::model::{BuffSettings, CombatSettings, VitalSettings};

const CHARACTER: u32 = 0x5000_0001;
const ITEM_ENCHANTMENT: u32 = 32;
const IMPENETRABILITY: u32 = 1100;
const IMPENETRABILITY_FAMILY: u32 = 160;

const NO_COMPONENTS: &str = "MossTank: Impenetrability not cast (BuffBanes is on): no components";
const NOT_KNOWN: &str = "MossTank: Blade Bane not cast (BuffBanes is on): no spell of it is known";

#[derive(Default)]
struct Catalog {
    known: Vec<SpellInfo>,
}

impl SpellCatalog for Catalog {
    fn known_self_buffs(&mut self) -> Vec<SpellInfo> {
        self.known.clone()
    }

    fn try_get(&mut self, spell_id: u32) -> Option<SpellInfo> {
        self.known
            .iter()
            .find(|spell| spell.spell_id == spell_id)
            .cloned()
    }
}

/// The client: a character with Item Enchantment trained who knows
/// Impenetrability I, with or without its components.
struct Surface {
    catalog: Catalog,
    has_components: bool,
    infos: Vec<String>,
}

impl Surface {
    fn new() -> Self {
        Self {
            catalog: Catalog {
                known: vec![SpellInfo {
                    spell_id: IMPENETRABILITY,
                    name: "Impenetrability I".to_owned(),
                    family: IMPENETRABILITY_FAMILY,
                    tier: 1,
                    difficulty: 1,
                    school: ITEM_ENCHANTMENT,
                    duration_seconds: 1800.0,
                    ..SpellInfo::default()
                }],
            },
            has_components: false,
            infos: Vec::new(),
        }
    }

    fn info_count(&self, needle: &str) -> usize {
        self.infos.iter().filter(|line| *line == needle).count()
    }
}

impl Automation for Surface {
    fn is_available(&mut self) -> bool {
        true
    }

    fn character(&mut self) -> CharacterInfo {
        CharacterInfo {
            id: CHARACTER,
            name: "Tester".to_owned(),
            level: 100,
            health: (100, 100, 0),
            stamina: (100, 100, 0),
            mana: (100, 100, 0),
            ..CharacterInfo::default()
        }
    }

    fn skills(&mut self) -> Vec<Skill> {
        vec![Skill {
            skill_id: ITEM_ENCHANTMENT,
            training: Training::Trained,
            current: 400,
            base: 400,
            ..Skill::default()
        }]
    }

    fn spells(&mut self) -> &mut dyn SpellCatalog {
        &mut self.catalog
    }

    fn has_components(&mut self, _spell_id: u32) -> bool {
        self.has_components
    }

    fn evaluate_gate(&mut self, _spell_id: u32, _target: Option<u32>) -> CastGate {
        CastGate::Unavailable
    }

    fn cast(&mut self, _spell_id: u32, _target: Option<u32>) -> bool {
        false
    }

    fn combat_mode(&mut self) -> CombatMode {
        CombatMode::Peace
    }

    fn enter_combat_mode(&mut self, _mode: CombatMode) -> CombatResult {
        CombatResult {
            status: CombatStatus::Unavailable,
            notice: None,
        }
    }

    fn items_available(&mut self) -> bool {
        true
    }

    fn owned_items(&mut self) -> Vec<InventoryItem> {
        Vec::new()
    }

    fn use_item(&mut self, _object_id: u32) -> ItemResult {
        ItemResult {
            status: ItemStatus::Unavailable,
            notice: None,
        }
    }

    fn apply_item(&mut self, _object_id: u32, _target_id: u32) -> ItemResult {
        ItemResult {
            status: ItemStatus::Unavailable,
            notice: None,
        }
    }

    fn item_properties(&mut self, _object_id: u32) -> Option<ac_plugin_abi::world::ItemProperties> {
        None
    }

    fn timed_enchantments(&mut self) -> Vec<ActiveEnchantment> {
        Vec::new()
    }

    fn post_system_message(&mut self, _text: &str) {}

    fn log_info(&mut self, text: &str) {
        self.infos.push(text.to_owned());
    }

    fn log_warn(&mut self, text: &str) {
        self.infos.push(text.to_owned());
    }
}

/// The owner: the macro runs, everything said is dropped.
struct Host;

impl BuffRuleHost for Host {
    fn macro_enabled(&self) -> bool {
        true
    }
    fn set_status(&mut self, _status: &str) {}
    fn announce(&mut self, _automation: &mut dyn Automation, _text: &str) {}
    fn log(&mut self, _channel: MacroLogChannel, _message: &str) {}
    fn mirror_to_log(&mut self, _channel: MacroLogChannel, _message: &str) {}
    fn capture_selection(&mut self, _automation: &mut dyn Automation) {}
    fn restore_selection(&mut self, _automation: &mut dyn Automation) {}
    fn stop_from_buff_rule(&mut self, _automation: &mut dyn Automation, _status: &str) {}
    fn begin_fast_cast(&mut self, _automation: &mut dyn Automation, _spell: &SpellInfo) {}
}

/// Banes on, with no element bane wanted beyond Impenetrability unless
/// `letters` names some.
fn settings(letters: Option<&str>) -> BuffSettings {
    BuffSettings {
        buff_banes: true,
        bane_profile_mode: if letters.is_some() { 1 } else { 3 },
        bane_elements: letters.unwrap_or("").to_owned(),
        ..BuffSettings::default()
    }
}

fn tick(rule: &mut BuffSelfRule, surface: &mut Surface, buffs: &BuffSettings) {
    let combat = CombatSettings::default();
    let vitals = VitalSettings::default();
    let mut host = Host;
    let mut turn = BuffTurn {
        automation: surface,
        settings: buffs,
        combat: &combat,
        vitals: &vitals,
        host: &mut host,
    };
    rule.tick(&mut turn, false, false);
}

fn rule() -> BuffSelfRule {
    let mut rule = BuffSelfRule::new();
    rule.bind_consumables(ActionLockTable::shared());
    rule
}

/// Impenetrability without its components is said once, not every pass;
/// said again after it was castable and is not any more.
#[test]
fn impenetrability_without_components_is_said_once_until_it_changes() {
    let mut surface = Surface::new();
    let buffs = settings(None);
    let mut rule = rule();

    tick(&mut rule, &mut surface, &buffs);
    tick(&mut rule, &mut surface, &buffs);
    assert_eq!(surface.info_count(NO_COMPONENTS), 1);

    surface.has_components = true;
    tick(&mut rule, &mut surface, &buffs);
    assert_eq!(surface.info_count(NO_COMPONENTS), 1);

    surface.has_components = false;
    tick(&mut rule, &mut surface, &buffs);
    tick(&mut rule, &mut surface, &buffs);
    assert_eq!(surface.info_count(NO_COMPONENTS), 2);
}

/// A wanted bane the character does not know is said once too.
#[test]
fn a_wanted_bane_not_known_is_said_once() {
    let mut surface = Surface::new();
    let buffs = settings(Some("S"));
    let mut rule = rule();

    tick(&mut rule, &mut surface, &buffs);
    tick(&mut rule, &mut surface, &buffs);
    assert_eq!(surface.info_count(NOT_KNOWN), 1);
    assert_eq!(surface.info_count(NO_COMPONENTS), 1);
}
