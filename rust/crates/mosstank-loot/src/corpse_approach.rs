//! Walking to a corpse the looter cannot reach (`CorpseApproachController`).
//!
//! It is a navigation goal like a waypoint: the shared close-in mover,
//! aimed at wherever the chosen corpse is, re-asked every mover frame. The
//! rule sits one place above the open, so the character arrives first and
//! the open then finds the corpse inside its own reach.
//!
//! Two radii from the profile bound it. Outside the outer one there is no
//! goal (a corpse further than the profile's reach is not walked to), and
//! inside the inner one there is none either, which is what ends the walk:
//! the rule stops being valid, loses the turn, and the mover lets go.
//!
//! MossTank's one exception to the outer radius, with the own-rare walk
//! option on: a corpse holding this character's own rare is walked to out
//! to the rare reach, and a walk to it that runs out of time is given up
//! (see [`crate::own_rare`]).
//!
//! A walk that stops covering ground (a wall between the character and the
//! corpse), or an open whose walk there got no closer, is handed to the
//! client's own pathing, which plans a route round what stands in the way;
//! the route's Client pathing setting says when (never, when stuck, or for
//! every corpse walk). Only a corpse the client finds no way to is set
//! aside, and only until the character is somewhere else or the blacklist
//! period is over (MossTank register LOOT-8).

use ac_plugin_abi::navigation::{GoToState, NavigationStatus};
use ac_plugin_abi::world::Position;
use mosstank_automation::Automation;
use mosstank_combat::gate::SharedCombatModeGate;
use mosstank_combat::mover::{
    CREEP_DISTANCE_METERS, CreepSettings, NavigationMover, STUCK_SECONDS,
};
use mosstank_formats::route::ClientPathing;
use openac_plugin_compat::number;

use crate::controller::LootController;
use crate::host::{LootCorpse, LootHost};

/// How long a walk to this character's own rare corpse may go on before it
/// is given up: long enough to cover the whole rare reach at a walk.
pub const OWN_RARE_WALK_GIVE_UP_SECONDS: f64 = 60.0;

/// How near the client's route ends to the corpse, metres: well inside
/// arm's reach, so the open that follows walks no farther.
pub const CLIENT_WALK_ARRIVAL_METERS: f32 = 1.5;

/// How long a corpse walk keeps asking for a walk the client holds for
/// another owner (the player's own walk, or another plugin's) before the
/// corpse is set aside, seconds. It asks again every [`STUCK_SECONDS`].
pub const CLIENT_WALK_HELD_GIVE_UP_SECONDS: f64 = 30.0;

/// What one call of the walk works with: the client, the looter whose pick
/// it walks at (and whose settings bound it), and the creep band's
/// settings once the shared stance gate is bound.
#[allow(missing_debug_implementations)]
pub struct ApproachTurn<'a> {
    /// The client.
    pub host: &'a mut dyn LootHost,
    /// The looter.
    pub loot: &'a mut LootController,
    /// The combat and vital settings the mover's creep band pushes into
    /// magic with; `None` while no gate is bound.
    pub creep: Option<CreepSettings<'a>>,
    /// When a corpse walk goes to the client's own pathing: the route's
    /// Client pathing setting.
    pub client_pathing: ClientPathing,
}

/// The walk the corpse walk asked the client for.
#[derive(Debug, Clone, Copy)]
struct ClientWalk {
    corpse_id: u32,
    /// The client's walk sequence when it was asked for.
    sequence: i64,
}

/// A walk the client held for another owner: the hand-over it was heard
/// on, when the corpse walk first heard so and when it asks again, on the
/// walk's own clock.
#[derive(Debug, Clone, Copy)]
struct HeldAsk {
    corpse_id: u32,
    handover: u64,
    since: f64,
    next_ask: f64,
}

/// The corpse walk.
#[allow(missing_debug_implementations)]
pub struct CorpseApproachController {
    mover: NavigationMover,
    goal_corpse: u32,
    goal_distance: f64,
    goal_position: Position,
    status: String,
    /// The own-rare corpse the give-up clock is timing, or zero.
    own_rare_walk_corpse: u32,
    /// How long the mover has been armed walking to that corpse.
    own_rare_walk_seconds: f64,
    /// The client's walk under way, if this walk asked for one.
    client_walk: Option<ClientWalk>,
    /// The walk the client is holding for another owner, if it is.
    held_ask: Option<HeldAsk>,
    /// Seconds of host frames, for the pause between asks of a held walk.
    clock: f64,
}

impl Default for CorpseApproachController {
    fn default() -> Self {
        Self::new()
    }
}

fn format(value: f64, pattern: &str) -> String {
    number::format_f64(value, pattern).expect("a supported format")
}

impl CorpseApproachController {
    /// A walk with no goal.
    #[must_use]
    pub fn new() -> Self {
        Self {
            mover: NavigationMover::new(),
            goal_corpse: 0,
            goal_distance: 0.0,
            goal_position: Position::default(),
            status: "No corpse to walk to.".to_owned(),
            own_rare_walk_corpse: 0,
            own_rare_walk_seconds: 0.0,
            client_walk: None,
            held_ask: None,
            clock: 0.0,
        }
    }

    /// Whether the client is walking a route this walk asked for, so the
    /// plugin's hold on the client's walks lets it through.
    #[must_use]
    pub fn is_client_walking(&self) -> bool {
        self.client_walk.is_some()
    }

    /// Shares the stance gate the mover's creep band pushes into magic
    /// through.
    pub fn bind_combat_mode_gate(&mut self, gate: SharedCombatModeGate) {
        self.mover.bind_combat_mode_gate(gate);
    }

    /// The walk's status line.
    #[must_use]
    pub fn status(&self) -> &str {
        &self.status
    }

    /// The mover, for the owner's low-stop-distance warning.
    pub fn mover_mut(&mut self) -> &mut NavigationMover {
        &mut self.mover
    }

    /// What the rule appends to its "Running" line: the range to the corpse
    /// and where it is.
    #[must_use]
    pub fn running_detail(&self) -> String {
        if self.goal_corpse == 0 {
            return String::new();
        }
        format!(
            "[targ range {}, targ loc {}, {}, {} ]",
            format(self.goal_distance, "0.###"),
            format(self.goal_position.east_west, "0.######"),
            format(self.goal_position.north_south, "0.######"),
            format(self.goal_position.elevation, "0.######"),
        )
    }

    /// Whether the walk's pick is still outside the creep band.
    pub fn is_outside_creep_distance(&mut self, turn: &mut ApproachTurn<'_>) -> bool {
        let range = turn.loot.settings.corpse_approach_range;
        turn.loot
            .try_select_approach_corpse(turn.host, range)
            .is_some_and(|corpse| f64::from(corpse.distance) >= CREEP_DISTANCE_METERS)
    }

    /// The walk's own turn: it answers the pass and arms the mover.
    pub fn claim_from_rule_pass(&mut self, turn: &mut ApproachTurn<'_>, can_act: bool) -> bool {
        // The pass consumes whatever the mover was owed, so a rule turn and
        // a mover frame never both spend the same time.
        let _ = self.mover.take_pending_seconds();
        let claimed = self.tick(turn, can_act);
        self.mover.arm(claimed);
        claimed
    }

    /// One host frame of the armed mover. The corpse moves nowhere but the
    /// character does, so the bearing and range are asked again on the
    /// mover's own interval rather than once per rule pass.
    pub fn step_armed_mover(&mut self, turn: &mut ApproachTurn<'_>, elapsed_seconds: f64) {
        if elapsed_seconds.is_finite() && elapsed_seconds > 0.0 {
            self.clock += elapsed_seconds;
        }
        if self.mover.is_armed()
            && self.goal_corpse != 0
            && self.goal_corpse == self.own_rare_walk_corpse
            && elapsed_seconds.is_finite()
            && elapsed_seconds > 0.0
        {
            self.own_rare_walk_seconds += elapsed_seconds;
        }
        if self.mover.try_take_mover_frame(elapsed_seconds).is_some() {
            let _ = self.tick(turn, true);
        }
    }

    /// Losing the turn lets go of the keys, as the reference's navigate
    /// rule does when the pass goes to somebody else, and ends the walk it
    /// asked the client for. A corpse handed to the client's pathing stays
    /// handed over: the next turn asks for the walk again, and a wait on a
    /// walk the client held for another owner starts afresh.
    pub fn stop_for_lost_turn(&mut self, host: &mut dyn LootHost) {
        self.stop_client_walk(host);
        self.held_ask = None;
        let automation: &mut dyn Automation = host;
        self.mover.stop_for_lost_turn(automation);
        self.goal_corpse = 0;
    }

    fn tick(&mut self, turn: &mut ApproachTurn<'_>, can_act: bool) -> bool {
        let snapshot = turn.host.navigation_snapshot();
        if !can_act {
            return self.decline(turn.host, "Corpse walk paused.".to_owned());
        }
        if !turn.loot.settings.enabled {
            return self.decline(turn.host, "Looting disabled.".to_owned());
        }
        if !snapshot.is_available || snapshot.is_portal_space {
            return self.decline(turn.host, "Waiting for the world.".to_owned());
        }
        let handed = turn.loot.client_walk_corpse();
        if handed != 0 {
            return self.tick_client_walk(turn, handed);
        }
        self.held_ask = None;
        let Some(corpse) = Self::resolve_goal(turn) else {
            return self.decline(turn.host, "No corpse to walk to.".to_owned());
        };

        // The outer radius is the profile's reach and the inner one is where
        // the walk ends: both are exclusions, not a band the mover clamps
        // to. The one exception to the outer radius is this character's own
        // rare, behind its option.
        let range = turn.loot.settings.corpse_approach_range;
        let distance = f64::from(corpse.distance);
        let reach = turn.loot.approach_reach_for(turn.host, &corpse, range);
        if distance > reach {
            return self.decline(
                turn.host,
                format!(
                    "{} is outside the corpse approach range ({}m).",
                    corpse.name,
                    format(distance, "0.0")
                ),
            );
        }
        if distance <= turn.loot.settings.corpse_minimum_approach_range {
            return self.decline(turn.host, format!("Standing at {}.", corpse.name));
        }

        let own_rare_walk = turn.loot.is_own_rare_walk_goal(turn.host, &corpse);
        if own_rare_walk && self.own_rare_walk_corpse != corpse.object_id {
            self.own_rare_walk_corpse = corpse.object_id;
            self.own_rare_walk_seconds = 0.0;
        }

        let goal = corpse.position.clone().unwrap_or_default();
        self.goal_corpse = corpse.object_id;
        self.goal_distance = distance;
        self.goal_position = goal.clone();
        if turn.client_pathing == ClientPathing::Always
            && !turn.loot.client_walked_to(corpse.object_id)
        {
            self.mover.stop_movement(turn.host);
            turn.loot
                .hand_corpse_to_client_walk(turn.host, corpse.object_id, "");
            return self.tick_client_walk(turn, corpse.object_id);
        }
        self.status = if distance > range {
            format!(
                "Walking to {} ({}m), this character's rare, past the corpse approach range.",
                corpse.name,
                format(distance, "0.0")
            )
        } else {
            format!("Walking to {} ({}m).", corpse.name, format(distance, "0.0"))
        };
        let claimed = self.mover.steer(
            turn.host,
            turn.creep.as_ref(),
            &snapshot.position,
            &goal,
            distance,
        );
        if let Some(status) = self.mover.take_status() {
            self.status = status;
        }
        if claimed {
            turn.loot.note_corpse_walk_steered();
        }
        // A walk that stops covering ground has something between the
        // character and the corpse: the mover only walks straight at it, so
        // holding the turn would hold the pass for as long as the corpse
        // lasts. The walk goes to the client's pathing then, which plans a
        // route round it; with that off, every corpse walk is given up
        // (MossTank register LOOT-8). The own-rare walk is also given up
        // when it runs out of time.
        let stuck = self.mover.is_stuck();
        if stuck && turn.client_pathing != ClientPathing::Never {
            self.mover.stop_movement(turn.host);
            let reason = format!(
                "no ground covered for {} seconds",
                format(STUCK_SECONDS, "0")
            );
            turn.loot
                .hand_corpse_to_client_walk(turn.host, corpse.object_id, &reason);
            if turn.loot.client_walk_corpse() == corpse.object_id {
                return self.tick_client_walk(turn, corpse.object_id);
            }
            return self.decline(
                turn.host,
                format!("Gave up walking to {}: {reason}.", corpse.name),
            );
        }
        if stuck || (own_rare_walk && self.own_rare_walk_seconds >= OWN_RARE_WALK_GIVE_UP_SECONDS) {
            let reason = if stuck {
                format!(
                    "no ground covered for {} seconds",
                    format(STUCK_SECONDS, "0")
                )
            } else {
                format!(
                    "not reached in {} seconds",
                    format(OWN_RARE_WALK_GIVE_UP_SECONDS, "0")
                )
            };
            if own_rare_walk {
                turn.loot.give_up_own_rare_walk(corpse.object_id, &reason);
                self.own_rare_walk_corpse = 0;
                self.own_rare_walk_seconds = 0.0;
            } else {
                let from = turn.host.position();
                turn.loot
                    .set_aside_unreachable_corpse(corpse.object_id, &reason, &from);
            }
            return self.decline(
                turn.host,
                format!("Gave up walking to {}: {reason}.", corpse.name),
            );
        }
        claimed
    }

    /// No goal this pass: say why, let go of whatever the mover held, and
    /// forget the corpse so the running line does not describe a walk that
    /// is no longer happening.
    fn decline(&mut self, host: &mut dyn LootHost, status: String) -> bool {
        self.stop_client_walk(host);
        self.mover.stop_movement(host);
        self.goal_corpse = 0;
        self.status = status;
        false
    }

    /// The walk to a corpse handed to the client's pathing: asks the client
    /// for it, then follows the client's report. An arrival gives the
    /// corpse back to the open step, which finds it inside arm's reach; a
    /// walk the client finds no way for sets the corpse aside from here.
    fn tick_client_walk(&mut self, turn: &mut ApproachTurn<'_>, corpse_id: u32) -> bool {
        let Some(corpse) = turn
            .host
            .loot_corpses(f32::MAX)
            .into_iter()
            .find(|corpse| corpse.object_id == corpse_id)
        else {
            let _ = turn.loot.end_client_walk(turn.host, false, None);
            return self.decline(turn.host, "No corpse to walk to.".to_owned());
        };
        if turn.client_pathing == ClientPathing::Never {
            return self.give_up_client_walk(turn, &corpse, "Client pathing is Never");
        }
        if self.own_rare_walk_corpse == corpse_id
            && self.own_rare_walk_seconds >= OWN_RARE_WALK_GIVE_UP_SECONDS
        {
            let reason = format!(
                "not reached in {} seconds",
                format(OWN_RARE_WALK_GIVE_UP_SECONDS, "0")
            );
            let _ = turn.loot.end_client_walk(turn.host, false, None);
            turn.loot.give_up_own_rare_walk(corpse_id, &reason);
            self.own_rare_walk_corpse = 0;
            self.own_rare_walk_seconds = 0.0;
            return self.decline(
                turn.host,
                format!("Gave up walking to {}: {reason}.", corpse.name),
            );
        }

        // The hand-over is the corpse walk's this pass, steered or not.
        turn.loot.note_client_walk_held();
        let distance = f64::from(corpse.distance);
        let walking = format!(
            "Walking to {} ({}m) on the client's route.",
            corpse.name,
            format(distance, "0.0")
        );

        let asked = self.client_walk.filter(|walk| walk.corpse_id == corpse_id);
        let Some(walk) = asked else {
            // A wait belongs to the hand-over it was heard on.
            let handover = turn.loot.client_walk_handover();
            let held = self
                .held_ask
                .filter(|held| held.corpse_id == corpse_id && held.handover == handover);
            if held.is_some_and(|held| self.clock < held.next_ask) {
                // Another owner's walk has the client: the corpse stays
                // handed over and the pass goes on to the other rules.
                return self.decline(turn.host, Self::held_status(&corpse));
            }
            self.stop_client_walk(turn.host);
            self.mover.stop_movement(turn.host);
            let answer = turn
                .host
                .path_to_object(corpse_id, CLIENT_WALK_ARRIVAL_METERS);
            if answer == NavigationStatus::Held {
                // A walk held for another owner says nothing of the way to
                // the corpse: it is asked for again after a pause, and given
                // up only once it has been held for half a minute (MossTank
                // register LOOT-8).
                let since = held.map_or(self.clock, |held| held.since);
                if self.clock - since >= CLIENT_WALK_HELD_GIVE_UP_SECONDS {
                    self.held_ask = None;
                    let why = format!(
                        "another plugin or the player has been driving the character for {} seconds",
                        format(CLIENT_WALK_HELD_GIVE_UP_SECONDS, "0")
                    );
                    return self.give_up_client_walk(turn, &corpse, &why);
                }
                self.held_ask = Some(HeldAsk {
                    corpse_id,
                    handover,
                    since,
                    next_ask: self.clock + STUCK_SECONDS,
                });
                return self.decline(turn.host, Self::held_status(&corpse));
            }
            self.held_ask = None;
            if answer != NavigationStatus::Accepted {
                let why = match answer {
                    NavigationStatus::Unavailable => "the client cannot path".to_owned(),
                    other => format!("the client refused the walk ({other:?})"),
                };
                return self.give_up_client_walk(turn, &corpse, &why);
            }
            self.steer_on_client_walk(turn, &corpse);
            self.client_walk = Some(ClientWalk {
                corpse_id,
                sequence: turn.host.path_walk_report().sequence,
            });
            self.status = walking;
            return true;
        };

        self.steer_on_client_walk(turn, &corpse);
        let report = turn.host.path_walk_report();
        if report.sequence != walk.sequence {
            // A later walk replaced it: whoever asked for that one has the
            // character. The corpse goes back to the open step, the walk
            // counted as one of its tries.
            self.client_walk = None;
            let _ = turn.loot.end_client_walk(turn.host, false, None);
            turn.loot
                .count_client_walk_ended_short(corpse_id, "was replaced");
            return self.decline(
                turn.host,
                format!("The client's walk to {} was replaced.", corpse.name),
            );
        }
        match report.state {
            GoToState::None | GoToState::Planning | GoToState::Walking | GoToState::Waiting => {
                self.status = walking;
                true
            }
            GoToState::Arrived => {
                self.client_walk = None;
                let _ = turn.loot.end_client_walk(turn.host, true, None);
                self.decline(turn.host, format!("Standing at {}.", corpse.name))
            }
            GoToState::Stopped | GoToState::Interrupted => {
                // Ended short of the corpse by somebody else (this walk's own
                // stop forgets the walk first and never reads its end): the
                // corpse goes back to the open step, the walk counted as one
                // of its tries so it is not walked to without end (MossTank
                // register LOOT-8).
                self.client_walk = None;
                let _ = turn.loot.end_client_walk(turn.host, false, None);
                turn.loot.count_client_walk_ended_short(
                    corpse_id,
                    &format!("ended ({:?})", report.state),
                );
                self.decline(
                    turn.host,
                    format!("The client's walk to {} ended.", corpse.name),
                )
            }
            GoToState::Lost => {
                // Portal space or leaving the world ended it (a recall, a
                // portal): not a try at the corpse, so not counted.
                self.client_walk = None;
                let _ = turn.loot.end_client_walk(turn.host, false, None);
                self.decline(
                    turn.host,
                    format!("The client's walk to {} ended.", corpse.name),
                )
            }
            state => {
                self.client_walk = None;
                let why = match report.reason.as_deref().map(str::trim) {
                    Some(reason) if !reason.is_empty() => {
                        format!("the client's route did not get there ({reason})")
                    }
                    _ => format!("the client's route did not get there ({state:?})"),
                };
                self.give_up_client_walk(turn, &corpse, &why)
            }
        }
    }

    /// The client walks the character to the corpse for this walk: the
    /// running line names the corpse, and an open's own walk is called off
    /// by it. Never while the client holds the walk for another owner, as
    /// nothing is steered then.
    fn steer_on_client_walk(&mut self, turn: &mut ApproachTurn<'_>, corpse: &LootCorpse) {
        self.goal_corpse = corpse.object_id;
        self.goal_distance = f64::from(corpse.distance);
        self.goal_position = corpse.position.clone().unwrap_or_default();
        turn.loot.note_corpse_walk_steered();
    }

    /// The status line while the client holds the walk for another owner.
    fn held_status(corpse: &LootCorpse) -> String {
        format!(
            "Waiting to walk to {}: another plugin or the player is driving the character.",
            corpse.name
        )
    }

    /// The client's pathing found no way to the corpse: it is set aside from
    /// where the character stands.
    fn give_up_client_walk(
        &mut self,
        turn: &mut ApproachTurn<'_>,
        corpse: &LootCorpse,
        why: &str,
    ) -> bool {
        let reason = turn
            .loot
            .end_client_walk(turn.host, false, Some(why))
            .unwrap_or_else(|| why.to_owned());
        self.decline(
            turn.host,
            format!("Gave up walking to {}: {reason}.", corpse.name),
        )
    }

    /// Ends the walk this walk asked the client for, if it is still under
    /// way.
    fn stop_client_walk(&mut self, host: &mut dyn LootHost) {
        let Some(walk) = self.client_walk.take() else {
            return;
        };
        let report = host.path_walk_report();
        if report.sequence == walk.sequence
            && matches!(
                report.state,
                GoToState::Planning | GoToState::Walking | GoToState::Waiting
            )
        {
            let _ = host.stop_path_walk();
        }
    }

    /// Which corpse, and where it is now. The pick is the looter's, so a
    /// corpse the looter would refuse is never walked to; one the client
    /// cannot place is skipped, as there is nowhere to walk.
    fn resolve_goal(turn: &mut ApproachTurn<'_>) -> Option<LootCorpse> {
        let range = turn.loot.settings.corpse_approach_range;
        turn.loot
            .try_select_approach_corpse(turn.host, range)
            .filter(LootCorpse::has_position)
    }
}
