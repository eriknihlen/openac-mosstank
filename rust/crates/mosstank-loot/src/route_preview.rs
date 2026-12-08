//! What the client's pathing says of the way to each corpse
//! (`NavigationPreviewPath`): asked once a corpse is one the looter would
//! take, kept while the character stays near where it was asked from, and
//! read by the picks, the open and the corpse walk (MossTank register
//! LOOT-8).
//!
//! - A corpse the client finds no route to is set aside from where the
//!   character stands, before anyone walks into the wall.
//! - A corpse whose route is longer than the looter's reach is set aside the
//!   same way: the reach is a distance walked, not one through a wall.
//! - A corpse whose route goes round something (much longer than the
//!   straight line) goes to the client's own walk at once, rather than to
//!   the server's or the mover's straight walk and the stuck time after it.
//!
//! A preview is a hint: while none has come (a client that cannot preview,
//! one still planning) everything goes on as without it, the stuck walks
//! still handing a corpse to the client's walk.

use ac_plugin_abi::navigation::{NavigationPlan, NavigationPlanStatus};
use ac_plugin_abi::world::Position;
use mosstank_automation::heading;

use crate::controller::{LootController, whole};
use crate::corpse_approach::CLIENT_WALK_ARRIVAL_METERS;
use crate::host::{LootCorpse, LootHost};

/// How far the character may be from where a preview was asked before it is
/// asked again, metres: the route from here is no longer that route.
pub const ROUTE_PREVIEW_STALE_METERS: f64 = 5.0;

/// How long a preview may go unanswered before it is taken as no answer,
/// seconds.
pub const ROUTE_PREVIEW_TIMEOUT_SECONDS: f64 = 5.0;

/// How many previews may be out at once.
pub const ROUTE_PREVIEWS_IN_FLIGHT: usize = 4;

/// Inside this the open goes out without its preview, metres: the server's
/// walk from here is a step or two.
pub const OPEN_WITHOUT_PREVIEW_METERS: f64 = 2.0;

/// How long the open waits for a preview still out, seconds.
pub const ROUTE_PREVIEW_WAIT_SECONDS: f64 = 1.0;

/// A route goes round something when it is this much longer than the
/// straight line, metres...
pub const DETOUR_EXTRA_METERS: f64 = 3.0;

/// ...and this many times as long.
pub const DETOUR_RATIO: f64 = 1.5;

/// What the client's pathing says of the way to a corpse from here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RouteVerdict {
    /// Nothing known: no preview, or one from elsewhere, or no answer.
    Unknown,
    /// A preview is out.
    Pending,
    /// A route close to the straight line, metres long.
    Straight(f64),
    /// A route that goes round something, metres long.
    Detour(f64),
    /// No route.
    NoRoute,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PreviewState {
    Pending { handle: u32, asked_at: f64 },
    Routed { length: f64 },
    NoRoute,
    Unknown,
}

/// One corpse's preview.
#[derive(Debug, Clone)]
pub(crate) struct RoutePreview {
    pub(crate) state: PreviewState,
    /// Where the character stood when it was asked.
    pub(crate) from: Position,
    /// The straight way it had to go then, metres: to the arrival distance
    /// short of the corpse.
    pub(crate) straight: f64,
}

impl LootController {
    fn route_preview_fresh(preview: &RoutePreview, own: &Position) -> bool {
        preview.from.is_outdoor == own.is_outdoor
            && heading::horizontal_distance_meters(own, &preview.from) < ROUTE_PREVIEW_STALE_METERS
    }

    /// Asks the client for the way to a corpse the looter would take, unless
    /// a preview from near here is already known or out.
    pub(crate) fn ask_route_preview(
        &mut self,
        host: &mut dyn LootHost,
        corpse: &LootCorpse,
        own: &Position,
    ) {
        let Some(position) = corpse.position.as_ref() else {
            return;
        };
        if let Some(preview) = self.route_previews.get(&corpse.object_id)
            && Self::route_preview_fresh(preview, own)
        {
            return;
        }
        let in_flight = self
            .route_previews
            .values()
            .filter(|preview| matches!(preview.state, PreviewState::Pending { .. }))
            .count();
        if in_flight >= ROUTE_PREVIEWS_IN_FLIGHT {
            return;
        }
        let straight = (heading::horizontal_distance_meters(own, position)
            - f64::from(CLIENT_WALK_ARRIVAL_METERS))
        .max(0.0);
        let handle = host.preview_route_to_object(corpse.object_id, CLIENT_WALK_ARRIVAL_METERS);
        let state = if handle == 0 {
            // A client that cannot preview: not asked again from near here.
            PreviewState::Unknown
        } else {
            PreviewState::Pending {
                handle,
                asked_at: self.lifetime,
            }
        };
        self.route_previews.insert(
            corpse.object_id,
            RoutePreview {
                state,
                from: own.clone(),
                straight,
            },
        );
    }

    /// What the client's pathing says of the way to this corpse from
    /// `own`.
    pub fn route_verdict(&mut self, own: &Position, corpse_id: u32) -> RouteVerdict {
        let lifetime = self.lifetime;
        let Some(preview) = self.route_previews.get_mut(&corpse_id) else {
            return RouteVerdict::Unknown;
        };
        if !Self::route_preview_fresh(preview, own) {
            return RouteVerdict::Unknown;
        }
        match preview.state {
            PreviewState::Pending { asked_at, .. } => {
                if lifetime - asked_at >= ROUTE_PREVIEW_TIMEOUT_SECONDS {
                    preview.state = PreviewState::Unknown;
                    RouteVerdict::Unknown
                } else {
                    RouteVerdict::Pending
                }
            }
            PreviewState::Routed { length } => {
                if length - preview.straight > DETOUR_EXTRA_METERS
                    && length > preview.straight * DETOUR_RATIO
                {
                    RouteVerdict::Detour(length)
                } else {
                    RouteVerdict::Straight(length)
                }
            }
            PreviewState::NoRoute => RouteVerdict::NoRoute,
            PreviewState::Unknown => RouteVerdict::Unknown,
        }
    }

    /// A preview the client answered (`Event::NavigationPlan`).
    pub fn on_route_preview(&mut self, plan: &NavigationPlan) {
        let Some(preview) = self.route_previews.values_mut().find(|preview| {
            matches!(preview.state, PreviewState::Pending { handle, .. } if handle == plan.handle)
        }) else {
            return;
        };
        preview.state = match plan.status {
            NavigationPlanStatus::Routed if plan.length_meters.is_finite() => {
                PreviewState::Routed {
                    length: f64::from(plan.length_meters),
                }
            }
            NavigationPlanStatus::NoRoute => PreviewState::NoRoute,
            _ => PreviewState::Unknown,
        };
    }

    /// Whether the route preview rules a corpse out from here: no route, or
    /// a route longer than `route_reach`. One ruled out is set aside from
    /// here, as a corpse out of reach is.
    pub(crate) fn route_rules_out(
        &mut self,
        corpse: &LootCorpse,
        own: &Position,
        route_reach: f64,
    ) -> bool {
        let reason = match self.route_verdict(own, corpse.object_id) {
            RouteVerdict::NoRoute => "the client's pathing finds no route to it".to_owned(),
            RouteVerdict::Straight(length) | RouteVerdict::Detour(length)
                if length > route_reach =>
            {
                format!(
                    "the way there is {} m, past the {} m the looter goes",
                    whole(length),
                    whole(route_reach)
                )
            }
            _ => return false,
        };
        self.set_aside_unreachable_corpse(corpse.object_id, &reason, own);
        true
    }

    /// The route's length, when a preview from here has one.
    pub(crate) fn route_length(&mut self, own: &Position, corpse_id: u32) -> Option<f64> {
        match self.route_verdict(own, corpse_id) {
            RouteVerdict::Straight(length) | RouteVerdict::Detour(length) => Some(length),
            _ => None,
        }
    }

    /// Drops the previews of corpses the client no longer reports.
    pub(crate) fn prune_route_previews(&mut self) {
        let present = &self.present_corpses;
        self.route_previews.retain(|id, _| present.contains(id));
    }
}

/// The words a detour is handed to the client's walk with.
#[must_use]
pub fn detour_reason(length: f64, straight_meters: f64) -> String {
    format!(
        "the way there goes round something ({} m by route, {} m straight)",
        whole(length),
        whole(straight_meters)
    )
}
