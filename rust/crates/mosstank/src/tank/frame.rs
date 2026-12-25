//! The frame (`MossTankPanel.OnTick` and the loop around it): the session's
//! edges, the receipts that wake the pass, the cast tracker, the hold on
//! the pass while a transaction is in flight, the movers and the swing
//! stepped on the host's frame, and the macro's start, stop and death.
//!
//! The session's own records (the action history, the kill statistics, the
//! game database check, the published meta state) are in `session`, the
//! peer features in `peers`, the route drawn in the world in `nav_lines`.

use mosstank_automation::cast_tracker::SpellCastTracker;
use mosstank_buffs::buff_rule::BuffTurn;
use mosstank_buffs::mana::ManaTurn;
use mosstank_buffs::recharge_controller::VitalTurn;

use mosstank_combat::mover::CreepSettings;
use mosstank_expr::ExpressionValue;
use mosstank_loot::corpse_approach::ApproachTurn;
use mosstank_meta::scheduler::MacroLogChannel;
use mosstank_nav::RouteTurn;
use mosstank_ub::tools::PrologueOwners;

use super::rules::{LentLoot, buff_owner, combat_ctx, combat_turn, lent_loot, route_turn};
use super::stuck_use::{STUCK_USE_SECONDS, UnansweredUse};
use super::{Core, ONBOARDING_KEY, Tank, TankCx};
use crate::client::TankClient;

/// What a death tells the player (`DeathNotice`).
pub(crate) const DEATH_NOTICE: &str = "You died! Buffing, Combat, Nav and Loot have been disabled. Use /vt deathrestore to restore them.";

/// What `/vt deathrestore` tells the player (`DeathRestoredNotice`).
pub(crate) const DEATH_RESTORED_NOTICE: &str =
    "Buffing, Combat, Nav and Loot are back to their earlier values.";

/// The switches a death turns off and `/vt deathrestore` brings back.
const DEATH_SWITCHES: [&str; 4] = [
    "EnableNav",
    "EnableLooting",
    "EnableBuffing",
    "EnableCombat",
];

/// What `/vt deathrestore` tells a player no death stopped.
pub(crate) const NOTHING_TO_RESTORE_NOTICE: &str =
    "There is nothing to restore: no death has turned Buffing, Combat, Nav and Loot off.";

/// How long the pass is held for a transaction before the watchdog lets it
/// go: the cast tracker's worst case.
const TRANSACTION_SUSPENSION_WATCHDOG_SECONDS: f64 = SpellCastTracker::WORST_CASE_BUSY_SECONDS;

/// The chat kind of local speech (`SpellCastTracker.LocalSpeechChatKind`).
const LOCAL_SPEECH_CHAT_KIND: u32 = 0;

/// How many objects the name tags may look at in a frame before the frame
/// counts as a heavy one, whose other once-only work waits a frame (a
/// character's pack alone is some hundreds of objects).
const HEAVY_SCAN_OBJECTS: usize = 200;

impl Tank {
    /// One frame (`OnTick`).
    #[allow(clippy::too_many_lines)]
    pub fn on_tick(&mut self, client: &mut dyn TankClient, elapsed_seconds: f64) {
        self.begin_call(client);
        self.core.panel.listings.advance(elapsed_seconds);
        // The Items page a listed item's change left stale is rebuilt once,
        // at the end of this call.
        if std::mem::take(&mut self.core.panel.items_stale) {
            self.core.panel.items_dirty = true;
        }
        self.run_control_steps(client);
        self.frame(client, elapsed_seconds);
        self.control_tick(client);
        self.end_call(client);
    }

    /// The frame itself.
    #[allow(clippy::too_many_lines)]
    fn frame(&mut self, client: &mut dyn TankClient, elapsed_seconds: f64) {
        let clock = client.clock();
        self.core.clock.set(&clock);
        self.core
            .buff_rule
            .item_ledger_mut()
            .set_utc_now(clock.utc_unix_ms);
        self.core.heavy_frame = false;
        self.core.last_frame_ran_pass = false;
        let (mut cx, scheduler) = self.cx(client);
        cx.observe_macro_activity(scheduler, elapsed_seconds);
        cx.core.tick_kill_statistics(cx.client);

        let available = cx.client.rules().is_available();
        if !available {
            if cx.core.automation_was_available {
                cx.handle_session_ended();
            }
            cx.core.automation_was_available = false;
            cx.core.panel.monster_rules.session_ended();
            cx.refresh_display_bindings(elapsed_seconds);
            cx.core.write_out(cx.client);
            return;
        }
        if !cx.core.automation_was_available {
            cx.core.automation_was_available = true;
            cx.handle_session_started();
        }
        cx.core.tick_experience(cx.client);
        cx.update_peer_subscriptions();
        // The Mag features' cheap work (their work a tick's worth at a time
        // waits for the end of a tick MossTank's own work left light:
        // `Tank::mag_background_tick`).
        cx.mag_tick();
        // The name tags, first in the frame as the panel runs them.
        let drawn = cx.core.window_attached;
        let crowded = cx.with_ub(|commands, call| {
            commands.tools_mut().nametags.set_drawn(drawn);
            commands.tools_mut().tick_nametags(call, elapsed_seconds);
            commands.tools_mut().nametags.scanned_last_frame() > HEAVY_SCAN_OBJECTS
        });
        cx.core.heavy_frame |= crowded;
        cx.put_typed_text_back(elapsed_seconds);
        cx.look_for_nearby_monsters(elapsed_seconds);
        cx.ask_what_the_bot_will_do(elapsed_seconds);
        cx.look_for_missing_elements(elapsed_seconds);
        cx.tick_display_tools(elapsed_seconds);
        cx.tick_dungeon_map(elapsed_seconds);
        cx.update_nav_lines();
        cx.paint_display_tools();
        let meta_state = cx.meta.current_state().to_owned();
        cx.core.publish_status(cx.client, &meta_state);

        cx.core.sync_route_after_kill();
        cx.core.locks.borrow_mut().advance(elapsed_seconds);
        // Beside the slot clock rather than inside a rule pass: the slots
        // an open takes include the one the loot rule is gated on.
        {
            let core = &mut *cx.core;
            let lent = lent_loot!(core);
            lent.loot.observe_mana_donors(cx.client.looter());
            if lent.loot.observe_corpse_opened(cx.client.looter()) {
                scheduler.poke();
            }
            if core.combat.enabled() {
                lent.loot
                    .tick_identification(cx.client.looter(), elapsed_seconds);
            }
        }
        cx.observe_fast_cast_movement(elapsed_seconds);
        {
            let core = &mut *cx.core;
            let mut owner = buff_owner!(core);
            core.buff_rule
                .advance(cx.client.rules(), &mut owner, elapsed_seconds);
        }
        let was_loading = cx.core.staged_load.is_some();
        cx.core.bind_retry_remaining =
            (cx.core.bind_retry_remaining - elapsed_seconds.max(0.0)).max(0.0);
        cx.ensure_character_profile();
        if was_loading || cx.core.staged_load.is_some() {
            cx.core.settling_after_load = cx.core.staged_load.is_none();
            // The profile set is loading, a step a tick: the rest of the
            // frame waits until it is whole, and a frame that ends a load
            // of several frames leaves the rest to the next (register
            // PROF-1). A portal use under way is not held up by it: the lock
            // clock has run on, so its tries and its route hold go on too.
            cx.with_ub(|commands, call| commands.tick_portal_use(call, elapsed_seconds));
            cx.core.write_out(cx.client);
            return;
        }
        cx.ensure_timer_persistence();
        cx.tick_configured_item_assessment(elapsed_seconds);
        cx.tick_profile_item_addition(elapsed_seconds);
        cx.core.flush_queued_announcements(cx.client);
        // A frame the name tags spent looking at a crowded world leaves the
        // game database's work to the next one: each is a frame's worth.
        // The frame after a load of several frames has the first-frame work
        // the load held back: the game database waits one more.
        let settling = std::mem::take(&mut cx.core.settling_after_load);
        if settling {
            // It does the first-frame work the load held back: the window
            // push waits a frame too.
            cx.core.heavy_frame = true;
        }
        let check_game_info = !cx.core.heavy_frame && !settling;
        if check_game_info {
            // A check under way goes on; one starts at the frame's end.
            cx.core.tick_game_info_update(cx.client);
        }
        let passes = scheduler.pass_count();
        cx.show_first_run_guidance();
        cx.observe_command_portal_state();
        // The UB commands' delayed lines and the dialog watch.
        cx.with_ub(|commands, call| commands.tick_early(call, elapsed_seconds));
        let character = cx.client.rules().character();
        let dead = character.health.1 > 0 && character.health.0 == 0;
        cx.observe_switches_since_death();
        if dead && !cx.core.was_dead_for_macro {
            cx.begin_death();
        }
        cx.core.was_dead_for_macro = dead;
        // From a death until the server has carried it out, and in portal
        // space, the character can do nothing in the world: nothing is sent
        // for it (register MACRO-1). A recall sent while the server still
        // carries out the death has left the character unplaced on the
        // server until a relog.
        let portal_space = cx.client.rules().navigation_snapshot().is_portal_space;
        cx.watch_pending_relog(elapsed_seconds);
        let death_holds = match cx.core.death_hold.as_mut() {
            Some(death) => {
                let step = death.step(elapsed_seconds, dead, portal_space);
                if step.say_lost {
                    cx.death_teleport_lost();
                }
                step.holds
            }
            None => false,
        };
        if !death_holds {
            cx.core.death_hold = None;
        }
        // A health at 0 names the death; the death teleport itself is
        // named as portal space.
        let world_hold = if dead {
            Some("the character is dead")
        } else if portal_space {
            Some("the character is in portal space")
        } else if death_holds {
            Some("the character is dead")
        } else {
            None
        };
        if world_hold.is_some() != cx.core.world_hold.is_some() {
            // The rule that held the turn lets go at once, and the macro
            // takes up its work again as soon as the hold ends.
            scheduler.poke();
        }
        if world_hold.is_some() && cx.core.world_hold.is_none() {
            // Put down from the frame what the attack and the corpse walk
            // hold: a turn in flight holds the pass, so the pass alone would
            // not take their turns away.
            cx.core.combat.on_world_hold_began(cx.client.rules());
            cx.core
                .corpse_approach
                .stop_for_lost_turn(cx.client.looter());
            cx.core.write_out(cx.client);
        }
        cx.core.world_hold = world_hold;
        cx.core.combat.set_world_hold(world_hold.is_some());
        // Before the meta's pass, so what it says now follows them. A held
        // line ages only while the hold could have ended (out of portal
        // space, no death teleport still to come), and one held too long
        // then is dropped.
        let could_end = !portal_space
            && cx
                .core
                .death_hold
                .as_ref()
                .is_none_or(super::death_hold::DeathHold::teleport_over);
        cx.core.held_meta_lines.advance(elapsed_seconds, could_end);
        cx.release_held_meta_lines();
        cx.meta
            .current_state()
            .clone_into(&mut cx.core.settings.combat.meta_state);
        // The tinker run, just before the command jump (`TickTinkering`).
        cx.with_ub(|commands, call| {
            commands.tools_mut().tick_tinkering(call, elapsed_seconds);
        });
        cx.refresh_display_bindings(elapsed_seconds);
        // The command jump, which owns the character while it lasts.
        let command_jump_owns_action =
            cx.with_ub(|commands, call| commands.tick_command_jump(call, elapsed_seconds));
        // The UB tools that own the character while they run, in the
        // panel's order, the vendor run among them.
        let can_act = !cx.core.buff_rule.is_bursting() && !command_jump_owns_action;
        let owners = cx.with_ub(|commands, call| {
            commands.tools_mut().tick_prologue(
                call,
                elapsed_seconds,
                can_act,
                &mut |call, can_act| {
                    call.services
                        .vendor_tick(call.host, elapsed_seconds, can_act)
                },
            )
        });
        // The give, the vendor run and the equip run hold the macro's pass;
        // the counter, stacking, cramming and packing let it run (register
        // UB-15).
        cx.core.prologue_owns_action = command_jump_owns_action || owners.suspend_macro();
        // Not owners: the experience spender and /ub clearbugged.
        cx.with_ub(|commands, call| {
            commands
                .tools_mut()
                .tick_after_prologue(call, elapsed_seconds);
        });
        cx.core.write_out(cx.client);

        cx.observe_scheduler_pokes(scheduler);

        // The macro's own switch, and nothing else: keeping gear charged
        // while the macro is off is the stopped-macro list's job.
        let scheduler_active = cx.core.combat.enabled();
        if scheduler_active && !scheduler.is_running() {
            cx.release_transaction_suspension(scheduler);
            scheduler.start(&mut cx);
            cx.core.locks.borrow_mut().clear_all();
            // A portal use under way keeps the route held through it.
            cx.with_ub(|commands, call| commands.rearm_portal_hold(call));
            cx.core.reset_once_per_run_warnings();
            cx.core.vendor_trade.on_macro_started();
        } else if !scheduler_active && scheduler.is_running() {
            cx.release_transaction_suspension(scheduler);
            scheduler.stop(&mut cx);
        }
        cx.observe_cast_result(elapsed_seconds);
        cx.observe_pending_transactions(elapsed_seconds);
        cx.observe_stuck_use(scheduler.is_running(), elapsed_seconds);
        cx.observe_cast_suspension(scheduler, elapsed_seconds);
        // A turn in flight freezes the pass, so it needs a driver beside the
        // pass rather than inside it. The hold put the turn down.
        if cx.core.world_hold.is_none() {
            cx.core
                .combat
                .advance_held_turn(cx.client.rules(), elapsed_seconds);
        }
        cx.core.write_out(cx.client);
        // What the other clients cast is read on the frame too.
        {
            let core = &mut *cx.core;
            let mut ctx = combat_ctx!(cx.client, core);
            core.combat.observe_remote_casts(&mut ctx);
        }
        cx.core.write_out(cx.client);
        scheduler.external_suspension = cx.core.prologue_owns_action;
        cx.report_scheduler_suspension(scheduler, command_jump_owns_action, owners);
        // The movers run on the host's frame, before the pass, so the pass
        // sees the frame's work done. Only one of them is ever armed.
        let held = cx.core.world_hold.is_some();
        // The route's chat waypoints wait on the UB tools as they stand now
        // (a meta may have started one since the last UB call).
        cx.ub.publish_activity(&mut *cx.client);
        {
            let core = &mut *cx.core;
            let clear = core.navigation_slots_are_clear() && !held;
            let mut turn: RouteTurn<'_> = route_turn!(cx.client, core);
            core.navigation
                .step_armed_mover(&mut turn, elapsed_seconds, clear);
            if held && scheduler.is_running() {
                // The route takes no turn of the pass while the character
                // can do nothing, but it still watches: a portal or recall
                // waypoint is done by the portal space it sees.
                let _ = core.navigation.tick(&mut turn, 0.0, false);
            }
        }
        cx.core.write_out(cx.client);
        // While the character can do nothing, the corpse walk, the walk to a
        // monster and the swing stand still; the pass takes their rules'
        // turns away, which lets go of what they hold.
        scheduler.world_hold = held;
        if !held {
            let core = &mut *cx.core;
            let lent = LentLoot::new(&mut core.loot, &mut core.settings.inventory.loot);
            let mut turn = ApproachTurn {
                host: cx.client.looter(),
                loot: &mut *lent.loot,
                creep: Some(CreepSettings {
                    combat: &core.settings.combat,
                    vitals: &core.settings.vitals,
                }),
                client_pathing: core.settings.navigation.client_pathing,
            };
            core.corpse_approach
                .step_armed_mover(&mut turn, elapsed_seconds);
        }
        cx.core.write_out(cx.client);
        if !held {
            let core = &mut *cx.core;
            let mut ctx = combat_ctx!(cx.client, core);
            core.combat
                .step_armed_approach_mover(&mut ctx, elapsed_seconds);
        }
        cx.core.write_out(cx.client);
        // The swing runs on the host's frame, not on the pass that armed it.
        if !held {
            cx.core
                .combat
                .drive_swing_executor(cx.client.rules(), elapsed_seconds);
        }
        cx.core.write_out(cx.client);
        scheduler.advance(&mut cx, elapsed_seconds);
        cx.aetheria_frame();
        // After the pass: a held item's cast is driven by the frame on every
        // frame the attack's own turn did not drive it.
        if !held {
            let core = &mut *cx.core;
            let mut ctx = combat_ctx!(cx.client, core);
            core.combat
                .observe_held_item_cast(&mut ctx, elapsed_seconds);
        }
        if elapsed_seconds.is_finite() && elapsed_seconds > 0.0 {
            cx.core.walk_clock += elapsed_seconds;
        }
        if scheduler
            .last_executed_index()
            .is_some_and(|index| scheduler.main_rules()[index].name() == "Attack")
        {
            cx.core.last_attack_seconds = cx.core.walk_clock;
        }
        cx.core
            .gate
            .borrow_mut()
            .advance_pass(cx.client.rules(), elapsed_seconds);
        // The idle-peace owner's status on the pass it wins.
        {
            let idle = cx.core.idle_peace.borrow();
            if mosstank_meta::scheduler::MacroRule::<super::TankFamily>::running(&*idle)
                && let Some(status) = idle.status.clone()
            {
                drop(idle);
                cx.core.status = status;
            }
        }
        if cx.core.panel.active_tab == super::panel::TankTab::Route {
            cx.refresh_route_editor();
        }
        // Starting the game database's check reads the database: once-only
        // work of its own, on a frame that ran no pass (register UI-1).
        cx.core.last_frame_ran_pass = scheduler.pass_count() != passes;
        if check_game_info
            && scheduler.pass_count() == passes
            && cx.core.start_game_info_check(cx.client)
        {
            cx.core.heavy_frame = true;
        }
        cx.core.write_out(cx.client);
        cx.flush_timer_persistence();
    }

    /// Starts or stops the macro (`SetMacroRunning`).
    pub fn set_macro_running(&mut self, client: &mut dyn TankClient, running: bool) {
        self.begin_call(client);
        let (cx, _) = self.cx(client);
        cx.core.set_macro_running_with(cx.client, running);
        cx.core.write_out(cx.client);
        self.end_call(client);
    }
}

impl TankCx<'_> {
    /// `HandleSessionEnded`.
    fn handle_session_ended(&mut self) {
        self.core.release_peer_subscriptions(self.client);
        self.core.peers.forget_expression_requirements();
        self.core.end_session_records();
        self.core.nav_lines.clear(self.client);
        self.with_ub(|commands, call| commands.tools_mut().nametags.reset(call.host));
        self.reset_display_tools();
        self.mag_session_ended();
        if self.core.combat.enabled() {
            let core = &mut *self.core;
            let mut turn = combat_turn!(self.client, core);
            core.combat.on_tick(&mut turn, 0.0);
            core.forward_cast_outcomes();
        }
        self.core.control_session_ended(self.client);
        self.core.clear_fast_cast_movement(self.client);
        self.core.buff_rule.reset();
        self.core.selection_before_pass = None;
        // A death the gone character's health never showed holds nobody
        // else, and the meta lines it held go with it (register MACRO-1).
        self.core.death_hold = None;
        // The character left: a log out asked for it happened.
        self.core.pending_relog = None;
        self.core.last_portal_generation = 0;
        self.core.drop_held_meta_lines("the session ended");
        self.core.world_hold = None;
        self.core.combat.set_world_hold(false);
        "Lost the session.".clone_into(&mut self.core.status);
        self.core.gate.borrow_mut().reset();
        self.reset_session_scoped_controllers();
        // Essences the server refused for another mastery are the gone
        // character's; the next one learns its own.
        self.core.summon_pet.forget_session();
    }

    /// `HandleSessionStarted`.
    fn handle_session_started(&mut self) {
        let core = &mut *self.core;
        self.meta.reset_session(self.client.meta());
        // A new session clears where the meta had got to, not whether the
        // profile asked for one.
        self.meta.set_enabled(core.settings.meta.enabled);
        self.meta.expressions().clear_session();
        self.meta
            .expressions()
            .destroy_auxiliary_views(self.client.meta());
        self.meta.views().destroy_all(self.client.meta());
        self.reset_command_session();
        self.core.control.forget_kills();
        self.core.buff_rule.reset();
        self.core.window_attached = self.client.meta().has_ui();
        "Idle.".clone_into(&mut self.core.status);
    }

    /// `ResetSessionScopedControllers`.
    fn reset_session_scoped_controllers(&mut self) {
        let core = &mut *self.core;
        core.random_helper.reset();
        core.summon_pet.reset();
        core.normal_pet_refill.reset();
        core.idle_pet_refill.reset();
        core.crafting.reset();
        core.inventory_maintenance.reset();
        core.vital_recharge.reset();
        core.vital_helper_recharge.reset();
        core.dispel.reset();
        core.item_mana.reset();
        {
            let lent = lent_loot!(core);
            lent.loot.reset(self.client.looter());
        }
        {
            let mut turn: RouteTurn<'_> = route_turn!(self.client, core);
            core.navigation.reset(&mut turn);
        }
        core.vendor_trade.reset();
        core.fellowship.reset();
        self.meta.reset_session(self.client.meta());
        self.meta.views().destroy_all(self.client.meta());
        self.meta
            .expressions()
            .destroy_auxiliary_views(self.client.meta());
        self.meta.expressions().clear_session();
        self.with_ub(|commands, call| commands.tools_mut().reset_session(call));
        self.reset_command_session();
        self.core.buff_rule.reset();
        mosstank_meta::engine::DEFAULT_STATE_NAME
            .clone_into(&mut self.core.settings.combat.meta_state);
    }

    /// `ResetCommandSession`: the UB commands' jump, delayed lines, dialog
    /// watch and held keys, and the portal count.
    fn reset_command_session(&mut self) {
        self.with_ub(|commands, call| commands.reset_session(call));
        self.core.command_portal_state = self.client.rules().navigation_snapshot().is_portal_space;
        self.core.command_portal_count = 0;
    }

    /// `ObserveCommandPortalState`.
    fn observe_command_portal_state(&mut self) {
        let current = self.client.rules().navigation_snapshot().is_portal_space;
        if current != self.core.command_portal_state {
            self.core.command_portal_state = current;
            self.core.command_portal_count += 1;
        }
    }

    /// `ShowFirstRunGuidance`.
    fn show_first_run_guidance(&mut self) {
        if !self.core.first_run_guidance_pending || !self.client.rules().is_available() {
            return;
        }
        self.core.first_run_guidance_pending = false;
        const GUIDANCE: &str = "First run: choose profiles, configure the Options tab, then press Run Macro. Minimize with \u{2013}; MossTank keeps running from the right-side plugin shelf. Put VTank .nav/.utl/.met files in imports and use /vt nav, /vt loot, or /vt meta import <name>.";
        Core::announce(self.client, GUIDANCE);
        let written = self
            .client
            .stores()
            .storage(mosstank_stores::storage::Root::Plugin)
            .write_text(ONBOARDING_KEY, "shown");
        if let Err(error) = written {
            self.client.rules().log_warn(&format!(
                "MossTank could not persist first-run guidance state: {error}"
            ));
        }
    }

    /// The buff rule binds the item timers to whoever is in the world
    /// (`EnsureTimerPersistence`); a change waiting for the old character is
    /// written before the bind.
    fn ensure_timer_persistence(&mut self) {
        let core = &mut *self.core;
        let mut owner = buff_owner!(core);
        let character = self.client.rules().character();
        let available = self.client.rules().is_available();
        let storage = self
            .client
            .stores()
            .storage(mosstank_stores::storage::Root::Plugin);
        core.buff_rule
            .ensure_timer_persistence_with(available, &character, storage, &mut owner);
    }

    /// Writes the item timers that changed this frame (register STORE-6).
    fn flush_timer_persistence(&mut self) {
        let storage = self
            .client
            .stores()
            .storage(mosstank_stores::storage::Root::Plugin);
        self.core.buff_rule.item_ledger_mut().flush(storage);
    }

    /// `ObserveFastCastMovement`.
    fn observe_fast_cast_movement(&mut self, elapsed_seconds: f64) {
        let fast_cast = &mut self.core.fast_cast;
        if !fast_cast.active {
            return;
        }
        fast_cast.elapsed += elapsed_seconds.max(0.0);
        let automation = self.client.rules();
        let receipt_arrived =
            automation.last_cast_completion().revision != fast_cast.start_completion_revision;
        let cast_ended = fast_cast.elapsed >= 0.2 && !automation.is_casting();
        if receipt_arrived || cast_ended || fast_cast.elapsed >= 10.0 {
            self.core.clear_fast_cast_movement(self.client);
        }
    }

    /// `HandleDeath`: with the death setting on and the macro running, the
    /// four switches are saved and turned off, and a restore is offered.
    pub(crate) fn handle_death(&mut self, macro_running: bool) {
        self.core.buff_rule.on_death();
        // A hunt ends with the death. One that started the macro stops it
        // itself, so there is nothing left for the four switches to stop and
        // they stay as the player has them.
        self.core.end_hunt(
            self.client,
            super::control::HuntState::Died,
            "the character died",
        );
        let macro_running = macro_running && self.core.combat.enabled();
        if !macro_running || !self.core.settings.combat.stop_macro_on_death {
            return;
        }
        let saved = super::DeathSaved {
            character: self.client.rules().character().name,
            nav: self.get_meta_option("EnableNav").is_truthy(),
            loot: self.get_meta_option("EnableLooting").is_truthy(),
            buff: self.get_meta_option("EnableBuffing").is_truthy(),
            combat: self.get_meta_option("EnableCombat").is_truthy(),
            changed_since: false,
        };
        // A second death before the restore finds the switches as the first
        // left them, all off: what the first one saved stands, unless one
        // was on in between.
        let already_off = !(saved.nav || saved.loot || saved.buff || saved.combat);
        let keeps_first =
            already_off
                && self.core.death_saved.as_ref().is_some_and(|first| {
                    first.character == saved.character && !first.changed_since
                });
        if !keeps_first {
            self.core.death_saved = Some(saved);
        }
        for name in DEATH_SWITCHES {
            let _ = self.set_meta_option(name, &ExpressionValue::Boolean(false));
        }
        Core::announce(self.client, DEATH_NOTICE);
    }

    /// Notes when one of the switches a death turned off is on again.
    fn observe_switches_since_death(&mut self) {
        let unchanged = self
            .core
            .death_saved
            .as_ref()
            .is_some_and(|saved| !saved.changed_since);
        if unchanged
            && DEATH_SWITCHES
                .iter()
                .any(|name| self.get_meta_option(name).is_truthy())
            && let Some(saved) = &mut self.core.death_saved
        {
            saved.changed_since = true;
        }
    }

    /// `RestoreAfterDeath`.
    pub(crate) fn restore_after_death(&mut self) {
        let character = self.client.rules().character().name;
        if self
            .core
            .death_saved
            .as_ref()
            .is_none_or(|saved| saved.character != character)
        {
            Core::announce(self.client, NOTHING_TO_RESTORE_NOTICE);
            return;
        }
        let saved = self.core.death_saved.take().unwrap_or_default();
        let _ = self.set_meta_option("EnableNav", &ExpressionValue::Boolean(saved.nav));
        let _ = self.set_meta_option("EnableLooting", &ExpressionValue::Boolean(saved.loot));
        let _ = self.set_meta_option("EnableBuffing", &ExpressionValue::Boolean(saved.buff));
        let _ = self.set_meta_option("EnableCombat", &ExpressionValue::Boolean(saved.combat));
        Core::announce(self.client, DEATH_RESTORED_NOTICE);
    }

    /// A death, on the client's word of it or the health at 0, whichever
    /// comes first: it is held (register MACRO-1) and handled once.
    pub(crate) fn begin_death(&mut self) {
        if self.core.death_hold.is_some() {
            return;
        }
        let portal_space = self.client.rules().navigation_snapshot().is_portal_space;
        self.core.death_hold = Some(super::death_hold::DeathHold::begin(
            self.core.last_portal_generation,
            portal_space,
        ));
        let macro_running = self.core.combat.enabled();
        self.handle_death(macro_running);
    }

    /// The death teleport never began: the server has likely lost the
    /// character, and only a relog brings it back (register MACRO-1). With
    /// `RelogWhenDeathTeleportLost` on, the character is logged out and,
    /// unless another next login is set, entered again at once; otherwise
    /// the death holds until a relog. The hold stays either way: the
    /// session's end lets it go.
    fn death_teleport_lost(&mut self) {
        use super::death_hold::{
            DEATH_TELEPORT_LOST_NOTICE, DEATH_TELEPORT_RELOG_NOTICE,
            DEATH_TELEPORT_RELOG_REFUSED_NOTICE,
        };
        self.core.window_attached = self.client.meta().has_ui();
        if !self.core.relogs_when_death_teleport_lost() {
            Core::announce(self.client, DEATH_TELEPORT_LOST_NOTICE);
            self.client.rules().log_warn(DEATH_TELEPORT_LOST_NOTICE);
            return;
        }
        Core::announce(self.client, DEATH_TELEPORT_RELOG_NOTICE);
        self.client.rules().log_warn(DEATH_TELEPORT_RELOG_NOTICE);
        // The client enters the next login's character when it is back at
        // the list; one already set (a character rotation) is kept.
        let character_id = self.client.rules().character().id;
        let set_next_login = character_id != 0
            && self.client.meta().login().next_login_id == 0
            && self.client.meta().login_set_next(character_id);
        if self.client.meta().logout() {
            // Asked for, not yet done: the client or the server may still
            // refuse it.
            self.core.pending_relog = Some(super::death_hold::PendingRelog {
                seconds: 0.0,
                set_next_login,
            });
            return;
        }
        self.relog_not_done(set_next_login, DEATH_TELEPORT_RELOG_REFUSED_NOTICE);
    }

    /// The log out for a lost death teleport was refused, or the character
    /// has not left the world in [`RELOG_LOGOUT_WAIT_SECONDS`]: the next
    /// login set for it is cleared (no other), so no stray relog follows a
    /// later log out, and the death holds until a relog.
    ///
    /// [`RELOG_LOGOUT_WAIT_SECONDS`]: super::death_hold::RELOG_LOGOUT_WAIT_SECONDS
    fn relog_not_done(&mut self, set_next_login: bool, notice: &str) {
        if set_next_login {
            let _ = self.client.meta().login_clear_next();
        }
        let line = if set_next_login {
            format!("{notice} (The next login set for it was cleared.)")
        } else {
            notice.to_owned()
        };
        Core::announce(self.client, &line);
        self.client.rules().log_warn(&line);
    }

    /// Watches a log out asked for a lost death teleport: the character
    /// leaving the world ends the watch.
    fn watch_pending_relog(&mut self, elapsed_seconds: f64) {
        let Some(pending) = self.core.pending_relog.as_mut() else {
            return;
        };
        pending.seconds += elapsed_seconds.max(0.0);
        if pending.seconds < super::death_hold::RELOG_LOGOUT_WAIT_SECONDS {
            return;
        }
        let set_next_login = pending.set_next_login;
        self.core.pending_relog = None;
        self.relog_not_done(
            set_next_login,
            super::death_hold::DEATH_TELEPORT_RELOG_MISSED_NOTICE,
        );
    }

    /// The meta's chat lines held while the character could do nothing in
    /// the world (register MACRO-1): once the hold is over they are sent in
    /// order, each as the meta sends a line (its UB verb run before the
    /// next line goes). They are dropped when the macro or the meta stops
    /// (another meta's load drops them as it happens).
    fn release_held_meta_lines(&mut self) {
        if self.core.held_meta_lines.is_empty() {
            return;
        }
        if !self.core.combat.enabled() {
            self.core.drop_held_meta_lines("the macro stopped");
            return;
        }
        if !self.meta.enabled() {
            self.core.drop_held_meta_lines("the meta stopped");
            return;
        }
        if self.core.world_hold.is_some() {
            return;
        }
        let lines = self.core.take_held_meta_lines();
        self.with_engine(|engine, host, services| {
            for line in &lines {
                if let Some(profile) = services.submit_chat(host, line) {
                    engine.replace_profile(host, services, profile);
                }
                services.run_pending_lines(engine, host);
            }
        });
        self.core.write_out(self.client);
    }

    /// Runs the next pass on the frame an answer the macro waits for
    /// arrives, rather than on the next heartbeat (`ObserveSchedulerPokes`).
    fn observe_scheduler_pokes(
        &mut self,
        scheduler: &mut mosstank_meta::scheduler::MacroScheduler<super::TankFamily>,
    ) {
        let automation = self.client.rules();
        let snapshot = super::PokeSnapshot {
            magic: automation.last_cast_completion().revision,
            items: automation.last_item_completion().revision,
            combat_mode: automation.combat_mode().tag(),
            equipping: automation.equipment_busy(),
            items_busy: automation.items_busy(),
            inventory: self.client.looter().last_inventory_completion().revision,
            appraisal: self.client.looter().appraisal().revision,
            container: self.client.looter().current_container_id(),
            contents_ready: self.client.looter().current_contents_ready(),
        };
        if snapshot == self.core.poke {
            return;
        }
        self.core.poke = snapshot;
        scheduler.poke();
    }

    /// The cast tracker hears chat and moves on every frame, and what it
    /// raised is heard at once (`ObserveCastResult`; register COMBAT-3).
    fn observe_cast_result(&mut self, elapsed_seconds: f64) {
        let elapsed = elapsed_seconds.max(0.0);
        let armed = self.core.tracker.borrow().is_busy();
        let own_id = self.client.rules().character().id;
        let messages = self
            .client
            .rules()
            .chat_messages(self.core.cast_tracker_chat_sequence);
        for message in messages {
            self.core.cast_tracker_chat_sequence =
                self.core.cast_tracker_chat_sequence.max(message.sequence);
            if armed {
                self.core.tracker.borrow_mut().observe_chat(
                    message.sequence,
                    &message.text,
                    message.kind == LOCAL_SPEECH_CHAT_KIND
                        && message.sender_id != 0
                        && message.sender_id == own_id,
                    message.log_text_type,
                );
            }
        }
        self.core.tracker.borrow_mut().advance(elapsed);
        let core = &mut *self.core;
        let mut ctx = combat_ctx!(self.client, core);
        core.combat.drain_cast_events(&mut ctx);
        core.forward_cast_outcomes();
    }

    /// Each transaction owner is watched on the host frame, so the hold
    /// ends when the answer lands (`ObservePendingTransactions`).
    fn observe_pending_transactions(&mut self, elapsed_seconds: f64) {
        let core = &mut *self.core;
        for helpers in [false, true] {
            let mut turn = VitalTurn {
                automation: self.client.rules(),
                settings: &core.settings.vitals,
                combat: &core.settings.combat,
            };
            let controller = if helpers {
                &mut core.vital_helper_recharge
            } else {
                &mut core.vital_recharge
            };
            controller.observe_pending_receipt(&mut turn, elapsed_seconds);
        }
        core.dispel
            .observe_pending_receipt(self.client.rules(), elapsed_seconds);
        core.crafting.observe_pending_receipt(
            self.client.rules(),
            &core.settings.inventory,
            elapsed_seconds,
        );
        {
            let mut turn = ManaTurn {
                automation: self.client.rules(),
                settings: &core.settings.inventory,
                profiles: &core.settings.combat,
            };
            core.item_mana
                .observe_pending_receipt(&mut turn, elapsed_seconds);
        }
        core.combat
            .observe_learned_debuff_receipt(self.client.rules(), elapsed_seconds);
        {
            let mut ctx = combat_ctx!(self.client, core);
            core.combat.observe_debuff_flight(&mut ctx);
        }
        core.write_out(self.client);
    }

    /// Gives up an item use the server never answered, as `/vt clearbusy`
    /// does by hand (register MACRO-3).
    fn observe_stuck_use(&mut self, macro_runs: bool, elapsed_seconds: f64) {
        let mut waiting = None;
        if macro_runs && self.core.world_hold.is_none() && self.core.poke.items_busy {
            let automation = self.client.rules();
            let busy = automation.busy_state();
            // An inventory request has its own answer, and a character
            // under way may be walking to what it uses.
            if !busy.pending_inventory
                && !automation.equipment_busy()
                && !automation.navigation_snapshot().is_moving
            {
                waiting = Some(UnansweredUse {
                    source: busy.use_source,
                    target: busy.use_target,
                    answered_revision: automation.last_item_completion().revision,
                });
            }
        }
        if !self.core.stuck_use.observe(waiting, elapsed_seconds) {
            return;
        }
        let Some(stuck) = waiting else {
            return;
        };
        let recovery = self.client.clear_one_busy_reference();
        let automation = self.client.rules();
        let mut named = |object_id: u32| {
            let name = automation
                .object(object_id)
                .map_or_else(|| "unknown".to_owned(), |object| object.name);
            format!("{name} (0x{object_id:08X})")
        };
        let mut what = named(stuck.source);
        if stuck.target != 0 {
            what = format!("{what} on {}", named(stuck.target));
        }
        let outcome = if recovery.accepted {
            format!(
                "action busy {} -> {}",
                recovery.previous_count, recovery.current_count
            )
        } else {
            format!("the client refused: {}", recovery.message)
        };
        automation.log_info(&format!(
            "The server did not answer an item use in {STUCK_USE_SECONDS:.0} s; giving it up \
             ({outcome}). Last use: {what}."
        ));
    }

    /// The reference's global busy count: a cast, a wand cast, a kit use
    /// and a jump waypoint hold the pass (`ObserveCastSuspension`).
    fn observe_cast_suspension(
        &mut self,
        scheduler: &mut mosstank_meta::scheduler::MacroScheduler<super::TankFamily>,
        elapsed_seconds: f64,
    ) {
        let core = &*self.core;
        let in_flight = core.tracker.borrow().is_busy()
            || core.combat.held_item_cast_in_flight()
            || core.combat.learned_debuff_cast_in_flight()
            || core.dispel.cast_in_flight()
            || core.vital_recharge.holds_pass()
            || core.vital_helper_recharge.holds_pass()
            || core.crafting.use_in_flight()
            || core.navigation.holds_pass();
        if self.core.transaction_suspension_held {
            self.core.transaction_suspension_elapsed += elapsed_seconds.max(0.0);
            if in_flight
                && self.core.transaction_suspension_elapsed
                    < TRANSACTION_SUSPENSION_WATCHDOG_SECONDS
            {
                return;
            }
            self.release_transaction_suspension(scheduler);
            return;
        }
        if !in_flight {
            return;
        }
        self.core.hold_pass();
    }

    /// Gives back the one hold the shell raises, if it holds one
    /// (`ReleaseTransactionSuspension`).
    fn release_transaction_suspension(
        &mut self,
        scheduler: &mut mosstank_meta::scheduler::MacroScheduler<super::TankFamily>,
    ) {
        self.core.transaction_suspension_elapsed = 0.0;
        if !self.core.transaction_suspension_held {
            return;
        }
        self.core.transaction_suspension_held = false;
        scheduler.resume();
    }

    /// Says once when the pass is held, and why, and when it resumes
    /// (`ReportSchedulerSuspension`).
    fn report_scheduler_suspension(
        &mut self,
        scheduler: &mosstank_meta::scheduler::MacroScheduler<super::TankFamily>,
        command_jump_owns_action: bool,
        owners: PrologueOwners,
    ) {
        let cause = if !scheduler.is_running() {
            None
        } else if let Some(why) = self.core.world_hold {
            Some(why)
        } else if command_jump_owns_action {
            Some("a command jump owns the character")
        } else if owners.give {
            Some("a profile give owns the character")
        } else if owners.vendor {
            Some("a vendor run owns the character")
        } else if owners.equip {
            Some("an equip run owns the character")
        } else if self.core.transaction_suspension_held {
            Some("a cast, a wand cast or a kit is in flight")
        } else if self.core.combat.turn_holds_pass() {
            Some("the combat turn holds the pass")
        } else if scheduler.is_suspended() {
            Some("held by a rule")
        } else {
            None
        };
        if cause == self.core.reported_suspension.as_deref() {
            return;
        }
        self.core.reported_suspension = cause.map(str::to_owned);
        self.core
            .observe_activity("Pause", cause.unwrap_or("Resumed."));
        let line = match cause {
            None => "(scheduler) resumed".to_owned(),
            Some(cause) => format!("(scheduler) suspended: {cause}"),
        };
        self.core
            .emit_macro_log(self.client, MacroLogChannel::RuleInfo, &line, true);
    }
}

impl Core {
    /// Whether a lost death teleport logs the character out to be entered
    /// again: as set, or until set, when no window shows the session (a
    /// bot).
    pub(crate) fn relogs_when_death_teleport_lost(&self) -> bool {
        self.settings
            .combat
            .relog_when_death_teleport_lost
            .unwrap_or(!self.window_attached)
    }

    /// `HoldPass`.
    pub(crate) fn hold_pass(&mut self) {
        self.transaction_suspension_held = true;
        self.transaction_suspension_elapsed = 0.0;
        self.hold.suspend();
    }

    /// `SetMacroRunning` for a caller that writes out itself.
    pub(crate) fn set_macro_running(&mut self, client: &mut dyn TankClient, running: bool) {
        self.set_macro_running_with(client, running);
    }

    /// `SetMacroRunning`: starting anchors the round; stopping puts down
    /// what every rule had in flight.
    pub(crate) fn set_macro_running_with(&mut self, client: &mut dyn TankClient, running: bool) {
        if running && !self.profiles.has_active_profile() {
            self.status = self
                .profiles
                .load_failure_notice()
                .unwrap_or("Cannot start without a complete settings profile.")
                .to_owned();
            let status = self.status.clone();
            Core::announce(client, &status);
            return;
        }
        if self.combat.enabled() == running {
            if running {
                self.take_macro_from_hunt();
            }
            return;
        }
        {
            let mut turn = combat_turn!(client, self);
            self.combat.toggle(&mut turn);
        }
        self.forward_cast_outcomes();
        if running {
            // Starting decides where the round begins: for a circular or
            // back-and-forth route, the nearest point of the route the
            // character could walk to; a once-through route goes on from the
            // next point it has not reached, as the reference's does. Only if
            // the start took.
            if self.combat.enabled() {
                let mut turn: RouteTurn<'_> = route_turn!(client, self);
                if let Some(line) = self.navigation.anchor_round_to_start(&mut turn) {
                    self.queue_log(MacroLogChannel::RuleInfo, &line);
                }
            }
            return;
        }
        if self.combat.enabled() {
            return;
        }
        self.after_macro_stopped(client);
    }

    /// The teardown of a stop (the second half of `SetMacroRunning`).
    pub(crate) fn after_macro_stopped(&mut self, client: &mut dyn TankClient) {
        self.end_hunt(
            client,
            super::control::HuntState::Stopped,
            "the macro was stopped",
        );
        if self.buff_rule.is_bursting() {
            self.clear_fast_cast_movement(client);
            self.buff_rule.stop_burst_only();
            self.restore_selection(client);
            "Stopped.".clone_into(&mut self.status);
        }
        self.gate.borrow_mut().reset();
        self.summon_pet.reset();
        self.normal_pet_refill.reset();
        self.idle_pet_refill.reset();
        self.vital_recharge.reset();
        self.vital_helper_recharge.reset();
        self.dispel.reset();
        self.crafting.reset();
        {
            let lent = lent_loot!(self);
            lent.loot.reset(client.looter());
        }
        // Not Reset: stopping puts down what the route had in flight and
        // keeps where the round had got to.
        {
            let mut turn: RouteTurn<'_> = route_turn!(client, self);
            self.navigation.stop_for_macro_stop(&mut turn);
        }
        // The walk to a corpse holds nothing but the keys.
        self.corpse_approach.stop_for_lost_turn(client.looter());
    }

    /// `ClearMossTankActionLocks`.
    pub(crate) fn clear_action_locks(&mut self, client: &mut dyn TankClient) {
        self.clear_fast_cast_movement(client);
        self.buff_rule.clear_cast_attempt();
        self.buff_rule.clear_recast_lock();
        self.combat.clear_action_locks(client.rules());
        self.vital_recharge.reset();
        self.vital_helper_recharge.reset();
        self.dispel.reset();
        self.crafting.reset();
        self.item_mana.reset();
        {
            let lent = lent_loot!(self);
            lent.loot.reset(client.looter());
        }
        let mut turn: RouteTurn<'_> = route_turn!(client, self);
        self.navigation.clear_action_locks(&mut turn);
    }

    /// The buff rule's Force Buff (`ForceBuff`).
    pub(crate) fn force_buff(&mut self, client: &mut dyn TankClient) {
        let mut owner = buff_owner!(self);
        let mut turn = BuffTurn {
            automation: client.rules(),
            settings: &self.settings.buffs,
            combat: &self.settings.combat,
            vitals: &self.settings.vitals,
            host: &mut owner,
        };
        self.buff_rule.start_force(&mut turn);
    }

    /// `CancelForceBuff`.
    pub(crate) fn cancel_force_buff(&mut self, client: &mut dyn TankClient) {
        let mut owner = buff_owner!(self);
        self.buff_rule.cancel_force(client.rules(), &mut owner);
    }
}
