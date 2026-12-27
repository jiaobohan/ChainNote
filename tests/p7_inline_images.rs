//! P7 inline local images: bounded inline slots, source reveal and wiring.
//!
//! Behaviour is covered by unit tests in `src/core/wysiwyg/` and
//! `src/ui_bridge/wysiwyg/`; this suite guards the public layout rules and
//! the Slint/bridge wiring.

mod ui_source;

use chainnote::core::markdown;
use chainnote::core::wysiwyg::{self, RowKind, WysiwygLayout, visible_markers_for_caret};

static WYSIWYG: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| source_tree("src/ui_bridge/wysiwyg"));

#[test]
fn inline_image_occupies_a_bounded_slot_and_reveals_at_the_caret() {
    let source = "before ![alt](pic.png) after\n";
    let layout = WysiwygLayout::build(source, &markdown::parse(source));
    let row = &layout.rows[0];
    let image = row
        .spans
        .iter()
        .find(|span| span.image.is_some())
        .expect("inline image span");
    assert!(image.marker);
    assert_eq!(&row.text[image.range.clone()], "![alt](pic.png)");

    let width = row.inline_image_width();
    let x1 = row.x_at_local_in_line_visible(image.range.start, 0, &[]);
    let x2 = row.x_at_local_in_line_visible(image.range.end, 0, &[]);
    assert!((x2 - x1 - width).abs() < 0.01);
    assert_eq!(
        row.local_at_x_in_line_visible(x1 + width * 0.5, 0, &[]),
        image.range.start
    );

    let visible = visible_markers_for_caret(row, image.range.start);
    assert!(visible.iter().any(|range| range == &image.range));
    assert!(
        !visible_markers_for_caret(row, image.range.start.saturating_sub(1))
            .iter()
            .any(|range| range == &image.range)
    );
}

#[test]
fn inline_images_are_excluded_from_tables_and_nested_links() {
    let table = "| a | b |\n| - | - |\n| ![x](pic.png) | y |\n";
    let layout = WysiwygLayout::build(table, &markdown::parse(table));
    assert_eq!(layout.rows[2].kind, RowKind::Table);
    assert!(layout.rows[2].spans.iter().all(|span| span.image.is_none()));

    let nested = "[![alt](pic.png)](https://example.com)\n";
    let layout = WysiwygLayout::build(nested, &markdown::parse(nested));
    assert!(layout.rows[0].spans.iter().all(|span| span.image.is_none()));

    let multiline = "before ![alt\nmore](pic.png) after\n";
    let layout = WysiwygLayout::build(multiline, &markdown::parse(multiline));
    assert!(layout.rows[0].spans.iter().all(|span| span.image.is_none()));
}

#[test]
fn inline_image_slot_and_overlay_are_wired() {
    assert!(crate::ui_source::window().contains("inline-images: [RichInlineImage],"));
    assert!(crate::ui_source::window().contains("export struct RichInlineImage"));
    assert!(
        crate::ui_source::window().contains("for inline-image in row.inline-images : Rectangle")
    );
    assert!(
        crate::ui_source::window()
            .contains("width: span.inline-image ? span.slot-width : self.preferred-width;")
    );
    assert!(WYSIWYG.contains("fn inline_images_for_line("));
    assert!(WYSIWYG.contains("inline_image: true,"));
    assert!(WYSIWYG.contains("notify_image_destinations"));
    assert!(WYSIWYG.contains("row.spans.iter().find_map(|span| {"));
}

#[test]
fn inline_image_constant_matches_the_bounded_slot() {
    assert_eq!(wysiwyg::INLINE_IMAGE_WIDTH_EM, 1.5);
    assert_eq!(wysiwyg::INLINE_IMAGE_HEIGHT_EM, 1.25);
}

fn source_tree(relative: &str) -> String {
    fn visit(dir: &std::path::Path, out: &mut String) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("source directory")
            .map(|entry| entry.expect("source entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                visit(&path, out);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                out.push_str(&std::fs::read_to_string(&path).expect("source file"));
                out.push('\n');
            }
        }
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    let mut out = String::new();
    visit(&dir, &mut out);
    out
}
