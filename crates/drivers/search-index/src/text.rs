//! Text as the index holds it: the words of a search, the analyzer of the text fields, and the key of a name.

use laravel::str::Str;
use tantivy::tokenizer::{AsciiFoldingFilter, LowerCaser, SimpleTokenizer, TextAnalyzer};

pub(crate) const ANALYZER: &str = "embedded";

pub(crate) fn analyzer() -> TextAnalyzer {
    TextAnalyzer::builder(SimpleTokenizer::default()).filter(LowerCaser).filter(AsciiFoldingFilter).build()
}

/// The words of `text` as the text fields index them, so a term matches a field the way the field was written. A
/// repeated word is kept once, at its last place so that the last word stays the prefix: twice, it would count as
/// two of the words `text_query` requires ("2 fast 2 furious" found every "Episode 2").
pub(crate) fn words(text: &str) -> Vec<String> {
    let mut analyzer = analyzer();
    let mut stream = analyzer.token_stream(text);
    let mut words: Vec<String> = Vec::new();
    while stream.advance() {
        let word = stream.token().text.clone();
        words.retain(|w| *w != word);
        words.push(word);
    }
    words
}

/// Jellyfin's `GetCleanValue`, which `CleanName` holds: no Latin diacritics, lowercase, anything but letters and digits a
/// space, spaces collapsed.
pub fn search_key(text: &str) -> String {
    // One pass, allocating only for non-ASCII characters: searches clean every genre and studio name.
    fn push(key: &mut String, c: char) {
        for l in c.to_lowercase() {
            if l.is_alphanumeric() {
                key.push(l);
            } else if !key.is_empty() && !key.ends_with(' ') {
                key.push(' ');
            }
        }
    }
    let mut key = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() {
            push(&mut key, c);
        } else {
            remove_diacritics(c.encode_utf8(&mut [0; 4])).chars().for_each(|d| push(&mut key, d));
        }
    }
    if key.ends_with(' ') {
        key.pop();
    }
    key
}

/// Latin diacritics removed, case kept: Jellyfin's `RemoveDiacritics()`.
pub fn remove_diacritics(text: &str) -> String {
    let latin = |c: &char| ('\u{c0}'..='\u{24f}').contains(c) || ('\u{1e00}'..='\u{1eff}').contains(c);
    text.chars().map(|c| if latin(&c) { c.to_string().ascii() } else { c.to_string() }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_word_counts_once_and_the_last_word_stays_last() {
        assert_eq!(words("2 Fast 2 Furious"), ["fast", "2", "furious"]);
        assert_eq!(words("fast 2 fast"), ["2", "fast"]);
    }

    #[test]
    fn words_are_lowercase_and_without_accents() {
        assert_eq!(words("Élan VITAL"), ["elan", "vital"]);
    }

    #[test]
    fn blank_text_has_no_words() {
        assert!(words("  ").is_empty());
    }

    #[test]
    fn search_key_joins_words_with_single_spaces() {
        assert_eq!(search_key("Spider-Man:  Homecoming!"), "spider man homecoming");
    }

    #[test]
    fn search_key_of_punctuation_alone_is_empty() {
        assert_eq!(search_key("...!?"), "");
    }

    #[test]
    fn search_key_drops_latin_diacritics() {
        assert_eq!(search_key("Amélie"), "amelie");
    }

    #[test]
    fn remove_diacritics_keeps_case() {
        assert_eq!(remove_diacritics("Élan"), "Elan");
    }

    #[test]
    fn remove_diacritics_keeps_other_scripts() {
        assert_eq!(remove_diacritics("Жизнь"), "Жизнь");
    }

    #[test]
    fn remove_diacritics_of_empty_text_is_empty() {
        assert_eq!(remove_diacritics(""), "");
    }
}
