//! The Mag tab and the Inventory window in the shell: the client's events
//! and the frame reach the Mag features here, and the loaded loot profile
//! answers the item-info line through [`ShellVerdict`].

use ac_plugin_abi::items::InventoryItem;
use ac_plugin_abi::world::ItemProperties;
use mosstank_combat::controller::Ctx;
use mosstank_formats::utl::{LootAction, LootRule};
use mosstank_loot::controller;
use mosstank_loot::host::LootHost;
use mosstank_mag::combat::CombatSettings;
use mosstank_mag::combat::gui::{CombatGui, CombatPage, StatsPage};
use mosstank_mag::host::{LootVerdict, MagHost, Verdict};
use mosstank_mag::identify::IdentifyQueue;
use mosstank_mag::inventory_search::InfoSettings;
use mosstank_mag::printer::{IdentCall, PrintSettings, Printer};
use mosstank_mag::settings;
use mosstank_settings::model::LootSettings;
use mosstank_ub::catalog::UbCatalog;

use super::rules::{TankCx, combat_ctx};
use crate::client::TankClient;

/// The Inventory window's id.
pub(crate) const INVENTORY_WINDOW: &str = "inventory";

/// How near a monster keeps the macro from dropping to peace for the
/// Aetheria revealer, metres, when the profile fights nearer still.
const AETHERIA_MONSTER_METRES: f64 = 10.0;

/// The loot profile MossTank loots by, as the item-info line asks it: the
/// looter's own decision ([`controller::profile_decision`]): the first
/// matching rule, or the external classifier the looter is set to.
pub(crate) struct ShellVerdict<'a> {
    /// The profile's rules.
    pub(crate) rules: &'a [LootRule],
    /// The external classifier the looter asks instead, blank for none.
    pub(crate) external_classifier_id: &'a str,
    /// A profile is active (`profile_active`); without one there is no
    /// verdict.
    pub(crate) profile_loaded: bool,
    /// What the character owns, for the keep-up-to counts.
    pub(crate) owned: &'a [InventoryItem],
    /// The client, for the requirements that read the character and the
    /// external classifier.
    pub(crate) host: &'a mut dyn LootHost,
}

impl ShellVerdict<'_> {
    /// The rule UB's item description names (`LootAction.RuleName`): the
    /// one the looter's decision names, whatever it says to do with the
    /// item; blank without a profile or when no rule names the item.
    pub(crate) fn described_rule(
        &mut self,
        item: &InventoryItem,
        properties: &ItemProperties,
    ) -> String {
        self.verdict(item, properties)
            .map(|verdict| verdict.rule_name)
            .unwrap_or_default()
    }
}

impl LootVerdict for ShellVerdict<'_> {
    fn verdict(&mut self, item: &InventoryItem, properties: &ItemProperties) -> Option<Verdict> {
        if !self.profile_loaded {
            return None;
        }
        let (decision, refusal) = controller::profile_decision(
            &mut *self.host,
            item,
            properties,
            self.rules,
            self.external_classifier_id,
            self.owned,
            None,
        );
        Some(match decision {
            Some(decision) => Verdict {
                keep: true,
                salvage: decision.action == LootAction::Salvage,
                rule_name: decision.rule_name,
            },
            // A declining rule, or one at its keep-up-to limit, still names
            // itself; no rule names nothing.
            None => Verdict {
                keep: false,
                salvage: false,
                rule_name: refusal.rule_name,
            },
        })
    }

    fn needs_identify(&mut self, item: &InventoryItem, properties: &ItemProperties) -> bool {
        self.profile_loaded
            && controller::profile_needs_identify(
                &mut *self.host,
                item,
                properties,
                self.rules,
                self.external_classifier_id,
            )
    }
}

/// The client and the loaded loot profile for one Mag call: the printer
/// reaches the client, and the profile through a [`ShellVerdict`] made per
/// question (both borrow the same client). The owned items, for the
/// keep-up-to counts and the identified item's record, are listed once a
/// call.
struct ShellIdentCall<'a> {
    client: &'a mut dyn TankClient,
    loot: &'a LootSettings,
    owned: Option<Vec<InventoryItem>>,
}

impl IdentCall for ShellIdentCall<'_> {
    fn host(&mut self) -> &mut dyn MagHost {
        self.client.mag()
    }

    fn owned(&mut self) -> &[InventoryItem] {
        let client = &mut *self.client;
        self.owned.get_or_insert_with(|| client.mag().owned_items())
    }

    fn verdict(&mut self, item: &InventoryItem, properties: &ItemProperties) -> Option<Verdict> {
        if !self.loot.profile_active {
            return None;
        }
        let client = &mut *self.client;
        let owned = self.owned.get_or_insert_with(|| client.mag().owned_items());
        ShellVerdict {
            rules: &self.loot.rules,
            external_classifier_id: &self.loot.external_classifier_id,
            profile_loaded: true,
            owned,
            host: client.looter(),
        }
        .verdict(item, properties)
    }

    fn needs_identify(&mut self, item: &InventoryItem, properties: &ItemProperties) -> bool {
        ShellVerdict {
            rules: &self.loot.rules,
            external_classifier_id: &self.loot.external_classifier_id,
            profile_loaded: self.loot.profile_active,
            owned: &[],
            host: self.client.looter(),
        }
        .needs_identify(item, properties)
    }
}

impl TankCx<'_> {
    /// The `Mag.ItemInfoOnIdent` settings, from the UB settings catalogue.
    fn item_info_settings(&self) -> PrintSettings {
        let catalog = &self.ub.catalog;
        PrintSettings {
            enabled: UbCatalog::flag(catalog, settings::ITEM_INFO_ENABLED),
            show_buffed_values: UbCatalog::flag(catalog, settings::ITEM_INFO_SHOW_BUFFED),
            show_value_and_burden: UbCatalog::flag(catalog, settings::ITEM_INFO_VALUE_BURDEN),
            left_click_ident: UbCatalog::flag(catalog, settings::ITEM_INFO_LEFT_CLICK),
        }
    }

    /// Runs `f` with the printer, the identify queue and the client with
    /// the loaded loot profile.
    fn with_printer(
        &mut self,
        f: impl FnOnce(&mut Printer, &mut IdentifyQueue, &mut dyn IdentCall),
    ) {
        let loot = &self.core.settings.inventory.loot;
        let mut call = ShellIdentCall {
            client: &mut *self.client,
            loot,
            owned: None,
        };
        let mag = &mut *self.mag;
        f(&mut mag.printer, &mut mag.identify, &mut call);
    }

    /// The settings the Inventory window's item texts are made with (the
    /// item info line's).
    pub(crate) fn inventory_info_settings(&self) -> InfoSettings {
        let settings = self.item_info_settings();
        InfoSettings {
            show_buffed_values: settings.show_buffed_values,
            show_value_and_burden: settings.show_value_and_burden,
        }
    }

    /// The Inventory window is shown (a dock button toggles it, which raises
    /// no event: the client is asked).
    pub(crate) fn inventory_shown(&mut self) -> bool {
        self.client.mag().ui_view_visible(INVENTORY_WINDOW)
    }

    /// The `Mag.InventoryManagement.InventoryLogger` setting.
    fn inventory_logger_enabled(&self) -> bool {
        UbCatalog::flag(&self.ub.catalog, settings::INVENTORY_LOGGER)
    }

    /// The `Mag.CombatTracker` settings the tracker reads.
    fn combat_settings(&self) -> CombatSettings {
        CombatSettings {
            persistent: UbCatalog::flag(&self.ub.catalog, settings::COMBAT_PERSISTENT),
            export_on_logoff: UbCatalog::flag(&self.ub.catalog, settings::COMBAT_EXPORT_ON_LOGOFF),
            sort_alphabetically: UbCatalog::flag(&self.ub.catalog, settings::COMBAT_SORT_ALPHA),
        }
    }

    /// The Combat page's "Export Current Stats" button: the current stats
    /// to a file named for the minute, and `Stats exported to: <path>` in
    /// chat. The key written, `None` when there was nothing to write.
    pub(crate) fn export_current_combat_stats(&mut self) -> Option<String> {
        self.mag.combat.export_current(self.client.mag(), true)
    }

    /// The Combat page's stats tab shown, if one is.
    fn combat_stats_shown(&self) -> Option<StatsPage> {
        if self.core.panel.active_tab != super::panel::TankTab::Mag
            || self.mag.sub_page != mosstank_mag::MagSubPage::Combat
        {
            return None;
        }
        Self::stats_page(self.mag.combat_page)
    }

    /// The tracker a Combat tab lists (none for Options).
    fn stats_page(page: CombatPage) -> Option<StatsPage> {
        match page {
            CombatPage::Current => Some(StatsPage::Current),
            CombatPage::Persistent => Some(StatsPage::Persistent),
            CombatPage::Options => None,
        }
    }

    /// The lists the Combat page's stats tab shows (the current stats'
    /// while Options is shown).
    pub(crate) fn combat_list(&self) -> &CombatGui {
        let page = Self::stats_page(self.mag.combat_page).unwrap_or(StatsPage::Current);
        self.mag.combat.gui(page)
    }

    /// The combat lists follow their trackers (the names, every frame), and
    /// the stats tab shown works its numbers out; its bindings only read
    /// them.
    pub(crate) fn refresh_combat_page(&mut self) {
        let sort = self.combat_settings().sort_alphabetically;
        self.mag.combat.follow_pages(sort);
        if let Some(page) = self.combat_stats_shown() {
            self.mag.combat.refresh_page(page);
        }
    }

    /// A click on the Combat page's monster list.
    pub(crate) fn click_combat_row(&mut self, row: usize) {
        let sort = self.combat_settings().sort_alphabetically;
        if let Some(page) = self.combat_stats_shown() {
            self.mag.combat.click_monster(page, row, sort);
        }
    }

    /// A client event, for the Mag features: the inventory logger's login,
    /// changes and logoff; the mana list's login, logoff, changes and
    /// system lines; the Inv. Items page's login, logoff and changes; the
    /// identify chat line's selections, appraisals and opened containers;
    /// the combat tracker's chat lines, login (the persistent stats read
    /// in) and logoff (written, and the current ones exported).
    pub(crate) fn mag_event(&mut self, event: &ac_plugin_abi::Event) {
        use ac_plugin_abi::Event;
        use ac_plugin_abi::world::ObjectChangeKind;
        match event {
            Event::LoginComplete => {
                self.mag.inventory_log.on_login_complete();
                let mag = &mut *self.mag;
                mag.mana.on_login(self.client.mag(), &mut mag.identify);
                mag.inv_items.on_login(self.client.mag());
                let combat = self.combat_settings();
                self.mag.combat.on_login_complete(self.client.mag(), combat);
            }
            Event::Logoff => {
                self.mag_logoff_writes();
                self.mag.mana.reset();
                self.mag.inv_items.on_logoff();
            }
            Event::ObjectChanged(change) => {
                let enabled = self.inventory_logger_enabled();
                let mag = &mut *self.mag;
                mag.inventory_search.on_object_changed(change);
                mag.inventory_log
                    .on_object_changed(change, &mut mag.identify, enabled);
                mag.mana
                    .on_object_changed(self.client.mag(), change, &mut mag.identify);
                mag.inv_items.on_object_changed(self.client.mag(), change);
                mag.aetheria.on_object_changed(change);
            }
            Event::ChatReceived(line) => {
                let mag = &mut *self.mag;
                mag.mana.on_chat(line, &mut mag.identify);
                mag.combat.on_chat(self.client.mag(), line);
            }
            _ => {}
        }
        match event {
            Event::SelectionChanged(change) if change.selected.is_some_and(|id| id != 0) => {
                let settings = self.item_info_settings();
                let now = self.client.mag().now_ms();
                let mag = &mut *self.mag;
                mag.printer.on_selection(
                    &mut mag.identify,
                    change.selected,
                    change.source,
                    now,
                    settings,
                );
            }
            Event::ObjectChanged(change) if change.kind == ObjectChangeKind::IdentReceived => {
                let Some(object) = &change.current else {
                    return;
                };
                let settings = self.item_info_settings();
                let now = self.client.mag().now_ms();
                self.with_printer(|printer, queue, call| {
                    printer.on_ident(call, queue, object, now, settings);
                });
            }
            Event::ContainerOpened(container) => {
                let enabled = self.item_info_settings().enabled;
                if !enabled {
                    return;
                }
                let host = self.client.mag();
                let now = host.now_ms();
                if let Some(opened) = host.object(*container) {
                    self.mag
                        .printer
                        .on_container_opened(&opened.name, now, enabled);
                }
            }
            _ => {}
        }
    }

    /// One frame of the Mag features' cheap work, with the character in the
    /// world: the container scan, the items put on for the mana list, the
    /// Inv. Items page's counts and refresh, the combat lists following
    /// their trackers' names, the identify queue and the Mana page. The
    /// work a tick's worth at a time is [`Self::mag_background_tick`]'s.
    pub(crate) fn mag_tick(&mut self) {
        if !self.mag.printer.is_idle() {
            let settings = self.item_info_settings();
            let now = self.client.mag().now_ms();
            self.with_printer(|printer, queue, call| printer.tick(call, queue, now, settings));
        }
        let mag = &mut *self.mag;
        if mag.mana.needs_tick() {
            mag.mana.tick(self.client.mag(), &mut mag.identify);
        }
        mag.inv_items.tick(self.client.mag());
        if !self.mag.identify.is_empty() {
            let looter_busy = self.core.loot.is_identifying();
            self.mag.identify.tick(self.client.mag(), looter_busy);
        }
        self.mana_overlay_frame();
        self.refresh_mana_page();
        self.refresh_inv_items_page();
        let sort = self.combat_settings().sort_alphabetically;
        self.mag.combat.follow_pages(sort);
    }

    /// The macro's idle turn for the Aetheria revealer: with something to
    /// reveal and no monster around (within the distance the macro fights or
    /// walks to one, 10 m at least), the turn is held, so the route stands
    /// still, and the character drops to peace. [`Self::aetheria_frame`]
    /// does the revealing.
    pub(crate) fn claim_aetheria_turn(&mut self, can_act: bool) -> bool {
        if !can_act
            || !self.mag.aetheria.is_pending()
            || !UbCatalog::flag(&self.ub.catalog, settings::AETHERIA_REVEALER)
        {
            return false;
        }
        let combat = &self.core.settings.combat;
        let range = self
            .core
            .combat
            .attack_range(combat)
            .max(self.core.combat.approach_range(combat))
            .max(AETHERIA_MONSTER_METRES);
        #[allow(clippy::cast_possible_truncation)]
        let monsters = self.client.rules().hostile_targets(range as f32);
        if !monsters.is_empty() || !self.mag.aetheria.wants_turn(self.client.mag()) {
            return false;
        }
        let core = &mut *self.core;
        let mut ctx: Ctx<'_> = combat_ctx!(self.client, core);
        core.combat.ready_to_act_in_peace(&mut ctx);
        true
    }

    /// The Aetheria revealer's frame, after the macro's pass: not while the
    /// character can do nothing in the world, a tool or a command jump owns
    /// it, or a buff burst runs.
    pub(crate) fn aetheria_frame(&mut self) {
        if self.core.world_hold.is_none()
            && !self.core.prologue_owns_action
            && !self.core.buff_rule.is_bursting()
            && UbCatalog::flag(&self.ub.catalog, settings::AETHERIA_REVEALER)
        {
            self.mag.aetheria.tick(self.client.mag());
        }
    }

    /// One tick's worth of the Mag features' background work, on a tick
    /// MossTank's own work left light: the first of the inventory logger's
    /// batch, the Inventory window's reading and matching, the combat
    /// tracker's tick (its patterns compiled a few at a time, the lines that
    /// waited for them, the persistent stats read in a part at a time, their
    /// 10-minute save), and the Combat page shown worked out. True when one
    /// did a tick's worth of work.
    pub(crate) fn mag_background_tick(&mut self) -> bool {
        let enabled = self.inventory_logger_enabled();
        let mag = &mut *self.mag;
        if mag
            .inventory_log
            .tick(self.client.mag(), &mut mag.identify, enabled)
        {
            return true;
        }
        let shown = self.inventory_shown();
        let settings = self.inventory_info_settings();
        if shown {
            // The loot profile the item info line judges by gives each
            // weapon its OD (none loaded: no OD).
            let loot = &self.core.settings.inventory.loot;
            let rules: &[LootRule] = if loot.profile_active {
                &loot.rules
            } else {
                &[]
            };
            let now = self.client.mag().now_ms();
            self.mag.inventory_search.set_loot_rules(rules, now);
        }
        if self
            .mag
            .inventory_search
            .tick(self.client.mag(), shown, settings)
        {
            return true;
        }
        let combat = self.combat_settings();
        if self.mag.combat.tick(self.client.mag(), combat) {
            return true;
        }
        let Some(page) = self.combat_stats_shown() else {
            return false;
        };
        if !self.mag.combat.gui(page).needs_refresh() {
            return false;
        }
        self.mag.combat.refresh_page(page);
        true
    }

    /// What logging off writes: the inventory log, the persistent combat
    /// stats and the current ones' export.
    fn mag_logoff_writes(&mut self) {
        let enabled = self.inventory_logger_enabled();
        self.mag.inventory_log.on_logoff(self.client.mag(), enabled);
        let combat = self.combat_settings();
        self.mag.combat.on_logoff(self.client.mag(), combat);
    }

    /// The plugin stops with the character in the world: what logging off
    /// writes, unless the logoff wrote it (the inventory log and the combat
    /// stats each once a login).
    pub(crate) fn mag_stopped_in_world(&mut self) {
        let enabled = self.inventory_logger_enabled();
        self.mag.inventory_log.on_logoff(self.client.mag(), enabled);
        if self.mag.combat.is_logged_in() {
            let combat = self.combat_settings();
            self.mag.combat.on_logoff(self.client.mag(), combat);
        }
    }

    /// The character left the world: the appraisals it waited on, the
    /// identify line's state, the inventory logger's, the mana list's and
    /// the Inventory window's rows, and the combat stats are forgotten.
    pub(crate) fn mag_session_ended(&mut self) {
        self.mag.combat.reset();
        self.mag.identify.clear();
        self.mag.printer.reset();
        self.mag.inventory_log.reset();
        self.mag.inventory_search.reset();
        self.mag.mana.reset();
        // The overlay is hidden with the character, its icons let go; the
        // next session draws it again while its setting is on.
        let mut ui = self.ub.canvases.recorder();
        self.mag.mana_overlay.reset(&mut ui);
        self.ub.canvases.flush(self.client);
        self.mag.inv_items.reset();
        self.mag.aetheria.reset();
    }

    /// The Mana page is shown.
    fn mana_page_shown(&self) -> bool {
        self.core.panel.active_tab == super::panel::TankTab::Mag
            && self.mag.sub_page == mosstank_mag::MagSubPage::Mana
    }

    /// Builds the Mana page's values while it is shown: once a frame, and
    /// when an action shows it; its bindings only read them.
    pub(crate) fn refresh_mana_page(&mut self) {
        if self.mana_page_shown() {
            self.mag.mana.refresh(self.client.mag());
        }
    }

    /// The mana overlay, once a frame and when its box changes: drawn on
    /// the game while its setting is on, at its kept place, with the Mana
    /// page's rows (built for it whether the page is shown or not).
    pub(crate) fn mana_overlay_frame(&mut self) {
        let catalog = &self.ub.catalog;
        let wanted = UbCatalog::flag(catalog, settings::MANA_SHOW_OVERLAY);
        if !self.core.window_attached {
            // Nobody sees it: the first frame with a window draws it.
            if wanted {
                self.mag.mana.work_out_states(self.client.mag());
            }
            return;
        }
        let place = (
            UbCatalog::value(catalog, settings::MANA_OVERLAY_X).as_int32(),
            UbCatalog::value(catalog, settings::MANA_OVERLAY_Y).as_int32(),
        );
        if wanted {
            self.mag.mana.refresh(self.client.mag());
        }
        let mag = &mut *self.mag;
        let mut ui = self.ub.canvases.recorder();
        mag.mana_overlay
            .on_frame(&mut ui, wanted, place, &mag.mana.view().rows);
    }

    /// Builds the Inv. Items page's values while it is shown (its cells are
    /// worked out as Mag-Tools drew them, shown or not); its bindings only
    /// read them.
    pub(crate) fn refresh_inv_items_page(&mut self) {
        if self.core.panel.active_tab == super::panel::TankTab::Mag
            && self.mag.sub_page == mosstank_mag::MagSubPage::InvItems
        {
            self.mag.inv_items.refresh();
        }
    }
}

#[cfg(test)]
mod tests {
    use ac_plugin_abi::calls;
    use ac_plugin_abi::items::{LootAction as PublicLootAction, LootClassification};
    use openac_plugin::Host;
    use openac_plugin::testing::FakeHost;

    use super::*;
    use crate::automation::HostAutomation;

    fn rule(name: &str, action: LootAction) -> LootRule {
        let mut rule = LootRule::named(name, "*");
        rule.action = action;
        rule
    }

    fn ring() -> InventoryItem {
        InventoryItem {
            object_id: 7,
            name: "Ring".to_owned(),
            ..InventoryItem::default()
        }
    }

    /// The verdict with the rules, or the external classifier `classifier`
    /// answering `answer`.
    fn verdict_by(
        rules: &[LootRule],
        profile_loaded: bool,
        classifier: &str,
        answer: Option<LootClassification>,
    ) -> (Option<Verdict>, bool) {
        let mut fake = FakeHost::new("acdream.mosstank");
        fake.set_reply::<calls::LootClassify>(&answer);
        let mut host = Host::with_transport(&mut fake);
        let mut client = HostAutomation::new(&mut host);
        let mut shell = ShellVerdict {
            rules,
            external_classifier_id: classifier,
            profile_loaded,
            owned: &[],
            host: &mut client,
        };
        let properties = ItemProperties::default();
        let verdict = shell.verdict(&ring(), &properties);
        let needs = shell.needs_identify(&ring(), &properties);
        (verdict, needs)
    }

    fn verdict(rules: &[LootRule], profile_loaded: bool) -> Option<Verdict> {
        verdict_by(rules, profile_loaded, "", None).0
    }

    #[test]
    fn an_external_classifier_decides_as_the_looter_asks_it() {
        // The looter's own path (`decide_item` with an external classifier
        // named): its classification, its rule name.
        let answer = LootClassification {
            matched: true,
            action: PublicLootAction::Salvage,
            rule_name: "Their Salvage".to_owned(),
            priority: 1,
            keep_count: 0,
        };
        let (verdict, needs) = verdict_by(
            &[rule("Junk", LootAction::NoLoot)],
            true,
            "other.plugin",
            Some(answer),
        );
        assert_eq!(
            verdict,
            Some(Verdict {
                keep: true,
                rule_name: "Their Salvage".to_owned(),
                salvage: true,
            })
        );
        // The looter always appraises for an external classifier.
        assert!(needs);
    }

    #[test]
    fn an_external_classifier_that_matches_nothing_names_no_rule() {
        let (verdict, _) = verdict_by(
            &[rule("Rings", LootAction::Keep)],
            true,
            "other.plugin",
            None,
        );
        assert_eq!(
            verdict,
            Some(Verdict {
                keep: false,
                rule_name: String::new(),
                salvage: false,
            })
        );
    }

    #[test]
    fn a_keeping_rule_keeps_and_names_itself() {
        // (rules, keep, rule name, salvage): a keeping rule keeps, a salvage
        // rule keeps to salvage, a declining rule keeps nothing but still
        // names itself, and no matching rule keeps nothing with no name.
        let rows: [(&[LootRule], bool, &str, bool); 4] = [
            (&[rule("Rings", LootAction::Keep)], true, "Rings", false),
            (
                &[rule("Salvage", LootAction::Salvage)],
                true,
                "Salvage",
                true,
            ),
            (&[rule("Junk", LootAction::NoLoot)], false, "Junk", false),
            (&[], false, "", false),
        ];
        for (rules, keep, rule_name, salvage) in rows {
            assert_eq!(
                verdict(rules, true),
                Some(Verdict {
                    keep,
                    rule_name: rule_name.to_owned(),
                    salvage,
                }),
                "{rule_name:?}"
            );
        }
    }

    #[test]
    fn without_a_profile_there_is_no_verdict() {
        assert_eq!(verdict(&[rule("Rings", LootAction::Keep)], false), None);
    }

    /// The rule UB's item description names.
    fn described(rules: &[LootRule], profile_loaded: bool) -> String {
        let mut fake = FakeHost::new("acdream.mosstank");
        let mut host = Host::with_transport(&mut fake);
        let mut client = HostAutomation::new(&mut host);
        ShellVerdict {
            rules,
            external_classifier_id: "",
            profile_loaded,
            owned: &[],
            host: &mut client,
        }
        .described_rule(&ring(), &ItemProperties::default())
    }

    #[test]
    fn the_description_names_the_deciding_rule_whatever_it_says_to_do() {
        assert_eq!(described(&[rule("Rings", LootAction::Keep)], true), "Rings");
        assert_eq!(described(&[rule("Junk", LootAction::NoLoot)], true), "Junk");
        assert_eq!(described(&[], true), "");
        // Without a profile the description names no rule.
        assert_eq!(described(&[rule("Rings", LootAction::Keep)], false), "");
    }
}
