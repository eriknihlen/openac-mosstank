//! What a bounded hunt lays over the profile's settings while it lasts: the
//! reach, the creatures it seeks, and what it defends itself against.
//!
//! The fight and the pet summoner hold it beside the settings they are
//! handed, never in them, so a settings profile saved meanwhile cannot
//! carry it, and dropping it is all it takes to have the profile's own
//! values back.
//!
//! The monster rules still decide of every creature whether and how it is
//! attacked: a hunt only narrows whom they are asked about.

use mosstank_dotnet::text::casing;
use mosstank_settings::model::CombatSettings;

/// A hunt's limits on the fight.
#[derive(Debug, Clone, PartialEq)]
pub struct HuntScope {
    /// Parts of creatures' names, in lower case; none for any creature.
    names: Vec<String>,
    /// The attack distance, metres; the profile's when there is none.
    range_meters: Option<f64>,
    /// Whether creatures are sought: false once the hunt only defends.
    seeks: bool,
    /// How near any creature is fought, metres; 0 for none.
    defend_meters: f64,
    /// Whether `EnableCombat` off ends the fight: not when it was off as
    /// the hunt began, which fights on its own word.
    heeds_switch: bool,
}

/// What a hunt has to do with a creature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HuntRole {
    /// It is what the hunt seeks.
    Sought,
    /// It is near enough to defend against.
    Near,
    /// It is left alone.
    LeftAlone,
}

impl HuntScope {
    /// A hunt for creatures whose name contains one of `names` (any case;
    /// empty for whatever the monster rules attack), within `range_meters`,
    /// that fights any other within `defend_meters`.
    #[must_use]
    pub fn new(
        names: &[String],
        range_meters: Option<f64>,
        defend_meters: f64,
        heeds_switch: bool,
    ) -> Self {
        Self {
            names: names
                .iter()
                .map(|name| casing::to_lower_invariant(name.trim()))
                .filter(|name| !name.is_empty())
                .collect(),
            range_meters,
            seeks: true,
            defend_meters,
            heeds_switch,
        }
    }

    /// The same hunt with the seeking over: it only defends.
    #[must_use]
    pub fn only_defending(self) -> Self {
        Self {
            seeks: false,
            ..self
        }
    }

    /// Whether a creature of this name is one the hunt is for.
    #[must_use]
    pub fn names(&self, name: &str) -> bool {
        if self.names.is_empty() {
            return true;
        }
        let name = casing::to_lower_invariant(name);
        self.names.iter().any(|part| name.contains(part.as_str()))
    }
}

/// Whether to fight: `EnableCombat`, or a hunt's word while one runs.
#[must_use]
pub fn fights(hunt: Option<&HuntScope>, settings: &CombatSettings) -> bool {
    hunt.map_or(settings.enabled, |hunt| {
        (settings.enabled || !hunt.heeds_switch) && (hunt.seeks || hunt.defend_meters > 0.0)
    })
}

/// How far off a monster is attacked, metres.
#[must_use]
pub fn attack_range(hunt: Option<&HuntScope>, settings: &CombatSettings) -> f64 {
    hunt.map_or(settings.maximum_range, |hunt| {
        if hunt.seeks {
            hunt.range_meters
                .unwrap_or(settings.maximum_range)
                .max(hunt.defend_meters)
        } else {
            hunt.defend_meters
        }
    })
}

/// How far off a monster is walked to, metres: never past the distance a
/// hunt gives, and nowhere once it only defends.
#[must_use]
pub fn approach_range(hunt: Option<&HuntScope>, settings: &CombatSettings) -> f64 {
    hunt.map_or(settings.approach_distance, |hunt| {
        if !hunt.seeks {
            return 0.0;
        }
        hunt.range_meters
            .map_or(settings.approach_distance, |range| {
                settings.approach_distance.min(range)
            })
    })
}

/// What the hunt has to do with a creature of this name, so far off; every
/// creature is sought when there is no hunt.
#[must_use]
pub fn role(hunt: Option<&HuntScope>, name: &str, distance: f64) -> HuntRole {
    let Some(hunt) = hunt else {
        return HuntRole::Sought;
    };
    if hunt.seeks && hunt.names(name) {
        HuntRole::Sought
    } else if distance <= hunt.defend_meters && hunt.defend_meters > 0.0 {
        HuntRole::Near
    } else {
        HuntRole::LeftAlone
    }
}

/// The farthest off a creature of this name is fought, metres; none for one
/// that is left alone.
#[must_use]
pub fn fought_from(hunt: Option<&HuntScope>, settings: &CombatSettings, name: &str) -> Option<f64> {
    let far = attack_range(hunt, settings);
    let near = hunt.map_or(far, |hunt| hunt.defend_meters.min(far));
    [far, near]
        .into_iter()
        .find(|&distance| role(hunt, name, distance) != HuntRole::LeftAlone)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < f64::EPSILON, "{a} is not {b}");
    }

    #[test]
    fn a_name_is_matched_by_any_part_in_any_case() {
        let hunt = HuntScope::new(
            &["DRUDGE".to_owned(), " olthoi ".to_owned()],
            None,
            0.0,
            true,
        );
        assert!(hunt.names("Drudge Slinker"));
        assert!(hunt.names("Young Olthoi"));
        assert!(!hunt.names("Mosswart Gibberer"));
        assert!(HuntScope::new(&[], None, 0.0, true).names("Mosswart Gibberer"));
    }

    #[test]
    fn the_hunts_distance_takes_the_place_of_the_profiles() {
        let settings = CombatSettings {
            maximum_range: 3.0,
            approach_distance: 60.0,
            ..CombatSettings::default()
        };
        close(attack_range(None, &settings), 3.0);
        close(approach_range(None, &settings), 60.0);
        let hunt = HuntScope::new(&[], Some(30.0), 5.0, true);
        close(attack_range(Some(&hunt), &settings), 30.0);
        close(approach_range(Some(&hunt), &settings), 30.0);
        let near = HuntScope::new(&[], None, 5.0, true);
        close(attack_range(Some(&near), &settings), 5.0);
        let defending = hunt.only_defending();
        close(attack_range(Some(&defending), &settings), 5.0);
        close(approach_range(Some(&defending), &settings), 0.0);
    }

    #[test]
    fn the_combat_switch_counts_unless_it_was_off_as_the_hunt_began() {
        let off = CombatSettings {
            enabled: false,
            ..CombatSettings::default()
        };
        assert!(!fights(None, &off));
        let heeds = HuntScope::new(&[], None, 5.0, true);
        assert!(fights(Some(&heeds), &CombatSettings::default()));
        assert!(!fights(Some(&heeds), &off));
        let own_word = HuntScope::new(&[], None, 0.0, false);
        assert!(fights(Some(&own_word), &off));
        assert!(!fights(Some(&own_word.only_defending()), &off));
    }

    #[test]
    fn what_is_not_sought_is_fought_only_when_near() {
        let hunt = HuntScope::new(&["drudge".to_owned()], Some(30.0), 5.0, true);
        assert_eq!(role(Some(&hunt), "Drudge", 20.0), HuntRole::Sought);
        assert_eq!(role(Some(&hunt), "Mosswart", 5.0), HuntRole::Near);
        assert_eq!(role(Some(&hunt), "Mosswart", 5.1), HuntRole::LeftAlone);
        let hunt = hunt.only_defending();
        assert_eq!(role(Some(&hunt), "Drudge", 20.0), HuntRole::LeftAlone);
        assert_eq!(role(Some(&hunt), "Drudge", 4.0), HuntRole::Near);
        let settings = CombatSettings::default();
        let from = |hunt: &HuntScope, name: &str| fought_from(Some(hunt), &settings, name);
        assert_eq!(from(&hunt, "Mosswart"), Some(5.0));
        assert_eq!(fought_from(None, &settings, "Mosswart"), Some(5.0));
        let seeking = HuntScope::new(&["drudge".to_owned()], Some(30.0), 4.0, true);
        assert_eq!(from(&seeking, "Drudge"), Some(30.0));
        assert_eq!(from(&seeking, "Mosswart"), Some(4.0));
        let peaceful = HuntScope::new(&["drudge".to_owned()], None, 0.0, true);
        assert_eq!(from(&peaceful, "Mosswart"), None);
        assert_eq!(role(Some(&peaceful), "Mosswart", 0.0), HuntRole::LeftAlone);
        assert_eq!(role(None, "Mosswart", 90.0), HuntRole::Sought);
    }
}
