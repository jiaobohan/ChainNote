//! M7 performance probe (release): outline + word statistics on 1 MB.
//!
//! Run with:
//! `cargo test --release --test m7_performance -- --ignored --nocapture`

use std::fmt::Write as _;
use std::time::Instant;

use chainnote::core::analysis::analyze_source;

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
