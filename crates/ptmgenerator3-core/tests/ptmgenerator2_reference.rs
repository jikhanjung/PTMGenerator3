//! The same photographs must give the same files as PTMGenerator2.
//! tests/fixtures/make_reference.py made the expected files by running its code.

#![allow(clippy::unwrap_used)] // clippy.toml exempts #[test] functions, not their helpers

use std::path::{Path, PathBuf};

use ptmgenerator3_core::capture_table::{CSV_NAME, CaptureSlot, read_csv, write_csv};
use ptmgenerator3_core::generate::generate;
use ptmgenerator3_core::images::load_rgb;
use ptmgenerator3_core::lights::light_vectors;
use ptmgenerator3_core::ptm::Ptm;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Fields of an .lp file: the count, then name, x, y, z per line.
fn lp(path: &Path) -> Vec<(String, Vec<f64>)> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut lines = text.lines();
    let count: usize = lines.next().unwrap().trim().parse().unwrap();
    let rows: Vec<_> = lines
        .map(|line| {
            let mut fields = line.split_whitespace();
            let name = fields.next().unwrap().to_owned();
            (name, fields.map(|f| f.parse().unwrap()).collect())
        })
        .collect();
    assert_eq!(rows.len(), count);
    rows
}

fn assert_same_lp(a: &Path, b: &Path) {
    for ((name, light), (expected_name, expected)) in lp(a).iter().zip(lp(b)) {
        assert_eq!(*name, expected_name);
        for (x, y) in light.iter().zip(expected) {
            assert!((x - y).abs() < 1e-15);
        }
    }
}

#[test]
fn light_vectors_match() {
    let json = std::fs::read_to_string(fixtures().join("golden/light_vectors.json")).unwrap();
    let expected: serde_json::Value = serde_json::from_str(&json).unwrap();
    for (adjustment, vectors) in expected.as_object().unwrap() {
        let ours = light_vectors(adjustment.parse().unwrap());
        assert_eq!(vectors.as_array().unwrap().len(), ours.len());
        for (theirs, ours) in vectors.as_array().unwrap().iter().zip(ours) {
            for (k, c) in ours.iter().enumerate() {
                assert!((theirs[k].as_f64().unwrap() - c).abs() < 1e-15);
            }
        }
    }
}

/// PNG photographs, so the decoder cannot differ: every byte must match.
#[test]
fn a_fit_is_byte_identical() {
    let golden = fixtures().join("golden");
    let dir = tempfile::tempdir().unwrap();
    let mut slots = read_csv(&golden.join(CSV_NAME)).unwrap();
    assert_eq!(slots.len(), 50);
    for slot in slots.iter_mut().filter(|s| s.captured()) {
        std::fs::copy(golden.join(&slot.filename), dir.path().join(&slot.filename)).unwrap();
        slot.directory = dir.path().to_string_lossy().into_owned();
    }
    let out = dir.path().join("결과 파일.ptm");
    let written_lp = generate(&slots, &light_vectors(15), &out, |_, _| true).unwrap();
    let (ours, expected) = (
        std::fs::read(&out).unwrap(),
        std::fs::read(golden.join("expected.ptm")).unwrap(),
    );
    assert!(ours == expected, "the .ptm differs from PTMGenerator2's");
    assert_same_lp(&written_lp, &golden.join("golden.lp"));
}

#[test]
fn the_capture_table_is_written_the_same() {
    let golden = fixtures().join("golden").join(CSV_NAME);
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join(CSV_NAME);
    write_csv(&copy, &read_csv(&golden).unwrap()).unwrap();
    assert_eq!(std::fs::read(copy).unwrap(), std::fs::read(golden).unwrap());
}

/// JPEG decoders may round differently by a level or so; the picture must be the same.
#[test]
fn a_fit_of_jpegs_renders_the_photographs() {
    let dir = tempfile::tempdir().unwrap();
    let rows = lp(&fixtures().join("reference_8x5.lp"));
    let lights: Vec<[f64; 3]> = rows.iter().map(|(_, l)| [l[0], l[1], l[2]]).collect();
    let mut slots = Vec::new();
    for (i, (name, _)) in rows.iter().enumerate() {
        let copy = dir.path().join(name);
        std::fs::copy(fixtures().join(name), &copy).unwrap();
        slots.push(CaptureSlot::captured_at(i, &copy));
    }
    let out = dir.path().join("jpeg.ptm");
    generate(&slots, &lights, &out, |_, _| true).unwrap();
    let ours = Ptm::open(&out).unwrap();
    let theirs = Ptm::open(&fixtures().join("golden/expected_jpeg.ptm")).unwrap();
    for (slot, [u, v, _]) in slots.iter().zip(lights) {
        let photograph = load_rgb(&slot.path()).unwrap();
        for (pixel, source) in photograph.pixels().enumerate() {
            let (a, b) = (ours.render(pixel, u, v), theirs.render(pixel, u, v));
            for channel in 0..3 {
                assert!((a[channel] - b[channel]).abs() < 4.0, "{a:?} against {b:?}");
                assert!((a[channel] - f64::from(source[channel])).abs() < 40.0);
            }
        }
    }
}
