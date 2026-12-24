use super::{search_needle_from_display, to_single_line_search_display};

#[test]
fn multiline_selection_is_shown_on_one_line() {
    assert_eq!(to_single_line_search_display("a\nb"), "a↵b");
    assert_eq!(to_single_line_search_display("a\r\nb\rc"), "a↵b↵c");
    assert_eq!(to_single_line_search_display("single line"), "single line");
}

#[test]
fn display_markers_decode_back_to_literal_newlines() {
    assert_eq!(search_needle_from_display("a↵b"), "a\nb");
    assert_eq!(
        search_needle_from_display(&to_single_line_search_display("😀\n你好")),
        "😀\n你好"
    );
}
