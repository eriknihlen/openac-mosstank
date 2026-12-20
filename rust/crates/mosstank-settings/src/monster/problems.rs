//! Monster rules that cannot do what they say, for the Monster Rules window:
//! a plain name an earlier rule always takes, one no monster has, a second
//! rule for everything else and one that cannot be read. Nothing here has a
//! counterpart in VTank.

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
    /// It is for every monster no other rule matches, and an earlier one is
    /// already.
    SecondDefault,
    /// Its spec does not parse.
    Unreadable,
}

/// The problems of one list of rules, worked out some at a time: a long list
/// takes more than a call may. Another list needs another search.
///
/// An earlier rule is blamed only when it reads nothing but the name and the
/// species, so its answer for the monster never changes; one that reads the
/// species only when the monster's is known.
#[derive(Debug, Clone, Default)]
pub struct ProblemSearch {
    /// The answers so far, in the rules' order.
    found: Vec<Option<RuleProblem>>,
    /// The first rule for each plain name.
    named: HashMap<String, usize>,
    /// The other rules whose answer never changes.
    steady: Vec<usize>,
    /// How many of those the rule now looked at was held against.
    tried: usize,
    has_default: bool,
}

impl ProblemSearch {
    /// The problem of the rule at `at`; none also while it is not known yet.
    #[must_use]
    pub fn problem(&self, at: usize) -> Option<RuleProblem> {
        self.found.get(at).copied().flatten()
    }

    /// Whether every one of `count` rules has its answer.
    #[must_use]
    pub fn is_done(&self, count: usize) -> bool {
        self.found.len() >= count
    }

    /// Goes on from where it stopped, for `work` looks at a rule or at an
    /// earlier rule's answer, or until `patterns` may compile no more.
    /// `rules` and `facts` are the same at every call.
    pub fn go_on(
        &mut self,
        rules: &[MonsterRule],
        facts: &MonsterFactTable,
        patterns: &PatternCache,
        mut work: usize,
    ) {
        while work > 0
            && let Some(rule) = rules.get(self.found.len())
        {
            let Some(answer) = self.answer(rule, rules, facts, patterns, &mut work) else {
                return;
            };
            self.found.push(answer);
            self.tried = 0;
            work = work.saturating_sub(1);
        }
    }

    /// The next rule's answer, or none when the work ran out first.
    fn answer(
        &mut self,
        rule: &MonsterRule,
        rules: &[MonsterRule],
        facts: &MonsterFactTable,
        patterns: &PatternCache,
        work: &mut usize,
    ) -> Option<Option<RuleProblem>> {
        let at = self.found.len();
        if rule.is_default() {
            let is_second = std::mem::replace(&mut self.has_default, true);
            return Some(is_second.then_some(RuleProblem::SecondDefault));
        }
        let Some(spec) = rule.compiled() else {
            return Some(Some(RuleProblem::Unreadable));
        };
        let Some(name) = spec.plain_name() else {
            if spec.reads_only_name_and_species() {
                self.steady.push(at);
            }
            return Some(None);
        };
        let species = facts.species(&name);
        let same = *self
            .named
            .entry(fold_ignore_case(name.trim()))
            .or_insert(at);
        while let Some(&earlier) = self.steady.get(self.tried).filter(|steady| **steady < same) {
            *work = work.checked_sub(1)?;
            let matches = (rules[earlier].compiled())
                .is_some_and(|spec| always_matches(spec, &name, &species, patterns));
            if matches {
                return Some(Some(RuleProblem::HiddenBy(earlier)));
            }
            if patterns.ran_out() {
                return None;
            }
            self.tried += 1;
        }
        if same < at {
            return Some(Some(RuleProblem::HiddenBy(same)));
        }
        let has_list = !facts.database().monster_names().is_empty();
        Some((has_list && !facts.is_listed(&name)).then_some(RuleProblem::NotListed))
    }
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
        // However little is done at a time, the answers are the same.
        let in_steps = |work: usize, regexes: usize| {
            let patterns = PatternCache::default();
            let mut search = ProblemSearch::default();
            for _ in 0..1000 {
                patterns.allow(regexes);
                search.go_on(&rules, facts, &patterns, work);
                if search.is_done(rules.len()) {
                    return (0..rules.len()).map(|at| search.problem(at)).collect();
                }
            }
            panic!("never done");
        };
        let answers: Vec<Option<RuleProblem>> = in_steps(usize::MAX, usize::MAX);
        assert_eq!(answers, in_steps(1, 1), "{specs:?}");
        assert_eq!(answers, in_steps(3, usize::MAX), "{specs:?}");
        answers
    }

    /// The work of a call is bounded, what it did is kept, and a rule whose
    /// answer is not known yet has no problem.
    #[test]
    fn a_long_list_is_gone_through_a_step_at_a_time() {
        let facts = facts();
        let specs: Vec<String> = ('a'..='t')
            .map(|letter| format!("name#x{letter}$"))
            .chain((0..20).map(|_| "Olthoi".to_owned()))
            .collect();
        let rules: Vec<MonsterRule> = specs
            .iter()
            .map(|spec| MonsterRule::compile(spec, MonsterRuleActions::default()).0)
            .collect();
        let patterns = PatternCache::default();
        let mut search = ProblemSearch::default();
        let mut step = |regexes: usize, work: usize| {
            patterns.allow(regexes);
            search.go_on(&rules, &facts, &patterns, work);
            (search.found.len(), search.tried)
        };
        // Twenty patterns looked at, then one compiled a call, each once.
        assert_eq!(step(1, 1000), (20, 1));
        assert_eq!(step(1, 1000), (20, 2));
        assert_eq!(step(0, 1000), (20, 2));
        for tried in 3..20 {
            assert_eq!(step(1, 1000), (20, tried));
        }
        // The last pattern: the first Olthoi is known, and the next was held
        // against two of the patterns when the work of the call ran out.
        assert_eq!(step(1, 4), (21, 2));
        assert_eq!(step(0, 21), (22, 2));
        assert_eq!(step(0, 1000), (40, 0));
        assert_eq!(search.problem(20), Some(RuleProblem::NotListed));
        assert_eq!(search.problem(21), Some(RuleProblem::HiddenBy(20)));
    }

    #[test]
    fn only_the_first_rule_for_everything_else_is_used() {
        assert_eq!(
            of(&["", "Olthoi Slasher", "<DEFAULT>", "default"], &facts()),
            [
                None,
                None,
                Some(RuleProblem::SecondDefault),
                Some(RuleProblem::SecondDefault)
            ]
        );
        assert_eq!(
            of(&["species==", "DEFAULT"], &facts()),
            [Some(RuleProblem::Unreadable), None]
        );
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
