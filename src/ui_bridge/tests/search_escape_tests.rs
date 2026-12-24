use super::is_search_escape;

#[test]
fn escape_closes_only_an_open_find_bar() {
    assert!(is_search_escape("\u{001b}", true));
    assert!(!is_search_escape("\u{001b}", false));
    assert!(!is_search_escape("f", true));
}
