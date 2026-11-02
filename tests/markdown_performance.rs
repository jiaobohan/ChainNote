//! M5 performance probe (release): 1 MB Markdown parse.
//!
//! Run with:
//! `cargo test --release --test markdown_performance -- --ignored --nocapture`

use std::fmt::Write as _;
use std::time::Instant;

use chainnote::core::markdown::parse;

const TARGET_BYTES: usize = 1_048_576;

fn sample_markdown() -> String {
    let mut source = String::with_capacity(TARGET_BYTES + 512);
    let mut index = 0usize;
    while source.len() < TARGET_BYTES {
        let _ = write!(
            source,
            "# 标题 {index}\n\n\
             这是第 {index} 段，包含 **粗体**、*斜体*、`代码` 与 [链接](https://example.com/{index})。\n\
             Long English words keep the line wrapping path exercised.\n\n\
             - 项目一\n- 项目二\n  - 嵌套项目\n\n\
             | 列一 | 列二 |\n| --- | ---: |\n| {index} | 值 |\n\n\
             ```rust\nfn sample_{index}() {{ println!(\"ok\"); }}\n```\n\n"
        );
        index += 1;
    }
    source
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn parse_1mb() {
    let source = sample_markdown();
    let start = Instant::now();
    let doc = parse(&source);
    let elapsed = start.elapsed();
    println!(
        "markdown_parse_1mb: bytes={} blocks={} elapsed_ms={:.3}",
        source.len(),
        doc.block_count(),
        elapsed.as_secs_f64() * 1000.0
    );
    assert!(doc.source_len >= TARGET_BYTES);
    assert!(doc.block_count() > 1000);
    assert!(
        elapsed.as_millis() < 300,
        "1 MB parse exceeded 300 ms: {elapsed:?}"
    );
}
