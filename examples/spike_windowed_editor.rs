//! M2 follow-up spike: windowed native editor (ADR-0001 option 1).
//!
//! The controller owns the full document, while Slint only ever sees a window of
//! about 500 lines. This validates a `TextInput` + `ScrollView` wrapper with a
//! fixed line height (a CJK-capable font and `line-height-factor`), which avoids
//! the per-line height jitter seen when Chinese/full-width glyphs trigger a
//! fallback font in `TextEdit`.
//!
//! This spike uses explicit previous/next/jump buttons instead of seamless
//! scroll-boundary swapping. Seamless swapping, cross-window selection and
//! undo are M3 work.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

slint::slint! {
    import { Button, CheckBox, ScrollView } from "std-widgets.slint";

    export component WindowedEditorSpike inherits Window {
        title: "ChainNote M2 spike: windowed editor";
        preferred-width: 1200px;
        preferred-height: 800px;
        min-width: 800px;
        min-height: 600px;
        in-out property <string> window-text;
        in-out property <string> status-line;
        in-out property <string> range-label;
        in-out property <bool> wrap-lines: true;
        callback previous-window();
        callback next-window();
        callback jump-middle();
        callback edited(string);
        callback key-seen(string);

        VerticalLayout {
            padding: 12px;
            spacing: 8px;

            HorizontalLayout {
                spacing: 8px;
                alignment: start;
                Button {
                    text: "Previous window";
                    clicked => { root.previous-window(); }
                }
                Button {
                    text: "Next window";
                    clicked => { root.next-window(); }
                }
                Button {
                    text: "Jump to middle";
                    clicked => { root.jump-middle(); }
                }
                CheckBox {
                    text: "Word wrap";
                    checked <=> root.wrap-lines;
                }
                Text {
                    text: root.range-label;
                    height: 24px;
                    overflow: elide;
                    wrap: TextWrap.no-wrap;
                    vertical-alignment: center;
                    font-size: 13px;
                    color: #555555;
                    horizontal-stretch: 1;
                }
            }

            Rectangle {
                background: #ffffff;
                border-radius: 4px;
                border-width: 1px;
                border-color: #d0d7de;
                vertical-stretch: 1;

                VerticalLayout {
                    padding: 8px;
                    spacing: 6px;
                    Text {
                        text: "Controller owns 10,000 lines; the editor only lays out the current window.";
                        font-size: 12px;
                        color: #57606a;
                    }
                    scroll := ScrollView {
                        vertical-stretch: 1;
                        content-width: root.wrap-lines
                            ? scroll.visible-width
                            : max(scroll.visible-width, editor.preferred-width);
                        editor := TextInput {
                            width: root.wrap-lines
                                ? scroll.visible-width
                                : max(scroll.visible-width, editor.preferred-width);
                            text <=> root.window-text;
                            single-line: false;
                            wrap: root.wrap-lines ? TextWrap.word-wrap : TextWrap.no-wrap;
                            font-family: "Noto Sans SC";
                            font-size: 14px;
                            line-height-factor: 1.25;
                            edited => { root.edited(editor.text); }
                            key-pressed(event) => {
                                if (event.text != "") {
                                    root.key-seen(event.text);
                                }
                                reject
                            }
                            cursor-position-changed(cpos) => {
                                if (cpos.y + scroll.content-y < 0px) {
                                    scroll.content-y = min(0px, -cpos.y);
                                } else if (cpos.y + scroll.content-y > scroll.visible-height - 24px) {
                                    scroll.content-y = min(0px, scroll.visible-height - cpos.y - 24px);
                                }
                            }
                        }
                    }
                }
            }

            Text {
                text: root.status-line;
                height: 24px;
                overflow: elide;
                wrap: TextWrap.no-wrap;
                vertical-alignment: center;
                font-size: 12px;
                color: #24292f;
            }
        }

        init => {
            editor.focus();
        }
    }
}

const DEFAULT_TOTAL_LINES: usize = 10_000;
const DEFAULT_WINDOW_LINES: usize = 500;

struct EditorState {
    lines: Vec<String>,
    start: usize,
    window_lines: usize,
    window_size: usize,
    edits: u32,
}

impl EditorState {
    fn new(total_lines: usize, window_size: usize) -> Self {
        let lines = (0..total_lines)
            .map(|index| {
                format!(
                    "{index:05} | 第 {index} 行：**粗体**、*斜体*、`code`、\
                     [link](https://example.com/{index}) 与中文正文。"
                )
            })
            .collect();
        Self {
            lines,
            start: 0,
            window_lines: 0,
            window_size,
            edits: 0,
        }
    }

    fn window_text(&self) -> String {
        let end = (self.start + self.window_lines).min(self.lines.len());
        self.lines[self.start..end].join("\n")
    }

    fn range_label(&self) -> String {
        let end = self.start + self.window_lines;
        format!(
            "window {}-{} / {} lines",
            self.start + 1,
            end,
            self.lines.len()
        )
    }

    fn clamp_start(&mut self) {
        let max_start = self.lines.len().saturating_sub(self.window_size);
        self.start = self.start.min(max_start);
        self.window_lines = self.window_size.min(self.lines.len() - self.start);
    }

    fn apply_edit(&mut self, text: &str) {
        let new_lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        let old_end = (self.start + self.window_lines).min(self.lines.len());
        self.lines.splice(self.start..old_end, new_lines);
        self.window_lines = text.split('\n').count();
        self.edits += 1;
    }
}

fn update_status(ui: &WindowedEditorSpike, state: &EditorState, extra: &str) {
    let text = state.window_text();
    ui.set_range_label(state.range_label().into());
    ui.set_status_line(
        format!(
            "{} chars in window; total {} lines; edits {}; {}",
            text.len(),
            state.lines.len(),
            state.edits,
            extra
        )
        .into(),
    );
}

fn load_window(ui: &WindowedEditorSpike, state: &mut EditorState, start: usize) {
    state.start = start;
    state.clamp_start();
    let text = state.window_text();
    let started = Instant::now();
    ui.set_window_text(text.as_str().into());
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    ui.set_range_label(state.range_label().into());
    println!(
        "[windowed-spike] window start={} lines={} chars={} set_text_ms={elapsed_ms:.2}",
        state.start + 1,
        state.window_lines,
        text.len()
    );
    update_status(ui, state, &format!("window load {elapsed_ms:.1} ms"));
}

fn main() -> Result<(), slint::PlatformError> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let total_lines = arguments
        .windows(2)
        .find(|pair| pair[0] == "--lines")
        .and_then(|pair| pair[1].parse::<usize>().ok())
        .unwrap_or(DEFAULT_TOTAL_LINES);
    let window_size = arguments
        .windows(2)
        .find(|pair| pair[0] == "--window")
        .and_then(|pair| pair[1].parse::<usize>().ok())
        .unwrap_or(DEFAULT_WINDOW_LINES);

    let ui = WindowedEditorSpike::new()?;
    let weak = ui.as_weak();
    let status_updates = !arguments.iter().any(|argument| argument == "--no-status");
    let trace_latency = arguments
        .iter()
        .any(|argument| argument == "--trace-latency");
    let state = Rc::new(RefCell::new(EditorState::new(total_lines, window_size)));
    let last_key = Rc::new(Cell::new(None::<Instant>));
    let last_edit = Rc::new(Cell::new(None::<Instant>));

    {
        let mut editor = state.borrow_mut();
        load_window(&ui, &mut editor, 0);
    }

    if cfg!(debug_assertions) {
        let status = ui.get_status_line();
        ui.set_status_line(
            format!("{status} · DEBUG build: use --release for real latency").into(),
        );
        println!(
            "[windowed-spike] WARNING: debug build; Slint layout dominates. Use `cargo run --release --example spike_windowed_editor`."
        );
    }

    let load_startup_ms = ui.get_status_line();
    println!(
        "[windowed-spike] startup: total_lines={total_lines} window={window_size} status={load_startup_ms}"
    );

    ui.on_key_seen({
        let last_key = last_key.clone();
        move |_text| {
            last_key.set(Some(Instant::now()));
        }
    });

    ui.on_previous_window({
        let weak = weak.clone();
        let state = state.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                let mut editor = state.borrow_mut();
                let start = editor.start.saturating_sub(editor.window_size);
                load_window(&ui, &mut editor, start);
            }
        }
    });

    ui.on_next_window({
        let weak = weak.clone();
        let state = state.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                let mut editor = state.borrow_mut();
                let start = editor.start + editor.window_lines;
                load_window(&ui, &mut editor, start);
            }
        }
    });

    ui.on_jump_middle({
        let weak = weak.clone();
        let state = state.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                let mut editor = state.borrow_mut();
                let start = editor.lines.len() / 2;
                load_window(&ui, &mut editor, start);
            }
        }
    });

    ui.on_edited({
        let weak = weak.clone();
        let state = state.clone();
        let last_edit = last_edit.clone();
        move |new_text| {
            let started = Instant::now();
            if trace_latency && let Some(key_time) = last_key.take() {
                println!(
                    "[windowed-spike] key_to_edited_ms={:.2}",
                    key_time.elapsed().as_secs_f64() * 1000.0
                );
            }
            last_edit.set(Some(started));
            let mut editor = state.borrow_mut();
            editor.apply_edit(&new_text);
            let elapsed_micros = started.elapsed().as_micros();
            if let Some(ui) = weak.upgrade() {
                if status_updates {
                    ui.set_range_label(editor.range_label().into());
                    ui.set_status_line(
                        format!(
                            "edits={} total_lines={} window_chars={} apply={} µs",
                            editor.edits,
                            editor.lines.len(),
                            new_text.len(),
                            elapsed_micros
                        )
                        .into(),
                    );
                }
                if editor.edits <= 10 || editor.edits.is_multiple_of(10) {
                    println!(
                        "[windowed-spike] edit={} total_lines={} window_chars={} apply_us={}",
                        editor.edits,
                        editor.lines.len(),
                        new_text.len(),
                        elapsed_micros
                    );
                }
            }
        }
    });

    if trace_latency {
        let last_edit = last_edit.clone();
        match ui.window().set_rendering_notifier(move |state, _| {
            if matches!(state, slint::RenderingState::AfterRendering)
                && let Some(started) = last_edit.take()
            {
                println!(
                    "[windowed-spike] edited_to_frame_ms={:.2}",
                    started.elapsed().as_secs_f64() * 1000.0
                );
            }
        }) {
            Ok(()) => println!("[windowed-spike] rendering notifier enabled"),
            Err(error) => println!("[windowed-spike] rendering notifier unavailable: {error}"),
        }
    }

    ui.run()
}
