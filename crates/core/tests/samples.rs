//! Checks against real drawings. Not run by default because the files can't be
//! committed; run with `PROCREATE_SAMPLES=samples cargo test -p procreate-toolbox-core -- --ignored`.

use std::path::PathBuf;

use image::imageops::{FilterType, resize};
use procreate::export::{ExportOptions, Format};
use procreate::{CompositeOptions, Document};

fn samples() -> Vec<PathBuf> {
    let Ok(dir) = std::env::var("PROCREATE_SAMPLES") else {
        panic!("set PROCREATE_SAMPLES to a directory of .procreate files");
    };
    // Cargo runs tests from the crate directory; resolve relative to the workspace too.
    let dir = PathBuf::from(&dir);
    let dir = if dir.is_dir() { dir } else { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(dir) };
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "procreate"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no .procreate files in {}", dir.display());
    files
}

/// Mean absolute difference per channel between the composite, downscaled, and
/// Procreate's own QuickLook thumbnail. Catches flipped tiles, wrong rotation
/// and broken blending.
#[test]
#[ignore]
fn composite_matches_thumbnail() {
    let mut failures = Vec::new();
    for path in samples() {
        let doc = Document::open(&path).unwrap();
        let Some(thumb) = doc.thumbnail().unwrap() else { continue };
        let img = doc.composite(&CompositeOptions::default()).unwrap();
        let small = resize(&img, thumb.width(), thumb.height(), FilterType::Triangle);
        let total: u64 = small.as_raw().iter().zip(thumb.as_raw()).map(|(a, b)| a.abs_diff(*b) as u64).sum();
        let mae = total as f64 / small.as_raw().len() as f64;
        println!("{:>6.2}  {} ({}x{} vs thumbnail {}x{})", mae, path.display(), img.width(), img.height(), thumb.width(), thumb.height());
        if mae > 3.0 {
            failures.push(format!("{}: {mae:.2}", path.display()));
        }
    }
    assert!(failures.is_empty(), "composites differ from thumbnails:\n{}", failures.join("\n"));
}

#[test]
#[ignore]
fn every_format_exports() {
    let dir = tempfile::tempdir().unwrap();
    for path in samples() {
        let doc = Document::open(&path).unwrap();
        doc.info().unwrap();
        for format in Format::ALL {
            let out = dir.path().join(format!("out.{}", format.extension()));
            doc.export(&out, format, &ExportOptions::default()).unwrap();
            assert!(std::fs::metadata(&out).unwrap().len() > 0);
        }
    }
}
