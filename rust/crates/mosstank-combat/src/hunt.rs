//! What a bounded hunt lays over the profile's settings while it lasts: the
//! reach, the creatures, and whether to fight at all.
//!
//! The fight and the pet summoner hold it beside the settings they are
//! handed, never in them, so a settings profile saved meanwhile cannot
//! carry it, and dropping it is all it takes to have the profile's own
//! values back.

use mosstank_dotnet::text::casing;
use mosstank_settings::model::CombatSettings;

/// A hunt's limits on the fight.
#[derive(Debug, Clone, PartialEq)]
pub struct HuntScope {
    /// Parts of creatures' names, in lower case; none for any creature.
    names: Vec<String>,
    /// The attack distance, metres; the profile's when there is none.
    range_meters: Option<f64>,
    /// Whether to fight: false while the last kills are looted.
    fighting: bool,
}

impl HuntScope {
    /// A hunt for creatures whose name contains one of `names` (any case;
    /// empty for whatever the monster rules attack), within `range_meters`.
    #[must_use]
    pub fn new(names: &[String], range_meters: Option<f64>) -> Self {
        Self {
            names: names
                .iter()
                .map(|name| casing::to_lower_invariant(name.trim()))
                .filter(|name| !name.is_empty())
                .collect(),
            range_meters,
            fighting: true,
        }
    }

    /// The same hunt with the fighting over.
    #[must_use]
    pub fn without_fighting(&self) -> Self {
        Self {
            fighting: false,
            ..self.clone()
        }
    }

    /// Whether a creature of this name is hunted.
    #[must_use]
    pub fn wants(&self, name: &str) -> bool {
        if self.names.is_empty() {
            return true;
        }
        let name = casing::to_lower_invariant(name);
        self.names.iter().any(|part| name.contains(part.as_str()))
    }
}

/// Whether to fight: the hunt's word while there is one, else the profile's
/// `EnableCombat`.
#[must_use]
pub fn fights(hunt: Option<&HuntScope>, settings: &CombatSettings) -> bool {
    hunt.map_or(settings.enabled, |hunt| hunt.fighting)
}

/// How far off a monster is attacked, metres.
#[must_use]
pub fn attack_range(hunt: Option<&HuntScope>, settings: &CombatSettings) -> f64 {
    hunt.and_then(|hunt| hunt.range_meters)
        .unwrap_or(settings.maximum_range)
}

/// How far off a monster is walked to, metres: never past the distance a
/// hunt gives.
#[must_use]
pub fn approach_range(hunt: Option<&HuntScope>, settings: &CombatSettings) -> f64 {
    hunt.and_then(|hunt| hunt.range_meters)
        .map_or(settings.approach_distance, |range| {
            settings.approach_distance.min(range)
        })
}

/// Whether a creature of this name may be attacked.
#[must_use]
pub fn wants(hunt: Option<&HuntScope>, name: &str) -> bool {
    hunt.is_none_or(|hunt| hunt.wants(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_matched_by_any_part_in_any_case() {
        let hunt = HuntScope::new(&["DRUDGE".to_owned(), " olthoi ".to_owned()], None);
        assert!(hunt.wants("Drudge Slinker"));
        assert!(hunt.wants("Young Olthoi"));
        assert!(!hunt.wants("Mosswart Gibberer"));
        assert!(HuntScope::new(&[], None).wants("Mosswart Gibberer"));
    }

    #[test]
    fn the_hunts_distance_takes_the_place_of_the_profiles() {
        let settings = CombatSettings {
            enabled: false,
            maximum_range: 5.0,
            approach_distance: 60.0,
            ..CombatSettings::default()
        };
        let hunt = HuntScope::new(&[], Some(30.0));
        assert!(fights(Some(&hunt), &settings));
        assert!(!fights(None, &settings));
        assert!(!fights(Some(&hunt.without_fighting()), &settings));
        assert!((attack_range(Some(&hunt), &settings) - 30.0).abs() < f64::EPSILON);
        assert!((approach_range(Some(&hunt), &settings) - 30.0).abs() < f64::EPSILON);
        assert!((attack_range(None, &settings) - 5.0).abs() < f64::EPSILON);
        assert!((approach_range(None, &settings) - 60.0).abs() < f64::EPSILON);
    }
}
