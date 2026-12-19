//! A client kept in memory for the UB tab's tests ([`FakeUbHost`]): the
//! meta engine's fake ([`FakeHost`], every record it answers a field to
//! arrange) and the calls only the UB commands make, each recorded.

use std::collections::{HashMap, HashSet, VecDeque};

use ac_plugin_abi::character::{
    AdvancementKind, AdvancementResult, AdvancementStatus, OptionResult, OptionStatus, Skill, Vital,
};
use ac_plugin_abi::combat::{CombatMode, CombatResult};
use ac_plugin_abi::items::{
    AppraisalState, EquipmentResult, EquipmentStatus, InventoryItem, ItemResult, ItemStatus,
};
use ac_plugin_abi::magic::{CastGate, CastResult, SpellInfo};
use ac_plugin_abi::navigation::{
    MoveChannel, MoveDirection, MovePace, MoveReport, MoveUnit, NavigationStatus,
};
use ac_plugin_abi::peers::NetworkClient;
use ac_plugin_abi::social::{AllegianceResult, AllegianceState, AllegianceStatus};
use ac_plugin_abi::ui::WorldLabel;
use ac_plugin_abi::world::{Floorplan, ItemProperties, WorldObject};
use ac_plugin_abi::{CharacterInfo, LogLevel};
use mosstank_automation::{Automation, SpellCatalog};
use mosstank_formats::utl::LootRule;
use mosstank_loot::rules::{self, LootDecision};
use mosstank_meta::host::MetaHost;
pub use mosstank_meta::testing::{FakeHost, SharedStorage};
use mosstank_stores::storage::PluginStorage;

use crate::host::UbHost;

/// A client in memory.
#[derive(Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct FakeUbHost {
    /// Everything the meta engine reaches.
    pub meta: FakeHost,
    /// The client takes no chat line (`Submit` answers false).
    pub refuse_submits: bool,
    /// The chat input interceptors installed.
    pub interceptors: Vec<u32>,
    /// How many were removed.
    pub interceptors_removed: usize,
    /// Every tell to an object by its id: object and text.
    pub tells: Vec<(u32, String)>,
    /// What a tell to an object answers.
    pub tell_result: bool,
    next_interceptor: u32,
    /// Every heading the client was asked to face.
    pub faced_headings: Vec<f32>,
    /// What a face answers.
    pub face_status: NavigationStatus,
    /// Every client-driven move begun.
    pub moves: Vec<(MoveDirection, MovePace, f32, MoveUnit)>,
    /// What a move answers.
    pub move_status: NavigationStatus,
    /// Every channel stopped.
    pub stopped_moves: Vec<MoveChannel>,
    /// Every jump's power.
    pub jumps: Vec<f32>,
    /// What a jump answers.
    pub jump_status: NavigationStatus,
    /// The move report.
    pub move_report: MoveReport,
    /// The character options.
    pub character_options: Vec<(String, bool)>,
    /// What a change of an option the client has answers.
    pub option_status: OptionStatus,
    /// Every option change the client took.
    pub option_changes: Vec<(String, bool)>,
    /// What an allegiance command answers.
    pub allegiance_result: AllegianceResult,
    /// Every swear, by patron.
    pub swears: Vec<u32>,
    /// Every break, by target.
    pub breaks: Vec<u32>,
    /// Every question answered: context and choice.
    pub answered: Vec<(u32, bool)>,
    /// Every object used, in order.
    pub used: Vec<u32>,
    /// Every item applied to a target: item and target.
    pub applied: Vec<(u32, u32)>,
    /// What applying an item answers.
    pub apply_status: ItemStatus,
    /// Every container opened.
    pub opened_loot: Vec<u32>,
    /// Every container closed.
    pub closed_loot: Vec<u32>,
    /// What the open container holds.
    pub loot_contents: Vec<InventoryItem>,
    /// The open container's contents have arrived.
    pub loot_contents_ready: bool,
    /// Every item picked out of the open container, in order.
    pub pickups: Vec<u32>,
    /// What a pickup answers.
    pub pickup_status: ItemStatus,
    /// How many times the session was asked to close.
    pub close_requests: usize,
    /// What a close answers.
    pub close_result: bool,
    /// Every broadcast: line, tags, delay.
    pub broadcasts: Vec<(String, Vec<String>, i32)>,
    /// What a broadcast answers.
    pub broadcast_result: bool,
    /// The labels this client answers to, as last set.
    pub peer_tags: Vec<String>,
    /// Every push of the labels, in order.
    pub peer_tag_pushes: Vec<Vec<String>>,
    /// The leases taken: handle and capabilities.
    pub peer_leases: Vec<(u32, u32)>,
    /// Every lease ended.
    pub peer_unsubscribed: Vec<u32>,
    next_lease: u32,
    /// The other clients are read and written.
    pub peers_connected: bool,
    /// How many times the other clients were listed.
    pub peer_capture_count: usize,
    /// Every object selected, in order.
    pub selections: Vec<u32>,
    /// Cells that are sealed dungeon cells.
    pub sealed_cells: Vec<u32>,
    /// Every cell is a sealed dungeon cell.
    pub all_sealed: bool,
    /// Floorplans by landblock.
    pub floorplans: HashMap<u32, Floorplan>,
    /// How many floorplans were asked for.
    pub floorplan_requests: usize,

    // ---- the UB tools ----
    /// The shared profile folder.
    pub profiles: SharedStorage,
    /// Every give: item, target, amount.
    pub gives: Vec<(u32, u32, u32)>,
    /// What a give answers.
    pub give_status: ItemStatus,
    /// Every appraisal asked for, in order.
    pub identified: Vec<u32>,
    /// What an appraisal request answers, unless the object is refused.
    pub identify_status: ItemStatus,
    /// Objects whose appraisal the client refuses (`InvalidItem`).
    pub identify_refused: HashSet<u32>,
    /// Every merge: source, target, amount.
    pub merges: Vec<(u32, u32, u32)>,
    /// What a merge or a move answers.
    pub item_command_status: ItemStatus,
    /// A merge leaves the item commands busy until the test says otherwise.
    pub merge_makes_busy: bool,
    /// Every equip: item, location.
    pub equips: Vec<(u32, u32)>,
    /// What each equip answers, in turn; `Started` once these run out.
    pub equip_results: VecDeque<EquipmentResult>,
    /// The appraisal slot.
    pub appraisal: AppraisalState,
    /// The vitals.
    pub vitals: Vec<Vital>,
    /// Every advancement: kind, stat, cost.
    pub advances: Vec<(AdvancementKind, u32, u64)>,
    /// What an advancement answers.
    pub advance_result: AdvancementResult,
    /// The allegiance.
    pub allegiance: AllegianceState,
    /// Every label set shown, in order.
    pub label_sets: Vec<Vec<WorldLabel>>,
    /// Every stale item forgotten, in order.
    pub forgotten: Vec<u32>,
    /// What forgetting one answers.
    pub forget_result: ItemResult,
    /// The items of the container open now.
    pub open_container_items: Vec<InventoryItem>,
}

impl Default for FakeUbHost {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeUbHost {
    /// The meta fake's character in the world, every command accepted.
    #[must_use]
    pub fn new() -> Self {
        Self {
            meta: FakeHost::new(),
            refuse_submits: false,
            interceptors: Vec::new(),
            interceptors_removed: 0,
            tells: Vec::new(),
            tell_result: true,
            next_interceptor: 1,
            faced_headings: Vec::new(),
            face_status: NavigationStatus::Accepted,
            moves: Vec::new(),
            move_status: NavigationStatus::Accepted,
            stopped_moves: Vec::new(),
            jumps: Vec::new(),
            jump_status: NavigationStatus::Accepted,
            move_report: MoveReport::default(),
            character_options: Vec::new(),
            option_status: OptionStatus::Accepted,
            option_changes: Vec::new(),
            allegiance_result: AllegianceResult {
                status: AllegianceStatus::Sent,
                notice: None,
            },
            swears: Vec::new(),
            breaks: Vec::new(),
            answered: Vec::new(),
            used: Vec::new(),
            applied: Vec::new(),
            apply_status: ItemStatus::Started,
            opened_loot: Vec::new(),
            closed_loot: Vec::new(),
            loot_contents: Vec::new(),
            loot_contents_ready: false,
            pickups: Vec::new(),
            pickup_status: ItemStatus::Started,
            close_requests: 0,
            close_result: true,
            broadcasts: Vec::new(),
            broadcast_result: true,
            peer_tags: Vec::new(),
            peer_tag_pushes: Vec::new(),
            peer_leases: Vec::new(),
            peer_unsubscribed: Vec::new(),
            next_lease: 1,
            peers_connected: true,
            peer_capture_count: 0,
            selections: Vec::new(),
            sealed_cells: Vec::new(),
            all_sealed: false,
            floorplans: HashMap::new(),
            floorplan_requests: 0,
            profiles: SharedStorage::new(),
            gives: Vec::new(),
            give_status: ItemStatus::Started,
            identified: Vec::new(),
            identify_status: ItemStatus::Started,
            identify_refused: HashSet::new(),
            merges: Vec::new(),
            item_command_status: ItemStatus::Started,
            merge_makes_busy: false,
            equips: Vec::new(),
            equip_results: VecDeque::new(),
            appraisal: AppraisalState::default(),
            vitals: Vec::new(),
            advances: Vec::new(),
            advance_result: AdvancementResult {
                status: AdvancementStatus::Sent,
                notice: None,
            },
            allegiance: AllegianceState::default(),
            label_sets: Vec::new(),
            forgotten: Vec::new(),
            forget_result: ItemResult::of(ItemStatus::Completed),
            open_container_items: Vec::new(),
        }
    }

    /// The text of every line shown in chat.
    #[must_use]
    pub fn posted_text(&self) -> Vec<String> {
        self.meta.posted_text()
    }
}

impl MetaHost for FakeUbHost {
    mosstank_meta::delegate_meta_host!(meta: log, chat_post, chat_compose, chat_captured, chat_add_filter, chat_remove_filter, ub_display, character, skill, attributes, enchantments, objects, object, properties, int_property, open_container, world_time, navigation, set_movement_intent, clear_movement_intent, selection, item_state, owned_items, drop_item, salvage, corpses, owned_equipment, equipment_busy, spell, known_spells, is_spell_known, spell_component, cooldown_remaining, is_casting, has_components, cast, spell_extras, combat, hostile_targets, enter_combat_mode, fellowship, fellowship_roster, login, login_set_next, login_clear_next, logout, peer_casts, has_ui, register_panel, unregister_panel, ui_view_exists, ui_view_visible, ui_control_exists, ui_set_control_label, ui_set_control_visible, storage);

    fn chat_submit(&mut self, line: &str) -> bool {
        if self.refuse_submits {
            return false;
        }
        self.meta.chat_submit(line)
    }

    fn identify(&mut self, object_id: u32) -> ItemResult {
        self.identified.push(object_id);
        if self.identify_refused.contains(&object_id) {
            return ItemResult::of(ItemStatus::InvalidItem);
        }
        ItemResult::of(self.identify_status)
    }

    fn select(&mut self, object_id: u32) -> bool {
        self.selections.push(object_id);
        self.meta.select(object_id)
    }

    fn use_item(&mut self, object_id: u32) -> ItemResult {
        self.used.push(object_id);
        self.meta.use_item(object_id)
    }

    fn apply_item(&mut self, object_id: u32, target_id: u32) -> ItemResult {
        self.applied.push((object_id, target_id));
        self.meta.apply_item(object_id, target_id);
        ItemResult::of(self.apply_status)
    }

    fn give_item(&mut self, object_id: u32, target_id: u32, amount: u32) -> ItemResult {
        self.gives.push((object_id, target_id, amount));
        ItemResult::of(self.give_status)
    }

    fn move_item(
        &mut self,
        object_id: u32,
        container_id: u32,
        amount: u32,
        placement: i32,
        join_stack: bool,
    ) -> ItemResult {
        self.meta
            .move_item(object_id, container_id, amount, placement, join_stack);
        ItemResult::of(self.item_command_status)
    }

    fn equip(&mut self, object_id: u32, location: u32) -> EquipmentResult {
        self.equips.push((object_id, location));
        self.meta.equip(object_id, location);
        self.equip_results.pop_front().unwrap_or(EquipmentResult {
            status: EquipmentStatus::Started,
            notice: None,
        })
    }

    fn peer_clients(&mut self) -> Vec<NetworkClient> {
        self.peer_capture_count += 1;
        self.meta.peer_clients()
    }
}

impl UbHost for FakeUbHost {
    fn chat_add_interceptor(&mut self) -> Result<u32, String> {
        let handle = self.next_interceptor;
        self.next_interceptor += 1;
        self.interceptors.push(handle);
        Ok(handle)
    }

    fn chat_remove_interceptor(&mut self, handle: u32) -> bool {
        let before = self.interceptors.len();
        self.interceptors.retain(|installed| *installed != handle);
        let removed = before != self.interceptors.len();
        if removed {
            self.interceptors_removed += 1;
        }
        removed
    }

    fn chat_tell_object(&mut self, object_id: u32, text: &str) -> bool {
        self.tells.push((object_id, text.to_owned()));
        self.tell_result
    }

    fn face_heading(&mut self, heading_degrees: f32) -> NavigationStatus {
        self.faced_headings.push(heading_degrees);
        self.face_status
    }

    fn move_by(
        &mut self,
        direction: MoveDirection,
        pace: MovePace,
        amount: f32,
        unit: MoveUnit,
    ) -> NavigationStatus {
        self.moves.push((direction, pace, amount, unit));
        self.move_status
    }

    fn stop_moving_channel(&mut self, channel: MoveChannel) -> NavigationStatus {
        self.stopped_moves.push(channel);
        NavigationStatus::Accepted
    }

    fn jump(&mut self, power: f32) -> NavigationStatus {
        self.jumps.push(power);
        self.jump_status
    }

    fn move_report(&mut self) -> MoveReport {
        self.move_report.clone()
    }

    fn skills(&mut self) -> Vec<Skill> {
        self.meta.skills.clone()
    }

    fn character_options(&mut self) -> Vec<(String, bool)> {
        self.character_options.clone()
    }

    fn set_character_option(&mut self, name: &str, value: bool) -> OptionResult {
        let status = self.option_status;
        let Some((_, held)) = self
            .character_options
            .iter_mut()
            .find(|(option, _)| option.eq_ignore_ascii_case(name))
        else {
            return OptionResult {
                status: OptionStatus::UnknownOption,
                notice: None,
            };
        };
        if status == OptionStatus::Accepted {
            *held = value;
            self.option_changes.push((name.to_owned(), value));
        }
        OptionResult {
            status,
            notice: None,
        }
    }

    fn allegiance_swear(&mut self, patron_id: u32) -> AllegianceResult {
        self.swears.push(patron_id);
        self.allegiance_result.clone()
    }

    fn allegiance_break(&mut self, target_id: u32) -> AllegianceResult {
        self.breaks.push(target_id);
        self.allegiance_result.clone()
    }

    fn answer_dialog(&mut self, context_id: u32, accept: bool) -> bool {
        self.answered.push((context_id, accept));
        true
    }

    fn open_loot(&mut self, container_id: u32) -> ItemResult {
        self.opened_loot.push(container_id);
        ItemResult::of(ItemStatus::Started)
    }

    fn close_loot(&mut self, container_id: u32) -> ItemResult {
        self.closed_loot.push(container_id);
        ItemResult::of(ItemStatus::Started)
    }

    fn loot_contents_ready(&mut self) -> bool {
        self.loot_contents_ready
    }

    fn loot_contents(&mut self) -> Vec<InventoryItem> {
        self.loot_contents.clone()
    }

    fn loot_pickup(&mut self, object_id: u32) -> ItemResult {
        self.pickups.push(object_id);
        ItemResult::of(self.pickup_status)
    }

    fn request_close(&mut self) -> bool {
        self.close_requests += 1;
        self.close_result
    }

    fn broadcast_command(&mut self, line: &str, tags: &[String], delay_ms: i32) -> bool {
        self.broadcasts
            .push((line.to_owned(), tags.to_vec(), delay_ms));
        self.broadcast_result
    }

    fn set_peer_tags(&mut self, tags: &[String]) -> bool {
        self.peer_tags = tags.to_vec();
        self.peer_tag_pushes.push(tags.to_vec());
        true
    }

    fn peer_subscribe(&mut self, capabilities: u32) -> Option<u32> {
        let handle = self.next_lease;
        self.next_lease += 1;
        self.peer_leases.push((handle, capabilities));
        Some(handle)
    }

    fn peer_unsubscribe(&mut self, handle: u32) -> bool {
        self.peer_unsubscribed.push(handle);
        true
    }

    fn peers_connected(&mut self) -> bool {
        self.peers_connected
    }

    fn is_sealed_dungeon(&mut self, cell_id: u32) -> bool {
        self.all_sealed || self.sealed_cells.contains(&cell_id)
    }

    fn dungeon_floorplan(&mut self, landblock_id: u32) -> Option<Floorplan> {
        self.floorplan_requests += 1;
        self.floorplans.get(&(landblock_id & 0xFFFF_0000)).cloned()
    }

    fn loot_rule_matches(
        &mut self,
        rule: &LootRule,
        item: &InventoryItem,
        properties: &ItemProperties,
    ) -> bool {
        rules::rule_matches(rule, item, properties, Some(self)).0
    }

    fn loot_rule_early_match(
        &mut self,
        rule: &LootRule,
        item: &InventoryItem,
        properties: &ItemProperties,
    ) -> (bool, bool) {
        rules::rule_early_match(rule, item, properties, Some(self))
    }

    fn loot_needs_identify(
        &mut self,
        item: &InventoryItem,
        properties: &ItemProperties,
        rules: &[LootRule],
    ) -> bool {
        rules::needs_identify(item, properties, rules, Some(self))
    }

    fn loot_decide(
        &mut self,
        item: &InventoryItem,
        properties: &ItemProperties,
        rules: &[LootRule],
        owned: &[InventoryItem],
    ) -> Option<LootDecision> {
        rules::decide(item, properties, rules, owned, None, Some(self)).0
    }

    fn profile_storage(&mut self) -> &mut dyn PluginStorage {
        &mut self.profiles
    }

    fn merge_items(&mut self, source_id: u32, target_id: u32, amount: u32) -> ItemResult {
        self.merges.push((source_id, target_id, amount));
        if self.merge_makes_busy {
            self.meta.item_state.is_busy = true;
        }
        ItemResult::of(self.item_command_status)
    }

    fn open_container_items(&mut self) -> Vec<InventoryItem> {
        self.open_container_items.clone()
    }

    fn appraisal(&mut self) -> AppraisalState {
        self.appraisal.clone()
    }

    fn forget_stale_item(&mut self, object_id: u32) -> ItemResult {
        self.forgotten.push(object_id);
        self.forget_result.clone()
    }

    fn vitals(&mut self) -> Vec<Vital> {
        self.vitals.clone()
    }

    fn advance(&mut self, kind: AdvancementKind, stat_id: u32, cost: u64) -> AdvancementResult {
        self.advances.push((kind, stat_id, cost));
        self.advance_result.clone()
    }

    fn allegiance(&mut self) -> AllegianceState {
        self.allegiance.clone()
    }

    fn show_labels(&mut self, labels: &[WorldLabel]) -> bool {
        self.label_sets.push(labels.to_vec());
        true
    }
}

impl SpellCatalog for FakeUbHost {
    fn known_self_buffs(&mut self) -> Vec<SpellInfo> {
        self.meta.known_self_buffs.clone()
    }

    fn try_get(&mut self, spell_id: u32) -> Option<SpellInfo> {
        self.meta.spells.get(&spell_id).cloned()
    }

    fn is_known(&mut self, spell_id: u32) -> bool {
        MetaHost::is_spell_known(self, spell_id)
    }
}

/// The rules' view of the same fake: every read is the meta fake's record.
impl Automation for FakeUbHost {
    fn is_available(&mut self) -> bool {
        self.meta.character.is_some()
    }

    fn character(&mut self) -> CharacterInfo {
        self.meta.character.clone().unwrap_or_default()
    }

    fn skills(&mut self) -> Vec<Skill> {
        self.meta.skills.clone()
    }

    fn spells(&mut self) -> &mut dyn SpellCatalog {
        self
    }

    fn evaluate_gate(&mut self, _spell_id: u32, _target: Option<u32>) -> CastGate {
        CastGate::Unavailable
    }

    fn cast(&mut self, spell_id: u32, target: Option<u32>) -> bool {
        MetaHost::cast(self, spell_id, target.unwrap_or(0)) == CastResult::Sent
    }

    fn combat_mode(&mut self) -> CombatMode {
        self.meta.combat_mode
    }

    fn enter_combat_mode(&mut self, mode: CombatMode) -> CombatResult {
        MetaHost::enter_combat_mode(self, mode)
    }

    fn items_available(&mut self) -> bool {
        self.meta.item_state.is_available
    }

    fn items_busy(&mut self) -> bool {
        self.meta.item_state.is_busy
    }

    fn owned_items(&mut self) -> Vec<InventoryItem> {
        self.meta.owned_items.clone()
    }

    fn use_item(&mut self, object_id: u32) -> ItemResult {
        MetaHost::use_item(self, object_id)
    }

    fn apply_item(&mut self, object_id: u32, target_id: u32) -> ItemResult {
        MetaHost::apply_item(self, object_id, target_id)
    }

    fn item_properties(&mut self, object_id: u32) -> Option<ItemProperties> {
        self.meta.properties.get(&object_id).cloned()
    }

    fn objects_available(&mut self) -> bool {
        true
    }

    fn object(&mut self, object_id: u32) -> Option<WorldObject> {
        MetaHost::object(self, object_id)
    }

    fn post_system_message(&mut self, text: &str) {
        self.meta.chat_post(text, 0);
    }

    fn log_info(&mut self, text: &str) {
        self.meta.log(LogLevel::Info, text);
    }

    fn log_warn(&mut self, text: &str) {
        self.meta.log(LogLevel::Warn, text);
    }
}
