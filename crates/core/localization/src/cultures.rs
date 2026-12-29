use std::sync::LazyLock;

use serde::Serialize;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Culture {
    name: String,
    display_name: String,
    #[serde(rename = "TwoLetterISOLanguageName")]
    two_letter: String,
    #[serde(rename = "ThreeLetterISOLanguageName")]
    three_letter: String,
    #[serde(rename = "ThreeLetterISOLanguageNames")]
    three_letters: Vec<String>,
}

/// `iso6392.txt` lines are `three-T|three-B|two|English name|French name`.
pub(crate) static CULTURES: LazyLock<Vec<Culture>> = LazyLock::new(|| {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<Culture> = include_str!("../../../../resources/jellyfin/localization/iso6392.txt")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|line| {
            let p: Vec<&str> = line.split('|').collect();
            if p.len() != 5 || p[3].trim().is_empty() {
                return None;
            }
            let name = p[3];
            let threes: Vec<String> = if p[1].trim().is_empty() { vec![p[0].into()] } else { vec![p[0].into(), p[1].into()] };
            Some(Culture {
                name: if p[2].contains('-') { p[2].into() } else { name.into() },
                display_name: name.into(),
                two_letter: p[2].into(),
                three_letter: threes[0].clone(),
                three_letters: threes,
            })
        })
        .filter(|c| seen.insert(c.display_name.to_lowercase()))
        .collect();
    // shortcut: .NET sorts with the culture's collation; case-insensitive order is the same for these English names.
    out.sort_by_key(|c| c.display_name.to_lowercase());
    out
});

pub fn cultures() -> &'static Vec<Culture> {
    &CULTURES
}

/// The two-letter ISO 639-1 code of a language given as ISO 639-2 (T or B), its name or its two letters.
pub fn two_letter(code: &str) -> Option<String> {
    let code = code.trim();
    CULTURES.iter().find(|c| !c.two_letter.is_empty() && ([&c.name, &c.display_name, &c.two_letter].into_iter().chain(&c.three_letters)).any(|v| v.eq_ignore_ascii_case(code))).map(|c| c.two_letter.clone())
}

/// The two-letter code of a language named in a rating, by its name, its ISO 639-2 code or its two letters.
pub(crate) fn code_of_language(name: &str) -> Option<String> {
    CULTURES.iter().find(|c| [&c.name, &c.display_name, &c.two_letter, &c.three_letter].iter().any(|v| v.eq_ignore_ascii_case(name))).map(|c| c.two_letter.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cultures_are_sorted_by_display_name() {
        assert!(cultures().windows(2).all(|w| w[0].display_name.to_lowercase() <= w[1].display_name.to_lowercase()));
    }

    #[test]
    fn cultures_have_distinct_display_names() {
        let mut names: Vec<String> = cultures().iter().map(|c| c.display_name.to_lowercase()).collect();
        let total = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), total);
    }

    #[test]
    fn two_letter_of_a_bibliographic_code_is_its_language() {
        assert_eq!(two_letter("fre").as_deref(), Some("fr"));
    }

    #[test]
    fn two_letter_of_a_terminologic_code_is_its_language() {
        assert_eq!(two_letter("fra").as_deref(), Some("fr"));
    }

    #[test]
    fn two_letter_of_an_english_name_is_its_language() {
        assert_eq!(two_letter("English").as_deref(), Some("en"));
    }

    #[test]
    fn two_letter_of_a_name_ignores_case() {
        assert_eq!(two_letter("FRENCH").as_deref(), Some("fr"));
    }

    #[test]
    fn two_letter_of_a_two_letter_code_is_itself() {
        assert_eq!(two_letter("fr").as_deref(), Some("fr"));
    }

    #[test]
    fn two_letter_ignores_surrounding_spaces() {
        assert_eq!(two_letter("  fra  ").as_deref(), Some("fr"));
    }

    #[test]
    fn unknown_language_has_no_two_letter_code() {
        assert_eq!(two_letter("zzz"), None);
    }

    #[test]
    fn empty_text_has_no_two_letter_code() {
        assert_eq!(two_letter(""), None);
        assert_eq!(two_letter("   "), None);
    }

    #[test]
    fn language_without_two_letter_code_has_none() {
        assert_eq!(two_letter("ang"), None);
    }

    #[test]
    fn rating_language_is_found_by_its_three_letter_code() {
        assert_eq!(code_of_language("fra").as_deref(), Some("fr"));
    }

    #[test]
    fn rating_language_unknown_has_no_code() {
        assert_eq!(code_of_language("zzz"), None);
    }
}
