//! Monster rules that cannot do what they say, for the Monster Rules window:
//! a plain name an earlier rule always takes, and one no monster has. Nothing
//! here has a counterpart in VTank.

use std::collections::HashMap;

use mosstank_dotnet::collections::fold_ignore_case;
use mosstank_dotnet::text::casing;

use super::{
    MonsterExpression, MonsterExpressionContext, MonsterFactTable, MonsterRule, PatternCache,
};

/// Why a plain-name rule may never be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleProblem {
    /// The rule at this place always matches its monster first.
    HiddenBy(usize),
    /// The game database does not list its monster.
    NotListed,
}

/// Each rule's problem, in the rules' order.
///
/// An earlier rule is blamed only when it reads nothing but the name and the
/// species, so its answer for the monster never changes; one that reads the
/// species only when the monster's is known. The regexes tried are kept in
/// `patterns`; when it ran out, a rule may be told less than there is to
/// tell.
#[must_use]
pub fn find(
    rules: &[MonsterRule],
    facts: &MonsterFactTable,
    patterns: &PatternCache,
) -> Vec<Option<RuleProblem>> {
    let has_list = !facts.database().monster_names().is_empty();
    // The first rule for each plain name, and the earlier rules of the other
    // kind whose answer never changes.
    let mut named: HashMap<String, usize> = HashMap::new();
    let mut steady: Vec<(usize, &MonsterExpression)> = Vec::new();
    rules
        .iter()
        .enumerate()
        .map(|(at, rule)| {
            let spec = rule.compiled()?;
            let Some(name) = spec.plain_name() else {
                if spec.reads_only_name_and_species() {
                    steady.push((at, spec));
                }
                return None;
            };
            let species = facts.species(&name);
            let same = *named.entry(fold_ignore_case(name.trim())).or_insert(at);
            let earlier = steady
                .iter()
                .take_while(|(earlier, _)| *earlier < same)
                .find(|(_, spec)| always_matches(spec, &name, &species, patterns))
                .map_or(same, |(earlier, _)| *earlier);
            if earlier < at {
                return Some(RuleProblem::HiddenBy(earlier));
            }
            (has_list && !facts.is_listed(&name)).then_some(RuleProblem::NotListed)
        })
        .collect()
}

/// Whether `spec`, which reads nothing but the name and the species,
/// matches the monster.
fn always_matches(
    spec: &MonsterExpression,
    name: &str,
    species: &str,
    patterns: &PatternCache,
) -> bool {
    if spec.reads_species() && casing::is_white_space_only(species) {
        return false;
    }
    let context = MonsterExpressionContext {
        name,
        type_id: 0,
        species,
        maximum_health: -1,
        range: 0.0,
        has_shield: false,
        meta_state: "",
        setting: None,
    };
    spec.is_match_with(&context, patterns) == Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monster::MonsterRuleActions;
    use mosstank_formats::gameinfo::VtankGameInfoDatabase;

    /// The fixture's monsters: Olthoi Slasher is an Olthoi (1), Black Rabbit
    /// a Rabbit (25).
    fn facts() -> MonsterFactTable {
        let text = mosstank_formats::fixtures::read_vtank("gameinfodb-excerpt.ugd");
        MonsterFactTable::new(VtankGameInfoDatabase::parse(&text).unwrap())
    }

    fn of(specs: &[&str], facts: &MonsterFactTable) -> Vec<Option<RuleProblem>> {
        let rules: Vec<MonsterRule> = specs
            .iter()
            .map(|spec| MonsterRule::compile(spec, MonsterRuleActions::default()).0)
            .collect();
        let patterns = PatternCache::default();
        patterns.allow(usize::MAX);
        find(&rules, facts, &patterns)
    }

    #[test]
    fn an_earlier_rule_that_always_matches_hides_a_name() {
        let mut facts = facts();
        facts.learn(1, Some("Olthoi"));
        for earlier in [
            "olthoi slasher",
            "name#slasher$",
            "species==olthoi",
            "species==olthoi && name!=olthoi ripper",
            "true",
        ] {
            assert_eq!(
                of(&["DEFAULT", earlier, "Olthoi Slasher"], &facts),
                [None, None, Some(RuleProblem::HiddenBy(1))],
                "{earlier}"
            );
        }
    }

    #[test]
    fn a_rule_that_may_not_match_is_never_blamed() {
        let mut facts = facts();
        facts.learn(1, Some("Olthoi"));
        for earlier in [
            "DEFAULT",
            "species==olthoi && range>5",
            "name==olthoi slasher || range>5",
            "metastate==hunting",
            "maxhp>1",
            "species==rabbit",
            "name#[",
            "5",
            "species==",
        ] {
            assert_eq!(
                of(&[earlier, "Olthoi Slasher"], &facts)[1],
                None,
                "{earlier}"
            );
        }
        // The first of several is named, whichever kind it is.
        for (specs, first) in [
            (["true", "Olthoi Slasher", "olthoi slasher"], 0),
            (["olthoi slasher", "true", "Olthoi Slasher"], 0),
        ] {
            assert_eq!(
                of(&specs, &facts)[2],
                Some(RuleProblem::HiddenBy(first)),
                "{specs:?}"
            );
        }
        // A rule further down hides nothing.
        assert_eq!(of(&["Olthoi Slasher", "true"], &facts), [None, None]);
    }

    #[test]
    fn a_species_not_met_yet_blames_nothing() {
        let facts = facts();
        for earlier in ["species==olthoi", "species!=rabbit"] {
            assert_eq!(
                of(&[earlier, "Olthoi Slasher"], &facts)[1],
                None,
                "{earlier}"
            );
        }
    }

    #[test]
    fn a_name_no_monster_has_is_marked_only_with_a_list_to_look_in() {
        let specs = ["Olthoi", "olthoi slasher", "species==olthio", "name#xyz"];
        assert_eq!(
            of(&specs, &facts()),
            [Some(RuleProblem::NotListed), None, None, None]
        );
        for database in [
            VtankGameInfoDatabase::empty(),
            VtankGameInfoDatabase::load_default(),
        ] {
            assert_eq!(of(&specs, &MonsterFactTable::new(database)), [None; 4]);
        }
    }
}
