//! Inline/block formatting, list, fence and link edit commands.

use super::*;
/// Inline styles that W1 can create/toggle with a toolbar button or shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineStyle {
    Bold,
    Italic,
    Strikethrough,
    Code,
}
impl InlineStyle {
    /// Markdown marker used when the style is not active yet.
    pub fn marker(self) -> &'static str {
        match self {
            Self::Bold => "**",
            Self::Italic => "*",
            Self::Strikethrough => "~~",
            Self::Code => "`",
        }
    }

    pub(crate) fn matches(self, run: &StyledRun) -> bool {
        match self {
            Self::Bold => run.bold,
            Self::Italic => run.italic,
            Self::Strikethrough => run.strikethrough,
            Self::Code => run.code,
        }
    }

    pub(crate) fn marker_char(self) -> char {
        self.marker().chars().next().unwrap_or('*')
    }
}
/// One source edit produced by a formatting/link command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatEdit {
    pub range: Range<usize>,
    pub replacement: String,
    pub cursor_after: usize,
    pub anchor_after: usize,
}
/// One ordered-list number replacement produced after a structural edit.
///
/// The range covers only the digits of the marker; the delimiter, indentation,
/// quote prefix and item content stay untouched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListNumberEdit {
    pub range: Range<usize>,
    pub replacement: String,
}
/// Toggle one inline style around the selection (or the current word/run).
///
/// The returned edit is byte-exact: only Markdown markers are added/removed,
/// all other source text is kept unchanged. Formatting is intentionally
/// conservative for nested markers: removing bold from `***text***` leaves the
/// italic run as `*text*`, removing italic leaves `**text**`.
///
/// A selection spanning multiple lines is formatted per non-empty line while
/// preserving the newlines and each line's leading/trailing whitespace. The
/// whole operation remains one edit, so the controller records one undo step.
pub fn toggle_inline_style(
    source: &str,
    selection: Range<usize>,
    style: InlineStyle,
) -> Option<FormatEdit> {
    let start = clamp_to_char_boundary(source, selection.start.min(selection.end));
    let end = clamp_to_char_boundary(source, selection.end.max(selection.start));
    let doc = crate::core::markdown::parse(source);
    let runs = styled_runs(&doc);
    if source.get(start..end)?.contains('\n') {
        toggle_inline_multiline(source, start, end, &runs, style)
    } else {
        let line_start = line_start(source, start);
        let line_end = line_end(source, start);
        let prefix_end = line_start + block_prefix_end(&source[line_start..line_end]);
        if start == end {
            if start < prefix_end {
                return None;
            }
        } else {
            // A non-empty selection is formatted exactly where it starts. A
            // selection that begins at/inside `# `, `- `, `> ` or a task
            // prefix therefore includes that marker; content-only selections
            // keep the structural prefix outside the inline markers.
            return toggle_inline_range(source, start, end, &runs, style);
        }
        toggle_inline_range(source, start, end, &runs, style)
    }
}
pub(crate) fn toggle_inline_multiline(
    source: &str,
    start: usize,
    end: usize,
    runs: &[StyledRun],
    style: InlineStyle,
) -> Option<FormatEdit> {
    let mut edits = Vec::new();
    let mut line_start = start;
    while line_start < end {
        let line_end = source[line_start..end]
            .find('\n')
            .map_or(end, |index| line_start + index);
        let content_start = line_start + block_prefix_end(&source[line_start..line_end]);
        let selected_start = start.max(line_start);
        let edit_start = if selected_start < content_start {
            selected_start
        } else {
            content_start
        };
        if edit_start < line_end
            && let Some(edit) = toggle_inline_range(source, edit_start, line_end, runs, style)
        {
            edits.push(edit);
        }
        line_start = line_end.saturating_add(1);
    }
    edits.sort_by_key(|edit| edit.range.start);

    // An already-styled run can span lines; keep the first edit for that run
    // and skip the overlapping per-line fragment.
    let mut merged: Vec<FormatEdit> = Vec::new();
    for edit in edits {
        if merged
            .last()
            .is_some_and(|last| edit.range.start < last.range.end)
        {
            continue;
        }
        merged.push(edit);
    }
    if merged.is_empty() {
        return None;
    }

    let range_start = merged
        .first()
        .map_or(start, |edit| edit.range.start.min(start));
    let range_end = merged.last().map_or(end, |edit| edit.range.end.max(end));
    let mut replacement = String::new();
    let mut cursor = range_start;
    for edit in &merged {
        if edit.range.start < cursor || edit.range.end > range_end {
            continue;
        }
        replacement.push_str(source.get(cursor..edit.range.start)?);
        replacement.push_str(&edit.replacement);
        cursor = edit.range.end;
    }
    replacement.push_str(source.get(cursor..range_end)?);
    if replacement == source.get(range_start..range_end)? {
        return None;
    }
    Some(FormatEdit {
        range: range_start..range_end,
        cursor_after: range_start + replacement.len(),
        anchor_after: range_start,
        replacement,
    })
}
pub(crate) fn emphasis_marker_bytes_before(source: &str, offset: usize) -> usize {
    let bytes = source.as_bytes();
    let mut start = offset.min(bytes.len());
    while start > 0 && matches!(bytes[start - 1], b'*' | b'_' | b'~') {
        start -= 1;
    }
    offset - start
}
pub(crate) fn emphasis_marker_bytes_after(source: &str, offset: usize) -> usize {
    let bytes = source.as_bytes();
    let mut end = offset.min(bytes.len());
    while end < bytes.len() && matches!(bytes[end], b'*' | b'_' | b'~') {
        end += 1;
    }
    end - offset
}
/// Source range of one emphasis run including its marker groups, or `None`
/// when the run is not emphasis-bearing.
pub(crate) fn emphasis_full_range(source: &str, run: &StyledRun) -> Option<(usize, usize)> {
    if run.code || !(run.bold || run.italic || run.strikethrough) {
        return None;
    }
    let before = emphasis_marker_bytes_before(source, run.range.start);
    let after = emphasis_marker_bytes_after(source, run.range.end);
    Some((run.range.start - before, run.range.end + after))
}
/// Expand a selection boundary that cuts an emphasis marker group, or that
/// keeps only one side of an existing marker pair inside the selection.
///
/// A selection strictly inside a styled run keeps its exact range so nested
/// formatting still works (for example striking only one word of a bold
/// sentence). Selecting text plus a closing `**` but not its opener expands to
/// the complete run so the new marker pair cannot split the existing one.
pub(crate) fn expand_emphasis_selection(
    source: &str,
    start: usize,
    end: usize,
    runs: &[StyledRun],
) -> (usize, usize) {
    let mut start = start;
    let mut end = end;
    let mut changed = true;
    while changed {
        changed = false;
        for run in runs {
            let Some((full_start, full_end)) = emphasis_full_range(source, run) else {
                continue;
            };
            if full_start >= end || full_end <= start {
                continue;
            }
            let start_in_marker = start > full_start && start < run.range.start;
            let end_in_marker = end > run.range.end && end < full_end;
            let before_selected = start <= full_start && end >= run.range.start;
            let after_selected = start <= run.range.end && end >= full_end;
            if !start_in_marker && !end_in_marker && before_selected == after_selected {
                continue;
            }
            if full_start < start {
                start = full_start;
                changed = true;
            }
            if full_end > end {
                end = full_end;
                changed = true;
            }
        }
    }
    (start, end)
}
/// Remove existing markers of `style` from a range before wrapping it again.
///
/// `~~a~~ ~~b~~` formatted with strikethrough becomes `~~a b~~` instead of
/// `~~~~a~~ ~~b~~~~`; formatting a mixed selection similarly keeps one outer
/// marker pair while preserving other inline styles.
pub(crate) fn strip_style_markers(
    source: &str,
    start: usize,
    end: usize,
    runs: &[StyledRun],
    style: InlineStyle,
) -> String {
    if style == InlineStyle::Code {
        return source.get(start..end).unwrap_or_default().to_owned();
    }
    let remove = style.marker().len();
    let marker = style.marker_char();
    let mut ranges = Vec::new();
    for run in runs {
        if run.code || !style.matches(run) || run.range.end <= start || run.range.start >= end {
            continue;
        }
        let before = run.range.start.saturating_sub(remove);
        if before >= start
            && source
                .get(before..run.range.start)
                .is_some_and(|text| text.chars().all(|character| character == marker))
        {
            ranges.push(before..run.range.start);
        }
        let after = (run.range.end + remove).min(end);
        if after <= end
            && source
                .get(run.range.end..after)
                .is_some_and(|text| text.chars().all(|character| character == marker))
        {
            ranges.push(run.range.end..after);
        }
    }
    ranges.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        if let Some(last) = merged.last_mut()
            && range.start <= last.end
        {
            last.end = last.end.max(range.end);
            continue;
        }
        merged.push(range);
    }
    let mut output = String::new();
    let mut cursor = start;
    for range in merged {
        if range.start < cursor || range.end > end {
            continue;
        }
        output.push_str(source.get(cursor..range.start).unwrap_or_default());
        cursor = range.end;
    }
    output.push_str(source.get(cursor..end).unwrap_or_default());
    output
}
pub(crate) fn toggle_inline_range(
    source: &str,
    start: usize,
    end: usize,
    runs: &[StyledRun],
    style: InlineStyle,
) -> Option<FormatEdit> {
    let (start, end) = if start != end && style != InlineStyle::Code {
        expand_emphasis_selection(source, start, end, runs)
    } else {
        (start, end)
    };
    let active = if start == end {
        runs.iter()
            .find(|run| run.range.start <= start && start <= run.range.end && style.matches(run))
            .map(|run| (run.range.start, run.range.end))
    } else {
        let overlapping: Vec<_> = runs
            .iter()
            .filter(|run| run.range.start < end && run.range.end > start)
            .collect();
        if overlapping.is_empty() {
            None
        } else if overlapping.iter().all(|run| style.matches(run)) {
            overlapping
                .first()
                .zip(overlapping.last())
                .map(|(first, last)| (first.range.start, last.range.end))
        } else {
            None
        }
    };

    if let Some((run_start, run_end)) = active {
        // Code spans keep their backticks inside the parser range, while
        // emphasis ranges cover the text only. Remove markers from whichever
        // representation this run uses.
        if style == InlineStyle::Code {
            let run_text = source.get(run_start..run_end)?;
            let leading = run_text.chars().take_while(|c| *c == '`').count();
            let trailing = run_text.chars().rev().take_while(|c| *c == '`').count();
            let remove = leading.min(trailing);
            if remove > 0 {
                let mut inner = source.get(run_start + remove..run_end - remove)?;
                if inner.len() >= 2 && inner.starts_with(' ') && inner.ends_with(' ') {
                    inner = &inner[1..inner.len() - 1];
                }
                return Some(FormatEdit {
                    range: run_start..run_end,
                    replacement: inner.to_owned(),
                    cursor_after: run_start + inner.len(),
                    anchor_after: run_start,
                });
            }
        }
        let before = marker_run_before(source, run_start, style.marker_char());
        let after = marker_run_after(source, run_end, style.marker_char());
        let remove = match style {
            InlineStyle::Code => before.min(after),
            _ => style.marker().len(),
        };
        if remove > 0 && before >= remove && after >= remove {
            let range = (run_start - remove)..(run_end + remove);
            let replacement = source.get(run_start..run_end)?.to_owned();
            return Some(FormatEdit {
                range,
                replacement,
                cursor_after: run_end - remove,
                anchor_after: run_start - remove,
            });
        }
        return None;
    }

    if start == end {
        let marker = style.marker();
        let replacement = format!("{marker}{marker}");
        return Some(FormatEdit {
            range: start..end,
            replacement,
            cursor_after: start + marker.len(),
            anchor_after: start + marker.len(),
        });
    }

    let selected = strip_style_markers(source, start, end, runs, style);
    let leading = selected.len() - selected.trim_start().len();
    let trailing = selected.len() - selected.trim_end().len();
    let inner_start = leading;
    let inner_end = selected.len().saturating_sub(trailing);
    if inner_start >= inner_end {
        return None;
    }
    let inner = selected.get(inner_start..inner_end)?;
    let (wrapped, content_offset) = if style == InlineStyle::Code {
        wrap_code_span(inner)
    } else {
        let marker = style.marker();
        (format!("{marker}{inner}{marker}"), marker.len())
    };
    let replacement = format!(
        "{}{wrapped}{}",
        selected.get(..inner_start)?,
        selected.get(inner_end..)?
    );
    Some(FormatEdit {
        range: start..end,
        replacement,
        cursor_after: start + inner_start + content_offset + inner.len(),
        anchor_after: start + inner_start + content_offset,
    })
}
/// Wrap inline code with enough backticks to survive the content.
///
/// Returns the wrapped text and the byte offset from the wrapper start to the
/// first content byte (used for the post-command selection).
pub(crate) fn wrap_code_span(inner: &str) -> (String, usize) {
    let longest_run = inner
        .chars()
        .fold((0usize, 0usize), |(longest, current), character| {
            if character == '`' {
                let current = current + 1;
                (longest.max(current), current)
            } else {
                (longest, 0)
            }
        })
        .0;
    let marker = "`".repeat((longest_run + 1).max(1));
    let pad = inner.starts_with('`') || inner.ends_with('`');
    if pad {
        (
            format!("{marker} {inner} {marker}"),
            marker.len().saturating_add(1),
        )
    } else {
        (format!("{marker}{inner}{marker}"), marker.len())
    }
}
/// Block-level Markdown formatting commands (M7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockStyle {
    UnorderedList,
    OrderedList,
    TaskList,
    Quote,
    CodeFence,
    Heading(u8),
}
/// Toggle one block style over the complete lines covered by the selection.
///
/// An empty selection applies to the caret's line. The returned edit replaces
/// the complete affected lines and selects them after the command, so the same
/// command can be applied again to toggle it back.
pub fn toggle_block_style(
    source: &str,
    selection: Range<usize>,
    style: BlockStyle,
) -> Option<FormatEdit> {
    let start = clamp_to_char_boundary(source, selection.start.min(selection.end));
    let end = clamp_to_char_boundary(source, selection.end.max(selection.start));
    let (first, last) = selected_line_range(source, start, end);
    if style == BlockStyle::CodeFence {
        return toggle_code_fence(source, first, last);
    }

    let range = first..last;
    let text = source.get(range.clone())?;
    let lines: Vec<&str> = text.split('\n').collect();
    let non_empty = lines
        .iter()
        .filter(|line| !line_layout(line).content.trim().is_empty())
        .count();
    if non_empty == 0 {
        if lines.len() != 1 {
            return None;
        }
        let marker = match style {
            BlockStyle::Quote => "> ".to_owned(),
            BlockStyle::Heading(level) => {
                format!("{} ", "#".repeat(level.clamp(1, 6) as usize))
            }
            BlockStyle::UnorderedList => "- ".to_owned(),
            BlockStyle::OrderedList => "1. ".to_owned(),
            BlockStyle::TaskList => "- [ ] ".to_owned(),
            BlockStyle::CodeFence => unreachable!("handled above"),
        };
        return finish_line_edit(source, range, &lines, vec![marker]);
    }

    let replacement = match style {
        BlockStyle::Quote => toggle_quote_lines(&lines),
        BlockStyle::Heading(level) => toggle_heading_lines(&lines, level),
        BlockStyle::UnorderedList | BlockStyle::OrderedList | BlockStyle::TaskList => {
            toggle_list_lines(&lines, style)
        }
        BlockStyle::CodeFence => unreachable!("handled above"),
    };
    finish_line_edit(source, range, &lines, replacement)
}
/// Indent or outdent the complete lines covered by the selection.
///
/// With no selection, Tab inserts one indent unit (`indent_width` spaces) at
/// the caret and Shift+Tab removes the current line's indentation. Selection
/// edits remain one controller transaction. `indent_width` is the configured
/// 2- or 4-space unit; structural Markdown prefixes keep their own syntax
/// width and are not rewritten here.
pub fn indent_selection(
    source: &str,
    selection: Range<usize>,
    outdent: bool,
    indent_width: u8,
) -> Option<FormatEdit> {
    let start = clamp_to_char_boundary(source, selection.start.min(selection.end));
    let end = clamp_to_char_boundary(source, selection.end.max(selection.start));
    let indent_width = usize::from(indent_width.clamp(2, 4));
    let unit = " ".repeat(indent_width);
    if selection.is_empty() && !outdent {
        return Some(FormatEdit {
            range: start..start,
            replacement: unit,
            cursor_after: start + indent_width,
            anchor_after: start + indent_width,
        });
    }

    let (first, last) = selected_line_range(source, start, end);
    let range = first..last;
    let text = source.get(range.clone())?;
    let lines: Vec<&str> = text.split('\n').collect();
    let replacement = lines
        .iter()
        .map(|line| {
            let layout = line_layout(line);
            if outdent {
                let indent = &line[layout.quote_len..layout.content_start];
                let remove = if indent.starts_with('\t') {
                    1
                } else {
                    indent
                        .chars()
                        .take_while(|character| *character == ' ')
                        .count()
                        .min(indent_width)
                };
                if remove == 0 {
                    (*line).to_owned()
                } else {
                    format!(
                        "{}{}",
                        &line[..layout.quote_len],
                        &line[layout.quote_len + remove..]
                    )
                }
            } else if layout.content.is_empty() {
                (*line).to_owned()
            } else {
                format!(
                    "{}{}{}",
                    &line[..layout.content_start],
                    unit,
                    layout.content
                )
            }
        })
        .collect::<Vec<_>>();
    finish_line_edit(source, range, &lines, replacement)
}
/// End offset of a line's structural prefix (quote, indent, list/task, heading).
///
/// Inline formatting starts after this prefix so selecting a whole visible
/// heading/line cannot turn `## title` into `**## title**`. `style_line` also
/// splits its marker spans here, so an opening emphasis marker that directly
/// follows `- ` stays an inline marker instead of being revealed together with
/// the always-visible list prefix.
pub(crate) fn block_prefix_end(line: &str) -> usize {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut position = indent;
    let mut first_prefix = true;
    loop {
        let rest = line.get(position..).unwrap_or_default();
        if rest.starts_with('>') {
            // CommonMark allows up to three leading spaces before a quote.
            if first_prefix && indent > 3 {
                break;
            }
            first_prefix = false;
            position += 1;
            if line
                .get(position..)
                .is_some_and(|after| after.starts_with(' '))
            {
                position += 1;
            }
            position += leading_whitespace_len(line.get(position..).unwrap_or_default());
            continue;
        }
        if let Some((_, after)) = strip_list_prefix(rest) {
            first_prefix = false;
            position += rest.len() - after.len();
            position += leading_whitespace_len(line.get(position..).unwrap_or_default());
            // A task marker completes the structural prefix; later list-like
            // text on the same line is paragraph content.
            if let Some(task_len) = task_prefix_len(line.get(position..).unwrap_or_default()) {
                position += task_len;
                break;
            }
            continue;
        }
        break;
    }
    if let Some((_, prefix_len)) = parse_heading_prefix(line.get(position..).unwrap_or_default()) {
        position += prefix_len;
    }
    position
}
/// End offset of the structural block prefix without content indentation.
///
/// Unlike [`block_prefix_end`], whitespace after the last quote/list/task/
/// heading marker is left out so leading indentation can stay visible as
/// ordinary content in Wysiwyg. Leading indentation before a real marker stays
/// part of the prefix (CommonMark allows up to three spaces before `>`, `-`/
/// `1.` and `#`), and whitespace between nested prefixes stays structural.
pub(crate) fn structural_prefix_end(
    line: &str,
    kind: RowKind,
    container_prefix_len: usize,
) -> usize {
    let container = container_prefix_len.min(line.len());
    let Some(line) = line.get(container..) else {
        return container;
    };
    if kind == RowKind::Paragraph {
        if container == 0 {
            // Top-level paragraph rows carry no block marker; leading spaces
            // stay visible as ordinary indentation content.
            return 0;
        }
        // A paragraph continuation inside a list ignores its leading
        // whitespace in CommonMark. Keep that whitespace with the hidden
        // container prefix so the text aligns with the item; the caret row
        // still reveals the full source indentation.
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        return container + indent;
    }
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    if indent > 3 {
        return container;
    }
    let mut position = indent;
    let mut prefix_end = 0usize;
    loop {
        let rest = line.get(position..).unwrap_or_default();
        if rest.starts_with('>') {
            let mut token_end = position + 1;
            if line
                .get(token_end..)
                .is_some_and(|after| after.starts_with(' '))
            {
                token_end += 1;
            }
            let whitespace = line.get(token_end..).map_or(0, |after| {
                after.len() - after.trim_start_matches([' ', '\t']).len()
            });
            let next = token_end + whitespace;
            if starts_block_prefix_at(line, next) {
                position = next;
                prefix_end = token_end;
                continue;
            }
            prefix_end = token_end;
            position = next;
            break;
        }
        if let Some((_, after)) = strip_list_prefix(rest) {
            let marker_end = position + rest.len() - after.len();
            let whitespace = line.get(marker_end..).map_or(0, |after| {
                after.len() - after.trim_start_matches([' ', '\t']).len()
            });
            let next = marker_end + whitespace;
            if let Some(task_len) = task_prefix_len(line.get(next..).unwrap_or_default()) {
                prefix_end = next + task_len;
                position = prefix_end;
                break;
            }
            if starts_block_prefix_at(line, next) {
                position = next;
                prefix_end = marker_end;
                continue;
            }
            prefix_end = marker_end;
            position = next;
            break;
        }
        break;
    }
    if let Some((_, heading_len)) = parse_heading_prefix(line.get(position..).unwrap_or_default()) {
        prefix_end = position + heading_len;
    }
    container + prefix_end
}
/// Whether another structural block prefix starts at `position`.
pub(crate) fn starts_block_prefix_at(line: &str, position: usize) -> bool {
    let Some(rest) = line.get(position..) else {
        return false;
    };
    rest.starts_with('>')
        || strip_list_prefix(rest).is_some()
        || parse_heading_prefix(rest).is_some()
}
/// Whether an inline image run sits inside a link label in the source.
///
/// `pulldown-cmark` folds a link that contains only an image into an image
/// block and loses the surrounding link text, so the parser metadata alone
/// cannot tell `[![alt](img)](url)` from a plain image. Keep nested images as
/// ordinary source text in this stage instead of rendering a clickable badge.
pub(crate) fn image_nested_in_link(text: &str, line_start: usize, run: &LayoutInline) -> bool {
    let Some(start) = run.range.start.checked_sub(line_start) else {
        return true;
    };
    let Some(end) = run.range.end.checked_sub(line_start) else {
        return true;
    };
    let Some(before) = text
        .get(..start)
        .and_then(|prefix| prefix.chars().next_back())
    else {
        return false;
    };
    if before == '[' {
        return true;
    }
    let after = text.get(end..).unwrap_or_default();
    after.starts_with("](")
}
/// Whether one source line contains only one image run and whitespace.
///
/// CommonMark keeps adjacent lines in one paragraph, so a link line followed
/// directly by `![alt](url)` produces an inline image run instead of a
/// `Block::Image`. The Wysiwyg renderer still shows such a line as the same
/// local image row as a standalone image paragraph; this check keeps that
/// recovery limited to lines whose complete content is the image (a line like
/// `see ![alt](url)` keeps its inline raw-Markdown rendering).
pub(crate) fn is_single_image_line(
    text: &str,
    start: usize,
    runs: &[LayoutInline],
) -> Option<Arc<ImageInfo>> {
    let content_start = start + block_prefix_end(text);
    let content_end = start + text.trim_end().len();
    if content_start >= content_end {
        return None;
    }
    // Fast reject for ordinary prose: `runs` is sorted by source start, so a
    // line whose content does not begin with an image run cannot qualify.
    // Scanning every run here made layout quadratic in document size; only a
    // line that starts with a full-line image run needs the overlap check
    // below.
    let first = runs.partition_point(|run| run.range.start < content_start);
    let candidate = runs.get(first)?;
    if candidate.image.is_none()
        || candidate.range.start != content_start
        || candidate.range.end != content_end
    {
        return None;
    }
    // Rare path: a line that is exactly one image. Keep the original
    // single-overlap requirement so nested runs (for example a link-wrapped
    // image) stay ordinary inline prose.
    let mut overlapping = runs
        .iter()
        .filter(|run| run.range.start < content_end && run.range.end > content_start);
    let image = overlapping.next()?;
    if image.image.is_some()
        && image.range.start == content_start
        && image.range.end == content_end
        && overlapping.next().is_none()
    {
        image.image.clone()
    } else {
        None
    }
}
pub(crate) fn leading_whitespace_len(text: &str) -> usize {
    text.len() - text.trim_start_matches([' ', '\t']).len()
}
/// Length of a GFM task marker (`[ ]`, `[x]`, `[X]`) plus one trailing space.
pub(crate) fn task_prefix_len(rest: &str) -> Option<usize> {
    let mut chars = rest.chars();
    if chars.next()? != '[' || !matches!(chars.next()?, ' ' | 'x' | 'X') || chars.next()? != ']' {
        return None;
    }
    let mut len = 3;
    if rest
        .get(len..)
        .is_some_and(|after| after.starts_with([' ', '\t']))
    {
        len += 1;
    }
    Some(len)
}
pub(crate) fn finish_line_edit(
    source: &str,
    range: Range<usize>,
    original_lines: &[&str],
    replacement_lines: Vec<String>,
) -> Option<FormatEdit> {
    let replacement = replacement_lines.join("\n");
    let original = original_lines.join("\n");
    if replacement == original || replacement == source.get(range.clone())? {
        return None;
    }
    Some(FormatEdit {
        cursor_after: range.start + replacement.len(),
        anchor_after: range.start,
        range,
        replacement,
    })
}
/// Complete lines touched by a selection. An end offset at a line start does
/// not include the following line.
pub(crate) fn selected_line_range(source: &str, start: usize, end: usize) -> (usize, usize) {
    let first = line_start(source, start);
    let last_offset = if end > start {
        previous_char_boundary(source, end)
    } else {
        start
    };
    (first, line_end(source, last_offset))
}
/// Start offset of the character immediately before `offset`.
///
/// Block commands use this instead of `end - 1`; the latter can split a
/// multi-byte CJK character and panic in a UTF-8 slice.
pub(crate) fn previous_char_boundary(source: &str, offset: usize) -> usize {
    let offset = clamp_to_char_boundary(source, offset);
    source
        .get(..offset)
        .and_then(|prefix| prefix.char_indices().next_back())
        .map_or(0, |(index, _)| index)
}
pub(crate) fn line_start(source: &str, offset: usize) -> usize {
    let offset = clamp_to_char_boundary(source, offset);
    source[..offset].rfind('\n').map_or(0, |index| index + 1)
}
pub(crate) fn line_end(source: &str, offset: usize) -> usize {
    let offset = clamp_to_char_boundary(source, offset);
    source[offset..]
        .find('\n')
        .map_or(source.len(), |index| offset + index)
}
/// Indentation columns of leading spaces/tabs (tabs advance to the next
/// four-column stop), used by Markdown container rules.
pub(crate) fn indentation_columns(text: &str) -> usize {
    let mut columns = 0usize;
    for character in text.chars() {
        match character {
            ' ' => columns += 1,
            '\t' => columns += 4 - columns % 4,
            _ => break,
        }
    }
    columns
}
pub(crate) struct LineLayout<'a> {
    pub(crate) quote_len: usize,
    pub(crate) content_start: usize,
    pub(crate) content: &'a str,
}
/// Split one source line into the leading quote prefix, indentation and block
/// content.
///
/// CommonMark allows up to three leading spaces before a block quote marker;
/// those spaces are part of `quote_len`, so continuation and toggle commands
/// keep the same indentation.
pub(crate) fn line_layout(line: &str) -> LineLayout<'_> {
    let quote_len = leading_quote_prefix_end(line).unwrap_or(0);
    let rest = line.get(quote_len..).unwrap_or_default();
    let indent_len = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    let content_start = quote_len + indent_len;
    LineLayout {
        quote_len,
        content_start,
        content: line.get(content_start..).unwrap_or_default(),
    }
}
/// End offset of a leading quote chain after up to three indentation bytes.
pub(crate) fn leading_quote_prefix_end(line: &str) -> Option<usize> {
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    if indent > 3 {
        return None;
    }
    let mut position = indent;
    let mut saw_quote = false;
    while line
        .get(position..)
        .is_some_and(|rest| rest.starts_with('>'))
    {
        saw_quote = true;
        position += 1;
        if line
            .get(position..)
            .is_some_and(|rest| rest.starts_with(' '))
        {
            position += 1;
        }
    }
    saw_quote.then_some(position)
}
/// Block prefixes at the start of one line, including quotes nested in lists.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct BlockPrefixScan {
    pub(crate) quote_depth: usize,
    pub(crate) last_quote_end: usize,
    /// First quote marker after the most recent list marker, if any.
    pub(crate) first_quote_after_list: Option<usize>,
    /// End of the last container marker and its mandatory separator.
    pub(crate) prefix_end: usize,
    /// First content byte after container markers and whitespace.
    pub(crate) content_start: usize,
}
/// Scan quote/list prefixes in source order without allocating.
///
/// This mirrors `content_block_prefix` but keeps offsets/depth so quote
/// continuation, empty-quote exit and quote-in-list rendering agree with the
/// parser's nesting.
pub(crate) fn scan_block_prefix(line: &str) -> BlockPrefixScan {
    let mut scan = BlockPrefixScan::default();
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut position = indent;
    let mut first_prefix = true;
    let mut after_list = false;
    loop {
        let rest = line.get(position..).unwrap_or_default();
        if rest.starts_with('>') {
            if first_prefix && indent > 3 {
                break;
            }
            first_prefix = false;
            let start = position;
            position += 1;
            if line
                .get(position..)
                .is_some_and(|after| after.starts_with(' '))
            {
                position += 1;
            }
            scan.prefix_end = position;
            scan.quote_depth += 1;
            scan.last_quote_end = position;
            if after_list && scan.first_quote_after_list.is_none() {
                scan.first_quote_after_list = Some(start);
            }
            let whitespace = line.get(position..).map_or(0, |after| {
                after.len() - after.trim_start_matches([' ', '\t']).len()
            });
            position += whitespace;
            continue;
        }
        if let Some((_, after)) = strip_list_prefix(rest) {
            first_prefix = false;
            position += rest.len() - after.len();
            scan.prefix_end = position;
            let whitespace = line.get(position..).map_or(0, |after| {
                after.len() - after.trim_start_matches([' ', '\t']).len()
            });
            position += whitespace;
            after_list = true;
            scan.first_quote_after_list = None;
            continue;
        }
        break;
    }
    scan.content_start = position;
    scan
}
/// Whether a line contains only block quote/list prefixes and whitespace.
pub(crate) fn empty_quote_content(line: &str) -> bool {
    let scan = scan_block_prefix(line);
    scan.quote_depth > 0
        && line
            .get(scan.last_quote_end..)
            .is_some_and(|rest| rest.trim().is_empty())
}
/// Count Markdown blockquote markers in the block prefix of one source line.
/// This includes quotes nested inside list items.
pub(crate) fn quote_depth_of_line(text: &str) -> usize {
    scan_block_prefix(text).quote_depth
}
pub(crate) fn strip_quote_prefix(line: &str) -> String {
    let layout = line_layout(line);
    if layout.quote_len == 0 {
        return line.to_owned();
    }
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    format!(
        "{}{}",
        line.get(..indent).unwrap_or_default(),
        line.get(layout.quote_len..).unwrap_or_default()
    )
}
pub(crate) fn toggle_quote_lines(lines: &[&str]) -> Vec<String> {
    let quoted = |line: &str| line_layout(line).quote_len > 0;
    let all_quoted = lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .all(|line| quoted(line));
    lines
        .iter()
        .map(|line| {
            if line.trim().is_empty() {
                return (*line).to_owned();
            }
            if all_quoted {
                strip_quote_prefix(line)
            } else if quoted(line) {
                (*line).to_owned()
            } else {
                format!("> {line}")
            }
        })
        .collect()
}
pub(crate) fn parse_heading_prefix(content: &str) -> Option<(u8, usize)> {
    let hashes = content
        .chars()
        .take_while(|character| *character == '#')
        .count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = content.get(hashes..)?;
    if rest.is_empty() {
        Some((hashes as u8, hashes))
    } else if rest.starts_with(' ') {
        Some((hashes as u8, hashes + 1))
    } else {
        None
    }
}
pub(crate) fn toggle_heading_lines(lines: &[&str], level: u8) -> Vec<String> {
    let level = level.clamp(1, 6);
    let all_target = lines
        .iter()
        .filter(|line| !line_layout(line).content.trim().is_empty())
        .all(|line| {
            parse_heading_prefix(line_layout(line).content)
                .is_some_and(|(current, _)| current == level)
        });
    lines
        .iter()
        .map(|line| {
            let layout = line_layout(line);
            if layout.content.trim().is_empty() {
                return (*line).to_owned();
            }
            let (_, prefix_len) = parse_heading_prefix(layout.content).unwrap_or((0, 0));
            let content = &layout.content[prefix_len..];
            let prefix = &line[..layout.content_start];
            if all_target {
                format!("{prefix}{content}")
            } else {
                format!("{prefix}{} {content}", "#".repeat(level as usize))
            }
        })
        .collect()
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListMarkerKind {
    Unordered,
    Ordered,
    Task,
}
pub(crate) fn toggle_list_lines(lines: &[&str], style: BlockStyle) -> Vec<String> {
    let markers: Vec<Option<ListMarker>> = lines
        .iter()
        .map(|line| parse_list_marker(line_layout(line).content))
        .collect();
    let all_target = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| !line_layout(line).content.trim().is_empty())
        .all(|(index, _)| {
            markers[index]
                .as_ref()
                .is_some_and(|marker| list_marker_matches(style, marker))
        });

    let all_checked = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| !line_layout(line).content.trim().is_empty())
        .all(|(index, _)| markers[index].as_ref().and_then(|marker| marker.checked) == Some(true));

    let mut number = 1usize;
    lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let layout = line_layout(line);
            if layout.content.trim().is_empty() {
                return (*line).to_owned();
            }
            let prefix = &line[..layout.content_start];
            let marker = markers[index].as_ref();
            if style == BlockStyle::TaskList && all_target {
                let Some(marker) = marker else {
                    return (*line).to_owned();
                };
                let checked = !all_checked;
                let rest = &layout.content[marker.marker_len..];
                return format!("{prefix}- [{}] {rest}", if checked { "x" } else { " " });
            }
            if all_target {
                let Some(marker) = marker else {
                    return (*line).to_owned();
                };
                return format!("{prefix}{}", &layout.content[marker.marker_len..]);
            }
            let rest = marker.map_or(layout.content, |marker| {
                &layout.content[marker.marker_len..]
            });
            let marker = match style {
                BlockStyle::UnorderedList => "- ".to_owned(),
                BlockStyle::OrderedList => {
                    let marker = format!("{number}. ");
                    number += 1;
                    marker
                }
                BlockStyle::TaskList => "- [ ] ".to_owned(),
                BlockStyle::Quote | BlockStyle::CodeFence | BlockStyle::Heading(_) => {
                    unreachable!("not a list style")
                }
            };
            format!("{prefix}{marker}{rest}")
        })
        .collect()
}
pub(crate) fn list_marker_matches(style: BlockStyle, marker: &ListMarker) -> bool {
    match style {
        BlockStyle::UnorderedList => {
            matches!(
                marker.kind,
                ListMarkerKind::Unordered | ListMarkerKind::Task
            )
        }
        BlockStyle::OrderedList => marker.kind == ListMarkerKind::Ordered,
        BlockStyle::TaskList => marker.kind == ListMarkerKind::Task,
        _ => false,
    }
}
pub(crate) fn fence_len(line: &str) -> Option<usize> {
    let trimmed = line.trim_start_matches([' ', '\t']);
    let count = trimmed
        .chars()
        .take_while(|character| *character == '`')
        .count();
    (count >= 3).then_some(count)
}
pub(crate) fn toggle_code_fence(source: &str, first: usize, last: usize) -> Option<FormatEdit> {
    let range = first..last;
    let text = source.get(range.clone())?;
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.len() >= 2
        && lines.first().is_some_and(|line| fence_len(line).is_some())
        && lines.last().is_some_and(|line| fence_len(line).is_some())
    {
        let remove_end = if source.as_bytes().get(last) == Some(&b'\n') {
            last + 1
        } else {
            last
        };
        let content_start = first + lines[0].len() + 1;
        let content_end = last - lines.last()?.len();
        let mut replacement = source.get(content_start..content_end)?.to_owned();
        if remove_end == last && replacement.ends_with('\n') {
            replacement.pop();
        }
        let edit_range = first..remove_end;
        if replacement == source.get(edit_range.clone())? {
            return None;
        }
        return Some(FormatEdit {
            cursor_after: edit_range.start + replacement.len(),
            anchor_after: edit_range.start,
            range: edit_range,
            replacement,
        });
    }

    let longest_run = text
        .chars()
        .fold((0usize, 0usize), |(longest, current), character| {
            if character == '`' {
                let current = current + 1;
                (longest.max(current), current)
            } else {
                (longest, 0)
            }
        })
        .0;
    let fence = "`".repeat((longest_run + 1).max(3));
    let indent = lines.first().map_or("", |line| {
        &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
    });
    let replacement = format!("{indent}{fence}\n{text}\n{indent}{fence}");
    Some(FormatEdit {
        cursor_after: range.start + replacement.len(),
        anchor_after: range.start,
        range,
        replacement,
    })
}
/// Edit the link at the selection/caret using `[text](url)`.
///
/// When the caret is already inside a link, the whole existing link source is
/// replaced. Otherwise the selection (or an empty `[]()`) is wrapped.
pub fn link_edit(
    source: &str,
    selection: Range<usize>,
    text: &str,
    url: &str,
) -> Option<FormatEdit> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let mut start = clamp_to_char_boundary(source, selection.start.min(selection.end));
    let mut end = clamp_to_char_boundary(source, selection.end.max(selection.start));
    let line_start = line_start(source, start);
    let line_end = line_end(source, start);
    let prefix_end = line_start + block_prefix_end(&source[line_start..line_end]);
    if start < prefix_end {
        if start == end {
            start = prefix_end;
            end = prefix_end;
        } else if end < prefix_end {
            return None;
        } else {
            start = prefix_end;
        }
    }
    let selected = source.get(start..end)?;
    let text = if text.trim().is_empty() {
        if selected.is_empty() {
            url.to_owned()
        } else {
            selected.to_owned()
        }
    } else {
        text.to_owned()
    };
    if text.is_empty() {
        return None;
    }
    let escaped_text = escape_link_text(&text);
    let escaped_url = escape_link_url(url);

    if start == end {
        if let Some(range) = link_source_range(source, start) {
            let replacement = format!("[{escaped_text}]({escaped_url})");
            let after = range.start + replacement.len();
            return Some(FormatEdit {
                range,
                cursor_after: after,
                anchor_after: after,
                replacement,
            });
        }
        let replacement = format!("[{escaped_text}]({escaped_url})");
        return Some(FormatEdit {
            range: start..start,
            replacement,
            cursor_after: start + 1 + escaped_text.len(),
            anchor_after: start + 1,
        });
    }

    let replacement = format!("[{escaped_text}]({escaped_url})");
    let cursor_after = start + replacement.len();
    Some(FormatEdit {
        range: start..end,
        replacement,
        cursor_after,
        anchor_after: start,
    })
}
/// Minimal Markdown escaping for link text (`[`, `]`, `\`).
pub(crate) fn escape_link_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' | '[' | ']' => {
                escaped.push('\\');
                escaped.push(character);
            }
            _ => escaped.push(character),
        }
    }
    escaped
}
/// Minimal Markdown escaping for link destinations (`)`, `\`).
pub(crate) fn escape_link_url(url: &str) -> String {
    let mut escaped = String::with_capacity(url.len());
    for character in url.chars() {
        match character {
            '\\' | ')' => {
                escaped.push('\\');
                escaped.push(character);
            }
            _ => escaped.push(character),
        }
    }
    escaped
}
/// Minimal changed range between two versions of one source line.
///
/// The W1 hidden input only owns the current line; this helper turns the
/// native `edited` callback into a minimal controller transaction so typing
/// still merges in history and undo restores exactly what the user typed.
pub fn line_diff(old: &str, new: &str) -> Option<(Range<usize>, String)> {
    if old == new {
        return None;
    }
    let prefix = old
        .char_indices()
        .zip(new.char_indices())
        .take_while(|((_, left), (_, right))| left == right)
        .count();
    let prefix_bytes = old
        .char_indices()
        .nth(prefix)
        .map_or(old.len(), |(offset, _)| offset);
    let suffix_chars: Vec<char> = old[prefix_bytes..]
        .chars()
        .rev()
        .zip(new[prefix_bytes..].chars().rev())
        .take_while(|(left, right)| left == right)
        .map(|(left, _)| left)
        .collect();
    let suffix_bytes: usize = suffix_chars
        .iter()
        .map(|character| character.len_utf8())
        .sum();
    let local_end = old.len().saturating_sub(suffix_bytes);
    let new_end = new.len().saturating_sub(suffix_bytes);
    let replacement = new
        .get(prefix_bytes..new_end)
        .unwrap_or_default()
        .to_owned();
    Some((prefix_bytes..local_end, replacement))
}
/// Remove the Markdown link syntax around the openable link at `offset`,
/// keeping its text as ordinary Markdown.
///
/// The returned edit is one undoable source-range replacement. It returns
/// `None` when `offset` is not inside a classified link, so callers cannot
/// accidentally turn an invalid/rejected destination into an edit.
pub fn remove_link(source: &str, offset: usize) -> Option<FormatEdit> {
    let range = link_source_range(source, offset)?;
    let link = source.get(range.clone())?;
    let close = link.find("](")?;
    let text = link.get(1..close)?;
    let replacement = text.to_owned();
    let cursor_after = range.start + replacement.len();
    Some(FormatEdit {
        range,
        replacement,
        cursor_after,
        anchor_after: cursor_after,
    })
}
/// Full source range of the openable link containing `offset`.
pub fn link_source_range(source: &str, offset: usize) -> Option<Range<usize>> {
    let doc = crate::core::markdown::parse(source);
    let runs = styled_runs(&doc);
    let run = runs
        .iter()
        .find(|run| run.link.is_some() && run.range.start <= offset && offset <= run.range.end)?;
    let open = source[..run.range.start].rfind('[')?;
    if source[open..run.range.start].contains('\n') {
        return None;
    }
    let close_bracket = source[run.range.end..].find("](")? + run.range.end;
    let close_paren = source[close_bracket + 2..].find(')')? + close_bracket + 2;
    Some(open..close_paren + 1)
}
