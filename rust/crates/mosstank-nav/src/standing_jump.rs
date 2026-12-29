//! How a jump from a standstill is asked of the client. The character
//! stands still through a charge only when the charge began before any
//! movement key was down; a key already down walks it over the ground until
//! the jump leaves. So the jump is asked for first and its keys are pressed
//! once the body has begun to charge: they then move nothing until the jump
//! leaves with them.
//!
//! Counting ticks cannot tell when that is: the client moves the body once
//! per pass and may raise several ticks in one pass, or none. What can is
//! its wall time, which every call in a pass agrees on
//! ([`ac_plugin_abi::host::Clock::utc_unix_ms`]): once it has moved on, the
//! body has moved since the jump was asked for.

use ac_plugin_abi::TICK_SECONDS;
use ac_plugin_abi::navigation::{MoveReport, MoveState, NavigationSnapshot};
use ac_plugin_abi::world::{METRES_PER_MAP_UNIT, Position};

/// The least power that lifts the character off the ground; the client
/// gives a weaker jump no speed upward at all.
const LEAST_LIFTING_POWER: f32 = 0.0002;

/// The least power whose charge (a full one takes a second) is sure to see a
/// tick between the pass it begins in and the pass it is let go in: two
/// ticks' worth.
#[allow(clippy::cast_possible_truncation)]
const LEAST_CHARGE_FIRST_POWER: f32 = (2.0 * TICK_SECONDS) as f32;

/// Whether a jump of `power` leaves the ground at all.
#[must_use]
pub fn lifts(power: f32) -> bool {
    power > LEAST_LIFTING_POWER
}

/// Whether a jump of `power` can have its keys pressed
/// after the charge began. A shorter one could be gone before the keys are
/// down, so its keys go first.
#[must_use]
pub fn can_charge_first(power: f32) -> bool {
    power >= LEAST_CHARGE_FIRST_POWER
}

/// Whether the client carries out a move over the ground now, which a jump
/// takes along as a running jump.
#[must_use]
pub fn is_under_way(report: &MoveReport) -> bool {
    report.travel.state == MoveState::Moving || report.strafe.state == MoveState::Moving
}

/// How long a jump at most waits for the character to stand still first: it
/// bounces and slides on after a landing, and a charge begun in the air does
/// not hold it on its spot.
pub const SETTLE_LIMIT_SECONDS: f64 = 1.0;

/// How far from where it was asked for, over the ground or up and down, a
/// jump may end and still count as on the spot, metres: a jump of the
/// shortest standing charge goes further in every direction.
const SPOT_METERS: f64 = 0.5;
/// A stretch without a look this long may hide a whole jump, milliseconds:
/// the lowest one the client makes stays up for longer.
const UNSEEN_JUMP_MS: i64 = 300;

/// What became of a jump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The client still charges it, or has not begun to.
    Charging,
    /// The character has been in the air, or came down somewhere else while
    /// nobody looked.
    Jumped,
    /// Nothing came of it and the character is where it was: it can be asked
    /// for again.
    OnTheSpot,
    /// Nothing came of it and the character has walked off: a jump from here
    /// would come down somewhere else.
    WalkedOff,
}

/// Watches one jump from the moment it is asked for.
///
/// The client counts a jump when it is asked for, so its count alone says
/// nothing of the ground being left. The air is looked for instead; but the
/// looks can have a gap that a whole jump fits in (one long pass of the
/// client, or a route that lost its turn), and a jump missed so must not be
/// made again from where it came down.
#[derive(Debug, Clone, Default)]
pub struct JumpWatch {
    asked_at: Position,
    sequence: i64,
    looked_ms: i64,
    let_go: bool,
    airborne: bool,
    gap: bool,
}

impl JumpWatch {
    /// A jump about to be asked for from `asked_at` in the pass `pass_ms`.
    #[must_use]
    pub fn new(asked_at: Position, report: &MoveReport, pass_ms: i64) -> Self {
        Self {
            asked_at,
            sequence: report.jump_sequence,
            looked_ms: pass_ms,
            ..Self::default()
        }
    }

    /// One look. `released` is whether the charge is over by the plugin's
    /// own count; before it, only the client's word makes the air the
    /// jump's.
    pub fn look(
        &mut self,
        snapshot: &NavigationSnapshot,
        report: &MoveReport,
        pass_ms: i64,
        released: bool,
    ) {
        self.let_go = report.jump_sequence != self.sequence && !report.jump_charging;
        self.airborne |= snapshot.is_airborne && (released || self.let_go);
        self.gap |= self.let_go && pass_ms - self.looked_ms >= UNSEEN_JUMP_MS;
        self.looked_ms = pass_ms;
    }

    /// The character has been seen in the air.
    #[must_use]
    pub fn was_airborne(&self) -> bool {
        self.airborne
    }

    /// The client has let go of the jump.
    #[must_use]
    pub fn was_let_go(&self) -> bool {
        self.let_go
    }

    /// What became of the jump, by the looks so far, with the character
    /// standing at `now`.
    #[must_use]
    pub fn outcome(&self, now: &Position) -> Outcome {
        if self.airborne {
            Outcome::Jumped
        } else if !self.let_go {
            Outcome::Charging
        } else if self.is_on_the_spot(now) {
            Outcome::OnTheSpot
        } else if self.gap {
            Outcome::Jumped
        } else {
            Outcome::WalkedOff
        }
    }

    /// Whether the character is still where the jump was asked for: neither
    /// beside it nor above or below it, as off a ledge.
    #[must_use]
    pub fn is_on_the_spot(&self, now: &Position) -> bool {
        let height = (now.elevation - self.asked_at.elevation).abs() * METRES_PER_MAP_UNIT;
        now.horizontal_distance_metres(&self.asked_at) <= SPOT_METERS && height <= SPOT_METERS
    }
}
