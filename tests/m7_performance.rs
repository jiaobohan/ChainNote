//! M7 performance probe (release): outline + word statistics on 1 MB.
//!
//! Run with:
//! `cargo test --release --test m7_performance -- --ignored --nocapture`

use std::fmt::Write as _;
use std::time::Instant;

use chainnote::core::analysis::{AnalysisCache, analyze_source};
use chainnote::core::markdown;
use chainnote::core::wysiwyg::WysiwygLayout;

const TARGET_BYTES: usize = 1_048_576;

fn sample_markdown() -> String {
    let mut source = String::with_capacity(TARGET_BYTES + 1024);
    let mut index = 0usize;
    while source.len() < TARGET_BYTES {
        let _ = write!(
            source,
            "# 标题 {index}\n\n\
             这是第 {index} 段，包含 **粗体**、*斜体*、`代码` 与 [链接](https://example.com/{index})。\n\
             Long English words keep the word-boundary path exercised.\n\n\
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
fn analyze_1mb_outline_and_word_count() {
    let source = sample_markdown();
    assert!(source.len() >= TARGET_BYTES);

    let initial_started = Instant::now();
    let initial = analyze_source(&source);
    let initial_ms = initial_started.elapsed().as_secs_f64() * 1000.0;
    println!(
        "m7_analysis_initial_1mb: bytes={} headings={} words={} elapsed_ms={initial_ms:.3}",
        source.len(),
        initial.outline.len(),
        initial.stats.words
    );
    assert!(!initial.outline.is_empty());
    assert!(initial.stats.words > 0);

    let mut samples = Vec::with_capacity(12);
    for _ in 0..12 {
        let started = Instant::now();
        let result = analyze_source(&source);
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
        assert!(!result.outline.is_empty());
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[samples.len() / 2];
    let p95 = samples[(samples.len() * 95 / 100).min(samples.len() - 1)];
    println!(
        "m7_analysis_1mb: samples={} median_ms={median:.3} p95_ms={p95:.3}",
        samples.len()
    );
    assert!(
        p95 < 120.0,
        "1 MB outline/statistics p95 exceeded 120 ms: {p95:.3} ms"
    );
}

fn meta_position(layout: &WysiwygLayout) -> usize {
    let middle = layout.row_count() / 2;
    let row = layout
        .rows
        .iter()
        .skip(middle)
        .chain(layout.rows.iter().take(middle))
        .find(|row| row.text.contains("包含"))
        .expect("benchmark source has a styled paragraph");
    let offset = row.text.find("包含").expect("paragraph marker");
    row.source_start() + offset
}

fn incremental_analysis_bench(bytes: usize, samples: usize) {
    let mut source = if bytes >= 8 * 1024 * 1024 {
        sample_10mb()
    } else {
        sample_markdown()
    };
    let doc = markdown::parse(&source);
    let mut layout = WysiwygLayout::build(&source, &doc);
    let mut cache = AnalysisCache::from_doc(&doc);
    let at = meta_position(&layout);
    let mut times = Vec::with_capacity(samples);
    for index in 0..samples {
        let edit_at = at + index;
        let window = layout
            .analysis_edit_window(&(edit_at..edit_at), "*")
            .expect("analysis window");
        let mut edited = source.clone();
        edited.insert(edit_at, '*');
        layout
            .apply_local_edit(edit_at..edit_at, "*")
            .expect("layout local edit");
        let started = Instant::now();
        let window_doc = markdown::parse(&window.new_source);
        assert!(
            cache.apply_window(
                window.start,
                window.old_len,
                &window.new_source,
                &window_doc
            ),
            "incremental analysis window update"
        );
        let analysis = cache.analysis();
        times.push(started.elapsed().as_secs_f64() * 1000.0);
        assert!(!analysis.outline.is_empty());
        source = edited;
    }
    times.sort_by(f64::total_cmp);
    let median = times[times.len() / 2];
    let p95 = times[(times.len() * 95 / 100).min(times.len() - 1)];
    println!(
        "m7_incremental_analysis_{}mb: samples={} median_ms={median:.3} p95_ms={p95:.3} words={} outline={}",
        bytes / (1024 * 1024),
        times.len(),
        cache.analysis().stats.words,
        cache.analysis().outline.len()
    );
    assert!(
        p95 < 10.0,
        "incremental meta update p95 exceeded 10 ms: {p95:.3} ms"
    );
    // The final cache still matches a full analysis of the edited source.
    let expected = analyze_source(&source);
    assert_eq!(cache.analysis().stats.words, expected.stats.words);
    assert_eq!(cache.analysis().outline.len(), expected.outline.len());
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
             Long English words keep the word-boundary path exercised.\n\n\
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
fn incremental_analysis_1mb() {
    let source = sample_markdown();
    let doc = markdown::parse(&source);
    let cache = AnalysisCache::from_doc(&doc);
    assert_eq!(cache.analysis(), analyze_source(&source));
    incremental_analysis_bench(TARGET_BYTES, 20);
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn incremental_analysis_10mb() {
    incremental_analysis_bench(10 * 1024 * 1024, 8);
}
