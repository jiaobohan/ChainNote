//! M5.5 WYSIWYG prototype performance probe (release).
//!
//! Run with:
//! `cargo test --release --test wysiwyg_performance -- --ignored --nocapture`

use std::fmt::Write as _;
use std::time::Instant;

use chainnote::core::analysis::AnalysisCache;
use chainnote::core::markdown;
use chainnote::core::wysiwyg::{FontMetrics, RowKind, WysiwygLayout};

const TARGET_BYTES: usize = 1_048_576;

/// Samples for the 1 MB full-rebuild benchmarks.
///
/// With 16 samples the 95th percentile lands on the last sample, so a single
/// cold first iteration (allocator/page-cache warm-up) becomes the p95. 100
/// samples keep p95 meaningful. The 10 MB benchmarks retain smaller counts
/// because each rebuild is much slower.
const SAMPLES: usize = 100;

fn sample_markdown() -> String {
    let mut source = String::with_capacity(TARGET_BYTES + 1024);
    let mut index = 0usize;
    while source.len() < TARGET_BYTES {
        let _ = write!(
            source,
            "# 标题 {index}\n\n\
             这是第 {index} 段，包含 **粗体**、*斜体*、`代码` 与 [链接](https://example.com/{index})。\n\
             Long English words keep the one-line layout path exercised.\n\n\
             > 引用 {index}\n\n\
             - 项目一\n- 项目二\n  - 嵌套项目\n\n\
             ```rust\nfn sample_{index}() {{ println!(\"ok\"); }}\n```\n\n"
        );
        index += 1;
    }
    source
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn edit_1mb_supported_subset() {
    let mut source = sample_markdown();
    let initial_started = Instant::now();
    let doc = markdown::parse(&source);
    let layout = WysiwygLayout::build(&source, &doc);
    let initial = initial_started.elapsed();
    println!(
        "wysiwyg_initial_1mb: bytes={} rows={} parse_layout_ms={:.3}",
        source.len(),
        layout.row_count(),
        initial.as_secs_f64() * 1000.0
    );
    assert!(source.len() >= TARGET_BYTES);
    assert!(layout.row_count() > 1000);

    let mut samples = Vec::with_capacity(SAMPLES);
    for index in 0..SAMPLES {
        let mut position = source.len() / 2 + index;
        while !source.is_char_boundary(position) {
            position += 1;
        }
        source.insert(position, 'x');
        let started = Instant::now();
        let doc = markdown::parse(&source);
        let layout = WysiwygLayout::build(&source, &doc);
        let elapsed = started.elapsed();
        samples.push(elapsed.as_secs_f64() * 1000.0);
        let visible = layout.visible_rows(0.0, 720.0);
        assert!(visible.end - visible.start < 120);
    }
    samples.sort_by(f64::total_cmp);
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    let median = samples[samples.len() / 2];
    println!(
        "wysiwyg_edit_1mb: samples={} median_ms={median:.3} p95_ms={p95:.3}",
        samples.len()
    );
    assert!(
        p95 < 100.0,
        "1 MB WYSIWYG rebuild p95 exceeded 100 ms: {p95:.3} ms"
    );
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn edit_1mb_wrapped() {
    // Inactive rows treat hidden Markdown markers as zero-width since W2's
    // dynamic marker wrap; 600 px no longer forces a wrap on this fixture.
    // 360 px keeps the benchmark exercising the wrapped layout path.
    const WRAP_WIDTH: f32 = 360.0;
    let mut source = sample_markdown();
    let doc = markdown::parse(&source);
    let layout = WysiwygLayout::build_with_font_wrap(
        &source,
        &doc,
        1.0,
        FontMetrics::default(),
        Some(WRAP_WIDTH),
    );
    assert!(layout.visual_line_count() > layout.row_count());

    let mut samples = Vec::with_capacity(SAMPLES);
    for index in 0..SAMPLES {
        let mut position = source.len() / 2 + index;
        while !source.is_char_boundary(position) {
            position += 1;
        }
        source.insert(position, 'x');
        let started = Instant::now();
        let doc = markdown::parse(&source);
        let layout = WysiwygLayout::build_with_font_wrap(
            &source,
            &doc,
            1.0,
            FontMetrics::default(),
            Some(WRAP_WIDTH),
        );
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
        assert!(layout.visual_line_count() >= layout.row_count());
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    println!(
        "wysiwyg_edit_1mb_wrapped: samples={} median_ms={median:.3} p95_ms={p95:.3}",
        samples.len()
    );
    // This is a full parse + wrapped rebuild, not the per-key incremental
    // path. W2-AC7's 50 ms target is evaluated over the 100 samples above;
    // the 100 ms guard here only protects against pathological regressions.
    assert!(
        p95 < 100.0,
        "wrapped 1 MB WYSIWYG rebuild p95 exceeded 100 ms: {p95:.3} ms"
    );
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn edit_1mb_incremental_layout() {
    let mut source = sample_markdown();
    let doc = markdown::parse(&source);
    let mut layout = WysiwygLayout::build(&source, &doc);
    let mut samples = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let position = editable_insert_position(&layout);
        let started = Instant::now();
        let edit = layout
            .apply_local_edit(position..position, "x")
            .expect("plain text insert");
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(edit.byte_delta, 1);
        source.insert(position, 'x');
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    println!(
        "wysiwyg_edit_1mb_incremental: samples={} median_ms={median:.3} p95_ms={p95:.3} rows={}",
        samples.len(),
        layout.row_count()
    );
    assert!(
        p95 < 5.0,
        "1 MB incremental WYSIWYG layout p95 exceeded 5 ms: {p95:.3} ms"
    );
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn source_1mb_build_and_incremental_edit() {
    let mut source = sample_markdown();
    let started = Instant::now();
    let mut layout = WysiwygLayout::build_source(&source, 1.0, FontMetrics::default(), None);
    let build_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!(
        "source_initial_1mb: bytes={} rows={} build_ms={build_ms:.3}",
        source.len(),
        layout.row_count()
    );
    assert!(layout.row_count() > 1000);

    let mut samples = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let position = editable_insert_position(&layout);
        let started = Instant::now();
        let edit = layout
            .apply_local_edit(position..position, "x")
            .expect("plain source text insert");
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(edit.byte_delta, 1);
        source.insert(position, 'x');
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    println!(
        "source_edit_1mb_incremental: samples={} median_ms={median:.3} p95_ms={p95:.3} rows={}",
        samples.len(),
        layout.row_count()
    );
    assert!(
        p95 < 5.0,
        "1 MB incremental Source layout p95 exceeded 5 ms: {p95:.3} ms"
    );
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn edit_10mb_incremental_layout() {
    let mut source = sample_10mb();
    let doc = markdown::parse(&source);
    let mut layout = WysiwygLayout::build(&source, &doc);
    let mut samples = Vec::with_capacity(8);
    for _ in 0..8 {
        let position = editable_insert_position(&layout);
        let started = Instant::now();
        let edit = layout
            .apply_local_edit(position..position, "x")
            .expect("plain text insert");
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(edit.byte_delta, 1);
        source.insert(position, 'x');
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    println!(
        "wysiwyg_edit_10mb_incremental: samples={} median_ms={median:.3} p95_ms={p95:.3} rows={}",
        samples.len(),
        layout.row_count()
    );
    assert!(
        p95 < 32.0,
        "10 MB incremental WYSIWYG layout p95 exceeded 32 ms: {p95:.3} ms"
    );
}

fn editable_insert_position(layout: &WysiwygLayout) -> usize {
    let middle = layout.row_count() / 2;
    layout
        .rows
        .iter()
        .skip(middle)
        .chain(layout.rows.iter().take(middle))
        .find_map(|row| {
            if row.readonly || row.text.trim().is_empty() {
                return None;
            }
            row.spans.iter().find_map(|span| {
                if span.marker {
                    return None;
                }
                let text = row.text.get(span.range.clone())?;
                let local = text.char_indices().nth(1)?.0;
                (local < text.len()).then_some(row.source_start() + span.range.start + local)
            })
        })
        .expect("benchmark source has a plain text span")
}

fn sample_10mb() -> String {
    const TARGET: usize = 10 * 1024 * 1024;
    let mut source = String::with_capacity(TARGET + 1024);
    let mut index = 0usize;
    while source.len() < TARGET {
        let _ = write!(
            source,
            "# 标题 {index}\n\n\
             这是第 {index} 段，包含 **粗体**、*斜体*、`代码` 与 [链接](https://example.com/{index})。\n\
             Long English words keep the one-line layout path exercised.\n\n\
             > 引用 {index}\n\n\
             - 项目一\n- 项目二\n  - 嵌套项目\n\n"
        );
        index += 1;
    }
    source
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn rewrap_1mb() {
    const WRAP_A: f32 = 420.0;
    const WRAP_B: f32 = 380.0;
    let source = sample_markdown();
    let doc = markdown::parse(&source);
    let mut layout = WysiwygLayout::build_with_font_wrap(
        &source,
        &doc,
        1.0,
        FontMetrics::default(),
        Some(WRAP_A),
    );
    let mut samples = Vec::with_capacity(SAMPLES);
    for index in 0..SAMPLES {
        let width = if index % 2 == 0 { WRAP_B } else { WRAP_A };
        let started = Instant::now();
        assert!(layout.rewrap(Some(width)));
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    println!(
        "wysiwyg_rewrap_1mb: samples={} median_ms={median:.3} p95_ms={p95:.3} visual_lines={}",
        samples.len(),
        layout.visual_line_count()
    );
    assert!(p95 < 50.0, "1 MB rewrap p95 exceeded 50 ms: {p95:.3} ms");
}

/// 1 MB sample for W5: footnotes, reference definitions and raw HTML blocks.
fn sample_footnote_html() -> String {
    let mut source = String::with_capacity(TARGET_BYTES + 1024);
    let mut index = 0usize;
    while source.len() < TARGET_BYTES {
        let _ = write!(
            source,
            "# 标题 {index}\n\n\
             正文引用[^n{index}] 与 [链接][r{index}]，还有 **粗体** 和 `代码`。\n\n\
             <div class=\"note-{index}\">HTML 行 {index}，<span>内联</span>。</div>\n\n\
             [^n{index}]: 脚注正文 {index}，续行仍可编辑。\n\n\
             [r{index}]: https://example.com/{index}\n\n"
        );
        index += 1;
    }
    source
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn rewrap_1mb_footnotes_and_html() {
    const WRAP_A: f32 = 420.0;
    const WRAP_B: f32 = 380.0;
    let source = sample_footnote_html();
    let doc = markdown::parse(&source);
    assert!(
        doc.reference_definitions().len() > 100,
        "fixture must contain link definitions"
    );
    let mut layout = WysiwygLayout::build_with_font_wrap(
        &source,
        &doc,
        1.0,
        FontMetrics::default(),
        Some(WRAP_A),
    );
    assert!(
        layout.rows.iter().any(|row| row.footnote.is_some()),
        "fixture must contain footnote definitions"
    );
    let mut samples = Vec::with_capacity(SAMPLES);
    for index in 0..SAMPLES {
        let width = if index % 2 == 0 { WRAP_B } else { WRAP_A };
        let started = Instant::now();
        assert!(layout.rewrap(Some(width)));
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    println!(
        "w5_rewrap_1mb_footnotes_html: samples={} median_ms={median:.3} p95_ms={p95:.3} visual_lines={}",
        samples.len(),
        layout.visual_line_count()
    );
    assert!(p95 < 50.0, "W5 1 MB rewrap p95 exceeded 50 ms: {p95:.3} ms");
}

fn plain_paragraph_position(layout: &WysiwygLayout) -> usize {
    layout
        .rows
        .iter()
        .find_map(|row| {
            if row.kind != RowKind::Paragraph
                || row.quote_depth != 0
                || row.list_depth != 0
                || row.readonly
                || row.table.is_some()
                || row.spans.len() != 1
                || row.spans[0].marker
                || row.spans[0].range != (0..row.text.len())
                || row.text.len() < 8
            {
                return None;
            }
            row.text[..4]
                .char_indices()
                .last()
                .map(|(_, _)| row.source_start() + 4)
        })
        .expect("benchmark source has a plain paragraph")
}

fn table_sample(mut source: String) -> (String, usize) {
    if !source.ends_with('\n') {
        source.push('\n');
    }
    source.push('\n');
    source.push_str("| A | B |\n| --- | --- |\n| a | b |\n");
    let at = source.find("| a |").unwrap() + 2;
    (source, at)
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn local_table_edit_1mb() {
    let (source, at) = table_sample(sample_markdown());
    let doc = markdown::parse(&source);
    let mut times = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let mut layout = WysiwygLayout::build(&source, &doc);
        let started = Instant::now();
        let edit = layout
            .apply_local_edit(at..at, "X")
            .expect("table cell local edit");
        assert!(edit.table_rows.is_some());
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    let median = times[times.len() / 2];
    let p95 = times[(times.len() * 95 / 100).min(times.len() - 1)];
    println!(
        "wysiwyg_local_table_edit_1mb: samples={} median_ms={median:.3} p95_ms={p95:.3}",
        times.len()
    );
    assert!(
        p95 < 10.0,
        "1 MB table cell edit p95 exceeded 10 ms: {p95:.3} ms"
    );
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn local_enter_1mb() {
    let mut times = Vec::with_capacity(SAMPLES);
    let source = sample_markdown();
    let doc = markdown::parse(&source);
    let at = plain_paragraph_position(&WysiwygLayout::build(&source, &doc));
    for _ in 0..SAMPLES {
        let mut layout = WysiwygLayout::build(&source, &doc);
        let started = Instant::now();
        layout
            .apply_local_edit(at..at, "\n")
            .expect("plain paragraph Enter");
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    let median = times[times.len() / 2];
    let p95 = times[(times.len() * 95 / 100).min(times.len() - 1)];
    println!(
        "wysiwyg_local_enter_1mb: samples={} median_ms={median:.3} p95_ms={p95:.3}",
        times.len()
    );
    assert!(
        p95 < 10.0,
        "1 MB local Enter p95 exceeded 10 ms: {p95:.3} ms"
    );
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn local_selection_replace_1mb() {
    let source = sample_markdown();
    let doc = markdown::parse(&source);
    let at = plain_paragraph_position(&WysiwygLayout::build(&source, &doc));
    let mut times = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let mut layout = WysiwygLayout::build(&source, &doc);
        let started = Instant::now();
        layout
            .apply_local_edit(at..at + 2, "XY")
            .expect("plain selection replace");
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    let median = times[times.len() / 2];
    let p95 = times[(times.len() * 95 / 100).min(times.len() - 1)];
    println!(
        "wysiwyg_local_selection_replace_1mb: samples={} median_ms={median:.3} p95_ms={p95:.3}",
        times.len()
    );
    assert!(
        p95 < 5.0,
        "1 MB selection replace p95 exceeded 5 ms: {p95:.3} ms"
    );
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn local_table_edit_10mb() {
    let (source, at) = table_sample(sample_10mb());
    let doc = markdown::parse(&source);
    let mut times = Vec::with_capacity(6);
    for _ in 0..6 {
        let mut layout = WysiwygLayout::build(&source, &doc);
        let started = Instant::now();
        layout
            .apply_local_edit(at..at, "X")
            .expect("10 MB table cell local edit");
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    let median = times[times.len() / 2];
    let p95 = times[(times.len() * 95 / 100).min(times.len() - 1)];
    println!(
        "wysiwyg_local_table_edit_10mb: samples={} median_ms={median:.3} p95_ms={p95:.3}",
        times.len()
    );
    assert!(
        p95 < 50.0,
        "10 MB table cell edit p95 exceeded 50 ms: {p95:.3} ms"
    );
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn local_enter_10mb() {
    let source = sample_10mb();
    let doc = markdown::parse(&source);
    let at = plain_paragraph_position(&WysiwygLayout::build(&source, &doc));
    let mut times = Vec::with_capacity(6);
    for _ in 0..6 {
        let mut layout = WysiwygLayout::build(&source, &doc);
        let started = Instant::now();
        layout
            .apply_local_edit(at..at, "\n")
            .expect("10 MB plain paragraph Enter");
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    let median = times[times.len() / 2];
    let p95 = times[(times.len() * 95 / 100).min(times.len() - 1)];
    println!(
        "wysiwyg_local_enter_10mb: samples={} median_ms={median:.3} p95_ms={p95:.3}",
        times.len()
    );
    assert!(
        p95 < 3.0,
        "10 MB local Enter p95 exceeded 3 ms: {p95:.3} ms"
    );
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn rewrap_10mb() {
    const WRAP_A: f32 = 1100.0;
    const WRAP_B: f32 = 1050.0;
    let source = sample_10mb();
    let doc = markdown::parse(&source);
    let mut layout = WysiwygLayout::build_with_font_wrap(
        &source,
        &doc,
        1.0,
        FontMetrics::default(),
        Some(WRAP_A),
    );
    let mut samples = Vec::with_capacity(6);
    for index in 0..6 {
        let width = if index % 2 == 0 { WRAP_B } else { WRAP_A };
        let started = Instant::now();
        assert!(layout.rewrap(Some(width)));
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    println!(
        "wysiwyg_rewrap_10mb: samples={} median_ms={median:.3} p95_ms={p95:.3} visual_lines={}",
        samples.len(),
        layout.visual_line_count()
    );
    assert!(p95 < 1000.0, "10 MB rewrap p95 exceeded 1 s: {p95:.3} ms");
}

/// Position inside a styled top-level paragraph near the document middle.
///
/// The block-level incremental path handles a Markdown marker inserted there:
/// the single-row fast path rejects `*` because it changes inline syntax, and
/// only the touched paragraph window is re-parsed instead of the document.
fn structural_paragraph_position(layout: &WysiwygLayout) -> usize {
    let middle = layout.row_count() / 2;
    let row = layout
        .rows
        .iter()
        .skip(middle)
        .chain(layout.rows.iter().take(middle))
        .find(|row| {
            row.kind == RowKind::Paragraph
                && row.quote_depth == 0
                && row.list_depth == 0
                && !row.readonly
                && row.table.is_none()
                && row.text.contains("包含")
        })
        .expect("benchmark source has a styled paragraph");
    let offset = row.text.find("包含").expect("paragraph marker");
    row.source_start() + offset
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn structural_edit_1mb() {
    let source = sample_markdown();
    let doc = markdown::parse(&source);
    let mut layout = WysiwygLayout::build(&source, &doc);
    let at = structural_paragraph_position(&layout);
    let mut samples = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let started = Instant::now();
        let edit = layout
            .apply_local_edit(at..at, "*")
            .expect("structural paragraph edit stays incremental");
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(edit.byte_delta, 1);
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    println!(
        "wysiwyg_structural_edit_1mb: samples={} median_ms={median:.3} p95_ms={p95:.3} rows={}",
        samples.len(),
        layout.row_count()
    );
    assert!(
        p95 < 5.0,
        "1 MB structural WYSIWYG edit p95 exceeded 5 ms: {p95:.3} ms"
    );
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn structural_edit_10mb() {
    let source = sample_10mb();
    let doc = markdown::parse(&source);
    let mut layout = WysiwygLayout::build(&source, &doc);
    let at = structural_paragraph_position(&layout);
    let mut samples = Vec::with_capacity(8);
    for _ in 0..8 {
        let started = Instant::now();
        let edit = layout
            .apply_local_edit(at..at, "*")
            .expect("10 MB structural paragraph edit stays incremental");
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(edit.byte_delta, 1);
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    println!(
        "wysiwyg_structural_edit_10mb: samples={} median_ms={median:.3} p95_ms={p95:.3} rows={}",
        samples.len(),
        layout.row_count()
    );
    assert!(
        p95 < 5.0,
        "10 MB structural WYSIWYG edit p95 exceeded 5 ms: {p95:.3} ms"
    );
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn undo_block_edit_10mb() {
    let source = sample_10mb();
    let doc = markdown::parse(&source);
    let mut layout = WysiwygLayout::build(&source, &doc);
    let mut cache = AnalysisCache::from_doc(&doc);
    let at = structural_paragraph_position(&layout);
    let mut samples = Vec::with_capacity(8);
    for index in 0..8 {
        let position = at;
        let edit_window = layout
            .analysis_edit_window(&(position..position), "*")
            .unwrap_or_else(|| {
                let row = &layout.rows[layout.row_for_offset(position)];
                panic!(
                    "edit analysis window iter={index} pos={position} row={:?} text={:?} len={}",
                    row.kind,
                    row.text,
                    layout.row_count()
                )
            });
        layout
            .apply_local_edit(position..position, "*")
            .expect("block edit applies incrementally");
        let edit_doc = markdown::parse(&edit_window.new_source);
        assert!(cache.apply_window(
            edit_window.start,
            edit_window.old_len,
            &edit_window.new_source,
            &edit_doc
        ));
        let undo_window = layout
            .analysis_edit_window(&(position..position + 1), "")
            .expect("undo analysis window");
        let started = Instant::now();
        layout
            .apply_local_edit(position..position + 1, "")
            .expect("undo applies incrementally");
        let undo_doc = markdown::parse(&undo_window.new_source);
        assert!(cache.apply_window(
            undo_window.start,
            undo_window.old_len,
            &undo_window.new_source,
            &undo_doc
        ));
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    println!(
        "wysiwyg_undo_block_10mb: samples={} median_ms={median:.3} p95_ms={p95:.3}",
        samples.len()
    );
    assert!(
        p95 < 5.0,
        "10 MB single-block undo p95 exceeded 5 ms: {p95:.3} ms"
    );
    assert_eq!(
        cache.analysis(),
        chainnote::core::analysis::analyze_source(&source)
    );
}

fn container_position(layout: &WysiwygLayout) -> usize {
    let middle = layout.row_count() / 2;
    let row = layout
        .rows
        .iter()
        .skip(middle)
        .chain(layout.rows.iter().take(middle))
        .find(|row| row.text.starts_with("- ") && row.list_depth > 0 && row.table.is_none())
        .expect("benchmark source has a list item near the middle");
    row.source_start() + 2
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn structural_container_edit_10mb() {
    let source = sample_10mb();
    let doc = markdown::parse(&source);
    let mut layout = WysiwygLayout::build(&source, &doc);
    let at = container_position(&layout);
    let mut samples = Vec::with_capacity(8);
    for _ in 0..8 {
        let started = Instant::now();
        let edit = layout
            .apply_local_edit(at..at, "*")
            .expect("10 MB list structure edit stays incremental");
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(edit.byte_delta, 1);
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    println!(
        "wysiwyg_structural_container_edit_10mb: samples={} median_ms={median:.3} p95_ms={p95:.3}",
        samples.len()
    );
    assert!(
        p95 < 10.0,
        "10 MB container structure edit p95 exceeded 10 ms: {p95:.3} ms"
    );
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn structural_table_edit_10mb() {
    let source = table_sample(sample_10mb()).0;
    let doc = markdown::parse(&source);
    let mut layout = WysiwygLayout::build(&source, &doc);
    let header = source
        .rfind("| A | B |")
        .map(|index| index + 2)
        .expect("benchmark table header");
    let mut samples = Vec::with_capacity(8);
    for _ in 0..8 {
        let started = Instant::now();
        let edit = layout
            .apply_local_edit(header..header, "*")
            .expect("10 MB table structure edit stays incremental");
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(edit.byte_delta, 1);
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    println!(
        "wysiwyg_structural_table_edit_10mb: samples={} median_ms={median:.3} p95_ms={p95:.3}",
        samples.len()
    );
    assert!(
        p95 < 10.0,
        "10 MB table structure edit p95 exceeded 10 ms: {p95:.3} ms"
    );
}

/// One very long paragraph without spaces long enough to wrap into 20k+ lines.
fn long_wrapped_paragraph(target_bytes: usize) -> String {
    let mut source = String::with_capacity(target_bytes + 8);
    while source.len() < target_bytes {
        source.push_str("word ");
    }
    source
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn selection_geometry_on_long_wrapped_row_stays_bounded() {
    let source = long_wrapped_paragraph(2_306_972);
    let doc = markdown::parse(&source);
    let layout = WysiwygLayout::build_with_font_wrap(
        &source,
        &doc,
        1.0,
        FontMetrics::default(),
        Some(1000.0),
    );
    let row = layout.row(0);
    let line_count = row.line_count();
    assert!(line_count > 10_000, "expected a wrapped row: {line_count}");
    let selection = 0..source.len();

    let started = Instant::now();
    let segments = layout.selection_segments_for_row_visible_with_syntax(0, &selection, &[], &[]);
    let full_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(segments.len(), line_count);

    let started = Instant::now();
    for line in 0..64usize {
        let line = line_count - 1 - line;
        let expected = segments
            .iter()
            .find(|segment| segment.line == line)
            .copied();
        assert_eq!(
            layout.selection_segment_for_line_visible_with_syntax(0, line, &selection, &[], &[],),
            expected,
            "line {line}"
        );
    }
    let lines_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!(
        "wysiwyg_selection_geometry_long_row: lines={line_count} full_ms={full_ms:.3} 64_lines_ms={lines_ms:.3}"
    );
    assert!(
        full_ms < 500.0,
        "long-row selection geometry must not be quadratic: {full_ms:.3} ms"
    );
    assert!(
        lines_ms < 25.0,
        "single-line selection geometry must stay local: {lines_ms:.3} ms"
    );
}
