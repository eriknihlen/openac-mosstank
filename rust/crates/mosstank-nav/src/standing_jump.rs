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

/// How long a jump at most waits for the client to end the charge of another
/// one: a full charge takes a second, and the client's clock for it can stand
/// still for good on a character that has been in the world for days.
const CHARGE_LIMIT_SECONDS: f64 = 3.0;
/// How long a jump at most waits for the character to come down.
const AIR_LIMIT_SECONDS: f64 = 5.0;
/// How long a jump at most waits for the character to stand still: it slides
/// on after a landing.
const SETTLE_LIMIT_SECONDS: f64 = 1.0;

/// Whether a jump can be asked for now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ready {
    /// Not yet.
    Wait,
    /// Now.
    Ask,
    /// The client has not taken it for as long as it is waited for.
    Never,
}

/// The wait before a jump is asked for. The client charges one jump at a time
/// and refuses another meanwhile, a charge begun in the air does not hold the
/// character on its spot, and the flight under way is another jump's.
#[derive(Debug, Clone, Default)]
pub struct JumpWait {
    refused: f64,
    airborne: f64,
    sliding: f64,
}

impl JumpWait {
    /// One look, `elapsed` seconds after the one before. `slides` is whether
    /// the character still moves by itself on the ground.
    pub fn look(
        &mut self,
        report: &MoveReport,
        is_airborne: bool,
        slides: bool,
        elapsed: f64,
    ) -> Ready {
        let elapsed = elapsed.max(0.0);
        if self.refused >= CHARGE_LIMIT_SECONDS {
            Ready::Never
        } else if report.jump_charging {
            self.refused += elapsed;
            Ready::Wait
        } else if is_airborne && self.airborne < AIR_LIMIT_SECONDS {
            self.airborne += elapsed;
            Ready::Wait
        } else if slides && self.sliding < SETTLE_LIMIT_SECONDS {
            self.sliding += elapsed;
            Ready::Wait
        } else {
            Ready::Ask
        }
    }

    /// The client refused the jump when it was asked: it is waited for as for
    /// a charge.
    pub fn refused(&mut self, elapsed: f64) {
        self.refused += elapsed.max(0.0);
    }
}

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
/// nothing of the ground being left; it says which jump is in the air, as one
/// asked for by somebody else counts too. The air is looked for; but the
/// looks can have a gap that a whole jump fits in (one long pass of the
/// client, or a route that lost its turn), and a jump missed so must not be
/// made again from where it came down.
#[derive(Debug, Clone, Default)]
pub struct JumpWatch {
    asked_at: Position,
    /// The client's number for this jump; `None` for one charged on the held
    /// jump key, which it does not count.
    sequence: Option<i64>,
    /// No movement key goes with it: it comes down where it left.
    straight_up: bool,
    looked_ms: i64,
    let_go: bool,
    airborne: bool,
    gap: bool,
}

impl JumpWatch {
    /// A jump about to be asked for from `asked_at` in the pass `pass_ms`,
    /// with the report as it was before.
    #[must_use]
    pub fn new(asked_at: Position, before: &MoveReport, pass_ms: i64, straight_up: bool) -> Self {
        Self {
            asked_at,
            sequence: Some(before.jump_sequence + 1),
            looked_ms: pass_ms,
            straight_up,
            ..Self::default()
        }
    }

    /// A jump about to be charged on the held jump key.
    #[must_use]
    pub fn on_held_key(asked_at: Position, pass_ms: i64) -> Self {
        Self {
            asked_at,
            looked_ms: pass_ms,
            ..Self::default()
        }
    }

    /// Whether the client has yet to let go of this jump.
    #[must_use]
    pub fn is_charging(&self, report: &MoveReport) -> bool {
        !self.let_go
            && self.sequence.is_none_or(|own| {
                report.jump_sequence < own || (report.jump_sequence == own && report.jump_charging)
            })
    }

    /// One look. `released` is whether the plugin has let go of the held jump
    /// key, which makes the air the jump's when the client does not count it.
    pub fn look(
        &mut self,
        snapshot: &NavigationSnapshot,
        report: &MoveReport,
        pass_ms: i64,
        released: bool,
    ) {
        self.let_go = !self.is_charging(report);
        self.airborne |= snapshot.is_airborne
            && match self.sequence {
                Some(own) => self.let_go && report.jump_sequence == own,
                None => released,
            };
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
        } else if self.gap && self.straight_up {
            // Where it stands says nothing of a jump that goes nowhere.
            Outcome::Jumped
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
        now.horizontal_distance_metres(&self.asked_at) <= SPOT_METERS
            && self.height_from(now) <= SPOT_METERS
    }

    /// How far above or below where the jump was asked for, metres.
    fn height_from(&self, now: &Position) -> f64 {
        (now.elevation - self.asked_at.elevation).abs() * METRES_PER_MAP_UNIT
    }
}

/// How long after its key was let go of a jump in the air is first looked
/// at, milliseconds. The body takes the key's end at its next step, which the
/// client makes up to 67 ms later at full speed, or at its next pass.
const KEY_GONE_MS: i64 = 100;
/// How far a jump that takes the character along moves it after that, metres.
const LEAP_METERS: f64 = 0.1;

/// Watches a jump whose key was let go of in the air. Mostly it goes on as
/// the leap it was; but with the key gone before the body's first step in the
/// air, it only goes up and down.
#[derive(Debug, Clone)]
pub struct KeylessJump {
    watch: JumpWatch,
    let_go_ms: i64,
    /// The jump had taken the character along before its key was let go of.
    on_its_way: bool,
    seen_at: Option<Position>,
}

impl KeylessJump {
    /// `watch`'s jump, its key let go of in the pass `pass_ms` with the
    /// character at `now`.
    #[must_use]
    pub fn new(watch: JumpWatch, now: &Position, pass_ms: i64) -> Self {
        Self {
            on_its_way: now.horizontal_distance_metres(&watch.asked_at) > SPOT_METERS,
            watch,
            let_go_ms: pass_ms,
            seen_at: None,
        }
    }

    /// One look: whether the jump leapt, or `None` while that cannot be told.
    pub fn leapt(&mut self, snapshot: &NavigationSnapshot, pass_ms: i64) -> Option<bool> {
        if self.on_its_way {
            return Some(true);
        }
        let now = &snapshot.position;
        if snapshot.is_airborne {
            if self.seen_at.is_none() && pass_ms - self.let_go_ms >= KEY_GONE_MS {
                self.seen_at = Some(now.clone());
            }
            let seen_at = self.seen_at.as_ref()?;
            return (now.horizontal_distance_metres(seen_at) > LEAP_METERS).then_some(true);
        }
        Some(match &self.seen_at {
            // It has come down, and in the air it went nowhere; off a ledge
            // it is gone from its spot all the same.
            Some(seen_at) => {
                now.horizontal_distance_metres(seen_at) > LEAP_METERS
                    || self.watch.height_from(now) > SPOT_METERS
            }
            None => !self.watch.is_on_the_spot(now),
        })
    }
}
