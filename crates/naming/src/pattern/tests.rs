use super::*;

#[test]
fn compile_matches_regardless_of_case() {
    assert!(compile("episode").is_match("EPISODE 1").unwrap());
}

#[test]
fn compile_of_empty_pattern_matches_any_name() {
    assert!(compile("").is_match("anything").unwrap());
}
