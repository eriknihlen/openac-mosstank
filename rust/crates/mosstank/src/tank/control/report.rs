//! What the control service tells: `status` with the macro's activity in
//! words, `help`, and the `agentState` line on the client's status board.
//!
//! The activity is read from what the rules already say of themselves: the
//! rule that won the last pass and its own status line, what holds the pass,
//! and, when no rule had work, what the fight, the buffs, the looter and the
//! route each say.

use mosstank_combat::hunt::HuntRole;
use mosstank_expr::ExpressionValue;
use openac_plugin_compat::json::JsonValue;

use super::super::Tank;
use super::hunt::HuntState;
use super::wire::{self, HuntRequest, OPS, ProfileKind, Reply, number, text, text_or_null};
use super::{QUEUED, Step};
use crate::client::TankClient;

/// The status line an agent follows the macro by.
const AGENT_STATE_STATUS_KEY: &str = "agentState";

/// How often it is published at most, milliseconds.
const PUBLISH_INTERVAL_MS: u64 = 1_000;

/// What the macro is at, in one word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ActivityKind {
    Offline,
    Loading,
    Stopped,
    Held,
    Fighting,
    Looting,
    Healing,
    Buffing,
    Travelling,
    Upkeep,
    Idle,
}

impl ActivityKind {
    fn word(self) -> &'static str {
        match self {
            Self::Offline => "offline",
            Self::Loading => "loading",
            Self::Stopped => "stopped",
            Self::Held => "held",
            Self::Fighting => "fighting",
            Self::Looting => "looting",
            Self::Healing => "healing",
            Self::Buffing => "buffing",
            Self::Travelling => "travelling",
            Self::Upkeep => "upkeep",
            Self::Idle => "idle",
        }
    }

    /// What a rule of the running list is at.
    fn of_rule(rule: &str) -> Self {
        match rule {
            "Attack" | "NavigateMonster" => Self::Fighting,
            "RechargeSelfNormal" | "RechargeSelfNoTarget" | "UseHealersHeart" => Self::Healing,
            "BuffSelf" | "BuffSelfIdle" => Self::Buffing,
            "OpenCorpsePriority"
            | "OpenCorpseIdle"
            | "NavigateCorpsePriority"
            | "NavigateCorpseIdle" => Self::Looting,
            "NavigateRoutePriority" | "NavigateRouteIdle" | "OpenDoor" => Self::Travelling,
            "IdlePeace" => Self::Idle,
            _ => Self::Upkeep,
        }
    }
}

/// What `agentState` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct AgentState {
    running: bool,
    activity: ActivityKind,
    hunt: Option<(HuntState, u32)>,
}

impl AgentState {
    fn json(self) -> String {
        let hunt = self.hunt.map_or(JsonValue::Null, |(state, kills)| {
            JsonValue::object([
                ("state", text(state.word())),
                ("kills", wire::count(u64::from(kills))),
            ])
        });
        wire::compact(&JsonValue::object([
            ("running", JsonValue::Bool(self.running)),
            ("activity", text(self.activity.word())),
            ("hunt", hunt),
        ]))
    }
}

/// An option's value as JSON, a text cut to `chars` characters.
pub(super) fn option_value(value: &ExpressionValue, chars: usize) -> JsonValue {
    match value {
        ExpressionValue::Boolean(_) => JsonValue::Bool(value.is_truthy()),
        ExpressionValue::Number(value) => number(*value),
        _ => text(wire::clip(&value.to_display_string(), chars)),
    }
}

/// Every operation in words, for a caller that knows nothing of MossTank.
pub(super) fn help() -> Reply {
    let about = format!(
        "MossTank plays the character's reflexes in Asheron's Call: it fights, heals, buffs and loots by the player's own saved rules. Send a JSON object with op and its members; every answer has ok and notice (text or null). An answer with the notice \"{QUEUED}\" is queued: ask status afterwards what came of it, with last_error when it failed. An unknown op or member is refused by name. The service itself sends no chat, no command lines and no server commands; a meta the player wrote can, while it runs."
    );
    let ops = OPS.iter().map(|op| {
        let members = op.members.iter().map(|(name, what)| (*name, text(*what)));
        JsonValue::object([
            ("op", text(op.name)),
            ("does", text(op.does)),
            ("members", JsonValue::object(members)),
        ])
    });
    let example = JsonValue::object([
        ("op", text("hunt")),
        ("names", JsonValue::array([text("drudge")])),
        ("distance", number(30.0)),
        ("kills", number(10.0)),
        ("seconds", number(600.0)),
        ("loot", JsonValue::Bool(true)),
    ]);
    Reply::ok()
        .with("about", text(about))
        .with(
            "first_time",
            text("A new character's profile lists none of its wands and weapons, and the macro uses only listed ones. 1. Send items: missing says what a hunt lacks. 2. Find a wand, staff or orb and the weapon the character fights with among what it carries, and send items.add with their object ids; add healing kits the same way. 3. Send items again until missing is empty. 4. Send hunt, and buff if every buff is to be cast afresh first: buffs are cast while the macro runs, and it casts the ones that are due by itself. The first buffing of a character can take some minutes; a hunt's seconds do not count until it is done. To have corpses looted, load a loot profile with profile.load, kind loot."),
        )
        .with("ops", JsonValue::array(ops))
        .with("example", example)
        .with(
            "example_means",
            text("Kill 10 creatures with drudge in their name that come within 30 metres, for 10 minutes at most, and loot them."),
        )
}

/// What a hunt was asked to do; `null` for what it was not given.
fn goal(request: &HuntRequest) -> JsonValue {
    let names = request.names.iter().map(|name| text(name.as_str()));
    let kills = request
        .kills
        .map_or(JsonValue::Null, |kills| wire::count(u64::from(kills)));
    JsonValue::object([
        ("names", JsonValue::array(names)),
        ("distance", request.distance.map_or(JsonValue::Null, number)),
        ("kills", kills),
        ("seconds", number(request.seconds)),
        (
            "loot",
            request.loot.map_or(JsonValue::Null, JsonValue::Bool),
        ),
        ("defend", number(request.defend)),
        ("guard", number(request.guard)),
    ])
}

impl Tank {
    /// The rule that won the last pass, by name, while the macro runs.
    fn last_rule(&self) -> Option<String> {
        if !self.core.combat.enabled() {
            return None;
        }
        self.scheduler
            .last_executed_index()
            .map(|index| self.scheduler.main_rules()[index].name())
    }

    /// What the rule that won the last pass is at; none when none had work.
    pub(super) fn working_kind(&self) -> Option<ActivityKind> {
        self.last_rule()
            .map(|rule| ActivityKind::of_rule(&rule))
            .filter(|kind| *kind != ActivityKind::Idle)
    }

    /// What holds the macro from outside its rules: the world, or a tool
    /// that has the character. A cast or a turn of the macro's own is not
    /// one.
    fn held_by(&self) -> Option<&str> {
        self.core.world_hold.or_else(|| {
            self.core
                .reported_suspension
                .as_deref()
                .filter(|why| why.ends_with("owns the character"))
        })
    }

    fn activity_kind(&self, available: bool) -> ActivityKind {
        if !available {
            ActivityKind::Offline
        } else if self.core.staged_load.is_some() {
            ActivityKind::Loading
        } else if !self.core.combat.enabled() {
            ActivityKind::Stopped
        } else if self.held_by().is_some() {
            ActivityKind::Held
        } else {
            self.working_kind().unwrap_or(ActivityKind::Idle)
        }
    }

    /// The activity in words.
    fn activity_text(&self, client: &mut dyn TankClient, kind: ActivityKind) -> String {
        let core = &self.core;
        let rule = self.last_rule().unwrap_or_default();
        let says = match kind {
            ActivityKind::Offline => return "no character is in the world".to_owned(),
            ActivityKind::Loading => return "loading the character's profiles".to_owned(),
            ActivityKind::Stopped => return "the macro is stopped".to_owned(),
            ActivityKind::Idle => return self.idle_reasons(client),
            ActivityKind::Held => self.held_by().unwrap_or_default(),
            ActivityKind::Fighting => core.combat.status(),
            ActivityKind::Healing => core.vital_status(),
            ActivityKind::Buffing => core.status.as_str(),
            ActivityKind::Looting if rule.starts_with("Navigate") => core.corpse_approach.status(),
            ActivityKind::Looting => core.loot.status.as_str(),
            ActivityKind::Travelling if rule == "OpenDoor" => core.navigation.door_status(),
            ActivityKind::Travelling => core.navigation.status(),
            ActivityKind::Upkeep => rule.as_str(),
        };
        format!("{}: {says}", kind.word())
    }

    /// Why the macro runs and does nothing, as far as its parts say.
    fn idle_reasons(&self, client: &mut dyn TankClient) -> String {
        let core = &self.core;
        let mut reasons = Vec::new();
        if core.is_guarding() {
            return "idle: guarding the character after the hunt".to_owned();
        }
        if core
            .running_hunt()
            .is_some_and(super::hunt::Hunt::is_looting_the_last)
        {
            reasons.push("the kills are done; looking for the last one's corpse".to_owned());
        } else if core.combat.fights(&core.settings.combat) {
            reasons.push(self.no_target_reason(client));
            let status = core.combat.status();
            if !matches!(status, "Waiting for a target" | "Scanning for targets") {
                reasons.push(format!("fight: {status}"));
            }
        } else {
            reasons.push("combat is off (option EnableCombat)".to_owned());
        }
        if core.loots() && !matches!(core.loot.status.as_str(), "No nearby corpses." | "Idle.") {
            reasons.push(format!("looting: {}", core.loot.status));
        }
        if core.settings.buffs.enabled && !matches!(core.status.as_str(), "" | "Idle." | "Stopped.")
        {
            reasons.push(format!("buffs: {}", core.status));
        }
        if core.settings.navigation.enabled && !core.navigation.status().is_empty() {
            reasons.push(format!("route: {}", core.navigation.status()));
        }
        format!("idle: {}", reasons.join("; "))
    }

    /// What creatures there are for the fight, which has no target.
    fn no_target_reason(&self, client: &mut dyn TankClient) -> String {
        let core = &self.core;
        let settings = &core.settings.combat;
        let range = core.combat.attack_range(settings);
        let names = core
            .running_hunt()
            .map(|hunt| hunt.request.names.join(", "))
            .filter(|names| !names.is_empty());
        let wanted = names.map_or_else(String::new, |names| format!(" named like {names}"));
        let mut seen = client.rules().hostile_targets(f32::MAX);
        seen.retain(|target| {
            !target.is_dead
                && core
                    .combat
                    .hunt_role(&target.name, f64::from(target.distance))
                    == HuntRole::Sought
        });
        let near: Vec<_> = seen
            .iter()
            .filter(|target| f64::from(target.distance) <= range)
            .collect();
        if near.is_empty() {
            let nearest = seen
                .iter()
                .min_by(|a, b| a.distance.total_cmp(&b.distance))
                .map_or_else(
                    || "none in sight".to_owned(),
                    |target| format!("the nearest is {} at {:.1} m", target.name, target.distance),
                );
            return format!("no creature{wanted} within {range:.1} m ({nearest})");
        }
        let left_alone = near
            .iter()
            .filter(|target| settings.resolve_rule(target).priority() < 0)
            .count();
        let why = if left_alone == 0 {
            String::new()
        } else {
            format!(", {left_alone} of them left alone by the monster rules")
        };
        format!(
            "creatures{wanted} within {range:.1} m: {}, none under attack{why}",
            near.len()
        )
    }

    /// The answer to `status`.
    pub(super) fn control_status(&mut self, client: &mut dyn TankClient) -> Reply {
        let available = client.rules().is_available();
        let kind = self.activity_kind(available);
        let activity = self.activity_text(client, kind);
        let profiles = {
            let (mut cx, _) = self.cx(client);
            JsonValue::object(ProfileKind::ALL.map(|kind| {
                let selected = cx.selected_profile(kind);
                (kind.word(), text_or_null(selected.as_deref()))
            }))
        };
        let core = &self.core;
        let settings = &core.settings;
        let target = if core.combat.has_target() {
            JsonValue::object([
                ("id", wire::count(u64::from(core.combat.target_id()))),
                ("name", text(core.combat.target_name())),
            ])
        } else {
            JsonValue::Null
        };
        let switches = JsonValue::object([
            ("combat", JsonValue::Bool(settings.combat.enabled)),
            ("buffing", JsonValue::Bool(settings.buffs.enabled)),
            ("looting", JsonValue::Bool(settings.inventory.loot.enabled)),
            ("navigation", JsonValue::Bool(settings.navigation.enabled)),
            ("meta", JsonValue::Bool(self.meta.enabled())),
        ]);
        let last_error = core
            .control
            .last_error
            .as_ref()
            .map_or(JsonValue::Null, |(op, why)| {
                JsonValue::object([("op", text(*op)), ("text", text(why.as_str()))])
            });
        Reply::ok()
            .with("running", JsonValue::Bool(core.combat.enabled()))
            .with("activity", text(activity))
            .with("activity_kind", text(kind.word()))
            .with("target", target)
            .with("meta_state", text(self.meta.current_state()))
            .with("profiles", profiles)
            .with("switches", switches)
            .with("kills", wire::count(core.control.kills))
            .with("hunt", self.hunt_report())
            .with("pending", wire::count(core.control.waiting() as u64))
            .with("last_error", last_error)
    }

    /// The hunt as `status` tells it: one still queued as running, so a
    /// caller does not take the last one's end for its own.
    fn hunt_report(&self) -> JsonValue {
        let control = &self.core.control;
        let queued = control.queue.iter().rev().find_map(|step| match step {
            Step::Hunt(request) => Some(request),
            _ => None,
        });
        // One not begun has its preparing before it.
        let mut preparing = queued.is_some();
        let mut guarding = false;
        let mut warnings: &[String] = &[];
        let (state, reason, kills, seconds, request) = match (queued, &control.hunt) {
            (Some(request), _) => (
                HuntState::Running,
                Some("it begins on the next tick"),
                0,
                0.0,
                request,
            ),
            (None, Some(hunt)) => {
                preparing = hunt.is_preparing();
                guarding = hunt.is_guarding();
                warnings = &hunt.warnings;
                (
                    hunt.state,
                    if hunt.is_looting_the_last() {
                        Some("looting the last kill")
                    } else {
                        hunt.reason.as_deref()
                    },
                    hunt.kills,
                    hunt.seconds(self.core.control_now()),
                    &hunt.request,
                )
            }
            (None, None) => return JsonValue::Null,
        };
        JsonValue::object([
            ("state", text(state.word())),
            ("preparing", JsonValue::Bool(preparing)),
            ("guarding", JsonValue::Bool(guarding)),
            ("reason", text_or_null(reason)),
            ("kills", wire::count(u64::from(kills))),
            ("seconds", number((seconds * 10.0).round() / 10.0)),
            ("goal", goal(request)),
            (
                "warnings",
                JsonValue::array(warnings.iter().map(|warning| text(warning.as_str()))),
            ),
        ])
    }

    /// `agentState` on the client's status board: when it changed, and at
    /// most once a second.
    pub(super) fn publish_agent_state(&mut self, client: &mut dyn TankClient) {
        let available = client.rules().is_available();
        let state = AgentState {
            running: self.core.combat.enabled(),
            activity: self.activity_kind(available),
            hunt: self
                .core
                .control
                .hunt
                .as_ref()
                .map(|hunt| (hunt.state, hunt.kills)),
        };
        let now = self.core.control_now();
        let control = &mut self.core.control;
        if control.published == Some(state) || now < control.next_publish_ms {
            return;
        }
        control.next_publish_ms = now + PUBLISH_INTERVAL_MS;
        if client.status_publish(AGENT_STATE_STATUS_KEY, Some(&state.json())) {
            control.published = Some(state);
        }
    }
}
