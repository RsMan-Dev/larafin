//! The sort name an item gets: Jellyfin's `CreateSortName` and `NormalizeSortNameFilter`, with the rules the dashboard
//! saves. Pure: the rules come in as a value, so the models read no setting of their own.

use serde::Deserialize;

/// The dashboard's three sort lists, as Jellyfin names them. The default is Jellyfin's.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SortRules {
    pub sort_remove_words: Vec<String>,
    pub sort_remove_characters: Vec<String>,
    pub sort_replace_characters: Vec<String>,
}

impl Default for SortRules {
    fn default() -> Self {
        let list = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect();
        Self { sort_remove_words: list(&["the", "a", "an"]), sort_remove_characters: list(&[",", "&", "-", "{", "}", "'"]), sort_replace_characters: list(&[".", "+", "%"]) }
    }
}

impl SortRules {
    /// Jellyfin's `CreateSortName`: lowercase, the dashboard's `SortRemoveWords` dropped, then [`SortRules::filter`].
    pub fn key(&self, name: &str) -> String {
        let mut key = name.trim().to_lowercase();
        for word in &self.sort_remove_words {
            if let Some(rest) = key.strip_prefix(&format!("{word} ")) {
                key = rest.to_owned();
            }
            key = key.replace(&format!(" {word} "), " ");
            if let Some(rest) = key.strip_suffix(&format!(" {word}")) {
                key = rest.to_owned();
            }
        }
        self.filter(&key)
    }

    /// The sort name of an item of `kind`: a season by its number, an episode by season and number, as Jellyfin's overrides.
    pub fn key_of(&self, kind: &str, name: &str, season: Option<i32>, number: Option<i32>) -> String {
        match (kind, season, number) {
            ("Season", _, Some(n)) => format!("{n:04}"),
            ("Audio", ..) => format!("{}{}{name}", season.map(|s| format!("{s:04} - ")).unwrap_or_default(), number.map(|n| format!("{n:04} - ")).unwrap_or_default()),
            ("Episode", ..) => format!("{}{}{name}", season.map(|s| format!("{s:03} - ")).unwrap_or_default(), number.map(|n| format!("{n:04} - ")).unwrap_or_default()),
            _ => self.key(name),
        }
    }

    /// Jellyfin's `NormalizeSortNameFilter`, lowercased: the dashboard's `SortRemoveCharacters` removed and
    /// `SortReplaceCharacters` as spaces (by default `,&-{}'` and `.+%`), digit runs padded to ten, no diacritics.
    // shortcut: non-Latin scripts are not transliterated as Jellyfin's `Transliterated()`, add it if such names sort wrong.
    pub fn filter(&self, text: &str) -> String {
        let mut cleaned = text.to_lowercase();
        for gone in self.sort_remove_characters.iter().filter(|c| !c.is_empty()) {
            cleaned = cleaned.replace(gone.as_str(), "");
        }
        for spaced in self.sort_replace_characters.iter().filter(|c| !c.is_empty()) {
            cleaned = cleaned.replace(spaced.as_str(), " ");
        }
        let mut out = String::with_capacity(cleaned.len() + 9);
        let mut rest = cleaned.as_str();
        while !rest.is_empty() {
            let digits = rest.starts_with(|c: char| c.is_ascii_digit());
            let end = rest.find(|c: char| c.is_ascii_digit() != digits).unwrap_or(rest.len());
            if digits && end < 10 {
                out.extend(std::iter::repeat_n('0', 10 - end));
            }
            out.push_str(&rest[..end]);
            rest = &rest[end..];
        }
        larafin_search_index::remove_diacritics(&out)
    }
}

#[cfg(test)]
mod tests {
    use super::SortRules;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_leading_article_is_dropped() {
        assert_eq!(SortRules::default().key("The Matrix"), "matrix");
    }

    #[test]
    fn an_article_in_the_middle_is_dropped_with_its_spaces() {
        assert_eq!(SortRules::default().key("Cats a Dogs"), "cats dogs");
    }

    #[test]
    fn a_trailing_article_is_dropped() {
        assert_eq!(SortRules::default().key("Heat, the"), "heat");
    }

    #[test]
    fn an_article_inside_a_word_is_kept() {
        assert_eq!(SortRules::default().key("Theory"), "theory");
    }

    #[test]
    fn the_default_characters_are_removed_and_the_replaced_ones_become_spaces() {
        assert_eq!(SortRules::default().key("Mr. & Mrs. Smith"), "mr   mrs  smith");
        assert_eq!(SortRules::default().key("Pirates of the Caribbean: At World's End"), "pirates of caribbean: at worlds end");
    }

    #[test]
    fn digit_runs_are_padded_to_ten() {
        assert_eq!(SortRules::default().key("Alien 3"), "alien 0000000003");
        assert_eq!(SortRules::default().filter("Alien 3"), "alien 0000000003");
    }

    #[test]
    fn a_run_of_ten_digits_is_not_padded() {
        assert_eq!(SortRules::default().filter("1234567890"), "1234567890");
    }

    #[test]
    fn diacritics_are_removed() {
        assert_eq!(SortRules::default().key("Amélie"), "amelie");
    }

    #[test]
    fn empty_lists_change_nothing_but_the_case_and_the_padding() {
        let none = SortRules { sort_remove_words: Vec::new(), sort_remove_characters: Vec::new(), sort_replace_characters: Vec::new() };
        assert_eq!(none.key("The Mr. Matrix"), "the mr. matrix");
        assert_eq!(none.filter("A-B"), "a-b");
    }

    #[test]
    fn empty_entries_in_the_character_lists_are_ignored() {
        let rules = SortRules { sort_remove_words: Vec::new(), sort_remove_characters: words(&[""]), sort_replace_characters: words(&[""]) };
        assert_eq!(rules.filter("A-B"), "a-b");
    }

    #[test]
    fn saved_rules_replace_the_defaults() {
        let saved: SortRules = serde_json::from_value(serde_json::json!({"SortRemoveWords": ["le"], "SortRemoveCharacters": ["-"]})).unwrap();
        assert_eq!(saved.key("Le Thé-Vert"), "thevert");
        assert_eq!(saved.sort_replace_characters, SortRules::default().sort_replace_characters);
    }

    #[test]
    fn a_season_is_sorted_by_its_number() {
        assert_eq!(SortRules::default().key_of("Season", "Saison 2", None, Some(2)), "0002");
    }

    #[test]
    fn an_episode_is_sorted_by_season_and_number_then_title() {
        assert_eq!(SortRules::default().key_of("Episode", "Pilot", Some(1), Some(3)), "001 - 0003 - Pilot");
    }

    #[test]
    fn a_track_is_sorted_by_disc_and_number_then_title() {
        assert_eq!(SortRules::default().key_of("Audio", "Piste Un", None, Some(1)), "0001 - Piste Un");
    }

    #[test]
    fn an_episode_without_numbers_keeps_its_title_as_it_is() {
        assert_eq!(SortRules::default().key_of("Episode", "Pilot", None, None), "Pilot");
    }
}
