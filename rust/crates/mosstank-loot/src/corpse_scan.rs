//! The looter's corpse half (`Looting.CorpseScan.cs`): which corpses the
//! client knows of, which of them may be looted at all, which one the next
//! pass picks, and how a corpse is remembered -- refused, unopenable,
//! finished -- until it is forgotten again.

use std::sync::OnceLock;

use ac_plugin_abi::world::Position;
use mosstank_automation::locks::ActionLockKind;
use mosstank_dotnet::text::{casing, ordinal};
use openac_plugin_compat::regex::{DotNetRegex, RegexOptions};

use crate::controller::{DENIAL_SKIP_SECONDS, LootController, clamp, whole};
use crate::host::{LootCorpse, LootHost};
use mosstank_automation::heading;
use mosstank_combat::mover::{STUCK_PROGRESS_METERS, STUCK_SECONDS};

/// The radius the open step picks within -- arm's reach, a little over five
/// metres. Outside it the corpse is the approach step's business.
pub const CORPSE_OPEN_RANGE_METERS: f64 = 240.0 / 48.0;

/// How far the character must be from where a corpse out of reach was set
/// aside before it is tried again, metres: far enough to be on another side
/// of what stood in the way (MossTank register LOOT-8).
pub const UNREACHABLE_RETRY_METERS: f64 = 10.0;

/// How long a corpse handed to the client's pathing waits for the corpse
/// walk to take it up before it is set aside, seconds: the corpse walk's
/// rule may not get the pass (navigation off, a lock held).
pub const CLIENT_WALK_UNHELD_SECONDS: f64 = 3.0;

/// How many of the client's walks to a corpse may end short of it (stopped
/// by somebody else, the player moved the character, a later walk replaced
/// it; never portal space) before the corpse is set aside for the blacklist period (MossTank
/// register LOOT-8).
pub const CLIENT_WALK_TRIES: u32 = 2;

/// A corpse a walk could not get to, handed to the client's own pathing:
/// the corpse walk asks the client for a route around what stood in the
/// way (MossTank register LOOT-8).
#[derive(Debug, Clone)]
pub(crate) struct ClientWalkHandover {
    /// The corpse.
    pub(crate) corpse_id: u32,
    /// Why the walk was handed over; empty when every walk is the
    /// client's.
    pub(crate) reason: String,
    /// When the corpse walk last held it, on the controller's clock.
    pub(crate) held_at: f64,
    /// Which hand-over this is: a number that grows with each.
    pub(crate) handover: u64,
}

/// The walk an open makes to its corpse while the use is unanswered.
#[derive(Debug, Clone)]
pub(crate) struct OpenWalk {
    /// The corpse opened.
    pub(crate) corpse_id: u32,
    /// Where it lies.
    pub(crate) corpse_position: Position,
    /// The item-use answer the client had given when it was opened.
    pub(crate) completion_revision: i64,
    /// The nearest the character has come to it, metres.
    pub(crate) closest_meters: f64,
    /// When it came that near, on the controller's clock.
    pub(crate) closest_at: f64,
    /// The client has shown the character moving since the open: a walk
    /// is under way. Until then nothing is timed, so a corpse in reach
    /// (opened without a walk) is never set aside however late the server
    /// answers.
    pub(crate) under_way: bool,
}

/// The margin the reference adds to the approach range when it asks
/// whether an undescribed corpse is close enough to hold the walks off: ten
/// metres.
pub const CORPSE_ID_WAIT_MARGIN_METERS: f64 = 240.0 / 24.0;

/// How long before the announcement a corpse may have appeared and still
/// be the one it is about.
pub const RARE_ANNOUNCEMENT_LEAD_SECONDS: f64 = 5.0;

/// How long an announcement keeps new corpses worth describing.
pub const RARE_ANNOUNCEMENT_WINDOW_SECONDS: f64 = 30.0;

/// Why a described corpse is left alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CorpseSkip {
    /// Past the corpse approach range, and past arm's reach.
    OutOfRange,
    /// Rare-only looting is on and the corpse holds no rare.
    NotRare,
    /// Its description names no killer.
    NoKiller,
    /// A rare somebody else killed.
    OthersRare,
    /// A fellow's kill, with fellows' corpses off.
    FellowsKill,
    /// A fellow's kill, with the fellowship not sharing loot: looted once
    /// it is old enough.
    FellowsKillTooNew,
    /// Another player's kill, with other players' corpses off.
    OthersKill,
    /// Another player's kill: looted once it is old enough.
    OthersKillTooNew,
}

/// How long another player's corpse lies before anyone may loot it,
/// seconds.
const OTHERS_CORPSE_AGE_SECONDS: f64 = 100.0;

/// How many times a corpse may fail to answer for itself before the looter
/// stops asking.
const CORPSE_DESCRIPTION_ATTEMPT_LIMIT: i32 = 3;

fn pattern(cell: &'static OnceLock<DotNetRegex>, source: &str) -> &'static DotNetRegex {
    cell.get_or_init(|| DotNetRegex::new(source, RegexOptions::NONE).expect("the pattern compiles"))
}

fn rare_discovered() -> &'static DotNetRegex {
    static CELL: OnceLock<DotNetRegex> = OnceLock::new();
    pattern(
        &CELL,
        r"^(?<finder>[^\r\n]+?) has discovered the (?<item>[^\r\n]+)!$",
    )
}

fn corpse_already_in_use() -> &'static DotNetRegex {
    static CELL: OnceLock<DotNetRegex> = OnceLock::new();
    pattern(
        &CELL,
        r"The (Corpse)|(Treasure) of ([a-zA-Z\ \-\']*) is already in use by someone else!",
    )
}

fn no_right_to_loot() -> &'static DotNetRegex {
    static CELL: OnceLock<DotNetRegex> = OnceLock::new();
    pattern(
        &CELL,
        r"You do not yet have the right to loot the (Corpse)|(Treasure) of .*",
    )
}

#[cfg(test)]
fn killed_by_description() -> &'static DotNetRegex {
    static CELL: OnceLock<DotNetRegex> = OnceLock::new();
    pattern(&CELL, r"(?:Killed by )([a-zA-Z\ \-\']*)(?:\..*)")
}

/// A kill description that goes on to say the corpse generated something:
/// "Killed by Name. This corpse generated a rare item!".
#[cfg(test)]
fn rare_kill_description() -> &'static DotNetRegex {
    static CELL: OnceLock<DotNetRegex> = OnceLock::new();
    pattern(
        &CELL,
        r"(?:Killed by )([a-zA-Z\ \-\']*)(?:\..*)([gG]enerated)(?:.*)",
    )
}

/// A pet's name, "<Owner>'s <pet>", read on a killer.
#[cfg(test)]
fn possessive_killer() -> &'static DotNetRegex {
    static CELL: OnceLock<DotNetRegex> = OnceLock::new();
    pattern(&CELL, r"([a-zA-Z\ \-\']*)'s ([^']*)")
}

fn is_match(regex: &DotNetRegex, text: &str) -> bool {
    regex.is_match(text).unwrap_or(false)
}

/// The killer a corpse's long description names, empty when it names none.
#[must_use]
pub fn killer_name(description: &str) -> String {
    if casing::is_white_space_only(description) {
        return String::new();
    }
    killed_by_at_start(description)
        .map(str::to_owned)
        .unwrap_or_default()
}

/// The owner a pet killer names. The server names a pet after its owner,
/// "<Owner>'s <pet>", so a pet's kill reads "Killed by <Owner>'s <pet>.".
/// The possessive pattern (`([a-zA-Z\ \-\']*)'s ([^']*)`) read by hand on
/// the killer: the owner is everything before the last "'s "; none when
/// the killer has no "'s " or names no one before it.
#[must_use]
pub fn pet_owner_name(killer: &str) -> Option<&str> {
    let at = killer.rfind(POSSESSIVE)?;
    let owner = &killer[..at];
    (!owner.is_empty()).then_some(owner)
}

/// Between a pet's owner and the pet's own name.
const POSSESSIVE: &str = "'s ";

/// Whether a kill by `killer` is `name`'s: `name` killed it, or a pet named
/// after `name` did. The server writes a killer's name, and so a pet
/// owner's, without the plus sign an admin character carries, so `name`'s
/// own plus is not part of the comparison.
#[must_use]
pub fn is_kill_credited_to(killer: &str, name: &str) -> bool {
    let name = name.trim_start_matches('+');
    !killer.is_empty()
        && !name.is_empty()
        && (ordinal::equals_ignore_case(killer, name)
            || pet_owner_name(killer).is_some_and(|owner| ordinal::equals_ignore_case(owner, name)))
}

/// A corpse is rare when the host flags it so, or when its description
/// names its killer and then says it generated something.
#[must_use]
pub fn is_rare(corpse: &LootCorpse) -> bool {
    if corpse.is_generated_rare {
        return true;
    }
    let description = corpse.long_description.as_str();
    killed_by_at_start(description).is_some() && names_a_generated_kill(description)
}

// The two kill patterns, read by hand: run on every corpse about on every
// pass, the regular expressions cost the plugin more than a busy town's
// corpses leave room for. The tests hold them to the patterns.

/// Where a description says who killed it.
const KILLED_BY: &str = "Killed by ";

/// How many bytes at the start of `text` a name may have
/// (`[a-zA-Z\ \-\']*`).
fn name_run(text: &str) -> usize {
    text.bytes()
        .take_while(|byte| byte.is_ascii_alphabetic() || matches!(byte, b' ' | b'-' | b'\''))
        .count()
}

/// The killer, when the kill pattern (`(?:Killed by )([a-zA-Z\ \-\']*)(?:\..*)`)
/// matches at the description's start: the name runs as far as name
/// characters go, and a full stop follows it.
fn killed_by_at_start(description: &str) -> Option<&str> {
    let rest = description.strip_prefix(KILLED_BY)?;
    let run = name_run(rest);
    (rest.as_bytes().get(run) == Some(&b'.')).then(|| &rest[..run])
}

/// Whether the rare kill pattern
/// (`(?:Killed by )([a-zA-Z\ \-\']*)(?:\..*)([gG]enerated)(?:.*)`) matches
/// anywhere: a kill naming its killer, then on the same line `generated`.
fn names_a_generated_kill(description: &str) -> bool {
    description.match_indices(KILLED_BY).any(|(at, _)| {
        let rest = &description[at + KILLED_BY.len()..];
        let run = name_run(rest);
        if rest.as_bytes().get(run) != Some(&b'.') {
            return false;
        }
        let line = rest[run + 1..].split('\n').next().unwrap_or("");
        line.match_indices("enerated")
            .any(|(word, _)| word > 0 && matches!(line.as_bytes()[word - 1], b'g' | b'G'))
    })
}

/// Has the server answered this corpse's description request, with the
/// description or without one?
#[must_use]
pub fn is_description_answered(corpse: &LootCorpse) -> bool {
    corpse.is_identified || corpse.is_appraisal_answered
}

/// How far round, in degrees, the character would have to turn to face the
/// corpse; a corpse with no place answers a number no real corpse can beat.
fn heading_offset_to(own: &Position, corpse: &LootCorpse) -> f64 {
    let Some(position) = &corpse.position else {
        return 99999.0;
    };
    f64::from(
        heading::signed_heading_delta(own.heading_degrees, heading::desired_heading(own, position))
            .abs(),
    )
}

impl LootController {
    /// A finished corpse is closed with a second use, which waits for the
    /// item channel to be free; a refused one is tried again next pass.
    pub(crate) fn close_finished_corpse(
        &mut self,
        host: &mut dyn LootHost,
        corpse_id: u32,
        can_act: bool,
    ) -> bool {
        if corpse_id == 0 {
            return false;
        }
        if !can_act
            || !host.items_available()
            || !host.loot_available()
            || self.item_slot_held(host)
        {
            "Waiting to close corpse…".clone_into(&mut self.status);
            return true;
        }
        self.status = if host.loot_close(corpse_id).accepted() {
            "Corpse complete.".to_owned()
        } else {
            "Waiting to close corpse…".to_owned()
        };
        true
    }

    /// Drops the three slots an open took, the moment the container it was
    /// waiting for is actually open; runs on the host's frame. True when
    /// the slots were released this frame.
    pub fn observe_corpse_opened(&mut self, host: &mut dyn LootHost) -> bool {
        let Some(locks) = self.action_locks.clone() else {
            return false;
        };
        if !locks
            .borrow_mut()
            .is_locked(ActionLockKind::CorpseOpenAttempt)
            || self.active_corpse == 0
            || !host.is_available()
        {
            return false;
        }
        if !host.loot_available() || host.current_container_id() != self.active_corpse {
            return false;
        }
        let mut locks = locks.borrow_mut();
        locks.release(ActionLockKind::CorpseOpenAttempt);
        locks.release(ActionLockKind::Navigation);
        locks.release(ActionLockKind::ItemUse);
        true
    }

    pub(crate) fn is_own_death_corpse(&self, host: &mut dyn LootHost, corpse: &LootCorpse) -> bool {
        let character = host.character().name;
        !character.is_empty() && corpse.name == format!("Corpse of {character}")
    }

    /// The corpse the approach step walks at: the nearest one it may loot
    /// inside the approach range. It is the same pick the open step makes,
    /// with the other metric and the other radius.
    pub fn try_select_approach_corpse(
        &mut self,
        host: &mut dyn LootHost,
        range_meters: f64,
    ) -> Option<LootCorpse> {
        if !self.settings.profile_active || !self.settings.enabled || !host.is_available() {
            return None;
        }
        if !host.loot_available() {
            return None;
        }
        if self.settings.rules.is_empty()
            && casing::is_white_space_only(&self.settings.external_classifier_id)
        {
            return None;
        }
        self.release_corpses_reachable_again(&host.position());
        let known = host.loot_corpses(f32::MAX);
        self.select_corpse(host, &known, range_meters, false, true)
    }

    /// Whether the open step still has known work while its paced scan is
    /// waiting.
    pub fn has_eligible_corpse_in_open_range(&mut self, host: &mut dyn LootHost) -> bool {
        if !self.settings.profile_active || !self.settings.enabled || !host.is_available() {
            return false;
        }
        if !host.loot_available() {
            return false;
        }
        let known = host.loot_corpses(f32::MAX);
        self.select_corpse(host, &known, CORPSE_OPEN_RANGE_METERS, true, false)
            .is_some()
    }

    /// Whether a corpse whose description has not arrived lies within
    /// `range_meters`: the reference's "a corpse id request is pending".
    pub fn has_corpse_awaiting_description_within(
        &mut self,
        host: &mut dyn LootHost,
        range_meters: f64,
    ) -> bool {
        if !self.can_process_loot(host) || !self.rare_window_open_or_not_rare_only() {
            return false;
        }
        if !host.loot_available() {
            return false;
        }
        for corpse in host.loot_corpses(f32::MAX) {
            let distance = f64::from(corpse.distance);
            if !is_description_answered(&corpse)
                && self.wants_description(host, &corpse)
                && (distance <= range_meters
                    || (self.settings.walk_to_own_rare_corpses
                        && distance <= crate::RARE_CORPSE_REACH_METERS
                        && self.appeared_with_own_rare_announcement(&corpse)))
                && !self.completed_corpses.contains_key(&corpse.object_id)
                && !self.is_corpse_denied(corpse.object_id)
                && !self.is_corpse_blacklisted(corpse.object_id)
            {
                return true;
            }
        }
        false
    }

    /// The corpse pick. Any rare corpse beats any non-rare one whatever the
    /// running best. The walk ranks by distance; the open ranks by how far
    /// round the character would have to turn to face it. The walk's pick
    /// alone (`own_rare_reach`) lets this character's own rare through out
    /// to the rare reach.
    pub(crate) fn select_corpse(
        &mut self,
        host: &mut dyn LootHost,
        corpses: &[LootCorpse],
        range_meters: f64,
        by_heading: bool,
        own_rare_reach: bool,
    ) -> Option<LootCorpse> {
        let own = host.position();
        let mut selected: Option<&LootCorpse> = None;
        let mut best = f64::MAX;
        let mut rare_picked = false;
        for corpse in corpses {
            let reach = if own_rare_reach {
                self.approach_reach_for(host, corpse, range_meters)
            } else {
                range_meters
            };
            if f64::from(corpse.distance) > reach
                || self.completed_corpses.contains_key(&corpse.object_id)
                || self.is_corpse_denied(corpse.object_id)
                || self.is_corpse_blacklisted(corpse.object_id)
                || self.client_walk_corpse() == corpse.object_id
                || !corpse.is_identified
                || !self.can_loot(host, corpse)
            {
                continue;
            }
            let metric = if by_heading {
                heading_offset_to(&own, corpse)
            } else {
                f64::from(corpse.distance)
            };
            let rare = is_rare(corpse);
            if rare && !rare_picked {
                rare_picked = true;
                best = metric;
                selected = Some(corpse);
            } else if (rare || !rare_picked) && metric < best {
                best = metric;
                selected = Some(corpse);
            }
        }
        selected.cloned()
    }

    /// The newest chat line's sequence the host still holds; zero when it
    /// holds none.
    pub(crate) fn latest_chat_sequence(host: &mut dyn LootHost) -> u64 {
        host.chat_messages(0)
            .iter()
            .map(|message| message.sequence)
            .max()
            .unwrap_or(0)
    }

    /// The chat since the last read: a rare announcement opens the window
    /// in which new corpses are the rare's.
    pub(crate) fn observe_chat(&mut self, host: &mut dyn LootHost) {
        for message in host.chat_messages(self.chat_sequence) {
            if message.sequence > self.chat_sequence {
                self.chat_sequence = message.sequence;
            }
            self.observe_rare_announcement(host, &message.text);
        }
    }

    /// A status-line notice from the server. It refuses a corpse someone
    /// else owns or has open with one (never a chat line); the corpse is
    /// then skipped for ten seconds.
    pub fn observe_status_text(&mut self, text: &str) {
        // Always the corpse the last pick chose, never the one that happens
        // to be open -- that is what the refusal is an answer to.
        let denied = self.selected_corpse;
        if denied == 0
            || (!is_match(corpse_already_in_use(), text) && !is_match(no_right_to_loot(), text))
        {
            return;
        }
        self.corpse_denied_at.insert(denied, self.lifetime);
        self.write_log(&format!(
            "LootCorpse: 0x{denied:08X} refused, skipping it for {} seconds",
            whole(DENIAL_SKIP_SECONDS)
        ));
        if self.active_corpse == denied {
            self.active_corpse = 0;
            self.active_corpse_saw_contents = false;
            self.active_corpse_is_own_death = false;
            self.state_age = 0.0;
        }
    }

    /// "Name has discovered the Item!": when the name is this character's,
    /// the corpses that appeared around then are the rare's. Listened for
    /// only with rare-only looting or the own-rare walk on.
    fn observe_rare_announcement(&mut self, host: &mut dyn LootHost, text: &str) {
        if !self.settings.loot_only_rare_corpses && !self.settings.walk_to_own_rare_corpses {
            return;
        }
        let Ok(Some(found)) = rare_discovered().find(text) else {
            return;
        };
        let finder = found.group("finder").value.to_owned();
        let item = found.group("item").value.to_owned();
        let name = host.character().name;
        let character = name.trim_start_matches('+');
        if character.is_empty()
            || !ordinal::equals_ignore_case(finder.trim_start_matches('+'), character)
        {
            return;
        }
        self.rare_announced_at = self.lifetime;
        let line = if self.settings.loot_only_rare_corpses {
            format!("LootCorpse: rare announced ({item}); describing new corpses")
        } else {
            format!("LootCorpse: rare announced ({item})")
        };
        self.write_log(&line);
    }

    /// Whether this corpse is worth a description request: with rare-only
    /// looting on, only corpses that appeared around this character's own
    /// rare announcement are, and this character's own death corpse.
    pub(crate) fn wants_description(&self, host: &mut dyn LootHost, corpse: &LootCorpse) -> bool {
        !self.settings.loot_only_rare_corpses
            || self.appeared_with_own_rare_announcement(corpse)
            || self.wants_own_death_corpse(host, corpse)
    }

    /// The option is on and this is this character's own death corpse: it
    /// is described and looted whatever else the loot settings say.
    pub(crate) fn wants_own_death_corpse(
        &self,
        host: &mut dyn LootHost,
        corpse: &LootCorpse,
    ) -> bool {
        self.settings.loot_own_death_corpse && self.is_own_death_corpse(host, corpse)
    }

    /// Whether this corpse may be the one this character's latest rare
    /// announcement is about.
    pub(crate) fn appeared_with_own_rare_announcement(&self, corpse: &LootCorpse) -> bool {
        self.lifetime - self.rare_announced_at <= RARE_ANNOUNCEMENT_WINDOW_SECONDS
            && self
                .corpse_first_seen
                .get(&corpse.object_id)
                .is_none_or(|&first_seen| {
                    first_seen >= self.rare_announced_at - RARE_ANNOUNCEMENT_LEAD_SECONDS
                })
    }

    /// False only while rare-only looting waits for an announcement.
    pub(crate) fn rare_window_open_or_not_rare_only(&self) -> bool {
        !self.settings.loot_only_rare_corpses
            || self.lifetime - self.rare_announced_at <= RARE_ANNOUNCEMENT_WINDOW_SECONDS
    }

    pub(crate) fn is_corpse_denied(&self, corpse_id: u32) -> bool {
        self.corpse_denied_at
            .get(&corpse_id)
            .is_some_and(|&at| self.lifetime - at < DENIAL_SKIP_SECONDS)
    }

    fn can_loot(&self, host: &mut dyn LootHost, corpse: &LootCorpse) -> bool {
        self.loot_refusal(host, corpse).is_none()
    }

    /// Why the settings and the kill leave this described corpse alone,
    /// wherever it lies; `None` when it may be looted.
    fn loot_refusal(&self, host: &mut dyn LootHost, corpse: &LootCorpse) -> Option<CorpseSkip> {
        // This character's own death corpse is theirs to loot at once,
        // whoever the killer was, rare-only looting or not.
        if self.wants_own_death_corpse(host, corpse) {
            return None;
        }
        if self.settings.loot_only_rare_corpses && !is_rare(corpse) {
            return Some(CorpseSkip::NotRare);
        }
        if self.is_own_kill(host, corpse) {
            return None;
        }
        // A corpse whose description names no killer is nobody's.
        let killer = killer_name(&corpse.long_description);
        if killer.is_empty() {
            return Some(CorpseSkip::NoKiller);
        }
        if is_rare(corpse) {
            return Some(CorpseSkip::OthersRare);
        }
        let first_seen = self
            .corpse_first_seen
            .get(&corpse.object_id)
            .copied()
            .unwrap_or(self.lifetime);
        let old_enough = self.lifetime - first_seen >= OTHERS_CORPSE_AGE_SECONDS;
        if let Some(member) = host
            .fellowship_members()
            .into_iter()
            .find(|member| is_kill_credited_to(&killer, &member.name))
            .filter(|member| member.object_id != 0)
        {
            if !self.settings.loot_fellow_corpses {
                return Some(CorpseSkip::FellowsKill);
            }
            return (!member.share_loot && !old_enough).then_some(CorpseSkip::FellowsKillTooNew);
        }
        if !self.settings.loot_all_corpses {
            return Some(CorpseSkip::OthersKill);
        }
        (!old_enough).then_some(CorpseSkip::OthersKillTooNew)
    }

    /// Says on the Loot log why a described corpse is left alone: once for
    /// each corpse, and again only when the reason becomes another one.
    /// Finished, refused and set-aside corpses have lines of their own.
    pub(crate) fn log_skipped_corpses(&mut self, host: &mut dyn LootHost, known: &[LootCorpse]) {
        if self.log.is_none() || !self.log_is_on {
            self.corpse_skips_logged.clear();
            return;
        }
        let range = self.settings.corpse_approach_range;
        for corpse in known {
            let id = corpse.object_id;
            if !corpse.is_identified
                || self.completed_corpses.contains_key(&id)
                || self.is_corpse_denied(id)
                || self.is_corpse_blacklisted(id)
                || self.client_walk_corpse() == id
            {
                continue;
            }
            let reach = self
                .approach_reach_for(host, corpse, range)
                .max(CORPSE_OPEN_RANGE_METERS);
            let skip = if f64::from(corpse.distance) > reach {
                Some(CorpseSkip::OutOfRange)
            } else {
                self.loot_refusal(host, corpse)
            };
            let Some(skip) = skip else {
                continue;
            };
            if self.corpse_skips_logged.insert(id, skip) == Some(skip) {
                continue;
            }
            let killer = killer_name(&corpse.long_description);
            let age = whole(OTHERS_CORPSE_AGE_SECONDS);
            let reason = match skip {
                CorpseSkip::OutOfRange => format!(
                    "outside the corpse approach range ({}m)",
                    openac_plugin_compat::number::format_f64(range, "0.#")
                        .expect("a supported format")
                ),
                CorpseSkip::NotRare => {
                    "not a rare corpse, and LootOnlyRareCorpses is on".to_owned()
                }
                CorpseSkip::NoKiller => "its description names no killer".to_owned(),
                CorpseSkip::OthersRare => format!("a rare killed by {killer}"),
                CorpseSkip::FellowsKill => {
                    format!("killed by {killer} (fellowship), and LootFellowCorpses is off")
                }
                CorpseSkip::FellowsKillTooNew => format!(
                    "killed by {killer} (fellowship, not sharing loot), left until it is {age} seconds old"
                ),
                CorpseSkip::OthersKill => {
                    format!("killed by {killer}, and LootAllCorpses is off")
                }
                CorpseSkip::OthersKillTooNew => {
                    format!("killed by {killer}, left until it is {age} seconds old")
                }
            };
            let distance = openac_plugin_compat::number::format_f32(corpse.distance, "0.0")
                .expect("a supported format");
            self.write_log(&format!(
                "LootCorpse: skipping {} (0x{id:08X}) at {distance}m: {reason}",
                corpse.name
            ));
        }
    }

    /// The three slots an open attempt holds, for the profile's open
    /// timeout, armed after every attempt whether the use went out or not.
    pub(crate) fn arm_corpse_open_slots(&self) {
        let open_window = self.settings.corpse_open_timeout_seconds.max(0.25);
        self.arm(ActionLockKind::ItemUse, open_window);
        self.arm(ActionLockKind::Navigation, open_window);
        self.arm(ActionLockKind::CorpseOpenAttempt, open_window);
    }

    /// Counts a description that never arrived, and after the third skips
    /// the corpse for the profile's blacklist period.
    pub(crate) fn note_corpse_description_failed(&mut self, corpse_id: u32) {
        if corpse_id == 0 || self.is_corpse_blacklisted(corpse_id) {
            return;
        }
        let attempts = self
            .corpse_description_attempts
            .get(&corpse_id)
            .copied()
            .unwrap_or(0)
            + 1;
        if attempts < CORPSE_DESCRIPTION_ATTEMPT_LIMIT {
            self.corpse_description_attempts.insert(corpse_id, attempts);
            return;
        }
        self.corpse_description_attempts.remove(&corpse_id);
        self.corpse_blacklisted_at.insert(corpse_id, self.lifetime);
        let timeout = clamp(
            self.settings.blacklist_corpse_open_timeout_seconds,
            1.0,
            3600.0,
        );
        self.write_log(&format!(
            "Skipping corpse 0x{corpse_id:08X}: no description after {attempts} attempts, for {} seconds",
            whole(timeout)
        ));
    }

    pub(crate) fn blacklist_failed_corpse(&mut self, corpse_id: u32) {
        if corpse_id == 0 {
            return;
        }
        let attempts = self
            .corpse_open_attempts
            .get(&corpse_id)
            .copied()
            .unwrap_or(0)
            + 1;
        let threshold = self
            .settings
            .blacklist_corpse_open_attempt_count
            .clamp(1, 1000);
        if attempts < threshold {
            self.corpse_open_attempts.insert(corpse_id, attempts);
            self.status = format!("Retrying corpse ({attempts}/{threshold})…");
            return;
        }
        self.corpse_open_attempts.remove(&corpse_id);
        self.corpse_blacklisted_at.insert(corpse_id, self.lifetime);
        self.status = format!(
            "Blacklisted unopenable corpse for {} seconds.",
            whole(clamp(
                self.settings.blacklist_corpse_open_timeout_seconds,
                1.0,
                3600.0
            ))
        );
    }

    pub(crate) fn is_corpse_blacklisted(&mut self, corpse_id: u32) -> bool {
        let Some(&since) = self.corpse_blacklisted_at.get(&corpse_id) else {
            return false;
        };
        let timeout = clamp(
            self.settings.blacklist_corpse_open_timeout_seconds,
            1.0,
            3600.0,
        );
        if self.lifetime - since < timeout {
            return true;
        }
        self.corpse_blacklisted_at.remove(&corpse_id);
        self.forget_unreachable(corpse_id);
        false
    }

    /// Sets aside a corpse the character cannot get to from `from`: a walk
    /// to it that stopped covering ground and that the client's pathing
    /// could not take round either. It is not recorded as looted; it is
    /// tried again after the profile's blacklist period, or sooner, once the
    /// character is [`UNREACHABLE_RETRY_METERS`] from `from` or has gone
    /// indoors or out (MossTank register LOOT-8).
    pub(crate) fn set_aside_unreachable_corpse(
        &mut self,
        corpse_id: u32,
        reason: &str,
        from: &Position,
    ) {
        if corpse_id == 0 {
            return;
        }
        if self.client_walk_corpse() == corpse_id {
            self.client_walk = None;
        }
        self.corpse_open_attempts.remove(&corpse_id);
        self.corpse_blacklisted_at.insert(corpse_id, self.lifetime);
        self.unreachable_from.insert(corpse_id, from.clone());
        let timeout = clamp(
            self.settings.blacklist_corpse_open_timeout_seconds,
            1.0,
            3600.0,
        );
        self.status = format!(
            "Set aside a corpse out of reach for {} seconds.",
            whole(timeout)
        );
        self.write_log(&format!(
            "LootCorpse: setting aside 0x{corpse_id:08X} for {} seconds: {reason}",
            whole(timeout)
        ));
    }

    /// Lets go of the set-aside records of the corpses out of reach from
    /// somewhere the character no longer is: each is tried again from here.
    pub(crate) fn release_corpses_reachable_again(&mut self, position: &Position) {
        if self.unreachable_from.is_empty() {
            return;
        }
        let mut released: Vec<(u32, String)> = Vec::new();
        for (&corpse_id, from) in &self.unreachable_from {
            let moved = heading::horizontal_distance_meters(position, from);
            if from.is_outdoor != position.is_outdoor {
                let now = if position.is_outdoor {
                    "outdoors"
                } else {
                    "indoors"
                };
                released.push((corpse_id, format!("the character has gone {now}")));
            } else if moved >= UNREACHABLE_RETRY_METERS {
                released.push((
                    corpse_id,
                    format!(
                        "the character is {} m from where it was set aside",
                        whole(moved)
                    ),
                ));
            }
        }
        released.sort_unstable_by_key(|(corpse_id, _)| *corpse_id);
        for (corpse_id, why) in released {
            self.corpse_blacklisted_at.remove(&corpse_id);
            self.forget_unreachable(corpse_id);
            self.write_log(&format!(
                "LootCorpse: trying 0x{corpse_id:08X} again: {why}"
            ));
        }
    }

    /// Forgets that a corpse was out of reach.
    pub(crate) fn forget_unreachable(&mut self, corpse_id: u32) {
        self.unreachable_from.remove(&corpse_id);
        self.client_walked_corpses.remove(&corpse_id);
        self.client_walks_ended_short.remove(&corpse_id);
    }

    /// Whether the client's route has already led the character to this
    /// corpse.
    #[must_use]
    pub fn client_walked_to(&self, corpse_id: u32) -> bool {
        self.client_walked_corpses.contains(&corpse_id)
    }

    /// The corpse handed to the client's pathing, or zero.
    #[must_use]
    pub fn client_walk_corpse(&self) -> u32 {
        self.client_walk.as_ref().map_or(0, |walk| walk.corpse_id)
    }

    /// Which hand-over to the client's pathing is under way: a number that
    /// grows with each, or zero.
    #[must_use]
    pub fn client_walk_handover(&self) -> u64 {
        self.client_walk.as_ref().map_or(0, |walk| walk.handover)
    }

    /// Hands a corpse a walk could not get to over to the client's own
    /// pathing: the open step leaves it alone, and the corpse walk asks the
    /// client to walk there round whatever stood in the way. A corpse the
    /// client's route already led to once is set aside instead (MossTank
    /// register LOOT-8).
    pub fn hand_corpse_to_client_walk(
        &mut self,
        host: &mut dyn LootHost,
        corpse_id: u32,
        reason: &str,
    ) {
        if corpse_id == 0 || self.client_walk_corpse() == corpse_id {
            return;
        }
        if self.active_corpse == corpse_id {
            self.active_corpse = 0;
            self.active_corpse_saw_contents = false;
            self.active_corpse_is_own_death = false;
            self.state_age = 0.0;
        }
        if self
            .open_walk
            .as_ref()
            .is_some_and(|walk| walk.corpse_id == corpse_id)
        {
            self.open_walk = None;
        }
        if self.client_walked_corpses.contains(&corpse_id) {
            let reason = if reason.is_empty() {
                "the client's route there did not reach it".to_owned()
            } else {
                format!("{reason}, after the client's route there")
            };
            self.set_aside_unreachable_corpse(corpse_id, &reason, &host.position());
            return;
        }
        self.client_walk_handovers += 1;
        self.client_walk = Some(ClientWalkHandover {
            corpse_id,
            reason: reason.to_owned(),
            held_at: self.lifetime,
            handover: self.client_walk_handovers,
        });
        "Walking to a corpse on the client's route.".clone_into(&mut self.status);
        if !reason.is_empty() {
            self.write_log(&format!(
                "LootCorpse: asking the client for a route to 0x{corpse_id:08X}: {reason}"
            ));
        }
    }

    /// The corpse walk holds the walk handed to the client this pass.
    pub fn note_client_walk_held(&mut self) {
        if let Some(walk) = self.client_walk.as_mut() {
            walk.held_at = self.lifetime;
        }
    }

    /// The client's walk to the handed-over corpse is over. `None`: it
    /// arrived, or ended with no word on the way there (the player moved,
    /// the corpse is gone), and the corpse is the open's again. `Some`: the
    /// client found no way there, and the corpse is set aside from where the
    /// character stands. The words the corpse was set aside with, if it was.
    pub fn end_client_walk(
        &mut self,
        host: &mut dyn LootHost,
        arrived: bool,
        failure: Option<&str>,
    ) -> Option<String> {
        let walk = self.client_walk.take()?;
        if arrived {
            self.client_walked_corpses.insert(walk.corpse_id);
        }
        let failure = failure?;
        let reason = if walk.reason.is_empty() {
            failure.to_owned()
        } else {
            format!("{}; {failure}", walk.reason)
        };
        self.set_aside_unreachable_corpse(walk.corpse_id, &reason, &host.position());
        Some(reason)
    }

    /// The client's walk to a corpse ended short of it, ended by somebody
    /// else (stopped, the player moved the character, a later walk replaced
    /// it; a walk portal space ends is not counted). After [`CLIENT_WALK_TRIES`] such walks the corpse is
    /// set aside for the blacklist period, so it is not walked to without
    /// end (MossTank register LOOT-8).
    pub fn count_client_walk_ended_short(&mut self, corpse_id: u32, how: &str) {
        if corpse_id == 0 {
            return;
        }
        let ended = self
            .client_walks_ended_short
            .get(&corpse_id)
            .copied()
            .unwrap_or(0)
            + 1;
        if ended < CLIENT_WALK_TRIES {
            self.client_walks_ended_short.insert(corpse_id, ended);
            return;
        }
        self.client_walks_ended_short.remove(&corpse_id);
        if self.client_walk_corpse() == corpse_id {
            self.client_walk = None;
        }
        self.corpse_open_attempts.remove(&corpse_id);
        self.corpse_blacklisted_at.insert(corpse_id, self.lifetime);
        let timeout = clamp(
            self.settings.blacklist_corpse_open_timeout_seconds,
            1.0,
            3600.0,
        );
        self.status = format!(
            "Set aside a corpse the client's walks never reached for {} seconds.",
            whole(timeout)
        );
        self.write_log(&format!(
            "LootCorpse: setting aside 0x{corpse_id:08X} for {} seconds: the client's walk there ended short of it {ended} times (the last {how})",
            whole(timeout)
        ));
    }

    /// A corpse handed to the client's pathing that the corpse walk has not
    /// held for [`CLIENT_WALK_UNHELD_SECONDS`] (its rule does not get the
    /// pass) is set aside, as it was before there was a client walk to hand
    /// it to.
    pub(crate) fn give_up_client_walk_not_taken_up(&mut self, host: &mut dyn LootHost) {
        let Some(walk) = self.client_walk.as_ref() else {
            return;
        };
        if self.lifetime - walk.held_at < CLIENT_WALK_UNHELD_SECONDS {
            return;
        }
        let _ = self.end_client_walk(host, false, Some("the corpse walk did not take it up"));
    }

    /// Notes when the open of the active corpse has gone out: the client
    /// asks for the container, or answers a use of the corpse.
    pub(crate) fn observe_open_request(&mut self, host: &mut dyn LootHost) {
        if self.active_corpse == 0 || self.active_corpse_requested {
            return;
        }
        let answered = host.last_item_completion();
        if host.requested_container_id() == self.active_corpse
            || (answered.revision != self.open_completion_revision
                && answered.source_id == self.active_corpse)
        {
            self.active_corpse_requested = true;
        }
    }

    /// The corpse walk steered the character: a walk the client was making
    /// for the open, if any, is called off by it, not given up.
    pub fn note_corpse_walk_steered(&mut self) {
        if self.active_corpse != 0 {
            self.open_walk_called_off = true;
        }
        self.open_walk = None;
    }

    /// An open just went out: the walk it makes to the corpse (the server's
    /// when the use is sent at once) is watched from here, if the client
    /// can place the corpse.
    pub(crate) fn begin_open_walk(&mut self, host: &mut dyn LootHost, corpse: &LootCorpse) {
        self.open_walk = corpse.position.clone().map(|corpse_position| OpenWalk {
            corpse_id: corpse.object_id,
            closest_meters: heading::horizontal_distance_meters(&host.position(), &corpse_position),
            corpse_position,
            completion_revision: self.open_completion_revision,
            closest_at: self.lifetime,
            under_way: false,
        });
    }

    /// An open out of arm's reach walks the character to the corpse first,
    /// and the use stays unanswered (the client busy) until the walk
    /// arrives or the server gives it up. A walk that gets no closer for the
    /// mover's stuck time has something between the character and the
    /// corpse: opening it again sends the same walk into the same obstacle,
    /// every time the server gives up, so the corpse is handed to the
    /// client's pathing for a route round it (MossTank register LOOT-8).
    /// The stuck time counts from the first pass the client shows the
    /// character moving: a corpse in reach is used without a walk, and the
    /// character standing still while the answer is late is not a walk that
    /// got nowhere. True when it was.
    pub(crate) fn give_up_open_walk_that_gets_no_closer(
        &mut self,
        host: &mut dyn LootHost,
        current: u32,
    ) -> bool {
        let Some(walk) = self.open_walk.as_mut() else {
            return false;
        };
        // Opened, or answered (arrived, refused or given up by the server):
        // the walk is over, and what follows is the open's own business.
        if current == walk.corpse_id
            || !host.items_busy()
            || host.last_item_completion().revision != walk.completion_revision
        {
            self.open_walk = None;
            return false;
        }
        let navigation = host.navigation_snapshot();
        let distance =
            heading::horizontal_distance_meters(&navigation.position, &walk.corpse_position);
        if !walk.under_way {
            if !navigation.is_moving {
                return false;
            }
            walk.under_way = true;
            walk.closest_meters = distance;
            walk.closest_at = self.lifetime;
            return false;
        }
        if distance <= walk.closest_meters - STUCK_PROGRESS_METERS {
            walk.closest_meters = distance;
            walk.closest_at = self.lifetime;
            return false;
        }
        if self.lifetime - walk.closest_at < STUCK_SECONDS {
            return false;
        }
        let unreached = walk.corpse_id;
        self.open_walk = None;
        self.hand_corpse_to_client_walk(
            host,
            unreached,
            &format!(
                "the walk to it got no closer for {} seconds",
                whole(STUCK_SECONDS)
            ),
        );
        true
    }

    /// An open of a corpse out of arm's reach is the client's walk first;
    /// the open goes out when the walk arrives. When the client is idle
    /// again with the open never sent and the character standing where it
    /// opened, the walk covered no ground (the client gives up a walk that
    /// gets no closer): something stands between the character and the
    /// corpse. Opening it again sends the same walk into the same obstacle,
    /// so the corpse is handed to the client's pathing for a route round it.
    /// A walk the corpse walk called off, or one that covered ground, is
    /// left to open again.
    pub(crate) fn hand_over_open_that_never_left(&mut self, host: &mut dyn LootHost, current: u32) {
        if self.active_corpse == 0
            || current == self.active_corpse
            || self.active_corpse_requested
            || self.state_age <= self.settings.corpse_open_timeout_seconds.max(0.25)
            || host.items_busy()
        {
            return;
        }
        let unreached = self.active_corpse;
        let covered = heading::horizontal_distance_meters(&host.position(), &self.open_position);
        if self.open_walk_called_off || covered >= STUCK_PROGRESS_METERS {
            return;
        }
        self.hand_corpse_to_client_walk(host, unreached, "the walk to it covered no ground");
    }

    /// A corpse this pass is done with, however it ended: emptied, or given
    /// up on.
    pub(crate) fn is_corpse_finished(&self, corpse_id: u32) -> bool {
        corpse_id != 0
            && (self.completed_corpses.contains_key(&corpse_id)
                || corpse_id == self.abandoned_corpse)
    }

    /// Lets go of the corpse the pass is working when the client will not
    /// send a pull for what is in it: skipped for the blacklist period, not
    /// recorded as looted.
    pub(crate) fn give_up_on_corpse(&mut self, corpse_id: u32, reason: &str) {
        if corpse_id == 0 {
            return;
        }
        self.abandoned_corpse = corpse_id;
        self.corpse_blacklisted_at.insert(corpse_id, self.lifetime);
        self.write_log(&format!(
            "LootCorpse: giving up on 0x{corpse_id:08X}: {reason}"
        ));
    }

    pub(crate) fn mark_corpse_complete(&mut self, corpse_id: u32) {
        if corpse_id == 0 {
            return;
        }
        self.completed_corpses.insert(corpse_id, self.lifetime);
        if corpse_id == self.opened_own_rare_corpse {
            self.completed_own_rare_corpses.insert(corpse_id);
        }
        self.corpse_open_attempts.remove(&corpse_id);
        self.corpse_description_attempts.remove(&corpse_id);
        self.corpse_blacklisted_at.remove(&corpse_id);
        self.forget_unreachable(corpse_id);
    }

    /// Stamps the corpses the client is reporting and drops the records of
    /// the ones it has stopped reporting, once the cache timeout has run
    /// since each last came into the known set.
    pub(crate) fn prune_corpse_cache(&mut self, known: &[LootCorpse]) {
        let expiry = clamp(self.settings.corpse_cache_timeout_minutes, 1.0, 1440.0) * 60.0;

        self.present_corpses.clear();
        for seen in known {
            self.present_corpses.insert(seen.object_id);
            // Newly known, or known again after having gone: either way this
            // is when its eviction clock restarts. The first-sighting stamp
            // the ownership timers measure against is never restarted.
            let newly_known = !self.corpse_first_seen.contains_key(&seen.object_id);
            if newly_known {
                self.corpse_first_seen.insert(seen.object_id, self.lifetime);
            }
            if newly_known || self.released_corpses.remove(&seen.object_id) {
                self.corpse_last_seen.insert(seen.object_id, self.lifetime);
            }
        }
        for id in self.corpse_first_seen.keys() {
            if !self.present_corpses.contains(id) {
                self.released_corpses.insert(*id);
            }
        }

        self.evicted_corpses.clear();
        for id in &self.released_corpses {
            if let Some(&last) = self.corpse_last_seen.get(id)
                && self.lifetime - last >= expiry
            {
                self.evicted_corpses.push(*id);
            }
        }
        for id in std::mem::take(&mut self.evicted_corpses) {
            self.corpse_first_seen.remove(&id);
            self.corpse_last_seen.remove(&id);
            self.released_corpses.remove(&id);
            self.completed_corpses.remove(&id);
            self.completed_own_rare_corpses.remove(&id);
            self.corpse_denied_at.remove(&id);
            self.corpse_blacklisted_at.remove(&id);
            self.forget_unreachable(id);
            self.corpse_open_attempts.remove(&id);
            self.corpse_description_attempts.remove(&id);
            self.corpse_skips_logged.remove(&id);
        }
    }

    /// Advances from the last accepted request so one corpse that never
    /// answers cannot monopolize every later request. True when a request
    /// went out or the client is busy with one.
    pub(crate) fn try_request_next_corpse_description(
        &mut self,
        host: &mut dyn LootHost,
        known: &[LootCorpse],
    ) -> bool {
        let last_index = known
            .iter()
            .position(|corpse| corpse.object_id == self.last_corpse_description_request)
            .map_or(-1, |index| i64::try_from(index).unwrap_or(i64::MAX));
        let count = i64::try_from(known.len()).unwrap_or(i64::MAX);
        for offset in 1..=count {
            let index = usize::try_from((last_index + offset) % count).unwrap_or(0);
            let candidate = &known[index];
            if is_description_answered(candidate)
                || !self.wants_description(host, candidate)
                || self.completed_corpses.contains_key(&candidate.object_id)
                || self.is_corpse_denied(candidate.object_id)
                || self.is_corpse_blacklisted(candidate.object_id)
            {
                continue;
            }
            let identify = host.loot_identify(candidate.object_id);
            if identify.accepted() {
                self.awaiting_corpse_appraisal = candidate.object_id;
                self.last_corpse_description_request = candidate.object_id;
                self.state_age = 0.0;
                self.identify_age = 0.0;
                self.status = format!("Identifying {}…", candidate.name);
                let distance = openac_plugin_compat::number::format_f32(candidate.distance, "0.0")
                    .expect("a supported format");
                self.write_log(&format!(
                    "Identifying corpse {} (0x{:08X}) at {distance}m",
                    candidate.name, candidate.object_id
                ));
                return true;
            }
            if identify.status == ac_plugin_abi::items::ItemStatus::Busy {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kill patterns read by hand find what the regular expressions
    /// find.
    #[test]
    fn the_kill_patterns_read_by_hand_find_what_the_patterns_find() {
        let descriptions = [
            "",
            "   ",
            "Killed by Mossy Hunter.",
            "Killed by Mossy Hunter",
            "Killed by +Acdream.",
            "Killed by O'Brien-Smith.",
            "Killed by Brightblade 1.",
            "Killed by .",
            "Killed by Ayla. This corpse generated a rare item!",
            "Killed by Ayla. This corpse Generated a rare item!",
            "Killed by Ayla.\nThis corpse generated a rare item!",
            "Killed by Ayla.generated",
            "Killed by Ayla. enerated",
            "killed by Ayla. generated",
            "A corpse. Killed by Ayla. generated",
            "Killed by Ayla! Killed by Bo. generated",
            "Killed by \u{e9}mile.",
            "Killed by Ayla.\r generated",
            "xKilled by Ayla.",
        ];
        for description in descriptions {
            let regex_killer = if casing::is_white_space_only(description) {
                String::new()
            } else {
                match killed_by_description().find(description) {
                    Ok(Some(found)) if found.index() == 0 => found.group_number(1).value.to_owned(),
                    _ => String::new(),
                }
            };
            assert_eq!(killer_name(description), regex_killer, "{description:?}");
            let regex_rare = matches!(killed_by_description().find(description), Ok(Some(found)) if found.index() == 0)
                && is_match(rare_kill_description(), description);
            let corpse = LootCorpse {
                long_description: description.to_owned(),
                ..LootCorpse::default()
            };
            assert_eq!(is_rare(&corpse), regex_rare, "{description:?}");
        }
    }

    #[test]
    fn the_pet_owner_read_by_hand_is_what_the_possessive_pattern_finds() {
        let killers = [
            "",
            "Ayla",
            "O'Brien-Smith",
            "Ayla's Fire Golem",
            "Ayla's ",
            "'s Golem",
            "Moss Wart's War Magic",
            "Ayla's Bo's Golem",
            "Ayla's",
            "Ayla s Golem",
            "Mi'kal's Golem",
            "Ayla's O'Golem",
        ];
        for killer in killers {
            let regex_owner = match possessive_killer().find(killer) {
                Ok(Some(found)) => Some(found.group_number(1).value.to_owned()),
                _ => None,
            }
            .filter(|owner| !owner.is_empty());
            assert_eq!(
                pet_owner_name(killer).map(str::to_owned),
                regex_owner,
                "{killer:?}"
            );
        }
    }

    #[test]
    fn a_kill_is_credited_to_the_killer_or_the_owner_its_pet_is_named_after() {
        assert!(is_kill_credited_to("Ayla", "Ayla"));
        assert!(is_kill_credited_to("ayla", "+Ayla"));
        assert!(is_kill_credited_to("Ayla's Fire Golem", "Ayla"));
        assert!(is_kill_credited_to("Ayla's Fire Golem", "+ayla"));
        assert!(!is_kill_credited_to("Ayla's Fire Golem", "Bo"));
        assert!(!is_kill_credited_to("Ayla's Fire Golem", "Ayla's Fire"));
        assert!(is_kill_credited_to("O'Brien", "O'Brien"));
        assert!(!is_kill_credited_to("O'Brien", "O"));
        assert!(!is_kill_credited_to("", "Ayla"));
        assert!(!is_kill_credited_to("Ayla", "+"));
    }
}
