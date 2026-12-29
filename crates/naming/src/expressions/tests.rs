use super::*;

#[test]
fn new_expression_numbers_episodes_absolutely() {
    assert!(EpisodeExpression::new("x").absolute_numbers);
}

#[test]
fn new_expression_is_neither_named_nor_optimistic() {
    let expression = EpisodeExpression::new("x");
    assert!(!expression.named && !expression.optimistic);
}
