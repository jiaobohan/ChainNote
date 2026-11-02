//! M2 G1 probe: can `TextInput` expose caret/selection byte offsets?
//!
//! `TextEdit` only exposes write-only `set-selection-offsets`, so M3's status bar
//! (Ln/Col/Sel) cannot be driven from it. This probe checks the lower-level
//! `TextInput` properties `cursor-position-byte-offset` and
//! `anchor-position-byte-offset`. They are marked "internal, undocumented, only
//! exposed for tests" in Slint 1.18.1, so this is an explicit compatibility risk.

slint::slint! {
    import { ScrollView } from "std-widgets.slint";

    export component TextInputOffsetProbe inherits Window {
        title: "ChainNote M2 probe: TextInput offsets";
        preferred-width: 760px;
        preferred-height: 520px;
        min-width: 600px;
        min-height: 400px;
        in-out property <string> doc-text;
        in property <int> cursor-offset: editor.cursor-position-byte-offset;
        in property <int> anchor-offset: editor.anchor-position-byte-offset;

        VerticalLayout {
            padding: 12px;
            spacing: 8px;

            Text {
                text: "Click the text, move the caret, select text, then read byte offsets below.";
                font-size: 12px;
                color: #57606a;
            }

            editor-scroll := ScrollView {
                vertical-stretch: 1;
                editor := TextInput {
                    text <=> root.doc-text;
                    width: editor-scroll.visible-width;
                    wrap: TextWrap.word-wrap;
                    font-family: "Cascadia Mono";
                    font-size: 14px;
                }
            }

            Text {
                text: "cursor_byte_offset=" + root.cursor-offset
                    + "  anchor_byte_offset=" + root.anchor-offset;
                font-family: "Cascadia Mono";
                font-size: 13px;
                color: #24292f;
            }
        }

        init => {
            editor.focus();
        }
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = TextInputOffsetProbe::new()?;
    let text = "hello 世界\nsecond line\n😀 emoji";
    ui.set_doc_text(text.into());
    println!("[offset-probe] text_bytes={}", text.len());
    ui.run()
}
