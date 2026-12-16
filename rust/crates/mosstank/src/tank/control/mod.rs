//! MossTank's control service, `acdream.mosstank/control`: another plugin,
//! or the client on behalf of an AI agent, runs the macro with it. A request
//! and its answer are JSON objects ([`wire`]).
//!
//! The service has what a person has on the Options and Profiles pages: the
//! macro's start and stop, a bounded hunt ([`hunt`]), the buff round, the
//! options, and the player's own saved profiles by name. It has no way to
//! run a chat line, a `/vt` or `/ub` line, or an expression.
//!
//! A request comes as a callback, between ticks. What only reads or sets an
//! option is done at once; what makes the character act or loads a file is
//! queued ([`Step`]) and run on the ticks that follow, the dear ones on a
//! light tick as a command held for a load is. The answer then says only
//! that it is queued; `status` shows what came of it.

mod hunt;
mod items;
mod report;
mod wire;

use std::collections::VecDeque;

use mosstank_dotnet::text::ordinal;
use mosstank_settings::options::{self, VtankSettingValueType};
use mosstank_ub::commands::strip_extension;
use openac_plugin_compat::json::JsonValue;

use hunt::Hunt;
pub(crate) use hunt::HuntState;
use items::Adding;
use report::AgentState;
use wire::{ECHO_CHARS, HuntRequest, ProfileKind, Reply, Request, clip};

use super::commands::{self, CommandError, MacroStart};
use super::{Core, Tank, TankCx};
use crate::client::TankClient;

/// The service's name; the client scopes it as `<plugin id>/control`.
pub(crate) const SERVICE_NAME: &str = "control";

/// What the service says of itself.
pub(crate) const SERVICE_DESCRIPTION: &str = "Runs MossTank's macro: start and stop it, a bounded hunt, buffs, options and saved profiles. Takes and answers JSON; send {\"op\":\"help\"} for every operation.";

/// Why a hunt or a queued step ended with the session.
pub(crate) const LEFT_THE_WORLD: &str = "the character left the world";

/// What a queued step's answer says.
const QUEUED: &str = "on the next tick";

/// The most steps that wait at once.
const MAXIMUM_STEPS: usize = 16;

/// The most characters of an option's text `options` shows, and
/// `option.get` and `option.set`.
const LISTED_OPTION_CHARS: usize = 120;
const OPTION_CHARS: usize = 4_000;

/// The most bytes of names a `profiles` answer carries, well under what a
/// service's answer may be.
const PROFILE_NAMES_BYTES: usize = 40 * 1024;

/// A step taken on a tick.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    Start,
    Hunt(HuntRequest),
    Buff,
    BuffCancel,
    AddItems(Vec<u32>),
    RemoveItems(Vec<u32>),
    Load { kind: ProfileKind, name: String },
}

/// A stop asked for: it waits for the next tick and for nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum StopStep {
    /// The hunt, or the guard after it.
    Hunt,
    /// The macro, and a hunt with it.
    Macro,
}

impl Step {
    fn op(&self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Hunt(_) => "hunt",
            Self::Buff => "buff",
            Self::BuffCancel => "buff.cancel",
            Self::AddItems(_) => "items.add",
            Self::RemoveItems(_) => "items.remove",
            Self::Load { .. } => "profile.load",
        }
    }

    /// A tick's worth of work of its own.
    fn is_heavy(&self) -> bool {
        matches!(
            self,
            Self::Buff | Self::AddItems(_) | Self::RemoveItems(_) | Self::Load { .. }
        )
    }
}

/// What the service was asked and what came of it.
#[derive(Debug, Default)]
pub(crate) struct ControlState {
    queue: VecDeque<Step>,
    /// A stop asked for, to be made before anything queued.
    stop: Option<StopStep>,
    /// The items being added, one after the other.
    adding: Option<Adding>,
    /// The kind of profile whose load is under way.
    loading: Option<ProfileKind>,
    /// What went wrong with a step since the last one was queued.
    last_error: Option<(&'static str, String)>,
    /// The last hunt, running or over.
    hunt: Option<Hunt>,
    /// This character's kills since it logged in or the plugin started.
    kills: u64,
    last_chat_sequence: u64,
    published: Option<AgentState>,
    next_publish_ms: u64,
}

impl ControlState {
    /// Another session begins: its kills are counted from none.
    pub(crate) fn forget_kills(&mut self) {
        self.kills = 0;
    }

    /// How many steps wait, a stop among them.
    fn waiting(&self) -> usize {
        self.queue.len() + usize::from(self.stop.is_some()) + usize::from(self.adding.is_some())
    }

    /// A step failed: what was queued after it counted on it, so it is
    /// dropped too, and said with the failure.
    fn fail(&mut self, op: &'static str, why: &str) {
        let dropped: Vec<&str> = self.queue.drain(..).map(|step| step.op()).collect();
        let text = if dropped.is_empty() {
            why.to_owned()
        } else {
            format!(
                "{why}; dropped with it, as queued after it: {}",
                dropped.join(", ")
            )
        };
        self.last_error = Some((op, text));
    }
}

impl Core {
    /// The client's monotonic clock, milliseconds.
    fn control_now(&self) -> u64 {
        mosstank_session::SessionClock::monotonic_ms(&*self.clock)
    }

    /// Counts a kill of this character's, for `status` and the hunt.
    pub(crate) fn count_own_kill(&mut self, event: &ac_plugin_abi::Event) {
        let ac_plugin_abi::Event::ChatReceived(line) = event else {
            return;
        };
        if line.sequence <= self.control.last_chat_sequence {
            return;
        }
        self.control.last_chat_sequence = line.sequence;
        let Some(name) =
            mosstank_session::kill_statistics::own_kill(&line.text, line.log_text_type)
        else {
            return;
        };
        self.control.kills += 1;
        if let Some(hunt) = self.running_hunt_mut() {
            hunt.count_kill(&name);
        }
    }

    /// The character left the world: its hunt ends, and what was queued for
    /// it is dropped.
    pub(crate) fn control_session_ended(&mut self, client: &mut dyn TankClient) {
        self.give_up_item_addition();
        self.end_hunt(client, HuntState::Stopped, LEFT_THE_WORLD);
        if self.control.adding.take().is_some() {
            self.control.fail("items.add", LEFT_THE_WORLD);
        } else if let Some(step) = self.control.queue.pop_front() {
            self.control.fail(step.op(), LEFT_THE_WORLD);
        }
    }
}

/// The endings a kind's profile names may carry.
fn extensions_of(kind: ProfileKind) -> &'static [&'static str] {
    match kind {
        ProfileKind::Settings => &[".usd", ".settings"],
        ProfileKind::Loot => &[".utl", ".json"],
        ProfileKind::Nav => &[".nav", ".af"],
        ProfileKind::Meta => &[".met", ".af"],
    }
}

/// Why a hunt cannot begin without `missing`.
fn lacks(missing: &[String]) -> String {
    format!("the hunt lacks {}", missing.join("; and "))
}

/// An option type's word.
fn type_word(declared: VtankSettingValueType) -> &'static str {
    match declared {
        VtankSettingValueType::Bool => "bool",
        VtankSettingValueType::Int | VtankSettingValueType::Enum => "int",
        VtankSettingValueType::Double | VtankSettingValueType::Single => "number",
        _ => "text",
    }
}

impl TankCx<'_> {
    /// Runs one queued step.
    fn run_control_step(&mut self, step: Step) -> Result<(), String> {
        match step {
            // Asked for while the macro runs for a hunt, it is the hunt's no
            // longer.
            Step::Start if self.core.take_macro_from_hunt() => {}
            Step::Start => {
                return match self.core.start_macro(self.client) {
                    MacroStart::Started | MacroStart::AlreadyRunning => Ok(()),
                    MacroStart::Refused(why) => Err(why),
                };
            }
            Step::Hunt(request) => {
                let meta = self.meta.enabled();
                let missing = self.missing_for_hunt();
                let lacking = (!missing.is_empty()).then(|| lacks(&missing));
                return self.core.begin_hunt(self.client, request, meta, lacking);
            }
            Step::Load { kind, name } => return self.load_profile_by_name(kind, &name),
            Step::RemoveItems(ids) => return self.remove_items(&ids),
            Step::AddItems(ids) => {
                self.core.control.adding = Some(Adding::of(&ids));
                self.begin_next_item();
            }
            Step::Buff => self.core.force_buff(self.client),
            Step::BuffCancel => self.core.cancel_force_buff(self.client),
        }
        Ok(())
    }

    /// Loads a saved profile as the `/vt` load of its kind does.
    fn load_profile_by_name(&mut self, kind: ProfileKind, name: &str) -> Result<(), String> {
        // The due saves go to the profiles they were made for (register
        // STORE-7).
        self.core.flush_saves(self.client);
        self.core.control.loading = Some(kind);
        let words = |error: CommandError| error.text().to_owned();
        match kind {
            ProfileKind::Settings => {
                let name = strip_extension(name, extensions_of(kind));
                commands::load_settings_profile(self, &name).map_err(words)
            }
            ProfileKind::Loot => {
                let name = strip_extension(name, extensions_of(kind));
                commands::load_loot_profile(self, &name)
                    .map(|_| ())
                    .map_err(words)
            }
            ProfileKind::Nav => match commands::load_route_profile(self, name, false) {
                Ok((true, _)) => Ok(()),
                Ok((false, _)) => Err(format!("The route {name} could not be read.")),
                Err(error) => Err(words(error)),
            },
            ProfileKind::Meta => {
                commands::load_meta_profile(self, name, false);
                Ok(())
            }
        }
    }

    /// The names the Profiles page lists for a kind, without the loot
    /// page's marker for no profile.
    fn profile_names(&mut self, kind: ProfileKind) -> Result<Vec<String>, String> {
        let stores = self.client.stores();
        let core = &*self.core;
        let mut names = match kind {
            ProfileKind::Settings => core.profiles.available_names(stores),
            ProfileKind::Loot => core.loot_profiles.available_names(stores),
            ProfileKind::Nav => core.route_profiles.available_names(stores),
            ProfileKind::Meta => core.meta_profiles.available_names(stores),
        }
        .map_err(|error| format!("the profiles cannot be listed: {error}"))?;
        names.retain(|name| name != mosstank_stores::loot_store::NO_ACTIVE_PROFILE);
        Ok(names)
    }

    /// The profile of a kind in force, by name; none for a loot profile
    /// that is not active.
    fn selected_profile(&mut self, kind: ProfileKind) -> Option<String> {
        let core = &*self.core;
        match kind {
            ProfileKind::Settings => Some(core.profiles.selected()),
            ProfileKind::Loot => core
                .loot_profiles
                .has_active_profile()
                .then(|| core.loot_profiles.selected()),
            ProfileKind::Nav => core
                .embedded_route_label
                .clone()
                .or_else(|| core.route_profiles.selected(self.client.stores()).ok()),
            ProfileKind::Meta => core.meta_profiles.selected(self.client.stores()).ok(),
        }
        .filter(|name| !name.is_empty())
    }

    /// Why the profile of a kind did not load, when it did not.
    fn load_failure(&self, kind: ProfileKind) -> Option<String> {
        let core = &*self.core;
        match kind {
            ProfileKind::Settings => core.profiles.load_failure_notice().map(str::to_owned),
            ProfileKind::Loot => core.loot_profiles.load_failure_notice().map(str::to_owned),
            // A route is read in the step that loads it.
            ProfileKind::Nav => None,
            ProfileKind::Meta => core
                .meta_profiles
                .last_load_error()
                .map(|error| format!("The meta could not be read: {error}")),
        }
    }

    /// Queues a step, unless too many wait.
    fn queue_step(&mut self, step: Step, warnings: Vec<String>) -> Reply {
        let control = &mut self.core.control;
        if control.queue.len() >= MAXIMUM_STEPS {
            return Reply::refused("too many steps wait already; try again in a moment");
        }
        control.last_error = None;
        control.queue.push_back(step);
        let reply = Reply::noticed(QUEUED);
        if warnings.is_empty() {
            return reply;
        }
        reply.with(
            "warnings",
            JsonValue::array(warnings.into_iter().map(wire::text)),
        )
    }

    /// Makes a stop on the next tick, whatever loads: it is never refused,
    /// and what was queued before it is dropped.
    fn stop_requested(&mut self, stop: StopStep) -> Reply {
        self.core.give_up_item_addition();
        let control = &mut self.core.control;
        control.last_error = None;
        let adding = control.adding.take().map(|_| "items.add");
        let dropped: Vec<JsonValue> = adding
            .into_iter()
            .chain(control.queue.drain(..).map(|step| step.op()))
            .map(wire::text)
            .collect();
        control.stop = control.stop.max(Some(stop));
        let reply = Reply::noticed(QUEUED);
        if dropped.is_empty() {
            return reply;
        }
        reply.with("dropped", JsonValue::Array(dropped))
    }

    /// The refusal of a step that needs the character, while there is none.
    fn refuse_out_of_world(&mut self) -> Option<Reply> {
        (!self.client.rules().is_available())
            .then(|| Reply::refused("no character is in the world"))
    }

    /// The answer to a request, but for `help` and `status`.
    fn answer_control(&mut self, request: Request) -> Reply {
        match request {
            Request::Help | Request::Status => report::help(),
            Request::Start => self.start_requested(),
            Request::Stop => self.stop_requested(StopStep::Macro),
            Request::Hunt(hunt) => self.hunt_requested(hunt),
            Request::HuntStop => self.stop_requested(StopStep::Hunt),
            Request::Items => self.items_requested(),
            Request::ItemsAdd { ids } => self.change_items_requested(ids, true),
            Request::ItemsRemove { ids } => self.change_items_requested(ids, false),
            Request::Buff => self.buff_requested(),
            Request::BuffCancel => self.queue_step(Step::BuffCancel, Vec::new()),
            Request::OptionGet { name } => match commands::read_option(self, &name) {
                Ok((name, value)) => Reply::ok()
                    .with("name", wire::text(name))
                    .with("value", report::option_value(&value, OPTION_CHARS)),
                Err(error) => Reply::refused(error.text()),
            },
            Request::OptionSet { name, value } => self.set_option_requested(&name, &value),
            Request::Options { filter } => self.options_requested(&filter),
            Request::Profiles { kind } => self.profiles_requested(kind),
            Request::ProfileLoad { kind, name } => self.load_requested(kind, &name),
        }
    }

    fn start_requested(&mut self) -> Reply {
        if let Some(refusal) = self.refuse_out_of_world() {
            return refusal;
        }
        let control = &self.core.control;
        if control.queue.is_empty()
            && control.stop.is_none()
            && self.core.combat.enabled()
            && !self.core.hunt_owns_macro()
        {
            return Reply::noticed("the macro already runs");
        }
        self.queue_step(Step::Start, Vec::new())
    }

    fn hunt_requested(&mut self, request: HuntRequest) -> Reply {
        if let Some(refusal) = self.refuse_out_of_world() {
            return refusal;
        }
        // What stands in its way is worked out as it begins, after the steps
        // before it; with none before it, what it lacks is known now.
        if self.core.control.waiting() == 0 && self.core.staged_load.is_none() {
            let missing = self.missing_for_hunt();
            if !missing.is_empty() {
                return Reply::refused(&lacks(&missing)).with("missing", items::words(missing));
            }
        }
        self.queue_step(Step::Hunt(request), Vec::new())
    }

    fn buff_requested(&mut self) -> Reply {
        if let Some(refusal) = self.refuse_out_of_world() {
            return refusal;
        }
        let mut warnings = Vec::new();
        if !self.core.combat.enabled() {
            warnings.push(
                "the macro is stopped: the buffs are cast once it runs (start or hunt)".to_owned(),
            );
        }
        if !self.core.settings.buffs.enabled {
            warnings.push("buffing is off (option EnableBuffing): nothing is cast".to_owned());
        }
        self.queue_step(Step::Buff, warnings)
    }

    fn set_option_requested(&mut self, name: &str, value: &str) -> Reply {
        if let Some(refusal) = self.refuse_out_of_world() {
            return refusal;
        }
        if self.core.staged_load.is_some() {
            return Reply::refused("the character's profiles are loading; try again in a moment");
        }
        let heeds_switch = self.core.hunt_heeds_combat_switch();
        match commands::write_option(self, name, value) {
            Ok((name, value)) => {
                let reply = if heeds_switch && name == "EnableCombat" && !value.is_truthy() {
                    Reply::noticed("saved; switching combat off ends the hunt")
                } else if self.core.hunt_covers_option(name) {
                    Reply::noticed("saved; the hunt's own setting applies until it ends")
                } else {
                    Reply::ok()
                };
                reply
                    .with("name", wire::text(name))
                    .with("value", report::option_value(&value, OPTION_CHARS))
            }
            Err(error) => Reply::refused(error.text()),
        }
    }

    fn options_requested(&self, filter: &str) -> Reply {
        let listed = options::COMMAND_NAMES
            .iter()
            .filter(|name| wire::contains(name, filter))
            .map(|name| {
                let mut members = vec![
                    ("name", wire::text(*name)),
                    ("type", wire::text(type_word(options::declared_type(name)))),
                    (
                        "value",
                        report::option_value(&self.get_meta_option(name), LISTED_OPTION_CHARS),
                    ),
                ];
                if !filter.is_empty() {
                    members.push(("does", wire::text(options::description_of(name))));
                }
                JsonValue::object(members)
            });
        Reply::ok().with("options", JsonValue::array(listed))
    }

    fn profiles_requested(&mut self, kind: ProfileKind) -> Reply {
        let names = match self.profile_names(kind) {
            Ok(names) => names,
            Err(error) => return Reply::refused(&error),
        };
        let total = names.len();
        let mut bytes = 0;
        let shown: Vec<JsonValue> = names
            .into_iter()
            .take_while(|name| {
                // Its quotes and comma, and room for what JSON escapes.
                bytes += name.len() + 8;
                bytes <= PROFILE_NAMES_BYTES
            })
            .map(wire::text)
            .collect();
        let cut = if shown.len() < total {
            Some(format!(
                "only the first {} of {total} are listed",
                shown.len()
            ))
        } else if kind == ProfileKind::Settings && self.core.profiles.mine_only() {
            Some(
                "only this character's are listed; another of the player's is loaded by its name"
                    .to_owned(),
            )
        } else {
            None
        };
        let selected = self.selected_profile(kind);
        cut.as_deref()
            .map_or_else(Reply::ok, Reply::noticed)
            .with("kind", wire::text(kind.word()))
            .with("selected", wire::text_or_null(selected.as_deref()))
            .with("names", JsonValue::Array(shown))
    }

    /// Only a profile that is in its folder is loaded, so a name can neither
    /// leave the folder nor make a profile that is not there.
    fn load_requested(&mut self, kind: ProfileKind, name: &str) -> Reply {
        if let Some(refusal) = self.refuse_out_of_world() {
            return refusal;
        }
        let names = match self.profile_names(kind) {
            Ok(names) => names,
            Err(error) => return Reply::refused(&error),
        };
        let extensions = extensions_of(kind);
        let bare = strip_extension(name, extensions);
        let found = names
            .iter()
            .find(|listed| ordinal::equals_ignore_case(listed, name))
            .or_else(|| {
                names.iter().find(|listed| {
                    ordinal::equals_ignore_case(&strip_extension(listed, extensions), &bare)
                })
            });
        let found = found.cloned().or_else(|| {
            // The page may list only this character's settings profiles; as
            // for the command, another in the folder has only to be named.
            let is_there = kind == ProfileKind::Settings
                && !bare.contains(['/', '\\', ':'])
                && self
                    .core
                    .profiles
                    .exists(self.client.stores(), Some(&bare))
                    .unwrap_or(false);
            is_there.then(|| bare.clone())
        });
        match found {
            Some(name) => self.queue_step(Step::Load { kind, name }, Vec::new()),
            None => Reply::refused(&format!(
                "there is no {} profile \"{}\"; profiles lists them",
                kind.word(),
                clip(name, ECHO_CHARS)
            )),
        }
    }
}

impl Tank {
    /// One request of the control service: the answer, a JSON object
    /// whatever was asked.
    pub fn control_request(&mut self, client: &mut dyn TankClient, payload: &[u8]) -> Vec<u8> {
        let request = match wire::read(payload) {
            Ok(request) => request,
            Err(why) => return Reply::refused(&why).bytes(),
        };
        // An option it changes is saved at the end of a tick, as any call's
        // is (register STORE-7): the answer does not wait for the disk.
        self.begin_call(client);
        let reply = if request == Request::Status {
            self.control_status(client)
        } else {
            let (mut cx, _) = self.cx(client);
            let reply = cx.answer_control(request);
            cx.core.write_out(cx.client);
            reply
        };
        reply.bytes()
    }

    /// Makes a stop asked for, then runs the steps queued, in order, up to
    /// the first dear one or a profile load under way (the start of a tick's
    /// call).
    pub(crate) fn run_control_steps(&mut self, client: &mut dyn TankClient) {
        match self.core.control.stop.take() {
            Some(StopStep::Macro) => self.core.stop_macro(client),
            Some(StopStep::Hunt) => self.core.end_hunt(client, HuntState::Stopped, "hunt.stop"),
            None => {}
        }
        self.core.write_out(client);
        self.judge_control_load(client);
        while let Some(step) = self.next_control_step(false) {
            self.run_one_control_step(client, step);
        }
    }

    /// Runs the step next in the queue when it is a dear one, on a tick
    /// with room for it; whether there was one.
    pub fn run_heavy_control_step(&mut self, client: &mut dyn TankClient) -> bool {
        let next_item = self.core.staged_load.is_none()
            && self
                .core
                .control
                .adding
                .as_ref()
                .is_some_and(Adding::is_ready);
        if next_item {
            self.begin_call(client);
            let (mut cx, _) = self.cx(client);
            let worked = cx.begin_next_item();
            cx.core.write_out(cx.client);
            self.end_call(client);
            return worked;
        }
        let Some(step) = self.next_control_step(true) else {
            return false;
        };
        self.begin_call(client);
        self.run_one_control_step(client, step);
        self.end_call(client);
        true
    }

    /// The step next in the queue, unless it has to wait: for a load under
    /// way, the items being added, the player's commands held for a load, or
    /// a tick of the other kind.
    fn next_control_step(&mut self, heavy: bool) -> Option<Step> {
        if self.core.staged_load.is_some()
            || self.core.control.adding.is_some()
            || !self.core.held_commands.is_empty()
        {
            return None;
        }
        let queue = &mut self.core.control.queue;
        if queue.front()?.is_heavy() != heavy {
            return None;
        }
        queue.pop_front()
    }

    fn run_one_control_step(&mut self, client: &mut dyn TankClient, step: Step) {
        let op = step.op();
        let (mut cx, _) = self.cx(client);
        let result = cx.run_control_step(step);
        cx.core.write_out(cx.client);
        if let Err(why) = result {
            cx.core.control.loading = None;
            cx.core.control.fail(op, &why);
        }
    }

    /// A profile load or an item's add the service began is over: whether it
    /// took.
    fn judge_control_load(&mut self, client: &mut dyn TankClient) {
        {
            let (mut cx, _) = self.cx(client);
            cx.judge_item_addition();
        }
        if self.core.staged_load.is_none()
            && let Some(kind) = self.core.control.loading.take()
        {
            let (cx, _) = self.cx(client);
            if let Some(why) = cx.load_failure(kind) {
                cx.core.control.fail("profile.load", &why);
            }
        }
    }

    /// The end of a tick: a load that finished is judged, the hunt looked
    /// at, and what changed published.
    pub(crate) fn control_tick(&mut self, client: &mut dyn TankClient) {
        self.judge_control_load(client);
        self.step_hunt(client);
        self.publish_agent_state(client);
        self.core.write_out(client);
    }
}
