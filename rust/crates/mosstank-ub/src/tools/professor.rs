//! `/ub professor <creature|item|life|war|void> <level>` and
//! `/ub professor cancel` (UtilityBelt's `Professors`): asks the nearest
//! spell professor of a school to teach a level of its spells.
//!
//! The command finds the nearest non-player character named
//! `Professor of <School> Magic` and queues `level <n>` for it. While
//! anything is queued, every frame the request at the front is told to the
//! professor by its object id, again every 15 seconds until it is answered.
//! The professor's "I'm afraid you're lacking in funds." or "I'm afraid you
//! are not skilled enough" tell, or a "You hand over " line, ends it and
//! the next request starts; one left unanswered for `Spells.Timeout`
//! seconds (600) is given up with "Professor command timed out". The
//! professor's yes/no question that begins "I can teach you" is answered
//! yes. When the queue is empty the tool says "Finished" and stops;
//! `cancel` empties it and stops.
//!
//! Its lines carry the tool's name in UtilityBelt, "Spells" (the settings
//! section its timeout is kept under).
//!
//! Where this differs from UtilityBelt (register UB-16): it does not echo
//! every chat line it reads while it runs, and `cancel` drops the request
//! under way as well as the queue. A school with no professor in sight
//! says so and queues nothing, as UtilityBelt ends up doing.

use std::collections::VecDeque;
use std::sync::LazyLock;

use ac_plugin_abi::world::{Confirmation, ObjectClass};
use mosstank_meta::chat::compose_line;
use openac_plugin_compat::regex::{DotNetRegex, RegexOptions};

use crate::chat::{self, tools};
use crate::commands::UbCall;
use crate::search;

/// The setting that holds how long one request may go unanswered, in
/// seconds.
pub const TIMEOUT_SETTING: &str = "Spells.Timeout";

/// How long a request waits for an answer before it is told again, in
/// seconds.
pub const RETELL_SECONDS: f64 = 15.0;

/// Who a professor may be.
const PROFESSOR_CLASSES: [ObjectClass; 1] = [ObjectClass::Npc];

/// The confirmation type of a plain yes/no question.
const YES_NO_CONFIRMATION_TYPE: i32 = 7;

/// The text class a tell arrives in.
const TELL_LOG_TEXT_TYPE: u32 = 3;

/// The text class a "You hand over" line arrives in.
const BROADCAST_LOG_TEXT_TYPE: u32 = 0;

/// The professor's answer when the character cannot pay.
const LACKING_FUNDS: &str = "tells you, \"I'm afraid you're lacking in funds.\"";
/// The professor's answer when the character's skill is too low.
const NOT_SKILLED: &str = "tells you, \"I'm afraid you are not skilled enough";
/// The line the server sends when the lesson is paid for.
const HAND_OVER: &str = "You hand over ";
/// How the professor's offer begins.
const TEACH_OFFER: &str = "I can teach you";

/// The command's arguments, as UtilityBelt matches them (letter case
/// ignored).
static COMMAND: LazyLock<DotNetRegex> = LazyLock::new(|| {
    DotNetRegex::new(
        r"^(?<verb>(cancel|creature|item|life|war|void)) *(?<level>\d)?$",
        RegexOptions::IGNORE_CASE | RegexOptions::CULTURE_INVARIANT,
    )
    .expect("a fixed pattern the kit reproduces")
});

/// One request: what to tell which professor, and when it began.
#[derive(Debug, Clone, PartialEq)]
struct ProfessorRequest {
    object_id: u32,
    command: String,
    started_at: f64,
}

/// The professor tool.
#[derive(Debug, Default)]
pub struct ProfessorController {
    queue: VecDeque<ProfessorRequest>,
    current: Option<ProfessorRequest>,
    running: bool,
    /// Seconds counted by the frames since the tool was made.
    clock: f64,
    /// When the request under way was last told; `None` tells it at once.
    last_tell: Option<f64>,
    /// The last chat line read.
    chat_sequence: u64,
}

impl ProfessorController {
    /// Nothing queued.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether requests are being worked through.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// How many requests wait behind the one under way.
    #[must_use]
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// `/ub professor <school> <level>` or `/ub professor cancel`.
    pub fn command(&mut self, call: &mut UbCall<'_>, arguments: &str) {
        let found = COMMAND.find(arguments.trim()).ok().flatten();
        let Some(found) = found else {
            call.write_ub_bad_syntax("professor");
            return;
        };
        let verb = found.group("verb").value.to_owned();
        // UtilityBelt compares the word itself, letter case and all.
        if verb == "cancel" {
            self.queue.clear();
            self.current = None;
            self.last_tell = None;
            self.stop(call);
            return;
        }

        let mut letters = verb.chars();
        let school: String = letters
            .next()
            .map(|first| first.to_ascii_uppercase())
            .into_iter()
            .chain(letters)
            .collect();
        let name = format!("Professor of {school} Magic");
        let Some(professor) = search::try_find_nearest(call.host, &name, false, &PROFESSOR_CLASSES)
        else {
            call.post_ub(&chat::tool_error(
                tools::SPELLS,
                &format!("Unable to find object with name: {name}"),
            ));
            return;
        };

        self.queue.push_back(ProfessorRequest {
            object_id: professor.object_id,
            command: format!("level {}", found.group("level").value),
            started_at: 0.0,
        });

        if !self.running {
            self.chat_sequence = latest_chat_sequence(call);
            self.running = true;
            self.step(call);
        }
    }

    /// One frame: the chat lines since the last look, then the request
    /// under way.
    pub fn tick(&mut self, call: &mut UbCall<'_>, elapsed_seconds: f64) {
        if !self.running {
            return;
        }
        self.clock += elapsed_seconds.max(0.0);
        self.observe_chat(call);
        if self.running {
            self.step(call);
        }
    }

    /// The server asks a yes/no question: the professor's offer is taken.
    pub fn on_confirmation(&mut self, call: &mut UbCall<'_>, confirmation: &Confirmation) {
        if self.running
            && confirmation.kind == YES_NO_CONFIRMATION_TYPE
            && confirmation.text.starts_with(TEACH_OFFER)
        {
            call.host.answer_dialog(confirmation.context_id, true);
        }
    }

    /// Drops everything without a word: the session it ran in is gone.
    pub fn reset(&mut self) {
        self.queue.clear();
        self.current = None;
        self.running = false;
        self.last_tell = None;
    }

    /// The request under way: started, given up when it has waited too
    /// long, and told again when it has gone unanswered for 15 seconds.
    fn step(&mut self, call: &mut UbCall<'_>) {
        if self.current.is_none() && !self.dequeue_next(call) {
            return;
        }
        let timeout = f64::from(call.settings.value(TIMEOUT_SETTING).as_int32());
        let started_at = self
            .current
            .as_ref()
            .map_or(0.0, |request| request.started_at);
        if self.clock - started_at > timeout {
            call.post_ub(&chat::tool_error(
                tools::SPELLS,
                "Professor command timed out",
            ));
            if !self.dequeue_next(call) {
                return;
            }
        }
        if self
            .last_tell
            .is_none_or(|told| self.clock - told > RETELL_SECONDS)
        {
            self.last_tell = Some(self.clock);
            let Some(request) = self.current.clone() else {
                return;
            };
            // A tell the client did not send is tried again on the same
            // 15-second beat; only the debug line says which it was.
            if call
                .host
                .chat_tell_object(request.object_id, &request.command)
            {
                call.write_ub_debug(&format!(
                    "Sending tell to {:08X}, {}.  Will try again in 15 seconds if no response. `/ub professor cancel` to cancel",
                    request.object_id, request.command
                ));
            } else {
                call.write_ub_debug(&format!(
                    "Could not send tell to {:08X}, {}.  Will try again in 15 seconds. `/ub professor cancel` to cancel",
                    request.object_id, request.command
                ));
            }
        }
    }

    /// Reads the lines sent since the last look for an answer that ends
    /// the request under way. Once the queue runs out the tool stops
    /// listening, so the rest of the batch is not read.
    fn observe_chat(&mut self, call: &mut UbCall<'_>) {
        // Who the character is, read once a batch and only for a batch
        // that has lines in it.
        let mut own: Option<(u32, String)> = None;
        for message in call.host.chat_captured(self.chat_sequence) {
            self.chat_sequence = self.chat_sequence.max(message.sequence);
            let (own_id, own_name) = own.get_or_insert_with(|| {
                call.host
                    .character()
                    .map(|character| (character.id, character.name))
                    .unwrap_or_default()
            });
            let line = compose_line(&message, *own_id, own_name);
            let answered = match message.log_text_type {
                TELL_LOG_TEXT_TYPE => line.contains(LACKING_FUNDS) || line.contains(NOT_SKILLED),
                BROADCAST_LOG_TEXT_TYPE => line.starts_with(HAND_OVER),
                _ => false,
            };
            if answered && !self.dequeue_next(call) {
                break;
            }
        }
    }

    /// Starts the next request; with none left, stops and says so. False
    /// when there was none.
    fn dequeue_next(&mut self, call: &mut UbCall<'_>) -> bool {
        self.last_tell = None;
        let Some(mut request) = self.queue.pop_front() else {
            self.current = None;
            self.stop(call);
            return false;
        };
        request.started_at = self.clock;
        self.current = Some(request);
        true
    }

    /// Stops listening, saying "Finished", when it was running.
    fn stop(&mut self, call: &mut UbCall<'_>) {
        if self.running {
            self.running = false;
            call.post_ub(&chat::tool(tools::SPELLS, "Finished"));
        }
    }
}

/// The newest chat line's number: lines up to it were sent before the
/// tool started listening.
fn latest_chat_sequence(call: &mut UbCall<'_>) -> u64 {
    call.host
        .chat_captured(0)
        .iter()
        .map(|message| message.sequence)
        .max()
        .unwrap_or(0)
}
