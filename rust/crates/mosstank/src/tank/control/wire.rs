//! The control service's JSON: what a request may say ([`OPS`]), a request
//! read strictly ([`read`]), and the answer ([`Reply`]).

use mosstank_dotnet::text::{casing, ordinal};
use openac_plugin_compat::json::{self, JsonNumber, JsonValue, newtonsoft};

/// One operation: its members, each with what it means, and what it does.
pub(super) struct Op {
    pub(super) name: &'static str,
    pub(super) members: &'static [(&'static str, &'static str)],
    pub(super) does: &'static str,
}

/// How far off a hunt may reach, metres: what the attack distance allows.
pub(super) const HUNT_METERS: std::ops::RangeInclusive<f64> = 1.0..=100.0;

/// How long a hunt may last, seconds: a day.
pub(super) const HUNT_SECONDS: std::ops::RangeInclusive<f64> = 1.0..=86_400.0;

/// How long a hunt with no time of its own may last, seconds.
pub(super) const DEFAULT_HUNT_SECONDS: f64 = 1_800.0;

/// How near a hunt may defend itself, metres; 0 for not at all.
const DEFEND_METERS: std::ops::RangeInclusive<f64> = 0.0..=100.0;

/// How near it does when the caller does not say.
const DEFAULT_DEFEND_METERS: f64 = 5.0;

/// How long the guard after a hunt may last, seconds; 0 for none.
const GUARD_SECONDS: std::ops::RangeInclusive<f64> = 0.0..=3_600.0;

/// How long it lasts when the caller does not say.
const DEFAULT_GUARD_SECONDS: f64 = 60.0;

/// The most names a hunt takes, and the most characters of each.
const HUNT_NAMES: usize = 32;
const HUNT_NAME_CHARS: usize = 64;

/// The most items one request changes.
const ITEM_IDS: usize = 32;

/// The most characters of the caller's own words an answer repeats.
pub(super) const ECHO_CHARS: usize = 80;

/// Every operation, as `help` lists them.
pub(super) const OPS: [Op; 16] = [
    Op {
        name: "help",
        members: &[],
        does: "This text.",
    },
    Op {
        name: "status",
        members: &[],
        does: "What the macro is doing: running, activity (in words; when it stands idle, why, as far as it is known) and activity_kind (stopped, offline, loading, held, fighting, looting, healing, buffing, travelling, upkeep or idle), target {id, name} or null, meta_state, profiles {settings, loot, nav, meta}, switches {combat, buffing, looting, navigation, meta} as the player's profile has them, kills (this character's since it logged in or MossTank started), hunt (see hunt), pending (queued steps not run yet) and last_error {op, text} or null: what went wrong with a step since the last one was queued. A step that fails drops the ones queued after it, and last_error names them. The kills are counted from the killing blows the game tells this character of, so one a pet or a fellow finishes is not among them.",
    },
    Op {
        name: "start",
        members: &[],
        does: "Runs the macro until it is stopped: it fights, heals, buffs, loots and walks its route, each as its switch and profile say. During a hunt, or the guard after one, it makes the macro keep running afterwards.",
    },
    Op {
        name: "stop",
        members: &[],
        does: "Stops the macro, and a hunt or its guard with it. It is never refused, waits for nothing and drops every step still queued.",
    },
    Op {
        name: "hunt",
        members: &[
            (
                "names",
                "list of text, at most 32 of 64 characters: what the hunt seeks, the creatures whose name contains one of these (any case); left out or empty, whatever the player's monster rules attack. A creature those rules say to leave alone is left alone even when named. Others are fought only as defend says",
            ),
            (
                "distance",
                "metres, 1 to 100: how far off a creature is attacked; left out, the profile's attack distance. It does not lengthen a weapon's or spell's own reach",
            ),
            (
                "kills",
                "whole number from 1: the hunt is done after this many kills of the creatures it seeks, counted from this character's own killing blows",
            ),
            (
                "seconds",
                "seconds, 1 to 86400: the hunt is done after this long, counted from when the buffs due at its start are on, or from its first fight when that comes before; left out, 1800",
            ),
            (
                "loot",
                "true or false: whether corpses are looted, by the active loot profile; left out, as the profile has it",
            ),
            (
                "defend",
                "metres, 0 to 100, 5 when left out: any creature this near that the monster rules allow is fought, named or not, when nothing sought is in reach, and also while the last kill is looted. It does not count toward kills. 0 turns it off",
            ),
            (
                "guard",
                "seconds, 0 to 3600, 60 when left out: how long the macro goes on guarding the character after a hunt that is done and had started it. It heals, buffs and fights what defend covers, and seeks, loots and walks nothing. 0 stops it at once",
            ),
        ],
        does: "Runs the macro for a bounded hunt; give kills, seconds or both. It is refused, with missing in the answer, while the profile lacks what it needs (see items). Combat is on while it lasts, even when the profile has it off; switching it from on to off (option EnableCombat) ends the hunt. Its settings lie over the player's without changing or saving them, so ending it for any reason brings the player's own back. A second hunt replaces the first. With looting on, the last kill is looted before the hunt is done (30 seconds at most). If the macro was stopped, the hunt starts it and it stops after the guard; if it was running, or the player starts it meanwhile, it goes on afterwards with no guard. A new hunt, hunt.stop, stop or start ends a guard. A route and a meta that are switched on go on running during the hunt and are not changed: the character may walk away along its route, and the meta may change options, stop the macro, and send chat and commands by itself. During the guard both wait. Switch them off first with option.set EnableNav or EnableMeta if that is not wanted. status.hunt says how it goes: state (running, done, stopped or died), preparing (true while the buffs due at its start are cast, which for a first buffing can take some minutes; its seconds do not count yet, for 600 seconds at most), guarding (true while the guard after it lasts; the state is done already), reason, kills, seconds (those counted so far), goal, and warnings: what stands in its way, worked out as it begins.",
    },
    Op {
        name: "hunt.stop",
        members: &[],
        does: "Ends the hunt or its guard now; the macro stops if the hunt started it. Like stop, it is never refused, waits for nothing and drops every step still queued.",
    },
    Op {
        name: "items",
        members: &[],
        does: "The items the player's settings profile lists, which are the ones the macro uses: id (null for one listed by name and not carried), name, for (what it is listed for: wand, melee weapon, healing kit and so on) and carried; with the profile's name, and missing: in words, what a hunt still lacks. A hunt is refused while anything is missing.",
    },
    Op {
        name: "items.add",
        members: &[(
            "ids",
            "list of whole numbers, 1 to 32 of them: object ids of items the character carries or wears",
        )],
        does: "Lists items in the player's settings profile, for good: it is saved, and the answer names it. It takes what the player can add by hand: wands, weapons, shields, pet essences, healing kits, food, mana stones, spell components, lockpicks and gems that buff. Wands, weapons and shields are kept buffed. Each is appraised first, so it can take some seconds; an item that is not taken is told by last_error, and the ones after it are dropped. One listed already stays as it is.",
    },
    Op {
        name: "items.remove",
        members: &[(
            "ids",
            "list of whole numbers, 1 to 32 of them: object ids of items the character carries or wears",
        )],
        does: "Takes items off that list, for good; the items themselves stay where they are. A consumable is listed by its name, so every one of that name goes.",
    },
    Op {
        name: "buff",
        members: &[],
        does: "Casts every buff of the profile again, due or not. They are cast while the macro runs.",
    },
    Op {
        name: "buff.cancel",
        members: &[],
        does: "Forgets a buff round asked for with buff.",
    },
    Op {
        name: "option.get",
        members: &[("name", "text: the option's name, any case")],
        does: "One option of the player's settings profile: name and value.",
    },
    Op {
        name: "option.set",
        members: &[
            ("name", "text: the option's name, any case"),
            (
                "value",
                "true or false, a number, or text, as the option's type asks (see options); a number past the option's limits is set to the nearest limit. Distances are in map units of 240 metres, not in metres as hunt has them: 30 metres is 0.125",
            ),
        ],
        does: "Changes an option of the player's settings profile, for good: it is saved. Answers with its value now.",
    },
    Op {
        name: "options",
        members: &[(
            "filter",
            "text: only options whose name contains it, any case, each with what it does; left out, every option without the descriptions",
        )],
        does: "The options: name, type (bool, int, number or text) and value. Distances are in map units of 240 metres: an AttackDistance of 0.125 is 30 metres. A long text is cut short here; option.get has more of it. The switches are EnableCombat, EnableBuffing, EnableLooting, EnableNav and EnableMeta.",
    },
    Op {
        name: "profiles",
        members: &[("kind", "settings, loot, nav or meta")],
        does: "The player's saved profiles of a kind, by name, and the one selected. \"By char\" is the character's own.",
    },
    Op {
        name: "profile.load",
        members: &[
            ("kind", "settings, loot, nav or meta"),
            (
                "name",
                "text: the name of a saved profile, as profiles lists them, any case",
            ),
        ],
        does: "Selects and loads a saved profile for this character, for good. settings is every option and rule with its loot profile and route, loot is what to pick up, nav is a route, and meta is a script of rules the player wrote, which runs with the macro while EnableMeta is on and can send chat and commands by itself.",
    },
];

/// A kind of profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProfileKind {
    Settings,
    Loot,
    Nav,
    Meta,
}

impl ProfileKind {
    pub(super) const ALL: [Self; 4] = [Self::Settings, Self::Loot, Self::Nav, Self::Meta];

    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Settings => "settings",
            Self::Loot => "loot",
            Self::Nav => "nav",
            Self::Meta => "meta",
        }
    }
}

/// What a hunt was asked to do.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct HuntRequest {
    pub(super) names: Vec<String>,
    pub(super) distance: Option<f64>,
    pub(super) kills: Option<u32>,
    pub(super) seconds: f64,
    /// Whether the caller gave the seconds.
    pub(super) seconds_given: bool,
    pub(super) loot: Option<bool>,
    pub(super) defend: f64,
    pub(super) guard: f64,
}

/// A request read.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Request {
    Help,
    Status,
    Start,
    Stop,
    Hunt(HuntRequest),
    HuntStop,
    Items,
    ItemsAdd { ids: Vec<u32> },
    ItemsRemove { ids: Vec<u32> },
    Buff,
    BuffCancel,
    OptionGet { name: String },
    OptionSet { name: String, value: String },
    Options { filter: String },
    Profiles { kind: ProfileKind },
    ProfileLoad { kind: ProfileKind, name: String },
}

/// The request in `payload`, or why it is refused.
pub(super) fn read(payload: &[u8]) -> Result<Request, String> {
    let text = std::str::from_utf8(payload)
        .map_err(|_| "a request is a JSON object in UTF-8".to_owned())?;
    let value =
        json::parse(text).map_err(|error| format!("the request is not valid JSON: {error}"))?;
    let members = value
        .as_object()
        .ok_or("a request is a JSON object, such as {\"op\":\"help\"}")?;
    let name = match value.get("op") {
        None => return Err("a request needs op; {\"op\":\"help\"} lists them".to_owned()),
        Some(op) => op.as_str().ok_or("op is text")?,
    };
    let op = OPS.iter().find(|op| op.name == name).ok_or_else(|| {
        let known: Vec<&str> = OPS.iter().map(|op| op.name).collect();
        format!(
            "unknown op \"{}\"; there are {}",
            clip(name, ECHO_CHARS),
            known.join(", ")
        )
    })?;
    for (index, (member, _)) in members.iter().enumerate() {
        if member != "op" && !op.members.iter().any(|(known, _)| known == member) {
            let known: Vec<&str> = op.members.iter().map(|(known, _)| *known).collect();
            let member = clip(member, ECHO_CHARS);
            return Err(if known.is_empty() {
                format!("unknown member \"{member}\"; {name} takes none")
            } else {
                format!(
                    "unknown member \"{member}\"; {name} takes {}",
                    known.join(", ")
                )
            });
        }
        if members[..index].iter().any(|(before, _)| before == member) {
            return Err(format!("the member \"{member}\" is given twice"));
        }
    }
    let members = Members {
        op: name,
        value: &value,
    };
    Ok(match name {
        "status" => Request::Status,
        "start" => Request::Start,
        "stop" => Request::Stop,
        "hunt" => Request::Hunt(members.hunt()?),
        "hunt.stop" => Request::HuntStop,
        "items" => Request::Items,
        "items.add" => Request::ItemsAdd {
            ids: members.ids()?,
        },
        "items.remove" => Request::ItemsRemove {
            ids: members.ids()?,
        },
        "buff" => Request::Buff,
        "buff.cancel" => Request::BuffCancel,
        "option.get" => Request::OptionGet {
            name: members.text("name")?,
        },
        "option.set" => Request::OptionSet {
            name: members.text("name")?,
            value: members.option_value()?,
        },
        "options" => Request::Options {
            filter: match members.get("filter") {
                None => String::new(),
                Some(filter) => filter.as_str().ok_or("filter is text")?.trim().to_owned(),
            },
        },
        "profiles" => Request::Profiles {
            kind: members.kind()?,
        },
        "profile.load" => Request::ProfileLoad {
            kind: members.kind()?,
            name: members.text("name")?,
        },
        _ => Request::Help,
    })
}

/// A request's members; one that is `null` counts as left out.
struct Members<'a> {
    op: &'a str,
    value: &'a JsonValue,
}

impl Members<'_> {
    fn get(&self, name: &str) -> Option<&JsonValue> {
        self.value.get(name).filter(|value| !value.is_null())
    }

    fn text(&self, name: &str) -> Result<String, String> {
        let value = self
            .get(name)
            .ok_or_else(|| format!("{} needs {name}", self.op))?;
        let text = value
            .as_str()
            .ok_or_else(|| format!("{name} is text"))?
            .trim();
        if text.is_empty() {
            return Err(format!("{name} is empty"));
        }
        Ok(text.to_owned())
    }

    fn kind(&self) -> Result<ProfileKind, String> {
        let text = self.text("kind")?;
        ProfileKind::ALL
            .into_iter()
            .find(|kind| ordinal::equals_ignore_case(kind.word(), &text))
            .ok_or_else(|| {
                format!(
                    "unknown kind \"{}\"; it is settings, loot, nav or meta",
                    clip(&text, ECHO_CHARS)
                )
            })
    }

    /// Object ids, each once.
    fn ids(&self) -> Result<Vec<u32>, String> {
        let ids = self
            .get("ids")
            .ok_or_else(|| format!("{} needs ids", self.op))?
            .as_array()
            .filter(|ids| (1..=ITEM_IDS).contains(&ids.len()))
            .and_then(|ids| {
                ids.iter()
                    .map(|id| {
                        id.as_i64()
                            .and_then(|id| u32::try_from(id).ok())
                            .filter(|id| *id != 0)
                    })
                    .collect::<Option<Vec<u32>>>()
            })
            .ok_or_else(|| format!("ids is a list of 1 to {ITEM_IDS} object ids"))?;
        let mut once = Vec::with_capacity(ids.len());
        for id in ids {
            if !once.contains(&id) {
                once.push(id);
            }
        }
        Ok(once)
    }

    /// An option's value as it would be typed.
    fn option_value(&self) -> Result<String, String> {
        let value = self
            .get("value")
            .ok_or_else(|| format!("{} needs value", self.op))?;
        match value {
            JsonValue::Bool(value) => Ok(value.to_string()),
            JsonValue::String(text) => Ok(text.clone()),
            JsonValue::Number(number) => {
                Ok(openac_plugin_compat::number::to_string_f64(number.to_f64()))
            }
            _ => Err("value is true or false, a number, or text".to_owned()),
        }
    }

    fn within(
        &self,
        name: &str,
        limits: &std::ops::RangeInclusive<f64>,
        unit: &str,
    ) -> Result<Option<f64>, String> {
        let Some(value) = self.get(name) else {
            return Ok(None);
        };
        value
            .as_f64()
            .filter(|number| limits.contains(number))
            .map(Some)
            .ok_or_else(|| {
                format!(
                    "{name} is a number of {unit} from {} to {}",
                    limits.start(),
                    limits.end()
                )
            })
    }

    fn hunt(&self) -> Result<HuntRequest, String> {
        let names = match self.get("names") {
            None => Vec::new(),
            Some(names) => names
                .as_array()
                .filter(|names| names.len() <= HUNT_NAMES)
                .and_then(|names| {
                    names
                        .iter()
                        .map(|name| {
                            let name = name.as_str()?.trim();
                            (!name.is_empty() && name.chars().count() <= HUNT_NAME_CHARS)
                                .then(|| name.to_owned())
                        })
                        .collect::<Option<Vec<String>>>()
                })
                .ok_or_else(|| {
                    format!("names is a list of at most {HUNT_NAMES} names, none of them blank or longer than {HUNT_NAME_CHARS} characters")
                })?,
        };
        let kills = match self.get("kills") {
            None => None,
            Some(kills) => Some(
                kills
                    .as_i64()
                    .and_then(|kills| u32::try_from(kills).ok())
                    .filter(|kills| *kills > 0)
                    .ok_or("kills is a whole number from 1")?,
            ),
        };
        let seconds = self.within("seconds", &HUNT_SECONDS, "seconds")?;
        if kills.is_none() && seconds.is_none() {
            return Err("a hunt is bounded: give kills, seconds or both".to_owned());
        }
        Ok(HuntRequest {
            names,
            distance: self.within("distance", &HUNT_METERS, "metres")?,
            kills,
            seconds: seconds.unwrap_or(DEFAULT_HUNT_SECONDS),
            seconds_given: seconds.is_some(),
            defend: self
                .within("defend", &DEFEND_METERS, "metres")?
                .unwrap_or(DEFAULT_DEFEND_METERS),
            guard: self
                .within("guard", &GUARD_SECONDS, "seconds")?
                .unwrap_or(DEFAULT_GUARD_SECONDS),
            loot: match self.get("loot") {
                None => None,
                Some(loot) => Some(loot.as_bool().ok_or("loot is true or false")?),
            },
        })
    }
}

/// `text` as it is, or its first `chars` characters and an ellipsis.
pub(super) fn clip(text: &str, chars: usize) -> std::borrow::Cow<'_, str> {
    match text.char_indices().nth(chars) {
        None => text.into(),
        Some((end, _)) => format!("{}\u{2026}", &text[..end]).into(),
    }
}

/// Text as JSON.
pub(super) fn text(value: impl Into<String>) -> JsonValue {
    JsonValue::String(value.into())
}

/// Text, or `null` for none.
pub(super) fn text_or_null(value: Option<&str>) -> JsonValue {
    value.map_or(JsonValue::Null, text)
}

/// A number as JSON, a whole one without a decimal point; `null` for one
/// JSON cannot carry.
pub(super) fn number(value: f64) -> JsonValue {
    if !value.is_finite() {
        return JsonValue::Null;
    }
    #[allow(clippy::cast_possible_truncation)]
    if value.fract() == 0.0 && value.abs() < 9e15 {
        return JsonValue::Number(JsonNumber::I64(value as i64));
    }
    JsonValue::Number(JsonNumber::F64(value))
}

/// A count as JSON.
pub(super) fn count(value: u64) -> JsonValue {
    JsonValue::Number(JsonNumber::U64(value))
}

/// A document, compact.
pub(super) fn compact(value: &JsonValue) -> String {
    newtonsoft::to_string(value, &newtonsoft::Options::COMPACT)
}

/// Whether `name` contains `part`, ignoring case.
pub(super) fn contains(name: &str, part: &str) -> bool {
    casing::to_lower_invariant(name).contains(&casing::to_lower_invariant(part))
}

/// An answer: `ok`, `notice`, then whatever the operation adds.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Reply(Vec<(String, JsonValue)>);

impl Reply {
    fn new(ok: bool, notice: Option<&str>) -> Self {
        Self(vec![
            ("ok".to_owned(), JsonValue::Bool(ok)),
            ("notice".to_owned(), text_or_null(notice)),
        ])
    }

    /// Done, with nothing to say.
    pub(super) fn ok() -> Self {
        Self::new(true, None)
    }

    /// Done, with a word on it.
    pub(super) fn noticed(notice: &str) -> Self {
        Self::new(true, Some(notice))
    }

    /// Not done, and why.
    pub(super) fn refused(why: &str) -> Self {
        Self::new(false, Some(why))
    }

    /// Whether it is not a refusal.
    pub(super) fn is_ok(&self) -> bool {
        self.0
            .first()
            .is_some_and(|(_, ok)| *ok == JsonValue::Bool(true))
    }

    /// With one more member.
    pub(super) fn with(mut self, name: &str, value: JsonValue) -> Self {
        self.0.push((name.to_owned(), value));
        self
    }

    /// The answer's bytes; one longer than a service may answer says so
    /// instead.
    pub(super) fn bytes(self) -> Vec<u8> {
        let bytes = compact(&JsonValue::Object(self.0)).into_bytes();
        if bytes.len() > ac_plugin_abi::services::MAX_PAYLOAD {
            return Self::refused("the answer is too long to send; ask for less").bytes();
        }
        bytes
    }
}
