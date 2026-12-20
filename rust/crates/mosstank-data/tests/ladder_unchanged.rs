//! Without strengths the ladder picks what it picked before it knew any
//! (`WeaponByDamage` off). The picks of the ladder as it was then, at
//! 555ef85, over the item lists made below are kept as one hash a batch; a
//! change to the lists or to their hashing needs them taken from that
//! version again.

use ac_plugin_abi::items::EquipmentItem;
use ac_plugin_abi::world::ObjectClass;
use mosstank_data::damage::MonsterDamageType;
use mosstank_data::weapon::ladder::{Request, Selection, Step, select};

/// Lists in a batch.
const BATCH: usize = 1000;

/// The old ladder's picks, a hash a batch.
const OLD_PICKS: [u64; 12] = [
    0xF1CF_557D_0B71_8ECE,
    0x6F61_D7FE_5AE0_973B,
    0x65A9_3E89_337B_44F2,
    0x792F_1C0A_9BB3_D463,
    0x9BA2_D55F_336D_EE09,
    0x429B_624B_2D20_24DF,
    0xA20D_4D44_A333_0F65,
    0xFB68_2EC1_5B68_B155,
    0x65CA_428F_3BB1_D857,
    0x6740_359B_DA81_C3E3,
    0x7D27_5F17_E181_2F91,
    0x28BF_07AF_E151_9267,
];

const ELEMENTS: [MonsterDamageType; 9] = [
    MonsterDamageType::Slash,
    MonsterDamageType::Pierce,
    MonsterDamageType::Bludgeon,
    MonsterDamageType::Cold,
    MonsterDamageType::Fire,
    MonsterDamageType::Acid,
    MonsterDamageType::Electric,
    MonsterDamageType::VoidBasic,
    MonsterDamageType::Nether,
];

/// A fixed sequence of numbers (xorshift).
struct Sequence(u64);

impl Sequence {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % limit as u64).unwrap()
    }

    fn of<T: Copy>(&mut self, choices: &[T]) -> T {
        choices[self.below(choices.len())]
    }
}

fn item(object_id: u32, next: &mut Sequence) -> EquipmentItem {
    EquipmentItem {
        object_id,
        object_class: next.of(&[
            ObjectClass::MeleeWeapon,
            ObjectClass::MissileWeapon,
            ObjectClass::MissileWeapon,
            ObjectClass::WandStaffOrb,
        ]),
        ammo_type: next.of(&[0, 1, 2, 4]),
        valid_locations: if next.below(12) == 0 { 1 } else { 0x0010_0000 },
        damage_type: next.of(&[0, 0, 1, 2, 4, 8, 16, 32, 64, 0x400]),
        imbued_effect: next.of(&[0, 0, 0, 1, 2, 4, 0x200, 0x80, 0x201]),
        resistance_cleaving: next.of(&[0, 0, 0, 0, 16, 8]),
        slayer_creature_type: next.of(&[0, 0, 0, 0, 0, 7]),
        biting_strike: next.below(6) == 0,
        crushing_blow: next.below(6) == 0,
        ..EquipmentItem::default()
    }
}

/// The ladder's answer to the next list and question of the sequence.
fn pick(next: &mut Sequence) -> Selection {
    let count = next.below(7);
    let items: Vec<EquipmentItem> = (1..).take(count).map(|id| item(id, next)).collect();
    let wants = next.below(4);
    let wanted: Vec<MonsterDamageType> = (0..wants).map(|_| next.of(&ELEMENTS)).collect();
    let species = next.of(&[-1, 7, 9]);
    let (war_trained, void_trained) = (next.below(2) == 0, next.below(2) == 0);
    let exclude_object_id = u32::try_from(next.below(4)).unwrap();
    let (undelivered, vulnerable) = (next.below(1 << 20), next.below(1 << 9));
    let index = |element| ELEMENTS.iter().position(|&e| e == element).unwrap_or(0);
    select(&Request {
        items: &items,
        is_profiled: &|item| item.object_id != 5,
        wanted: &wanted,
        species,
        can_deliver: &|item, element| {
            let bit = (item.object_id as usize * 3 + index(element)) % 20;
            item.ammo_type == 0 || undelivered >> bit & 1 == 0
        },
        already_vulnerable: &|element| vulnerable >> index(element) & 1 == 1,
        war_trained,
        void_trained,
        exclude_object_id,
        strength: None,
    })
}

#[test]
fn without_strengths_the_picks_are_the_old_ones() {
    let mut next = Sequence(0x9E37_79B9_7F4A_7C15);
    let mut steps = Vec::new();
    let picks = OLD_PICKS.map(|_| {
        // FNV-1a over each pick and whether it was the last resort.
        (0..BATCH).fold(0xCBF2_9CE4_8422_2325_u64, |hash, _| {
            let pick = pick(&mut next);
            if !steps.contains(&pick.step) {
                steps.push(pick.step);
            }
            let answer = u64::from(pick.object_id) * 2 + u64::from(pick.step == Step::LastResort);
            (hash ^ answer).wrapping_mul(0x0100_0000_01B3)
        })
    });
    assert_eq!(picks, OLD_PICKS);
    // Every step had its say, the empty list's too.
    assert_eq!(steps.len(), 8, "{steps:?}");
}
