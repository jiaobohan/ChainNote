#[test]
fn open_search_never_scrolls_by_itself() {
    let source = include_str!("../search.rs");
    let start = source.find("pub(crate) fn open_search").unwrap();
    let body = &source[start..=start + source[start..].find("\n}\n").unwrap()];
    assert!(
        !body.contains("Timer::single_shot") && !body.contains("scroll_to_caret"),
        "opening find must not move the viewport; search navigation owns scrolling"
    );
}
