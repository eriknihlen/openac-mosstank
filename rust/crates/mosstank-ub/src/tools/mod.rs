//! The UB tools a `/ub` command starts and the plugin's frame drives: the
//! item giver, the counter, stacking and cramming, tinkering, spending
//! experience and dressing by profile, and the name tags.
//!
//! - [`stack_cram`]: `/ub autostack`, `/ub autocram`
//!   (`InventoryMaintenance`, `StackCramCommandRun`).
//! - [`pack`]: `/ub autopack` (Mag-Tools' `InventoryPacker`).
//! - [`give`]: `/ub give`, `/ub ig` (`ProfileGiveController`).
//! - [`clear_bugged`]: `/ub clearbugged` (`ClearBuggedRun`).
//! - [`count`]: `/ub count` (`InventoryCountController`).
//! - [`equip`]: `/ub equip` (`EquipProfileController`).
//! - [`tinker`], [`tinker_page`]: the Tinker page and `/ub autotinker`,
//!   `getjob`, `tinkcalc` (`TinkerJobManager`, `MossTankPanel.Tinker`).
//! - [`xp`]: `/ub xp` (`ExperienceSpendController`).
//! - [`looter`]: the chest and own-corpse looter, `/ub use` on a chest or a
//!   corpse, the key looter and `/ub keyloot` (UtilityBelt's `Looter`).
//! - [`item_info`]: the description of what is selected (UtilityBelt's
//!   `ItemInfo`).
//! - [`professor`]: `/ub professor`, learning spells from a spell
//!   professor (UtilityBelt's `Professors`).
//!
//! [`UbTools`] holds the ones a command reaches; the commands
//! ([`crate::commands::UbCommands`]) own it, and the plugin drives each
//! one's frame in the order the C# panel does (see [`UbTools`]).

mod appraisals;
pub mod clear_bugged;
pub mod count;
pub mod equip;
pub mod give;
pub mod item_info;
pub mod looter;
pub mod nametags;
pub mod pack;
pub mod professor;
pub mod stack_cram;
pub mod tinker;
pub mod tinker_page;
pub mod xp;

use std::cell::RefCell;
use std::rc::Rc;

use crate::commands::UbCall;
use clear_bugged::ClearBuggedRun;
use count::InventoryCountController;
use equip::EquipProfileController;
use give::ProfileGiveController;
use item_info::ItemInfoController;
use looter::ChestLooter;
use nametags::{CatalogNametagSettings, NametagController};
use pack::InventoryPacker;
use professor::ProfessorController;
use stack_cram::StackCramCommandRun;
use tinker_page::TinkerPage;
use xp::ExperienceSpendController;

/// Which of the prologue owners after the command jump own the character
/// this frame ([`UbTools::tick_prologue`]); the panel names the ones that
/// hold the macro's pass ([`PrologueOwners::suspend_macro`]) when it reports
/// why the pass is held.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PrologueOwners {
    /// The item giver (`/ub give`, `/ub ig`).
    pub give: bool,
    /// The counter (`/ub count`).
    pub count: bool,
    /// The vendor run.
    pub vendor: bool,
    /// The equipment profile (`/ub equip`).
    pub equip: bool,
    /// The stack-or-cram pass.
    pub stack_cram: bool,
    /// The inventory packer (`/ub autopack`).
    pub pack: bool,
}

impl PrologueOwners {
    /// Whether the macro's pass waits for them: while the item giver, the
    /// vendor run or the equipment profile works. The counter, the
    /// stack-or-cram pass and the packer hold back only the owners after
    /// them; UtilityBelt takes no lock for them, so the macro goes on.
    #[must_use]
    pub fn suspend_macro(self) -> bool {
        self.give || self.vendor || self.equip
    }
}

/// The tools the `/ub` commands start, each driven by the plugin's frame.
///
/// The plugin's frame (`MossTankPanel.OnTick`) drives the prologue owners
/// in this order, each told it may act only while none before it owns the
/// character: the command jump, the item giver, the counter, the vendor
/// run, the equipment profile, the stack-or-cram pass, then the inventory
/// packer.
#[derive(Debug, Default)]
pub struct UbTools {
    /// `/ub give` and `/ub ig`; shared, because a meta's
    /// `actiontrygiveprofile` starts the same run.
    pub give: Rc<RefCell<ProfileGiveController>>,
    /// `/ub count`; shared, because a meta's `vtcountprofile` reads the
    /// same count.
    pub count: Rc<RefCell<InventoryCountController>>,
    /// `/ub autostack` and `/ub autocram`.
    pub stack_cram: StackCramCommandRun,
    /// `/ub autopack`.
    pub pack: InventoryPacker,
    /// `/ub clearbugged`.
    pub clear_bugged: ClearBuggedRun,
    /// The Tinker page, its run, and `/ub autotinker`, `getjob`, `tinkcalc`.
    pub tinker: TinkerPage,
    /// `/ub xp`.
    pub xp: ExperienceSpendController,
    /// `/ub equip`.
    pub equip: EquipProfileController,
    /// The name tags.
    pub nametags: NametagController,
    /// The chest and own-corpse looter, `/ub use` on a container, and the
    /// key looter.
    pub looter: ChestLooter,
    /// The description of what is selected.
    pub item_info: ItemInfoController,
    /// `/ub professor`.
    pub professor: ProfessorController,
}

impl UbTools {
    /// Nothing under way.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The name tags' frame, over the page's rows (the panel runs it first
    /// in its frame).
    pub fn tick_nametags(&mut self, call: &mut UbCall<'_>, elapsed_seconds: f64) {
        let settings = CatalogNametagSettings(&*call.settings);
        self.nametags.on_tick(call.host, &settings, elapsed_seconds);
    }

    /// The tinker run's frame (`TickTinkering`, before the command jump).
    pub fn tick_tinkering(&mut self, call: &mut UbCall<'_>, elapsed_seconds: f64) {
        self.tinker.tick(call, elapsed_seconds);
        self.tinker.manager_mut().on_tick(call, elapsed_seconds);
    }

    /// The prologue owners after the command jump, in the panel's order:
    /// the item giver, the counter, the vendor run (`vendor`, the plugin's,
    /// told whether it may act), the equipment profile, the stack-or-cram
    /// pass, then the inventory packer; each may act only while none before it owns the
    /// character. `can_act` is false while a buff burst or the command
    /// jump holds it. Which of them own the character this frame.
    pub fn tick_prologue(
        &mut self,
        call: &mut UbCall<'_>,
        elapsed_seconds: f64,
        can_act: bool,
        vendor: &mut dyn FnMut(&mut UbCall<'_>, bool) -> bool,
    ) -> PrologueOwners {
        let give = self.give.borrow_mut().tick(call, elapsed_seconds, can_act);
        let count = self
            .count
            .borrow_mut()
            .tick(call, elapsed_seconds, can_act && !give);
        let vendor = vendor(call, can_act && !give && !count);
        let equip = self
            .equip
            .tick(call, elapsed_seconds, can_act && !give && !count && !vendor);
        let stack_cram = self.stack_cram.tick(
            call,
            elapsed_seconds,
            can_act && !give && !count && !vendor && !equip,
        );
        let pack = self.pack.tick(
            call,
            elapsed_seconds,
            can_act && !give && !count && !vendor && !equip && !stack_cram,
        );
        PrologueOwners {
            give,
            count,
            vendor,
            equip,
            stack_cram,
            pack,
        }
    }

    /// The tools that never own the character, after the prologue: the
    /// experience spender (it refuses to run while the macro is on),
    /// `/ub clearbugged` (it only asks for descriptions) and the looter (the
    /// reference's holds the macro's slots instead, while it loots the own
    /// corpse), then the description of what is selected and the spell
    /// professors (it only speaks to them; UtilityBelt takes no lock).
    pub fn tick_after_prologue(&mut self, call: &mut UbCall<'_>, elapsed_seconds: f64) {
        self.xp.tick(call, elapsed_seconds);
        self.tick_clear_bugged(call, elapsed_seconds);
        self.looter.tick(call, elapsed_seconds);
        self.item_info.tick(call, elapsed_seconds);
        self.professor.tick(call, elapsed_seconds);
    }

    /// The tool running now, named by the command that starts it, or none:
    /// what a route's chat waypoint waits on before it sends its line, and
    /// after it, before the route goes on.
    ///
    /// The tools that hold the route in UtilityBelt count: the ones that
    /// lock its navigation while they run, the item giver (`give`, `ig`),
    /// the equipment profile and the looter (a chest, the own corpse, the
    /// key looter). The counter, the stack-or-cram pass, the packer and the
    /// tinker run take no lock there and do not count; nor do the
    /// experience spender and `/ub clearbugged`.
    #[must_use]
    pub fn busy_tool(&self) -> Option<&'static str> {
        if self.give.borrow().is_running() {
            Some("give")
        } else if self.equip.is_running() {
            Some("equip")
        } else if self.looter.is_key_looting() && self.looter.is_running() {
            Some("keyloot")
        } else if self.looter.is_running() {
            Some("looter")
        } else {
            None
        }
    }

    /// A session ended or began (`ResetSessionScopedControllers`, the UB
    /// tools' part): every run is put down without a word.
    pub fn reset_session(&mut self, call: &mut UbCall<'_>) {
        {
            let mut give = self.give.borrow_mut();
            give.reset();
            give.hold_locks(call);
        }
        self.stack_cram.reset();
        self.pack.reset();
        self.clear_bugged.reset();
        self.count.borrow_mut().reset();
        self.equip.reset(&mut call.locks.borrow_mut());
        self.xp.reset();
        self.looter.reset(call);
        self.item_info.reset();
        self.professor.reset();
        self.tinker.reset();
    }
}

impl UbTools {
    /// `/ub clearbugged`: starts a run, its lines said as the panel's
    /// transcript lines.
    pub fn start_clear_bugged(&mut self, call: &mut UbCall<'_>) {
        let mut lines = Vec::new();
        self.clear_bugged
            .start(&mut *call.host, &mut |line| lines.push(line));
        for line in lines {
            call.write_transcript_line(&line);
        }
    }

    /// One frame of `/ub clearbugged` (not a prologue owner: it only asks for
    /// descriptions, one at a time, and never moves the character).
    pub fn tick_clear_bugged(
        &mut self,
        call: &mut crate::commands::UbCall<'_>,
        elapsed_seconds: f64,
    ) {
        let mut lines = Vec::new();
        self.clear_bugged
            .tick(&mut *call.host, elapsed_seconds, &mut |line| {
                lines.push(line)
            });
        for line in lines {
            call.write_transcript_line(&line);
        }
    }
}

/// An appraisal of the object has arrived.
fn has_appraisal_data(call: &mut UbCall<'_>, object_id: u32) -> bool {
    call.host
        .object(object_id)
        .is_some_and(|known| known.has_appraisal_data)
}
