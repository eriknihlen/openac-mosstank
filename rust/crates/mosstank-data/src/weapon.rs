//! Weapons: which element one strikes with, what kind of launcher it is,
//! and which profiled weapon a rule that names none reaches for.

use ac_plugin_abi::items::EquipmentItem;
use ac_plugin_abi::world::ObjectClass;

use crate::damage::MonsterDamageType;

/// What kind of missile weapon an item is (the ammunition table's launcher
/// numbers).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissileKind {
    /// Not a missile weapon, or one of no kind the table knows.
    None = 0,
    /// A bow.
    Bow = 5,
    /// A crossbow.
    Crossbow = 6,
    /// An atlatl.
    Atlatl = 7,
    /// A thrown weapon.
    Thrown = 8,
}

/// The item's missile kind: its class must be a missile weapon, and its
/// ammunition type exactly one the table knows.
#[must_use]
pub fn missile_kind(item: &EquipmentItem) -> MissileKind {
    if item.object_class != ObjectClass::MissileWeapon {
        return MissileKind::None;
    }
    match item.ammo_type {
        1 => MissileKind::Bow,
        2 => MissileKind::Crossbow,
        4 => MissileKind::Atlatl,
        0 => MissileKind::Thrown,
        _ => MissileKind::None,
    }
}

/// The launcher type the ammunition table files arrows under: the missile
/// kind of a bow, crossbow or atlatl, 0 for anything else.
#[must_use]
pub fn launcher_type(item: &EquipmentItem) -> i32 {
    match missile_kind(item) {
        kind @ (MissileKind::Bow | MissileKind::Crossbow | MissileKind::Atlatl) => kind as i32,
        _ => 0,
    }
}

/// Whether the item is a wand, staff or orb.
#[must_use]
pub fn is_caster(item: &EquipmentItem) -> bool {
    item.object_class == ObjectClass::WandStaffOrb
}

pub mod strength;

/// The element a weapon strikes with: the imbue burned into it, else the
/// resistance it cleaves, else the damage it plainly deals; `None` when none
/// of the three says anything.
pub mod element {
    use super::MonsterDamageType;

    const CRITICAL_STRIKE: i32 = 0x0001;
    const CRIPPLING_BLOW: i32 = 0x0002;
    const ARMOR_REND: i32 = 0x0004;
    const SLASH_REND: i32 = 0x0008;
    const PIERCE_REND: i32 = 0x0010;
    const BLUDGEON_REND: i32 = 0x0020;
    const ACID_REND: i32 = 0x0040;
    const COLD_REND: i32 = 0x0080;
    const LIGHTNING_REND: i32 = 0x0100;
    const FIRE_REND: i32 = 0x0200;
    const REND_MASK: i32 = CRITICAL_STRIKE
        | CRIPPLING_BLOW
        | ARMOR_REND
        | SLASH_REND
        | PIERCE_REND
        | BLUDGEON_REND
        | ACID_REND
        | COLD_REND
        | LIGHTNING_REND
        | FIRE_REND;

    const SLASH: i32 = 0x0001;
    const PIERCE: i32 = 0x0002;
    const BLUDGEON: i32 = 0x0004;
    const COLD: i32 = 0x0008;
    const FIRE: i32 = 0x0010;
    const ACID: i32 = 0x0020;
    const LIGHTNING: i32 = 0x0040;
    const NETHER: i32 = 0x0400;

    /// The element. A weapon carrying two rends, or a rend beside a critical
    /// bonus, names no single element by its imbue and falls through.
    #[must_use]
    pub fn resolve(
        imbued_effect: i32,
        resistance_cleaving: i32,
        damage_type: i32,
    ) -> MonsterDamageType {
        match imbued_effect & REND_MASK {
            ACID_REND => return MonsterDamageType::Acid,
            BLUDGEON_REND => return MonsterDamageType::Bludgeon,
            COLD_REND => return MonsterDamageType::Cold,
            FIRE_REND => return MonsterDamageType::Fire,
            LIGHTNING_REND => return MonsterDamageType::Electric,
            PIERCE_REND => return MonsterDamageType::Pierce,
            SLASH_REND => return MonsterDamageType::Slash,
            _ => {}
        }
        let cleaving = [
            (ACID, MonsterDamageType::Acid),
            (BLUDGEON, MonsterDamageType::Bludgeon),
            (COLD, MonsterDamageType::Cold),
            (FIRE, MonsterDamageType::Fire),
            (LIGHTNING, MonsterDamageType::Electric),
            (PIERCE, MonsterDamageType::Pierce),
            (SLASH, MonsterDamageType::Slash),
        ];
        if let Some(&(_, element)) = cleaving
            .iter()
            .find(|(bit, _)| resistance_cleaving & bit != 0)
        {
            return element;
        }
        // The plain damage is asked in a different order: slash before pierce.
        let plain = [
            (ACID, MonsterDamageType::Acid),
            (BLUDGEON, MonsterDamageType::Bludgeon),
            (COLD, MonsterDamageType::Cold),
            (FIRE, MonsterDamageType::Fire),
            (LIGHTNING, MonsterDamageType::Electric),
            (SLASH, MonsterDamageType::Slash),
            (PIERCE, MonsterDamageType::Pierce),
            (NETHER, MonsterDamageType::VoidBasic),
        ];
        plain
            .iter()
            .find(|(bit, _)| damage_type & bit != 0)
            .map_or(MonsterDamageType::None, |&(_, element)| element)
    }
}

/// Which weapon a rule that names none reaches for: a slayer for what is
/// being fought wins outright, then the best-rated weapon of an element the
/// monster is already vulnerable to, then one whose imbue or cleave gives it
/// a wanted element, then the best-rated one, and only at the very end
/// anything at all that can be wielded.
///
/// Given the weapons' strengths, the strongest of the weapons that tie in
/// the step that chose is taken (register COMBAT-10).
pub mod ladder {
    use ac_plugin_abi::items::EquipmentItem;

    use super::strength::{Kind, Strength};
    use super::{MonsterDamageType, element, is_caster, launcher_type};

    /// Two strengths closer than this are equal: one worked out by taking a
    /// spell off again is not the same number to the last digit.
    const EQUAL_STRENGTH: f64 = 1e-6;

    /// Only these slots hold something to fight with.
    const WEAPON_READY_MASK: u32 = 0x0350_0000;
    /// The damage bit that makes a wand a void caster.
    const NETHER_DAMAGE: i32 = 0x0400;

    const ARMOR_REND_BIT: i32 = 0x0004;
    const CRITICAL_STRIKE_BIT: i32 = 0x0001;
    const CRIPPLING_BLOW_BIT: i32 = 0x0002;

    /// Whether an item goes where something to fight with is held.
    #[must_use]
    pub fn is_weapon(item: &EquipmentItem) -> bool {
        item.valid_locations & WEAPON_READY_MASK != 0
    }

    /// Whether the schools of magic the character is trained in can cast
    /// with this wand: void for a nether one, war for any other.
    #[must_use]
    pub fn can_cast_with(wand: &EquipmentItem, war_trained: bool, void_trained: bool) -> bool {
        if wand.damage_type & NETHER_DAMAGE != 0 {
            void_trained
        } else {
            war_trained
        }
    }

    /// Something a weapon brings beyond its element.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Bonus {
        /// Armor Rending.
        ArmorRending,
        /// Critical Strike.
        CriticalStrike,
        /// Crippling Blow.
        CripplingBlow,
        /// Armor Cleaving, of a quest weapon.
        ArmorCleaving,
        /// Crushing Blow, of a quest weapon.
        CrushingBlow,
        /// Biting Strike, of a quest weapon.
        BitingStrike,
    }

    impl Bonus {
        fn score(self) -> i32 {
            match self {
                Self::ArmorRending => 4000,
                Self::CriticalStrike => 2000,
                Self::CripplingBlow => 1000,
                Self::ArmorCleaving => 400,
                Self::CrushingBlow => 200,
                Self::BitingStrike => 100,
            }
        }
    }

    /// A weapon's bonuses from its imbue and its quest, the best first.
    pub fn bonuses_of(item: &EquipmentItem) -> impl Iterator<Item = Bonus> + use<> {
        let imbued = |bit: i32| item.imbued_effect & bit != 0;
        [
            (imbued(ARMOR_REND_BIT), Bonus::ArmorRending),
            (imbued(CRITICAL_STRIKE_BIT), Bonus::CriticalStrike),
            (imbued(CRIPPLING_BLOW_BIT), Bonus::CripplingBlow),
            (item.armor_cleaving, Bonus::ArmorCleaving),
            (item.crushing_blow, Bonus::CrushingBlow),
            (item.biting_strike, Bonus::BitingStrike),
        ]
        .into_iter()
        .filter_map(|(has, bonus)| has.then_some(bonus))
    }

    /// What a weapon's bonuses add up to; zero brings nothing beyond its
    /// element.
    #[must_use]
    pub fn rating_of(item: &EquipmentItem) -> i32 {
        bonuses_of(item).map(Bonus::score).sum()
    }

    /// How hard a weapon hits; none when that is not known.
    pub type StrengthOf<'a> = &'a dyn Fn(&EquipmentItem) -> Option<Strength>;

    /// What [`select`] is asked.
    #[allow(missing_debug_implementations)]
    pub struct Request<'a> {
        /// Everything the character owns.
        pub items: &'a [EquipmentItem],
        /// Whether an item is on the Items page.
        pub is_profiled: &'a dyn Fn(&EquipmentItem) -> bool,
        /// The elements the fight wants, best first.
        pub wanted: &'a [MonsterDamageType],
        /// The monster's species, or -1 when unknown.
        pub species: i32,
        /// Whether a weapon of this kind can put this element on the
        /// monster (only a launcher can answer no, for want of ammunition).
        pub can_deliver: &'a dyn Fn(&EquipmentItem, MonsterDamageType) -> bool,
        /// Whether the monster already carries that element's vulnerability.
        pub already_vulnerable: &'a dyn Fn(MonsterDamageType) -> bool,
        /// Whether the character can cast war magic.
        pub war_trained: bool,
        /// Whether the character can cast void magic.
        pub void_trained: bool,
        /// An item the rule already took as its off-hand pick, or 0.
        pub exclude_object_id: u32,
        /// The weapons' strengths ([`super::strength`]). Without them the
        /// ladder's own order breaks every tie.
        pub strength: Option<StrengthOf<'a>>,
    }

    /// The step of the ladder that chose.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Step {
        /// No weapon at all.
        Nothing,
        /// A slayer of the monster's species.
        Slayer,
        /// An imbue or a cleave of a wanted element.
        Imbue,
        /// The best rating (Armor Rend, Critical Strike, ...) of a wanted
        /// element.
        Rating,
        /// A rated caster without an element.
        CasterFallback,
        /// The plain damage of a wanted element.
        Element,
        /// Any launcher.
        AnyLauncher,
        /// Nothing on the page suited the monster, so the last item was
        /// taken regardless; the reference says so once.
        LastResort,
    }

    /// The weapon the pick was preferred to.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Beaten {
        /// Its object id.
        pub object_id: u32,
        /// How hard it hits.
        pub strength: f64,
    }

    /// The pick and why it was made.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Selection {
        /// The weapon's object id, 0 for none.
        pub object_id: u32,
        /// The step that chose it.
        pub step: Step,
        /// The element it was chosen for; in a step that asks for none, the
        /// element it strikes with (`None` when it names none).
        pub element: MonsterDamageType,
        /// How hard it hits, when that was asked and is known.
        pub strength: Option<f64>,
        /// The next strongest of the weapons it was compared with.
        pub beat: Option<Beaten>,
    }

    /// Whether two weapons' strengths say anything about each other, their
    /// skills apart: the same launcher type, a number worked out the same way
    /// and, for casters, the same school of magic.
    fn comparable(left: &EquipmentItem, right: &EquipmentItem) -> bool {
        let void = |item: &EquipmentItem| is_caster(item) && item.damage_type & NETHER_DAMAGE != 0;
        launcher_type(left) == launcher_type(right)
            && Kind::of(left) == Kind::of(right)
            && void(left) == void(right)
    }

    /// Settles a step: its pick, or the strongest of those that tied with it
    /// and can be compared. `tied` is in the ladder's order of preference,
    /// its own pick first, so that equal strengths change nothing; `wanted`
    /// is the element the step asked for.
    fn settle<'i>(
        request: &Request<'_>,
        step: Step,
        wanted: Option<MonsterDamageType>,
        tied: impl IntoIterator<Item = &'i EquipmentItem>,
    ) -> Selection {
        let mut tied = tied.into_iter();
        let Some(pick) = tied.next() else {
            return Selection {
                object_id: 0,
                step: Step::Nothing,
                element: MonsterDamageType::None,
                strength: None,
                beat: None,
            };
        };
        let strength_of = |item: &EquipmentItem| request.strength.and_then(|ask| ask(item));
        let mut chosen = pick;
        let mut strength = strength_of(pick);
        let mut beat: Option<Beaten> = None;
        if let Some(strongest) = &mut strength {
            for item in tied.filter(|item| comparable(pick, item)) {
                if item.object_id == chosen.object_id {
                    continue;
                }
                let hits = match strength_of(item) {
                    Some(Strength { value, skill }) if skill == strongest.skill => value,
                    _ => continue,
                };
                if hits > strongest.value + EQUAL_STRENGTH {
                    beat = Some(Beaten {
                        object_id: chosen.object_id,
                        strength: strongest.value,
                    });
                    chosen = item;
                    strongest.value = hits;
                } else if beat.is_none_or(|beaten| hits > beaten.strength) {
                    beat = Some(Beaten {
                        object_id: item.object_id,
                        strength: hits,
                    });
                }
            }
        }
        Selection {
            object_id: chosen.object_id,
            step,
            element: wanted.unwrap_or_else(|| {
                element::resolve(
                    chosen.imbued_effect,
                    chosen.resistance_cleaving,
                    chosen.damage_type,
                )
            }),
            strength: strength.map(|strength| strength.value),
            beat,
        }
    }

    /// What qualified for a step under each element, in the items' order.
    type Qualified<'i> = Vec<(MonsterDamageType, &'i EquipmentItem)>;

    /// Those of one element, the last first: the ladder takes the last.
    fn last_first<'q, 'i>(
        qualified: &'q Qualified<'i>,
        element: MonsterDamageType,
    ) -> impl Iterator<Item = &'i EquipmentItem> + 'q {
        qualified
            .iter()
            .rev()
            .filter(move |(of, _)| *of == element)
            .map(|&(_, item)| item)
    }

    /// The best rated of one element, in the items' order: the ladder takes
    /// the first.
    fn best_rated<'i>(
        rated: &[(MonsterDamageType, i32, &'i EquipmentItem)],
        element: MonsterDamageType,
    ) -> Vec<&'i EquipmentItem> {
        let of_element = || rated.iter().filter(|(of, _, _)| *of == element);
        let best = of_element().map(|&(_, rating, _)| rating).max();
        of_element()
            .filter(|&&(_, rating, _)| Some(rating) == best)
            .map(|&(_, _, item)| item)
            .collect()
    }

    /// Picks a weapon out of the profiled ones.
    #[must_use]
    pub fn select(request: &Request<'_>) -> Selection {
        let wanted = request.wanted;
        let can_deliver = request.can_deliver;
        let mut slayers: Vec<&EquipmentItem> = Vec::new();
        let mut by_imbue: Qualified<'_> = Vec::new();
        let mut by_rating: Vec<(MonsterDamageType, i32, &EquipmentItem)> = Vec::new();
        let mut by_element: Qualified<'_> = Vec::new();
        let mut caster_fallback: Option<&EquipmentItem> = None;
        let mut any_launcher: Option<&EquipmentItem> = None;
        let mut last: Option<&EquipmentItem> = None;
        let mut last_unusable: Option<&EquipmentItem> = None;

        for item in request.items {
            if !(request.is_profiled)(item)
                || !is_weapon(item)
                || (request.exclude_object_id != 0 && item.object_id == request.exclude_object_id)
            {
                continue;
            }
            let launcher = launcher_type(item) != 0;
            let caster = is_caster(item);
            let slays = request.species >= 0 && item.slayer_creature_type == request.species;

            if caster {
                // Remembered as the last resort even when its school is
                // untrained; it stands behind any weapon that can attack.
                last_unusable = Some(item);
                if !can_cast_with(item, request.war_trained, request.void_trained) {
                    // A slayer needs only one of the two schools.
                    if slays && (request.war_trained || request.void_trained) {
                        slayers.push(item);
                    }
                    continue;
                }
            }
            if launcher {
                any_launcher = Some(item);
            }
            if slays {
                slayers.push(item);
            }

            let imbued = element::resolve(item.imbued_effect, item.resistance_cleaving, 0);
            if imbued != MonsterDamageType::None && can_deliver(item, imbued) {
                by_imbue.push((imbued, item));
            }

            let mut strikes = element::resolve(
                item.imbued_effect,
                item.resistance_cleaving,
                item.damage_type,
            );
            let elementless = strikes == MonsterDamageType::None;
            if elementless && launcher {
                strikes = MonsterDamageType::Pierce;
            }
            let delivers = strikes != MonsterDamageType::None && can_deliver(item, strikes);
            if delivers {
                by_element.push((strikes, item));
            }

            let rating = rating_of(item);
            if rating > 0 {
                if delivers {
                    by_rating.push((strikes, rating, item));
                }
                if launcher && elementless {
                    // A plain bow shoots whatever the quiver holds, so a
                    // well-rated one stands in for every element it can feed.
                    for &candidate in wanted {
                        if candidate != strikes && can_deliver(item, candidate) {
                            by_rating.push((candidate, rating, item));
                        }
                    }
                }
                if caster && elementless {
                    caster_fallback = Some(item);
                }
            }
            last = Some(item);
        }

        if !slayers.is_empty() {
            return settle(request, Step::Slayer, None, slayers.iter().rev().copied());
        }
        let rated = |element: MonsterDamageType| by_rating.iter().any(|(of, _, _)| *of == element);
        let by_best_rating = |element: MonsterDamageType| {
            settle(
                request,
                Step::Rating,
                Some(element),
                best_rated(&by_rating, element),
            )
        };
        for &candidate in wanted {
            if (request.already_vulnerable)(candidate) && rated(candidate) {
                return by_best_rating(candidate);
            }
        }
        let first_wanted = |qualified: &Qualified<'_>| {
            wanted
                .iter()
                .copied()
                .find(|element| qualified.iter().any(|(of, _)| of == element))
        };
        let void_weapon = || {
            by_imbue
                .iter()
                .any(|(of, _)| *of == MonsterDamageType::VoidBasic)
                .then_some(MonsterDamageType::VoidBasic)
        };
        if let Some(hit) = first_wanted(&by_imbue).or_else(void_weapon) {
            return settle(request, Step::Imbue, Some(hit), last_first(&by_imbue, hit));
        }
        if let Some(hit) = wanted.iter().copied().find(|&element| rated(element)) {
            return by_best_rating(hit);
        }
        if caster_fallback.is_some() {
            return settle(request, Step::CasterFallback, None, caster_fallback);
        }
        if let Some(hit) = first_wanted(&by_element) {
            return settle(
                request,
                Step::Element,
                Some(hit),
                last_first(&by_element, hit),
            );
        }
        if any_launcher.is_some() {
            return settle(request, Step::AnyLauncher, None, any_launcher);
        }
        settle(request, Step::LastResort, None, last.or(last_unusable))
    }
}

#[cfg(test)]
mod tests {
    use ac_plugin_abi::items::EquipmentItem;
    use ac_plugin_abi::world::ObjectClass;

    use super::ladder::{Beaten, Request, Selection, Step, rating_of, select};
    use super::strength::Strength;
    use super::*;

    fn weapon(id: u32, name: &str, damage_type: i32) -> EquipmentItem {
        EquipmentItem {
            object_id: id,
            name: name.to_owned(),
            item_type: 0x1,
            valid_locations: 0x0010_0000,
            equipped_location: 0,
            container_id: 1,
            wielder_id: 0,
            combat_use: 1,
            damage_type,
            weapon_skill: 44,
            damage: 20,
            damage_variance: 0.25,
            object_class: ObjectClass::MeleeWeapon,
            ..EquipmentItem::default()
        }
    }

    fn caster(id: u32, name: &str, damage_type: i32) -> EquipmentItem {
        EquipmentItem {
            item_type: 0x0000_8000,
            object_class: ObjectClass::WandStaffOrb,
            ..weapon(id, name, damage_type)
        }
    }

    fn launcher(ammo_type: u32) -> EquipmentItem {
        EquipmentItem {
            object_id: 1,
            name: "Launcher".to_owned(),
            item_type: 0x100,
            valid_locations: 0x0010_0000,
            equipped_location: 0,
            container_id: 1,
            wielder_id: 0,
            combat_use: 2,
            damage_type: 0,
            weapon_skill: 47,
            damage: 1,
            damage_variance: 0.1,
            object_class: ObjectClass::MissileWeapon,
            ammo_type,
            ..EquipmentItem::default()
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run(
        items: &[EquipmentItem],
        is_profiled: &dyn Fn(&EquipmentItem) -> bool,
        wanted: &[MonsterDamageType],
        species: i32,
        already_vulnerable: &dyn Fn(MonsterDamageType) -> bool,
        war_trained: bool,
        void_trained: bool,
        exclude_object_id: u32,
    ) -> u32 {
        select(&Request {
            items,
            is_profiled,
            wanted,
            species,
            can_deliver: &|_, _| true,
            already_vulnerable,
            war_trained,
            void_trained,
            exclude_object_id,
            strength: None,
        })
        .object_id
    }

    fn pick(items: &[EquipmentItem], wanted: MonsterDamageType) -> u32 {
        run(items, &|_| true, &[wanted], -1, &|_| false, true, true, 0)
    }

    fn pick_with_schools(
        items: &[EquipmentItem],
        war_trained: bool,
        void_trained: bool,
        wanted: MonsterDamageType,
    ) -> u32 {
        run(
            items,
            &|_| true,
            &[wanted],
            -1,
            &|_| false,
            war_trained,
            void_trained,
            0,
        )
    }

    // Source: tests/AcDream.Plugins.MossTank.Tests/VtankWeaponLadderTests.cs :: AnImbuedWeaponOfTheWantedElementBeatsAPlainerHarderOne
    #[test]
    fn an_imbued_weapon_of_the_wanted_element_beats_a_plainer_harder_one() {
        let plain = EquipmentItem {
            damage: 90,
            ..weapon(1, "Heavy Sword", 0x0001)
        };
        let imbued = EquipmentItem {
            damage: 20,
            imbued_effect: 0x0200,
            ..weapon(2, "Fire Rending Dagger", 0x0002)
        };
        assert_eq!(pick(&[imbued, plain], MonsterDamageType::Fire), 2);
    }

    // Source: tests/AcDream.Plugins.MossTank.Tests/VtankWeaponLadderTests.cs :: AWeaponWhoseElementComesOnlyFromACleaveStillQualifies
    #[test]
    fn a_weapon_whose_element_comes_only_from_a_cleave_still_qualifies() {
        let plain = EquipmentItem {
            damage: 90,
            ..weapon(1, "Heavy Sword", 0x0001)
        };
        let cleaver = EquipmentItem {
            damage: 20,
            resistance_cleaving: 0x0020,
            ..weapon(2, "Acid Cleaver", 0x0001)
        };
        assert_eq!(pick(&[cleaver, plain], MonsterDamageType::Acid), 2);
    }

    // Source: tests/AcDream.Plugins.MossTank.Tests/VtankWeaponLadderTests.cs :: ASlayerForTheSpeciesBeingFoughtWinsOutright
    #[test]
    fn a_slayer_for_the_species_being_fought_wins_outright() {
        let fire = EquipmentItem {
            imbued_effect: 0x0200,
            ..weapon(1, "Fire Rending Dagger", 0x0010)
        };
        let slayer = EquipmentItem {
            slayer_creature_type: 12,
            ..weapon(2, "Olthoi Slayer", 0x0001)
        };
        let items = [fire, slayer];
        let fire_only = [MonsterDamageType::Fire];
        assert_eq!(
            run(&items, &|_| true, &fire_only, 12, &|_| false, true, true, 0),
            2
        );
        // Fighting something else, the slayer means nothing.
        assert_eq!(
            run(&items, &|_| true, &fire_only, 25, &|_| false, true, true, 0),
            1
        );
    }

    // Source: tests/AcDream.Plugins.MossTank.Tests/VtankWeaponLadderTests.cs :: TheRatingWeightsAreTheOnesTheReferenceMacroUses
    #[test]
    fn the_rating_weights_are_the_ones_the_reference_macro_uses() {
        assert_eq!(rating_of(&weapon(1, "Plain", 0x0001)), 0);
        let with_imbue = |imbue| EquipmentItem {
            imbued_effect: imbue,
            ..weapon(1, "Imbued", 0x0001)
        };
        assert_eq!(rating_of(&with_imbue(0x0004)), 4000);
        assert_eq!(rating_of(&with_imbue(0x0001)), 2000);
        assert_eq!(rating_of(&with_imbue(0x0002)), 1000);
        assert_eq!(
            rating_of(&EquipmentItem {
                armor_cleaving: true,
                crushing_blow: true,
                biting_strike: true,
                ..weapon(1, "Quest", 0x0001)
            }),
            700
        );
    }

    // Source: tests/AcDream.Plugins.MossTank.Tests/VtankWeaponLadderTests.cs :: AnElementTheMonsterAlreadyCarriesTakesTheBestRatedWeapon
    #[test]
    fn an_element_the_monster_already_carries_takes_the_best_rated_weapon() {
        let imbued = EquipmentItem {
            imbued_effect: 0x0200,
            ..weapon(1, "Fire Rending Dagger", 0x0002)
        };
        let rated = EquipmentItem {
            imbued_effect: 0x0004,
            ..weapon(2, "Rending Axe", 0x0010)
        };
        let items = [imbued, rated];
        let fire = [MonsterDamageType::Fire];
        assert_eq!(
            run(
                &items,
                &|_| true,
                &fire,
                -1,
                &|e| e == MonsterDamageType::Fire,
                true,
                true,
                0
            ),
            2
        );
        assert_eq!(
            run(&items, &|_| true, &fire, -1, &|_| false, true, true, 0),
            1
        );
    }

    // Source: tests/AcDream.Plugins.MossTank.Tests/VtankWeaponLadderTests.cs :: OnlyProfiledWeaponsAreConsidered
    #[test]
    fn only_profiled_weapons_are_considered() {
        let profiled = weapon(1, "Listed", 0x0010);
        let stranger = EquipmentItem {
            imbued_effect: 0x0200,
            ..weapon(2, "Unlisted", 0x0010)
        };
        assert_eq!(
            run(
                &[profiled, stranger],
                &|item| item.name == "Listed",
                &[MonsterDamageType::Fire],
                -1,
                &|_| false,
                true,
                true,
                0
            ),
            1
        );
    }

    // Source: tests/AcDream.Plugins.MossTank.Tests/VtankWeaponLadderTests.cs :: AWandNeedsTheSchoolItCastsFrom
    #[test]
    fn a_wand_needs_the_school_it_casts_from() {
        let wand = caster(1, "Fire Wand", 0x0010);
        let sword = weapon(3, "Heavy Sword", 0x0001);
        let both = [wand.clone(), sword.clone()];
        assert_eq!(
            pick_with_schools(&both, false, false, MonsterDamageType::Fire),
            3
        );
        assert_eq!(
            pick_with_schools(&both, true, false, MonsterDamageType::Fire),
            1
        );

        let void_wand = caster(2, "Void Wand", 0x0400);
        let void_pair = [void_wand, sword];
        assert_eq!(
            pick_with_schools(&void_pair, true, false, MonsterDamageType::VoidBasic),
            3
        );
        assert_eq!(
            pick_with_schools(&void_pair, false, true, MonsterDamageType::VoidBasic),
            2
        );

        assert_eq!(
            pick_with_schools(&[wand], false, false, MonsterDamageType::Fire),
            1
        );
    }

    // Source: tests/AcDream.Plugins.MossTank.Tests/VtankWeaponLadderTests.cs :: TheRulesOffHandPickIsNotTakenByTheMainHandToo
    #[test]
    fn the_rules_off_hand_pick_is_not_taken_by_the_main_hand_too() {
        let best = EquipmentItem {
            imbued_effect: 0x0200,
            ..weapon(1, "Fire Rending Dagger", 0x0010)
        };
        let other = weapon(2, "Plain Dagger", 0x0010);
        let items = [best, other];
        assert_eq!(pick(&items, MonsterDamageType::Fire), 1);
        assert_eq!(
            run(
                &items,
                &|_| true,
                &[MonsterDamageType::Fire],
                -1,
                &|_| false,
                true,
                true,
                1
            ),
            2
        );
    }

    // Owner decision 31 (2026-10-15): the C#'s best-rated step wrote its map
    // before recording the order, so it never fired; fixed here and in the
    // C# (register COMBAT-6). Before the fix the plain weapon (1) won.
    #[test]
    fn a_rated_weapon_of_the_wanted_element_beats_a_plain_one() {
        let rated = EquipmentItem {
            imbued_effect: 0x0001,
            ..weapon(2, "Critical Fire Sword", 0x0010)
        };
        let plain = weapon(1, "Fire Sword", 0x0010);
        assert_eq!(pick(&[rated, plain], MonsterDamageType::Fire), 2);
    }

    // Owner decision 31: the step keeps the best-rated weapon per element,
    // whatever order the weapons come in.
    #[test]
    fn the_best_rated_weapon_of_the_wanted_element_wins() {
        let rending = EquipmentItem {
            imbued_effect: 0x0004,
            ..weapon(1, "Armor Rending Fire Axe", 0x0010)
        };
        let crippling = EquipmentItem {
            imbued_effect: 0x0002,
            ..weapon(2, "Crippling Fire Axe", 0x0010)
        };
        let plain = weapon(3, "Fire Axe", 0x0010);
        let fire = MonsterDamageType::Fire;
        assert_eq!(
            pick(&[rending.clone(), crippling.clone(), plain.clone()], fire),
            1
        );
        assert_eq!(pick(&[plain, crippling, rending], fire), 1);
    }

    // Owner decision 31: the elements are tried in the order the fight wants
    // them, and a rated weapon of any wanted element comes before a plain one.
    #[test]
    fn the_best_rated_step_follows_the_wanted_order_and_beats_plain_weapons() {
        let rated_fire = EquipmentItem {
            imbued_effect: 0x0004,
            ..weapon(1, "Armor Rending Fire Axe", 0x0010)
        };
        let rated_cold = EquipmentItem {
            imbued_effect: 0x0002,
            ..weapon(2, "Crippling Frost Axe", 0x0008)
        };
        let plain_cold = weapon(3, "Frost Axe", 0x0008);
        let cold_then_fire = [MonsterDamageType::Cold, MonsterDamageType::Fire];
        let wants = |items: &[EquipmentItem]| {
            run(
                items,
                &|_| true,
                &cold_then_fire,
                -1,
                &|_| false,
                true,
                true,
                0,
            )
        };
        assert_eq!(
            wants(&[rated_fire.clone(), rated_cold, plain_cold.clone()]),
            2
        );
        assert_eq!(wants(&[rated_fire, plain_cold]), 1);
    }

    // Owner decision 31: a plain launcher with a good rating stands in for
    // every wanted element its ammunition can carry.
    #[test]
    fn a_rated_plain_launcher_stands_in_for_a_wanted_element() {
        let bow = EquipmentItem {
            imbued_effect: 0x0001,
            ..launcher(1)
        };
        let sword = weapon(2, "Frost Sword", 0x0008);
        assert_eq!(pick(&[bow, sword], MonsterDamageType::Cold), 1);
    }

    // Source: tests/AcDream.Plugins.MossTank.Tests/VtankAmmunitionDatabaseTests.cs :: LauncherTypeFollowsTheAmmoType
    #[test]
    fn launcher_type_follows_the_ammo_type() {
        assert_eq!(launcher_type(&launcher(1)), 5);
        assert_eq!(launcher_type(&launcher(2)), 6);
        assert_eq!(launcher_type(&launcher(4)), 7);
    }

    // Source: tests/AcDream.Plugins.MossTank.Tests/VtankAmmunitionDatabaseTests.cs :: LauncherKindRequiresMissileClassAndAnExactAmmoType
    #[test]
    fn launcher_kind_requires_missile_class_and_an_exact_ammo_type() {
        assert_eq!(
            launcher_type(&EquipmentItem {
                object_class: ObjectClass::MeleeWeapon,
                ..launcher(1)
            }),
            0
        );
        assert_eq!(launcher_type(&launcher(0x80)), 0);
        assert_eq!(missile_kind(&launcher(0)), MissileKind::Thrown);
    }

    // ---- The stronger of equal weapons (COMBAT-10). New, not a port. ----

    /// The pick with every weapon's `damage` as its strength, 0 for one
    /// that is not known.
    fn strongest(items: &[EquipmentItem], wanted: &[MonsterDamageType], species: i32) -> Selection {
        strongest_with(items, wanted, species, &|_| false, true)
    }

    fn strongest_with(
        items: &[EquipmentItem],
        wanted: &[MonsterDamageType],
        species: i32,
        already_vulnerable: &dyn Fn(MonsterDamageType) -> bool,
        by_damage: bool,
    ) -> Selection {
        let strength = |item: &EquipmentItem| {
            (item.damage != 0).then_some(Strength {
                value: f64::from(item.damage) / 10.0,
                skill: item.weapon_skill.cast_unsigned(),
            })
        };
        select(&Request {
            items,
            is_profiled: &|_| true,
            wanted,
            species,
            can_deliver: &|_, _| true,
            already_vulnerable,
            war_trained: true,
            void_trained: true,
            exclude_object_id: 0,
            strength: if by_damage { Some(&strength) } else { None },
        })
    }

    fn hits(id: u32, damage: i32, item: EquipmentItem) -> EquipmentItem {
        EquipmentItem {
            object_id: id,
            damage,
            ..item
        }
    }

    const FIRE: [MonsterDamageType; 1] = [MonsterDamageType::Fire];

    /// Asserts that the pick is `id` with the setting on, and `without`
    /// with it off.
    fn assert_pick(
        items: &[EquipmentItem],
        species: i32,
        step: Step,
        id: u32,
        without: u32,
    ) -> Selection {
        let on = strongest(items, &FIRE, species);
        assert_eq!((on.object_id, on.step), (id, step));
        let off = strongest_with(items, &FIRE, species, &|_| false, false);
        assert_eq!((off.object_id, off.step), (without, step));
        assert_eq!((off.strength, off.beat), (None, None));
        on
    }

    #[test]
    fn the_strongest_of_the_slayers_wins() {
        let slayer = |id, damage, damage_type| EquipmentItem {
            slayer_creature_type: 12,
            ..hits(id, damage, weapon(id, "Slayer", damage_type))
        };
        // The element plays no part in this step, and is the pick's own.
        let items = [
            slayer(1, 500, 0x0008),
            slayer(2, 400, 0x0010),
            hits(3, 900, weapon(3, "Fire Axe", 0x0010)),
        ];
        let pick = assert_pick(&items, 12, Step::Slayer, 1, 2);
        assert_eq!(pick.element, MonsterDamageType::Cold);
    }

    #[test]
    fn the_strongest_imbued_weapon_of_the_element_wins() {
        let rending = |id, damage| EquipmentItem {
            imbued_effect: 0x0200,
            ..hits(id, damage, weapon(id, "Fire Rending Sword", 0x0010))
        };
        let items = [
            rending(1, 500),
            rending(2, 400),
            hits(3, 900, weapon(3, "Fire Axe", 0x0010)),
        ];
        let pick = assert_pick(&items, -1, Step::Imbue, 1, 2);
        assert_eq!(pick.element, MonsterDamageType::Fire);
        assert_eq!(pick.strength, Some(50.0));
        assert_eq!(
            pick.beat,
            Some(Beaten {
                object_id: 2,
                strength: 40.0
            })
        );
    }

    #[test]
    fn the_strongest_of_the_best_rated_weapons_wins() {
        let rated = |id, damage, imbue| EquipmentItem {
            imbued_effect: imbue,
            ..hits(id, damage, weapon(id, "Rated Sword", 0x0010))
        };
        // The last has a lower rating, so it never ties.
        let items = [
            rated(1, 400, 0x0004),
            rated(2, 500, 0x0004),
            rated(3, 900, 0x0002),
        ];
        assert_pick(&items, -1, Step::Rating, 2, 1);
        // So for an element the monster is already vulnerable to.
        let vulnerable = strongest_with(&items, &FIRE, -1, &|_| true, true);
        assert_eq!((vulnerable.object_id, vulnerable.step), (2, Step::Rating));
    }

    #[test]
    fn the_strongest_plain_weapon_of_the_element_wins() {
        let items = [
            hits(1, 500, weapon(1, "Fire Sword", 0x0010)),
            hits(2, 400, weapon(2, "Flaming Sword", 0x0010)),
            hits(3, 900, weapon(3, "Frost Sword", 0x0008)),
        ];
        assert_pick(&items, -1, Step::Element, 1, 2);
    }

    #[test]
    fn the_other_steps_keep_the_ladders_pick() {
        // A rated caster without an element.
        let rated = |id, damage| EquipmentItem {
            imbued_effect: 0x0001,
            ..hits(id, damage, caster(id, "Critical Orb", 0))
        };
        assert_pick(
            &[rated(1, 900), rated(2, 100)],
            -1,
            Step::CasterFallback,
            2,
            2,
        );
        // Any launcher.
        let bow = |id, damage| hits(id, damage, launcher(1));
        let pick = assert_pick(&[bow(1, 900), bow(2, 100)], -1, Step::AnyLauncher, 2, 2);
        assert_eq!((pick.strength, pick.beat), (Some(10.0), None));
        // The last resort.
        let cold = |id, damage| hits(id, damage, weapon(id, "Frost Sword", 0x0008));
        assert_pick(&[cold(1, 900), cold(2, 100)], -1, Step::LastResort, 2, 2);
        assert_pick(&[], -1, Step::Nothing, 0, 0);
    }

    #[test]
    fn weapons_of_another_skill_or_launcher_type_are_not_compared() {
        let sword = |id, damage| hits(id, damage, weapon(id, "Fire Sword", 0x0010));
        let axe = EquipmentItem {
            weapon_skill: 45,
            ..sword(1, 900)
        };
        assert_pick(
            &[axe, sword(2, 400), sword(3, 300)],
            -1,
            Step::Element,
            2,
            3,
        );
        // One skill shoots both.
        let fire = |id, damage, ammo| EquipmentItem {
            damage_type: 0x0010,
            ..hits(id, damage, launcher(ammo))
        };
        assert_pick(
            &[fire(1, 900, 2), fire(2, 400, 1), fire(3, 300, 1)],
            -1,
            Step::Element,
            2,
            3,
        );
    }

    /// Casters name no weapon skill: what they are cast with is the school.
    #[test]
    fn a_void_caster_is_not_compared_with_a_war_one() {
        let orb = |id, damage, damage_type| EquipmentItem {
            slayer_creature_type: 12,
            ..hits(id, damage, caster(id, "Slayer Orb", damage_type))
        };
        let items = [
            orb(1, 900, 0x0400),
            orb(2, 400, 0x0008),
            orb(3, 300, 0x0010),
        ];
        assert_pick(&items, 12, Step::Slayer, 2, 3);
    }

    #[test]
    fn an_unknown_strength_leaves_the_ladders_pick() {
        let sword = |id, damage| hits(id, damage, weapon(id, "Fire Sword", 0x0010));
        let pick = assert_pick(&[sword(1, 900), sword(2, 0)], -1, Step::Element, 2, 2);
        assert_eq!((pick.strength, pick.beat), (None, None));
        // One that is not the pick is passed over; the others still count.
        let items = [sword(1, 500), sword(2, 0), sword(3, 400)];
        let pick = assert_pick(&items, -1, Step::Element, 1, 3);
        assert_eq!(pick.beat.map(|beaten| beaten.object_id), Some(3));
    }

    #[test]
    fn equal_strength_leaves_the_ladders_pick() {
        let sword = |id, imbue| EquipmentItem {
            imbued_effect: imbue,
            ..hits(id, 400, weapon(id, "Fire Sword", 0x0010))
        };
        let pick = assert_pick(&[sword(1, 0), sword(2, 0)], -1, Step::Element, 2, 2);
        assert_eq!(pick.beat.map(|beaten| beaten.object_id), Some(1));
        assert_pick(&[sword(1, 4), sword(2, 4)], -1, Step::Rating, 1, 1);
        // The same of two that both beat the pick.
        let weak = hits(3, 300, weapon(3, "Fire Sword", 0x0010));
        assert_pick(&[sword(1, 0), sword(2, 0), weak], -1, Step::Element, 2, 3);
    }

    /// A modifier worked out by taking a spell off again differs in the
    /// last digits from one that never had it.
    #[test]
    fn a_difference_in_the_last_digits_is_no_difference() {
        let items = [
            caster(1, "Fire Wand", 0x0010),
            caster(2, "Fire Orb", 0x0010),
        ];
        let strength = |item: &EquipmentItem| {
            let value = if item.object_id == 1 {
                1.1 + f64::from(0.07_f32) - 0.07
            } else {
                1.1
            };
            Some(Strength { value, skill: 0 })
        };
        assert!(strength(&items[0]).unwrap().value > strength(&items[1]).unwrap().value);
        let pick = select(&Request {
            items: &items,
            is_profiled: &|_| true,
            wanted: &FIRE,
            species: -1,
            can_deliver: &|_, _| true,
            already_vulnerable: &|_| false,
            war_trained: true,
            void_trained: true,
            exclude_object_id: 0,
            strength: Some(&strength),
        });
        assert_eq!(pick.object_id, 2);
    }

    #[test]
    fn the_next_best_weapon_is_the_second_strongest() {
        let sword = |id, damage| hits(id, damage, weapon(id, "Fire Sword", 0x0010));
        for order in [[300, 500, 400], [500, 400, 300], [400, 300, 500]] {
            let items: Vec<_> = (1..)
                .zip(order)
                .map(|(id, damage)| sword(id, damage))
                .collect();
            let pick = strongest(&items, &FIRE, -1);
            assert_eq!(pick.strength, Some(50.0), "{order:?}");
            assert_eq!(pick.beat.map(|b| b.strength), Some(40.0), "{order:?}");
        }
    }
}
