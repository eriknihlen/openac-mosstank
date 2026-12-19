//! The questions a tool puts to the client about items it must see
//! appraised (the packer, the item counter): one at a time, half a second
//! apart, only while nobody else is using the client's one appraisal slot,
//! and no more than three times for one item.

use std::collections::HashMap;

use ac_plugin_abi::items::ItemStatus;

use crate::commands::UbCall;

/// One appraisal request every 499 ms, the corpse identifier's cadence.
const REQUEST_INTERVAL_SECONDS: f64 = 0.499;
/// How long one request waits before it counts as unanswered.
pub(super) const TIMEOUT_SECONDS: f64 = 10.0;
/// Failed requests one item gets before it is decided from what the client
/// already holds.
const MAXIMUM_ATTEMPTS_PER_ITEM: i32 = 3;

/// What came of asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Asked {
    /// A request went out.
    Sent,
    /// The client is busy with somebody else's: ask again later.
    Busy,
    /// The client refused every item, each of which lost an attempt.
    Refused,
}

/// One run's requests.
#[derive(Debug, Clone, Default)]
pub(super) struct AppraisalRequests {
    attempts: HashMap<u32, i32>,
    awaiting_object_id: u32,
    awaiting_seconds: f64,
    since_request: f64,
}

impl AppraisalRequests {
    /// A new run's, whose first request need not wait.
    pub fn armed() -> Self {
        Self {
            since_request: REQUEST_INTERVAL_SECONDS,
            ..Self::default()
        }
    }

    /// Time passes, and the request in flight is watched: an answer frees
    /// the slot; silence past the timeout, or a question the client has
    /// given up on, spends one of the item's attempts.
    pub fn advance(&mut self, call: &mut UbCall<'_>, elapsed: f64) {
        self.since_request += elapsed;
        if self.awaiting_object_id == 0 {
            return;
        }
        self.awaiting_seconds += elapsed;
        if !super::has_appraisal_data(call, self.awaiting_object_id) {
            let abandoned = call.host.appraisal().last_abandoned_id == self.awaiting_object_id;
            if !abandoned && self.awaiting_seconds < TIMEOUT_SECONDS {
                return;
            }
            self.spend_attempt(self.awaiting_object_id);
        }
        self.awaiting_object_id = 0;
        self.awaiting_seconds = 0.0;
    }

    /// Whether a request is in flight.
    pub fn is_awaiting(&self) -> bool {
        self.awaiting_object_id != 0
    }

    /// Whether the pause between two requests is not over.
    pub fn is_pausing(&self) -> bool {
        self.since_request < REQUEST_INTERVAL_SECONDS
    }

    /// Whether the item has been asked about as often as it may be.
    pub fn is_out_of_attempts(&self, object_id: u32) -> bool {
        self.attempts
            .get(&object_id)
            .is_some_and(|spent| *spent >= MAXIMUM_ATTEMPTS_PER_ITEM)
    }

    /// Asks no more about an item.
    pub fn give_up_on(&mut self, object_id: u32) {
        self.attempts.insert(object_id, MAXIMUM_ATTEMPTS_PER_ITEM);
    }

    /// Asks about the first item the client will take a question about.
    pub fn ask(&mut self, call: &mut UbCall<'_>, object_ids: &[u32]) -> Asked {
        for &object_id in object_ids {
            let result = call.host.identify(object_id);
            if result.accepted() {
                self.awaiting_object_id = object_id;
                self.awaiting_seconds = 0.0;
                self.since_request = 0.0;
                return Asked::Sent;
            }
            // Busy is the client's own backpressure and says nothing about
            // this item; anything else is a refusal of this item and costs
            // it one attempt.
            if result.status == ItemStatus::Busy {
                return Asked::Busy;
            }
            self.spend_attempt(object_id);
        }
        Asked::Refused
    }

    fn spend_attempt(&mut self, object_id: u32) {
        *self.attempts.entry(object_id).or_default() += 1;
    }
}

/// Whether somebody else is using the client's one appraisal slot: the
/// looter, or a question the client asked itself.
pub(super) fn slot_is_taken(call: &mut UbCall<'_>) -> bool {
    call.services.corpse_identifier_busy() || call.host.appraisal().awaiting_id != 0
}
