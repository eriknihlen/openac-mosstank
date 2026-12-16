//! A bounded hunt: the macro run for so many kills or so long, on settings
//! of its own.
//!
//! Its settings are a layer the fight, the pet summoner and the looter hold
//! beside the profile's ([`HuntScope`], `LootController::hunt_loots`). The
//! profile's settings in memory are never touched, so no save can carry a
//! hunt's, and whatever ends it only has to drop the layer
//! ([`Core::end_hunt`], which every stop, death and end of a session goes
//! through).

use mosstank_combat::hunt::HuntScope;

use super::super::commands::MacroStart;
use super::super::{Core, Tank};
use super::report::ActivityKind;
use super::wire::HuntRequest;
use crate::client::TankClient;

/// How long the looter may go on after the last kill, milliseconds.
const LAST_LOOT_MS: u64 = 30_000;

/// How long the looter has had nothing to do before the last kill counts as
/// looted, milliseconds: a corpse takes a moment to appear and be described.
const LAST_LOOT_QUIET_MS: u64 = 3_000;

/// Where a hunt stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HuntState {
    Running,
    Done,
    Stopped,
    Died,
}

impl HuntState {
    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Done => "done",
            Self::Stopped => "stopped",
            Self::Died => "died",
        }
    }
}

/// The looting of the last kill, the fight over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LastLoot {
    since_ms: u64,
    busy_ms: u64,
}

/// A hunt, running or over.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Hunt {
    pub(super) request: HuntRequest,
    pub(super) state: HuntState,
    pub(super) reason: Option<String>,
    pub(super) kills: u32,
    started_ms: u64,
    ended_ms: Option<u64>,
    /// The macro was stopped before it, so it stops after it.
    started_macro: bool,
    last_loot: Option<LastLoot>,
}

impl Hunt {
    pub(super) fn count_kill(&mut self) {
        self.kills = self.kills.saturating_add(1);
    }

    /// How long it has run, or ran, seconds.
    #[allow(clippy::cast_precision_loss)]
    pub(super) fn seconds(&self, now: u64) -> f64 {
        self.ended_ms.unwrap_or(now).saturating_sub(self.started_ms) as f64 / 1000.0
    }

    /// Whether only the last kill's loot is left.
    pub(super) fn is_looting_the_last(&self) -> bool {
        self.state == HuntState::Running && self.last_loot.is_some()
    }
}

/// What the caller should know of this hunt before it begins.
pub(super) fn hunt_warnings(core: &Core, meta_enabled: bool, request: &HuntRequest) -> Vec<String> {
    let mut warnings = Vec::new();
    let loot = &core.settings.inventory.loot;
    let navigation = &core.settings.navigation;
    if request.loot.unwrap_or(loot.enabled) {
        if !loot.profile_active {
            warnings.push("no loot profile is active: nothing is looted");
        } else if loot.rules.is_empty() && loot.external_classifier_id.trim().is_empty() {
            warnings.push("the loot profile has no rules: nothing is looted");
        } else if !navigation.enabled || loot.corpse_approach_range <= 0.0 {
            warnings.push(
                "corpses are opened only within reach: walking to them needs the options EnableNav and CorpseApproachRange-Max",
            );
        }
    }
    if navigation.enabled && !navigation.waypoints.is_empty() {
        warnings.push("navigation is on: the character also walks its route");
    }
    if meta_enabled {
        warnings.push("the meta is on: it runs during the hunt too");
    }
    warnings.into_iter().map(str::to_owned).collect()
}

impl Core {
    /// The hunt under way.
    pub(super) fn running_hunt(&self) -> Option<&Hunt> {
        self.control
            .hunt
            .as_ref()
            .filter(|hunt| hunt.state == HuntState::Running)
    }

    /// The hunt under way, to change.
    pub(super) fn running_hunt_mut(&mut self) -> Option<&mut Hunt> {
        self.control
            .hunt
            .as_mut()
            .filter(|hunt| hunt.state == HuntState::Running)
    }

    /// Whether the macro runs only for the hunt.
    pub(super) fn hunt_owns_macro(&self) -> bool {
        self.running_hunt().is_some_and(|hunt| hunt.started_macro)
    }

    /// Whether the hunt under way has its own word on this option.
    pub(super) fn hunt_covers_option(&self, name: &str) -> bool {
        self.running_hunt().is_some_and(|hunt| match name {
            "EnableCombat" => true,
            "AttackDistance" => hunt.request.distance.is_some(),
            "EnableLooting" => hunt.request.loot.is_some(),
            _ => false,
        })
    }

    /// Lays a hunt's settings over the profile's, or takes them off.
    fn lay_hunt(&mut self, scope: Option<HuntScope>, loot: Option<bool>) {
        self.combat.set_hunt(scope.clone());
        self.summon_pet.set_hunt(scope);
        self.loot.hunt_loots = loot;
        self.sync_route_after_kill();
    }

    /// Begins a hunt, in the place of one under way; the macro is started
    /// when it is stopped.
    ///
    /// # Errors
    /// The macro did not start: why. The player's settings apply again.
    pub(super) fn begin_hunt(
        &mut self,
        client: &mut dyn TankClient,
        request: HuntRequest,
    ) -> Result<(), String> {
        let replaced_owns_macro = self.hunt_owns_macro();
        // The layer is laid first, so the macro starts on it.
        self.lay_hunt(
            Some(HuntScope::new(&request.names, request.distance)),
            request.loot,
        );
        let started = self.start_macro(client);
        let now = self.control_now();
        let mut hunt = Hunt {
            request,
            state: HuntState::Running,
            reason: None,
            kills: 0,
            started_ms: now,
            ended_ms: None,
            started_macro: replaced_owns_macro || started == MacroStart::Started,
            last_loot: None,
        };
        let result = match started {
            MacroStart::Refused(why) => {
                self.lay_hunt(None, None);
                hunt.state = HuntState::Stopped;
                hunt.reason = Some(why.clone());
                hunt.ended_ms = Some(now);
                Err(why)
            }
            MacroStart::Started | MacroStart::AlreadyRunning => Ok(()),
        };
        self.control.hunt = Some(hunt);
        result
    }

    /// Ends the hunt under way, if there is one: the player's own settings
    /// apply again, and a macro it started stops.
    pub(crate) fn end_hunt(&mut self, client: &mut dyn TankClient, state: HuntState, reason: &str) {
        let now = self.control_now();
        let Some(hunt) = self.running_hunt_mut() else {
            return;
        };
        hunt.state = state;
        hunt.reason = Some(reason.to_owned());
        hunt.ended_ms = Some(now);
        let started_macro = hunt.started_macro;
        self.lay_hunt(None, None);
        if started_macro {
            self.stop_macro(client);
        }
    }
}

impl Tank {
    /// A tick of the hunt under way: whether it has come to its end.
    pub(super) fn step_hunt(&mut self, client: &mut dyn TankClient) {
        let now = self.core.control_now();
        let looter_busy = self.looter_is_busy();
        let loots = self.core.loots() && self.core.settings.inventory.loot.profile_active;
        let macro_runs = self.core.combat.enabled();
        let Some(hunt) = self.core.running_hunt_mut() else {
            return;
        };
        if !macro_runs {
            // The fight stopped the macro itself, past the shell's stop.
            let why = format!("the macro stopped: {}", self.core.combat.status());
            self.core.end_hunt(client, HuntState::Stopped, &why);
            return;
        }
        let run = hunt.seconds(now);
        if hunt.request.seconds.is_some_and(|seconds| run >= seconds) {
            self.core
                .end_hunt(client, HuntState::Done, "the time is up");
            return;
        }
        let kills = hunt.kills;
        if hunt.request.kills.is_none_or(|goal| kills < goal) {
            return;
        }
        match &mut hunt.last_loot {
            None if loots => {
                hunt.last_loot = Some(LastLoot {
                    since_ms: now,
                    busy_ms: now,
                });
                let scope = HuntScope::new(&hunt.request.names, hunt.request.distance);
                let loot = hunt.request.loot;
                self.core.lay_hunt(Some(scope.without_fighting()), loot);
                return;
            }
            None => {}
            Some(last) => {
                if looter_busy {
                    last.busy_ms = now;
                }
                if now.saturating_sub(last.busy_ms) < LAST_LOOT_QUIET_MS
                    && now.saturating_sub(last.since_ms) < LAST_LOOT_MS
                {
                    return;
                }
            }
        }
        let reason = format!("killed {kills}");
        self.core.end_hunt(client, HuntState::Done, &reason);
    }

    /// Whether the last pass was the looter's, or one that puts it off (a
    /// buff, a heal), or a corpse is open.
    fn looter_is_busy(&self) -> bool {
        self.core.loot.active_corpse() != 0
            || matches!(
                self.working_kind(),
                Some(
                    ActivityKind::Looting
                        | ActivityKind::Healing
                        | ActivityKind::Buffing
                        | ActivityKind::Upkeep
                )
            )
    }
}
