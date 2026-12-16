//! M1 round-trip fixture helper.
//!
//! Reads every valid fixture through the file service, writes it back with
//! `write_atomic`, and prints the resulting encoding metadata. The output
//! directory can then be inspected with `Format-Hex` (Windows) or `xxd`.
//!
//! Usage: cargo run --release --example roundtrip_fixtures -- <output-dir>

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use chainnote::app::file_service::{SaveContent, read, write_atomic};

fn main() -> Result<(), Box<dyn Error>> {
    let output = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/roundtrip-evidence"));
    fs::create_dir_all(&output)?;

    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("files");
    let names = [
        "empty.md",
        "lf.md",
        "crlf.md",
        "bom.md",
        "unicode.md",
        "no-newline.md",
        "mixed-endings.md",
        "lone-cr.md",
    ];

    for name in names {
        let source = fixtures.join(name);
        let content = read(&source)?;
        let target = output.join(name);
        write_atomic(
            &target,
            SaveContent {
                text: &content.text,
                line_ending: content.line_ending,
                has_bom: content.has_bom,
            },
        )?;

        let input_bytes = fs::read(&source)?;
        let output_bytes = fs::read(&target)?;
        println!(
            "{name}: input={} bytes, output={} bytes, line_ending={}, bom={}, mixed={}, identical={}",
            input_bytes.len(),
            output_bytes.len(),
            content.line_ending.label(),
            content.has_bom,
            content.mixed_line_endings,
            input_bytes == output_bytes
        );
    }

    println!("round-trip files written to {}", output.display());
    Ok(())
}
