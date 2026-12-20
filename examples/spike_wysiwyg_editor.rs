//! M5.5 WYSIWYG feasibility spike.
//!
//! This is the M5.5 prototype, not the W1 product editor. It keeps the full
//! Markdown source in [`EditorController`] and renders a line-based rich view
//! with de-emphasized syntax markers. Keyboard text/IME is accepted by a
//! deliberately hidden native `TextInput`; the visible caret, selection,
//! scrolling and editing model are owned by this binary and `core::wysiwyg`.
//!
//! Run with:
//! `cargo run --release --example spike_wysiwyg_editor -- fixtures/markdown/kitchen-sink.md`

use std::cell::RefCell;
use std::ops::{Range, RangeInclusive};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use unicode_segmentation::UnicodeSegmentation;

use slint::{CloseRequestResponse, Model, ModelRc, VecModel};

use chainnote::app::editor_controller::{
    ActionDecision, EditorController, PendingAction, UnsavedChoice, UnsavedResolution,
};
use chainnote::app::platform::opener;
use chainnote::core::markdown::{self};
use chainnote::core::wysiwyg::{CaretMotion, Row as LayoutRow, RowKind, WysiwygLayout};

slint::slint! {
    import { Button, LineEdit, ListView, ScrollView } from "std-widgets.slint";

    export struct RichSpan {
        text: string,
        bold: bool,
        italic: bool,
        strike: bool,
        code: bool,
        link: bool,
        marker: bool,
    }

    export struct RichRow {
        text: string,
        spans: [RichSpan],
        prefix_spans: [RichSpan],
        suffix_spans: [RichSpan],
        kind: string,
        level: int,
        font_size: length,
        height: length,
        indent: length,
        quote: int,
        readonly: bool,
        show_badge: bool,
        code_block: bool,
        sel_x1: length,
        sel_x2: length,
        sel_visible: bool,
        source_start: int,
    }

    export component WysiwygSpike inherits Window {
        title: root.doc_title;
        preferred-width: 1200px;
        preferred-height: 800px;
        min-width: 800px;
        min-height: 600px;

        in-out property <string> doc_title: "ChainNote M5.5 WYSIWYG 原型";
        in-out property <[RichRow]> rows;
        in-out property <bool> source_mode: false;
        in-out property <string> source_text;
        in-out property <string> status_line;
        in-out property <string> error_line;
        in-out property <bool> can_undo;
        in-out property <bool> can_redo;
        in-out property <bool> unsaved_visible;
        in-out property <bool> link_visible;
        in-out property <string> link_url;
        in-out property <bool> find_visible;
        in-out property <string> find_query;
        in-out property <bool> find_case: true;
        in-out property <bool> find_word: false;
        in-out property <string> find_status;
        in-out property <int> caret_row;
        in-out property <length> caret_x;
        in-out property <length> caret_y;
        in-out property <length> caret_height: 18px;
        in-out property <bool> caret_visible: true;
        in-out property <length> content_width: 800px;
        in-out property <length> hidden_offset;
        in-out property <length> hidden_width: 600px;
        in-out property <length> hidden_height: 20px;
        in-out property <length> hidden_font_size: 14px;
        in-out property <bool> hidden_readonly;
        in-out property <bool> suppress_input;
        in-out property <string> hidden_text;
        // Debug-only composition preview for layout verification; the real
        // IME path still uses hidden.preedit-text.
        in-out property <string> preedit_preview;
        out property <int> hidden_cursor: hidden.cursor-position-byte-offset;
        out property <int> hidden_anchor: hidden.anchor-position-byte-offset;

        callback new_document();
        callback open_document();
        callback save_document();
        callback save_as_document();
        callback mode_toggled();
        callback undo_requested();
        callback redo_requested();
        callback row_pointer(int, length, length, bool, bool);
        callback row_drag(int, length, length);
        callback row_release();
        callback row_double_clicked(int, length);
        callback editor_key(string, bool, bool, bool) -> bool;
        callback hidden_edited(string);
        callback source_edited(string, int, int);
        callback find_query_changed(string);
        callback find_options_changed(bool, bool);
        callback find_next_requested(bool);
        callback find_close_requested();
        callback unsaved_save();
        callback unsaved_discard();
        callback unsaved_cancel();
        callback link_open();
        callback link_cancel();

        public function sync_hidden(text: string, caret: int, anchor: int, readonly: bool, offset: length, width: length, height: length, font-size: length) {
            suppress_input = true;
            hidden_readonly = readonly;
            hidden_offset = offset;
            hidden_width = width;
            hidden_height = height;
            hidden_font_size = font-size;
            hidden.text = text;
            hidden.set-selection-offsets(anchor, caret);
            suppress_input = false;
        }

        public function focus_hidden() {
            hidden.focus();
        }

        public function focus_source() {
            source_input.focus();
        }

        public function focus_find() {
            find_input.focus();
        }

        public function ensure_caret_visible(y: length, h: length) {
            if (!source_mode && editor_view.height > 1px) {
                if (y + editor_view.content-y < 0px) {
                    editor_view.content-y = 0px - y;
                } else if (y + h + editor_view.content-y > editor_view.height) {
                    editor_view.content-y = editor_view.height - y - h;
                }
            }
        }

        public function reset_scroll() {
            editor_view.content-y = 0px;
        }

        public function sync_source(text: string, caret: int, anchor: int) {
            suppress_input = true;
            source_text = text;
            source_input.set-selection-offsets(anchor, caret);
            suppress_input = false;
        }

        VerticalLayout {
            padding: 0px;
            spacing: 0px;

            Rectangle {
                height: 42px;
                background: #f6f8fa;
                border-width: 1px;
                border-color: #d0d7de;

                HorizontalLayout {
                    padding-left: 8px;
                    padding-right: 8px;
                    spacing: 6px;

                    Button {
                        text: "新建";
                        width: 52px;
                        height: 26px;
                        clicked => { root.new_document(); }
                    }
                    Button {
                        text: "打开";
                        width: 52px;
                        height: 26px;
                        clicked => { root.open_document(); }
                    }
                    Button {
                        text: "保存";
                        width: 52px;
                        height: 26px;
                        clicked => { root.save_document(); }
                    }
                    Button {
                        text: "另存";
                        width: 52px;
                        height: 26px;
                        clicked => { root.save_as_document(); }
                    }
                    Button {
                        text: "撤销";
                        width: 52px;
                        height: 26px;
                        enabled: root.can_undo;
                        clicked => { root.undo_requested(); }
                    }
                    Button {
                        text: "重做";
                        width: 52px;
                        height: 26px;
                        enabled: root.can_redo;
                        clicked => { root.redo_requested(); }
                    }
                    Button {
                        text: root.source_mode ? "Wysiwyg" : "Source";
                        width: 78px;
                        height: 26px;
                        clicked => { root.mode_toggled(); }
                    }
                    Button {
                        text: "查找";
                        width: 52px;
                        height: 26px;
                        clicked => { root.find_visible = !root.find_visible; if (root.find_visible) { root.focus_find(); } else { root.find_close_requested(); } }
                    }
                    Text {
                        text: "M5.5 原型：语法标记弱化显示，表格/HTML/图片只读";
                        color: #57606a;
                        font-size: 11px;
                        vertical-alignment: center;
                        horizontal-stretch: 1;
                        overflow: elide;
                    }
                }
            }

            Rectangle {
                height: root.find_visible ? 40px : 0px;
                visible: root.find_visible;
                background: #fff8c5;
                border-width: 1px;
                border-color: #d0d7de;

                HorizontalLayout {
                    padding-left: 8px;
                    padding-right: 8px;
                    spacing: 6px;

                    find_input := LineEdit {
                        width: 260px;
                        height: 28px;
                        text <=> root.find_query;
                        edited => { root.find_query_changed(find_input.text); }
                        accepted => { root.find_next_requested(false); }
                    }
                    Button {
                        text: "Aa";
                        width: 48px;
                        height: 26px;
                        checkable: true;
                        checked <=> root.find_case;
                        clicked => { root.find_options_changed(root.find_case, root.find_word); }
                    }
                    Button {
                        text: "整词";
                        width: 58px;
                        height: 26px;
                        checkable: true;
                        checked <=> root.find_word;
                        clicked => { root.find_options_changed(root.find_case, root.find_word); }
                    }
                    Button {
                        text: "下一个";
                        width: 66px;
                        height: 26px;
                        clicked => { root.find_next_requested(false); }
                    }
                    Button {
                        text: "上一个";
                        width: 66px;
                        height: 26px;
                        clicked => { root.find_next_requested(true); }
                    }
                    Text {
                        text: root.find_status;
                        color: #57606a;
                        font-size: 12px;
                        vertical-alignment: center;
                    }
                    Button {
                        text: "关闭";
                        width: 52px;
                        height: 26px;
                        clicked => { root.find_close_requested(); }
                    }
                }
            }

            Rectangle {
                vertical-stretch: 1;
                background: #ffffff;
                clip: true;

                source_scroll := ScrollView {
                    x: 0px;
                    y: 0px;
                    width: parent.width;
                    height: parent.height;
                    visible: root.source_mode;
                    content-width: max(self.visible-width, source_input.preferred-width + 32px);
                    content-height: max(self.visible-height, source_input.preferred-height + 16px);

                    source_input := TextInput {
                        x: 8px;
                        y: 8px;
                        width: max(parent.width - 16px, self.preferred-width);
                        single-line: false;
                        wrap: TextWrap.no-wrap;
                        font-family: "NSimSun";
                        font-size: 14px;
                        line-height-factor: 1.3;
                        text <=> root.source_text;
                        edited => {
                            if (!root.suppress_input) {
                                root.source_edited(source_input.text, source_input.cursor-position-byte-offset, source_input.anchor-position-byte-offset);
                            }
                        }
                        key-pressed(event) => {
                            if (root.editor_key(event.text, event.modifiers.control, event.modifiers.shift, event.modifiers.alt)) {
                                accept
                            } else {
                                reject
                            }
                        }
                    }
                }

                wysiwyg_area := Rectangle {
                    x: 0px;
                    y: 0px;
                    width: parent.width;
                    height: parent.height;
                    visible: !root.source_mode;

                    hidden := TextInput {
                        x: editor_view.x + root.caret_x - root.hidden_offset;
                        y: editor_view.y + root.caret_y + editor_view.content-y;
                        width: max(2px, root.hidden_width);
                        height: max(2px, root.hidden_height);
                        opacity: 0;
                        single-line: false;
                        wrap: TextWrap.no-wrap;
                        font-family: "NSimSun";
                        font-size: root.hidden_font_size;
                        line-height-factor: 1.3;
                        read-only: root.hidden_readonly;
                        text <=> root.hidden_text;
                        edited => {
                            if (!root.suppress_input) {
                                root.hidden_edited(hidden.text);
                            }
                        }
                        key-pressed(event) => {
                            if (root.editor_key(event.text, event.modifiers.control, event.modifiers.shift, event.modifiers.alt)) {
                                accept
                            } else {
                                reject
                            }
                        }
                    }

                    editor_view := ListView {
                        x: 0px;
                        y: 0px;
                        width: parent.width;
                        height: parent.height;
                        content-width: max(self.visible-width, root.content_width);

                        for row[index] in root.rows : Rectangle {
                            width: max(editor_view.visible-width, root.content_width);
                            height: row.height;
                            background: row.readonly ? #fffdf5 : (row.code_block ? #f6f8fa : (row.quote > 0 ? #fbfcfd : transparent));

                            if row.sel_visible
                                && hidden.preedit-text == ""
                                && root.preedit_preview == "" : Rectangle {
                                x: row.sel_x1;
                                y: 2px;
                                width: max(0px, row.sel_x2 - row.sel_x1);
                                height: parent.height - 4px;
                                background: #cfe3ff;
                            }

                            if row.quote > 0 : Rectangle {
                                x: 8px;
                                y: 0px;
                                width: 3px;
                                height: parent.height;
                                background: #d0d7de;
                            }

                            if index == root.caret_row : HorizontalLayout {
                                x: row.indent;
                                y: 0px;
                                width: parent.width - row.indent;
                                height: parent.height;
                                spacing: 0px;
                                alignment: start;

                                for span in row.prefix_spans : Text {
                                    text: span.text;
                                    font-family: "NSimSun";
                                    font-size: row.font_size;
                                    font-weight: span.bold ? 700 : 400;
                                    font-italic: span.italic;
                                    color: span.marker ? #9aa4b2 : (span.link ? #0969da : (span.code ? #953800 : (span.strike ? #6e7781 : #24292f)));
                                    wrap: TextWrap.no-wrap;
                                    vertical-alignment: center;
                                    horizontal-stretch: 0;
                                    vertical-stretch: 0;
                                }

                                if hidden.preedit-text != "" || root.preedit_preview != "" : Rectangle {
                                    y: 0px;
                                    width: max(8px, preedit_text.preferred-width + 8px);
                                    height: parent.height;
                                    background: #fff3b0;
                                    border-radius: 2px;
                                    border-width: 1px;
                                    border-color: #d4a72c;
                                    clip: true;

                                    preedit_text := Text {
                                        x: 4px;
                                        text: root.preedit_preview != "" ? root.preedit_preview : hidden.preedit-text;
                                        font-family: "NSimSun";
                                        font-size: row.font_size;
                                        color: #24292f;
                                        vertical-alignment: center;
                                        wrap: TextWrap.no-wrap;
                                        horizontal-stretch: 0;
                                        vertical-stretch: 0;
                                    }
                                }

                                for span in row.suffix_spans : Text {
                                    text: span.text;
                                    font-family: "NSimSun";
                                    font-size: row.font_size;
                                    font-weight: span.bold ? 700 : 400;
                                    font-italic: span.italic;
                                    color: span.marker ? #9aa4b2 : (span.link ? #0969da : (span.code ? #953800 : (span.strike ? #6e7781 : #24292f)));
                                    wrap: TextWrap.no-wrap;
                                    vertical-alignment: center;
                                    horizontal-stretch: 0;
                                    vertical-stretch: 0;
                                }
                            }

                            if index != root.caret_row : HorizontalLayout {
                                x: row.indent;
                                y: 0px;
                                width: parent.width - row.indent;
                                height: parent.height;
                                spacing: 0px;
                                alignment: start;

                                for span in row.spans : Text {
                                    text: span.text;
                                    font-family: "NSimSun";
                                    font-size: row.font_size;
                                    font-weight: span.bold ? 700 : 400;
                                    font-italic: span.italic;
                                    color: span.marker ? #9aa4b2 : (span.link ? #0969da : (span.code ? #953800 : (span.strike ? #6e7781 : #24292f)));
                                    wrap: TextWrap.no-wrap;
                                    vertical-alignment: center;
                                    horizontal-stretch: 0;
                                    vertical-stretch: 0;
                                }
                            }

                            if row.show_badge : Text {
                                x: parent.width - 190px;
                                y: 0px;
                                width: 182px;
                                height: parent.height;
                                text: "只读占位 · 切到 Source 编辑";
                                color: #8c959f;
                                font-size: 10px;
                                horizontal-alignment: right;
                                vertical-alignment: center;
                            }

                            if index == root.caret_row
                                && root.caret_visible
                                && hidden.preedit-text == ""
                                && root.preedit_preview == "" : Rectangle {
                                x: root.caret_x;
                                y: (parent.height - root.caret_height) / 2;
                                width: 1.5px;
                                height: root.caret_height;
                                background: #24292f;
                            }


                            TouchArea {
                                pointer-event(event) => {
                                    if (event.kind == PointerEventKind.down && event.button == PointerEventButton.left) {
                                        root.row_pointer(index, self.mouse-x, self.mouse-y, event.modifiers.shift, event.modifiers.control);
                                    } else if (event.kind == PointerEventKind.move && self.pressed) {
                                        root.row_drag(index, self.mouse-x, self.mouse-y);
                                    } else if (event.kind == PointerEventKind.up) {
                                        root.row_release();
                                    }
                                }
                                double-clicked => {
                                    root.row_double_clicked(index, self.mouse-x);
                                }
                            }
                        }
                    }

                }
            }

            Rectangle {
                height: 27px;
                background: #ebebeb;
                border-width: 1px;
                border-color: #d0d7de;

                HorizontalLayout {
                    padding-left: 8px;
                    padding-right: 8px;
                    spacing: 10px;

                    Text {
                        text: root.status_line;
                        color: #555555;
                        font-size: 11px;
                        vertical-alignment: center;
                        horizontal-stretch: 1;
                        overflow: elide;
                    }
                    Text {
                        text: root.error_line;
                        color: #cf222e;
                        font-size: 11px;
                        vertical-alignment: center;
                        overflow: elide;
                    }
                }
            }
        }

        if root.link_visible : Rectangle {
            x: 0px;
            y: 0px;
            width: parent.width;
            height: parent.height;
            background: #00000055;

            Rectangle {
                x: (parent.width - 460px) / 2;
                y: (parent.height - 180px) / 2;
                width: 460px;
                height: 180px;
                background: #ffffff;
                border-radius: 6px;
                border-width: 1px;
                border-color: #d0d7de;

                VerticalLayout {
                    padding: 18px;
                    spacing: 12px;

                    Text {
                        text: "打开链接";
                        font-size: 16px;
                        font-weight: 700;
                        color: #24292f;
                    }
                    Text {
                        text: root.link_url;
                        font-size: 12px;
                        color: #0969da;
                        wrap: TextWrap.word-wrap;
                    }
                    Text {
                        text: "仅允许 http/https/mailto 链接；确认后交给系统默认应用打开。";
                        font-size: 11px;
                        color: #57606a;
                    }
                    Rectangle {
                        vertical-stretch: 1;
                        background: transparent;
                    }
                    HorizontalLayout {
                        spacing: 8px;
                        alignment: end;
                        Button {
                            text: "打开";
                            width: 72px;
                            height: 28px;
                            clicked => { root.link_open(); }
                        }
                        Button {
                            text: "取消";
                            width: 72px;
                            height: 28px;
                            clicked => { root.link_cancel(); }
                        }
                    }
                }
            }
        }

        if root.unsaved_visible : Rectangle {
            x: 0px;
            y: 0px;
            width: parent.width;
            height: parent.height;
            background: #00000055;

            Rectangle {
                x: (parent.width - 430px) / 2;
                y: (parent.height - 170px) / 2;
                width: 430px;
                height: 170px;
                background: #ffffff;
                border-radius: 6px;
                border-width: 1px;
                border-color: #d0d7de;

                VerticalLayout {
                    padding: 18px;
                    spacing: 12px;

                    Text {
                        text: "文档有未保存的修改";
                        font-size: 16px;
                        font-weight: 700;
                        color: #24292f;
                    }
                    Text {
                        text: "保存修改后继续，或放弃修改。";
                        font-size: 13px;
                        color: #57606a;
                    }
                    Rectangle {
                        vertical-stretch: 1;
                        background: transparent;
                    }
                    HorizontalLayout {
                        spacing: 8px;
                        alignment: end;
                        Button {
                            text: "保存";
                            width: 72px;
                            height: 28px;
                            clicked => { root.unsaved_save(); }
                        }
                        Button {
                            text: "放弃";
                            width: 72px;
                            height: 28px;
                            clicked => { root.unsaved_discard(); }
                        }
                        Button {
                            text: "取消";
                            width: 72px;
                            height: 28px;
                            clicked => { root.unsaved_cancel(); }
                        }
                    }
                }
            }
        }
    }
}

struct State {
    controller: EditorController,
    layout: WysiwygLayout,
    rows: Vec<RichRow>,
    rows_model: Rc<VecModel<RichRow>>,
    selected_rows: Option<RangeInclusive<usize>>,
    caret_split: Option<(usize, usize)>,
    source_mode: bool,
    pending_action: Option<PendingAction>,
}

impl State {
    fn new(rows_model: Rc<VecModel<RichRow>>) -> Self {
        let controller = EditorController::new();
        let source = controller.document().text().to_owned();
        let layout = WysiwygLayout::build(&source, &markdown::parse(&source));
        Self {
            controller,
            layout,
            rows: Vec::new(),
            rows_model,
            selected_rows: None,
            caret_split: None,
            source_mode: false,
            pending_action: None,
        }
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);
    let ui = WysiwygSpike::new()?;
    let rows_model = Rc::new(VecModel::<RichRow>::default());
    ui.set_rows(ModelRc::new(rows_model.clone()));
    let state = Rc::new(RefCell::new(State::new(rows_model)));

    if let Some(path) = initial_path {
        let mut state = state.borrow_mut();
        if let Err(error) = state.controller.open_path(&path) {
            state.controller.set_error(error.to_string());
        }
    }

    install_callbacks(&ui, &state);
    install_close_handler(&ui, &state);
    rebuild(&ui, &mut state.borrow_mut());
    if let Ok(preview) = std::env::var("CHAINNOTE_WYSIWYG_PREEDIT") {
        ui.set_preedit_preview(preview.into());
    }
    ui.invoke_reset_scroll();
    ui.invoke_focus_hidden();

    ui.run()
}

fn install_callbacks(ui: &WysiwygSpike, state: &Rc<RefCell<State>>) {
    ui.on_new_document({
        let weak = ui.as_weak();
        let state = state.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                request_action(&ui, &mut state.borrow_mut(), PendingAction::New);
            }
        }
    });

    ui.on_open_document({
        let weak = ui.as_weak();
        let state = state.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                request_action(&ui, &mut state.borrow_mut(), PendingAction::Open);
            }
        }
    });

    ui.on_save_document({
        let weak = ui.as_weak();
        let state = state.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                save_current(&ui, &mut state.borrow_mut(), None);
            }
        }
    });

    ui.on_save_as_document({
        let weak = ui.as_weak();
        let state = state.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                save_as_current(&ui, &mut state.borrow_mut(), None);
            }
        }
    });

    ui.on_mode_toggled({
        let weak = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            if state.source_mode {
                state.source_mode = false;
                ui.set_source_mode(false);
                rebuild(&ui, &mut state);
                ui.invoke_focus_hidden();
            } else {
                state.source_mode = true;
                ui.set_source_mode(true);
                ui.set_source_text(state.controller.document().text().into());
                ui.invoke_sync_source(
                    state.controller.document().text().into(),
                    state.controller.cursor() as i32,
                    state.controller.anchor() as i32,
                );
                refresh_status(&ui, &state);
                ui.invoke_focus_source();
            }
        }
    });

    ui.on_undo_requested({
        let weak = ui.as_weak();
        let state = state.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                undo(&ui, &mut state.borrow_mut());
            }
        }
    });

    ui.on_redo_requested({
        let weak = ui.as_weak();
        let state = state.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                redo(&ui, &mut state.borrow_mut());
            }
        }
    });

    ui.on_row_pointer({
        let weak = ui.as_weak();
        let state = state.clone();
        move |row, x, y, shift, control| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            let row = row.max(0) as usize;
            let content_y = state
                .layout
                .rows
                .get(row)
                .map_or(0.0, |info| info.top() + y);
            let offset = state.layout.hit_test(x, content_y);
            if control
                && let Some(url) = state
                    .layout
                    .link_at(offset)
                    .map(|target| target.destination.to_string())
            {
                ui.set_link_url(url.into());
                ui.set_link_visible(true);
                return;
            }
            let anchor = if shift {
                state.controller.anchor()
            } else {
                offset
            };
            state.controller.update_cursor(offset, anchor);
            update_selection(&mut state);
            sync_caret(&ui, &mut state);
            refresh_status(&ui, &state);
            ui.invoke_focus_hidden();
        }
    });

    ui.on_row_drag({
        let weak = ui.as_weak();
        let state = state.clone();
        move |row, x, y| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            let row = row.max(0) as usize;
            let content_y = state
                .layout
                .rows
                .get(row)
                .map_or(0.0, |info| info.top() + y);
            let offset = state.layout.hit_test(x, content_y);
            let anchor = state.controller.anchor();
            state.controller.update_cursor(offset, anchor);
            update_selection(&mut state);
            sync_caret(&ui, &mut state);
            refresh_status(&ui, &state);
        }
    });

    ui.on_row_release(|| {});

    ui.on_row_double_clicked({
        let weak = ui.as_weak();
        let state = state.clone();
        move |row, x| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            let offset = state.layout.offset_for_row_x(row.max(0) as usize, x);
            let (start, end) = word_range(state.controller.document().text(), offset);
            state.controller.update_cursor(end, start);
            update_selection(&mut state);
            sync_caret(&ui, &mut state);
            refresh_status(&ui, &state);
            ui.invoke_focus_hidden();
        }
    });

    ui.on_editor_key({
        let weak = ui.as_weak();
        let state = state.clone();
        move |text, control, shift, alt| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            let mut state = state.borrow_mut();
            handle_key(&ui, &mut state, text.as_str(), control, shift, alt)
        }
    });

    ui.on_hidden_edited({
        let weak = ui.as_weak();
        let state = state.clone();
        move |text| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            if state.source_mode || ui.get_suppress_input() {
                return;
            }
            let row = state.layout.row_for_offset(state.controller.cursor());
            let info = state.layout.row(row);
            if info.readonly || info.text == text.as_str() {
                sync_caret(&ui, &mut state);
                return;
            }
            let line_range = info.source_start()..info.source_end();
            let cursor = line_range.start + ui.get_hidden_cursor().max(0) as usize;
            let anchor = line_range.start + ui.get_hidden_anchor().max(0) as usize;
            apply_range(&ui, &mut state, line_range, text.as_str(), cursor, anchor);
        }
    });

    ui.on_source_edited({
        let weak = ui.as_weak();
        let state = state.clone();
        move |text, cursor, anchor| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            if !state.source_mode || ui.get_suppress_input() {
                return;
            }
            let changed = state.controller.on_full_text_edited_with_cursor(
                text.to_string(),
                cursor.max(0) as usize,
                anchor.max(0) as usize,
            );
            if changed {
                refresh_status(&ui, &state);
            }
        }
    });

    ui.on_find_query_changed({
        let weak = ui.as_weak();
        let state = state.clone();
        move |query| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            let status = state.controller.set_search_query(
                query.to_string(),
                ui.get_find_case(),
                ui.get_find_word(),
            );
            ui.set_find_status(status.label().into());
            update_selection(&mut state);
            sync_caret(&ui, &mut state);
            refresh_status(&ui, &state);
        }
    });

    ui.on_find_options_changed({
        let weak = ui.as_weak();
        let state = state.clone();
        move |_case, _word| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            let status = state.controller.set_search_query(
                ui.get_find_query().to_string(),
                ui.get_find_case(),
                ui.get_find_word(),
            );
            ui.set_find_status(status.label().into());
            update_selection(&mut state);
            sync_caret(&ui, &mut state);
            ui.invoke_focus_find();
        }
    });

    ui.on_find_next_requested({
        let weak = ui.as_weak();
        let state = state.clone();
        move |backwards| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            let status = if backwards {
                state.controller.find_previous()
            } else {
                state.controller.find_next()
            };
            ui.set_find_status(status.label().into());
            update_selection(&mut state);
            sync_caret(&ui, &mut state);
            refresh_status(&ui, &state);
            ui.invoke_focus_find();
        }
    });

    ui.on_find_close_requested({
        let weak = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            ui.set_find_visible(false);
            state.controller.clear_search();
            ui.set_find_status("".into());
            refresh_status(&ui, &state);
            if state.source_mode {
                ui.invoke_focus_source();
            } else {
                ui.invoke_focus_hidden();
            }
        }
    });

    ui.on_unsaved_save({
        let weak = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            let pending = state.pending_action;
            if state.controller.path().is_none() {
                save_as_current(&ui, &mut state, pending);
            } else {
                save_current(&ui, &mut state, pending);
            }
        }
    });

    ui.on_unsaved_discard({
        let weak = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            let action = state.pending_action.take();
            match state.controller.resolve_unsaved(UnsavedChoice::Discard) {
                UnsavedResolution::Continue(action) => {
                    ui.set_unsaved_visible(false);
                    perform_action(&ui, &mut state, action);
                }
                UnsavedResolution::NeedsSaveAs => {
                    save_as_current(&ui, &mut state, action);
                }
                UnsavedResolution::ExternalChange
                | UnsavedResolution::SaveFailed
                | UnsavedResolution::Cancelled => {
                    refresh_status(&ui, &state);
                }
            }
        }
    });

    ui.on_unsaved_cancel({
        let weak = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            state.controller.resolve_unsaved(UnsavedChoice::Cancel);
            state.pending_action = None;
            ui.set_unsaved_visible(false);
            refresh_status(&ui, &state);
        }
    });

    ui.on_link_open({
        let weak = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            let mut state = state.borrow_mut();
            let url = ui.get_link_url().to_string();
            ui.set_link_visible(false);
            if !url.is_empty()
                && let Err(error) = opener::open_external(&url)
            {
                state.controller.set_error(error.to_string());
            }
            refresh_status(&ui, &state);
            if state.source_mode {
                ui.invoke_focus_source();
            } else {
                ui.invoke_focus_hidden();
            }
        }
    });

    ui.on_link_cancel({
        let weak = ui.as_weak();
        let state = state.clone();
        move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            ui.set_link_visible(false);
            let state = state.borrow();
            if state.source_mode {
                ui.invoke_focus_source();
            } else {
                ui.invoke_focus_hidden();
            }
        }
    });
}

fn install_close_handler(ui: &WysiwygSpike, state: &Rc<RefCell<State>>) {
    let weak = ui.as_weak();
    let state = state.clone();
    ui.window().on_close_requested(move || {
        let Some(ui) = weak.upgrade() else {
            return CloseRequestResponse::KeepWindowShown;
        };
        let mut state = state.borrow_mut();
        match state.controller.request_action(PendingAction::Close) {
            ActionDecision::Proceed => CloseRequestResponse::HideWindow,
            ActionDecision::NeedsDecision => {
                state.pending_action = Some(PendingAction::Close);
                ui.set_unsaved_visible(true);
                CloseRequestResponse::KeepWindowShown
            }
        }
    });
}

fn request_action(ui: &WysiwygSpike, state: &mut State, action: PendingAction) {
    match state.controller.request_action(action) {
        ActionDecision::Proceed => perform_action(ui, state, action),
        ActionDecision::NeedsDecision => {
            state.pending_action = Some(action);
            ui.set_unsaved_visible(true);
        }
    }
}

fn perform_action(ui: &WysiwygSpike, state: &mut State, action: PendingAction) {
    match action {
        PendingAction::New => {
            state.controller.new_document();
            state.source_mode = false;
            ui.set_source_mode(false);
            ui.set_unsaved_visible(false);
            rebuild(ui, state);
            ui.invoke_reset_scroll();
            ui.invoke_focus_hidden();
        }
        PendingAction::Open => {
            let picked = rfd::FileDialog::new()
                .add_filter("Markdown", &["md", "markdown", "txt"])
                .pick_file();
            let Some(path) = picked else {
                return;
            };
            match state.controller.open_path(&path) {
                Ok(()) => {
                    state.source_mode = false;
                    ui.set_source_mode(false);
                    ui.set_unsaved_visible(false);
                    rebuild(ui, state);
                    ui.invoke_reset_scroll();
                    ui.invoke_focus_hidden();
                }
                Err(_) => refresh_status(ui, state),
            }
        }
        PendingAction::Reload => {
            let _ = state.controller.reload_from_disk();
            ui.set_unsaved_visible(false);
            if state.source_mode {
                ui.invoke_sync_source(
                    state.controller.document().text().into(),
                    state.controller.cursor() as i32,
                    state.controller.anchor() as i32,
                );
                refresh_status(ui, state);
            } else {
                rebuild(ui, state);
                ui.invoke_focus_hidden();
            }
        }
        PendingAction::Close | PendingAction::Quit => {
            let _ = ui.hide();
        }
    }
}

fn save_current(ui: &WysiwygSpike, state: &mut State, pending: Option<PendingAction>) {
    if state.controller.path().is_none() {
        save_as_current(ui, state, pending);
        return;
    }
    match state.controller.save() {
        Ok(()) => finish_save(ui, state, pending),
        Err(_) => {
            refresh_status(ui, state);
        }
    }
}

fn save_as_current(ui: &WysiwygSpike, state: &mut State, pending: Option<PendingAction>) {
    let default_name = state.controller.save_default_name();
    let picked = rfd::FileDialog::new()
        .add_filter("Markdown", &["md", "markdown", "txt"])
        .set_file_name(&default_name)
        .save_file();
    let Some(path) = picked else {
        return;
    };
    match state.controller.save_as(&path) {
        Ok(()) => finish_save(ui, state, pending),
        Err(_) => refresh_status(ui, state),
    }
}

fn finish_save(ui: &WysiwygSpike, state: &mut State, pending: Option<PendingAction>) {
    ui.set_unsaved_visible(false);
    refresh_status(ui, state);
    match state.controller.resolve_unsaved(UnsavedChoice::Save) {
        UnsavedResolution::Continue(action) => {
            state.pending_action = None;
            perform_action(ui, state, action);
        }
        UnsavedResolution::NeedsSaveAs => {
            save_as_current(ui, state, pending);
        }
        UnsavedResolution::ExternalChange
        | UnsavedResolution::SaveFailed
        | UnsavedResolution::Cancelled => {}
    }
}

fn undo(ui: &WysiwygSpike, state: &mut State) {
    if state.controller.undo() {
        after_history_change(ui, state);
    }
}

fn redo(ui: &WysiwygSpike, state: &mut State) {
    if state.controller.redo() {
        after_history_change(ui, state);
    }
}

fn after_history_change(ui: &WysiwygSpike, state: &mut State) {
    if state.source_mode {
        ui.invoke_sync_source(
            state.controller.document().text().into(),
            state.controller.cursor() as i32,
            state.controller.anchor() as i32,
        );
        refresh_status(ui, state);
    } else {
        rebuild(ui, state);
        ui.invoke_focus_hidden();
    }
}

fn handle_key(
    ui: &WysiwygSpike,
    state: &mut State,
    text: &str,
    control: bool,
    shift: bool,
    alt: bool,
) -> bool {
    if control {
        match text.to_lowercase().as_str() {
            "z" if shift => {
                redo(ui, state);
                return true;
            }
            "z" => {
                undo(ui, state);
                return true;
            }
            "y" => {
                redo(ui, state);
                return true;
            }
            "a" => {
                let end = state.controller.document().text().len();
                state.controller.update_cursor(end, 0);
                finish_selection(ui, state);
                return true;
            }
            "c" => {
                copy(ui, state);
                return true;
            }
            "x" => {
                cut(ui, state);
                return true;
            }
            "v" => {
                paste(ui, state);
                return true;
            }
            "f" | "h" => {
                open_find(ui, state);
                return true;
            }
            "s" if shift => {
                save_as_current(ui, state, None);
                return true;
            }
            "s" => {
                save_current(ui, state, None);
                return true;
            }
            "o" => {
                request_action(ui, state, PendingAction::Open);
                return true;
            }
            "n" => {
                request_action(ui, state, PendingAction::New);
                return true;
            }
            _ => {}
        }
    }
    if alt {
        return false;
    }
    if state.source_mode {
        return false;
    }
    match text {
        "\u{8}" => {
            delete_backward(ui, state);
            true
        }
        "\u{7f}" => {
            delete_forward(ui, state);
            true
        }
        "\u{a}" => {
            insert_text(ui, state, "\n");
            true
        }
        "\u{1b}" => {
            let cursor = state.controller.cursor();
            state.controller.update_cursor(cursor, cursor);
            finish_selection(ui, state);
            true
        }
        "\u{9}" => {
            insert_text(ui, state, "    ");
            true
        }
        "\u{F702}" => move_or_select(
            ui,
            state,
            if control {
                CaretMotion::WordLeft
            } else {
                CaretMotion::Left
            },
            shift,
        ),
        "\u{F703}" => move_or_select(
            ui,
            state,
            if control {
                CaretMotion::WordRight
            } else {
                CaretMotion::Right
            },
            shift,
        ),
        "\u{F700}" => move_or_select(ui, state, CaretMotion::Up, shift),
        "\u{F701}" => move_or_select(ui, state, CaretMotion::Down, shift),
        "\u{F729}" => move_or_select(
            ui,
            state,
            if control {
                CaretMotion::DocStart
            } else {
                CaretMotion::LineStart
            },
            shift,
        ),
        "\u{F72B}" => move_or_select(
            ui,
            state,
            if control {
                CaretMotion::DocEnd
            } else {
                CaretMotion::LineEnd
            },
            shift,
        ),
        "\u{F72C}" => page_move(ui, state, true, shift),
        "\u{F72D}" => page_move(ui, state, false, shift),
        _ => {
            if text.is_empty() || control {
                return false;
            }
            if state.controller.selection().is_empty() {
                // Let the hidden native input handle composition and carets.
                false
            } else {
                // Selection replacement is done by the controller. Native IME
                // composition over a cross-line selection is a known M5.5
                // limitation (documented in known limitations).
                insert_text(ui, state, text);
                true
            }
        }
    }
}

fn move_or_select(ui: &WysiwygSpike, state: &mut State, motion: CaretMotion, shift: bool) -> bool {
    let source = state.controller.document().text();
    let cursor = state
        .layout
        .move_caret(source, state.controller.cursor(), motion);
    let anchor = if shift {
        state.controller.anchor()
    } else {
        cursor
    };
    state.controller.update_cursor(cursor, anchor);
    finish_selection(ui, state);
    true
}

fn page_move(ui: &WysiwygSpike, state: &mut State, up: bool, shift: bool) -> bool {
    let source = state.controller.document().text();
    let mut cursor = state.controller.cursor();
    let motion = if up {
        CaretMotion::Up
    } else {
        CaretMotion::Down
    };
    for _ in 0..12 {
        let next = state.layout.move_caret(source, cursor, motion);
        if next == cursor {
            break;
        }
        cursor = next;
    }
    let anchor = if shift {
        state.controller.anchor()
    } else {
        cursor
    };
    state.controller.update_cursor(cursor, anchor);
    finish_selection(ui, state);
    true
}

fn finish_selection(ui: &WysiwygSpike, state: &mut State) {
    update_selection(state);
    sync_caret(ui, state);
    refresh_status(ui, state);
}

fn delete_backward(ui: &WysiwygSpike, state: &mut State) {
    let selection = state.controller.selection();
    let range = if selection.is_empty() {
        let cursor = state.controller.cursor();
        if cursor == 0 {
            return;
        }
        let previous = state.layout.move_caret(
            state.controller.document().text(),
            cursor,
            CaretMotion::Left,
        );
        previous..cursor
    } else {
        selection
    };
    let cursor = range.start;
    apply_range(ui, state, range, "", cursor, cursor);
}

fn delete_forward(ui: &WysiwygSpike, state: &mut State) {
    let selection = state.controller.selection();
    let range = if selection.is_empty() {
        let cursor = state.controller.cursor();
        if cursor >= state.controller.document().text().len() {
            return;
        }
        let next = state.layout.move_caret(
            state.controller.document().text(),
            cursor,
            CaretMotion::Right,
        );
        cursor..next
    } else {
        selection
    };
    let cursor = range.start;
    apply_range(ui, state, range, "", cursor, cursor);
}

fn insert_text(ui: &WysiwygSpike, state: &mut State, text: &str) {
    let selection = state.controller.selection();
    let range = if selection.is_empty() {
        let cursor = state.controller.cursor();
        cursor..cursor
    } else {
        selection
    };
    let cursor = range.start + text.len();
    apply_range(ui, state, range, text, cursor, cursor);
}

fn apply_range(
    ui: &WysiwygSpike,
    state: &mut State,
    range: Range<usize>,
    replacement: &str,
    cursor: usize,
    anchor: usize,
) {
    if !state.layout.is_editable_range(&range) {
        state
            .controller
            .set_error("该块为只读占位；请切换到 Source 模式编辑表格、图片或 HTML。");
        refresh_status(ui, state);
        sync_caret(ui, state);
        return;
    }
    let changed = state
        .controller
        .replace_source_range(range, replacement, cursor, anchor);
    if changed {
        state.controller.dismiss_error();
        rebuild(ui, state);
        ui.invoke_focus_hidden();
    } else {
        sync_caret(ui, state);
        refresh_status(ui, state);
    }
}

fn copy(ui: &WysiwygSpike, state: &mut State) {
    if let Some(text) = state.controller.selected_text() {
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            let _ = clipboard.set_text(text.to_owned());
        }
        sync_caret(ui, state);
        refresh_status(ui, state);
    }
}

fn cut(ui: &WysiwygSpike, state: &mut State) {
    if state.controller.selection().is_empty() {
        return;
    }
    copy(ui, state);
    let range = state.controller.selection();
    let cursor = range.start;
    apply_range(ui, state, range, "", cursor, cursor);
}

fn paste(ui: &WysiwygSpike, state: &mut State) {
    let text = arboard::Clipboard::new()
        .ok()
        .and_then(|mut clipboard| clipboard.get_text().ok())
        .unwrap_or_default();
    if text.is_empty() {
        sync_caret(ui, state);
        return;
    }
    insert_text(ui, state, &text);
}

fn open_find(ui: &WysiwygSpike, state: &mut State) {
    ui.set_find_visible(true);
    let selected = state
        .controller
        .selected_text()
        .unwrap_or_default()
        .to_owned();
    if !selected.is_empty() {
        ui.set_find_query(selected.as_str().into());
        let status =
            state
                .controller
                .set_search_query(selected, ui.get_find_case(), ui.get_find_word());
        ui.set_find_status(status.label().into());
    }
    update_selection(state);
    sync_caret(ui, state);
    ui.invoke_focus_find();
}

fn update_selection(state: &mut State) {
    let selection = state.controller.selection();
    let new_rows = state.layout.selection_row_range(&selection);
    let mut changed = Vec::new();
    if let Some(old) = state.selected_rows.clone() {
        changed.extend(old);
    }
    if let Some(new) = new_rows.clone() {
        changed.extend(new);
    }
    changed.sort_unstable();
    changed.dedup();
    for index in changed {
        if index >= state.rows.len() {
            continue;
        }
        let geometry = state.layout.selection_for_row(index, &selection);
        let row = &mut state.rows[index];
        row.sel_visible = geometry.is_some();
        if let Some((x1, x2)) = geometry {
            row.sel_x1 = x1;
            row.sel_x2 = x2;
        }
        state.rows_model.set_row_data(index, row.clone());
    }
    state.selected_rows = new_rows;
}

fn sync_caret(ui: &WysiwygSpike, state: &mut State) {
    if state.layout.rows.is_empty() {
        return;
    }
    let caret = state.layout.caret(state.controller.cursor());
    ui.set_caret_row(caret.row as i32);
    ui.set_caret_x(caret.x);
    ui.set_caret_y(caret.y);
    ui.set_caret_height(caret.height);
    ui.set_caret_visible(true);
    ui.invoke_ensure_caret_visible(caret.y, caret.height);

    if state.source_mode {
        return;
    }
    let row = state.layout.row(caret.row);
    let local_cursor = state
        .controller
        .cursor()
        .clamp(row.source_start(), row.source_end())
        - row.source_start();
    let local_anchor = state
        .controller
        .anchor()
        .clamp(row.source_start(), row.source_end())
        - row.source_start();
    if state.caret_split != Some((caret.row, local_cursor)) {
        let (prefix, suffix) = {
            let info = state.layout.row(caret.row);
            (
                ui_spans_for_range(&info, 0..local_cursor),
                ui_spans_for_range(&info, local_cursor..info.text.len()),
            )
        };
        if let Some(ui_row) = state.rows.get_mut(caret.row) {
            ui_row.prefix_spans = ModelRc::new(VecModel::from(prefix));
            ui_row.suffix_spans = ModelRc::new(VecModel::from(suffix));
            state.rows_model.set_row_data(caret.row, ui_row.clone());
        }
        state.caret_split = Some((caret.row, local_cursor));
    }
    let offset = row.column_at_local(local_cursor) * row.char_width();
    let width = row.text_width() + 240.0;
    ui.invoke_sync_hidden(
        row.text.as_str().into(),
        local_cursor as i32,
        local_anchor as i32,
        row.readonly,
        offset,
        width,
        row.height,
        row.font_size,
    );
}

fn rebuild(ui: &WysiwygSpike, state: &mut State) {
    let started = Instant::now();
    let source = state.controller.document().text().to_owned();
    let doc = markdown::parse(&source);
    let layout = WysiwygLayout::build(&source, &doc);
    let selection = state.controller.selection();
    let cursor = state.controller.cursor();
    let caret_row = layout.row_for_offset(cursor);
    let caret_row_view = layout.row(caret_row);
    let caret_local = cursor.clamp(caret_row_view.source_start(), caret_row_view.source_end())
        - caret_row_view.source_start();
    let rows = build_rows(&layout, &selection, (caret_row, caret_local));
    state.rows_model.set_vec(rows.clone());
    state.rows = rows;
    state.selected_rows = layout.selection_row_range(&selection);
    state.caret_split = Some((caret_row, caret_local));
    state.layout = layout;
    ui.set_content_width(state.layout.content_width);
    sync_caret(ui, state);
    refresh_status(ui, state);
    if std::env::var_os("CHAINNOTE_WYSIWYG_TRACE").is_some() {
        use std::io::Write as _;
        if let Ok(mut log) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("target/wysiwyg-ui-perf.log")
        {
            let _ = writeln!(
                log,
                "rebuild_ms={:.3} bytes={} rows={}",
                started.elapsed().as_secs_f64() * 1000.0,
                source.len(),
                state.layout.row_count()
            );
        }
    }
}

fn build_rows(
    layout: &WysiwygLayout,
    selection: &Range<usize>,
    caret: (usize, usize),
) -> Vec<RichRow> {
    layout
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let spans = ui_spans_for_range(&row, 0..row.text.len());
            let (prefix_spans, suffix_spans) = if index == caret.0 {
                (
                    ui_spans_for_range(&row, 0..caret.1),
                    ui_spans_for_range(&row, caret.1..row.text.len()),
                )
            } else {
                (Vec::new(), Vec::new())
            };
            let geometry = layout.selection_for_row(index, selection);
            RichRow {
                text: row.text.as_str().into(),
                spans: ModelRc::new(VecModel::from(spans)),
                prefix_spans: ModelRc::new(VecModel::from(prefix_spans)),
                suffix_spans: ModelRc::new(VecModel::from(suffix_spans)),
                kind: row.kind.label().into(),
                level: row.level as i32,
                font_size: row.font_size,
                height: row.height,
                indent: row.content_x,
                quote: row.quote_depth as i32,
                readonly: row.readonly,
                show_badge: row.readonly && (index == 0 || !layout.rows[index - 1].readonly),
                code_block: row.kind == RowKind::CodeBlock,
                sel_x1: geometry.map_or(0.0, |value| value.0),
                sel_x2: geometry.map_or(0.0, |value| value.1),
                sel_visible: geometry.is_some(),
                source_start: row.source_start() as i32,
            }
        })
        .collect()
}

fn ui_spans_for_range(row: &LayoutRow, range: Range<usize>) -> Vec<RichSpan> {
    row.spans
        .iter()
        .filter_map(|span| {
            let start = span.range.start.max(range.start);
            let end = span.range.end.min(range.end);
            if start >= end {
                return None;
            }
            let text = row.text.get(start..end)?;
            Some(RichSpan {
                text: text.into(),
                bold: span.bold,
                italic: span.italic,
                strike: span.strikethrough,
                code: span.code,
                link: span.link,
                marker: span.marker,
            })
        })
        .collect()
}

fn refresh_status(ui: &WysiwygSpike, state: &State) {
    let status = state.controller.status();
    let title = state.controller.title();
    ui.set_doc_title(title.into());
    let mode = if state.source_mode {
        "Source"
    } else {
        "Wysiwyg"
    };
    ui.set_status_line(
        format!(
            "{mode} · {} · Ln {}, Col {} · {} 字 · {} · {}",
            status.path_label,
            status.line,
            status.column,
            status.char_count,
            status.line_ending,
            if status.dirty {
                "未保存"
            } else {
                "已保存"
            },
        )
        .into(),
    );
    ui.set_can_undo(state.controller.can_undo());
    ui.set_can_redo(state.controller.can_redo());
    ui.set_error_line(
        state
            .controller
            .error_message()
            .unwrap_or_default()
            .to_owned()
            .into(),
    );
    if state.source_mode {
        ui.set_source_text(state.controller.document().text().into());
    }
}

fn word_range(text: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(text.len());
    let mut start = offset;
    while start > 0 {
        let previous = previous_boundary(text, start);
        if !text[previous..start].chars().all(char::is_whitespace) {
            start = previous;
        } else {
            break;
        }
    }
    let mut end = offset;
    while end < text.len() {
        let next = next_boundary(text, end);
        if !text[end..next].chars().all(char::is_whitespace) {
            end = next;
        } else {
            break;
        }
    }
    (start, end)
}

fn previous_boundary(text: &str, offset: usize) -> usize {
    text[..offset]
        .graphemes(true)
        .next_back()
        .map_or(0, |grapheme| offset - grapheme.len())
}

fn next_boundary(text: &str, offset: usize) -> usize {
    text[offset..]
        .graphemes(true)
        .next()
        .map_or(text.len(), |grapheme| offset + grapheme.len())
}
