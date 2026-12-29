//! The typo-tolerant automaton: the distance of a word to a term of a dictionary, whole or as its prefix.
use std::sync::LazyLock;

use levenshtein_automata::{DFA, Distance, LevenshteinAutomatonBuilder, SINK_STATE};
use tantivy_fst::Automaton;

/// Edit distances 0, 1 and 2: each builder costs more than a DFA, so they are built once.
static BUILDERS: LazyLock<[LevenshteinAutomatonBuilder; 3]> = LazyLock::new(|| [0, 1, 2].map(|distance| LevenshteinAutomatonBuilder::new(distance, true)));

/// A word's automaton over a term dictionary. `prefix` accepts the terms starting with a string within the distance,
/// and its state keeps the best distance seen along the way. Not `FuzzyTermQuery`, which reports no distance, and whose
/// prefix DFA misses terms (tantivy#3200): so the DFA comes from `build_dfa` and the prefix is handled here.
pub(crate) struct Fuzzy {
    dfa: DFA,
    prefix: bool,
}

/// The DFA state, and the best distance met on a prefix (prefix mode only).
type Cursor = (u32, Option<u8>);

impl Fuzzy {
    pub(crate) fn new(word: &str, distance: u8, prefix: bool) -> Fuzzy {
        Fuzzy { dfa: BUILDERS[usize::from(distance)].build_dfa(word), prefix }
    }

    fn exact(&self, state: u32) -> Option<u8> {
        match self.dfa.distance(state) {
            Distance::Exact(distance) => Some(distance),
            Distance::AtLeast(_) => None,
        }
    }

    /// The distance of a term the dictionary yields: the stream does not expose the state, so the term is replayed.
    pub(crate) fn distance(&self, term: &[u8]) -> Option<u8> {
        let state = term.iter().fold(self.start(), |state, &byte| self.accept(&state, byte));
        if self.prefix { state.1 } else { self.exact(state.0) }
    }
}

impl Automaton for Fuzzy {
    type State = Cursor;

    fn start(&self) -> Cursor {
        let initial = self.dfa.initial_state();
        (initial, if self.prefix { self.exact(initial) } else { None })
    }

    fn is_match(&self, state: &Cursor) -> bool {
        if self.prefix { state.1.is_some() } else { self.exact(state.0).is_some() }
    }

    fn can_match(&self, state: &Cursor) -> bool {
        state.1.is_some() || state.0 != SINK_STATE
    }

    fn will_always_match(&self, state: &Cursor) -> bool {
        state.1.is_some()
    }

    fn accept(&self, state: &Cursor, byte: u8) -> Cursor {
        let next = self.dfa.transition(state.0, byte);
        let best = if self.prefix { [state.1, self.exact(next)].into_iter().flatten().min() } else { None };
        (next, best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Restricted Damerau distance (optimal string alignment), the oracle of the automaton's costs.
    fn osa(a: &str, b: &str) -> usize {
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
        for (i, row) in d.iter_mut().enumerate() {
            row[0] = i;
        }
        d[0].iter_mut().enumerate().for_each(|(j, cell)| *cell = j);
        for i in 1..=a.len() {
            for j in 1..=b.len() {
                let cost = usize::from(a[i - 1] != b[j - 1]);
                d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
                }
            }
        }
        d[a.len()][b.len()]
    }

    /// The best distance from the word to a prefix of the term, the empty prefix included, up to 2.
    fn best_prefix(word: &str, term: &str) -> Option<u8> {
        let chars: Vec<char> = term.chars().collect();
        let best = (0..=chars.len()).map(|n| osa(word, &chars[..n].iter().collect::<String>())).min()?;
        (best <= 2).then_some(best as u8)
    }

    #[test]
    fn prefix_at_distance_two_finds_what_the_prefix_dfa_misses() {
        assert_eq!(Fuzzy::new("bacd", 2, true).distance(b"bdaa"), Some(2));
    }

    #[test]
    fn whole_term_distances() {
        let matrix = Fuzzy::new("matrix", 1, false);
        assert_eq!(matrix.distance(b"matrix"), Some(0));
        assert_eq!(matrix.distance(b"matrjx"), Some(1));
        assert_eq!(matrix.distance(b"matrimony"), None);
    }

    #[test]
    fn prefix_distance_of_a_partial_word() {
        assert_eq!(Fuzzy::new("matri", 1, true).distance(b"matrimony"), Some(0));
    }

    #[test]
    fn prefix_distance_matches_the_oracle() {
        let pairs = [
            ("bacd", "bdaa"), ("matrix", "matrix"), ("matrix", "matrjx"), ("matrix", "matrimony"), ("matri", "matrimony"),
            ("matrix", "matrxi"), ("fellowship", "fellowsip"), ("the", "thee"), ("hobbit", "hobbt"), ("alpha", "alfa"),
            ("kitten", "sitting"), ("abc", "xbcy"), ("ab", "ba"), ("saturday", "sunday"), ("matri", "mtri"),
            ("bacd", "cabd"), ("lord", "lodr"), ("rings", "ring"), ("dune", "dnue"), ("azerty", "azerts"), ("ring", "rinng"),
        ];
        for (word, term) in pairs {
            assert_eq!(Fuzzy::new(word, 2, true).distance(term.as_bytes()), best_prefix(word, term), "{word} / {term}");
        }
    }
}
