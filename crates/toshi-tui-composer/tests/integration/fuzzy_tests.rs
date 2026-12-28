use toshi_tui_composer::fuzzy::fuzzy_match;

#[test]
fn empty_query_matches_with_zero_score_and_no_indices() {
    let m = fuzzy_match("", "anything").expect("empty query always matches");
    assert_eq!(m.score, 0);
    assert!(m.indices.is_empty());
}

#[test]
fn non_subsequence_returns_none() {
    assert_eq!(fuzzy_match("xyz", "abc"), None);
    assert_eq!(fuzzy_match("ba", "ab"), None);
}

#[test]
fn prefers_consecutive_and_word_boundary_matches() {
    let boundary = fuzzy_match("hw", "hello_world").expect("boundary match");
    let scattered = fuzzy_match("hw", "axhxxxxwxxxx").expect("scattered match");
    assert!(
        boundary.score > scattered.score,
        "expected boundary score {} > scattered score {}",
        boundary.score,
        scattered.score
    );
    assert_eq!(boundary.indices, vec![0, 6]);
}

#[test]
fn rewards_prefix_and_case_insensitive_matches() {
    let prefix = fuzzy_match("Mod", "model.rs").expect("prefix match");
    let middle = fuzzy_match("Mod", "src/x_model.rs").expect("middle match");
    assert!(prefix.score > middle.score);
    assert_eq!(prefix.indices, vec![0, 1, 2]);
}

#[test]
fn handles_long_candidate_without_panicking() {
    let long = "a".repeat(600) + "needle";
    let m = fuzzy_match("ndl", &long).expect("fallback greedy match");
    assert_eq!(m.indices.len(), 3);
}
