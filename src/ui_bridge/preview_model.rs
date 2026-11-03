//! Convert the core Markdown model into Slint preview rows (boundary DTO).
//!
//! This keeps Slint types out of `core` and `app`. Rows are flat so the Slint
//! `ListView` can virtualize large documents instead of instantiating every
//! block. A table is one row containing its own rows so it can share a single
//! horizontal scroll range.
//!
//! `ListView` item heights are supplied explicitly. The heights are estimates
//! from the current preview width; the bridge rebuilds rows on resize. This
//! avoids the ListView measuring wrapped text at the old width and overlapping
//! the next block.

use chainnote::core::markdown::{
    Block, MarkdownDoc, StyledRun, TableAlignment, plain_text, styled_markdown,
};
use slint::{Model as _, ModelRc, SharedString, StyledText, VecModel};

use crate::{PreviewCell, PreviewRow, PreviewTableRow};

const BODY_SIZE: f32 = 14.0;
const BODY_LINE: f32 = BODY_SIZE * 1.4;
const CELL_WIDTH: f32 = 140.0;

/// Build the flat preview rows for the Slint `ListView`.
pub fn rows(doc: &MarkdownDoc, preview_width: f32) -> Vec<PreviewRow> {
    let mut flattener = Flattener {
        rows: Vec::new(),
        width: preview_width.max(200.0),
    };
    for block in &doc.blocks {
        flattener.block(block, Ctx::default());
    }
    flattener.rows
}

#[derive(Clone, Default)]
struct Ctx {
    quote: i32,
    indent: f32,
    marker: Option<String>,
}

impl Ctx {
    fn text_width(&self, total_width: f32) -> f32 {
        let marker = self
            .marker
            .as_ref()
            .map_or(0.0, |marker| if marker.is_empty() { 0.0 } else { 30.0 });
        (total_width - 42.0 - self.indent - self.quote as f32 * 12.0 - marker).max(60.0)
    }
}

struct Flattener {
    rows: Vec<PreviewRow>,
    width: f32,
}

impl Flattener {
    fn block(&mut self, block: &Block, ctx: Ctx) {
        match block {
            Block::Heading { level, runs, .. } => {
                let runs = display_runs(runs);
                let text = plain_text(&runs);
                let size = heading_size(*level);
                let lines = estimate_lines(&text, ctx.text_width(self.width), size);
                let height = lines as f32 * size * 1.35 + 8.0;
                self.push(
                    "heading",
                    i32::from(*level),
                    ctx,
                    text.into(),
                    bold_styled(&runs),
                    height,
                );
            }
            Block::Paragraph { runs, .. } => {
                let runs = display_runs(runs);
                let text = plain_text(&runs);
                let lines = estimate_lines(&text, ctx.text_width(self.width), BODY_SIZE);
                let height = lines as f32 * BODY_LINE + 6.0;
                self.push("paragraph", 0, ctx, text.into(), styled(&runs), height);
            }
            Block::CodeBlock { language, text, .. } => {
                let lines = text.lines().count().max(1);
                let height = lines as f32 * (13.0 * 1.4)
                    + 16.0
                    + if language.as_deref().is_some_and(|value| !value.is_empty()) {
                        16.0
                    } else {
                        0.0
                    };
                self.push(
                    "code",
                    0,
                    ctx,
                    text.clone().into(),
                    StyledText::default(),
                    height,
                );
                if let Some(row) = self.rows.last_mut() {
                    row.language = language.clone().unwrap_or_default().into();
                }
            }
            Block::BlockQuote { blocks, .. } => {
                if blocks.is_empty() {
                    self.push("paragraph", 0, ctx, "".into(), StyledText::default(), 20.0);
                    return;
                }
                for (index, child) in blocks.iter().enumerate() {
                    let mut child_ctx = ctx.clone();
                    child_ctx.quote += 1;
                    if index > 0 {
                        child_ctx.marker = None;
                    }
                    self.block(child, child_ctx);
                }
            }
            Block::List {
                ordered,
                start,
                items,
                ..
            } => {
                if let Some(marker) = ctx.marker.clone() {
                    let mut empty = ctx.clone();
                    empty.marker = None;
                    self.push(
                        "paragraph",
                        0,
                        empty,
                        "".into(),
                        StyledText::default(),
                        20.0,
                    );
                    if let Some(row) = self.rows.last_mut() {
                        row.marker = marker.into();
                    }
                }
                for (index, item) in items.iter().enumerate() {
                    let marker = item.task.map_or_else(
                        || {
                            if *ordered {
                                format!("{}. ", *start + index as u64)
                            } else {
                                "• ".to_owned()
                            }
                        },
                        |checked| {
                            if checked {
                                "☑ ".to_owned()
                            } else {
                                "☐ ".to_owned()
                            }
                        },
                    );
                    let mut item_ctx = ctx.clone();
                    item_ctx.indent += 16.0;
                    item_ctx.marker = Some(marker);
                    if item.blocks.is_empty() {
                        self.push(
                            "paragraph",
                            0,
                            item_ctx,
                            "".into(),
                            StyledText::default(),
                            20.0,
                        );
                    } else {
                        for (child_index, child) in item.blocks.iter().enumerate() {
                            let mut child_ctx = item_ctx.clone();
                            if child_index > 0 {
                                child_ctx.marker = None;
                            }
                            self.block(child, child_ctx);
                        }
                    }
                }
            }
            Block::Table {
                alignments,
                header,
                rows,
                ..
            } => {
                let mut table_rows = Vec::new();
                let mut columns = 0;
                if !header.is_empty() {
                    columns = columns.max(header.len());
                    table_rows.push(PreviewTableRow {
                        header: true,
                        cells: table_cells(header, true, alignments),
                    });
                }
                for row in rows {
                    columns = columns.max(row.len());
                    table_rows.push(PreviewTableRow {
                        header: false,
                        cells: table_cells(row, false, alignments),
                    });
                }
                let height = table_height(&table_rows, columns);
                let mut table_ctx = ctx;
                let marker = table_ctx.marker.take();
                self.push(
                    "table",
                    0,
                    table_ctx,
                    "".into(),
                    StyledText::default(),
                    height,
                );
                if let Some(row) = self.rows.last_mut() {
                    row.marker = marker.unwrap_or_default().into();
                    row.columns = columns as i32;
                    row.table_rows = ModelRc::new(VecModel::from(table_rows));
                }
            }
            Block::Rule { .. } => {
                self.push("rule", 0, ctx, "".into(), StyledText::default(), 1.0);
            }
            Block::RawHtml { text, .. } => {
                let lines = estimate_lines(text, ctx.text_width(self.width), 12.0);
                let height = lines as f32 * 12.0 * 1.4 + 16.0;
                self.push(
                    "raw-html",
                    0,
                    ctx,
                    text.clone().into(),
                    StyledText::default(),
                    height,
                );
            }
            Block::Image { alt, .. } => {
                self.push(
                    "image",
                    0,
                    ctx,
                    alt.clone().into(),
                    StyledText::default(),
                    44.0,
                );
            }
        }
    }

    fn push(
        &mut self,
        kind: &str,
        level: i32,
        ctx: Ctx,
        text: SharedString,
        styled: StyledText,
        height: f32,
    ) {
        self.rows.push(PreviewRow {
            kind: kind.into(),
            level,
            indent: ctx.indent,
            quote: ctx.quote,
            marker: ctx.marker.unwrap_or_default().into(),
            language: "".into(),
            text,
            styled,
            height,
            columns: 0,
            table_rows: ModelRc::default(),
        });
    }
}

fn table_cells(
    cells: &[Vec<StyledRun>],
    header: bool,
    alignments: &[TableAlignment],
) -> ModelRc<PreviewCell> {
    let cells: Vec<PreviewCell> = cells
        .iter()
        .enumerate()
        .map(|(index, runs)| {
            let runs = display_runs(runs);
            let text = plain_text(&runs);
            PreviewCell {
                text: text.clone().into(),
                styled: if header {
                    StyledText::from_plain_text(&text)
                } else {
                    styled(&runs)
                },
                align: alignment_label(alignments.get(index)).into(),
                header,
            }
        })
        .collect();
    ModelRc::new(VecModel::from(cells))
}

fn table_height(rows: &[PreviewTableRow], columns: usize) -> f32 {
    if rows.is_empty() || columns == 0 {
        return 20.0;
    }
    rows.iter()
        .map(|row| {
            let mut lines = 1;
            for index in 0..row.cells.row_count() {
                if let Some(cell) = row.cells.row_data(index) {
                    let text = cell.text.to_string();
                    lines = lines.max(estimate_lines(&text, CELL_WIDTH - 10.0, BODY_SIZE));
                }
            }
            (lines as f32 * BODY_LINE + 12.0).max(28.0)
        })
        .sum()
}

fn heading_size(level: u8) -> f32 {
    match level {
        1 => 26.0,
        2 => 21.0,
        3 => 18.0,
        4 => 16.0,
        _ => 14.0,
    }
}

fn estimate_lines(text: &str, available: f32, font_size: f32) -> usize {
    if text.is_empty() {
        return 1;
    }
    let mut lines = 0;
    for line in text.split('\n') {
        let width: f32 = line
            .chars()
            .map(|ch| {
                if ch.is_ascii() {
                    if ch.is_whitespace() { 0.3 } else { 0.55 }
                } else {
                    1.0
                }
            })
            .sum::<f32>()
            * font_size;
        lines += (width / available).ceil().max(1.0) as usize;
    }
    lines.max(1)
}

/// ChainNote preview extension: a stand-alone `[]`, `[ ]`, `[x]` or `[X]`
/// renders as a read-only checkbox glyph. Task-list markers are already handled
/// by the parser; code spans and links are left untouched.
fn display_runs(runs: &[StyledRun]) -> Vec<StyledRun> {
    runs.iter()
        .map(|run| {
            let mut run = run.clone();
            if !run.code && run.link.is_none() {
                run.text = checkboxify(&run.text);
            }
            run
        })
        .collect()
}

fn checkboxify(text: &str) -> String {
    text.replace("[ ]", "☐")
        .replace("[]", "☐")
        .replace("[x]", "☑")
        .replace("[X]", "☑")
}

fn styled(runs: &[StyledRun]) -> StyledText {
    let markdown = styled_markdown(runs);
    StyledText::from_markdown(&markdown)
        .unwrap_or_else(|_| StyledText::from_plain_text(&plain_text(runs)))
}

/// Headings use `StyledText` so inline links and code survive; wrapping the
/// reconstructed inline markdown in `**` gives the heading weight because
/// `StyledText` has no font-weight property.
fn bold_styled(runs: &[StyledRun]) -> StyledText {
    let markdown = styled_markdown(runs);
    let bold = format!("**{markdown}**");
    StyledText::from_markdown(&bold)
        .or_else(|_| StyledText::from_markdown(&markdown))
        .unwrap_or_else(|_| StyledText::from_plain_text(&plain_text(runs)))
}

fn alignment_label(alignment: Option<&TableAlignment>) -> &'static str {
    match alignment {
        Some(TableAlignment::Center) => "center",
        Some(TableAlignment::Right) => "right",
        _ => "left",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chainnote::core::markdown::parse;

    fn rows_for(source: &str) -> Vec<PreviewRow> {
        rows(&parse(source), 600.0)
    }

    #[test]
    fn heading_and_paragraph_rows_keep_plain_text() {
        let rows = rows_for("# Title\n\nbody **bold**\n");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, "heading");
        assert_eq!(rows[0].level, 1);
        assert_eq!(rows[0].text, "Title");
        assert!(rows[0].height > 0.0);
        assert_eq!(rows[1].kind, "paragraph");
        assert_eq!(rows[1].text, "body bold");
    }

    #[test]
    fn list_markers_and_nested_indent() {
        let rows = rows_for("3. three\n4. four\n   - nested\n");
        assert_eq!(rows[0].marker, "3. ");
        assert_eq!(rows[1].marker, "4. ");
        assert!(rows[2].indent > rows[1].indent);
        assert_eq!(rows[2].marker, "• ");
    }

    #[test]
    fn task_markers_are_read_only_text() {
        let rows = rows_for("- [ ] todo\n- [x] done\n");
        assert_eq!(rows[0].marker, "☐ ");
        assert_eq!(rows[1].marker, "☑ ");
    }

    #[test]
    fn quote_depth_is_recorded() {
        let rows = rows_for("> outer\n>\n> > inner\n");
        assert_eq!(rows[0].quote, 1);
        assert_eq!(rows[1].quote, 2);
    }

    #[test]
    fn code_rows_keep_language_and_text() {
        let rows = rows_for("```rust\nfn main() {}\n```\n");
        assert_eq!(rows[0].kind, "code");
        assert_eq!(rows[0].language, "rust");
        assert_eq!(rows[0].text, "fn main() {}");
    }

    #[test]
    fn image_rows_keep_alt_text() {
        let rows = rows_for("![diagram](images/a.png)\n");
        assert_eq!(rows[0].kind, "image");
        assert_eq!(rows[0].text, "diagram");
    }

    #[test]
    fn table_is_one_row_with_nested_rows() {
        let rows = rows_for("| a | b |\n| :- | -: |\n| 1 | 2 |\n");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, "table");
        assert_eq!(rows[0].columns, 2);
        assert_eq!(rows[0].table_rows.row_count(), 2);
        let header = rows[0].table_rows.row_data(0).expect("header");
        assert!(header.header);
        assert_eq!(header.cells.row_count(), 2);
        assert_eq!(header.cells.row_data(0).expect("cell").text, "a");
        assert_eq!(header.cells.row_data(1).expect("cell").align, "right");
        assert!(rows[0].height >= 60.0);
    }

    #[test]
    fn raw_html_is_a_literal_row() {
        let rows = rows_for("<script>alert(1)</script>\n");
        assert_eq!(rows[0].kind, "raw-html");
        assert!(rows[0].text.contains("<script>"));
    }

    #[test]
    fn list_item_with_only_a_nested_list_keeps_its_marker() {
        let rows = rows_for("- \n  - child\n");
        assert!(
            rows.iter()
                .any(|row| row.marker == "• " && row.kind == "paragraph")
        );
    }

    #[test]
    fn standalone_checkbox_tokens_render_as_glyphs() {
        let rows = rows_for(
            "[]

[x]

[ ] done
",
        );
        assert_eq!(rows[0].text, "☐");
        assert_eq!(rows[1].text, "☑");
        assert_eq!(rows[2].text, "☐ done");
    }

    #[test]
    fn checkbox_tokens_inside_code_are_not_replaced() {
        let rows = rows_for(
            "`[]` and `[x]`
",
        );
        assert_eq!(rows[0].text, "[] and [x]");
    }

    #[test]
    fn wrapped_paragraph_height_grows_as_width_shrinks() {
        let source = "一段足够长的中文内容，用来验证预览行高会随着可用宽度变化而增长。";
        let wide = rows(&parse(source), 900.0);
        let narrow = rows(&parse(source), 320.0);
        assert!(narrow[0].height > wide[0].height);
    }
}
