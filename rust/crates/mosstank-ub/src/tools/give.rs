//! `/ub give` and `/ub ig` (`ProfileGiveController` and its commands in
//! `MossTankCommands`): hands items to another character one at a time,
//! waiting for each to leave the packs before asking for the next. What goes
//! in the queue is decided by a loot profile or by a typed name; everything
//! after that is the same for both: the same queue, the same wait on the
//! client's answer, the same retry ladder and the same ceilings.

use std::collections::{HashSet, VecDeque};

use ac_plugin_abi::ChatLine;
use ac_plugin_abi::items::{InventoryCommandKind, InventoryItem};
use ac_plugin_abi::world::{ItemProperties, ObjectClass, WorldObject};
use mosstank_automation::locks::ActionLockKind;
use mosstank_dotnet::text::{casing, ordinal};
use mosstank_formats::utl::{LootAction, LootRule};
use mosstank_settings::model::InventorySettings;
use openac_plugin_compat::number::{self, NumberStyles};
use openac_plugin_compat::regex::{DotNetRegex, RegexOptions};

use crate::chat::{self, tools};
use crate::commands::{
    GiveNameMatch, LoadedRules, UbCall, split_at_first, split_head, strip_extension,
};
use crate::search;

/// How long a run may go without moving on to its next item before it
/// bails: the whole run's clock, restarted when a new item is first asked
/// for.
pub const BAIL_SECONDS: f64 = 10.0;

/// How long the navigation and item-use locks are armed for, as the
/// reference arms them (30 000 ms).
const LOCK_SECONDS: f64 = 30.0;

/// The line printed when a give is missing its target.
const GIVE_USAGE: &str = "/ub give[p|P|r] [itemCount] <itemName> to <target>";
/// The line printed when a profile give is missing its target.
const PROFILE_GIVE_USAGE: &str = "/ub ig[p] <lootProfile> to <target>";

/// Who a hand-over may go to.
const TARGET_CLASSES: [ObjectClass; 2] = [ObjectClass::Player, ObjectClass::Npc];

/// The integer property that marks an item attuned (Attuned).
const ATTUNED: u32 = 114;

/// The server's answer to a give of an item that can't be given to another
/// player: one that is attuned or holds an attuned item, or a pet device
/// whose pet is out. The client says "<name> can't be given".
pub const CANNOT_BE_GIVEN: u32 = 0x0426;

/// The status-line notice the server sends just before refusing a pet
/// device whose pet is out: that item can go once the pet is put away.
const PET_IS_OUT: &str = "You must unsummon your pet before you can transfer this item!";

/// The server's answer to a give a non-player character turned down with a
/// refusal of its own: it looks the item over and hands it back.
pub const REFUSED_BY_EMOTE: u32 = 0x04CD;

/// The kind of a system line in chat.
const SYSTEM_LINE: u32 = 4;

/// What follows a non-player character's name in the system line the
/// server sends when it has no use for an item. The give's answer that
/// goes with it carries no error code.
const DOES_NOT_WANT: &str = " doesn't know what to do with that.";

/// What follows a non-player character's name in the system line the
/// server sends when it is too busy for a gift; that give's answer carries
/// no error code either.
const TOO_BUSY: &str = " is too busy to accept gifts right now.";

/// How long a give answered without an error, its item still in the packs
/// as it was, waits for the line that says why. The server sends the line
/// with the answer, but the client may hand it over a frame before or
/// after the answer shows.
const EXCUSE_WAIT_SECONDS: f64 = 1.0;

/// The pause before a character too busy for a gift is asked again.
const BUSY_PAUSE_SECONDS: f64 = 1.0;

/// Why the target last turned an item down without an error code, as the
/// server's system line said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Excuse {
    /// No line yet.
    #[default]
    None,
    /// It has no use for the item.
    DoesNotWant,
    /// It is busy with something else.
    Busy,
}

/// The words that call a run off.
const STOP_WORDS: [&str; 4] = ["stop", "cancel", "quit", "abort"];

/// The row that turns the end line into a think.
const THINK_SETTING: &str = "ItemGiver.Think";

/// The UB page's profile picker while no profile is picked: the set item
/// is given.
pub const PAGE_BY_ITEM: &str = "(Set item)";

/// The longest delay the UB page takes, in milliseconds: the same minute
/// the `ItemGiver.Delay` setting stops at.
const MAXIMUM_PAGE_DELAY_MS: i32 = 60_000;

/// One item queued to be given: the whole item (amount 0) or so many out
/// of its stack (`PendingGive`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingGive {
    /// The item.
    pub object_id: u32,
    /// How many, or 0 for the whole item.
    pub amount: u32,
}

/// The item giver.
#[derive(Debug, Clone)]
pub struct ProfileGiveController {
    pending: VecDeque<PendingGive>,
    target_object_id: u32,
    waiting_object_id: u32,
    completion_revision: i64,
    since_give: f64,
    attempts: i32,
    /// How many items went: a whole item counts one, a stack the target
    /// took part of counts what it took.
    given: i32,
    /// How many asks gave something, for the finished line's count of the
    /// asks that gave nothing.
    hand_overs: i32,
    failed: i32,
    subject: String,
    target_name: String,
    typed_target: String,
    give_calls: i32,
    since_progress: f64,
    current_object_id: u32,
    run_seconds: f64,
    is_running: bool,
    status: String,
    refusal: String,
    finished_line: String,
    end_error: String,
    /// The navigation and item-use locks are armed for the run.
    holds_locks: bool,
    /// The items the server refused as ones that can't be given away, kept
    /// for the session so a later give to a player passes over them without
    /// asking.
    refused: HashSet<u32>,
    /// The pet-is-out notice came while the last ask waited for its answer.
    heard_pet_is_out: bool,
    /// The size of the stack asked for, when it was asked for.
    waiting_stack: i32,
    /// The line the server sent about the last ask, if any.
    excuse: Excuse,
    /// An item whose give was answered without an error but is still in
    /// the packs as it was, and how long the run has waited for the line
    /// that says why.
    unexplained: Option<(u32, f64)>,
    /// What is left of the pause before a busy target is asked again.
    busy_pause: f64,
    /// The items the target did not take this run.
    not_taken: i32,
    /// This run's pause between asks in seconds, when the UB page set one;
    /// otherwise the `ItemGiver.Delay` setting's.
    run_delay: Option<f64>,
    page_item: String,
    /// The profile picked on the page, or empty to give the set item.
    page_profile: String,
    page_receiver_id: u32,
    page_receiver_name: String,
    page_delay: String,
    page_count: String,
}

impl Default for ProfileGiveController {
    fn default() -> Self {
        Self::new()
    }
}

impl ProfileGiveController {
    /// Idle.
    #[must_use]
    pub fn new() -> Self {
        Self {
            pending: VecDeque::new(),
            target_object_id: 0,
            waiting_object_id: 0,
            completion_revision: 0,
            since_give: f64::MAX,
            attempts: 0,
            given: 0,
            hand_overs: 0,
            failed: 0,
            subject: String::new(),
            target_name: String::new(),
            typed_target: String::new(),
            give_calls: 0,
            since_progress: 0.0,
            current_object_id: 0,
            run_seconds: 0.0,
            is_running: false,
            status: "Item giver idle.".to_owned(),
            refusal: String::new(),
            finished_line: String::new(),
            end_error: String::new(),
            holds_locks: false,
            refused: HashSet::new(),
            heard_pet_is_out: false,
            waiting_stack: 0,
            excuse: Excuse::None,
            unexplained: None,
            busy_pause: 0.0,
            not_taken: 0,
            run_delay: None,
            page_item: String::new(),
            page_profile: String::new(),
            page_receiver_id: 0,
            page_receiver_name: String::new(),
            page_delay: String::new(),
            page_count: String::new(),
        }
    }

    /// Whether a run is under way.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.is_running
    }

    /// What it last did, in words.
    #[must_use]
    pub fn status(&self) -> &str {
        &self.status
    }

    /// Why the last start was refused, in the reference's words where it
    /// has them ("player Bob not found").
    #[must_use]
    pub fn refusal(&self) -> &str {
        &self.refusal
    }

    /// The line the last run ended on: "ItemGiver finished: <what> to
    /// <who>. took <time> to give <n> item(s). <asks that gave nothing>".
    #[must_use]
    pub fn finished_line(&self) -> &str {
        &self.finished_line
    }

    /// The error the last run ended on ("ItemGiver bail, Timeout expired"),
    /// or empty.
    #[must_use]
    pub fn end_error(&self) -> &str {
        &self.end_error
    }

    // ---- the commands ---------------------------------------------------

    /// `/ub give[p|P|r] [count] <item> to <target>`, and `/ub give stop` (or
    /// cancel, quit, abort). The line is split at the first " to ", because
    /// the item name is the short half (`HandleGiveCommand`).
    pub fn give_command(
        &mut self,
        call: &mut UbCall<'_>,
        arguments: &str,
        matching: GiveNameMatch,
        partial_target: bool,
    ) {
        let text = arguments.trim();
        if is_stop_word(text) {
            self.stop_command(call);
            return;
        }
        let Some((item, target)) = split_at_first(text, " to ") else {
            call.write_ub_bad_syntax("give");
            return;
        };
        let mut item = item.trim().to_owned();
        let target = target.trim().to_owned();

        // A leading whole number is a count, but only when something is left
        // to be the item name: "/ub give 10 to Bob" gives an item called 10.
        let mut count = 0;
        let (head, rest) = split_head(&item);
        if !rest.is_empty()
            && let Some(parsed) = number::parse_i32(&head, NumberStyles::INTEGER)
            && parsed > 0
        {
            count = parsed;
            item = rest;
        }

        self.start_command(call, "give", |controller, call| {
            controller.try_start_by_name(call, &item, matching, count, &target, partial_target)
        });
    }

    /// `/ub ig[p] <lootProfile> to <target>`, and `/ub ig stop`
    /// (`HandleItemGiverCommand`).
    pub fn item_giver_command(
        &mut self,
        call: &mut UbCall<'_>,
        arguments: &str,
        partial_target: bool,
    ) {
        let text = arguments.trim();
        if is_stop_word(text) {
            self.stop_command(call);
            return;
        }
        // Split at the first " to " for the same reason the name give does.
        let Some((profile, target)) = split_at_first(text, " to ") else {
            call.write_ub_bad_syntax("ig");
            return;
        };
        let profile = strip_extension(profile.trim(), &[".utl", ".json"]);
        let target = target.trim().to_owned();
        self.start_command(call, "ig", |controller, call| {
            controller.try_start(call, &profile, &target, partial_target)
        });
    }

    /// Starts a hand-over, or says why not as the reference's inventory tool
    /// does: a second run while one is going, then whatever the start
    /// refused. A run that starts says nothing until it ends (`StartGive`).
    fn start_command(
        &mut self,
        call: &mut UbCall<'_>,
        stop_verb: &str,
        start: impl FnOnce(&mut Self, &mut UbCall<'_>) -> bool,
    ) {
        if self.is_running {
            call.post_ub(&chat::tool_error(
                tools::INVENTORY_MANAGER,
                &format!(
                    "Already running.  Please wait until it completes or use /ub {stop_verb} stop to quit previous session"
                ),
            ));
            return;
        }
        if start(self, call) {
            return;
        }
        let refusal = self.refusal.clone();
        call.post_ub(&chat::tool_error(tools::INVENTORY_MANAGER, &refusal));
    }

    /// A stop: the run's end line when one was going, the reference's error
    /// when none was (`StopGive`).
    fn stop_command(&mut self, call: &mut UbCall<'_>) {
        if self.stop_requested() {
            self.hold_locks(call);
            self.report_end(call);
        } else {
            call.write_ub_error("ItemGiver is not running.");
        }
    }

    /// Says how a hand-over ended, as a think when ItemGiver.Think is on and
    /// as a plain line otherwise; a run that bailed says so first, as the
    /// tool's error (`ReportGiveEnd`).
    fn report_end(&self, call: &mut UbCall<'_>) {
        if !self.end_error.is_empty() {
            call.post_ub(&chat::tool_error(tools::INVENTORY_MANAGER, &self.end_error));
        }
        if call.flag(THINK_SETTING) {
            call.think(&self.finished_line);
        } else {
            call.write_ub(&self.finished_line);
        }
    }

    // ---- the UB page's item giver ---------------------------------------

    /// The name of the items the page gives.
    #[must_use]
    pub fn page_item(&self) -> &str {
        &self.page_item
    }

    /// The page's profile picker: the profile picked, or
    /// [`PAGE_BY_ITEM`].
    #[must_use]
    pub fn page_profile(&self) -> &str {
        if self.page_profile.is_empty() {
            PAGE_BY_ITEM
        } else {
            &self.page_profile
        }
    }

    /// Picks the profile that says what the page gives, or
    /// [`PAGE_BY_ITEM`] for the set item.
    pub fn set_page_profile(&mut self, name: &str) {
        if name == PAGE_BY_ITEM {
            self.page_profile.clear();
        } else {
            name.clone_into(&mut self.page_profile);
        }
    }

    /// Who the page gives to, by name.
    #[must_use]
    pub fn page_receiver(&self) -> &str {
        &self.page_receiver_name
    }

    /// The page's delay as typed, in milliseconds; blank for the
    /// `ItemGiver.Delay` setting.
    #[must_use]
    pub fn page_delay(&self) -> &str {
        &self.page_delay
    }

    /// The page's quantity as typed; blank for all of the set item.
    #[must_use]
    pub fn page_count(&self) -> &str {
        &self.page_count
    }

    /// The quantity field, as typed; it is read when a run starts.
    pub fn set_page_count(&mut self, text: &str) {
        text.clone_into(&mut self.page_count);
    }

    /// The page's Start button's caption: Stop while any hand-over runs,
    /// one a command started included.
    #[must_use]
    pub fn page_button_text(&self) -> &'static str {
        if self.is_running { "Stop" } else { "Start" }
    }

    /// "Set item": the name of the selected item, which must be carried.
    /// It takes the place of a picked profile.
    pub fn set_page_item(&mut self, call: &mut UbCall<'_>) {
        let Some(selected) = call.host.selection().selected else {
            page_error(call, "nothing selected");
            return;
        };
        let name = call
            .host
            .owned_items_shared()
            .iter()
            .find(|item| item.object_id == selected)
            .map(name_with_material);
        match name {
            Some(name) => {
                self.page_item = name;
                self.page_profile.clear();
            }
            None => page_error(call, "target is not an item you carry"),
        }
    }

    /// "Set receiver": the selected player or non-player character.
    pub fn set_page_receiver(&mut self, call: &mut UbCall<'_>) {
        let selected = call.host.selection().selected;
        let Some(selected) = selected.and_then(|id| call.host.object(id)) else {
            page_error(call, "nothing selected");
            return;
        };
        if !TARGET_CLASSES.contains(&selected.object_class) {
            page_error(call, "target is not a player or an NPC");
            return;
        }
        if Some(selected.object_id) == call.host.character().map(|character| character.id) {
            page_error(call, "You can't give to yourself");
            return;
        }
        self.page_receiver_id = selected.object_id;
        self.page_receiver_name = selected.name;
    }

    /// The delay field, as typed; it is read when a run starts.
    pub fn set_page_delay(&mut self, text: &str) {
        text.clone_into(&mut self.page_delay);
    }

    /// The page's Start/Stop button: gives what the picked profile keeps
    /// (whole items; the quantity is not read), or the quantity of the set
    /// item (all of them when blank), to the set receiver; or stops the
    /// hand-over under way.
    pub fn press_page_button(&mut self, call: &mut UbCall<'_>) {
        if self.is_running {
            self.stop_command(call);
            return;
        }
        if self.page_profile.is_empty() && self.page_item.is_empty() {
            page_error(call, "no item set");
            return;
        }
        if self.page_receiver_id == 0 {
            page_error(call, "no receiver set");
            return;
        }
        let typed = self.page_count.trim();
        let count = if typed.is_empty() || !self.page_profile.is_empty() {
            0
        } else {
            match number::parse_i32(typed, NumberStyles::INTEGER) {
                Some(count) if count > 0 => count,
                _ => {
                    page_error(call, "the quantity must be a whole number above 0");
                    return;
                }
            }
        };
        let typed = self.page_delay.trim();
        let delay = if typed.is_empty() {
            None
        } else {
            match number::parse_i32(typed, NumberStyles::INTEGER) {
                Some(delay) if (0..=MAXIMUM_PAGE_DELAY_MS).contains(&delay) => {
                    Some(f64::from(delay) / 1000.0)
                }
                _ => {
                    page_error(
                        call,
                        &format!(
                            "the delay must be a whole number of milliseconds, 0 to {MAXIMUM_PAGE_DELAY_MS}"
                        ),
                    );
                    return;
                }
            }
        };
        let item = self.page_item.clone();
        let profile = self.page_profile.clone();
        let receiver_id = self.page_receiver_id;
        let receiver = self.page_receiver_name.clone();
        let (verb, usage) = if profile.is_empty() {
            ("give", GIVE_USAGE)
        } else {
            ("ig", PROFILE_GIVE_USAGE)
        };
        // The very one that was selected, not the nearest of that name; and
        // still the same one: on another server the id is somebody else's.
        let resolve = |controller: &mut Self, call: &mut UbCall<'_>| {
            let target = call.host.object(receiver_id).filter(|target| {
                TARGET_CLASSES.contains(&target.object_class) && target.name == receiver
            });
            controller.check_target(call, target, &receiver, usage)
        };
        self.start_command(call, verb, |controller, call| {
            let started = if profile.is_empty() {
                controller.start_by_name(
                    call,
                    &item,
                    GiveNameMatch::Exact,
                    count,
                    &receiver,
                    resolve,
                )
            } else {
                controller.start_by_profile(call, &profile, &receiver, resolve)
            };
            if started {
                controller.run_delay = delay;
            }
            started
        });
    }

    // ---- starting -------------------------------------------------------

    /// Queues every item a loot profile says to keep: the shared item giver
    /// folder first, then a loot profile of that name. Whole items go.
    /// `partial_target` lets part of the target's name do.
    pub fn try_start(
        &mut self,
        call: &mut UbCall<'_>,
        profile_name: &str,
        target_name: &str,
        partial_target: bool,
    ) -> bool {
        self.start_by_profile(call, profile_name, target_name, |controller, call| {
            controller.try_resolve_target(call, target_name, partial_target, PROFILE_GIVE_USAGE)
        })
    }

    /// [`Self::try_start`] with the target found by `resolve`, which sets
    /// the refusal when it finds none.
    fn start_by_profile(
        &mut self,
        call: &mut UbCall<'_>,
        profile_name: &str,
        target_name: &str,
        resolve: impl FnOnce(&mut Self, &mut UbCall<'_>) -> Option<WorldObject>,
    ) -> bool {
        if !self.can_start(call) {
            return false;
        }
        let requested = profile_name.trim().to_owned();
        let Some(target) = resolve(self, call) else {
            return false;
        };

        let rules = call
            .services
            .item_giver_rules(call.host, &requested)
            .or_else(|| call.services.loot_profile_rules(call.host, &requested));
        let Some(LoadedRules { key, rules }) = rules else {
            self.status = format!("Item giver profile not found: {requested}.");
            self.refusal = format!("ItemGiver Profile does not exist: {requested}");
            return false;
        };
        call.say_profile_loaded(tools::INVENTORY_MANAGER, &key);

        let takes_attuned = takes_attuned(&target);
        let owned = call.host.owned_items_shared();
        self.pending.clear();
        for item in givable(&owned) {
            if !takes_attuned && self.refused.contains(&item.object_id) {
                continue;
            }
            let properties = call.host.properties(item.object_id).unwrap_or_default();
            if !takes_attuned && is_attuned(&properties) {
                continue;
            }
            if matches_give_profile(call, item, &properties, &rules) {
                self.pending.push_back(PendingGive {
                    object_id: item.object_id,
                    amount: 0,
                });
            }
        }

        // The reference names a profile hand-over by the file it loaded, so
        // the end line keeps the extension.
        let file = if ordinal::ends_with_ignore_case(&requested, ".utl") {
            requested
        } else {
            requested + ".utl"
        };
        self.begin(&target, &file, target_name);
        self.hold_locks(call);
        true
    }

    /// Queues every item whose name answers to `pattern` (the whole name,
    /// part of it, or a regular expression), `count` units in all counting a
    /// stack as its size (0 for everything); the last item is split when the
    /// count runs out part way through its stack.
    pub fn try_start_by_name(
        &mut self,
        call: &mut UbCall<'_>,
        pattern: &str,
        matching: GiveNameMatch,
        count: i32,
        target_name: &str,
        partial_target: bool,
    ) -> bool {
        self.start_by_name(
            call,
            pattern,
            matching,
            count,
            target_name,
            |controller, call| {
                controller.try_resolve_target(call, target_name, partial_target, GIVE_USAGE)
            },
        )
    }

    /// [`Self::try_start_by_name`] with the target found by `resolve`, which
    /// sets the refusal when it finds none.
    fn start_by_name(
        &mut self,
        call: &mut UbCall<'_>,
        pattern: &str,
        matching: GiveNameMatch,
        count: i32,
        target_name: &str,
        resolve: impl FnOnce(&mut Self, &mut UbCall<'_>) -> Option<WorldObject>,
    ) -> bool {
        if !self.can_start(call) {
            return false;
        }
        let text = pattern.trim();
        if text.is_empty() {
            "Item giver was given no item name.".clone_into(&mut self.status);
            self.refusal.clone_from(&self.status);
            return false;
        }

        let matcher = if matching == GiveNameMatch::Pattern {
            match DotNetRegex::new(
                text,
                RegexOptions::IGNORE_CASE | RegexOptions::CULTURE_INVARIANT,
            ) {
                Ok(regex) => Some(regex),
                Err(failure) => {
                    self.status = format!("Item giver pattern refused: {failure}");
                    self.refusal.clone_from(&self.status);
                    return false;
                }
            }
        } else {
            None
        };

        // The range is checked here, not per give: a target that walks off
        // mid-run is caught by the frame losing sight of it.
        let Some(target) = resolve(self, call) else {
            return false;
        };

        let takes_attuned = takes_attuned(&target);
        let mut remaining = if count > 0 { count } else { i32::MAX };
        let owned = call.host.owned_items_shared();
        let mut queued = VecDeque::new();
        for item in givable(&owned) {
            if remaining <= 0 {
                break;
            }
            let name = name_with_material(item);
            let matched = match (matching, &matcher) {
                (GiveNameMatch::Pattern, Some(regex)) => match regex.is_match(&name) {
                    Ok(matched) => matched,
                    Err(failure) => {
                        self.status = format!("Item giver pattern refused: {failure}");
                        self.refusal.clone_from(&self.status);
                        return false;
                    }
                },
                (GiveNameMatch::Pattern, None) => false,
                (GiveNameMatch::Partial, _) => ordinal::contains_ignore_case(&name, text),
                (GiveNameMatch::Exact, _) => ordinal::equals_ignore_case(&name, text),
            };
            if !matched {
                continue;
            }
            // An item the target can't take is passed over before it counts
            // against the count, so the count goes to items that can go: one
            // the client knows is attuned, or one the server already refused
            // this session.
            if !takes_attuned
                && (self.refused.contains(&item.object_id)
                    || call
                        .host
                        .properties(item.object_id)
                        .is_some_and(|properties| is_attuned(&properties)))
            {
                continue;
            }
            let stack = item.stack_size.max(1);
            if stack <= remaining {
                // The whole item goes, so the give says nothing about amount.
                queued.push_back(PendingGive {
                    object_id: item.object_id,
                    amount: 0,
                });
                remaining -= stack;
                continue;
            }
            queued.push_back(PendingGive {
                object_id: item.object_id,
                amount: remaining.cast_unsigned(),
            });
            remaining = 0;
        }
        self.pending = queued;

        // The reference matches a name in lower case and names the run by
        // it; a pattern is kept as it was written.
        let subject = if matching == GiveNameMatch::Pattern {
            text.to_owned()
        } else {
            casing::to_lower_invariant(text)
        };
        self.begin(&target, &subject, target_name);
        self.hold_locks(call);
        true
    }

    /// Clears the last refusal, then says whether a start may go ahead: not
    /// while a run is going, and not outside the world.
    fn can_start(&mut self, call: &mut UbCall<'_>) -> bool {
        self.refusal.clear();
        if self.is_running {
            "Already running.".clone_into(&mut self.refusal);
            return false;
        }
        if call.host.character().is_none() {
            "Item giver refused: not in the world.".clone_into(&mut self.status);
            self.refusal.clone_from(&self.status);
            return false;
        }
        true
    }

    /// Stops a run on the player's say-so; false when nothing was running.
    pub fn stop_requested(&mut self) -> bool {
        if !self.is_running {
            "Item giver is not running.".clone_into(&mut self.status);
            return false;
        }
        let status = format!(
            "Item giver stopped: {} item(s) given to {}.",
            self.given, self.target_name
        );
        self.stop(&status);
        true
    }

    // ---- the run --------------------------------------------------------

    /// One frame; true while it owns the character. A run that ends here
    /// says how it ended (the panel's `ReportGiveEnd` after its tick).
    pub fn tick(&mut self, call: &mut UbCall<'_>, elapsed_seconds: f64, can_act: bool) -> bool {
        let was_running = self.is_running;
        let owns = self.step(call, elapsed_seconds, can_act);
        self.hold_locks(call);
        if was_running && !self.is_running {
            self.report_end(call);
        }
        owns
    }

    /// The reference's hold on the macro while a hand-over runs: the
    /// navigation and item-use locks, 30 s at the start, kept up while it
    /// runs (the reference tops them up when under a second is left; arming
    /// them each frame holds them the same), and let go when it ends however
    /// it ends. The route stops for the navigation lock, so a give from a
    /// meta or typed by hand holds the route as one from a route does.
    pub fn hold_locks(&mut self, call: &mut UbCall<'_>) {
        let mut locks = call.locks.borrow_mut();
        if self.is_running {
            locks.arm(ActionLockKind::Navigation, LOCK_SECONDS);
            locks.arm(ActionLockKind::ItemUse, LOCK_SECONDS);
            self.holds_locks = true;
        } else if self.holds_locks {
            locks.release(ActionLockKind::Navigation);
            locks.release(ActionLockKind::ItemUse);
            self.holds_locks = false;
        }
    }

    fn step(&mut self, call: &mut UbCall<'_>, elapsed_seconds: f64, can_act: bool) -> bool {
        if !self.is_running {
            return false;
        }
        let step = elapsed_seconds.max(0.0);
        self.since_progress += step;
        let (owns, check_bail) = self.tick_run(call, step, can_act);
        // The clock is looked at only on a step that waited: not inside the
        // pause between asks, and not on a step that asked.
        if !self.is_running || !check_bail || self.since_progress <= BAIL_SECONDS {
            return owns;
        }
        "ItemGiver bail, Timeout expired".clone_into(&mut self.end_error);
        self.stop(&format!(
            "Item giver bailed: no progress for {BAIL_SECONDS:.0} seconds."
        ));
        false
    }

    /// One step, in the reference's order: the pause since the last ask, the
    /// wait on that ask's answer, everything that left the packs counted as
    /// given, then the next ask. Whether it owns the character, and whether
    /// it waited (when the run's clock is looked at).
    fn tick_run(&mut self, call: &mut UbCall<'_>, step: f64, can_act: bool) -> (bool, bool) {
        self.run_seconds += step;
        let target = call.host.object(self.target_object_id);
        let present = call.host.character().is_some()
            && target.is_some_and(|target| TARGET_CLASSES.contains(&target.object_class));
        if !present {
            self.stop("Item giver stopped: target vanished.");
            return (false, false);
        }

        if self.since_give < 1e9 {
            self.since_give += step;
        }
        if let Some((_, waited)) = self.unexplained.as_mut() {
            *waited += step;
        }
        // The pause before a busy target is asked again, counted from its
        // answer.
        if self.busy_pause > 0.0 {
            self.busy_pause = (self.busy_pause - step).max(0.0);
            if self.busy_pause > 0.0 {
                return (true, false);
            }
        }
        // A pause between asks, counted from the last ask; zero is none.
        let settings = call.services.inventory_settings();
        let delay = self.run_delay.unwrap_or(settings.give_delay_seconds);
        if self.since_give < delay.max(0.0) {
            return (true, false);
        }

        if self.waiting_object_id != 0 {
            let completion = call.host.item_state().last_inventory_completion;
            let current = call
                .host
                .owned_items_shared()
                .iter()
                .find(|item| item.object_id == self.waiting_object_id)
                .map(|item| item.stack_size);
            let still_owned = current.is_some();
            let answered = completion.revision > self.completion_revision
                && completion.kind == InventoryCommandKind::Give
                && completion.source_id == self.waiting_object_id;
            if still_owned && !answered {
                return (true, true);
            }
            let asked = self.waiting_object_id;
            self.waiting_object_id = 0;
            // The client takes a given item out of the packs, or shrinks its
            // stack, no later than it reads the answer, so an answer without
            // an error whose item is still there, no smaller, most likely
            // took nothing. The wait for the line below still looks at the
            // packs on every pass, in case the item goes a frame later.
            if !still_owned || (completion.weenie_error == 0 && self.took_part(current)) {
                self.count_taken(asked, current);
            } else if completion.weenie_error == 0 {
                // The line that says why comes with the answer, a frame
                // either side of it.
                self.unexplained = Some((asked, 0.0));
            } else if completion.weenie_error == REFUSED_BY_EMOTE {
                // The target turned the item down with an answer of its own:
                // it will do so however often it is asked.
                self.not_taken(call, asked);
            } else if answered && completion.weenie_error == CANNOT_BE_GIVEN {
                // The server won't let this item go, however often it is
                // asked: it leaves the queue without counting as given or
                // as a failure, and the next item is asked for at once on a
                // fresh count of asks. Later gives to players this session
                // pass over it, unless it is a pet device refused only while
                // its pet is out.
                if !self.heard_pet_is_out {
                    self.refused.insert(asked);
                }
                self.pending.retain(|give| give.object_id != asked);
            }
            self.heard_pet_is_out = false;
            // Any other error leaves the item in the packs and at the head
            // of the queue, to be asked for again.
        }

        if let Some((asked, _)) = self.unexplained {
            // An item that went after all, while the run waited, was given.
            // One that goes only after the wait has ended stays counted as
            // not taken: the server never sends a give's item away that
            // long after its answer.
            let current = call
                .host
                .owned_items_shared()
                .iter()
                .find(|item| item.object_id == asked)
                .map(|item| item.stack_size);
            if current.is_none() || self.took_part(current) {
                self.unexplained = None;
                self.count_taken(asked, current);
            }
        }
        if let Some((asked, waited)) = self.unexplained {
            match self.excuse {
                // A busy target is asked again after a pause, on the same
                // count of asks as any other retry.
                Excuse::Busy => {
                    self.unexplained = None;
                    self.busy_pause = BUSY_PAUSE_SECONDS;
                    self.status = format!("{} is busy; asking again\u{2026}", self.target_name);
                    return (true, false);
                }
                Excuse::None if waited < EXCUSE_WAIT_SECONDS => return (true, false),
                // One with no use for the item, or one that said nothing,
                // did not take it: asking again would only be turned down
                // again.
                Excuse::DoesNotWant | Excuse::None => {
                    self.unexplained = None;
                    self.not_taken(call, asked);
                }
            }
        }

        self.count_items_that_left(call);
        if self.pending.is_empty() {
            let status = if self.not_taken > 0 {
                format!(
                    "Item giver finished: {} item(s) given to {}; {} not taken.",
                    self.given, self.target_name, self.not_taken
                )
            } else {
                format!(
                    "Item giver finished: {} item(s) given to {}.",
                    self.given, self.target_name
                )
            };
            self.stop(&status);
            return (false, false);
        }
        if !can_act || call.host.item_state().is_busy {
            return (true, true);
        }

        let next = self.pending[0];
        self.ask(call, next, &settings);
        (self.is_running, false)
    }

    /// Counts every queued item no longer in the packs as given and drops
    /// it, however it left.
    fn count_items_that_left(&mut self, call: &mut UbCall<'_>) {
        if self.pending.is_empty() {
            return;
        }
        let owned: HashSet<u32> = call
            .host
            .owned_items_shared()
            .iter()
            .map(|item| item.object_id)
            .collect();
        let before = self.pending.len();
        self.pending.retain(|give| owned.contains(&give.object_id));
        let left = i32::try_from(before - self.pending.len()).unwrap_or(i32::MAX);
        self.given = self.given.saturating_add(left);
        self.hand_overs = self.hand_overs.saturating_add(left);
    }

    /// Asks for one item: the first ask of a new item restarts the run's
    /// clock and its count of asks; every ask counts, whether or not it went
    /// out; the ask that takes an item past the busy count writes it off at
    /// once, without waiting for its answer.
    fn ask(&mut self, call: &mut UbCall<'_>, next: PendingGive, settings: &InventorySettings) {
        if next.object_id != self.current_object_id {
            self.attempts = 0;
            self.since_progress = 0.0;
        }
        self.current_object_id = next.object_id;
        self.attempts += 1;
        self.give_calls += 1;

        let baseline = call.host.item_state().last_inventory_completion.revision;
        self.waiting_stack = call
            .host
            .owned_items_shared()
            .iter()
            .find(|item| item.object_id == next.object_id)
            .map_or(0, |item| item.stack_size);
        self.heard_pet_is_out = false;
        self.excuse = Excuse::None;
        let result = call
            .host
            .give_item(next.object_id, self.target_object_id, next.amount);
        self.since_give = 0.0;
        if self.attempts > settings.give_busy_retry_limit.max(1) {
            self.write_off(settings);
            return;
        }
        if result.accepted() {
            self.waiting_object_id = next.object_id;
            self.completion_revision = baseline;
            self.status = format!(
                "Giving item {} to {}\u{2026}",
                self.given + 1,
                self.target_name
            );
        }
    }

    /// Writes off the item at the head of the queue, and stops the run once
    /// more have been written off than the failure count allows.
    fn write_off(&mut self, settings: &InventorySettings) {
        self.pending.pop_front();
        self.failed += 1;
        if self.failed > settings.give_failure_limit.max(0) {
            let status = format!(
                "Item giver gave up after {} failure(s); {} item(s) went to {}.",
                self.failed, self.given, self.target_name
            );
            self.stop(&status);
        }
    }

    /// Counts what a give of `asked` took, its stack's size now being
    /// `current` (none once it left the packs). An item that left counts
    /// one and leaves the queue. A stack the target took only part of
    /// counts what it took and stays in the queue to be asked for again: a
    /// target that accepts an item by an emote takes one from a stack
    /// however many were asked for. A whole item is asked for again until
    /// it has gone; a counted one until its count is used up. The asks
    /// count afresh, since this one gave something.
    fn count_taken(&mut self, asked: u32, current: Option<i32>) {
        self.hand_overs = self.hand_overs.saturating_add(1);
        let Some(size) = current else {
            self.pending.retain(|give| give.object_id != asked);
            self.given = self.given.saturating_add(1);
            return;
        };
        let taken = self.waiting_stack.saturating_sub(size).max(0);
        self.given = self.given.saturating_add(taken);
        if let Some(index) = self.pending.iter().position(|give| give.object_id == asked) {
            let give = &mut self.pending[index];
            if give.amount > 0 {
                give.amount = give.amount.saturating_sub(taken.cast_unsigned());
                if give.amount == 0 {
                    self.pending.remove(index);
                }
            }
        }
        self.attempts = 0;
        self.since_progress = 0.0;
    }

    /// Whether the stack asked for (its size now, if still in the packs) is
    /// smaller than when it was asked for: the target took part of it. A
    /// stack that grew meanwhile gave nothing.
    fn took_part(&self, current: Option<i32>) -> bool {
        current.is_some_and(|size| size < self.waiting_stack)
    }

    /// Drops an item the target did not take from this run: not given, and
    /// not a failure, so a target that wants none of the items ends the run
    /// only when the queue runs dry.
    fn not_taken(&mut self, call: &mut UbCall<'_>, asked: u32) {
        self.pending.retain(|give| give.object_id != asked);
        self.not_taken += 1;
        let item = call
            .host
            .owned_items_shared()
            .iter()
            .find(|item| item.object_id == asked)
            .map_or_else(|| format!("item 0x{asked:08X}"), name_with_material);
        self.status = format!("{} did not take {item}.", self.target_name);
        call.write_ub_tool_debug(tools::INVENTORY_MANAGER, &self.status);
    }

    /// A chat line the client heard. The server names a target that has no
    /// use for an item, or is too busy for a gift, in a system line that
    /// comes with its answer to the give; it is kept only while an ask
    /// waits for its answer or for that line.
    pub fn observe_chat_line(&mut self, line: &ChatLine) {
        if line.kind != SYSTEM_LINE
            || (self.waiting_object_id == 0 && self.unexplained.is_none())
            || self.target_name.is_empty()
        {
            return;
        }
        let Some(rest) = line.text.trim().strip_prefix(self.target_name.as_str()) else {
            return;
        };
        if rest == DOES_NOT_WANT {
            self.excuse = Excuse::DoesNotWant;
        } else if rest == TOO_BUSY {
            self.excuse = Excuse::Busy;
        }
    }

    /// A status-line notice the client heard. The server sends the
    /// pet-is-out notice just before its refusal of the give, so it is kept
    /// only while an ask waits for its answer.
    pub fn observe_status_text(&mut self, text: &str) {
        if self.waiting_object_id != 0 && text.trim() == PET_IS_OUT {
            self.heard_pet_is_out = true;
        }
    }

    /// Puts down a run without a word, as a new session does, and forgets
    /// the items the server refused.
    pub fn reset(&mut self) {
        self.pending.clear();
        self.refused.clear();
        self.heard_pet_is_out = false;
        self.excuse = Excuse::None;
        self.unexplained = None;
        self.busy_pause = 0.0;
        self.target_object_id = 0;
        self.waiting_object_id = 0;
        self.current_object_id = 0;
        self.completion_revision = 0;
        self.since_give = f64::MAX;
        self.attempts = 0;
        self.given = 0;
        self.hand_overs = 0;
        self.failed = 0;
        self.is_running = false;
        "Item giver idle.".clone_into(&mut self.status);
    }

    fn begin(&mut self, target: &WorldObject, subject: &str, typed_target: &str) {
        typed_target.trim().clone_into(&mut self.typed_target);
        self.give_calls = 0;
        self.target_object_id = target.object_id;
        subject.clone_into(&mut self.subject);
        self.target_name.clone_from(&target.name);
        self.waiting_object_id = 0;
        self.current_object_id = 0;
        self.attempts = 0;
        self.given = 0;
        self.hand_overs = 0;
        self.failed = 0;
        self.not_taken = 0;
        self.run_delay = None;
        self.excuse = Excuse::None;
        self.unexplained = None;
        self.busy_pause = 0.0;
        self.since_give = f64::MAX;
        self.run_seconds = 0.0;
        self.since_progress = 0.0;
        self.end_error.clear();
        self.is_running = true;
        self.status = if self.pending.is_empty() {
            format!("No items match {}.", self.subject)
        } else {
            format!(
                "Giving {} item(s) to {}.",
                self.pending.len(),
                self.target_name
            )
        };
    }

    /// Finds the player or non-player character of that name, nearest
    /// first, and refuses one further off than the give range allows, each
    /// refusal in the reference's words for that command.
    fn try_resolve_target(
        &mut self,
        call: &mut UbCall<'_>,
        target_name: &str,
        partial_target: bool,
        usage: &str,
    ) -> Option<WorldObject> {
        let requested = target_name.trim();
        // Part of a name is enough for the partial flag, and the empty
        // string is part of every name: without this, a line that lost its
        // target would hand the packs to whoever stood nearest.
        if requested.is_empty() {
            self.status = format!("Syntax: {usage}");
            self.refusal.clone_from(&self.status);
            return None;
        }
        // The reference's object search: an id, a hex id or "selected"
        // first, then the nearest player or non-player character of the name.
        let target =
            search::try_find_nearest(call.host, requested, partial_target, &TARGET_CLASSES);
        self.check_target(call, target, requested, usage)
    }

    /// The target found for `requested`, unless there is none, it is the
    /// character itself, or it is out of range.
    fn check_target(
        &mut self,
        call: &mut UbCall<'_>,
        target: Option<WorldObject>,
        requested: &str,
        usage: &str,
    ) -> Option<WorldObject> {
        let Some(target) = target else {
            self.status = format!("Item giver target not found: {requested}.");
            self.refusal = format!("player {requested} not found");
            return None;
        };
        if Some(target.object_id) == call.host.character().map(|character| character.id) {
            "Item giver refused: the target is yourself.".clone_into(&mut self.status);
            "You can't give to yourself".clone_into(&mut self.refusal);
            return None;
        }
        let range = call
            .services
            .inventory_settings()
            .give_range_meters
            .max(0.0);
        let distance = distance_from_player(call, &target);
        if distance > range {
            self.status = format!(
                "{} is {} m away; the give range is {} m.",
                target.name,
                format(distance, "0.##"),
                format(range, "0.##")
            );
            let shown_range = mosstank_dotnet::double_to_string(range);
            self.refusal = if usage == PROFILE_GIVE_USAGE {
                format!(
                    "ItemGiver {requested} is {} meters away. IGRange is set to {shown_range}",
                    format(distance, "n2")
                )
            } else {
                format!(
                    "{requested} is {} meters away, IGRange is set to {shown_range}. bailing.",
                    format(distance, "n2")
                )
            };
            return None;
        }
        Some(target)
    }

    fn stop(&mut self, status: &str) {
        self.finished_line = format!(
            "ItemGiver finished: {} to {}. took {} to give {} item(s). {}",
            self.subject,
            self.typed_target,
            friendly_time(self.run_seconds),
            self.given,
            self.give_calls - self.hand_overs
        );
        self.pending.clear();
        self.target_object_id = 0;
        self.waiting_object_id = 0;
        self.heard_pet_is_out = false;
        self.excuse = Excuse::None;
        self.unexplained = None;
        self.busy_pause = 0.0;
        self.completion_revision = 0;
        self.since_give = f64::MAX;
        self.attempts = 0;
        self.is_running = false;
        status.clone_into(&mut self.status);
    }
}

/// An error from the UB page's item giver row.
fn page_error(call: &mut UbCall<'_>, text: &str) {
    call.write_ub_error(&format!("ItemGiver: {text}"));
}

fn is_stop_word(text: &str) -> bool {
    STOP_WORDS
        .iter()
        .any(|word| ordinal::equals_ignore_case(text, word))
}

/// `{value:format}` in the invariant culture.
fn format(value: f64, format: &str) -> String {
    number::format_f64(value, format).expect("a number format the kit prints")
}

/// Items that can be handed over (nothing worn or wielded), by id.
fn givable(owned: &[InventoryItem]) -> Vec<&InventoryItem> {
    let mut items: Vec<&InventoryItem> = owned
        .iter()
        .filter(|item| item.equipped_location == 0 && item.wielder_id == 0)
        .collect();
    items.sort_by_key(|item| item.object_id);
    items
}

/// Whether attuned items can go to the target: to any non-player character
/// (a quest hand-in is often attuned), never to another player. Which items
/// a given character wants is the server's to say.
fn takes_attuned(target: &WorldObject) -> bool {
    target.object_class == ObjectClass::Npc
}

/// Whether an item is attuned, which no other player can be given (a bonded
/// item can be). Only what the client knows of the item counts: one never
/// appraised may not carry the property yet.
fn is_attuned(properties: &ItemProperties) -> bool {
    properties.int(ATTUNED).is_some_and(|value| value > 0)
}

/// The name the game shows for an item, material first: the name the
/// reference's give matches against.
fn name_with_material(item: &InventoryItem) -> String {
    mosstank_data::material::with_material(&item.name, item.material_type.cast_signed())
}

/// The first rule that matches decides; the item goes when it says keep or
/// keep-up-to.
fn matches_give_profile(
    call: &mut UbCall<'_>,
    item: &InventoryItem,
    properties: &ItemProperties,
    rules: &[LootRule],
) -> bool {
    for rule in rules {
        if !call.host.loot_rule_matches(rule, item, properties) {
            continue;
        }
        return matches!(rule.action, LootAction::Keep | LootAction::KeepUpTo);
    }
    false
}

/// Flat ground distance in metres: a target one floor up and a target
/// beside it are the same distance away.
fn distance_from_player(call: &mut UbCall<'_>, target: &WorldObject) -> f64 {
    let player = call.host.navigation();
    match (&target.position, player.is_available) {
        (Some(position), true) => player.position.horizontal_distance_metres(position),
        _ => f64::MAX,
    }
}

/// A span as the reference writes one: the days, hours, minutes and
/// seconds that are not zero ("1m 5s"), or "0s".
#[must_use]
pub fn friendly_time(seconds: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let total = seconds.floor().max(0.0) as u64;
    let days = total / 86_400;
    let hours = total / 3_600 % 24;
    let minutes = total / 60 % 60;
    let secs = total % 60;
    let mut parts = Vec::with_capacity(4);
    for (value, unit) in [(days, "d"), (hours, "h"), (minutes, "m"), (secs, "s")] {
        if value > 0 {
            parts.push(format!("{value}{unit}"));
        }
    }
    if parts.is_empty() {
        "0s".to_owned()
    } else {
        parts.join(" ")
    }
}
