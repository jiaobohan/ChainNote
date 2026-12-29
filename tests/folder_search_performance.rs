use std::time::{Duration, Instant};

use chainnote::app::folder_search::{
    FolderSearchConfig, FolderSearchEvent, FolderSearchStats, search_folder,
};
use chainnote::core::search::SearchQuery;

/// Release-mode baseline for a 10 MB folder with one match near the end of
/// every file. The cap is never reached, so the whole fixture is scanned.
/// Run with: cargo test --release --test folder_search_performance -- --ignored --nocapture
#[test]
#[ignore = "performance check: run with --release -- --ignored --nocapture"]
fn folder_search_10mb_stays_fast() {
    let directory = tempfile::tempdir().unwrap();
    let file_count = 20;
    let mut content = String::with_capacity(520_000);
    let mut line = 0;
    while content.len() < 512 * 1024 {
        content.push_str(&format!("line {line} filler text for folder search\n"));
        line += 1;
    }
    content.push_str("needle\n");
    for index in 0..file_count {
        std::fs::write(directory.path().join(format!("file{index}.md")), &content).unwrap();
    }
    let query = SearchQuery::new("needle", true, false);
    let config = FolderSearchConfig::default();
    let mut samples = Vec::new();
    let mut total_matches = 0;
    for _ in 0..5 {
        let started = Instant::now();
        let mut matches = 0;
        let mut events = 0;
        let outcome = search_folder(
            directory.path(),
            &query,
            &[],
            &config,
            || false,
            |event| {
                if let FolderSearchEvent::File(file) = event {
                    events += 1;
                    matches += file.matches.len();
                }
            },
        );
        let elapsed = started.elapsed();
        assert_eq!(events, file_count);
        assert_eq!(matches, file_count);
        assert_eq!(
            outcome.stats,
            FolderSearchStats {
                scanned_files: file_count,
                matched_files: file_count,
                matches: file_count,
                ..FolderSearchStats::default()
            }
        );
        assert!(!outcome.truncated);
        assert!(!outcome.cancelled);
        total_matches = matches;
        samples.push(elapsed);
    }
    samples.sort();
    let median = samples[samples.len() / 2];
    let p95 = samples[4];
    let bytes: usize = file_count * content.len();
    println!(
        "folder_search_10mb: bytes={} files={} matches={} median_ms={:.3} p95_ms={:.3}",
        bytes,
        file_count,
        total_matches,
        median.as_secs_f64() * 1000.0,
        p95.as_secs_f64() * 1000.0
    );
    assert!(
        median < Duration::from_secs(1),
        "10 MB folder search median {median:?} exceeds 1 s"
    );
}
