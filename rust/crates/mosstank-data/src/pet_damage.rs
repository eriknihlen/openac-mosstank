//! How hard the pet of each summoning essence hits, and the pet score the
//! Items page shows and the summoner compares.
//!
//! The table is generated once from the server's world data (the pet each
//! essence summons, its Strength, its attack body parts and attack
//! animations): for each essence type, the pet's average and maximum hit of
//! one strike with its Strength counted, before any rating, and how many
//! strikes it makes a second on average (the attack animation, the random
//! pause before the next attack, and attack rolls the pet has no animation
//! for, which cost a tick). The generator is in the private documentation
//! repository (`rust/scripts/pet-damage`). Monster armour, resistances and
//! the chance to hit are left out: they are the same for every pet of one
//! level.

/// A pet's hitting, before the essence's ratings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PetDamage {
    /// The average hit of one strike.
    pub average: f32,
    /// The highest hit of one strike, which a critical strike uses.
    pub maximum: f32,
    /// Strikes a second, on average.
    pub strikes_per_second: f32,
}

/// The ratings an essence gives its pet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PetRatings {
    /// Damage rating: each point adds 1% to every hit.
    pub damage: i32,
    /// Critical rating: each point adds 1% to the 10% chance of a critical strike.
    pub critical: i32,
    /// Critical damage rating: added to the damage rating on a critical strike.
    pub critical_damage: i32,
}

/// The chance of a critical strike with no rating.
const BASE_CRITICAL_CHANCE: f64 = 0.10;

/// The int property of an item's damage rating.
pub const DAMAGE_RATING_PROPERTY: u32 = 370;
/// The int property of an item's critical rating.
pub const CRITICAL_RATING_PROPERTY: u32 = 372;
/// The int property of an item's critical damage rating.
pub const CRITICAL_DAMAGE_RATING_PROPERTY: u32 = 374;

/// The ratings an appraised essence gives its pet; a rating it does not
/// carry is none.
#[must_use]
pub fn ratings_of(properties: &ac_plugin_abi::world::ItemProperties) -> PetRatings {
    let rating = |id| properties.int(id).unwrap_or(0);
    PetRatings {
        damage: rating(DAMAGE_RATING_PROPERTY),
        critical: rating(CRITICAL_RATING_PROPERTY),
        critical_damage: rating(CRITICAL_DAMAGE_RATING_PROPERTY),
    }
}

/// An appraised essence's pet score, when the table knows its pet.
#[must_use]
pub fn essence_score(
    weenie_class_id: u32,
    properties: &ac_plugin_abi::world::ItemProperties,
) -> Option<f64> {
    pet_damage(weenie_class_id).map(|pet| pet_score(pet, ratings_of(properties)))
}

/// The pet of an essence type (its weenie class), when the table knows it.
#[must_use]
pub fn pet_damage(weenie_class_id: u32) -> Option<PetDamage> {
    PETS.binary_search_by_key(&weenie_class_id, |(id, ..)| *id)
        .ok()
        .map(|at| {
            let (_, average, maximum, strikes_per_second) = PETS[at];
            PetDamage {
                average,
                maximum,
                strikes_per_second,
            }
        })
}

/// Every essence type the table knows, in the table's order.
pub fn essence_types() -> impl Iterator<Item = u32> {
    PETS.iter().map(|(id, ..)| *id)
}

/// The pet score: the pet's estimated damage a second with the essence's
/// ratings. A strike is critical with a 10% chance plus 1% a critical
/// rating point; a critical strike hits for twice the highest hit, with the
/// critical damage rating added to the damage rating. Higher is better.
#[must_use]
pub fn pet_score(pet: PetDamage, ratings: PetRatings) -> f64 {
    let percent = |rating: i32| f64::from(rating.max(0)) / 100.0;
    let critical = (BASE_CRITICAL_CHANCE + percent(ratings.critical)).clamp(0.0, 1.0);
    let damage = percent(ratings.damage);
    let normal = f64::from(pet.average) * (1.0 + damage);
    let critical_hit =
        f64::from(pet.maximum) * 2.0 * (1.0 + damage + percent(ratings.critical_damage));
    ((1.0 - critical) * normal + critical * critical_hit) * f64::from(pet.strikes_per_second)
}

/// Essence type, average hit, highest hit, strikes a second; by type.
/// Generated numbers, some of which happen to be near a constant like pi/8.
#[rustfmt::skip]
#[allow(clippy::approx_constant)]
const PETS: &[(u32, f32, f32, f32)] = &[
    (48878, 68.44, 91.25, 0.4454), // Copper Golem Essence
    (48880, 232.97, 310.62, 0.5098), // Coral Golem Essence
    (48882, 160.44, 226.50, 0.3670), // Gold Golem Essence
    (48884, 304.31, 405.75, 0.5411), // Iron Golem Essence
    (48886, 16.82, 22.43, 0.4029), // Mud Golem Essence
    (48888, 122.70, 163.60, 0.4552), // Oak Golem Essence
    (48890, 51.45, 68.60, 0.4223), // Sandstone Golem Essence
    (48942, 92.39, 147.82, 0.5966), // Fire Skeleton Minion Essence (50)
    (48944, 163.60, 261.76, 0.6101), // Fire Skeleton Minion Essence (80)
    (48945, 199.60, 319.36, 0.6390), // Fire Skeleton Minion Essence (100)
    (48946, 267.14, 427.42, 0.6708), // Fire Skeleton Bushi Essence (125)
    (48947, 348.27, 557.23, 0.7060), // Fire Skeleton Bushi Essence (150)
    (48948, 419.28, 670.84, 0.7060), // Fire Skeleton Bushi Essence (180)
    (48956, 1394.77, 2231.62, 0.7060), // Fire Skeleton Samurai Essence
    (48957, 1426.89, 2283.02, 0.7060), // Incendiary Knight Essence
    (48959, 108.36, 173.38, 0.5078), // Fire Elemental Essence (50)
    (48961, 189.16, 302.66, 0.5202), // Fire Elemental Essence (80)
    (48963, 229.33, 366.93, 0.5471), // Fire Elemental Essence (100)
    (48965, 291.99, 467.18, 0.5769), // Fire Child Essence (125)
    (48967, 380.39, 608.62, 0.6102), // Fire Child Essence (150)
    (48969, 456.47, 730.35, 0.6102), // Fire Child Essence (180)
    (48972, 92.39, 147.82, 0.5966), // Acid Zombie Essence (50)
    (49212, 1394.77, 2231.62, 0.7060), // Frost Skeleton Samurai Essence
    (49213, 92.39, 147.82, 0.5966), // Acid Skeleton Minion Essence (50)
    (49214, 163.60, 261.76, 0.6101), // Acid Skeleton Minion Essence (80)
    (49215, 199.60, 319.36, 0.6390), // Acid Skeleton Minion Essence (100)
    (49216, 267.14, 427.42, 0.6708), // Acid Skeleton Bushi Essence (125)
    (49217, 348.27, 557.23, 0.7060), // Acid Skeleton Bushi Essence (150)
    (49218, 419.28, 670.84, 0.7060), // Acid Skeleton Bushi Essence (180)
    (49219, 1394.77, 2231.62, 0.7060), // Acid Skeleton Samurai Essence
    (49220, 92.39, 147.82, 0.5966), // Lightning Skeleton Minion Essence (50)
    (49221, 163.60, 261.76, 0.6101), // Lightning Skeleton Minion Essence (80)
    (49222, 199.60, 319.36, 0.6390), // Lightning Skeleton Minion Essence (100)
    (49223, 267.14, 427.42, 0.6708), // Lightning Skeleton Bushi Essence (125)
    (49224, 348.27, 557.23, 0.7060), // Lightning Skeleton Bushi Essence (150)
    (49225, 419.28, 670.84, 0.7060), // Lightning Skeleton Bushi Essence (180)
    (49226, 1394.77, 2231.62, 0.7060), // Lightning Skeleton Samurai Essence
    (49227, 92.39, 147.82, 0.5966), // Frost Skeleton Minion Essence (50)
    (49228, 163.60, 261.76, 0.6101), // Frost Skeleton Minion Essence (80)
    (49229, 199.60, 319.36, 0.6390), // Frost Skeleton Minion Essence (100)
    (49230, 267.14, 427.42, 0.6708), // Frost Skeleton Bushi Essence (125)
    (49231, 348.27, 557.23, 0.7060), // Frost Skeleton Bushi Essence (150)
    (49232, 419.28, 670.84, 0.7060), // Frost Skeleton Bushi Essence (180)
    (49233, 1394.77, 2231.62, 0.7060), // Frigid Zombie Essence
    (49234, 163.60, 261.76, 0.6101), // Acid Zombie Essence (80)
    (49235, 199.60, 319.36, 0.6390), // Acid Zombie Essence (100)
    (49236, 267.14, 427.42, 0.6708), // Acid Zombie Essence (125)
    (49237, 348.27, 557.23, 0.7060), // Acid Zombie Essence (150)
    (49238, 419.28, 670.84, 0.7060), // Acid Zombie Essence (180)
    (49239, 1394.77, 2231.62, 0.7060), // Blistered Zombie Essence
    (49240, 92.39, 147.82, 0.5966), // Lightning Zombie Essence (50)
    (49241, 163.60, 261.76, 0.6101), // Lightning Zombie Essence (80)
    (49242, 199.60, 319.36, 0.6390), // Lightning Zombie Essence (100)
    (49243, 267.14, 427.42, 0.6708), // Lightning Zombie Essence (125)
    (49244, 348.27, 557.23, 0.7060), // Lightning Zombie Essence (150)
    (49245, 419.28, 670.84, 0.7060), // Lightning Zombie Essence (180)
    (49246, 1394.77, 2231.62, 0.7060), // Shocked Zombie Essence
    (49247, 92.39, 147.82, 0.5966), // Fire Zombie Essence (50)
    (49248, 163.60, 261.76, 0.6101), // Fire Zombie Essence (80)
    (49249, 199.60, 319.36, 0.6390), // Fire Zombie Essence (100)
    (49250, 267.14, 427.42, 0.6708), // Fire Zombie Essence (125)
    (49251, 348.27, 557.23, 0.7060), // Fire Zombie Essence (150)
    (49252, 419.28, 670.84, 0.7060), // Fire Zombie Essence (180)
    (49253, 1394.77, 2231.62, 0.7060), // Charred Zombie Essence
    (49254, 92.39, 147.82, 0.5966), // Frost Zombie Essence (50)
    (49255, 163.60, 261.76, 0.6101), // Frost Zombie Essence (80)
    (49256, 199.60, 319.36, 0.6390), // Frost Zombie Essence (100)
    (49257, 267.14, 427.42, 0.6708), // Frost Zombie Essence (125)
    (49258, 348.27, 557.23, 0.7060), // Frost Zombie Essence (150)
    (49259, 419.28, 670.84, 0.7060), // Frost Zombie Essence (180)
    (49260, 1394.77, 2231.62, 0.7060), // Glacial Knight Essence
    (49261, 108.36, 173.38, 0.5078), // Acid Elemental Essence (50)
    (49262, 189.16, 302.66, 0.5202), // Acid Elemental Essence (80)
    (49263, 229.33, 366.93, 0.5471), // Acid Elemental Essence (100)
    (49264, 291.99, 467.18, 0.5769), // Acid Child Essence (125)
    (49265, 380.39, 608.62, 0.6102), // Acid Child Essence (150)
    (49266, 456.47, 730.35, 0.6102), // Acid Child Essence (180)
    (49267, 1394.77, 2231.62, 0.7060), // Caustic Knight Essence
    (49268, 108.36, 173.38, 0.5078), // Lightning Elemental Essence (50)
    (49269, 189.16, 302.66, 0.5202), // Lightning Elemental Essence (80)
    (49270, 229.33, 366.93, 0.5471), // Lightning Elemental Essence (100)
    (49271, 291.99, 467.18, 0.5769), // Lightning Child Essence (125)
    (49272, 380.39, 608.62, 0.6102), // Lightning Child Essence (150)
    (49273, 456.47, 730.35, 0.6102), // Lightning Child Essence (180)
    (49274, 1394.77, 2231.62, 0.7060), // Galvanic Knight Essence
    (49275, 108.36, 173.38, 0.5078), // Frost Elemental Essence (50)
    (49276, 189.16, 302.66, 0.5202), // Frost Elemental Essence (80)
    (49277, 229.33, 366.93, 0.5471), // Frost Elemental Essence (100)
    (49278, 291.99, 467.18, 0.5769), // Frost Child Essence (125)
    (49279, 380.39, 608.62, 0.6102), // Frost Child Essence (150)
    (49280, 456.47, 730.35, 0.6102), // Frost Child Essence (180)
    (49281, 2586.66, 3448.88, 0.4193), // K'nath R'ajed Essence
    (49282, 224.93, 264.62, 0.3387), // Acid K'nath Essence (50)
    (49283, 403.27, 474.44, 0.3482), // Acid K'nath Essence (80)
    (49284, 458.21, 539.07, 0.3691), // Acid K'nath Essence (100)
    (49285, 561.86, 661.01, 0.3926), // Acid K'nath Essence (125)
    (49286, 733.46, 862.89, 0.4193), // Acid K'nath Essence (150)
    (49287, 878.31, 1033.31, 0.4193), // Acid K'nath Essence (180)
    (49288, 2931.54, 3448.88, 0.4193), // K'nath Y'nda Essence
    (49289, 224.93, 264.62, 0.3387), // Lightning K'nath Essence (50)
    (49290, 403.27, 474.44, 0.3482), // Lightning K'nath Essence (80)
    (49291, 458.21, 539.07, 0.3691), // Lightning K'nath Essence (100)
    (49292, 561.86, 661.01, 0.3926), // Lightning K'nath Essence (125)
    (49293, 733.46, 862.89, 0.4193), // Lightning K'nath Essence (150)
    (49294, 878.31, 1033.31, 0.4193), // Lightning K'nath Essence (180)
    (49295, 2931.54, 3448.88, 0.4193), // K'nath T'soct Essence
    (49296, 224.93, 264.62, 0.3387), // Fire K'nath Essence (50)
    (49297, 403.27, 474.44, 0.3482), // Fire K'nath Essence (80)
    (49298, 458.21, 539.07, 0.3691), // Fire K'nath Essence (100)
    (49299, 561.86, 661.01, 0.3926), // Fire K'nath Essence (125)
    (49300, 733.46, 862.89, 0.4193), // Fire K'nath Essence (150)
    (49301, 878.31, 1033.31, 0.4193), // Fire K'nath Essence (180)
    (49302, 2931.54, 3448.88, 0.4193), // K'nath B'orret Essence
    (49303, 224.93, 264.62, 0.3387), // Frost K'nath Essence (50)
    (49304, 403.27, 474.44, 0.3482), // Frost K'nath Essence (80)
    (49305, 458.21, 539.07, 0.3691), // Frost K'nath Essence (100)
    (49306, 561.86, 661.01, 0.3926), // Frost K'nath Essence (125)
    (49307, 733.46, 862.89, 0.4193), // Frost K'nath Essence (150)
    (49308, 878.31, 1033.31, 0.4193), // Frost K'nath Essence (180)
    (49309, 1673.72, 2434.50, 0.6102), // Blizzard Wisp Essence
    (49310, 132.77, 177.02, 0.5009), // Acid Wisp Essence (50)
    (49311, 237.73, 316.97, 0.5133), // Acid Wisp Essence (80)
    (49312, 275.20, 366.93, 0.5400), // Acid Wisp Essence (100)
    (49313, 369.02, 492.03, 0.5696), // Acid Wisp Essence (125)
    (49314, 480.81, 641.09, 0.6027), // Acid Wisp Essence (150)
    (49315, 578.19, 770.93, 0.6027), // Acid Wisp Essence (180)
    (49316, 1673.72, 2434.50, 0.6102), // Corrosion Wisp Essence
    (49317, 132.77, 177.02, 0.5009), // Lightning Wisp Essence (50)
    (49318, 237.73, 316.97, 0.5133), // Lightning Wisp Essence (80)
    (49319, 275.20, 366.93, 0.5400), // Lightning Wisp Essence (100)
    (49320, 369.02, 492.03, 0.5696), // Lightning Wisp Essence (125)
    (49321, 480.81, 641.09, 0.6027), // Lightning Wisp Essence (150)
    (49322, 578.19, 770.93, 0.6027), // Lightning Wisp Essence (180)
    (49323, 1673.72, 2434.50, 0.6102), // Voltaic Wisp Essence
    (49324, 132.77, 177.02, 0.5009), // Fire Wisp Essence (50)
    (49325, 237.73, 316.97, 0.5133), // Fire Wisp Essence (80)
    (49326, 275.20, 366.93, 0.5400), // Fire Wisp Essence (100)
    (49327, 369.02, 492.03, 0.5696), // Fire Wisp Essence (125)
    (49328, 480.81, 641.09, 0.6027), // Fire Wisp Essence (150)
    (49329, 578.19, 770.93, 0.6027), // Fire Wisp Essence (180)
    (49330, 1673.72, 2434.50, 0.6102), // Incendiary Wisp Essence
    (49331, 132.77, 177.02, 0.5009), // Frost Wisp Essence (50)
    (49332, 237.73, 316.97, 0.5133), // Frost Wisp Essence (80)
    (49333, 275.20, 366.93, 0.5400), // Frost Wisp Essence (100)
    (49334, 369.02, 492.03, 0.5696), // Frost Wisp Essence (125)
    (49335, 480.81, 641.09, 0.6027), // Frost Wisp Essence (150)
    (49336, 578.19, 770.93, 0.6027), // Frost Wisp Essence (180)
    (49337, 1479.30, 2366.87, 0.6371), // Freezing Moar Essence
    (49338, 104.94, 167.90, 0.5324), // Acid Moar Essence (50)
    (49339, 184.05, 294.48, 0.5452), // Acid Moar Essence (80)
    (49340, 223.67, 357.87, 0.5728), // Acid Moar Essence (100)
    (49341, 282.67, 452.27, 0.6032), // Acid Moar Essence (125)
    (49342, 370.25, 592.39, 0.6371), // Acid Moar Essence (150)
    (49343, 442.94, 708.71, 0.6371), // Acid Moar Essence (180)
    (49344, 1479.30, 2366.87, 0.6371), // Blistering Moar Essence
    (49345, 104.94, 167.90, 0.5324), // Lightning Moar Essence (50)
    (49346, 184.05, 294.48, 0.5452), // Lightning Moar Essence (80)
    (49347, 223.67, 357.87, 0.5728), // Lightning Moar Essence (100)
    (49348, 282.67, 452.27, 0.6032), // Lightning Moar Essence (125)
    (49349, 370.25, 592.39, 0.6371), // Lightning Moar Essence (150)
    (49350, 442.94, 708.71, 0.6371), // Lightning Moar Essence (180)
    (49351, 1479.30, 2366.87, 0.6371), // Electrified Moar Essence
    (49352, 104.94, 167.90, 0.5324), // Fire Moar Essence (50)
    (49353, 184.05, 294.48, 0.5452), // Fire Moar Essence (80)
    (49354, 223.67, 357.87, 0.5728), // Fire Moar Essence (100)
    (49355, 282.67, 452.27, 0.6032), // Fire Moar Essence (125)
    (49356, 370.25, 592.39, 0.6371), // Fire Moar Essence (150)
    (49357, 442.94, 708.71, 0.6371), // Fire Moar Essence (180)
    (49358, 1479.30, 2366.87, 0.6371), // Volcanic Moar Essence
    (49359, 104.94, 167.90, 0.5324), // Frost Moar Essence (50)
    (49360, 184.05, 294.48, 0.5452), // Frost Moar Essence (80)
    (49361, 223.67, 357.87, 0.5728), // Frost Moar Essence (100)
    (49362, 282.67, 452.27, 0.6032), // Frost Moar Essence (125)
    (49363, 370.25, 592.39, 0.6371), // Frost Moar Essence (150)
    (49364, 442.94, 708.71, 0.6371), // Frost Moar Essence (180)
    (49365, 1904.55, 2688.77, 0.5463), // Arctic Grievver Essence
    (49366, 142.20, 200.75, 0.4501), // Acid Grievver Essence (50)
    (49367, 246.25, 347.65, 0.4617), // Acid Grievver Essence (80)
    (49368, 285.58, 403.17, 0.4868), // Acid Grievver Essence (100)
    (49369, 364.36, 514.39, 0.5149), // Acid Grievver Essence (125)
    (49370, 475.18, 670.84, 0.5463), // Acid Grievver Essence (150)
    (49371, 570.98, 806.09, 0.5463), // Acid Grievver Essence (180)
    (49372, 1904.55, 2688.77, 0.5463), // Caustic Grievver Essence
    (49373, 142.20, 200.75, 0.4501), // Lightning Grievver Essence (50)
    (49374, 246.25, 347.65, 0.4617), // Lightning Grievver Essence (80)
    (49375, 285.58, 403.17, 0.4868), // Lightning Grievver Essence (100)
    (49376, 364.36, 514.39, 0.5149), // Lightning Grievver Essence (125)
    (49377, 475.18, 670.84, 0.5463), // Lightning Grievver Essence (150)
    (49378, 570.98, 806.09, 0.5463), // Lightning Grievver Essence (180)
    (49379, 1904.55, 2688.77, 0.5463), // Excited Grievver Essence
    (49380, 142.20, 200.75, 0.4501), // Fire Grievver Essence (50)
    (49381, 246.25, 347.65, 0.4617), // Fire Grievver Essence (80)
    (49382, 285.58, 403.17, 0.4868), // Fire Grievver Essence (100)
    (49383, 364.36, 514.39, 0.5149), // Fire Grievver Essence (125)
    (49384, 475.18, 670.84, 0.5463), // Fire Grievver Essence (150)
    (49385, 570.98, 806.09, 0.5463), // Fire Grievver Essence (180)
    (49386, 1904.55, 2688.77, 0.5463), // Scorched Grievver Essence
    (49387, 142.20, 200.75, 0.4501), // Frost Grievver Essence (50)
    (49388, 246.25, 347.65, 0.4617), // Frost Grievver Essence (80)
    (49389, 285.58, 403.17, 0.4868), // Frost Grievver Essence (100)
    (49390, 364.36, 514.39, 0.5149), // Frost Grievver Essence (125)
    (49391, 475.18, 670.84, 0.5463), // Frost Grievver Essence (150)
    (49392, 570.98, 806.09, 0.5463), // Frost Grievver Essence (180)
    (49421, 131.17, 209.87, 0.4139), // Acid Spectre Essence (50)
    (49422, 227.51, 364.01, 0.4249), // Acid Spectre Essence (80)
    (49423, 270.38, 432.61, 0.4488), // Acid Spectre Essence (100)
    (49424, 340.13, 544.21, 0.4755), // Acid Spectre Essence (125)
    (49425, 442.94, 708.71, 0.5056), // Acid Spectre Essence (150)
    (49426, 532.55, 852.08, 0.5056), // Acid Spectre Essence (180)
    (49427, 1489.44, 2383.10, 0.6322), // Acid Maiden Essence
    (49428, 131.17, 209.87, 0.4139), // Lightning Spectre Essence (50)
    (49429, 227.51, 364.01, 0.4249), // Lightning Spectre Essence (80)
    (49430, 270.38, 432.61, 0.4488), // Lightning Spectre Essence (100)
    (49431, 340.13, 544.21, 0.4755), // Lightning Spectre Essence (125)
    (49432, 442.94, 708.71, 0.5056), // Lightning Spectre Essence (150)
    (49433, 532.55, 852.08, 0.5056), // Lightning Spectre Essence (180)
    (49434, 1489.44, 2383.10, 0.6322), // Lightning Maiden Essence
    (49435, 131.17, 209.87, 0.4139), // Fire Spectre Essence (50)
    (49436, 227.51, 364.01, 0.4249), // Fire Spectre Essence (80)
    (49437, 270.38, 432.61, 0.4488), // Fire Spectre Essence (100)
    (49438, 340.13, 544.21, 0.4755), // Fire Spectre Essence (125)
    (49439, 442.94, 708.71, 0.5056), // Fire Spectre Essence (150)
    (49440, 532.55, 852.08, 0.5056), // Fire Spectre Essence (180)
    (49441, 1489.44, 2383.10, 0.6322), // Fire Maiden Essence
    (49442, 131.17, 209.87, 0.4139), // Frost Spectre Essence (50)
    (49443, 227.51, 364.01, 0.4249), // Frost Spectre Essence (80)
    (49444, 270.38, 432.61, 0.4488), // Frost Spectre Essence (100)
    (49445, 340.13, 544.21, 0.4755), // Frost Spectre Essence (125)
    (49446, 442.94, 708.71, 0.5056), // Frost Spectre Essence (150)
    (49447, 532.55, 852.08, 0.5056), // Frost Spectre Essence (180)
    (49448, 1489.44, 2383.10, 0.6322), // Frost Maiden Essence
    (49524, 57.03, 91.25, 0.9231), // Acid Phyntos Wasp Essence (50)
    (49525, 102.25, 163.60, 0.9375), // Acid Phyntos Wasp Essence (80)
    (49526, 141.56, 226.50, 0.9677), // Acid Phyntos Wasp Essence (100)
    (49527, 194.14, 310.62, 1.0000), // Acid Phyntos Wasp Essence (125)
    (49528, 253.59, 405.75, 1.0345), // Acid Phyntos Wasp Essence (150)
    (49529, 304.31, 486.90, 1.0345), // Acid Phyntos Wasp Essence (180)
    (49530, 338.12, 541.00, 3.1034), // Acid Phyntos Swarm Essence
    (49531, 57.03, 91.25, 0.9231), // Fire Phyntos Wasp Essence (50)
    (49532, 102.25, 163.60, 0.9375), // Fire Phyntos Wasp Essence (80)
    (49533, 141.56, 226.50, 0.9677), // Fire Phyntos Wasp Essence (100)
    (49534, 194.14, 310.62, 1.0000), // Fire Phyntos Wasp Essence (125)
    (49535, 253.59, 405.75, 1.0345), // Fire Phyntos Wasp Essence (150)
    (49536, 304.31, 486.90, 1.0345), // Fire Phyntos Wasp Essence (180)
    (49537, 338.12, 541.00, 3.1034), // Fire Phyntos Swarm Essence
    (49538, 57.03, 91.25, 0.9231), // Frost Phyntos Wasp Essence (50)
    (49539, 102.25, 163.60, 0.9375), // Frost Phyntos Wasp Essence (80)
    (49540, 141.56, 226.50, 0.9677), // Frost Phyntos Wasp Essence (100)
    (49541, 194.14, 310.62, 1.0000), // Frost Phyntos Wasp Essence (125)
    (49542, 253.59, 405.75, 1.0345), // Frost Phyntos Wasp Essence (150)
    (49543, 304.31, 486.90, 1.0345), // Frost Phyntos Wasp Essence (180)
    (49544, 338.12, 541.00, 3.1034), // Frost Phyntos Swarm Essence
    (49545, 57.03, 91.25, 0.9231), // Lightning Phyntos Wasp Essence (50)
    (49546, 102.25, 163.60, 0.9375), // Lightning Phyntos Wasp Essence (80)
    (49547, 141.56, 226.50, 0.9677), // Lightning Phyntos Wasp Essence (100)
    (49548, 194.14, 310.62, 1.0000), // Lightning Phyntos Wasp Essence (125)
    (49549, 253.59, 405.75, 1.0345), // Lightning Phyntos Wasp Essence (150)
    (49550, 304.31, 486.90, 1.0345), // Lightning Phyntos Wasp Essence (180)
    (49551, 338.12, 541.00, 3.1034), // Lightning Phyntos Swarm Essence
];
