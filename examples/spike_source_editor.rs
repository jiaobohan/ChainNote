//! M2 spike: source editor candidate A (`TextEdit`) vs. colored token rendering.
//!
//! This example is intentionally isolated from the application binary. It answers:
//!
//! - can `TextEdit` load 10,000 lines and stay usable?
//! - does `edited` fire per edit, and what does the callback cost?
//! - can `key-pressed` observe / consume `Primary+Z` / `Primary+Y`?
//! - can Slint render at least five token colors outside the editable control?
//!
//! `TextEdit` itself has no inline coloring API in Slint 1.18.1, and it does not
//! expose caret/selection offsets (only the write-only `set-selection-offsets`).
//! The right-hand pane demonstrates the `StyledText` block that could power a
//! read-only or overlay-based highlight view; it is not editable.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

slint::slint! {
    import { Button, CheckBox, TextEdit } from "std-widgets.slint";

    export component SourceEditorSpike inherits Window {
        title: "ChainNote M2 spike: source editor";
        preferred-width: 1200px;
        preferred-height: 800px;
        min-width: 800px;
        min-height: 600px;
        in-out property <string> doc-text;
        in-out property <string> status-line;
        in-out property <string> last-key;
        in-out property <int> undo-keys;
        in-out property <int> edit-count;
        in-out property <bool> consume-undo: false;
        in-out property <bool> wrap-lines: true;
        in property <styled-text> token-demo;
        callback load-document();
        callback edited(string);
        callback key-observed(string);

        VerticalLayout {
            padding: 12px;
            spacing: 8px;

            HorizontalLayout {
                spacing: 8px;
                alignment: start;
                Button {
                    text: "Load 10,000 lines";
                    clicked => { root.load-document(); }
                }
                CheckBox {
                    text: "Consume Ctrl/Cmd+Z / Y (skip native undo)";
                    checked <=> root.consume-undo;
                }
                Text {
                    text: "edits: " + root.edit-count + "    shortcut keys seen: " + root.undo-keys;
                    vertical-alignment: center;
                    font-size: 13px;
                    color: #555555;
                }
                Text {
                    text: root.last-key;
                    vertical-alignment: center;
                    font-size: 13px;
                    color: #115cad;
                    horizontal-stretch: 1;
                }
            }

            HorizontalLayout {
                spacing: 12px;
                vertical-stretch: 1;

                Rectangle {
                    background: #ffffff;
                    border-radius: 4px;
                    border-width: 1px;
                    border-color: #d0d7de;
                    horizontal-stretch: 1;
                    vertical-stretch: 1;

                    VerticalLayout {
                        padding: 8px;
                        spacing: 6px;
                        Text {
                            text: "Editable TextEdit (candidate A): native caret, selection, IME, scrolling";
                            font-size: 12px;
                            color: #57606a;
                        }
                        editor := TextEdit {
                            text <=> root.doc-text;
                            wrap: TextWrap.word-wrap;
                            font-family: "Cascadia Mono";
                            font-size: 14px;
                            vertical-stretch: 1;
                            edited(text) => { root.edited(text); }
                            key-pressed(event) => {
                                if (event.modifiers.control) {
                                    root.key-observed(
                                        "Ctrl+"
                                        + event.text
                                        + (root.consume-undo
                                            && (event.text == "z" || event.text == "y")
                                            ? " (consumed)" : " (observed)")
                                    );
                                    if (root.consume-undo && (event.text == "z" || event.text == "y")) {
                                        accept
                                    } else {
                                        reject
                                    }
                                } else {
                                    reject
                                }
                            }
                        }
                    }
                }

                Rectangle {
                    background: #ffffff;
                    border-radius: 4px;
                    border-width: 1px;
                    border-color: #d0d7de;
                    width: 320px;
                    visible: root.width >= 900px;

                    VerticalLayout {
                        padding: 8px;
                        spacing: 6px;
                        Text {
                            text: "Read-only StyledText: 5 token colors (not editable)";
                            font-size: 12px;
                            color: #57606a;
                        }
                        StyledText {
                            text: root.token-demo;
                            horizontal-stretch: 1;
                            vertical-stretch: 1;
                            default-font-family: "Cascadia Mono";
                            default-font-size: 13px;
                        }
                    }
                }
            }

            Text {
                text: root.status-line;
                font-size: 12px;
                color: #24292f;
                wrap: TextWrap.word-wrap;
            }
        }

        init => {
            editor.focus();
        }
    }
}

const DEFAULT_LINE_COUNT: usize = 10_000;

struct EditStats {
    line_count: Cell<usize>,
    wrap: Cell<bool>,
    last_len: Cell<usize>,
    edits: Cell<u32>,
    max_callback_micros: Cell<u128>,
    printed: Cell<u32>,
}

impl EditStats {
    fn new(line_count: usize, wrap: bool, initial_len: usize) -> Self {
        Self {
            line_count: Cell::new(line_count),
            wrap: Cell::new(wrap),
            last_len: Cell::new(initial_len),
            edits: Cell::new(0),
            max_callback_micros: Cell::new(0),
            printed: Cell::new(0),
        }
    }
}

fn build_text(line_count: usize) -> String {
    let mut text = String::with_capacity(line_count * 110);
    for i in 0..line_count {
        // Roughly 1 MB total: one Markdown line plus a short body line per entry.
        text.push_str(&format!(
            "{i:05} | 第 {i} 行：**粗体**、*斜体*、`code`、[link](https://example.com/{i}) 与中文正文。\n"
        ));
    }
    text
}

fn token_demo() -> (slint::StyledText, Option<String>) {
    let markdown = concat!(
        "<font color=\"#0b5cad\"># heading token</font>\n",
        "plain text token: the quick brown fox 跳过了懒狗\n",
        "<font color=\"#7a3e9d\">**emphasis token**</font>\n",
        "<font color=\"#1a7f37\">`code token`</font>\n",
        "<font color=\"#cf222e\">[link token](https://example.com)</font>\n",
        "<font color=\"#6e7781\">> quote token</font>\n",
        "中文、emoji 😀 与 **粗体**、*斜体*、`行内代码` 混排。",
    );
    match slint::StyledText::from_markdown(markdown) {
        Ok(styled) => (styled, None),
        Err(error) => (
            slint::StyledText::from_plain_text(markdown),
            Some(error.to_string()),
        ),
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = SourceEditorSpike::new()?;
    let weak = ui.as_weak();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments
        .iter()
        .any(|argument| argument == "--consume-undo")
    {
        ui.set_consume_undo(true);
    }
    if arguments.iter().any(|argument| argument == "--no-wrap") {
        ui.set_wrap_lines(false);
    }
    let line_count = arguments
        .windows(2)
        .find(|pair| pair[0] == "--lines")
        .and_then(|pair| pair[1].parse::<usize>().ok())
        .unwrap_or(DEFAULT_LINE_COUNT);
    let wrap = !arguments.iter().any(|argument| argument == "--no-wrap");
    let status_updates = !arguments.iter().any(|argument| argument == "--no-status");

    let large_text = build_text(line_count);
    let line_count = large_text.lines().count();
    let char_count = large_text.chars().count();

    let load_start = Instant::now();
    ui.set_doc_text(large_text.as_str().into());
    let load_ms = load_start.elapsed().as_secs_f64() * 1000.0;
    let stats = Rc::new(EditStats::new(line_count, wrap, large_text.len()));

    ui.set_status_line(
        format!(
            "loaded {line_count} lines / {char_count} chars ({} bytes), wrap={wrap}; \
             set_text {load_ms:.1} ms; type to measure edited-callback cost",
            large_text.len()
        )
        .into(),
    );

    if cfg!(debug_assertions) {
        println!(
            "[source-spike] WARNING: debug build; performance is not representative. Use `cargo run --release --example spike_source_editor`."
        );
        let status = ui.get_status_line();
        ui.set_status_line(format!("{status} · DEBUG build: use --release").into());
    }

    let (demo, demo_error) = token_demo();
    ui.set_token_demo(demo);
    if let Some(error) = demo_error {
        println!("[source-spike] StyledText token demo fell back to plain text: {error}");
    }
    println!(
        "[source-spike] startup: lines={line_count} chars={char_count} bytes={} wrap={wrap} set_text_ms={load_ms:.2}",
        large_text.len()
    );

    ui.on_load_document({
        let weak = weak.clone();
        let stats = stats.clone();
        move || {
            let lines = stats.line_count.get();
            let wrap = stats.wrap.get();
            let text = build_text(lines);
            let chars = text.chars().count();
            let bytes = text.len();
            let start = Instant::now();
            if let Some(ui) = weak.upgrade() {
                ui.set_doc_text(text.as_str().into());
                let load_ms = start.elapsed().as_secs_f64() * 1000.0;
                stats.last_len.set(bytes);
                stats.edits.set(0);
                stats.printed.set(0);
                stats.max_callback_micros.set(0);
                ui.set_edit_count(0);
                ui.set_status_line(
                    format!(
                        "reloaded {lines} lines / {chars} chars ({bytes} bytes), wrap={wrap}; set_text {load_ms:.1} ms"
                    )
                    .into(),
                );
                println!(
                    "[source-spike] reload: lines={lines} chars={chars} bytes={bytes} wrap={wrap} set_text_ms={load_ms:.2}"
                );
            }
        }
    });

    ui.on_edited({
        let weak = weak.clone();
        let stats = stats.clone();
        move |new_text| {
            let started = Instant::now();
            let new_len = new_text.len();
            let previous_len = stats.last_len.replace(new_len);
            let edits = stats.edits.get() + 1;
            stats.edits.set(edits);
            if let Some(ui) = weak.upgrade() {
                let elapsed_micros = started.elapsed().as_micros();
                if elapsed_micros > stats.max_callback_micros.get() {
                    stats.max_callback_micros.set(elapsed_micros);
                }
                let delta = new_len as isize - previous_len as isize;
                if status_updates {
                    ui.set_edit_count(edits as i32);
                    ui.set_status_line(
                        format!(
                            "edits={edits} bytes={new_len} last_delta={delta:+} max_callback={} µs",
                            stats.max_callback_micros.get()
                        )
                        .into(),
                    );
                }
                let printed = stats.printed.get();
                if printed < 25 && (edits <= 8 || edits.is_multiple_of(10)) {
                    stats.printed.set(printed + 1);
                    println!(
                        "[source-spike] edit={edits} bytes={new_len} delta={delta:+} callback_us={elapsed_micros}"
                    );
                }
            }
        }
    });

    ui.on_key_observed({
        let weak = weak.clone();
        move |description| {
            if let Some(ui) = weak.upgrade() {
                let seen = ui.get_undo_keys() + 1;
                ui.set_undo_keys(seen);
                ui.set_last_key(description.clone());
                println!("[source-spike] key-pressed observed: {description}");
            }
        }
    });

    ui.run()
}
