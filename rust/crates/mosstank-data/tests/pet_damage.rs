//! The pet table and the pet score.

use mosstank_data::pet_damage::{PetDamage, PetRatings, pet_damage, pet_score};

/// A level-180 K'nath: its hit with its Strength counted, and how often.
const KNATH_180: u32 = 49287;

fn near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 0.1,
        "{actual} is not {expected}"
    );
}

#[test]
fn the_table_knows_a_pet_by_its_essence_type() {
    let knath = pet_damage(KNATH_180).unwrap();
    near(f64::from(knath.average), 878.31);
    near(f64::from(knath.maximum), 1033.31);
    assert!((knath.strikes_per_second - 0.4193).abs() < 1e-4);
    assert_eq!(pet_damage(99_999), None);
}

#[test]
fn the_score_is_the_damage_a_second_with_the_critical_strikes_counted() {
    let knath = pet_damage(KNATH_180).unwrap();
    // 90% average hits, 10% critical ones at twice the highest hit.
    near(pet_score(knath, PetRatings::default()), 418.1);
    // Damage 12 on every hit; 19% critical strikes, with 12 + 14 on them.
    let rated = PetRatings {
        damage: 12,
        critical: 9,
        critical_damage: 14,
    };
    near(pet_score(knath, rated), 541.5);
}

#[test]
fn every_rating_raises_the_score_and_none_lowers_it() {
    let pet = PetDamage {
        average: 100.0,
        maximum: 160.0,
        strikes_per_second: 1.0,
    };
    let base = pet_score(pet, PetRatings::default());
    for rated in [
        PetRatings {
            damage: 5,
            ..PetRatings::default()
        },
        PetRatings {
            critical: 5,
            ..PetRatings::default()
        },
        PetRatings {
            critical_damage: 5,
            ..PetRatings::default()
        },
    ] {
        assert!(pet_score(pet, rated) > base, "{rated:?}");
    }
    let negative = PetRatings {
        damage: -5,
        critical: -5,
        critical_damage: -5,
    };
    near(pet_score(pet, negative), base);
    // A certain critical strike is as far as the chance goes.
    let certain = PetRatings {
        critical: 90,
        ..PetRatings::default()
    };
    let beyond = PetRatings {
        critical: 200,
        ..PetRatings::default()
    };
    near(pet_score(pet, beyond), pet_score(pet, certain));
}

#[test]
fn every_essence_type_is_listed_once_in_order() {
    // A row the search cannot find is out of order.
    let rows = include_str!("../src/pet_damage.rs")
        .lines()
        .filter(|line| line.starts_with("    (") && line.contains("Essence"))
        .count();
    let mut found = 0;
    let mut previous = 0;
    for id in 1..=60_000 {
        if let Some(pet) = pet_damage(id) {
            found += 1;
            assert!(id > previous);
            previous = id;
            assert!(pet.average > 0.0 && pet.maximum >= pet.average, "{id}");
            assert!(pet.strikes_per_second > 0.0, "{id}");
        }
    }
    assert_eq!(found, rows);
}
