//! M5.5 WYSIWYG prototype performance probe (release).
//!
//! Run with:
//! `cargo test --release --test wysiwyg_performance -- --ignored --nocapture`

use std::fmt::Write as _;
use std::time::Instant;

use chainnote::core::markdown;
use chainnote::core::wysiwyg::{FontMetrics, WysiwygLayout};

const TARGET_BYTES: usize = 1_048_576;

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

    let mut samples = Vec::with_capacity(16);
    for index in 0..16 {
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

    let mut samples = Vec::with_capacity(16);
    for index in 0..16 {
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
    // path. W2's dynamic marker wrap (link ranges and per-row masks) raised
    // this path from ~44 ms to ~70 ms on the 1 MB fixture; keep a 100 ms guard
    // so the benchmark stays meaningful without redefining the M9
    // key-to-screen target.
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
    let mut samples = Vec::with_capacity(16);
    for _ in 0..16 {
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

    let mut samples = Vec::with_capacity(16);
    for _ in 0..16 {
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
                (local < text.len()).then_some(row.source_start + span.range.start + local)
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
    let mut samples = Vec::with_capacity(16);
    for index in 0..16 {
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
