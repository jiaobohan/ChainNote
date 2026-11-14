//! Diagnostic allocation probe for M9 memory work.
//! Not part of the product; run with:
//! `cargo run --release --example m9_memprobe`

use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use chainnote::core::markdown;
use chainnote::core::wysiwyg::{Row, StyleSpan, WysiwygLayout};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max(live, Ordering::Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new_pointer = unsafe { System.realloc(pointer, layout, new_size) };
        if !new_pointer.is_null() {
            if new_size >= layout.size() {
                let live = LIVE.fetch_add(new_size - layout.size(), Ordering::Relaxed)
                    + (new_size - layout.size());
                PEAK.fetch_max(live, Ordering::Relaxed);
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        new_pointer
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn live_mb() -> f64 {
    LIVE.load(Ordering::Relaxed) as f64 / (1024.0 * 1024.0)
}

fn peak_mb() -> f64 {
    PEAK.load(Ordering::Relaxed) as f64 / (1024.0 * 1024.0)
}

fn sample(target: usize) -> String {
    let mut source = String::with_capacity(target + 1024);
    let mut index = 0usize;
    while source.len() < target {
        let _ = write!(
            source,
            "## 标题 {index}\n\n第 {index} 段，包含 **粗体**、*斜体* 与 `代码`。\nLong English text keeps the line layout exercised for scrolling.\n\n- 项目一\n- 项目二\n\n> 引用 {index}\n\n"
        );
        index += 1;
    }
    source
}

fn main() {
    let source = sample(10 * 1024 * 1024);
    println!(
        "after source: live={:.1} MB (Block={} StyledRun={} Range={})",
        live_mb(),
        std::mem::size_of::<chainnote::core::markdown::Block>(),
        std::mem::size_of::<chainnote::core::markdown::StyledRun>(),
        std::mem::size_of::<std::ops::Range<usize>>()
    );
    let started = Instant::now();
    let doc = markdown::parse(&source);
    println!(
        "after parse: live={:.1} MB peak={:.1} MB blocks={} ({:?})",
        live_mb(),
        peak_mb(),
        doc.block_count(),
        started.elapsed()
    );
    // The Wysiwyg bridge now computes outline/statistics from the same parsed
    // revision before handing the document to the layout builder. Mirror that
    // order so the probe reports the real rebuild peak.
    let started = Instant::now();
    let analysis = chainnote::core::analysis::analyze(&doc);
    println!(
        "after analyze: live={:.1} MB peak={:.1} MB headings={} words={} ({:?})",
        live_mb(),
        peak_mb(),
        analysis.outline.len(),
        analysis.stats.words,
        started.elapsed()
    );
    drop(analysis);
    PEAK.store(LIVE.load(Ordering::Relaxed), Ordering::Relaxed);
    let started = Instant::now();
    let layout = WysiwygLayout::build_owned(&source, doc);
    println!(
        "after layout: live={:.1} MB layout_peak={:.1} MB global_peak={:.1} MB rows={} ({:?})",
        live_mb(),
        peak_mb(),
        PEAK.load(Ordering::Relaxed) as f64 / (1024.0 * 1024.0),
        layout.row_count(),
        started.elapsed()
    );
    let span_bytes: usize = layout
        .rows
        .iter()
        .map(|row| row.spans.len() * std::mem::size_of::<StyleSpan>())
        .sum();
    let text_bytes: usize = layout.rows.iter().map(|row| row.text.capacity()).sum();
    println!(
        "row_struct={:.1} MB spans={:.1} MB text={:.1} MB (Row={} StyleSpan={})",
        layout.rows.len() as f64 * std::mem::size_of::<Row>() as f64 / (1024.0 * 1024.0),
        span_bytes as f64 / (1024.0 * 1024.0),
        text_bytes as f64 / (1024.0 * 1024.0),
        std::mem::size_of::<Row>(),
        std::mem::size_of::<StyleSpan>()
    );
    drop(layout);
    println!("after drop layout: live={:.1} MB", live_mb());
    drop(source);
    println!(
        "after drop source: live={:.1} MB peak={:.1} MB",
        live_mb(),
        peak_mb()
    );
}
