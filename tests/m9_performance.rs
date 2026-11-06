//! M9 release benchmarks: 10 MB open, 20k-line layout, multi-tab memory.
//!
//! Run with:
//! `cargo test --release --test m9_performance -- --ignored --nocapture`

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use chainnote::app::editor_controller::EditorController;
use chainnote::core::document::Document;
use chainnote::core::markdown;
use chainnote::core::wysiwyg::{FontMetrics, WysiwygLayout};

/// Reference editor viewport used by the wrapped Wysiwyg path.
const WRAP_WIDTH: f32 = 1100.0;

fn sample_markdown(target_bytes: usize) -> String {
    let mut source = String::with_capacity(target_bytes + 1024);
    let mut index = 0usize;
    while source.len() < target_bytes {
        let _ = write!(
            source,
            "## 标题 {index}\n\n\
             第 {index} 段，包含 **粗体**、*斜体* 与 `代码`。\n\
             Long English text keeps the line layout exercised for scrolling.\n\n\
             - 项目一\n- 项目二\n\n\
             > 引用 {index}\n\n"
        );
        index += 1;
    }
    source
}

fn sample_line_document(lines: usize) -> String {
    let mut source = String::with_capacity(lines * 48);
    for index in 0..lines {
        let _ = writeln!(source, "line {index}: plain text with **bold** and `code`");
    }
    source
}

#[cfg(target_os = "windows")]
fn working_set_bytes() -> Option<usize> {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
    };
    (ok != 0).then_some(counters.WorkingSetSize)
}

#[cfg(not(target_os = "windows"))]
fn working_set_bytes() -> Option<usize> {
    None
}

/// Run `measure` while a background thread samples the process working set.
fn sample_peak_during<T>(measure: impl FnOnce() -> T) -> (T, Option<usize>) {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    let done = Arc::new(AtomicBool::new(false));
    let peak = Arc::new(AtomicUsize::new(0));
    let (done_thread, peak_thread) = (done.clone(), peak.clone());
    let sampler = std::thread::spawn(move || {
        while !done_thread.load(Ordering::Relaxed) {
            if let Some(current) = working_set_bytes() {
                peak_thread.fetch_max(current, Ordering::Relaxed);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    let result = measure();
    done.store(true, Ordering::Relaxed);
    let _ = sampler.join();
    let peak = peak.load(Ordering::Relaxed);
    (result, (peak > 0).then_some(peak))
}

fn print_memory(label: &str, before: Option<usize>, after: Option<usize>) {
    if let (Some(before), Some(after)) = (before, after) {
        println!(
            "{label}: working_set_before_mb={:.1} after_mb={:.1} delta_mb={:.1}",
            before as f64 / (1024.0 * 1024.0),
            after as f64 / (1024.0 * 1024.0),
            after.saturating_sub(before) as f64 / (1024.0 * 1024.0)
        );
    }
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn open_10mb_release() {
    const TARGET: usize = 10 * 1024 * 1024;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("large-10mb.md");
    let source = sample_markdown(TARGET);
    std::fs::write(&path, &source).unwrap();
    assert!(source.len() >= TARGET);
    drop(source);

    let before = working_set_bytes();
    let started = Instant::now();
    let loaded = chainnote::app::file_service::read(&path).unwrap();
    let read_done = started.elapsed();
    let parse_started = Instant::now();
    let doc = markdown::parse(&loaded.text);
    let parse_done = parse_started.elapsed();
    let parse_ws = working_set_bytes();
    let layout_started = Instant::now();
    // Match the UI path: the parsed document is released once block/inline
    // spans have been collected, before rows are materialized.
    let (layout, peak) = sample_peak_during(|| {
        WysiwygLayout::build_owned_with_font_wrap(
            &loaded.text,
            doc,
            1.0,
            FontMetrics::default(),
            Some(WRAP_WIDTH),
        )
    });
    let layout_done = layout_started.elapsed();
    let after = working_set_bytes();

    println!(
        "open_10mb: bytes={} rows={} read_ms={:.1} parse_ms={:.1} layout_ms={:.1} total_ms={:.1}",
        loaded.text.len(),
        layout.row_count(),
        read_done.as_secs_f64() * 1000.0,
        parse_done.as_secs_f64() * 1000.0,
        layout_done.as_secs_f64() * 1000.0,
        started.elapsed().as_secs_f64() * 1000.0
    );
    print_memory("open_10mb", before, after);
    if let Some(parse_ws) = parse_ws {
        println!(
            "open_10mb: working_set_after_parse_mb={:.1}",
            parse_ws as f64 / (1024.0 * 1024.0)
        );
    }
    if let Some(peak) = peak {
        println!(
            "open_10mb: working_set_peak_mb={:.1}",
            peak as f64 / (1024.0 * 1024.0)
        );
    }

    assert!(
        started.elapsed() < Duration::from_secs(3),
        "10 MB open exceeded 3 s: {:?}",
        started.elapsed()
    );
    if let Some(peak) = peak {
        assert!(
            peak <= 300 * 1024 * 1024,
            "10 MB working-set peak exceeded 300 MB: {:.1} MB",
            peak as f64 / (1024.0 * 1024.0)
        );
    }
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn twenty_thousand_lines_release() {
    const LINES: usize = 20_000;
    let source = sample_line_document(LINES);
    let doc = markdown::parse(&source);
    let before = working_set_bytes();
    let started = Instant::now();
    let layout = WysiwygLayout::build_with_font_wrap(
        &source,
        &doc,
        1.0,
        FontMetrics::default(),
        Some(WRAP_WIDTH),
    );
    let elapsed = started.elapsed();
    let after = working_set_bytes();
    println!(
        "twenty_thousand_lines: bytes={} rows={} layout_ms={:.1}",
        source.len(),
        layout.row_count(),
        elapsed.as_secs_f64() * 1000.0
    );
    print_memory("twenty_thousand_lines", before, after);
    assert_eq!(layout.row_count(), LINES + 1);
    assert!(
        elapsed < Duration::from_secs(2),
        "20k-line layout exceeded 2 s: {elapsed:?}"
    );
    if let Some(after) = after {
        assert!(
            after <= 200 * 1024 * 1024,
            "20k-line working set exceeded 200 MB: {:.1} MB",
            after as f64 / (1024.0 * 1024.0)
        );
    }
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn ten_tabs_1mb_release() {
    const TABS: usize = 10;
    const TARGET: usize = 1024 * 1024;
    let source = sample_markdown(TARGET);
    assert!(source.len() >= TARGET);

    let before = working_set_bytes();
    let started = Instant::now();
    let tabs: Vec<EditorController> = (0..TABS)
        .map(|_| EditorController::from_document(Document::from_text(source.clone())))
        .collect();
    let elapsed = started.elapsed();
    let after = working_set_bytes();
    println!(
        "ten_tabs_1mb: tabs={TABS} each_bytes={} create_ms={:.1}",
        source.len(),
        elapsed.as_secs_f64() * 1000.0
    );
    print_memory("ten_tabs_1mb", before, after);
    assert_eq!(tabs.len(), TABS);
    if let Some(after) = after {
        assert!(
            after <= 600 * 1024 * 1024,
            "10 x 1 MB tabs working set exceeded 600 MB: {:.1} MB",
            after as f64 / (1024.0 * 1024.0)
        );
    }
}

#[test]
#[ignore = "manual release benchmark; not part of the default gate"]
fn one_megabyte_parse_release() {
    const TARGET: usize = 1024 * 1024;
    let source = sample_markdown(TARGET);
    let started = Instant::now();
    let doc = markdown::parse(&source);
    let parse = started.elapsed();
    let layout_started = Instant::now();
    let layout = WysiwygLayout::build(&source, &doc);
    let layout_elapsed = layout_started.elapsed();
    println!(
        "one_megabyte: parse_ms={:.1} layout_ms={:.1} rows={}",
        parse.as_secs_f64() * 1000.0,
        layout_elapsed.as_secs_f64() * 1000.0,
        layout.row_count()
    );
    assert!(
        parse < Duration::from_millis(300),
        "1 MB parse exceeded 300 ms"
    );
}
