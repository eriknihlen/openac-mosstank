//! Combat pets (`PetAutomation.cs`, `PetDeviceCatalog.cs`,
//! `SummonPetRule.cs`): which essence to summon with for which monster
//! ([`select_pet`]), which essence to top up with which spirit
//! ([`try_select_refill`]), the refill rule ([`PetRefillRule`]) and the
//! summon rule that runs beside the main list ([`SummonPetRule`]).

use std::collections::HashSet;

use ac_plugin_abi::CharacterInfo;
use ac_plugin_abi::character::Training;
use ac_plugin_abi::combat::CombatTarget;
use ac_plugin_abi::items::{InventoryItem, ItemStatus, ItemUseCompletion};
use ac_plugin_abi::world::ItemProperties;
use mosstank_automation::surface::SUMMONING_COOLDOWN_ID;
use mosstank_automation::{Automation, RoomAhead};
use mosstank_data::damage::MonsterDamageType;
use mosstank_data::pet_damage::essence_score;
use mosstank_dotnet::text::ordinal;
use mosstank_meta::scheduler::MacroPassContext;
use mosstank_settings::model::{CombatSettings, PetRangeMode};

use crate::hunt::{self, HuntRole, HuntScope};

/// The character level an item asks for before it can be used.
pub const USE_REQUIRES_LEVEL_PROPERTY: u32 = 369;
/// An item's remaining uses.
pub const STRUCTURE_PROPERTY: u32 = 92;
/// What an essence is topped up with.
pub const ENCAPSULATED_SPIRIT_NAME: &str = "Encapsulated Spirit";
/// Summoning.
const SUMMONING_SKILL_ID: u32 = 54;
/// How far ahead of the character a summoned pet appears, metres.
pub const PET_ROOM_AHEAD_METERS: f32 = 3.0;

/// The element each summoning essence's pet strikes with, by the essence's
/// weenie class (`PetDeviceCatalog.DamageType`); `Auto` for one the table
/// does not know.
#[must_use]
pub fn device_damage_type(weenie_class_id: u32) -> MonsterDamageType {
    match weenie_class_id {
        48878 | 48880 | 48882 | 48884 | 48886 | 48888 | 48890 => MonsterDamageType::Bludgeon,
        48972
        | 49213..=49219
        | 49234..=49239
        | 49261..=49267
        | 49282..=49288
        | 49310..=49316
        | 49338..=49344
        | 49366..=49372
        | 49421..=49427
        | 49524..=49530 => MonsterDamageType::Acid,
        48942
        | 48944..=48948
        | 48956
        | 48957
        | 48959
        | 48961
        | 48963
        | 48965
        | 48967
        | 48969
        | 49247..=49253
        | 49296..=49302
        | 49324..=49330
        | 49352..=49358
        | 49380..=49386
        | 49435..=49441
        | 49531..=49537 => MonsterDamageType::Fire,
        49212
        | 49227..=49233
        | 49254..=49260
        | 49275..=49281
        | 49303..=49309
        | 49331..=49337
        | 49359..=49365
        | 49387..=49392
        | 49442..=49448
        | 49538..=49544 => MonsterDamageType::Cold,
        49220..=49226
        | 49240..=49246
        | 49268..=49274
        | 49289..=49295
        | 49317..=49323
        | 49345..=49351
        | 49373..=49379
        | 49428..=49434
        | 49545..=49551 => MonsterDamageType::Electric,
        _ => MonsterDamageType::Auto,
    }
}

/// The essence the summon rule will use and the monster it chose it for
/// (`PetSummonChoice`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PetSummonChoice {
    /// The essence.
    pub device: InventoryItem,
    /// The monster.
    pub target: CombatTarget,
}

impl PetSummonChoice {
    /// No choice.
    #[must_use]
    pub fn is_none(&self) -> bool {
        self.device.object_id == 0
    }
}

/// Whether an item summons a pet (`IsPetDevice`): it belongs to the
/// essences' shared cooldown, or the server named its pet.
#[must_use]
pub fn is_pet_device(item: &InventoryItem) -> bool {
    item.is_pet_device()
}

/// The distance monsters are counted within (`PetRange`).
#[must_use]
pub fn pet_range(settings: &CombatSettings) -> f32 {
    hunt_pet_range(None, settings)
}

/// [`pet_range`] under a hunt's limits.
#[allow(clippy::cast_possible_truncation)]
fn hunt_pet_range(hunt: Option<&HuntScope>, settings: &CombatSettings) -> f32 {
    (if settings.pet_range_mode == PetRangeMode::CUSTOM {
        settings.pet_custom_range
    } else {
        hunt::attack_range(hunt, settings)
    }) as f32
}

/// The owned items the Items page lists, in the page's order: the rows
/// named by object id first, then anything named only by name
/// (`InItemsPageOrder`).
#[must_use]
pub fn in_items_page_order(
    owned: &[InventoryItem],
    settings: &CombatSettings,
) -> Vec<InventoryItem> {
    let mut ordered: Vec<InventoryItem> = Vec::new();
    let mut placed: Vec<u32> = Vec::new();
    for &id in &settings.combat_item_order_ids {
        if let Some(item) = owned.iter().find(|item| item.object_id == id)
            && !placed.contains(&id)
        {
            placed.push(id);
            ordered.push(item.clone());
        }
    }
    for item in owned {
        if placed.contains(&item.object_id) {
            continue;
        }
        if settings.combat_item_object_ids.contains(&item.object_id)
            || settings.combat_item_names.contains(item.name.as_str())
        {
            placed.push(item.object_id);
            ordered.push(item.clone());
        }
    }
    ordered
}

/// The summon rule's choice (`SelectPet`): the nearest monster that also
/// outranks every nearer one, once enough monsters want a pet; then the
/// usable essence whose element suits it best, the higher level
/// requirement winning a tie and then the higher pet score (an essence's
/// ratings on its pet's hitting; register COMBAT-11). `wrong_mastery` is told of each essence
/// passed over because the mastery it carries is not the character's, on
/// every pass it is seen; the caller decides how often to say so.
/// `refused_types` are the essence types (weenie classes) the server has
/// refused this character for another summoning mastery; they count as
/// unusable, as a mastery the item carries does.
#[allow(clippy::too_many_arguments)]
pub fn select_pet(
    automation: &mut dyn Automation,
    owned: &[InventoryItem],
    targets: &[CombatTarget],
    character: &CharacterInfo,
    summoning: u32,
    settings: &CombatSettings,
    attack_element: &mut dyn FnMut(&mut dyn Automation, &CombatTarget) -> MonsterDamageType,
    damage_preferences: &dyn Fn(&str) -> Vec<MonsterDamageType>,
    wrong_mastery: &mut dyn FnMut(&mut dyn Automation, &InventoryItem),
    refused_types: &HashSet<u32>,
) -> PetSummonChoice {
    select_pet_within(
        pet_range(settings),
        automation,
        owned,
        targets,
        character,
        summoning,
        settings,
        attack_element,
        damage_preferences,
        wrong_mastery,
        refused_types,
    )
}

/// [`select_pet`] with monsters counted within `range` metres.
#[allow(clippy::too_many_arguments)]
fn select_pet_within(
    range: f32,
    automation: &mut dyn Automation,
    owned: &[InventoryItem],
    targets: &[CombatTarget],
    character: &CharacterInfo,
    summoning: u32,
    settings: &CombatSettings,
    attack_element: &mut dyn FnMut(&mut dyn Automation, &CombatTarget) -> MonsterDamageType,
    damage_preferences: &dyn Fn(&str) -> Vec<MonsterDamageType>,
    wrong_mastery: &mut dyn FnMut(&mut dyn Automation, &InventoryItem),
    refused_types: &HashSet<u32>,
) -> PetSummonChoice {
    let mut chosen: Option<&CombatTarget> = None;
    let mut nearest = f64::MAX;
    let mut highest = -1;
    let mut wanted = MonsterDamageType::None;
    let mut wanting = 0;
    for target in targets {
        if target.distance > range {
            continue;
        }
        let rule = settings.resolve_rule(target);
        if rule.priority() < 0 || rule.actions().pet_damage_type == MonsterDamageType::None {
            continue;
        }
        wanting += 1;
        // Both at once, as the reference asks it: a monster takes the pick
        // only by being nearer AND ranked higher than the one holding it.
        if f64::from(target.distance) < nearest && rule.priority() > highest {
            highest = rule.priority();
            chosen = Some(target);
            nearest = f64::from(target.distance);
            wanted = rule.actions().pet_damage_type;
        }
    }
    let Some(chosen) = chosen else {
        return PetSummonChoice::default();
    };
    if wanting < settings.pet_monster_density {
        return PetSummonChoice::default();
    }

    let attack = attack_element(automation, chosen);
    let preferences = damage_preferences(&chosen.name);

    let mut best: Option<InventoryItem> = None;
    let mut best_rank = i32::MAX;
    let mut best_level = 0;
    let mut best_score: Option<f64> = None;
    for item in in_items_page_order(owned, settings) {
        let Some(properties) = automation.item_properties(item.object_id) else {
            continue;
        };
        if !is_pet_device(&item) {
            continue;
        }
        match usability(&item, &properties, character, summoning, refused_types) {
            Usability::Usable => {}
            Usability::Unusable => continue,
            Usability::WrongMastery => {
                wrong_mastery(automation, &item);
                continue;
            }
        }
        let element = device_element(item.weenie_class_id);
        let level = properties.int(USE_REQUIRES_LEVEL_PROPERTY).unwrap_or(0);
        let rank = rank(wanted, element, attack, &preferences);
        let score = essence_score(item.weenie_class_id, &properties);
        // Of two equally suited essences of one level, the higher pet score
        // wins; one whose pet the table does not know keeps the page order.
        let stronger = rank == best_rank
            && level == best_level
            && matches!((score, best_score), (Some(score), Some(best)) if score > best);
        if best.is_none()
            || rank < best_rank
            || (level > best_level && rank == best_rank)
            || stronger
        {
            best_level = level;
            best_rank = rank;
            best_score = score;
            best = Some(item);
        }
    }
    match best {
        Some(device) => PetSummonChoice {
            device,
            target: chosen.clone(),
        },
        None => PetSummonChoice::default(),
    }
}

/// The refill rule's choice (`TrySelectRefill`): the first essence on the
/// Items page down to the threshold and short of full, and the smallest
/// stack of spirits.
pub fn try_select_refill(
    automation: &mut dyn Automation,
    owned: &[InventoryItem],
    settings: &CombatSettings,
    threshold: i32,
) -> Option<(InventoryItem, InventoryItem)> {
    let mut device: Option<InventoryItem> = None;
    for item in in_items_page_order(owned, settings) {
        let Some(properties) = automation.item_properties(item.object_id) else {
            continue;
        };
        if !is_pet_device(&item) {
            continue;
        }
        let structure = structure(&item, &properties, 99999);
        if structure <= threshold && structure < item.maximum_structure {
            device = Some(item);
            break;
        }
    }
    let device = device?;
    let spirit = smallest_stack(owned, ENCAPSULATED_SPIRIT_NAME)?;
    Some((device, spirit))
}

/// How well an essence suits the monster; lower is better (`Rank`).
fn rank(
    wanted: MonsterDamageType,
    element: MonsterDamageType,
    attack: MonsterDamageType,
    preferences: &[MonsterDamageType],
) -> i32 {
    use MonsterDamageType as D;
    match wanted {
        D::Pierce | D::Bludgeon | D::Slash | D::Acid | D::Electric | D::Cold | D::Fire => {
            if wanted == element {
                0
            } else if attack == element {
                1
            } else {
                preference_rank(element, preferences)
            }
        }
        D::PlayerAuto => {
            if attack == element {
                0
            } else {
                preference_rank(element, preferences)
            }
        }
        D::Auto => preference_rank(element, preferences),
        _ => i32::MAX,
    }
}

fn preference_rank(element: MonsterDamageType, preferences: &[MonsterDamageType]) -> i32 {
    preferences
        .iter()
        .position(|preference| *preference == element)
        .map_or(i32::MAX, |index| {
            i32::try_from(index).unwrap_or(i32::MAX - 10) + 10
        })
}

/// An essence the character can use now (`IsUsable`): no other summoning
/// mastery's, whether the item says so or the server already refused it.
fn usability(
    item: &InventoryItem,
    properties: &ItemProperties,
    character: &CharacterInfo,
    summoning: u32,
    refused_types: &HashSet<u32>,
) -> Usability {
    match pass_over(item, properties, character, summoning, refused_types) {
        None => Usability::Usable,
        Some(PassOver::Mastery(_)) => Usability::WrongMastery,
        Some(_) => Usability::Unusable,
    }
}

/// Why an essence cannot be used now, the first reason in the order the
/// summoner checks.
enum PassOver {
    Level(i32),
    Skill(i32),
    NoUses,
    Refused,
    Mastery(i32),
}

fn pass_over(
    item: &InventoryItem,
    properties: &ItemProperties,
    character: &CharacterInfo,
    summoning: u32,
    refused_types: &HashSet<u32>,
) -> Option<PassOver> {
    let level = properties.int(USE_REQUIRES_LEVEL_PROPERTY).unwrap_or(0);
    if level > character.level {
        return Some(PassOver::Level(level));
    }
    if i64::from(item.use_requires_skill_level) > i64::from(summoning) {
        return Some(PassOver::Skill(item.use_requires_skill_level));
    }
    if structure(item, properties, 9999) == 0 {
        return Some(PassOver::NoUses);
    }
    if refused_types.contains(&item.weenie_class_id) {
        return Some(PassOver::Refused);
    }
    if item.summoning_mastery != 0 && item.summoning_mastery != character.summoning_mastery {
        return Some(PassOver::Mastery(item.summoning_mastery));
    }
    None
}

/// Why the summoner would pass an essence over now, in words, for the
/// Items page; none for one it may use. The checks are the summoner's own.
#[must_use]
pub fn unusable_reason(
    item: &InventoryItem,
    properties: &ItemProperties,
    character: &CharacterInfo,
    summoning: u32,
    refused_types: &HashSet<u32>,
) -> Option<String> {
    Some(
        match pass_over(item, properties, character, summoning, refused_types)? {
            PassOver::Level(level) => format!("needs level {level}"),
            PassOver::Skill(skill) => format!("needs Summoning {skill}"),
            PassOver::NoUses => "no uses left".to_owned(),
            PassOver::Refused => "refused by the server (another mastery)".to_owned(),
            PassOver::Mastery(mastery) => mastery_name(mastery).map_or_else(
                || "another summoning mastery".to_owned(),
                |name| format!("{name} only"),
            ),
        },
    )
}

/// A summoning mastery's name.
fn mastery_name(mastery: i32) -> Option<&'static str> {
    match mastery {
        1 => Some("Primalist"),
        2 => Some("Necromancer"),
        3 => Some("Naturalist"),
        _ => None,
    }
}

/// Whether an essence can be used now; one the item says is another
/// mastery's is told to the caller.
enum Usability {
    Usable,
    Unusable,
    WrongMastery,
}

/// What MossTank says about an essence of another summoning mastery
/// (`WrongMasteryWarning`).
#[must_use]
pub fn wrong_mastery_warning(name: &str) -> String {
    format!("Warning: ignoring pet {name} because you have the wrong summoning mastery!")
}

/// The essence named by the server's refusal of an essence of another
/// summoning mastery, "You must be a {mastery} to use the {name}",
/// sometimes with a closing full stop (`TryReadMasteryRefusal`). The
/// mastery is one word and the name the rest of the line. The server never
/// sends an essence's own mastery, so this line is the only way to learn
/// it. Other "You must be a ..." lines read the same way; only an owned
/// essence by that name makes one count.
fn read_mastery_refusal(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("You must be a ")?;
    let (mastery, name) = rest.split_once(" to use the ")?;
    if mastery.is_empty() || mastery.contains(char::is_whitespace) {
        return None;
    }
    let name = name.strip_suffix('.').unwrap_or(name);
    (!name.is_empty()).then_some(name)
}

/// The owned essence a refusal names, its name matched without regard to
/// case: the one just tried when it is one of them, else the first
/// (`FindRefusedEssence`). None when no owned essence has that name.
fn find_refused_essence<'a>(
    owned: &'a [InventoryItem],
    name: &str,
    just_tried: u32,
) -> Option<&'a InventoryItem> {
    let mut first = None;
    for item in owned {
        if !is_pet_device(item) || !ordinal::equals_ignore_case(&item.name, name) {
            continue;
        }
        if item.object_id == just_tried {
            return Some(item);
        }
        first = first.or(Some(item));
    }
    first
}

/// The essence's charges: the assessed number, else the item's own, else
/// `unknown` (`Structure`).
fn structure(item: &InventoryItem, properties: &ItemProperties, unknown: i32) -> i32 {
    if let Some(assessed) = properties.int(STRUCTURE_PROPERTY) {
        return assessed;
    }
    if item.maximum_structure > 0 {
        item.structure
    } else {
        unknown
    }
}

/// The element an essence's pet strikes with; one the table does not know
/// strikes as a bludgeon, as the golems do (`DeviceElement`).
pub fn device_element(weenie_class_id: u32) -> MonsterDamageType {
    match device_damage_type(weenie_class_id) {
        MonsterDamageType::Auto => MonsterDamageType::Bludgeon,
        element => element,
    }
}

fn smallest_stack(owned: &[InventoryItem], name: &str) -> Option<InventoryItem> {
    let mut smallest: Option<&InventoryItem> = None;
    let mut fewest = i32::MAX;
    for item in owned {
        if !ordinal::equals_ignore_case(&item.name, name) {
            continue;
        }
        let count = item.stack_size.max(1);
        if count < fewest {
            fewest = count;
            smallest = Some(item);
        }
    }
    smallest.cloned()
}

/// The Summoning skill's current level, 0 when the character has none.
#[must_use]
pub fn summoning_level(automation: &mut dyn Automation) -> u32 {
    automation
        .try_get_skill(SUMMONING_SKILL_ID)
        .map_or(0, |skill| skill.current)
}

/// Tops a pet essence's charges back up (`PetRefillRule`); it stands twice
/// in the pass, with the tight normal threshold and the looser idle one.
#[derive(Debug, Clone)]
pub struct PetRefillRule {
    status: String,
    now: f64,
    retry_at: f64,
    retry_holds_turn: bool,
}

impl Default for PetRefillRule {
    fn default() -> Self {
        Self {
            status: String::new(),
            now: 0.0,
            retry_at: f64::NEG_INFINITY,
            retry_holds_turn: false,
        }
    }
}

/// How long a refused refill waits before it is asked for again, seconds
/// (`PetRefillRule.RefusalRetrySeconds`).
pub const REFILL_REFUSAL_RETRY_SECONDS: f64 = 1.0;

impl PetRefillRule {
    /// A rule.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// What it is doing.
    #[must_use]
    pub fn status(&self) -> &str {
        &self.status
    }

    /// Its turn (`Tick`): valid when an essence on the Items page is low and
    /// a spirit is at hand; it drops to peace first, then uses the spirit on
    /// the essence. A refused use waits out the retry clock; a busy refusal
    /// keeps the turn meanwhile, any other gives it up.
    pub fn tick(
        &mut self,
        automation: &mut dyn Automation,
        settings: &CombatSettings,
        threshold: i32,
        ready_in_peace: &mut dyn FnMut(&mut dyn Automation) -> bool,
        context: MacroPassContext,
    ) -> bool {
        self.now += context.elapsed_seconds.max(0.0);
        self.status.clear();
        if !automation.is_available() || !automation.items_available() {
            return false;
        }
        let owned = automation.owned_items_shared();
        let Some((device, spirit)) = try_select_refill(automation, &owned, settings, threshold)
        else {
            return false;
        };
        if self.now < self.retry_at {
            self.status = format!("Waiting to refill {}", device.name);
            return self.retry_holds_turn;
        }
        if !context.can_act {
            return true;
        }
        if !ready_in_peace(automation) {
            "Entering peace mode to refill the combat pet".clone_into(&mut self.status);
            return true;
        }
        let result = automation.apply_item(spirit.object_id, device.object_id);
        if result.status == ItemStatus::Started {
            self.status = format!("Refilling {}", device.name);
            return true;
        }
        self.retry_at = self.now + REFILL_REFUSAL_RETRY_SECONDS;
        self.retry_holds_turn = result.status == ItemStatus::Busy;
        self.status = result.notice.unwrap_or_else(|| {
            format!(
                "Combat pet refill refused: {}",
                mosstank_automation::surface::item_status_name(result.status)
            )
        });
        self.retry_holds_turn
    }

    /// Forgets everything (`Reset`).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// How long a refused or failed summon waits before it is tried again,
/// seconds (`SummonPetRule.RefusalRetrySeconds`).
pub const SUMMON_REFUSAL_RETRY_SECONDS: f64 = 1.0;
/// How long a summon that went out waits for the server's answer, seconds
/// (`AnswerWaitSeconds`).
pub const SUMMON_ANSWER_WAIT_SECONDS: f64 = 5.0;

/// What the summon rule asks of its owner for one look.
#[allow(missing_debug_implementations)]
pub struct SummonTurn<'a> {
    /// The client.
    pub automation: &'a mut dyn Automation,
    /// The combat settings.
    pub settings: &'a CombatSettings,
    /// The element the attack would strike a monster with.
    pub attack_element: &'a mut dyn FnMut(&mut dyn Automation, &CombatTarget) -> MonsterDamageType,
    /// The elements the game database lists for a monster, best first.
    pub damage_preferences: &'a dyn Fn(&str) -> Vec<MonsterDamageType>,
    /// Where a once-per-cause warning goes.
    pub warn: &'a mut dyn FnMut(&mut dyn Automation, &str),
}

/// Summons a combat pet beside the main list (`SummonPetRule`).
///
/// The server never sends an essence's summoning mastery, so an essence of
/// another mastery looks usable until the server refuses it with a line in
/// the log. The rule reads that line and remembers the essence's type as
/// unusable for this character until the session ends; it is not saved,
/// because a character's mastery can change. The refusal holds the rule no
/// longer than any other failed use: the next pass simply chooses again.
#[derive(Debug, Clone)]
pub struct SummonPetRule {
    choice: PetSummonChoice,
    /// The last essence a summon went out with, and the monster it was for.
    last_summon: Option<PetSummonChoice>,
    running: bool,
    status: String,
    decline_reason: Option<String>,
    now: f64,
    retry_at: f64,
    awaiting_device: u32,
    issue_revision: i64,
    issued_at: f64,
    mastery: MasteryMemory,
    /// The bounded hunt's limits over the settings, while one runs.
    hunt: Option<HuntScope>,
}

/// The session's memory of essences of another mastery. It outlives
/// [`SummonPetRule::reset`], which a macro stop also calls, and goes with
/// the character.
#[derive(Debug, Clone, Default)]
struct MasteryMemory {
    refused_types: HashSet<u32>,
    warned_types: HashSet<u32>,
    session_character: u32,
    chat_sequence: u64,
    last_tried: u32,
}

impl Default for SummonPetRule {
    fn default() -> Self {
        Self {
            choice: PetSummonChoice::default(),
            last_summon: None,
            running: false,
            status: String::new(),
            decline_reason: None,
            now: 0.0,
            retry_at: f64::NEG_INFINITY,
            awaiting_device: 0,
            issue_revision: 0,
            issued_at: 0.0,
            mastery: MasteryMemory::default(),
            hunt: None,
        }
    }
}

impl SummonPetRule {
    /// The rule's name.
    pub const NAME: &'static str = "SummonPet";

    /// A rule.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// What it is doing.
    #[must_use]
    pub fn status(&self) -> &str {
        &self.status
    }

    /// The last essence a summon went out with, and the monster it was for,
    /// since the macro last stopped.
    #[must_use]
    pub fn last_summon(&self) -> Option<&PetSummonChoice> {
        self.last_summon.as_ref()
    }

    /// Why it last declined, when its own clock held it.
    #[must_use]
    pub fn decline_reason(&self) -> Option<&str> {
        self.decline_reason.as_deref()
    }

    /// Whether it runs.
    #[must_use]
    pub fn running(&self) -> bool {
        self.running
    }

    /// Whether it would summon now (`ValidNow`): the choice is made here
    /// and nothing is issued.
    pub fn valid_now(&mut self, turn: &mut SummonTurn<'_>, context: MacroPassContext) -> bool {
        self.now += context.elapsed_seconds.max(0.0);
        self.decline_reason = None;
        self.choice = PetSummonChoice::default();
        let automation = &mut *turn.automation;
        if !automation.is_available() || !automation.items_available() {
            return false;
        }
        let completion = automation.last_item_completion();
        self.observe_answer(&completion);
        self.observe_refusals(automation, turn.warn);
        if !hunt::fights(self.hunt.as_ref(), turn.settings) || !turn.settings.summon_pets {
            return false;
        }
        // The character can do nothing in the world (register MACRO-1).
        if !context.can_act {
            return false;
        }
        if !is_summoning_trained(automation) {
            return false;
        }
        if automation
            .spells()
            .cooldown_remaining(SUMMONING_COOLDOWN_ID)
            > 0.0
        {
            return false;
        }
        if self.awaiting_device != 0 {
            self.decline_reason =
                Some("waiting for the server to answer the last summon".to_owned());
            return false;
        }
        if self.now < self.retry_at {
            self.decline_reason = Some("a refused summon is waiting to be tried again".to_owned());
            return false;
        }
        let owned = automation.owned_items_shared();
        let hunt = self.hunt.as_ref();
        let range = hunt_pet_range(hunt, turn.settings);
        let mut targets = automation.hostile_targets(range);
        targets.retain(|target| {
            hunt::role(hunt, &target.name, f64::from(target.distance)) != HuntRole::LeftAlone
        });
        let character = automation.character();
        let summoning = summoning_level(automation);
        let warned_types = &mut self.mastery.warned_types;
        let warn = &mut *turn.warn;
        self.choice = select_pet_within(
            range,
            automation,
            &owned,
            &targets,
            &character,
            summoning,
            turn.settings,
            turn.attack_element,
            turn.damage_preferences,
            &mut |automation, item| warn_wrong_mastery(warned_types, warn, automation, item),
            &self.mastery.refused_types,
        );
        if self.choice.is_none() {
            return false;
        }
        // Last, as in the reference: is there room for the pet to appear?
        // A client that cannot tell counts as room.
        if turn.automation.check_room_ahead(PET_ROOM_AHEAD_METERS) == RoomAhead::Blocked {
            self.choice = PetSummonChoice::default();
            return false;
        }
        true
    }

    /// Runs or stops (`Running`): on run, uses the chosen essence.
    pub fn set_running(&mut self, automation: &mut dyn Automation, running: bool) {
        self.running = running;
        if !running {
            self.status.clear();
            return;
        }
        if self.choice.is_none() {
            return;
        }
        let revision = automation.last_item_completion().revision;
        self.mastery.last_tried = self.choice.device.object_id;
        let result = automation.use_item(self.choice.device.object_id);
        if result.status == ItemStatus::Started {
            self.awaiting_device = self.choice.device.object_id;
            self.last_summon = Some(self.choice.clone());
            self.issue_revision = revision;
            self.issued_at = self.now;
            self.status = format!(
                "Summoning {} for {}",
                self.choice.device.name, self.choice.target.name
            );
            return;
        }
        self.retry_at = self.now + SUMMON_REFUSAL_RETRY_SECONDS;
        self.status = result.notice.unwrap_or_else(|| {
            format!(
                "Combat pet summon refused: {}",
                mosstank_automation::surface::item_status_name(result.status)
            )
        });
    }

    /// The limits of a bounded hunt over the settings, or none; they
    /// outlive [`Self::reset`].
    pub fn set_hunt(&mut self, hunt: Option<HuntScope>) {
        self.hunt = hunt;
    }

    /// Forgets the summon in hand (`Reset`); the session's memory of
    /// essences of another mastery stays (see [`Self::forget_session`]).
    pub fn reset(&mut self) {
        let mastery = std::mem::take(&mut self.mastery);
        let hunt = self.hunt.take();
        *self = Self {
            mastery,
            hunt,
            ..Self::default()
        };
    }

    /// The essence types the server has refused this character for another
    /// summoning mastery this session (`RefusedTypes`).
    #[must_use]
    pub fn refused_types(&self) -> &HashSet<u32> {
        &self.mastery.refused_types
    }

    /// The session ended, at logoff or a character switch
    /// (`ForgetSession`): what the refusals taught is forgotten, and the
    /// next pass skips the log lines not yet read, since they belong to the
    /// character that has gone.
    pub fn forget_session(&mut self) {
        let memory = &mut self.mastery;
        memory.refused_types.clear();
        memory.warned_types.clear();
        memory.session_character = 0;
        memory.last_tried = 0;
    }

    /// Reads the log for the server's refusal of an essence of another
    /// summoning mastery and remembers the essence's type
    /// (`ObserveRefusals`). A line counts only when the server said it (no
    /// speaker) and names an essence the character owns. A change of
    /// character starts a fresh memory, and whatever the log held before
    /// the change is skipped.
    fn observe_refusals(
        &mut self,
        automation: &mut dyn Automation,
        warn: &mut dyn FnMut(&mut dyn Automation, &str),
    ) {
        let character = automation.character().id;
        let new_character = character != self.mastery.session_character;
        if new_character {
            self.forget_session();
            self.mastery.session_character = character;
        }
        let mut owned: Option<std::rc::Rc<[InventoryItem]>> = None;
        for message in automation.chat_messages(self.mastery.chat_sequence) {
            let memory = &mut self.mastery;
            memory.chat_sequence = memory.chat_sequence.max(message.sequence);
            if new_character || message.sender_id != 0 {
                continue;
            }
            let Some(name) = read_mastery_refusal(&message.text) else {
                continue;
            };
            let owned = owned.get_or_insert_with(|| automation.owned_items_shared());
            let Some(essence) = find_refused_essence(owned, name, memory.last_tried) else {
                continue;
            };
            if memory.refused_types.insert(essence.weenie_class_id) {
                warn_wrong_mastery(&mut memory.warned_types, warn, automation, essence);
            }
            // What was refused did not go out.
            let refused = essence.weenie_class_id;
            self.last_summon
                .take_if(|choice| choice.device.weenie_class_id == refused);
        }
    }

    /// Folds the server's answer to the summon that went out into the retry
    /// clock (`ObserveAnswer`).
    fn observe_answer(&mut self, completion: &ItemUseCompletion) {
        if self.awaiting_device == 0 {
            return;
        }
        if completion.revision > self.issue_revision && completion.source_id == self.awaiting_device
        {
            self.awaiting_device = 0;
            if completion.weenie_error != 0 {
                self.retry_at = self.now + SUMMON_REFUSAL_RETRY_SECONDS;
                // The summon failed: nothing went out with it.
                let failed = completion.source_id;
                self.last_summon
                    .take_if(|choice| choice.device.object_id == failed);
            }
            return;
        }
        if self.now - self.issued_at >= SUMMON_ANSWER_WAIT_SECONDS {
            self.awaiting_device = 0;
        }
    }
}

/// The wrong-mastery warning, said once per essence type in a session,
/// whether the item carried its mastery or the server refused it
/// (`WarnWrongMastery`).
fn warn_wrong_mastery(
    warned_types: &mut HashSet<u32>,
    warn: &mut dyn FnMut(&mut dyn Automation, &str),
    automation: &mut dyn Automation,
    essence: &InventoryItem,
) {
    if warned_types.insert(essence.weenie_class_id) {
        warn(automation, &wrong_mastery_warning(&essence.name));
    }
}

fn is_summoning_trained(automation: &mut dyn Automation) -> bool {
    automation
        .try_get_skill(SUMMONING_SKILL_ID)
        .is_some_and(|skill| matches!(skill.training, Training::Trained | Training::Specialized))
}
