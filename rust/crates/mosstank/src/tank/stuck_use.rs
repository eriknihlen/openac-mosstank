//! An item use the server never answers (register MACRO-3). The client
//! counts the character busy from the use until the server's answer, with
//! no time limit, and takes no other item request meanwhile: no weapon
//! swap, no craft, no loot. A server that drops the answer (a use whose
//! walk a melee charge broke off) would leave the macro standing for good.

/// How long a use may go unanswered, the character standing still with
/// nothing else in flight, before it is given up.
pub(crate) const STUCK_USE_SECONDS: f64 = 15.0;

/// The most one frame counts for: after a hitch, the answer may still be
/// waiting to be read.
const LONGEST_FRAME_SECONDS: f64 = 1.0;

/// Which use is waited for: what was used, on what, and the last answer
/// heard before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct UnansweredUse {
    pub(crate) source: u32,
    pub(crate) target: u32,
    pub(crate) answered_revision: i64,
}

/// The wait for the server's answer.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct StuckUseWatch {
    waiting: Option<(UnansweredUse, f64)>,
}

impl StuckUseWatch {
    /// Takes one frame's look: the use that waits with nothing else going
    /// on, if any. True when it has waited long enough to be given up; the
    /// wait then starts over.
    pub(crate) fn observe(&mut self, waiting: Option<UnansweredUse>, elapsed_seconds: f64) -> bool {
        let Some(now) = waiting else {
            self.waiting = None;
            return false;
        };
        let seconds = match self.waiting {
            Some((before, seconds)) if before == now => {
                seconds + elapsed_seconds.clamp(0.0, LONGEST_FRAME_SECONDS)
            }
            _ => 0.0,
        };
        let stuck = seconds >= STUCK_USE_SECONDS;
        self.waiting = (!stuck).then_some((now, seconds));
        stuck
    }
}
