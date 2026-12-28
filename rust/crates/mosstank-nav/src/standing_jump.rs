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
use ac_plugin_abi::navigation::{MoveReport, MoveState};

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

/// Whether the client has let go of the jump asked for when `before` jumps
/// had been begun. It counts a jump when it is asked for, so the count alone
/// says nothing of the ground being left.
#[must_use]
pub fn was_let_go(report: &MoveReport, before: i64) -> bool {
    report.jump_sequence != before && !report.jump_charging
}
