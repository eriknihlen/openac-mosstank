//! What the shell keeps of a session beside its rules
//! (`MossTankPanel.ActionHistory`, `.GameInfo`, `.Status` and the kill
//! statistics): the action history and the macro debug log, the opt-in
//! kill counters, the experience meters, the game database's update check,
//! and the meta state published for other plugins.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;

use ac_plugin_abi::net::{HttpReply, HttpRequest};
use mosstank_dotnet::text::casing;
use mosstank_meta::host::LogLevel;
use mosstank_session::action_history::ActionHistory;
use mosstank_session::experience_meter::{
    AVAILABLE_LUMINANCE_PROPERTY, ExperienceMeter, ExperienceReading, TOTAL_EXPERIENCE_PROPERTY,
};
use mosstank_session::game_info::{
    self, GameInfoTransport, HttpGameInfoTransport, VtankGameInfoUpdater,
};
use mosstank_session::kill_statistics::{KillCharacter, KillStatistics, KillStatisticsHost};
use mosstank_stores::storage::{PluginStorage, Root};
use openac_plugin_compat::number;
use openac_plugin_compat::regex::{DotNetRegex, RegexOptions};

use super::{Core, HostClock, Tank, TankCx, TankFamily};
use crate::client::TankClient;
use mosstank_ub::commands::split_head;

/// The status line other plugins read for the macro's current meta state,
/// the value VTank's external interface reported as its current meta state.
pub(crate) const META_STATE_STATUS_KEY: &str = "metaState";

/// Where the debug log's lines go: the host's log at the debug level, which
/// a launcher session appends to the session's plugin log.
const DEBUG_LOG_LOCATION: &str = "the session's plugin log \
     (logs\\<server>\\<character>\\<session>\\plugins\\acdream.mosstank.log)";

/// `/vt debuglog`'s syntax line.
const DEBUG_LOG_SYNTAX: &str = "Syntax: /vt debuglog [on/off]";

/// `/vt xpmeter`'s syntax line.
const EXPERIENCE_SYNTAX: &str = "Syntax: /vt xpmeter [reset | show | hide | a | f]";

/// How often the experience meters read the character, milliseconds (the
/// rate VirindiReporter's meters were drawn at).
const EXPERIENCE_READ_INTERVAL_MS: u64 = 1_000;

/// `/vt gamedb`'s syntax line.
pub(crate) const GAME_DB_SYNTAX: &str = "Syntax: /vt gamedb [update | interval [hours]]";

/// A number followed by a unit, which an activity line's repeats differ
/// in (`ActivityMeasurements`).
static ACTIVITY_MEASUREMENTS: LazyLock<DotNetRegex> = LazyLock::new(|| {
    DotNetRegex::new(
        r"\d+(?:[.,]\d+)?(?=[msd]\b)",
        RegexOptions::CULTURE_INVARIANT,
    )
    .expect("a fixed pattern the kit reproduces")
});

/// The action history and the debug log, shared with the fight's status
/// hook.
pub(crate) struct HistoryLog {
    pub(crate) history: ActionHistory,
    /// While the debug log is on, its lines not yet handed to the host's
    /// log: the fight's status hook has no client to log through.
    pub(crate) debug_log: Option<Vec<String>>,
    clock: Rc<HostClock>,
}

impl HistoryLog {
    /// `RecordActionHistory`: the fight's status changed.
    pub(crate) fn record_combat(&mut self, status: &str) {
        self.history.record(status, &*self.clock);
        self.write_debug(&format!("Combat: {status}"));
    }

    /// One line of the debug log, while it is on; line breaks in it become
    /// spaces.
    fn write_debug(&mut self, message: &str) {
        if let Some(pending) = &mut self.debug_log {
            pending.push(message.replace(['\r', '\n'], " "));
        }
    }
}

/// The shared history.
pub(crate) type SharedHistory = Rc<RefCell<HistoryLog>>;

/// The session's own records.
pub(crate) struct SessionParts {
    pub(crate) history: SharedHistory,
    activity_states: HashMap<String, String>,
    activity_elapsed: f64,
    pub(crate) action_history_visible: bool,
    pub(crate) kill_statistics: KillStatistics,
    pub(crate) experience: ExperienceMeter,
    pub(crate) experience_visible: bool,
    experience_next_read_ms: u64,
    pub(crate) game_info_updater: VtankGameInfoUpdater,
    game_info_checked_this_session: bool,
    game_info_transport: HttpGameInfoTransport,
    published_meta_state: Option<String>,
}

impl SessionParts {
    /// The parts, with the kill statistics' switch read (`KillStatistics`'s
    /// constructor).
    pub(crate) fn new(client: &mut dyn TankClient, clock: Rc<HostClock>) -> Self {
        let kill_statistics = KillStatistics::new(&mut KillHost(client), &*clock);
        Self {
            history: Rc::new(RefCell::new(HistoryLog {
                history: ActionHistory::new(),
                debug_log: None,
                clock,
            })),
            activity_states: HashMap::new(),
            activity_elapsed: 0.0,
            action_history_visible: false,
            kill_statistics,
            experience: ExperienceMeter::default(),
            experience_visible: false,
            experience_next_read_ms: 0,
            // The plugin hands the panel the HTTP transport.
            game_info_updater: VtankGameInfoUpdater::new(true),
            game_info_checked_this_session: false,
            game_info_transport: HttpGameInfoTransport::default(),
            published_meta_state: None,
        }
    }
}

/// What the experience meters read of the character: none while it is not
/// in the world.
fn experience_reading(client: &mut dyn TankClient) -> Option<ExperienceReading> {
    let rules = client.rules();
    if !rules.is_available() {
        return None;
    }
    let character = rules.character();
    if character.id == 0 {
        return None;
    }
    // The character's own properties are read as a world object's: the
    // owned-items read answers only for what the character carries.
    let properties = client.meta().properties(character.id)?;
    let read = |key: u32| {
        properties
            .int64s
            .iter()
            .find(|(id, _)| *id == key)
            .map_or(0, |(_, value)| *value)
    };
    Some(ExperienceReading {
        total_experience: read(TOTAL_EXPERIENCE_PROPERTY),
        luminance: read(AVAILABLE_LUMINANCE_PROPERTY),
        level: character.level,
    })
}

/// The client as the kill statistics reach it.
struct KillHost<'a>(&'a mut dyn TankClient);

impl KillStatisticsHost for KillHost<'_> {
    fn storage(&mut self) -> &mut dyn PluginStorage {
        self.0.stores().storage(Root::Plugin)
    }

    fn is_available(&mut self) -> bool {
        self.0.rules().is_available()
    }

    /// The client has a character only while it is in the world.
    fn character(&mut self) -> KillCharacter {
        let in_world = self.0.rules().is_available();
        let character = self.0.rules().character();
        KillCharacter {
            in_world,
            object_id: character.id,
            name: character.name,
            world: character.world,
        }
    }

    fn log_error(&mut self, message: &str) {
        self.0.looter().log_error(message);
    }

    fn new_session_id(&mut self) -> String {
        new_guid_n(self.0)
    }
}

/// A fresh id as `Guid.NewGuid().ToString("N")` writes one, from the
/// client's random seeds.
fn new_guid_n(client: &mut dyn TankClient) -> String {
    let high = client.clock().random_seed;
    let low = client.clock().random_seed;
    format!("{high:016x}{low:016x}")
}

/// The game database request over the client.
struct ClientTransport<'a, 'b> {
    client: &'a RefCell<&'b mut dyn TankClient>,
    transport: HttpGameInfoTransport,
}

impl GameInfoTransport for ClientTransport<'_, '_> {
    fn get(&mut self, address: &str) -> Result<u32, String> {
        let request: HttpRequest = self.transport.request(address);
        self.client.borrow_mut().http_request(request)
    }
}

impl Core {
    /// `ObserveActivity`: a part's line, unless it says what it said last
    /// time but for its numbers.
    pub(crate) fn observe_activity(&mut self, category: &str, status: &str) {
        let key = ACTIVITY_MEASUREMENTS
            .replace(status, "#")
            .unwrap_or_else(|_| status.to_owned());
        if self.session.activity_states.get(category) == Some(&key) {
            return;
        }
        self.session
            .activity_states
            .insert(category.to_owned(), key);
        let line = format!("{category}: {status}");
        let mut history = self.session.history.borrow_mut();
        let clock = Rc::clone(&history.clock);
        history.history.record(&line, &*clock);
        history.write_debug(&line);
    }

    /// `FlushDebugLog`: the debug log's lines so far go to the host's log
    /// at the debug level, in order. A launcher session keeps them in its
    /// plugin log; a client started by hand prints them on its console.
    pub(crate) fn flush_debug_log(&mut self, client: &mut dyn TankClient) {
        let pending = self
            .session
            .history
            .borrow_mut()
            .debug_log
            .as_mut()
            .map(std::mem::take);
        for line in pending.into_iter().flatten() {
            client.meta().log(LogLevel::Debug, &line);
        }
    }

    /// Whether the debug log is on.
    pub(crate) fn debug_logging(&self) -> bool {
        self.session.history.borrow().debug_log.is_some()
    }

    /// `Debug log: off` or `Debug log: ON` (`DebugLogButtonText`).
    pub(crate) fn debug_log_button_text(&self) -> &'static str {
        if self.debug_logging() {
            "Debug log: ON"
        } else {
            "Debug log: off"
        }
    }

    /// Where the log is written, or what the button does
    /// (`DebugLogLocation`). The plugin cannot know the session folder's
    /// path, so the place is named, not spelled out.
    pub(crate) fn debug_log_location(&self) -> &'static str {
        if self.debug_logging() {
            DEBUG_LOG_LOCATION
        } else {
            "Save detailed macro activity in the session's plugin log."
        }
    }

    /// `PublishStatus`: the meta state on the host's status board, when it
    /// changed.
    pub(crate) fn publish_status(&mut self, client: &mut dyn TankClient, state: &str) {
        if self.session.published_meta_state.as_deref() == Some(state) {
            return;
        }
        if client.status_publish(META_STATE_STATUS_KEY, Some(state)) {
            self.session.published_meta_state = Some(state.to_owned());
        }
    }

    /// The kill statistics, with the client.
    pub(crate) fn tick_kill_statistics(&mut self, client: &mut dyn TankClient) {
        let clock = Rc::clone(&self.clock);
        self.session
            .kill_statistics
            .tick(&mut KillHost(client), &*clock);
    }

    /// The clock the experience meters count by.
    fn experience_now(&self) -> u64 {
        mosstank_session::SessionClock::monotonic_ms(&*self.clock)
    }

    /// The experience meters: the character read once a second while it
    /// is in the world.
    pub(crate) fn tick_experience(&mut self, client: &mut dyn TankClient) {
        let now = self.experience_now();
        if now < self.session.experience_next_read_ms {
            return;
        }
        self.session.experience_next_read_ms = now.saturating_add(EXPERIENCE_READ_INTERVAL_MS);
        let reading = experience_reading(client);
        self.session.experience.tick(now, reading);
    }

    /// One of the experience meters' values, in the window's order
    /// ([`ExperienceMeter::rows`]).
    pub(crate) fn experience_value(&self, index: usize) -> String {
        let now = self.experience_now();
        let mut rows = self.session.experience.rows(now);
        rows.get_mut(index)
            .map(|(_, value)| std::mem::take(value))
            .unwrap_or_default()
    }

    /// Starts the experience meters over (VirindiReporter's Reset).
    pub(crate) fn reset_experience(&mut self, client: &mut dyn TankClient) {
        let now = self.experience_now();
        match experience_reading(client) {
            Some(reading) => self.session.experience.reset(now, reading),
            None => self.session.experience.restart(),
        }
    }

    /// The experience report, the character read now; none before the
    /// meters started.
    fn experience_report(&mut self, client: &mut dyn TankClient) -> Option<String> {
        let now = self.experience_now();
        let reading = experience_reading(client);
        self.session.experience.tick(now, reading);
        self.session
            .experience
            .started()
            .then(|| self.session.experience.report(now))
    }

    /// Says the experience report: to the player alone, or as a line typed
    /// to a channel (`/a`, `/f`).
    pub(crate) fn say_experience_report(
        &mut self,
        client: &mut dyn TankClient,
        channel: Option<&str>,
    ) {
        let Some(report) = self.experience_report(client) else {
            Core::write_vtank(
                client,
                "The experience meters start once a character is in the world.",
            );
            return;
        };
        match channel {
            Some(channel) => {
                if !client.meta().chat_submit(&format!("{channel} {report}")) {
                    Core::write_vtank(client, "The client did not take the experience report.");
                }
            }
            None => Core::write_vtank(client, &report),
        }
    }

    /// `/vt xpmeter [reset | show | hide | a | f]`.
    pub(crate) fn experience_command(&mut self, client: &mut dyn TankClient, arguments: &str) {
        match casing::to_lower_invariant(arguments.trim()).as_str() {
            "" => self.say_experience_report(client, None),
            "reset" => {
                self.reset_experience(client);
                Core::write_vtank(client, "Experience meters reset.");
            }
            "show" => self.session.experience_visible = true,
            "hide" => self.session.experience_visible = false,
            "a" | "/a" => self.say_experience_report(client, Some("/a")),
            "f" | "/f" => self.say_experience_report(client, Some("/f")),
            _ => Core::write_vtank(client, EXPERIENCE_SYNTAX),
        }
    }

    /// `TickGameInfoUpdate`, the frame's part: a check under way is
    /// stepped, and an answer that came in is handed over and said.
    pub(crate) fn tick_game_info_update(&mut self, client: &mut dyn TankClient) {
        if self.session.game_info_updater.is_running() {
            self.step_game_info_update(client);
        }
        if let Some(result) = self.session.game_info_updater.drain() {
            if let Some(database) = result.database {
                self.apply_game_info(database);
            }
            Core::write_vtank(client, &result.message);
        }
    }

    /// `TickGameInfoUpdate`, its start: a session in the world checks once,
    /// unless the last check is younger than the preference's interval.
    /// Starting reads the game database, so it waits for a tick with room
    /// for it (register UI-1). Whether a check started.
    pub(crate) fn start_game_info_check(&mut self, client: &mut dyn TankClient) -> bool {
        // The session counts as checked only once its own check has
        // started. One still running from the session before (a quick
        // relog) is let finish and handed over first, and this session asks
        // after it. A session with nothing to check with has nothing to say.
        if !self.session.game_info_checked_this_session
            && self
                .session
                .game_info_updater
                .can_update(client.stores().storage(Root::Profiles))
            && !self.session.game_info_updater.is_running()
        {
            let interval = i64::from(self.profiles.game_db_check_interval_hours()) * 3600;
            self.session.game_info_checked_this_session =
                self.start_game_info_update(client, interval).is_none();
            return self.session.game_info_checked_this_session;
        }
        false
    }

    /// A download that came in, one stage on.
    fn step_game_info_update(&mut self, client: &mut dyn TankClient) {
        let cell = RefCell::new(client);
        let mut profiles = OneStorage {
            client: &cell,
            root: Root::Profiles,
        };
        let mut state = OneStorage {
            client: &cell,
            root: Root::Plugin,
        };
        self.session
            .game_info_updater
            .step(&mut profiles, &mut state);
    }

    /// Starts a check: the reason it did not start, or `None`.
    fn start_game_info_update(
        &mut self,
        client: &mut dyn TankClient,
        skip_if_checked_within_seconds: i64,
    ) -> Option<String> {
        let now = client.clock().utc_unix_ms.div_euclid(1000);
        let cell = RefCell::new(client);
        let mut profiles = OneStorage {
            client: &cell,
            root: Root::Profiles,
        };
        let mut state = OneStorage {
            client: &cell,
            root: Root::Plugin,
        };
        let mut transport = ClientTransport {
            client: &cell,
            transport: self.session.game_info_transport,
        };
        self.session.game_info_updater.start_with_memo(
            &mut profiles,
            &mut state,
            Some(&mut transport),
            now,
            skip_if_checked_within_seconds,
            &mut self.game_info_memo,
        )
    }

    /// The client answered an HTTP request: the game database check's is
    /// checked and saved; whether it was that.
    pub(crate) fn on_http_reply(&mut self, client: &mut dyn TankClient, reply: &HttpReply) -> bool {
        if self.session.game_info_updater.waiting_handle() != Some(reply.handle) {
            return false;
        }
        let now = client.clock().utc_unix_ms.div_euclid(1000);
        // The database is read, checked and saved on the ticks that follow,
        // a stage a tick: two megabytes are more than one call may work.
        let transport = self.session.game_info_transport;
        self.session
            .game_info_updater
            .receive_reply(reply, &transport, now)
    }

    /// `/vt gamedb [update | interval [hours]]` (`HandleGameDbCommand`).
    pub(crate) fn game_db_command(&mut self, client: &mut dyn TankClient, arguments: &str) {
        let (verb, rest) = split_head(arguments.trim());
        match casing::to_lower_invariant(&verb).as_str() {
            "" => {
                let described = self.describe_game_info(client);
                Core::write_vtank(client, &described);
                self.write_next_game_info_check(client);
            }
            "update" => self.start_game_info_update_command(client),
            "interval" => self.game_db_interval_command(client, rest.trim()),
            _ => Core::write_vtank(client, GAME_DB_SYNTAX),
        }
    }

    /// `StartGameInfoUpdate`: `/vt gamedb update` and `/vt getdb`.
    pub(crate) fn start_game_info_update_command(&mut self, client: &mut dyn TankClient) {
        let line = self
            .start_game_info_update(client, 0)
            .unwrap_or_else(|| "Checking the game database for updates.".to_owned());
        Core::write_vtank(client, &line);
    }

    fn game_db_interval_command(&mut self, client: &mut dyn TankClient, value: &str) {
        if !value.is_empty() {
            match number::parse_i32(value, number::NumberStyles::INTEGER) {
                Some(hours) if hours >= 0 => {
                    self.profiles
                        .set_game_db_check_interval_hours(client.stores(), hours);
                }
                _ => {
                    Core::write_vtank(
                        client,
                        &format!(
                            "Syntax: /vt gamedb interval [0-{} hours]",
                            mosstank_stores::profile_store::MAXIMUM_GAME_DB_CHECK_INTERVAL_HOURS
                        ),
                    );
                    return;
                }
            }
        }
        self.write_next_game_info_check(client);
    }

    /// Writes [`Self::describe_next_game_info_check`]; a time out of .NET's
    /// range ends the command as the C#'s throw does.
    fn write_next_game_info_check(&mut self, client: &mut dyn TankClient) {
        match self.describe_next_game_info_check(client) {
            Ok(next) => Core::write_vtank(client, &next),
            Err(error) => super::commands::command_failed(client, &error),
        }
    }

    /// When the next login will check, and how that is decided
    /// (`DescribeNextGameInfoCheck`), or the message of what the C# throws
    /// for a kept time out of `DateTimeOffset`'s range.
    fn describe_next_game_info_check(
        &mut self,
        client: &mut dyn TankClient,
    ) -> Result<String, String> {
        let hours = self.profiles.game_db_check_interval_hours();
        if hours == 0 {
            return Ok(
                "Game database: checked at every login (/vt gamedb interval sets how often)."
                    .to_owned(),
            );
        }
        let every = format!(
            "every {hours}{}",
            if hours == 1 { " hour" } else { " hours" }
        );
        Ok(
            match game_info::read_last_check(client.stores().storage(Root::Plugin)) {
                Ok(Some(last_check)) => {
                    let next = game_info::next_check_after(last_check, i64::from(hours) * 3600)?;
                    format!(
                        "Game database: checked {every}; the next check is after {}.",
                        game_info::format_utc(next)
                    )
                }
                Ok(None) => format!("Game database: checked {every}; the next login checks."),
                Err(error) => {
                    client.looter().log_error(&format!(
                        "MossTank could not read the game database's last check: {error}"
                    ));
                    format!("Game database: checked {every}; the next login checks.")
                }
            },
        )
    }

    /// `DescribeGameInfo`.
    fn describe_game_info(&mut self, client: &mut dyn TankClient) -> String {
        let profiles = client.stores().storage(Root::Profiles);
        let file_exists = profiles.is_available()
            && profiles
                .read_text(mosstank_formats::gameinfo::FILE_NAME)
                .ok()
                .flatten()
                .is_some_and(|text| !casing::is_white_space_only(&text));
        let source = if file_exists {
            format!(
                "{} in the VTank profile folder",
                mosstank_formats::gameinfo::FILE_NAME
            )
        } else {
            format!(
                "no {} in the VTank profile folder; /vt gamedb update downloads it",
                mosstank_formats::gameinfo::FILE_NAME
            )
        };
        let database = &self.game_info;
        let version = database
            .version
            .map_or_else(|| "none".to_owned(), |number| number.to_string());
        let built = match database.last_update_time {
            Some(seconds) if seconds > 0 => game_info::format_date(seconds),
            _ => "none".to_owned(),
        };
        let running = if self.session.game_info_updater.is_running() {
            " An update is running."
        } else {
            ""
        };
        format!(
            "Game database: {source}. Loaded: version {version}, world data of {built}. \
             Ammunition {}, monster damage {}, species damage {}, species members {}, \
             immunities {}, heal kits {}, grenades {}, drain spells {}, martyr spells {}, \
             craft recipes {}.{running}",
            database.ammunition_options.len(),
            database.monster_damage_override_count(),
            database.species_damages.len(),
            database.species_member_count(),
            database.monster_immunity_count(),
            database.heal_kits.len(),
            database.grenade_options.len(),
            database.drain_spell_options.len(),
            database.martyr_spell_options.len(),
            database.crafts.recipes().len(),
        )
    }
}

/// One of the two storages over a client that the check's other storage
/// and its transport reach too, each in turn.
struct OneStorage<'a, 'b> {
    client: &'a RefCell<&'b mut dyn TankClient>,
    root: Root,
}

impl PluginStorage for OneStorage<'_, '_> {
    fn is_available(&mut self) -> bool {
        self.client
            .borrow_mut()
            .stores()
            .storage(self.root)
            .is_available()
    }

    fn root_path(&mut self) -> Option<String> {
        self.client
            .borrow_mut()
            .stores()
            .storage(self.root)
            .root_path()
    }

    fn read_text(&mut self, key: &str) -> Result<Option<String>, String> {
        self.client
            .borrow_mut()
            .stores()
            .storage(self.root)
            .read_text(key)
    }

    fn list(&mut self, prefix: &str) -> Result<Vec<String>, String> {
        self.client
            .borrow_mut()
            .stores()
            .storage(self.root)
            .list(prefix)
    }

    fn write_text(&mut self, key: &str, content: &str) -> Result<(), String> {
        self.client
            .borrow_mut()
            .stores()
            .storage(self.root)
            .write_text(key, content)
    }

    fn ensure_directory(&mut self, prefix: &str) -> Result<bool, String> {
        self.client
            .borrow_mut()
            .stores()
            .storage(self.root)
            .ensure_directory(prefix)
    }

    fn delete(&mut self, key: &str) -> Result<bool, String> {
        self.client
            .borrow_mut()
            .stores()
            .storage(self.root)
            .delete(key)
    }
}

impl TankCx<'_> {
    /// `ObserveMacroActivity`: every half second each part's state goes in
    /// the history when it changed.
    pub(crate) fn observe_macro_activity(
        &mut self,
        scheduler: &mosstank_meta::scheduler::MacroScheduler<TankFamily>,
        elapsed_seconds: f64,
    ) {
        let elapsed = elapsed_seconds.max(0.0);
        self.core.session.activity_elapsed += elapsed;
        if self.core.session.activity_elapsed < 0.5 {
            return;
        }
        self.core.session.activity_elapsed = 0.0;
        let available = self.client.rules().is_available();
        let running = self.core.combat.enabled();
        let macro_line = if !available {
            "Waiting for login.".to_owned()
        } else if !running {
            "Stopped.".to_owned()
        } else if scheduler.is_suspended() {
            format!(
                "Paused: {}",
                self.core
                    .reported_suspension
                    .as_deref()
                    .unwrap_or("waiting for an action to finish")
            )
        } else {
            "Running.".to_owned()
        };
        self.core.observe_activity("Macro", &macro_line);
        if !available || !running {
            return;
        }
        let rule = scheduler.last_executed_index().map_or_else(
            || "Waiting for work.".to_owned(),
            |index| scheduler.main_rules()[index].name(),
        );
        self.core.observe_activity("Rule", &rule);
        let navigation = self.core.navigation.status().to_owned();
        self.core.observe_activity("Navigation", &navigation);
        let meta = if self.meta.enabled() {
            format!("{} - {}", self.meta.current_state(), self.meta.status())
        } else {
            "Disabled.".to_owned()
        };
        self.core.observe_activity("Meta", &meta);
        let loot = self.core.loot.status.clone();
        self.core.observe_activity("Loot", &loot);
        let buffs = self.core.status.clone();
        self.core.observe_activity("Buffs", &buffs);
        let vitals = self.core.vital_status().to_owned();
        self.core.observe_activity("Vitals", &vitals);
        let item_mana = self.core.item_mana.status().to_owned();
        self.core.observe_activity("Item mana", &item_mana);
    }

    /// `ToggleDebugLogging`: the panel's button.
    pub(crate) fn toggle_debug_logging(&mut self) {
        if !self.stop_debug_logging() {
            self.start_debug_logging();
        }
    }

    /// `/vt debuglog [on/off]`: starts or stops the debug log as the
    /// button does, or says whether it is on. A second `on` leaves it as it
    /// is, so a login command run again does not log the history twice.
    pub(crate) fn debug_log_command(&mut self, arguments: &str) {
        let argument = casing::to_lower_invariant(arguments.trim());
        let on = self.core.debug_logging();
        let line = match (argument.as_str(), on) {
            ("", true) => format!("MossTank debug log: ON, writing to {DEBUG_LOG_LOCATION}"),
            ("", false) => format!(
                "MossTank debug log: off; /vt debuglog on writes it to {DEBUG_LOG_LOCATION}"
            ),
            ("on", true) => format!("MossTank debug log is already on: {DEBUG_LOG_LOCATION}"),
            ("on", false) => {
                // Starting says where it writes.
                self.start_debug_logging();
                return;
            }
            ("off", true) => {
                self.stop_debug_logging();
                "MossTank debug log stopped.".to_owned()
            }
            ("off", false) => "MossTank debug log is already off.".to_owned(),
            _ => DEBUG_LOG_SYNTAX.to_owned(),
        };
        Core::write_vtank(self.client, &line);
    }

    /// Stops the debug log: its last line, then everything still pending,
    /// goes to the host's log. False when it was not on.
    fn stop_debug_logging(&mut self) -> bool {
        if !self.core.debug_logging() {
            return false;
        }
        self.core
            .session
            .history
            .borrow_mut()
            .write_debug("Logging stopped.");
        self.core.flush_debug_log(self.client);
        self.core.session.history.borrow_mut().debug_log = None;
        true
    }

    /// Starts the debug log: a header naming the plugin and the character,
    /// the history so far, then each new line. False when it was already
    /// on, which leaves it as it is.
    fn start_debug_logging(&mut self) -> bool {
        if self.core.debug_logging() {
            return false;
        }
        let character = self.client.rules().character();
        {
            let mut history = self.core.session.history.borrow_mut();
            history.debug_log = Some(Vec::new());
            history.write_debug(&format!(
                "MossTank {}; character={}; world={}",
                crate::VERSION,
                character.name,
                character.world
            ));
            let lines = history.history.lines();
            for line in lines.iter() {
                history.write_debug(line);
            }
        }
        self.core.flush_debug_log(self.client);
        super::post_chat(
            self.client.rules(),
            &format!("MossTank debug log: {DEBUG_LOG_LOCATION}"),
        );
        true
    }
}

impl Core {
    /// `VitalStatus`: the helper's status while the character's own vitals
    /// are idle.
    pub(crate) fn vital_status(&self) -> &str {
        if self.vital_recharge.status() == mosstank_buffs::recharge_controller::IDLE_STATUS {
            self.vital_helper_recharge.status()
        } else {
            self.vital_recharge.status()
        }
    }

    /// The session ends: the next one checks the game database again, as a
    /// new login does in the reference client.
    pub(crate) fn end_session_records(&mut self) {
        self.session.game_info_checked_this_session = false;
        // The next character in the world starts the meters over, as a
        // login does for VirindiReporter.
        self.session.experience.restart();
    }

    /// The plugin stops (`Dispose`, the session's part): the debug log's
    /// last lines are logged and it closes, the kill statistics close their
    /// segment, and the game database check stops for good.
    pub(crate) fn dispose_session_records(&mut self, client: &mut dyn TankClient) {
        self.flush_debug_log(client);
        self.session.history.borrow_mut().debug_log = None;
        let clock = Rc::clone(&self.clock);
        self.session
            .kill_statistics
            .dispose(&mut KillHost(client), &*clock);
        if let Some(handle) = self.session.game_info_updater.dispose() {
            client.net_close(handle);
        }
    }

    /// The client's notifications the kill statistics follow.
    pub(crate) fn kill_statistics_event(
        &mut self,
        client: &mut dyn TankClient,
        event: &ac_plugin_abi::Event,
    ) {
        use ac_plugin_abi::Event;
        let clock = Rc::clone(&self.clock);
        let recorder = &mut self.session.kill_statistics;
        let mut host = KillHost(client);
        match event {
            Event::ChatReceived(line) => recorder.on_chat(
                &mut host,
                &*clock,
                line.sequence,
                &line.text,
                line.log_text_type,
            ),
            Event::Logoff => recorder.on_logoff(&mut host, &*clock),
            Event::LoginComplete => recorder.on_login_complete(&mut host, &*clock),
            _ => {}
        }
    }
}

impl Tank {
    /// The action history's lines, oldest first; the same lines until the
    /// next change (`ActionHistoryLines`).
    #[must_use]
    pub fn action_history_lines(&self) -> Rc<[String]> {
        self.core.session.history.borrow().history.lines()
    }

    /// The first line's absolute position (`ActionHistoryFirstIndex`).
    #[must_use]
    pub fn action_history_first_index(&self) -> usize {
        self.core.session.history.borrow().history.first_index()
    }

    /// Whether the history window is open (`ActionHistoryVisible`).
    #[must_use]
    pub fn action_history_visible(&self) -> bool {
        self.core.session.action_history_visible
    }

    /// Opens the history window (`ShowActionHistory`).
    pub fn show_action_history(&mut self) {
        self.core.session.action_history_visible = true;
    }

    /// Closes it (`HideActionHistory`).
    pub fn hide_action_history(&mut self) {
        self.core.session.action_history_visible = false;
    }

    /// Empties the history (`ClearActionHistory`).
    pub fn clear_action_history(&mut self) {
        self.core.session.history.borrow_mut().history.clear();
    }

    /// The fight's status line (`CombatStatus`).
    #[must_use]
    pub fn combat_status(&self) -> &str {
        self.core.combat.status()
    }

    /// `Debug log: off` or `Debug log: ON`.
    #[must_use]
    pub fn debug_log_button_text(&self) -> &'static str {
        self.core.debug_log_button_text()
    }

    /// Where the debug log is written (`DebugLogLocation`).
    #[must_use]
    pub fn debug_log_location(&self) -> &'static str {
        self.core.debug_log_location()
    }

    /// Starts or stops the debug log (`ToggleDebugLog`).
    pub fn toggle_debug_log(&mut self, client: &mut dyn TankClient) {
        self.begin_call(client);
        let (mut cx, _) = self.cx(client);
        cx.toggle_debug_logging();
        cx.core.write_out(cx.client);
        self.end_call(client);
    }

    /// The database each of its readers is using now: the shell's, the
    /// fight's, the monster facts' and crafting's (`GameInfoReadersForTest`).
    #[must_use]
    pub fn game_info_readers(&self) -> [&mosstank_formats::gameinfo::VtankGameInfoDatabase; 4] {
        [
            &self.core.game_info,
            self.core.combat.game_info(),
            self.core.settings.combat.monster_facts.database(),
            self.core.crafting.game_info(),
        ]
    }

    /// Whether the heal kit table names `kit` (`HealKitsForTest`).
    #[must_use]
    pub fn has_heal_kit(&self, kit: &str) -> bool {
        self.core.settings.combat.heal_kits.contains_key(kit)
    }

    /// Whether a game database check is under way or not yet handed over
    /// (`GameInfoUpdatePendingForTest` is not null).
    #[must_use]
    pub fn game_info_update_running(&self) -> bool {
        self.core.session.game_info_updater.is_running()
    }

    /// The request the game database check is waiting on.
    #[must_use]
    pub fn game_info_request(&self) -> Option<u32> {
        self.core.session.game_info_updater.waiting_handle()
    }
}
