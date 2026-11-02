use std::time::{Duration, Instant};

use chainnote::app::file_service::{self, SaveContent};
use chainnote::core::document::LineEnding;

#[test]
fn large_file_roundtrip() {
    let directory = tempfile::tempdir().unwrap();
    let target = directory.path().join("large-1mb.md");

    let mut text = String::with_capacity(1024 * 1024 + 128);
    let line = "0123456789abcdefghijklmnopqrstuvwxyz 中文 😀\n";
    while text.len() < 1024 * 1024 {
        text.push_str(line);
    }

    let started = Instant::now();
    file_service::write_atomic(
        &target,
        SaveContent {
            text: &text,
            line_ending: LineEnding::Lf,
            has_bom: false,
        },
    )
    .unwrap();
    let loaded = file_service::read(&target).unwrap();
    let elapsed = started.elapsed();

    assert_eq!(loaded.text.len(), text.len());
    assert_eq!(loaded.text, text);
    assert_eq!(loaded.line_ending, LineEnding::Lf);
    assert!(!loaded.has_bom);
    assert!(!loaded.mixed_line_endings);

    eprintln!(
        "large_file_roundtrip: {} bytes in {:?} (debug={})",
        text.len(),
        elapsed,
        cfg!(debug_assertions)
    );

    if !cfg!(debug_assertions) {
        assert!(
            elapsed < Duration::from_millis(500),
            "1 MB round trip took {elapsed:?} in release mode (limit: 500 ms)"
        );
    }
}
