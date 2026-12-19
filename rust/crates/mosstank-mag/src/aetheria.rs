//! The Aetheria revealer: Mag-Tools' "Auto Reveal Aetheria"
//! (`Macros/IdleActionManager.cs`). While the character stands idle in
//! peace mode, the Aetheria Mana Stone it carries is used on each Coalesced
//! Aetheria it carries, one at a time, which reveals the sigil.
//!
//! While the macro runs it also asks for the macro's idle turn
//! ([`AetheriaRevealer::wants_turn`]), which stops the route and drops to
//! peace for it.
//!
//! It looks through the pack only after something arrived that could be
//! revealed (or the stone did), and once at the login.

use std::collections::HashMap;

use ac_plugin_abi::combat::CombatMode;
use ac_plugin_abi::items::ItemStatus;
use ac_plugin_abi::world::ObjectChange;

use crate::host::MagHost;

/// The tool that reveals.
pub const MANA_STONE: &str = "Aetheria Mana Stone";
/// What it reveals, of any colour.
pub const COALESCED: &str = "Coalesced Aetheria";
/// The time between two uses, milliseconds (Mag-Tools' timer).
pub const USE_INTERVAL_MS: f64 = 4_000.0;
/// The time between two looks at whether the character is idle,
/// milliseconds.
pub const LOOK_INTERVAL_MS: f64 = 1_000.0;
/// How many uses one Aetheria gets before it is left alone for the session
/// (the server refuses a character who has not done the quest).
pub const MAX_ATTEMPTS: u32 = 3;
/// How long the macro's turn is held without a use, milliseconds: past it
/// the character is not getting idle, and the macro goes on.
pub const LONGEST_HOLD_MS: f64 = 15_000.0;
/// How long the macro's turn is not asked for after that, milliseconds.
pub const HOLD_PAUSE_MS: f64 = 60_000.0;
/// A hold not asked for this long was lost to another rule, and the next
/// one starts afresh, milliseconds.
const HOLD_GAP_MS: f64 = 2_000.0;

/// The macro's turn held: since when, and when it was last asked for.
#[derive(Debug, Clone, Copy)]
struct Hold {
    since_ms: f64,
    asked_ms: f64,
}

/// Reveals the Coalesced Aetheria the character carries.
#[derive(Debug)]
pub struct AetheriaRevealer {
    /// The pack may hold something to reveal.
    pending: bool,
    /// No look before this time.
    next_ms: f64,
    /// The uses each Aetheria has had.
    attempts: HashMap<u32, u32>,
    /// The macro's turn, while it is held.
    hold: Option<Hold>,
    /// The macro's turn is not asked for before this time.
    no_hold_before_ms: f64,
}

impl Default for AetheriaRevealer {
    fn default() -> Self {
        Self {
            pending: true,
            next_ms: 0.0,
            attempts: HashMap::new(),
            hold: None,
            no_hold_before_ms: 0.0,
        }
    }
}

impl AetheriaRevealer {
    /// The pack is looked through again after a change of either item.
    pub fn on_object_changed(&mut self, change: &ObjectChange) {
        if let Some(object) = &change.current
            && (object.name == COALESCED || object.name == MANA_STONE)
        {
            self.pending = true;
        }
    }

    /// The pack may hold something to reveal (no look at the client).
    #[must_use]
    pub fn is_pending(&self) -> bool {
        self.pending
    }

    /// Whether the macro's idle turn is wanted: there is something to
    /// reveal and no container is open. A turn held too long without a use
    /// is given back for a while.
    pub fn wants_turn(&mut self, host: &mut dyn MagHost) -> bool {
        let now = host.now_ms();
        if !self.pending
            || now < self.no_hold_before_ms
            || host.open_container() != 0
            || self.next_pair(host).is_none()
        {
            self.hold = None;
            return false;
        }
        let since_ms = match self.hold {
            Some(hold) if now - hold.asked_ms <= HOLD_GAP_MS => hold.since_ms,
            _ => now,
        };
        if now - since_ms > LONGEST_HOLD_MS {
            self.hold = None;
            self.no_hold_before_ms = now + HOLD_PAUSE_MS;
            return false;
        }
        self.hold = Some(Hold {
            since_ms,
            asked_ms: now,
        });
        true
    }

    /// The stone and the next Aetheria to use it on; with none, the pack is
    /// not looked through again until something arrives.
    fn next_pair(&mut self, host: &mut dyn MagHost) -> Option<(u32, u32)> {
        if !host.owned_inventory_complete() {
            return None;
        }
        let owned = host.owned_items_shared();
        let stone = owned.iter().find(|item| item.name == MANA_STONE);
        let target = owned.iter().find(|item| {
            item.name == COALESCED
                && self.attempts.get(&item.object_id).copied().unwrap_or(0) < MAX_ATTEMPTS
        });
        let pair = stone
            .zip(target)
            .map(|(stone, target)| (stone.object_id, target.object_id));
        self.pending = pair.is_some();
        pair
    }

    /// One frame: uses the stone on the next Coalesced Aetheria when the
    /// character is idle.
    pub fn tick(&mut self, host: &mut dyn MagHost) {
        if !self.pending {
            return;
        }
        let now = host.now_ms();
        if now < self.next_ms {
            return;
        }
        self.next_ms = now + LOOK_INTERVAL_MS;
        if !is_idle(host) {
            return;
        }
        let Some((stone, target)) = self.next_pair(host) else {
            return;
        };
        let result = host.apply_item(stone, target);
        if result.status != ItemStatus::Busy {
            *self.attempts.entry(target).or_default() += 1;
            self.next_ms = now + USE_INTERVAL_MS;
            self.hold = None;
        }
    }

    /// The character left the world.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// In peace, standing still, with no container open and nothing in flight.
fn is_idle(host: &mut dyn MagHost) -> bool {
    if host.combat().mode != CombatMode::Peace || host.open_container() != 0 {
        return false;
    }
    let items = host.item_state();
    items.is_available
        && !items.is_busy
        && !host.equipment_busy()
        && !host.is_casting()
        && !host.navigation().is_moving
}
