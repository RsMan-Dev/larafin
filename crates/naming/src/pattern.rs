//! Compiles the regexes of Jellyfin's naming rules.

use fancy_regex::Regex;

/// Jellyfin's regexes are all case-insensitive.
pub(crate) fn compile(pattern: &str) -> Regex {
    Regex::new(&format!("(?i){pattern}")).expect(pattern)
}

#[cfg(test)]
mod tests;
