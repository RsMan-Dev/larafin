use serde::{Deserialize, Serialize};

use crate::cultures::code_of_language;
use crate::ratings::{SCORES, system};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Score {
    pub(crate) score: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) sub_score: Option<i32>,
}

impl Score {
    /// The score and sub-score, a missing sub-score counting as 0 as Jellyfin compares them.
    pub fn parts(self) -> (i32, i32) {
        (self.score, self.sub_score.unwrap_or(0))
    }
}

fn unrated(rating: &str) -> bool {
    ["n/a", "unrated", "not rated", "nr"].iter().any(|u| u.eq_ignore_ascii_case(rating.trim()))
}

/// A leading '-' marks a minimum age, a trailing '+' an age and over.
fn numeric(rating: &str) -> Option<Score> {
    rating.trim_start_matches('-').trim_end_matches('+').parse().ok().map(|score| Score { score, sub_score: None })
}

/// The score of a rating string as Jellyfin 12.4's `GetRatingScore`: `None` when unrated or unknown.
pub fn rating_score(rating: &str, country: &str) -> Option<Score> {
    if rating.is_empty() || unrated(rating) {
        return None;
    }
    if let Some(score) = single_score(rating, country) {
        return Some(score);
    }
    let parts: Vec<&str> = rating.split('/').map(str::trim).filter(|p| !p.is_empty()).collect();
    if parts.len() == 1 {
        return None;
    }
    parts.into_iter().filter(|p| !unrated(p)).find_map(|p| single_score(p, country))
}

fn single_score(rating: &str, country: &str) -> Option<Score> {
    if let Some(score) = numeric(rating) {
        return Some(score);
    }
    // Lowered first: lowering may change byte lengths, so offsets found in it do not fit the original.
    let mut rating = rating.to_lowercase();
    for prefix in ["rated :", "rated:", "rated "] {
        while let Some(at) = rating.find(prefix) {
            rating.replace_range(at..at + prefix.len(), "");
        }
    }
    let rating = rating.trim().to_owned();
    if let Some(dict) = system(country) {
        if let Some(score) = dict.get(&rating) {
            return Some(*score);
        }
        let rest = rating.strip_prefix(&country.to_lowercase()).filter(|r| r.starts_with('-') || r.starts_with(':'));
        if let Some(score) = rest.and_then(|r| dict.get(r[1..].trim())) {
            return Some(*score);
        }
    }
    if let Some(score) = system("us").and_then(|d| d.get(&rating)).or_else(|| SCORES.iter().find_map(|(_, d)| d.get(&rating))) {
        return Some(*score);
    }
    if rating.contains('/') {
        return None;
    }
    by_separator(&rating, ':', country).or_else(|| by_separator(&rating, '-', country)).flatten()
}

/// `Some(score)` when the part before `separator` names a country or language; `None` when it is absent.
fn by_separator(rating: &str, separator: char, country: &str) -> Option<Option<Score>> {
    let (left, right) = rating.split_once(separator)?;
    let (left, right) = (left.trim(), right.trim());
    if right.is_empty() {
        return None;
    }
    let code = if system(left).is_some() { Some(left.to_string()) } else { code_of_language(left) };
    match code.as_deref().and_then(system) {
        Some(dict) => Some(dict.get(right).copied().or_else(|| numeric(right))),
        None => Some(rating_score(right, code.as_deref().unwrap_or(country))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratings_score_as_jellyfin() {
        let s = |r: &str| rating_score(r, "us").map(|s| s.score);
        assert_eq!(s("PG-13"), Some(13));
        assert_eq!(s("Rated R"), Some(17));
        assert_eq!(s("-12"), Some(12));
        assert_eq!(s("18+"), Some(18));
        assert_eq!(s("NR"), None);
        assert_eq!(s("de-fsk-18"), Some(18));
        assert_eq!(s("FR:-16"), Some(16));
        assert_eq!(s("nonsense"), None);
        // As Jellyfin scored every rating of the reference library.
        for (rating, expected) in [("10", Some((10, 0))), ("12", Some((12, 0))), ("16", Some((16, 0))), ("6+", Some((6, 0))), ("FR-10", Some((10, 0))), ("FR-12", Some((12, 0))), ("FR-16", Some((16, 0))), ("FR-18", Some((18, 0))), ("FR-NR", None), ("FR-TP", Some((0, 0))), ("FR-U", Some((0, 0))), ("G", Some((0, 0))), ("NR", None), ("PG", Some((10, 0))), ("PG-13", Some((13, 0))), ("R", Some((17, 0))), ("TV-14", Some((14, 0))), ("TV-G", Some((0, 0))), ("TV-MA", Some((17, 1))), ("TV-PG", Some((10, 0))), ("TV-Y", Some((0, 0))), ("TV-Y7", Some((7, 0)))] {
            assert_eq!(rating_score(rating, "us").map(Score::parts), expected, "{rating}");
        }
    }

    #[test]
    fn unrated_markers_have_no_score() {
        for rating in ["NR", "n/a", "Unrated", "Not Rated"] {
            assert_eq!(rating_score(rating, "us").map(Score::parts), None, "{rating}");
        }
    }

    #[test]
    fn empty_rating_has_no_score() {
        assert_eq!(rating_score("", "us").map(Score::parts), None);
    }

    #[test]
    fn blank_rating_has_no_score() {
        assert_eq!(rating_score("   ", "us").map(Score::parts), None);
    }

    #[test]
    fn text_that_no_system_knows_has_no_score() {
        assert_eq!(rating_score("Zzz", "us").map(Score::parts), None);
        assert_eq!(rating_score("non classé", "us").map(Score::parts), None);
    }

    #[test]
    fn bare_number_is_its_own_score() {
        assert_eq!(rating_score("16", "us").map(Score::parts), Some((16, 0)));
    }

    #[test]
    fn first_known_part_of_a_slash_pair_is_the_score() {
        assert_eq!(rating_score("PG / 16", "us").map(Score::parts), Some((10, 0)));
    }

    #[test]
    fn unrated_part_of_a_slash_pair_is_skipped() {
        assert_eq!(rating_score("NR / 16", "us").map(Score::parts), Some((16, 0)));
    }

    #[test]
    fn slash_pair_of_unknown_parts_has_no_score() {
        assert_eq!(rating_score("Zzz / Yyy", "us").map(Score::parts), None);
    }

    #[test]
    fn country_before_a_colon_is_stripped() {
        assert_eq!(rating_score("US:PG-13", "us").map(Score::parts), Some((13, 0)));
    }

    #[test]
    fn country_prefix_is_stripped_whatever_its_case() {
        assert_eq!(rating_score("FR-12", "us").map(Score::parts), Some((12, 0)));
        assert_eq!(rating_score("fr-12", "us").map(Score::parts), Some((12, 0)));
    }

    #[test]
    fn rating_matches_ignoring_case() {
        assert_eq!(rating_score("tv-ma", "us").map(Score::parts), Some((17, 1)));
    }

    #[test]
    fn missing_sub_score_counts_as_zero() {
        assert_eq!(Score { score: 5, sub_score: None }.parts(), (5, 0));
    }
}
