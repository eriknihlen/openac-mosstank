//! A client kept in memory for the Mag features' tests ([`FakeMagHost`]):
//! the meta engine's fake ([`FakeHost`], every record it answers a field to
//! arrange) and the calls only the Mag features make; and a loot profile
//! in memory ([`FakeVerdict`]).
//!
//! The owned items, the open container and the character are the meta
//! fake's (`meta.owned_items`, `meta.open_container`, `meta.character`);
//! an owned item's properties are the meta fake's appraisals
//! (`meta.properties`).

use std::collections::{HashMap, HashSet, VecDeque};

use ac_plugin_abi::character::ActiveEnchantment;
use ac_plugin_abi::items::{InventoryItem, ItemResult, ItemStatus};
use ac_plugin_abi::magic::SpellInfo;
use ac_plugin_abi::world::ItemProperties;
use mosstank_meta::host::MetaHost;
pub use mosstank_meta::testing::{FakeHost, SharedStorage};
use mosstank_stores::storage::{PluginStorage, StorageError};

use crate::host::{LootVerdict, MagHost, Verdict};

/// A client in memory.
#[derive(Debug)]
pub struct FakeMagHost {
    /// Everything the meta engine reaches.
    pub meta: FakeHost,
    /// The owned list is complete.
    pub complete: bool,
    /// Every enchantment on the character, surpassed ones too.
    pub all_enchantments: Vec<ActiveEnchantment>,
    /// What the open container holds.
    pub loot: Vec<InventoryItem>,
    /// The monotonic clock, milliseconds.
    pub now_ms: f64,
    /// Every object an appraisal was asked for, in order.
    pub identified: Vec<u32>,
    /// What the next appraisals answer, in order; `Started` once empty.
    pub identify_answers: VecDeque<ItemStatus>,
    /// Every item used on another: the item, its target.
    pub applied: Vec<(u32, u32)>,
    /// What the next such uses answer, in order; `Started` once empty.
    pub apply_answers: VecDeque<ItemStatus>,
    /// How many times the owned items were listed.
    pub owned_listings: usize,
    /// How many times an owned item's properties were read.
    pub property_reads: usize,
    /// How many times the spell table was asked for a spell.
    pub spell_lookups: usize,
    /// The UTC clock, Unix milliseconds.
    pub utc_ms: i64,
    /// The local time zone's offset from UTC, minutes.
    pub local_offset_minutes: i32,
    /// The plugin's own data: the meta fake's storage (`meta.storage`,
    /// shared), each write noted.
    pub storage: CountingStorage,
}

impl Default for FakeMagHost {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeMagHost {
    /// The meta fake's character in the world, its owned list complete,
    /// the clock at 0, its storage empty and available.
    #[must_use]
    pub fn new() -> Self {
        let mut meta = FakeHost::new();
        // The plugin's own data is always there.
        meta.storage = SharedStorage::new();
        let storage = CountingStorage {
            inner: meta.storage.clone(),
            writes: Vec::new(),
        };
        Self {
            meta,
            complete: true,
            all_enchantments: Vec::new(),
            loot: Vec::new(),
            now_ms: 0.0,
            identified: Vec::new(),
            identify_answers: VecDeque::new(),
            applied: Vec::new(),
            apply_answers: VecDeque::new(),
            owned_listings: 0,
            property_reads: 0,
            spell_lookups: 0,
            utc_ms: 1_762_560_000_000,
            local_offset_minutes: 0,
            storage,
        }
    }

    /// The text of every line shown in chat.
    #[must_use]
    pub fn posted_text(&self) -> Vec<String> {
        self.meta.posted_text()
    }
}

impl MetaHost for FakeMagHost {
    mosstank_meta::delegate_meta_host!(meta: log, chat_post, chat_submit, chat_compose, chat_captured, chat_add_filter, chat_remove_filter, ub_display, character, skill, attributes, enchantments, objects, object, properties, int_property, open_container, world_time, navigation, set_movement_intent, clear_movement_intent, selection, select, item_state, use_item, give_item, drop_item, move_item, salvage, corpses, owned_equipment, equip, equipment_busy, known_spells, is_spell_known, spell_component, cooldown_remaining, is_casting, has_components, cast, spell_extras, combat, hostile_targets, enter_combat_mode, fellowship, fellowship_roster, login, login_set_next, login_clear_next, logout, peer_clients, peer_casts, has_ui, register_panel, unregister_panel, ui_view_exists, ui_view_visible, ui_control_exists, ui_set_control_label, ui_set_control_visible);

    fn identify(&mut self, object_id: u32) -> ItemResult {
        self.identified.push(object_id);
        let status = self
            .identify_answers
            .pop_front()
            .unwrap_or(ItemStatus::Started);
        ItemResult::of(status)
    }

    fn owned_items(&mut self) -> Vec<InventoryItem> {
        self.owned_listings += 1;
        self.meta.owned_items()
    }

    fn apply_item(&mut self, object_id: u32, target_id: u32) -> ItemResult {
        self.applied.push((object_id, target_id));
        let status = self
            .apply_answers
            .pop_front()
            .unwrap_or(ItemStatus::Started);
        ItemResult::of(status)
    }

    fn spell(&mut self, spell_id: u32) -> Option<SpellInfo> {
        self.spell_lookups += 1;
        self.meta.spell(spell_id)
    }

    fn storage(&mut self) -> &mut dyn PluginStorage {
        &mut self.storage
    }
}

impl MagHost for FakeMagHost {
    fn owned_inventory_complete(&mut self) -> bool {
        self.complete
    }

    fn item_properties(&mut self, object_id: u32) -> Option<ItemProperties> {
        self.property_reads += 1;
        self.meta.properties.get(&object_id).cloned()
    }

    fn all_enchantments(&mut self) -> Vec<ActiveEnchantment> {
        self.all_enchantments.clone()
    }

    fn loot_contents(&mut self) -> Vec<InventoryItem> {
        self.loot.clone()
    }

    fn now_ms(&mut self) -> f64 {
        self.now_ms
    }

    fn utc_unix_ms(&mut self) -> i64 {
        self.utc_ms
    }

    fn local_offset_minutes(&mut self) -> i32 {
        self.local_offset_minutes
    }
}

/// A loot profile in memory: the verdict on each item by object id (no
/// verdict: no profile for that item), and the items it must appraise
/// before it decides.
#[derive(Debug, Default)]
pub struct FakeVerdict(pub HashMap<u32, Verdict>, pub HashSet<u32>);

impl LootVerdict for FakeVerdict {
    fn verdict(&mut self, item: &InventoryItem, _properties: &ItemProperties) -> Option<Verdict> {
        self.0.get(&item.object_id).cloned()
    }

    fn needs_identify(&mut self, item: &InventoryItem, _properties: &ItemProperties) -> bool {
        self.1.contains(&item.object_id)
    }
}

/// Storage in memory that notes every key written.
#[derive(Debug, Default)]
pub struct CountingStorage {
    /// The storage itself (shared with every clone).
    pub inner: SharedStorage,
    /// Every key written, in order.
    pub writes: Vec<String>,
}

impl PluginStorage for CountingStorage {
    fn is_available(&mut self) -> bool {
        self.inner.is_available()
    }

    fn root_path(&mut self) -> Option<String> {
        self.inner.root_path()
    }

    fn read_text(&mut self, key: &str) -> Result<Option<String>, StorageError> {
        self.inner.read_text(key)
    }

    fn list(&mut self, prefix: &str) -> Result<Vec<String>, StorageError> {
        self.inner.list(prefix)
    }

    fn write_text(&mut self, key: &str, content: &str) -> Result<(), StorageError> {
        self.writes.push(key.to_owned());
        self.inner.write_text(key, content)
    }

    fn ensure_directory(&mut self, prefix: &str) -> Result<bool, StorageError> {
        self.inner.ensure_directory(prefix)
    }

    fn delete(&mut self, key: &str) -> Result<bool, StorageError> {
        self.inner.delete(key)
    }
}
