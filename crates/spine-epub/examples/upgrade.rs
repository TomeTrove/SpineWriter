//! Imports an EPUB of any version, prints what changed, and writes it back out as EPUB 3.
//!
//! Usage: `cargo run -p spine-epub --example upgrade -- <input.epub> <output.epub>`

use spine_epub::{export_epub, import_epub};
use std::path::Path;
use std::process::exit;

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(input), Some(output)) = (args.next(), args.next()) else {
        eprintln!("usage: upgrade <input.epub> <output.epub>");
        exit(2);
    };

    let (project, report) = import_epub(Path::new(&input)).unwrap_or_else(|e| {
        eprintln!("cannot import {input}: {e}");
        exit(1);
    });
    println!("source: EPUB {}", report.source_version);
    for note in &report.notes {
        println!("note: {note}");
    }
    for warning in &report.warnings {
        println!("warning: {warning}");
    }

    export_epub(&project, Path::new(&output)).unwrap_or_else(|e| {
        eprintln!("cannot write {output}: {e}");
        exit(1);
    });
    println!("wrote {output}");
}
