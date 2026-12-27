//! P2 in-document heading anchor tests.

mod ui_source;

use std::fs;
use std::path::PathBuf;

use chainnote::app::editor_controller::EditorController;
use chainnote::app::link_service::{
    LinkError, decode_fragment, prepare_anchor_destination, prepare_local_link_destination,
    resolve_local_link,
};
use chainnote::app::tab_manager::TabManager;
use chainnote::core::analysis::{
    anchor_offset, heading_anchors, heading_matches, resolve_anchor, slugify_heading,
};
use chainnote::core::markdown::{
    InlineDestination, LinkKind, classify_link, inline_destination_at, link_destination_at, parse,
    split_fragment,
};
use chainnote::core::wysiwyg::WysiwygLayout;

fn write_file(directory: &tempfile::TempDir, name: &str, text: &str) -> PathBuf {
    let path = directory.path().join(name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(&path, text).unwrap();
    path
}

#[test]
fn github_style_slugs_cover_cjk_emphasis_duplicates_and_empty_headings() {
    assert_eq!(slugify_heading("Hello, World!"), "hello-world");
    assert_eq!(slugify_heading(" 标题 A "), "标题-a");
    assert_eq!(slugify_heading("a_b-c"), "a_b-c");
    assert_eq!(slugify_heading("!!!"), "");

    let source = "\
# Hello, World!
## **粗体** and `code`
## Hello, World!
## !!!
";
    let doc = parse(source);
    let anchors = heading_anchors(&doc);
    let ids: Vec<&str> = anchors.iter().map(|anchor| anchor.id.as_str()).collect();
    assert_eq!(ids, vec!["hello-world", "粗体-and-code", "hello-world-1"]);
    assert!(
        anchors
            .iter()
            .all(|anchor| anchor.source_start < source.len())
    );

    let setext = parse("Hello, World!\n============\n");
    assert_eq!(heading_anchors(&setext)[0].id, "hello-world");
}

#[test]
fn anchors_include_quoted_headings_but_skip_front_matter() {
    let source = "---\n# metadata heading\n---\n\n# Real\n\n> ## Quoted\n\n- ### Nested\n";
    let doc = parse(source);
    let anchors = heading_anchors(&doc);
    let ids: Vec<&str> = anchors.iter().map(|anchor| anchor.id.as_str()).collect();
    assert_eq!(ids, vec!["real", "quoted", "nested"]);
    assert!(
        anchors
            .iter()
            .all(|anchor| anchor.source_start >= doc.body_start())
    );
    assert_eq!(
        anchor_offset(source, "quoted"),
        Some(anchors[1].source_start)
    );
    assert_eq!(
        chainnote::core::analysis::outline(&doc)
            .into_iter()
            .map(|item| item.text)
            .collect::<Vec<_>>(),
        vec!["Real", "Quoted", "Nested"]
    );
}

#[test]
fn fragment_lookup_decodes_percent_escapes_and_normalizes_case() {
    let source = "# Hello, World!\n\n## 标题 A\n";
    let anchors = heading_anchors(&parse(source));
    let hello = anchors[0].source_start;
    let cjk = anchors[1].source_start;

    assert_eq!(resolve_anchor(&anchors, ""), Some(0));
    assert_eq!(resolve_anchor(&anchors, "Hello World"), Some(hello));
    assert_eq!(resolve_anchor(&anchors, "hello-world"), Some(hello));
    assert_eq!(resolve_anchor(&anchors, "标题 A"), Some(cjk));
    assert_eq!(resolve_anchor(&anchors, "missing"), None);
    assert_eq!(resolve_anchor(&anchors, "!!!"), None);

    assert_eq!(decode_fragment("Hello%20World").unwrap(), "Hello World");
    assert_eq!(decode_fragment("标题%20A").unwrap(), "标题 A");

    assert!(heading_matches(&anchors[0], ""));
    assert!(heading_matches(&anchors[0], "hello"));
    assert!(heading_matches(&anchors[0], "Hello"));
    assert!(heading_matches(&anchors[0], "hello-world"));
    assert!(heading_matches(&anchors[1], "标题"));
    assert!(!heading_matches(&anchors[0], "missing"));
}

#[test]
fn anchor_and_cross_file_fragments_are_classified_without_losing_the_destination() {
    let anchor = classify_link("#Hello%20World").expect("anchor");
    assert_eq!(anchor.kind, LinkKind::Anchor);
    assert_eq!(anchor.destination.as_ref(), "#Hello%20World");
    assert_eq!(anchor.fragment.as_deref(), Some("Hello%20World"));

    let top = classify_link("#").expect("top anchor");
    assert_eq!(top.kind, LinkKind::Anchor);
    assert_eq!(top.fragment.as_deref(), Some(""));

    let local = classify_link("../notes/a.md#标题").expect("local fragment");
    assert_eq!(local.kind, LinkKind::Local);
    assert_eq!(local.destination.as_ref(), "../notes/a.md#标题");
    assert_eq!(local.fragment.as_deref(), Some("标题"));

    let colon_fragment = classify_link("a.md#http://example.com").expect("local colon fragment");
    assert_eq!(colon_fragment.kind, LinkKind::Local);
    assert_eq!(
        colon_fragment.fragment.as_deref(),
        Some("http://example.com")
    );
    assert_eq!(split_fragment("a.md#b#c"), ("a.md", Some("b#c")));
}

#[test]
fn cross_file_fragment_resolution_returns_path_and_decoded_fragment() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = write_file(&directory, "notes/doc.md", "# Doc\n");
    let target = write_file(&directory, "notes/target.md", "# Hello, World!\n");

    let resolved =
        resolve_local_link(Some(&document), "target.md#Hello%20World").expect("resolve fragment");
    assert_eq!(
        resolved.path,
        chainnote::app::platform::paths::storage_path(&target)
    );
    assert_eq!(resolved.fragment.as_deref(), Some("Hello World"));

    let top = resolve_local_link(Some(&document), "target.md#").expect("top fragment");
    assert_eq!(top.fragment.as_deref(), Some(""));

    let unresolved = resolve_local_link(Some(&document), "target.md#!!!").expect("valid path");
    assert_eq!(unresolved.fragment.as_deref(), Some("!!!"));
}

#[test]
fn link_dialog_accepts_existing_folder_document_targets() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = write_file(&directory, "doc.md", "see text\n");
    let folder = directory.path().join("notes");
    fs::create_dir(&folder).expect("folder");
    write_file(&directory, "notes/.notes.md", "# Notes\n");

    let mut controller = EditorController::new();
    controller.open_path(&document).expect("open");
    assert!(controller.on_full_text_edited_with_cursor("see text".to_owned(), 8, 4));
    assert!(controller.apply_link("text", "notes"));
    assert_eq!(controller.document().text(), "see [text](notes)");

    let text_file = write_file(&directory, "note.txt", "plain text\n");
    assert!(text_file.is_file());
    assert!(controller.apply_link("notes.txt", "note.txt"));
    assert!(
        controller
            .document()
            .text()
            .contains("[notes.txt](note.txt)")
    );
}

#[test]
fn link_dialog_accepts_anchor_only_and_normalizes_local_fragments() {
    assert_eq!(
        prepare_anchor_destination("Hello, World!").expect("anchor"),
        "#hello-world"
    );
    assert_eq!(prepare_anchor_destination("").expect("top"), "#");
    assert!(matches!(
        prepare_anchor_destination("!!!"),
        Err(LinkError::InvalidFragment(_))
    ));
    assert_eq!(
        prepare_local_link_destination("notes/a b.md#Hello World").expect("local anchor"),
        "notes/a%20b.md#hello-world"
    );

    let mut controller = EditorController::new();
    assert!(controller.on_full_text_edited_with_cursor("see text".to_owned(), 8, 4));
    assert!(controller.apply_link("text", "#Hello, World!"));
    assert_eq!(controller.document().text(), "see [text](#hello-world)");

    let mut local_controller = EditorController::new();
    assert!(local_controller.on_full_text_edited_with_cursor("see text".to_owned(), 8, 4));
    assert!(local_controller.apply_link("text", "notes/a.md#Hello World"));
    assert_eq!(
        local_controller.document().text(),
        "see [text](notes/a.md#hello-world)"
    );
}

#[test]
fn wysiwyg_exposes_anchor_links_and_cross_file_fragments() {
    let source = "# A\n\n[go](#A) [cross](b.md#Hello%20World)\n";
    let layout = WysiwygLayout::build(source, &parse(source));
    let anchor = layout
        .link_at(source.find("go").expect("anchor text"))
        .expect("anchor target");
    assert_eq!(anchor.kind, LinkKind::Anchor);
    assert_eq!(anchor.fragment.as_deref(), Some("A"));

    let cross = layout
        .link_at(source.find("cross").expect("cross text"))
        .expect("cross-file target");
    assert_eq!(cross.kind, LinkKind::Local);
    assert_eq!(cross.fragment.as_deref(), Some("Hello%20World"));
}

#[test]
fn inline_link_destination_recognizes_incomplete_anchor_syntax() {
    let source = "before [title]( #he";
    let cursor = source.len();
    assert_eq!(
        link_destination_at(source, cursor),
        Some(source.find('#').unwrap()..cursor)
    );
    assert_eq!(link_destination_at("[x](#ok)", 0), None);
    let image = "![x](#he";
    let cursor = image.len();
    assert_eq!(
        link_destination_at(image, cursor),
        Some(image.find('#').unwrap()..cursor)
    );
    assert_eq!(
        inline_destination_at(image, cursor),
        Some(InlineDestination {
            range: image.find('#').unwrap()..cursor,
            image: true,
        })
    );
    let local_image = "before ![alt](assets/pic.png";
    let cursor = local_image.len();
    assert_eq!(
        inline_destination_at(local_image, cursor),
        Some(InlineDestination {
            range: local_image.find("assets").unwrap()..cursor,
            image: true,
        })
    );
}

#[test]
fn editor_inline_link_suggestions_are_wired() {
    static BRIDGE: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| source_tree("src/ui_bridge/wysiwyg"));
    static MOD: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));

    assert!(
        crate::ui_source::window()
            .contains("in-out property <[LinkHeadingEntry]> inline-link-entries;")
    );
    assert!(crate::ui_source::window().contains("callback inline-link-suggestion-clicked(int);"));
    assert!(crate::ui_source::window().contains("component LinkHeadingList inherits ListView"));
    assert!(crate::ui_source::window().contains("self.content-y = -top"));
    assert!(crate::ui_source::window().contains("LinkHeadingList {"));
    assert!(crate::ui_source::window().contains("root.caret-viewport-y"));
    assert!(BRIDGE.contains("markdown::inline_destination_at"));
    assert!(BRIDGE.contains("!image && fragment.is_some()"));
    assert!(BRIDGE.contains("refresh_inline_link_completion"));
    assert!(BRIDGE.contains("apply_inline_link_completion"));
    assert!(BRIDGE.contains("move_inline_link_cursor"));
    assert!(BRIDGE.contains("resolve_suggestion_target"));
    assert!(BRIDGE.contains("headings_for_target"));
    assert!(BRIDGE.contains("file_service::read"));
    assert!(BRIDGE.contains("link_file_candidates"));
    assert!(BRIDGE.contains("filter_file_candidates"));
    assert!(BRIDGE.contains("folder_tree::collect_link_entries"));
    assert!(BRIDGE.contains("local_path::relative_path_text"));
    assert!(MOD.contains("link_file_candidates"));
    assert!(MOD.contains("on_inline_link_suggestion_clicked"));
    assert!(MOD.contains("set_inline_link_entries"));
}

#[test]
fn pending_anchor_is_one_shot_and_follows_the_target_tab() {
    let directory = tempfile::tempdir().expect("tempdir");
    let first = write_file(&directory, "first.md", "# First\n");
    let second = write_file(&directory, "second.md", "# Second\n");

    let mut manager = TabManager::new();
    manager.open_in_new_tab(&first).expect("first");
    let target = manager.open_in_new_tab(&second).expect("second");
    manager.set_pending_anchor(target, "second".to_owned());
    assert_eq!(
        manager.take_active_pending_anchor().as_deref(),
        Some("second")
    );
    assert_eq!(manager.take_active_pending_anchor(), None);
}

#[test]
fn ui_bridge_routes_anchor_jumps_after_the_tab_loads() {
    static BRIDGE: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| source_tree("src/ui_bridge/wysiwyg"));
    static MOD: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));

    assert!(BRIDGE.contains("LinkKind::Anchor =>"));
    assert!(BRIDGE.contains("link_service::decode_fragment"));
    assert!(BRIDGE.contains("super::open_node_path_at"));
    assert!(BRIDGE.contains("resolved.fragment.as_deref()"));
    assert!(BRIDGE.contains("force_source"));
    assert!(MOD.contains("set_view_mode(ViewMode::Source)"));

    assert!(MOD.contains("take_active_pending_anchor"));
    assert!(MOD.contains("set_pending_anchor"));
    assert!(MOD.contains("jump_to_anchor"));
    assert!(MOD.contains("analysis::anchor_offset"));
    assert!(MOD.contains("The document has no heading anchor: {anchor}"));
    assert!(MOD.contains("fn open_node_path_at"));
}

#[test]
fn link_dialog_heading_suggestions_are_wired() {
    static BRIDGE: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| source_tree("src/ui_bridge/wysiwyg"));
    static MOD: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| source_tree("src/ui_bridge"));

    assert!(crate::ui_source::window().contains("export struct LinkHeadingEntry"));
    assert!(crate::ui_source::window().contains("directory: bool"));
    assert!(crate::ui_source::window().contains("linkable: bool"));
    assert!(crate::ui_source::window().contains("callback link-url-edited(string);"));
    assert!(crate::ui_source::window().contains("callback link-heading-chosen(int);"));
    assert!(crate::ui_source::window().contains("callback link-heading-move(int);"));
    assert!(crate::ui_source::window().contains("entry.linkable"));
    assert!(crate::ui_source::window().contains("if (entry.linkable)"));
    assert!(
        crate::ui_source::window().contains("in-out property <[LinkHeadingEntry]> link-headings;")
    );
    assert!(crate::ui_source::window().contains("link-heading-visible"));
    assert!(crate::ui_source::window().contains("edited(text) => { root.link-url-edited(text); }"));
    assert!(crate::ui_source::window().contains("for entry[index] in self.entries"));
    assert!(crate::ui_source::window().contains("event.text == Key.DownArrow"));
    assert!(crate::ui_source::window().contains("event.text == Key.UpArrow"));
    assert!(crate::ui_source::window().contains("event.text == Key.Return"));
    assert!(crate::ui_source::window().contains("root.link-heading-chosen(index);"));

    assert!(BRIDGE.contains("refresh_link_heading_suggestions"));
    assert!(BRIDGE.contains("analysis::heading_matches"));
    assert!(BRIDGE.contains("link_heading_model.set_vec"));
    assert!(MOD.contains("on_link_url_edited"));
    assert!(MOD.contains("on_link_heading_chosen"));
    assert!(MOD.contains("on_link_heading_move"));
    assert!(MOD.contains("set_link_headings"));
    assert!(BRIDGE.contains("choose_link_heading"));
    assert!(BRIDGE.contains("move_link_heading"));
    assert!(BRIDGE.contains("first_linkable"));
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
