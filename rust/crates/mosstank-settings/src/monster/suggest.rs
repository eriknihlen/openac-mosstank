//! The search behind the Monster Rules window's box: the monsters of the
//! game database, and the species this client has met, that a typed text may
//! stand for, best first. Nothing here has a counterpart in VTank.

use mosstank_dotnet::text::{casing, ordinal};

use super::{MonsterExpression, MonsterFactTable};

/// What a monster rule can be made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Suggestion {
    /// One monster: its place in the database's `monster_names`.
    Monster(usize),
    /// Every monster of a species.
    Species(i32),
}

/// What a typed text stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// Nothing is typed.
    Empty,
    /// There is no list of monsters to search.
    NoDatabase,
    /// These, best first; never empty.
    Matches(Vec<Suggestion>),
    /// No monster: an expression that reads.
    Expression,
    /// No monster: an expression that does not read, and why.
    BadExpression(String),
    /// No monster and no expression.
    NoMatch,
}

/// The database's monsters by the alphabet: made once for a database, so a
/// search over a list that mostly matches need not compare names.
#[derive(Debug, Clone, Default)]
pub struct NameOrder {
    /// Places in `monster_names`, by name in any case.
    places: Vec<usize>,
}

impl NameOrder {
    /// The order of this database's monsters.
    #[must_use]
    pub fn of(facts: &MonsterFactTable) -> Self {
        let names = facts.database().monster_names();
        let mut places: Vec<usize> = (0..names.len()).collect();
        places.sort_by(|a, b| ordinal::compare_ignore_case(&names[*a], &names[*b]));
        Self { places }
    }

    /// For each place of the alphabet, whether its monster is one of
    /// `nearby`.
    fn near(&self, names: &[String], nearby: &[String]) -> Vec<bool> {
        let mut near = vec![false; self.places.len()];
        for name in nearby {
            let found = self
                .places
                .binary_search_by(|place| ordinal::compare_ignore_case(&names[*place], name));
            if let Ok(at) = found {
                near[at] = true;
            }
        }
        near
    }
}

/// The characters that make a text no monster has an expression.
const EXPRESSION_CHARACTERS: [char; 8] = ['=', '<', '>', '&', '|', '#', '(', ')'];

/// What `text` stands for. The monsters in `nearby` (their names, any case)
/// come first among equally good matches. `order` is the database's
/// ([`NameOrder::of`]).
#[must_use]
pub fn search(
    text: &str,
    facts: &MonsterFactTable,
    order: &NameOrder,
    nearby: &[String],
) -> Answer {
    let typed = text.trim();
    if typed.is_empty() {
        return Answer::Empty;
    }
    if facts.database().monster_names().is_empty() {
        return Answer::NoDatabase;
    }
    // A space typed after a word is part of the search ("snow " wants "Snow
    // Tusker", not "Snowman"), unless nothing matches with it.
    let names = facts.database().monster_names();
    let mut matches = monsters(text.trim_start(), names, order, nearby);
    if matches.is_empty() {
        matches = monsters(typed, names, order, nearby);
    }
    if let Some(species) = species(typed, facts) {
        matches.insert(matches.len().min(1), Suggestion::Species(species));
    }
    if !matches.is_empty() {
        return Answer::Matches(matches);
    }
    if !typed.contains(EXPRESSION_CHARACTERS) {
        return Answer::NoMatch;
    }
    match MonsterExpression::compile(typed) {
        Ok(_) => Answer::Expression,
        Err(error) => Answer::BadExpression(error),
    }
}

/// How well a name matches, best first; `None` when it does not.
fn group(name: &str, query: &str) -> Option<u8> {
    if !ordinal::contains_ignore_case(name, query) {
        return None;
    }
    if ordinal::equals_ignore_case(name, query) {
        return Some(0);
    }
    if ordinal::starts_with_ignore_case(name, query) {
        return Some(1);
    }
    let mut inside_word = false;
    for (at, character) in name.char_indices() {
        let in_word = character.is_alphanumeric() || character == '\'';
        if in_word && !inside_word && ordinal::starts_with_ignore_case(&name[at..], query) {
            return Some(2);
        }
        inside_word = in_word;
    }
    Some(3)
}

/// The monsters whose name holds `query`: the exact name, names that start
/// with it, names with a word that does, the rest; in each group the nearby
/// first, then the shorter name, then by the alphabet.
fn monsters(
    query: &str,
    names: &[String],
    order: &NameOrder,
    nearby: &[String],
) -> Vec<Suggestion> {
    let near = order.near(names, nearby);
    let mut found: Vec<(u8, bool, usize, usize)> = order
        .places
        .iter()
        .enumerate()
        .filter_map(|(at, place)| {
            let name = names.get(*place)?;
            Some((group(name, query)?, !near[at], name.chars().count(), at))
        })
        .collect();
    found.sort_unstable();
    found
        .into_iter()
        .map(|(_, _, _, at)| Suggestion::Monster(order.places[at]))
        .collect()
}

/// The species met whose word `query` starts: the shortest, then by the
/// alphabet.
fn species(query: &str, facts: &MonsterFactTable) -> Option<i32> {
    facts
        .species_words()
        .filter(|(_, word)| {
            !casing::is_white_space_only(word) && ordinal::starts_with_ignore_case(word, query)
        })
        .min_by(|(_, a), (_, b)| {
            (a.chars().count().cmp(&b.chars().count()))
                .then_with(|| ordinal::compare_ignore_case(a, b))
        })
        .map(|(species, _)| species)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mosstank_formats::gameinfo::VtankGameInfoDatabase;

    /// Facts over a database with these monsters, all of species 8.
    fn facts(names: &[&str]) -> MonsterFactTable {
        use std::fmt::Write as _;
        let mut text = format!(
            "1\nSpeciesMembers\n3\nMonster\nSpecies\nMaximumHealth\ny\nn\nn\n{}\n",
            names.len()
        );
        for name in names {
            let _ = write!(text, "s\n{name}\ni\n8\ni\n100\n");
        }
        MonsterFactTable::new(VtankGameInfoDatabase::parse(&text).unwrap())
    }

    fn answer(text: &str, facts: &MonsterFactTable) -> Answer {
        search(text, facts, &NameOrder::of(facts), &[])
    }

    /// What a search shows, in words.
    fn shown(text: &str, facts: &MonsterFactTable, nearby: &[&str]) -> Vec<String> {
        let nearby: Vec<String> = nearby.iter().map(|name| (*name).to_owned()).collect();
        match search(text, facts, &NameOrder::of(facts), &nearby) {
            Answer::Matches(matches) => matches
                .iter()
                .map(|suggestion| match suggestion {
                    Suggestion::Monster(at) => facts.database().monster_names()[*at].clone(),
                    Suggestion::Species(species) => {
                        format!("every {}", facts.species_word(*species).unwrap())
                    }
                })
                .collect(),
            other => panic!("{text}: {other:?}"),
        }
    }

    const TUSKERS: [&str; 7] = [
        "Tusker Guard",
        "Armored Tusker",
        "Hightuskered Beast",
        "Snow Tusker",
        "Tusker",
        "Silver Tusker",
        "Tusker Slave",
    ];

    #[test]
    fn the_exact_name_then_starts_then_words_then_the_rest() {
        assert_eq!(
            shown("tusker", &facts(&TUSKERS), &[]),
            [
                "Tusker",
                "Tusker Guard",
                "Tusker Slave",
                "Snow Tusker",
                "Silver Tusker",
                "Armored Tusker",
                "Hightuskered Beast",
            ]
        );
    }

    #[test]
    fn the_monsters_near_come_first_in_their_group() {
        assert_eq!(
            shown(
                "tusker",
                &facts(&TUSKERS),
                &["armored tusker", "Tusker Slave"]
            ),
            [
                "Tusker",
                "Tusker Slave",
                "Tusker Guard",
                "Armored Tusker",
                "Snow Tusker",
                "Silver Tusker",
                "Hightuskered Beast",
            ]
        );
    }

    #[test]
    fn a_word_starts_after_a_space_or_a_hyphen_but_not_after_an_apostrophe() {
        let facts = facts(&["Xemiyah", "T'miyah", "Ancient Mu-miyah", "Miyah Guard"]);
        assert_eq!(
            shown("miyah", &facts, &[]),
            ["Miyah Guard", "Ancient Mu-miyah", "T'miyah", "Xemiyah"]
        );
    }

    #[test]
    fn a_space_after_a_word_ends_it_unless_nothing_matches_then() {
        let facts = facts(&["Snowman", "Snow Tusker"]);
        assert_eq!(shown("snow", &facts, &[]), ["Snowman", "Snow Tusker"]);
        assert_eq!(shown("snow ", &facts, &[]), ["Snow Tusker"]);
        assert_eq!(shown(" snow tusker ", &facts, &[]), ["Snow Tusker"]);
    }

    #[test]
    fn a_species_met_is_the_second_match() {
        let mut facts = facts(&TUSKERS);
        assert_eq!(shown("tus", &facts, &[]).len(), 7, "no word is guessed");
        facts.learn(8, Some("Tusker"));
        facts.learn(25, Some("Rabbit"));
        assert_eq!(
            shown("tus", &facts, &[])[..3],
            ["Tusker", "every Tusker", "Tusker Guard"]
        );
        // Not a word inside the species' word, and alone when no name fits.
        assert!(!shown("usk", &facts, &[]).contains(&"every Tusker".to_owned()));
        assert_eq!(shown("rab", &facts, &[]), ["every Rabbit"]);
    }

    #[test]
    fn a_text_no_monster_has_is_an_expression_when_it_looks_like_one() {
        let facts = facts(&["Ice Golem (NEW)", "Snow Tusker"]);
        assert_eq!(answer("range>5 && name==a", &facts), Answer::Expression);
        assert!(matches!(
            answer("species==", &facts),
            Answer::BadExpression(error) if error.contains("Operand expected")
        ));
        assert_eq!(answer("gromnie", &facts), Answer::NoMatch);
        // A monster's name may hold one of the characters.
        assert_eq!(shown("(new", &facts, &[]), ["Ice Golem (NEW)"]);
    }

    #[test]
    fn nothing_typed_and_no_list_have_their_own_answers() {
        assert_eq!(answer("  ", &facts(&TUSKERS)), Answer::Empty);
        for database in [
            VtankGameInfoDatabase::empty(),
            VtankGameInfoDatabase::load_default(),
        ] {
            let facts = MonsterFactTable::new(database);
            assert_eq!(answer("tusker", &facts), Answer::NoDatabase);
            assert_eq!(answer("range>5", &facts), Answer::NoDatabase);
        }
    }
}
