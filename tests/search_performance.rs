use std::time::{Duration, Instant};

use chainnote::core::search::{SearchQuery, find_all};

#[test]
#[ignore = "performance check: run with --release -- --ignored --nocapture"]
fn search_1mb_under_200ms() {
    let mut text = String::with_capacity(1_100_000);
    let mut line = 0;
    while text.len() < 1_000_000 {
        text.push_str(&format!("line {line} with needle and marker\n"));
        line += 1;
    }

    let query = SearchQuery::new("needle", true, false);
    let started = Instant::now();
    let matches = find_all(&text, &query);
    let elapsed = started.elapsed();

    println!(
        "search_1mb: bytes={} lines={} matches={} elapsed_ms={:.3}",
        text.len(),
        line,
        matches.len(),
        elapsed.as_secs_f64() * 1000.0
    );
    assert!(!matches.is_empty());
    assert!(
        elapsed < Duration::from_millis(200),
        "1 MB search took {elapsed:?}, expected < 200 ms"
    );
}
