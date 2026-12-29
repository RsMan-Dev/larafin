//! The comma-separated lists that query strings and profiles carry.

/// A comma-separated list: its trimmed, non-empty entries.
pub fn csv(s: &str) -> Vec<String> {
    s.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::csv;

    #[test]
    fn entries_are_trimmed_and_empty_ones_dropped() {
        assert_eq!(csv(" Movie, Series ,,Episode "), ["Movie", "Series", "Episode"]);
    }

    #[test]
    fn an_empty_or_blank_list_has_no_entries() {
        assert!(csv("").is_empty());
        assert!(csv(" , ,").is_empty());
    }

    #[test]
    fn a_single_entry_is_a_list_of_one() {
        assert_eq!(csv("Audio"), ["Audio"]);
    }
}
