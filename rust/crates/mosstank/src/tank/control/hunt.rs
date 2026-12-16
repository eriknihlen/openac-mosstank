//! A bounded hunt: the macro run for so many kills or so long, on settings
//! of its own, and the guard after it.
//!
//! Its settings are a layer the fight, the pet summoner and the looter hold
//! beside the profile's ([`HuntScope`], `LootController::hunt_loots`). The
//! profile's settings in memory are never touched, so no save can carry a
//! hunt's, and whatever ends it only has to drop the layer
//! ([`Core::end_hunt`], which every stop, death and end of a session goes
//! through).
//!
//! A hunt that is done and had started the macro leaves it running for a
//! while, the guard: it heals, buffs and fights what comes near, and seeks,
//! loots and walks nothing, so the character is not left standing there
//! while the caller thinks.

use mosstank_combat::hunt::HuntScope;

use super::super::commands::MacroStart;
use super::super::{Core, Tank};
use super::report::ActivityKind;
use super::wire::{DEFAULT_HUNT_SECONDS, HuntRequest};
use crate::client::TankClient;

/// How long a hunt may prepare before its seconds count anyway,
/// milliseconds.
const PREPARING_MS: u64 = 600_000;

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

/// The looting of the last kill, the seeking over.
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
    /// What its caller should know, as things stood when it began.
    pub(super) warnings: Vec<String>,
    started_ms: u64,
    /// When its seconds began to count: the buffs due at its start were on,
    /// or it had its first fight. None while it prepares.
    prepared_ms: Option<u64>,
    /// The buff rule's idle looks as it began: one more, and the buffs are
    /// on.
    idle_looks: u64,
    ended_ms: Option<u64>,
    /// The macro runs only for it, so it stops after it.
    started_macro: bool,
    /// `EnableCombat` as it was last seen: switched off, it ends the hunt.
    combat_on: bool,
    last_loot: Option<LastLoot>,
    /// When the guard after it ends, while there is one.
    guard_until_ms: Option<u64>,
}

impl Hunt {
    /// A kill of this character's counts when it is of a creature the hunt
    /// seeks; one made while the last was looted is self-defence.
    pub(super) fn count_kill(&mut self, name: &str) {
        if self.last_loot.is_none() && self.layer().0.names(name) {
            self.kills = self.kills.saturating_add(1);
        }
    }

    /// How long it has run, or ran, seconds, its preparing not counted.
    #[allow(clippy::cast_precision_loss)]
    pub(super) fn seconds(&self, now: u64) -> f64 {
        let end = self.ended_ms.unwrap_or(now);
        let since = self.prepared_ms.unwrap_or(end);
        end.saturating_sub(since) as f64 / 1000.0
    }

    /// Whether it still casts the buffs due as it began, before its first
    /// fight.
    pub(super) fn is_preparing(&self) -> bool {
        self.state == HuntState::Running && self.prepared_ms.is_none()
    }

    /// Whether only the last kill's loot is left.
    pub(super) fn is_looting_the_last(&self) -> bool {
        self.state == HuntState::Running && self.last_loot.is_some()
    }

    /// Whether the macro still guards the character after it.
    pub(super) fn is_guarding(&self) -> bool {
        self.guard_until_ms.is_some()
    }

    /// Whether it has a word on what the macro does.
    fn is_in_force(&self) -> bool {
        self.state == HuntState::Running || self.is_guarding()
    }

    /// Its settings now: the fight's, and its word on looting.
    fn layer(&self) -> (HuntScope, Option<bool>) {
        let request = &self.request;
        let scope = HuntScope::new(
            &request.names,
            request.distance,
            request.defend,
            self.combat_on,
        );
        if self.is_guarding() {
            (scope.only_defending(), Some(false))
        } else if self.last_loot.is_some() {
            (scope.only_defending(), request.loot)
        } else {
            (scope, request.loot)
        }
    }
}

/// What the caller should know of a hunt as it begins.
fn hunt_warnings(core: &Core, meta_enabled: bool, request: &HuntRequest) -> Vec<String> {
    let mut warnings = Vec::new();
    let loot = &core.settings.inventory.loot;
    let navigation = &core.settings.navigation;
    if !request.seconds_given {
        warnings.push(format!(
            "no seconds were given: the hunt ends after {DEFAULT_HUNT_SECONDS} seconds at the latest, its first buffing not counted"
        ));
    }
    let minimum = core.settings.combat.minimum_range;
    if request.defend > 0.0 && request.defend <= minimum {
        warnings.push(format!(
            "defend does nothing: the profile's AttackMinimumDistance leaves every creature nearer than {minimum} metres alone"
        ));
    }
    if request.loot.unwrap_or(loot.enabled) {
        if !loot.profile_active {
            warnings.push("no loot profile is active: nothing is looted".to_owned());
        } else if loot.rules.is_empty() && loot.external_classifier_id.trim().is_empty() {
            warnings.push("the loot profile has no rules: nothing is looted".to_owned());
        } else if !navigation.enabled || loot.corpse_approach_range <= 0.0 {
            warnings.push(
                "corpses are opened only within reach: walking to them needs the options EnableNav and CorpseApproachRange-Max"
                    .to_owned(),
            );
        }
    }
    if navigation.enabled && !navigation.waypoints.is_empty() {
        warnings.push("navigation is on: the character also walks its route".to_owned());
    }
    if meta_enabled {
        warnings.push(
            "the meta is on: it runs during the hunt too, and may send chat and commands of its own"
                .to_owned(),
        );
    }
    warnings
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

    /// Whether a hunt or the guard after one is in force.
    pub(super) fn hunt_in_force(&self) -> bool {
        self.control.hunt.as_ref().is_some_and(Hunt::is_in_force)
    }

    /// Whether the macro only guards the character after a hunt: it walks
    /// nowhere and the meta waits.
    pub(crate) fn is_guarding(&self) -> bool {
        self.control.hunt.as_ref().is_some_and(Hunt::is_guarding)
    }

    /// Whether the macro runs only for a hunt, or for the guard after it.
    pub(super) fn hunt_owns_macro(&self) -> bool {
        self.control
            .hunt
            .as_ref()
            .is_some_and(|hunt| hunt.is_in_force() && hunt.started_macro)
    }

    /// Whether switching combat off now ends the hunt under way.
    pub(super) fn hunt_heeds_combat_switch(&self) -> bool {
        self.running_hunt().is_some_and(|hunt| hunt.combat_on)
    }

    /// Whether the hunt under way has its own word on this option.
    pub(super) fn hunt_covers_option(&self, name: &str) -> bool {
        self.running_hunt().is_some_and(|hunt| match name {
            "AttackDistance" => hunt.request.distance.is_some(),
            "EnableLooting" => hunt.request.loot.is_some(),
            _ => false,
        })
    }

    /// Lays the settings of the hunt in force over the profile's, or takes
    /// them off when none is.
    fn lay_hunt(&mut self) {
        let layer = self
            .control
            .hunt
            .as_ref()
            .filter(|hunt| hunt.is_in_force())
            .map(Hunt::layer);
        let (scope, loot) = layer.map_or((None, None), |(scope, loot)| (Some(scope), loot));
        self.combat.set_hunt(scope.clone());
        self.summon_pet.set_hunt(scope);
        self.loot.hunt_loots = loot;
        self.sync_route_after_kill();
    }

    /// Begins a hunt, in the place of one in force; the macro is started
    /// when it is stopped. `lacking`: what the profile lacks for one.
    ///
    /// # Errors
    /// The hunt cannot be, which leaves one in force as it is, or the macro
    /// did not start: why.
    pub(super) fn begin_hunt(
        &mut self,
        client: &mut dyn TankClient,
        request: HuntRequest,
        meta_enabled: bool,
        lacking: Option<String>,
    ) -> Result<(), String> {
        let minimum = self.settings.combat.minimum_range;
        let too_near = request
            .distance
            .filter(|distance| *distance <= minimum)
            .map(|distance| {
                format!(
                    "distance {distance} is not past the profile's AttackMinimumDistance, {minimum} metres: nearer creatures are not attacked"
                )
            });
        let impossible = lacking.or(too_near);
        if let Some(why) = &impossible
            && self.hunt_in_force()
        {
            return Err(why.clone());
        }
        let now = self.control_now();
        let mut hunt = Hunt {
            warnings: hunt_warnings(self, meta_enabled, &request),
            request,
            state: HuntState::Running,
            reason: None,
            kills: 0,
            started_ms: now,
            prepared_ms: None,
            idle_looks: self.buff_rule.idle_looks(),
            ended_ms: None,
            started_macro: self.hunt_owns_macro(),
            combat_on: self.settings.combat.enabled,
            last_loot: None,
            guard_until_ms: None,
        };
        let refused = impossible.or_else(|| {
            // The layer is laid first, so the macro starts on it.
            self.control.hunt = Some(hunt.clone());
            self.lay_hunt();
            match self.start_macro(client) {
                MacroStart::Started => {
                    hunt.started_macro = true;
                    None
                }
                MacroStart::AlreadyRunning => None,
                MacroStart::Refused(why) => Some(why),
            }
        });
        if let Some(why) = &refused {
            hunt.state = HuntState::Stopped;
            hunt.reason = Some(why.clone());
            hunt.ended_ms = Some(now);
        }
        self.control.hunt = Some(hunt);
        self.lay_hunt();
        refused.map_or(Ok(()), Err)
    }

    /// Ends the hunt in force, or the guard after it, if there is one: the
    /// player's own settings apply again, and a macro it started stops. A
    /// hunt that was done stays done.
    pub(crate) fn end_hunt(&mut self, client: &mut dyn TankClient, state: HuntState, reason: &str) {
        let now = self.control_now();
        let Some(hunt) = self.control.hunt.as_mut().filter(|hunt| hunt.is_in_force()) else {
            return;
        };
        if hunt.state == HuntState::Running {
            hunt.state = state;
            hunt.reason = Some(reason.to_owned());
            hunt.ended_ms = Some(now);
        }
        hunt.guard_until_ms = None;
        let started_macro = hunt.started_macro;
        self.lay_hunt();
        if started_macro {
            self.stop_macro(client);
        }
    }

    /// The hunt has done what it was asked: it ends, and a macro it started
    /// guards the character for a while.
    fn finish_hunt(&mut self, client: &mut dyn TankClient, reason: &str) {
        let now = self.control_now();
        let Some(hunt) = self.running_hunt_mut() else {
            return;
        };
        if !hunt.started_macro || hunt.request.guard <= 0.0 {
            self.end_hunt(client, HuntState::Done, reason);
            return;
        }
        hunt.state = HuntState::Done;
        hunt.reason = Some(reason.to_owned());
        hunt.ended_ms = Some(now);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let guard_ms = (hunt.request.guard * 1000.0) as u64;
        hunt.guard_until_ms = Some(now + guard_ms);
        self.lay_hunt();
    }

    /// Somebody started the macro while it ran for a hunt: it is theirs, so
    /// it keeps running after the hunt, and a guard gives way to it. Whether
    /// it was the hunt's.
    pub(crate) fn take_macro_from_hunt(&mut self) -> bool {
        if !self.hunt_owns_macro() {
            return false;
        }
        if let Some(hunt) = &mut self.control.hunt {
            hunt.started_macro = false;
            hunt.guard_until_ms = None;
        }
        self.lay_hunt();
        true
    }
}

impl Tank {
    /// A tick of the hunt in force: whether it, or its guard, has come to
    /// its end.
    pub(super) fn step_hunt(&mut self, client: &mut dyn TankClient) {
        let now = self.core.control_now();
        let looter_busy = self.looter_is_busy();
        let loots = self.core.loots() && self.core.settings.inventory.loot.profile_active;
        let macro_runs = self.core.combat.enabled();
        let combat_on = self.core.settings.combat.enabled;
        let loading = self.core.staged_load.is_some();
        let fights =
            self.core.combat.has_target() && self.working_kind() == Some(ActivityKind::Fighting);
        let idle_looks = self.core.buff_rule.idle_looks();
        let core = &mut self.core;
        // A settings profile half loaded says nothing of the switch.
        if !loading
            && combat_on
            && let Some(hunt) = &mut core.control.hunt
            && !hunt.combat_on
        {
            hunt.combat_on = true;
            core.lay_hunt();
        }
        let Some(hunt) = core.control.hunt.as_mut().filter(|hunt| hunt.is_in_force()) else {
            return;
        };
        if !macro_runs {
            // The fight stopped the macro itself, past the shell's stop.
            let why = format!("the macro stopped: {}", core.combat.status());
            core.end_hunt(client, HuntState::Stopped, &why);
            return;
        }
        if let Some(until) = hunt.guard_until_ms {
            if now >= until {
                core.end_hunt(client, HuntState::Done, "");
            }
            return;
        }
        if !loading && hunt.combat_on && !combat_on {
            core.end_hunt(client, HuntState::Stopped, "combat was switched off");
            return;
        }
        if hunt.prepared_ms.is_none()
            && (idle_looks > hunt.idle_looks
                || fights
                || hunt.kills > 0
                || now.saturating_sub(hunt.started_ms) >= PREPARING_MS)
        {
            hunt.prepared_ms = Some(now);
        }
        if hunt.seconds(now) >= hunt.request.seconds {
            core.finish_hunt(client, "the time is up");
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
                core.lay_hunt();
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
        core.finish_hunt(client, &format!("killed {kills}"));
    }

    /// Whether the last pass was the looter's, or one that puts it off (a
    /// buff, a heal, a fight), or a corpse is open.
    fn looter_is_busy(&self) -> bool {
        self.core.loot.active_corpse() != 0
            || matches!(
                self.working_kind(),
                Some(
                    ActivityKind::Looting
                        | ActivityKind::Fighting
                        | ActivityKind::Healing
                        | ActivityKind::Buffing
                        | ActivityKind::Upkeep
                )
            )
    }
}
