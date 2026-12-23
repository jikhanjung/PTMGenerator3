//! From the capture table to a `.ptm` file, and the `.lp` kept beside the photographs.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::capture_table::CaptureSlot;
use crate::fit::{self, FitError};
use crate::images;

#[derive(Debug)]
pub enum GenerateError {
    /// Every slot is missing or unchecked.
    NoImages,
    /// A row whose LED the dome does not have.
    UnknownLed(usize),
    Fit(FitError),
    Write(PathBuf, std::io::Error),
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoImages => write!(f, "no images to process"),
            Self::UnknownLed(led) => write!(f, "there is no light position for LED {}", led + 1),
            Self::Fit(e) => e.fmt(f),
            Self::Write(path, e) => write!(f, "{}: {e}", path.display()),
        }
    }
}

impl std::error::Error for GenerateError {}

/// Lowercases the extension: the name PTMGenerator2 records for PTMfitter's sake.
fn normalise_extension(filename: &str) -> String {
    match filename.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => {
            format!("{stem}.{}", extension.to_lowercase())
        }
        _ => filename.to_owned(),
    }
}

/// The `.lp` file: a count, then a filename and its light direction per line.
fn lp_content(slots: &[&CaptureSlot], lights: &[[f64; 3]]) -> String {
    let mut content = format!("{}\n", slots.len());
    for (slot, [x, y, z]) in slots.iter().zip(lights) {
        let name = normalise_extension(&slot.filename);
        content += &format!("{name} {x:?} {y:?} {z:?}\n");
    }
    content
}

/// Beside the photographs, named after their directory.
fn lp_path(directory: &Path) -> PathBuf {
    let mut name = directory.file_name().unwrap_or_default().to_owned();
    name.push(".lp");
    directory.join(name)
}

/// Fits the usable slots into `destination` and returns where the `.lp` went. That file is
/// not used by the fit: it records which light each photograph was taken under.
/// `progress(done, of)` returns false to cancel.
pub fn generate(
    slots: &[CaptureSlot],
    light_vectors: &[[f64; 3]],
    destination: &Path,
    mut progress: impl FnMut(usize, usize) -> bool,
) -> Result<PathBuf, GenerateError> {
    let usable: Vec<&CaptureSlot> = slots.iter().filter(|s| s.usable()).collect();
    let first = usable.first().ok_or(GenerateError::NoImages)?;
    let lights = usable
        .iter()
        .map(|s| {
            let light = light_vectors.get(s.led_index).copied();
            light.ok_or(GenerateError::UnknownLed(s.led_index))
        })
        .collect::<Result<Vec<_>, _>>()?;

    let lp = lp_path(Path::new(&first.directory));
    std::fs::write(&lp, lp_content(&usable, &lights))
        .map_err(|e| GenerateError::Write(lp.clone(), e))?;

    let load = |i: usize| images::load_rgb(&usable[i].path());
    let ptm =
        fit::fit(&lights, load, |done| progress(done, usable.len())).map_err(GenerateError::Fit)?;
    ptm.save(destination)
        .map_err(|e| GenerateError::Write(destination.to_owned(), e))?;
    Ok(lp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_are_lowercased_and_nothing_else() {
        assert_eq!(normalise_extension("IMG_0001.JPG"), "IMG_0001.jpg");
        assert_eq!(normalise_extension("표본.A.PNG"), "표본.A.png");
        assert_eq!(normalise_extension("README"), "README");
        assert_eq!(normalise_extension(".JPG"), ".JPG");
    }

    #[test]
    fn a_table_without_usable_rows_is_refused() {
        let unchecked = CaptureSlot {
            include: false,
            ..CaptureSlot::captured_at(0, Path::new("/d/a.jpg"))
        };
        let slots = [unchecked, CaptureSlot::missing(1)];
        let result = generate(&slots, &[[0.0; 3]; 2], Path::new("x.ptm"), |_, _| true);
        assert!(matches!(result, Err(GenerateError::NoImages)));
    }

    #[test]
    fn a_led_the_dome_does_not_have_is_named() {
        let slots = [CaptureSlot::captured_at(50, Path::new("/d/a.jpg"))];
        let result = generate(&slots, &[[0.0; 3]; 50], Path::new("x.ptm"), |_, _| true);
        assert!(result.unwrap_err().to_string().contains("LED 51"));
    }
}
