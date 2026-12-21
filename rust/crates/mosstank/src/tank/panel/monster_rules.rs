//! The Monster Rules window: a list of the rules beside the chosen rule in
//! words, and a box that completes a monster's name. It edits the rules the
//! Monsters page shows, through that page's own edits ([`super::monsters`]).
//!
//! The list shows DEFAULT as "Everything else", at the bottom, because it is
//! used only when nothing else matches. That is display only: a row of the
//! window is not a place in the rules ([`display_order`]).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use ac_plugin_abi::ui::UiValue;
use mosstank_combat::pets::is_pet_device;
use mosstank_data::damage::MonsterDamageType;
use mosstank_dotnet::collections::fold_ignore_case;
use mosstank_dotnet::text::{casing, ordinal};
use mosstank_formats::gameinfo::VtankGameInfoDatabase;
use mosstank_settings::monster::problems::{ProblemSearch, RuleProblem};
use mosstank_settings::monster::suggest::{self, Answer, NameOrder, Suggestion};
use mosstank_settings::monster::{
    MonsterActionFlags, MonsterExpression, MonsterFactTable, MonsterRule, MonsterRuleActions,
    PatternCache, secondary_equip, weapon_to_use,
};

use super::monster_plan::PlanState;
use super::monsters::{
    MONSTER_DAMAGE_CYCLE, MONSTER_EXTRA_VULNERABILITY_CYCLE, MONSTER_PET_DAMAGE_CYCLE,
    equipment_choice, escape_monster_literal, listed_rule, set_equipment,
};
use super::{Arg, b, i, row, t, tl};
use crate::tank::TankCx;

/// The window's id (`panel::WINDOWS`).
pub(crate) const WINDOW: &str = "monster-rules";

/// How often the monsters near the character are read while the window is
/// shown, seconds.
const NEARBY_SECONDS: f64 = 0.5;

/// How much of the search for rules that cannot do what they say a push goes
/// on with ([`ProblemSearch::go_on`]).
const PROBLEM_WORK_A_PUSH: usize = 400;

/// What the window calls the DEFAULT rule.
pub(super) const EVERYTHING_ELSE: &str = "Everything else";
/// What it calls an automatic weapon, off hand or element.
const AUTOMATIC: &str = "Automatic";

/// The weapon column's modes, as its menu offers them.
const WEAPON_MODES: [(i32, &str); 2] = [
    (weapon_to_use::AUTO, AUTOMATIC),
    (weapon_to_use::NONE, "None (use a wand)"),
];
/// The off-hand column's.
const OFFHAND_MODES: [(i32, &str); 4] = [
    (secondary_equip::AUTO, AUTOMATIC),
    (secondary_equip::AUTO_SHIELD, "Automatic shield"),
    (secondary_equip::AUTO_WEAPON, "Automatic weapon"),
    (secondary_equip::NONE, "Empty"),
];

fn modes(offhand: bool) -> &'static [(i32, &'static str)] {
    if offhand {
        &OFFHAND_MODES
    } else {
        &WEAPON_MODES
    }
}

/// The room for text in the box at the window's smallest, pixels, and more
/// than the characters of a long name take on average in any theme's font
/// (the database's longest, 41 characters, is 248 pixels wide): a name that
/// fits by these fits at every size.
const BOX_TEXT_WIDTH: usize = 318;
const CHARACTER_WIDTH: usize = 7;

/// How many matches after the chosen one are named.
const ALSO_SHOWN: usize = 6;

/// The priorities a rule can have (the grid's cycle), with their captions.
const PRIORITIES: [(i32, &str); 6] = [
    (4, "4 (first)"),
    (3, "3"),
    (2, "2"),
    (1, "1 (normal)"),
    (0, "0"),
    (-1, "-1 (ignore)"),
];

/// The rule's switches: the value's binding, the handler's, and the flag.
const SWITCHES: [(&str, &str, MonsterActionFlags); 14] = [
    (
        "MonsterRuleAttack",
        "ToggleMonsterRuleAttack",
        MonsterActionFlags::ATTACK,
    ),
    (
        "MonsterRuleStreak",
        "ToggleMonsterRuleStreak",
        MonsterActionFlags::STREAK,
    ),
    (
        "MonsterRuleRing",
        "ToggleMonsterRuleRing",
        MonsterActionFlags::RING,
    ),
    (
        "MonsterRuleImperil",
        "ToggleMonsterRuleImperil",
        MonsterActionFlags::IMPERIL,
    ),
    (
        "MonsterRuleVulnerability",
        "ToggleMonsterRuleVulnerability",
        MonsterActionFlags::VULNERABILITY,
    ),
    (
        "MonsterRuleYield",
        "ToggleMonsterRuleYield",
        MonsterActionFlags::YIELD,
    ),
    (
        "MonsterRuleFester",
        "ToggleMonsterRuleFester",
        MonsterActionFlags::FESTER,
    ),
    (
        "MonsterRuleBroadside",
        "ToggleMonsterRuleBroadside",
        MonsterActionFlags::BROADSIDE,
    ),
    (
        "MonsterRuleGravityWell",
        "ToggleMonsterRuleGravityWell",
        MonsterActionFlags::GRAVITY_WELL,
    ),
    (
        "MonsterRuleWeakening",
        "ToggleMonsterRuleWeakening",
        MonsterActionFlags::WEAKENING_CURSE,
    ),
    (
        "MonsterRuleFestering",
        "ToggleMonsterRuleFestering",
        MonsterActionFlags::FESTERING_CURSE,
    ),
    (
        "MonsterRuleCorruption",
        "ToggleMonsterRuleCorruption",
        MonsterActionFlags::CORRUPTION,
    ),
    (
        "MonsterRuleDestructive",
        "ToggleMonsterRuleDestructive",
        MonsterActionFlags::DESTRUCTIVE_CURSE,
    ),
    (
        "MonsterRuleCorrosion",
        "ToggleMonsterRuleCorrosion",
        MonsterActionFlags::CORROSION,
    ),
];

/// What only the window keeps.
#[derive(Debug, Clone)]
pub(crate) struct MonsterRulesState {
    /// What is typed in the box.
    draft: String,
    /// What the last action did.
    notice: String,
    /// What the line said of Enter when the notice was given: the notice is
    /// shown until that changes. None once the text or the match was chosen
    /// anew.
    noticed_over: Option<String>,
    /// The text of an Enter that added nothing, to put back in the box.
    put_back: PutBack,
    /// The chosen rule: its place in the rules.
    selected: usize,
    /// The last rule deleted here, and its place.
    removed: Option<(usize, MonsterRule)>,
    /// The monsters near the character, nearest first, a name once.
    nearby: Vec<String>,
    /// Bumped when `nearby` changes.
    nearby_revision: u64,
    nearby_due: f64,
    /// The game database's monsters by the alphabet, once searched.
    name_order: Option<NameOrder>,
    searched: Option<Searched>,
    listing: Option<Listing>,
    /// The regexes of the rules, compiled once: one a push, as each costs
    /// millions of instructions and a call has a budget.
    patterns: Rc<PatternCache>,
    equipment: Option<Equipment>,
    /// What the bot will do to the monster selected in the world.
    pub(crate) plan: PlanState,
    /// What the window knows of the monsters. It sees them farther off than
    /// the fight does, and what it learns of them must not reach the fight:
    /// a rule on a species matches only once the fight has met one.
    facts: MonsterFactTable,
    /// How many of the fight's words the window has (their revision).
    heard: Option<u64>,
}

impl Default for MonsterRulesState {
    fn default() -> Self {
        Self {
            draft: String::new(),
            notice: "Type a monster's name, or pick one nearby.".to_owned(),
            noticed_over: None,
            put_back: PutBack::Nothing,
            selected: 0,
            removed: None,
            nearby: Vec::new(),
            nearby_revision: 0,
            nearby_due: 0.0,
            name_order: None,
            searched: None,
            listing: None,
            patterns: Rc::default(),
            equipment: None,
            plan: PlanState::default(),
            facts: MonsterFactTable::default(),
            heard: None,
        }
    }
}

/// A typed text on its way back into the box. Enter empties the box in the
/// client, which then tells of that edit as of any other; and it shows a
/// value only when that changed. So it is first told that the box is empty,
/// and then, in values of their own, the text again.
#[derive(Debug, Clone, Default)]
enum PutBack {
    /// There is none.
    #[default]
    Nothing,
    /// Once the client tells that it emptied the box.
    WhenEmptied(String),
    /// When the seconds are over, with the match chosen for it: it is the
    /// one Enter was refused for.
    In {
        seconds: f64,
        text: String,
        searched: Option<Searched>,
    },
}

/// What Enter does with the text in the box. The line under the box and
/// Enter go by the same answer, so that nothing is added that was not shown.
#[derive(Debug, Clone, PartialEq)]
enum Offer {
    /// It adds this rule, as the line says.
    Adds { spec: String, line: String },
    /// It adds nothing, as the rule at this place lists it already.
    Listed { at: usize, line: String },
    /// It adds nothing; the line, and why when it is pressed all the same.
    Nothing { line: String, why: String },
}

impl Offer {
    fn line(&self) -> &str {
        match self {
            Self::Adds { line, .. } | Self::Listed { line, .. } | Self::Nothing { line, .. } => {
                line
            }
        }
    }
}

/// A name in a notice: the line has room for about a hundred letters.
fn shortened(name: &str) -> String {
    const MOST: usize = 50;
    if name.chars().count() <= MOST {
        return name.to_owned();
    }
    let mut short: String = name.chars().take(MOST - 1).collect();
    short.push('\u{2026}');
    short
}

/// How long the box stays empty before the text comes back: long enough for
/// a window drawn five times a second to have seen it empty, as two values
/// that arrive together are to the client one that did not change.
const PUT_BACK_SECONDS: f64 = 0.2;

/// The last search, kept until what it was made of changes.
#[derive(Debug, Clone)]
struct Searched {
    text: String,
    nearby_revision: u64,
    words_revision: u64,
    answer: Answer,
    /// The match Enter adds.
    chosen: usize,
}

impl Searched {
    fn chosen(&self) -> Option<Suggestion> {
        match &self.answer {
            Answer::Matches(matches) => matches.get(self.chosen).copied(),
            _ => None,
        }
    }
}

/// What the list says of the rules, kept until their specs or the species
/// met change.
#[derive(Debug, Clone)]
struct Listing {
    specs: Vec<String>,
    words_revision: u64,
    /// The monster each rule names, when its spec is a plain name.
    plain: Vec<Option<String>>,
    /// Those names, folded, to look one up.
    named: HashSet<String>,
    names: Vec<String>,
    problems: ProblemSearch,
}

/// One of the Items page's items: the object (0 for one known by its name
/// alone) and its name, as a rule stores them, and what a menu calls it.
type NamedItem = ((u32, String), String);

/// What the weapon and off hand menus offer, kept until the Items page's
/// rows change: naming the items reads the whole inventory.
#[derive(Debug, Clone)]
struct Equipment {
    listed_ids: Vec<u32>,
    listed_names: Vec<String>,
    row_ids: Vec<Option<u32>>,
    row_names: Vec<Option<String>>,
    /// The Hands cells, which say which rows are summoning essences: an
    /// item found to be one later leaves the menus.
    row_hands: Vec<String>,
    items: Vec<NamedItem>,
}

impl MonsterRulesState {
    /// Another settings profile is loaded: its rules are others.
    pub(crate) fn profile_changed(&mut self) {
        self.selected = 0;
        self.removed = None;
        self.plan.forget();
    }

    /// Another game database: what was looked up in the old one is void.
    pub(crate) fn database_changed(&mut self, database: VtankGameInfoDatabase) {
        self.facts.replace(database);
        self.plan.outdate();
        self.heard = None;
        self.name_order = None;
        self.searched = None;
        self.listing = None;
        if let PutBack::In { searched, .. } = &mut self.put_back {
            *searched = None;
        }
    }

    /// The character left the world.
    pub(crate) fn session_ended(&mut self) {
        self.removed = None;
        self.plan.forget();
        self.set_nearby(Vec::new());
    }

    /// The rule at `at` was taken off the list, here or on the Monsters
    /// page, and `left` are left: the choice stays on its rule, or goes to a
    /// neighbour of the one taken, and the place to put a deleted rule back
    /// to stays between the same rules.
    pub(super) fn rule_removed(&mut self, at: usize, left: usize) {
        if self.selected > at {
            self.selected -= 1;
        }
        self.selected = self.selected.min(left.saturating_sub(1));
        if let Some((place, _)) = &mut self.removed
            && *place > at
        {
            *place -= 1;
        }
    }

    /// Two rules changed places: the choice goes with its rule.
    pub(super) fn rules_swapped(&mut self, a: usize, b: usize) {
        if self.selected == a {
            self.selected = b;
        } else if self.selected == b {
            self.selected = a;
        }
    }

    fn set_nearby(&mut self, nearby: Vec<String>) {
        if self.nearby != nearby {
            self.nearby = nearby;
            self.nearby_revision += 1;
        }
    }

    /// What the window knows of the monsters.
    pub(super) fn facts(&self) -> &MonsterFactTable {
        &self.facts
    }

    /// The species the fight has met, the window knows too.
    fn hear_from(&mut self, fight: &MonsterFactTable) {
        if self.heard == Some(fight.words_revision()) {
            return;
        }
        self.heard = Some(fight.words_revision());
        for (species, word) in fight.species_words() {
            self.facts.learn(species, Some(word));
        }
    }

    /// Chooses the rule at this place.
    pub(super) fn choose(&mut self, at: usize) {
        self.selected = at;
    }

    /// The rules' regexes compiled so far.
    pub(super) fn patterns(&self) -> Rc<PatternCache> {
        Rc::clone(&self.patterns)
    }
}

/// The rules as the window lists them, each by its place: in their order,
/// DEFAULT last.
fn display_order(rules: &[MonsterRule]) -> Vec<usize> {
    let places =
        |default: bool| (0..rules.len()).filter(move |at| rules[*at].is_default() == default);
    places(false).chain(places(true)).collect()
}

/// A rule as the window calls it.
pub(super) fn rule_name(rule: &MonsterRule) -> String {
    if rule.is_default() {
        return EVERYTHING_ELSE.to_owned();
    }
    rule.plain_name()
        .or_else(|| {
            let species = rule.compiled()?.whole_species()?;
            Some(format!("every {species}"))
        })
        .unwrap_or_else(|| rule.expression().to_owned())
}

/// An element in words.
pub(super) fn damage_words(value: MonsterDamageType) -> String {
    match value {
        MonsterDamageType::Auto => AUTOMATIC.to_owned(),
        MonsterDamageType::Electric => "Lightning".to_owned(),
        MonsterDamageType::VoidBasic | MonsterDamageType::Nether => "Void".to_owned(),
        MonsterDamageType::DrainAuto => "Drain".to_owned(),
        MonsterDamageType::PlayerAuto => "Same as the attack".to_owned(),
        MonsterDamageType::Fists => "Tusker fists".to_owned(),
        other => format!("{other:?}"),
    }
}

/// A cycle's values as a menu offers them: the ones that are no element
/// first, then the rest in the cycle's order.
fn damage_names(cycle: &[MonsterDamageType]) -> Vec<String> {
    let (choices, elements): (Vec<MonsterDamageType>, Vec<MonsterDamageType>) =
        cycle.iter().copied().partition(|value| {
            matches!(
                value,
                MonsterDamageType::None | MonsterDamageType::Auto | MonsterDamageType::PlayerAuto
            )
        });
    choices
        .into_iter()
        .chain(elements)
        .map(damage_words)
        .collect()
}

/// The element of `cycle` a menu calls `words`.
fn damage_called(cycle: &[MonsterDamageType], words: &str) -> Option<MonsterDamageType> {
    cycle
        .iter()
        .copied()
        .find(|value| damage_words(*value) == words)
}

fn priority_words(priority: i32) -> String {
    PRIORITIES
        .iter()
        .find(|(value, _)| *value == priority)
        .map_or_else(|| priority.to_string(), |(_, words)| (*words).to_owned())
}

/// A whole number with its thousands set apart.
fn grouped(value: i32) -> String {
    let digits = value.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

const SEPARATOR: &str = " \u{B7} ";

/// What the database knows of a monster: its species, its health and what
/// it is weakest to; nothing it does not have.
fn monster_facts(name: &str, facts: &MonsterFactTable) -> Vec<String> {
    let mut parts = Vec::new();
    let species = facts.species(name);
    if !species.is_empty() {
        parts.push(species);
    }
    let health = facts.maximum_health(name);
    if health > 0 {
        parts.push(format!("{} health", grouped(health)));
    }
    parts.extend(weakness(facts.database().damage_preferences(name)));
    parts
}

/// The first three elements, the ones that hurt most.
fn weakness(elements: &[MonsterDamageType]) -> Option<String> {
    let names: Vec<String> = elements
        .iter()
        .take(3)
        .map(|element| damage_words(*element).to_lowercase())
        .collect();
    (!names.is_empty()).then(|| format!("weak to {}", names.join(", ")))
}

/// The name a suggestion is shown by.
fn suggestion_name(suggestion: Suggestion, facts: &MonsterFactTable) -> String {
    match suggestion {
        Suggestion::Monster(at) => facts
            .database()
            .monster_names()
            .get(at)
            .cloned()
            .unwrap_or_default(),
        Suggestion::Species(species) => {
            format!("every {}", facts.species_word(species).unwrap_or_default())
        }
    }
}

/// The spec of the rule a suggestion makes.
fn suggestion_spec(suggestion: Suggestion, facts: &MonsterFactTable) -> String {
    match suggestion {
        Suggestion::Monster(_) => escape_monster_literal(&suggestion_name(suggestion, facts)),
        Suggestion::Species(species) => format!(
            "species=={}",
            escape_monster_literal(facts.species_word(species).unwrap_or_default())
        ),
    }
}

/// A suggestion with what the database knows of it.
fn describe(suggestion: Suggestion, facts: &MonsterFactTable) -> String {
    let name = suggestion_name(suggestion, facts);
    let known = match suggestion {
        Suggestion::Monster(_) => monster_facts(&name, facts),
        Suggestion::Species(species) => facts
            .database()
            .species_damages
            .get(&species)
            .and_then(|elements| weakness(elements))
            .into_iter()
            .collect(),
    };
    std::iter::once(name)
        .chain(known)
        .collect::<Vec<_>>()
        .join(SEPARATOR)
}

/// A theme's colour as a bound colour list has it.
pub(super) fn argb(color: &ac_plugin_abi::ui::Color) -> u32 {
    u32::from_be_bytes([0xFF, color.r, color.g, color.b])
}

/// The colours the window picks itself, for the theme's face.
struct Colors {
    text: u32,
    muted: u32,
    /// A rule never used.
    never_used: u32,
    /// A name no monster has.
    unknown: u32,
}

impl Colors {
    fn of(theme: &ac_plugin_abi::ui::ThemeInfo) -> Self {
        let (never_used, unknown) = if theme.is_light() {
            (0xFFB3_261E, 0xFF8A_5A00)
        } else {
            (0xFFFF_8A80, 0xFFE5_B567)
        };
        let (text, muted) = theme
            .palette
            .as_ref()
            .map_or((0xFFE8_DEC3, 0xFFC7_B98F), |palette| {
                (argb(&palette.text), argb(&palette.muted))
            });
        Self {
            text,
            muted,
            never_used,
            unknown,
        }
    }
}

pub(super) fn value(cx: &mut TankCx<'_>, name: &str) -> Option<UiValue> {
    if let Some((_, _, flag)) = SWITCHES.iter().find(|(binding, _, _)| *binding == name) {
        return b(cx.chosen_actions().flags.intersects(*flag));
    }
    match name {
        "MonsterRulesShown" => b(cx.client.mag().ui_view_visible(WINDOW)),

        // The box.
        "MonsterRulesDraft" => t(cx.core.panel.monster_rules.draft.clone()),
        "MonsterRulesGhostText" => t(cx.ghost_text()),
        "MonsterRulesSuggestionText" => t(cx.suggestion_text()),
        "MonsterRulesAlsoText" => t(cx.also_text()),
        "MonsterRulesNearbyNames" => tl(cx.unlisted_nearby()),
        "MonsterRulesNearbyCaption" => t(match cx.unlisted_nearby().len() {
            0 => "None nearby".to_owned(),
            count => format!("Nearby ({count})"),
        }),
        "MonsterRulesHasNearby" => b(!cx.unlisted_nearby().is_empty()),

        // The list.
        "MonsterRulesMarks" => {
            cx.go_on_with_listing();
            tl(cx.rules_shown(|listing, at| {
                match listing.problems.problem(at) {
                    None => "",
                    Some(RuleProblem::NotListed) => "?",
                    Some(_) => "!",
                }
                .to_owned()
            }))
        }
        "MonsterRulesNames" => tl(cx.rules_shown(|listing, at| listing.names[at].clone())),
        "MonsterRulesNameColors" => {
            let colors = Colors::of(&cx.client.theme());
            Some(UiValue::UintList(cx.rules_shown(
                |listing, at| match listing.problems.problem(at) {
                    None => colors.text,
                    Some(RuleProblem::NotListed) => colors.unknown,
                    Some(_) => colors.never_used,
                },
            )))
        }
        "MonsterRulesDamages" => {
            let rules = &cx.core.settings.combat.rules;
            tl(display_order(rules)
                .into_iter()
                .map(|at| damage_words(rules[at].actions().damage_type))
                .collect())
        }
        "SelectedMonsterRulesRow" => {
            let chosen = cx.chosen_rule();
            i(display_order(&cx.core.settings.combat.rules)
                .iter()
                .position(|at| Some(*at) == chosen)
                .and_then(|row| i32::try_from(row).ok())
                .unwrap_or(-1))
        }
        // The buttons under it.
        "MonsterRuleCanDelete" => b(cx.why_not_delete().is_none()),
        "MonsterRuleDeleteHint" => t(cx
            .why_not_delete()
            .unwrap_or_else(|| format!("Delete the rule for {}.", cx.chosen_name()))),
        "MonsterRulesCanUndo" => b(cx.core.panel.monster_rules.removed.is_some()),
        "MonsterRulesUndoHint" => t(match &cx.core.panel.monster_rules.removed {
            Some((_, rule)) => format!("Put {} back in its place.", rule_name(rule)),
            None => "No rule was deleted in this window yet.".to_owned(),
        }),
        "MonsterRuleCanMoveUp" => b(cx.move_goes_to(false).is_ok()),
        "MonsterRuleMoveUpHint" => t(cx
            .move_goes_to(false)
            .err()
            .unwrap_or_else(|| "Try this rule before the one above it.".to_owned())),
        "MonsterRuleCanMoveDown" => b(cx.move_goes_to(true).is_ok()),
        "MonsterRuleMoveDownHint" => t(cx
            .move_goes_to(true)
            .err()
            .unwrap_or_else(|| "Try this rule after the one below it.".to_owned())),

        // The chosen rule.
        "MonsterRuleTitle" => t(cx.chosen_name()),
        "MonsterRuleNote" => t(cx.chosen_note().0),
        "MonsterRuleNoteColor" => {
            let colors = Colors::of(&cx.client.theme());
            Some(UiValue::Uint(match cx.chosen_note().1 {
                NoteKind::Plain => colors.muted,
                NoteKind::NeverUsed => colors.never_used,
                NoteKind::Unknown => colors.unknown,
            }))
        }
        "MonsterRulePriority" => t(priority_words(cx.chosen_actions().priority)),
        "MonsterRulePriorityNames" => tl(PRIORITIES
            .iter()
            .map(|(_, words)| (*words).to_owned())
            .collect()),
        "MonsterRuleDamage" => t(damage_words(cx.chosen_actions().damage_type)),
        "MonsterRuleDamageNames" => tl(damage_names(&MONSTER_DAMAGE_CYCLE)),
        "MonsterRuleExtraVulnerability" => t(damage_words(cx.chosen_actions().extra_vulnerability)),
        "MonsterRuleExtraVulnerabilityNames" => {
            tl(damage_names(&MONSTER_EXTRA_VULNERABILITY_CYCLE))
        }
        "MonsterRulePetDamage" => t(damage_words(cx.chosen_actions().pet_damage_type)),
        "MonsterRulePetDamageNames" => tl(damage_names(&MONSTER_PET_DAMAGE_CYCLE)),
        "MonsterRuleWeaponNames" => tl(cx.equipment_names(&WEAPON_MODES)),
        "MonsterRuleOffhandNames" => tl(cx.equipment_names(&OFFHAND_MODES)),
        "MonsterRuleWeapon" => t(cx.chosen_equipment(false)),
        "MonsterRuleOffhand" => t(cx.chosen_equipment(true)),
        _ => None,
    }
}

/// Whether a handler is about what stands in the box alone, which no rule
/// and no setting depends on.
pub(super) fn is_for_the_box(name: &str) -> bool {
    matches!(
        name,
        "SetMonsterRulesDraft" | "PreviousMonsterSuggestion" | "NextMonsterSuggestion"
    )
}

pub(super) fn act(cx: &mut TankCx<'_>, name: &str, arg: &Arg) -> bool {
    if let Some((_, _, flag)) = SWITCHES.iter().find(|(_, handler, _)| *handler == name) {
        let flag = *flag;
        cx.change_chosen(|actions| {
            actions.flags = MonsterActionFlags(actions.flags.0 ^ flag.0);
        });
        return true;
    }
    match name {
        // The box.
        "SetMonsterRulesDraft" => cx.type_monster(arg.text()),
        "SubmitMonsterRulesDraft" => {
            cx.type_monster(arg.text());
            cx.enter_monster();
        }
        "PreviousMonsterSuggestion" => cx.step_suggestion(false),
        "NextMonsterSuggestion" => cx.step_suggestion(true),
        "AddMonsterRulesDraft" => {
            let draft = cx.core.panel.monster_rules.draft.trim().to_owned();
            if draft.is_empty() {
                cx.add_monster_selected_in_world();
            } else {
                cx.add_from_box(&draft);
            }
        }
        "AddSelectedToMonsterRules" => cx.add_monster_selected_in_world(),
        "AddNearbyToMonsterRules" => cx.add_monster_named(arg.text()),

        // The list.
        "SelectMonsterRulesRow" => {
            if let Some(at) = cx.rule_at_row(arg.int()) {
                cx.core.panel.monster_rules.selected = at;
            }
        }
        "DeleteChosenMonsterRule" => cx.delete_chosen_rule(),
        "UndoMonsterRuleDelete" => cx.undo_delete(),
        "MoveChosenMonsterRuleUp" => cx.move_chosen_rule(false),
        "MoveChosenMonsterRuleDown" => cx.move_chosen_rule(true),

        // The chosen rule.
        "SetMonsterRulePriority" => {
            if let Some((priority, _)) = PRIORITIES.iter().find(|(_, words)| *words == arg.text()) {
                cx.change_chosen(|actions| actions.priority = *priority);
            }
        }
        "SetMonsterRuleDamage" => {
            if let Some(damage) = damage_called(&MONSTER_DAMAGE_CYCLE, arg.text()) {
                cx.change_chosen(|actions| actions.damage_type = damage);
            }
        }
        "SetMonsterRuleExtraVulnerability" => {
            if let Some(damage) = damage_called(&MONSTER_EXTRA_VULNERABILITY_CYCLE, arg.text()) {
                cx.change_chosen(|actions| actions.extra_vulnerability = damage);
            }
        }
        "SetMonsterRulePetDamage" => {
            if let Some(damage) = damage_called(&MONSTER_PET_DAMAGE_CYCLE, arg.text()) {
                cx.change_chosen(|actions| actions.pet_damage_type = damage);
            }
        }
        "SetMonsterRuleWeapon" => cx.choose_equipment(false, arg.text()),
        "SetMonsterRuleOffhand" => cx.choose_equipment(true, arg.text()),
        _ => return false,
    }
    true
}

/// What the line under the rule's name is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteKind {
    Plain,
    NeverUsed,
    Unknown,
}

impl TankCx<'_> {
    /// Reads the monsters near the character, while the window is shown and
    /// twice a second at most, and learns their species' words for itself.
    pub(crate) fn look_for_nearby_monsters(&mut self, elapsed_seconds: f64) {
        let state = &mut self.core.panel.monster_rules;
        state.nearby_due -= elapsed_seconds.max(0.0);
        if state.nearby_due > 0.0 {
            return;
        }
        state.nearby_due = NEARBY_SECONDS;
        if !self.client.mag().ui_view_visible(WINDOW) {
            return;
        }
        let mut targets = self.client.rules().hostile_targets(f32::MAX);
        targets.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        let mut names: Vec<String> = Vec::new();
        for target in targets {
            (self.core.panel.monster_rules.facts)
                .learn(target.species_id, Some(&target.species_name));
            if !casing::is_white_space_only(&target.name)
                && !names
                    .iter()
                    .any(|name| ordinal::equals_ignore_case(name, &target.name))
            {
                names.push(target.name);
            }
        }
        self.core.panel.monster_rules.set_nearby(names);
    }

    // ── The list ────────────────────────────────────────────────────────

    /// Once a push: the search for the rules' problems goes on, with one
    /// more regex.
    fn go_on_with_listing(&mut self) {
        self.listing();
        let core = &mut *self.core;
        let combat = &core.settings.combat;
        let state = &mut core.panel.monster_rules;
        if let Some(listing) = &mut state.listing
            && !listing.problems.is_done(combat.rules.len())
        {
            state.patterns.allow(1);
            listing.problems.go_on(
                &combat.rules,
                &state.facts,
                &state.patterns,
                PROBLEM_WORK_A_PUSH,
            );
        }
    }

    /// What the list says of the rules, worked out again only when their
    /// specs or the species met changed (a new database forgets it).
    fn listing(&mut self) -> &Listing {
        let core = &mut *self.core;
        let rules = &core.settings.combat.rules;
        let state = &mut core.panel.monster_rules;
        state.hear_from(&core.settings.combat.monster_facts);
        let facts = &state.facts;
        let is_current = state.listing.as_ref().is_some_and(|listing| {
            listing.words_revision == facts.words_revision()
                && listing.specs.len() == rules.len()
                && (listing.specs.iter().zip(rules)).all(|(spec, rule)| spec == rule.expression())
        });
        if !is_current {
            state.listing = None;
        }
        state.listing.get_or_insert_with(|| {
            let plain: Vec<Option<String>> = rules.iter().map(MonsterRule::plain_name).collect();
            Listing {
                specs: rules
                    .iter()
                    .map(|rule| rule.expression().to_owned())
                    .collect(),
                words_revision: facts.words_revision(),
                named: (plain.iter().flatten())
                    .map(|name| fold_ignore_case(name.trim()))
                    .collect(),
                plain,
                names: rules.iter().map(rule_name).collect(),
                problems: ProblemSearch::default(),
            }
        })
    }

    /// One thing of each rule, in the window's order.
    fn rules_shown<T>(&mut self, of: impl Fn(&Listing, usize) -> T) -> Vec<T> {
        let order = display_order(&self.core.settings.combat.rules);
        let listing = self.listing();
        order.into_iter().map(|at| of(listing, at)).collect()
    }

    /// The place of the rule in the window's `row`.
    fn rule_at_row(&self, row: i32) -> Option<usize> {
        let order = display_order(&self.core.settings.combat.rules);
        self::row(row, order.len()).map(|row| order[row])
    }

    /// The place of the chosen rule; the last one when the choice is past
    /// the end, none without rules.
    fn chosen_rule(&self) -> Option<usize> {
        let last = self.core.settings.combat.rules.len().checked_sub(1)?;
        Some(self.core.panel.monster_rules.selected.min(last))
    }

    /// The chosen rule as the window calls it.
    fn chosen_name(&self) -> String {
        self.chosen_rule()
            .map(|at| rule_name(&self.core.settings.combat.rules[at]))
            .unwrap_or_default()
    }

    /// Why the chosen rule cannot be deleted; none when it can.
    fn why_not_delete(&self) -> Option<String> {
        let can = self
            .chosen_rule()
            .is_some_and(|at| !self.core.settings.combat.rules[at].is_default());
        (!can).then(|| format!("{EVERYTHING_ELSE} cannot be deleted."))
    }

    /// Delete: the chosen rule goes, and can be put back. The rule the
    /// window then lists in its place is chosen, or the one before it when
    /// only "Everything else" is left below.
    fn delete_chosen_rule(&mut self) {
        let Some(at) = self.chosen_rule() else {
            return;
        };
        let shown_in = display_order(&self.core.settings.combat.rules)
            .iter()
            .position(|rule| *rule == at);
        let Some(removed) = self.remove_monster_rule(at) else {
            return;
        };
        let rules = &self.core.settings.combat.rules;
        let named = rules.iter().filter(|rule| !rule.is_default()).count();
        let next = shown_in
            .map(|row| row.min(named.saturating_sub(1)))
            .and_then(|row| display_order(rules).get(row).copied());
        let state = &mut self.core.panel.monster_rules;
        state.selected = next.unwrap_or(state.selected);
        let name = rule_name(&removed);
        state.removed = Some((at, removed));
        self.say(format!("Deleted {name}. Undo delete puts it back."));
    }

    /// Undo delete: the last rule deleted here goes back to its place, as it
    /// was, whatever was listed meanwhile.
    fn undo_delete(&mut self) {
        let Some((at, rule)) = self.core.panel.monster_rules.removed.take() else {
            return;
        };
        let name = rule_name(&rule);
        let rules = &mut self.core.settings.combat.rules;
        let at = at.min(rules.len());
        rules.insert(at, rule);
        self.core.panel.monster_rules.selected = at;
        self.say(format!("Put back {name}."));
        self.core.request_profile_save();
    }

    /// The place Move up or Move down takes the chosen rule to: that of the
    /// one the window lists before or after it. DEFAULT keeps its place in
    /// the rules, wherever that is.
    ///
    /// # Errors
    /// It cannot move: why, in words.
    fn move_goes_to(&self, down: bool) -> Result<usize, String> {
        let rules = &self.core.settings.combat.rules;
        let named: Vec<usize> = (0..rules.len())
            .filter(|place| !rules[*place].is_default())
            .collect();
        let chosen = self.chosen_rule();
        let Some(shown) = named.iter().position(|place| Some(*place) == chosen) else {
            return Err(format!("{EVERYTHING_ELSE} is always last."));
        };
        let (row, end) = if down {
            (Some(shown + 1), "last")
        } else {
            (shown.checked_sub(1), "first")
        };
        row.and_then(|row| named.get(row).copied())
            .ok_or_else(|| format!("{} is already {end}.", self.chosen_name()))
    }

    /// Move up, Move down: the chosen rule changes places and stays chosen.
    fn move_chosen_rule(&mut self, down: bool) {
        let (Some(at), Ok(neighbour)) = (self.chosen_rule(), self.move_goes_to(down)) else {
            return;
        };
        let notice = format!("Moved {}.", self.chosen_name());
        // The choice is the rule shown, also when it was kept past the end.
        self.core.panel.monster_rules.selected = at;
        self.swap_monster_rules(at, neighbour);
        self.say(notice);
    }

    // ── The chosen rule ─────────────────────────────────────────────────

    fn chosen_actions(&self) -> MonsterRuleActions {
        self.chosen_rule()
            .map(|at| self.core.settings.combat.rules[at].actions().clone())
            .unwrap_or_default()
    }

    fn change_chosen(&mut self, change: impl FnOnce(&mut MonsterRuleActions)) {
        let Some(at) = self.chosen_rule().and_then(|at| i32::try_from(at).ok()) else {
            return;
        };
        self.update_monster_actions_at(at, |mut actions| {
            change(&mut actions);
            actions
        });
    }

    /// The line under the rule's name: why it may never be used, else what
    /// it is for.
    fn chosen_note(&mut self) -> (String, NoteKind) {
        let Some(at) = self.chosen_rule() else {
            return (String::new(), NoteKind::Plain);
        };
        let listing = self.listing();
        match listing.problems.problem(at) {
            Some(RuleProblem::HiddenBy(earlier)) => {
                let earlier = &listing.names[earlier];
                return (
                    format!("Never used: {earlier}, above it, always matches first."),
                    NoteKind::NeverUsed,
                );
            }
            Some(RuleProblem::SecondDefault) => {
                return (
                    "Never used: the rule for everything else above it is.".to_owned(),
                    NoteKind::NeverUsed,
                );
            }
            Some(RuleProblem::Unreadable) => {
                return (
                    "Never used: this expression cannot be read.".to_owned(),
                    NoteKind::NeverUsed,
                );
            }
            Some(RuleProblem::NotListed) => {
                return (
                    "Not in the monster list: this rule may never match.".to_owned(),
                    NoteKind::Unknown,
                );
            }
            None => {}
        }
        let plain = listing.plain[at].clone();
        let combat = &self.core.settings.combat;
        let rule = &combat.rules[at];
        if rule.is_default() {
            let text = "Used for every monster no other rule matches.";
            return (text.to_owned(), NoteKind::Plain);
        }
        let text = match plain {
            Some(name) => {
                monster_facts(&name, &self.core.panel.monster_rules.facts).join(SEPARATOR)
            }
            None => format!("Used when {}", rule.expression()),
        };
        (text, NoteKind::Plain)
    }

    /// [`Self::name_equipment`], worked out again only when the Items page's
    /// rows changed.
    fn equipment(&mut self) -> &[NamedItem] {
        let combat = &self.core.settings.combat;
        let rows = &self.core.panel.items;
        let kept = self.core.panel.monster_rules.equipment.take();
        let kept = match kept {
            Some(kept)
                if kept.listed_ids == combat.combat_item_order_ids
                    && kept.listed_names.iter().eq(combat.combat_item_names.iter())
                    && kept.row_ids == rows.object_ids
                    && kept.row_names == rows.held_names
                    && kept.row_hands == rows.hands =>
            {
                kept
            }
            _ => Equipment {
                listed_ids: combat.combat_item_order_ids.clone(),
                listed_names: combat.combat_item_names.iter().cloned().collect(),
                row_ids: rows.object_ids.clone(),
                row_names: rows.held_names.clone(),
                row_hands: rows.hands.clone(),
                items: self.name_equipment(),
            },
        };
        &self.core.panel.monster_rules.equipment.insert(kept).items
    }

    /// The Items page's items as a rule's weapon and off hand menus name
    /// them: as the page does, items it names alike told apart by a number.
    /// A summoning essence is held in no hand, so it is not among them.
    fn name_equipment(&mut self) -> Vec<NamedItem> {
        // How many items were named each name so far.
        let mut given: HashMap<String, usize> = WEAPON_MODES
            .iter()
            .chain(&OFFHAND_MODES)
            .map(|(_, words)| ((*words).to_owned(), 1))
            .collect();
        self.monster_equipment_choices()
            .into_iter()
            .map(|choice| {
                let shown = self.item_display_name(choice.0, &choice.1);
                let mut unique = shown.clone();
                while let Some(count) = given.get_mut(&unique) {
                    *count += 1;
                    unique = format!("{shown} ({count})");
                }
                given.insert(unique.clone(), 1);
                (choice, unique)
            })
            .collect()
    }

    /// The chosen rule's weapon or off hand, in words.
    fn chosen_equipment(&mut self, offhand: bool) -> String {
        let actions = self.chosen_actions();
        let (object_id, name, mode) = if offhand {
            (
                actions.offhand_object_id,
                actions.offhand_name.clone(),
                actions.secondary_equip_raw,
            )
        } else {
            (
                actions.weapon_object_id,
                actions.weapon_name.clone(),
                actions.weapon_to_use_raw,
            )
        };
        if object_id == 0 && casing::is_white_space_only(&name) {
            return modes(offhand)
                .iter()
                .find(|(value, _)| *value == mode)
                .map_or(AUTOMATIC, |(_, words)| words)
                .to_owned();
        }
        let named = self.equipment();
        let choices: Vec<(u32, String)> = named.iter().map(|(choice, _)| choice.clone()).collect();
        match equipment_choice(&actions, offhand, &choices) {
            Some(at) => named[at].1.clone(),
            None => {
                // The menus leave essences out, but a rule may still hold one.
                let owned = self.client.rules().owned_items_shared();
                let essence = owned
                    .iter()
                    .find(|item| match object_id {
                        0 => item.name == name,
                        id => item.object_id == id,
                    })
                    .is_some_and(is_pet_device);
                let why = if essence {
                    "a summoning essence"
                } else {
                    "not on the Items page"
                };
                format!("{} ({why})", self.item_display_name(object_id, &name))
            }
        }
    }

    /// What a weapon or off hand menu offers: its modes, then the items.
    fn equipment_names(&mut self, modes: &[(i32, &str)]) -> Vec<String> {
        let items = self.equipment().iter().map(|(_, name)| name.clone());
        modes
            .iter()
            .map(|(_, words)| (*words).to_owned())
            .chain(items)
            .collect()
    }

    fn choose_equipment(&mut self, offhand: bool, words: &str) {
        if let Some((mode, _)) = modes(offhand).iter().find(|(_, name)| *name == words) {
            self.change_chosen(|actions| {
                if offhand {
                    actions.set_offhand_mode(*mode);
                } else {
                    actions.set_weapon_mode(*mode);
                }
            });
            return;
        }
        // Asked again, not kept: the pick is the very object listed now.
        let choice = self
            .name_equipment()
            .into_iter()
            .find(|(_, name)| name == words)
            .map(|(choice, _)| choice);
        if let Some(choice) = choice {
            self.change_chosen(|actions| set_equipment(actions, offhand, choice));
        }
    }

    // ── The box ─────────────────────────────────────────────────────────

    /// The rule that lists `spec` already, also when it spells the same
    /// name with other escapes.
    fn rule_listing(&mut self, spec: &str) -> Option<usize> {
        if let Some(listed) = listed_rule(&self.core.settings.combat.rules, spec) {
            return Some(listed);
        }
        let name = MonsterExpression::compile(spec).ok()?.plain_name()?;
        self.listing().plain.iter().position(|plain| {
            plain
                .as_ref()
                .is_some_and(|plain| ordinal::equals_ignore_case(plain, &name))
        })
    }

    /// The nearby monsters no plain-name rule lists.
    fn unlisted_nearby(&mut self) -> Vec<String> {
        let nearby = self.core.panel.monster_rules.nearby.clone();
        let listing = self.listing();
        nearby
            .into_iter()
            .filter(|name| !listing.named.contains(&fold_ignore_case(name.trim())))
            .collect()
    }

    /// The box holds `text` now.
    fn type_monster(&mut self, text: &str) {
        let state = &mut self.core.panel.monster_rules;
        let refused = std::mem::take(&mut state.put_back);
        if let PutBack::WhenEmptied(refused) = refused
            && text.is_empty()
        {
            // The client's doing, not the player's.
            state.draft.clear();
            state.put_back = PutBack::In {
                seconds: PUT_BACK_SECONDS,
                text: refused,
                searched: state.searched.take(),
            };
            return;
        }
        if state.draft != text {
            text.clone_into(&mut state.draft);
            state.noticed_over = None;
        }
    }

    /// Says what an action did.
    fn say(&mut self, notice: String) {
        let over = self.offer().line().to_owned();
        let state = &mut self.core.panel.monster_rules;
        state.notice = notice;
        state.noticed_over = Some(over);
    }

    /// What the typed text stands for, searched again only when the text,
    /// the monsters near or the species met changed (a new database forgets
    /// it). While the text stays, so does the chosen match.
    fn searched(&mut self) -> &mut Searched {
        let core = &mut *self.core;
        let state = &mut core.panel.monster_rules;
        state.hear_from(&core.settings.combat.monster_facts);
        let facts = &state.facts;
        let last = state
            .searched
            .take()
            .filter(|last| last.text == state.draft);
        let searched = match last {
            Some(last)
                if last.nearby_revision == state.nearby_revision
                    && last.words_revision == facts.words_revision() =>
            {
                last
            }
            last => {
                // Nothing typed needs no order, and the first push is the
                // dearest.
                let order = if state.draft.is_empty() {
                    &NameOrder::default()
                } else {
                    (state.name_order).get_or_insert_with(|| NameOrder::of(facts))
                };
                let answer = suggest::search(&state.draft, facts, order, &state.nearby);
                let chosen = match (&answer, last.and_then(|last| last.chosen())) {
                    (Answer::Matches(matches), Some(chosen)) => {
                        matches.iter().position(|found| *found == chosen)
                    }
                    _ => None,
                };
                Searched {
                    text: state.draft.clone(),
                    nearby_revision: state.nearby_revision,
                    words_revision: facts.words_revision(),
                    answer,
                    chosen: chosen.unwrap_or(0),
                }
            }
        };
        state.searched.insert(searched)
    }

    /// Up, Down: the match before or after, stopping at the ends.
    fn step_suggestion(&mut self, down: bool) {
        let searched = self.searched();
        if let Answer::Matches(matches) = &searched.answer {
            searched.chosen = if down {
                (searched.chosen + 1).min(matches.len().saturating_sub(1))
            } else {
                searched.chosen.saturating_sub(1)
            };
            self.core.panel.monster_rules.noticed_over = None;
        }
    }

    /// The typed text and the rest of the chosen name, for the grey text
    /// behind the box; nothing when the name does not start with the text
    /// or may not fit.
    fn ghost_text(&mut self) -> String {
        let Some(chosen @ Suggestion::Monster(_)) = self.searched().chosen() else {
            return String::new();
        };
        let name = suggestion_name(chosen, &self.core.panel.monster_rules.facts);
        let draft = &self.core.panel.monster_rules.draft;
        let rest: String = name.chars().skip(draft.chars().count()).collect();
        if rest.is_empty()
            || !ordinal::starts_with_ignore_case(&name, draft)
            || name.chars().count() * CHARACTER_WIDTH > BOX_TEXT_WIDTH
        {
            return String::new();
        }
        format!("{draft}{rest}")
    }

    /// What Enter does now.
    fn offer(&mut self) -> Offer {
        let searched = self.searched();
        let chosen = searched.chosen();
        let same = |text: String| Offer::Nothing {
            line: text.clone(),
            why: text,
        };
        let nothing = |line: &str, why: String| Offer::Nothing {
            line: line.to_owned(),
            why,
        };
        let is_expression = match &searched.answer {
            Answer::Matches(_) => false,
            Answer::Expression => true,
            Answer::Empty => return same(String::new()),
            Answer::BadExpression(error) => return same(error.clone()),
            Answer::NoMatch => {
                let typed = shortened(self.core.panel.monster_rules.draft.trim());
                let why = format!("No monster matches \"{typed}\".");
                return nothing("No monster matches. Add uses your text as typed.", why);
            }
            Answer::NoDatabase => {
                return nothing(
                    "Monster list not downloaded yet. Add uses your text as typed.",
                    "The monster list is not downloaded yet.".to_owned(),
                );
            }
        };
        let state = &self.core.panel.monster_rules;
        let (spec, name, line) = match chosen {
            Some(chosen) => (
                suggestion_spec(chosen, &state.facts),
                suggestion_name(chosen, &state.facts),
                format!("Enter adds: {}", describe(chosen, &state.facts)),
            ),
            None if is_expression => {
                let typed = state.draft.trim().to_owned();
                let line = "Enter adds this expression as typed.".to_owned();
                (typed.clone(), typed, line)
            }
            None => return same(String::new()),
        };
        match self.rule_listing(&spec) {
            Some(at) => Offer::Listed {
                at,
                line: format!("{} is already listed.", shortened(&name)),
            },
            None => Offer::Adds { spec, line },
        }
    }

    /// The line under the box: what Enter adds, whatever was done before;
    /// when it adds nothing, what the last action did, and why not.
    fn suggestion_text(&mut self) -> String {
        if casing::is_white_space_only(&self.core.panel.monster_rules.draft) {
            return self.core.panel.monster_rules.notice.clone();
        }
        let offer = self.offer();
        let state = &self.core.panel.monster_rules;
        match &offer {
            Offer::Listed { line, .. } | Offer::Nothing { line, .. }
                if state.noticed_over.as_ref() == Some(line) =>
            {
                state.notice.clone()
            }
            offer => offer.line().to_owned(),
        }
    }

    /// The line below it: what the last action did when the first line has
    /// no room for it, else the matches after the chosen one.
    fn also_text(&mut self) -> String {
        if !casing::is_white_space_only(&self.core.panel.monster_rules.draft)
            && self.core.panel.monster_rules.noticed_over.is_some()
            && let Offer::Adds { line, .. } = self.offer()
            && self.core.panel.monster_rules.noticed_over == Some(line)
        {
            return self.core.panel.monster_rules.notice.clone();
        }
        self.other_matches()
    }

    /// The matches after the chosen one.
    fn other_matches(&mut self) -> String {
        let searched = self.searched();
        let Answer::Matches(matches) = &searched.answer else {
            return String::new();
        };
        let after: Vec<Suggestion> = matches
            .iter()
            .skip(searched.chosen + 1)
            .take(ALSO_SHOWN)
            .copied()
            .collect();
        if after.is_empty() {
            return String::new();
        }
        let facts = &self.core.panel.monster_rules.facts;
        let names: Vec<String> = after
            .into_iter()
            .map(|found| suggestion_name(found, facts))
            .collect();
        format!("Also: {}", names.join(SEPARATOR))
    }

    /// Enter: adds what the line says. When it adds nothing it says why, and
    /// the text comes back.
    fn enter_monster(&mut self) {
        let typed = self.core.panel.monster_rules.draft.clone();
        if casing::is_white_space_only(&typed) {
            return;
        }
        let why = match self.offer() {
            Offer::Adds { spec, .. } => {
                if self.add_from_box(&spec) {
                    return;
                }
                self.core.panel.monster_rules.notice.clone()
            }
            Offer::Listed { at, line } => {
                self.core.panel.monster_rules.selected = at;
                line
            }
            Offer::Nothing { why, .. } => why,
        };
        self.say(format!("{why} Nothing was added."));
        self.core.panel.monster_rules.put_back = PutBack::WhenEmptied(typed);
    }

    /// A text Enter did not add is the box's again, after its wait.
    pub(crate) fn put_typed_text_back(&mut self, elapsed_seconds: f64) {
        let state = &mut self.core.panel.monster_rules;
        let PutBack::In {
            seconds,
            text,
            searched,
        } = &mut state.put_back
        else {
            return;
        };
        *seconds -= elapsed_seconds.max(0.0);
        if *seconds <= 0.0 {
            state.draft = std::mem::take(text);
            state.searched = searched.take();
            state.put_back = PutBack::Nothing;
        }
    }

    /// Adds a rule from the box, which is emptied; a text that cannot be
    /// added stays. Whether it was added.
    fn add_from_box(&mut self, spec: &str) -> bool {
        let added = self.add_to_rules(spec);
        if added {
            self.core.panel.monster_rules.draft.clear();
        }
        added
    }

    /// Adds a rule for one monster by its name.
    fn add_monster_named(&mut self, name: &str) {
        if !casing::is_white_space_only(name) {
            self.add_to_rules(&escape_monster_literal(name));
        }
    }

    /// Add selected: the monster selected in the world.
    fn add_monster_selected_in_world(&mut self) {
        match self.resolve_selected_monster_name() {
            Some(name) => self.add_monster_named(&name),
            None => self.say("Select a monster in the world first.".to_owned()),
        }
    }

    /// Adds a rule and chooses it, or the one that lists it already, and
    /// says what happened; whether it was added.
    fn add_to_rules(&mut self, spec: &str) -> bool {
        let (chosen, notice, added) = if let Some(listed) = self.rule_listing(spec) {
            let name = shortened(&rule_name(&self.core.settings.combat.rules[listed]));
            (Some(listed), format!("{name} is already listed."), false)
        } else if let Err(error) = self.append_monster_rule(spec) {
            (None, error, false)
        } else {
            let rules = &self.core.settings.combat.rules;
            let name = shortened(&rules.last().map(rule_name).unwrap_or_default());
            (Some(rules.len() - 1), format!("Added {name}."), true)
        };
        let state = &mut self.core.panel.monster_rules;
        state.selected = chosen.unwrap_or(state.selected);
        self.say(notice);
        added
    }
}
