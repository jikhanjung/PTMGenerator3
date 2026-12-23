//! Reading and writing the PTM 1.2 container, LRGB variant.
//!
//! Per pixel, the coefficients of a biquadratic in the light direction, plus a colour:
//!
//! ```text
//! L(u, v) = c0*u² + c1*v² + c2*u*v + c3*u + c4*v + c5
//!
//! PTM_1.2\n PTM_FORMAT_LRGB\n <width>\n <height>\n
//! <6 floats>\n               scale, one per coefficient
//! <6 ints>\n                 bias, one per coefficient
//! <width*height*6 bytes>     coefficients, interleaved per pixel
//! <width*height*3 bytes>     RGB, interleaved per pixel
//! ```
//!
//! Rows run bottom to top in the file. Here they are always top row first; the flip happens
//! at this boundary only.

use std::fmt;
use std::io::{BufRead, Read, Write};
use std::path::Path;

use rayon::prelude::*;

const VERSION: &str = "PTM_1.2";
const FORMAT_LRGB: &str = "PTM_FORMAT_LRGB";
/// Number of polynomial terms.
pub const COEFFICIENTS: usize = 6;
/// The smallest scale the header can express: it is written with six decimals.
const SMALLEST_SCALE: f64 = 1e-6;

#[derive(Debug, Clone, PartialEq)]
pub struct Ptm {
    pub width: usize,
    pub height: usize,
    pub scale: [f64; COEFFICIENTS],
    pub bias: [i64; COEFFICIENTS],
    /// Top row first.
    pub coefficients: Vec<[u8; COEFFICIENTS]>,
    /// Top row first.
    pub rgb: Vec<[u8; 3]>,
}

#[derive(Debug)]
pub enum PtmError {
    Io(std::io::Error),
    /// Not a file this module can read, and why.
    Format(String),
}

impl fmt::Display for PtmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => e.fmt(f),
            Self::Format(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for PtmError {}

impl From<std::io::Error> for PtmError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl Ptm {
    /// Evaluates one pixel's polynomial at a light direction.
    pub fn luminance(&self, pixel: usize, u: f64, v: f64) -> f64 {
        let terms = [u * u, v * v, u * v, u, v, 1.0];
        (0..COEFFICIENTS)
            .map(|k| {
                let byte = f64::from(self.coefficients[pixel][k]);
                (byte - self.bias[k] as f64) * self.scale[k] * terms[k]
            })
            .sum()
    }

    /// One pixel as a viewer would show it under a light, in the photographs' units.
    pub fn render(&self, pixel: usize, u: f64, v: f64) -> [f64; 3] {
        let luminance = self.luminance(pixel, u, v);
        self.rgb[pixel].map(|c| f64::from(c) * luminance / 255.0)
    }

    pub fn write_to(&self, out: &mut impl Write) -> std::io::Result<()> {
        let mut header = format!(
            "{VERSION}\n{FORMAT_LRGB}\n{}\n{}\n",
            self.width, self.height
        );
        for scale in self.scale {
            header += &format!("{scale:.6} ");
        }
        header += "\n";
        for bias in self.bias {
            header += &format!("{bias} ");
        }
        header += "\n";
        out.write_all(header.as_bytes())?;
        let width = self.width.max(1);
        for row in self.coefficients.chunks(width).rev() {
            out.write_all(row.as_flattened())?;
        }
        for row in self.rgb.chunks(width).rev() {
            out.write_all(row.as_flattened())?;
        }
        Ok(())
    }

    /// Writes the file under a temporary name first, so a full disk cannot leave half a PTM
    /// where a good one was.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut partial = path.as_os_str().to_owned();
        partial.push(".partial");
        let written = std::fs::File::create(&partial).and_then(|file| {
            let mut out = std::io::BufWriter::new(file);
            self.write_to(&mut out)?;
            out.flush()?;
            std::fs::rename(&partial, path)
        });
        if written.is_err() {
            let _ = std::fs::remove_file(&partial);
        }
        written
    }

    pub fn read_from(input: &mut impl BufRead) -> Result<Self, PtmError> {
        let bad = |why: String| Err(PtmError::Format(why));
        let version = line(input)?;
        if version != VERSION {
            return bad(format!("not a {VERSION} file: {version:?}"));
        }
        let format = line(input)?;
        if format != FORMAT_LRGB {
            return bad(format!("only {FORMAT_LRGB} is supported, not {format:?}"));
        }
        let [width] = numbers(&line(input)?)?;
        let [height] = numbers(&line(input)?)?;
        let scale = numbers(&line(input)?)?;
        let bias = numbers(&line(input)?)?;

        let mut payload = Vec::new();
        input.read_to_end(&mut payload)?;
        let pixels = usize::checked_mul(width, height).filter(|p| {
            p.checked_mul(COEFFICIENTS + 3)
                .is_some_and(|n| n <= payload.len())
        });
        let Some(pixels) = pixels else {
            return bad(format!(
                "{} bytes are too few for {width}x{height}",
                payload.len()
            ));
        };
        let (coefficients, rest) = payload.split_at(pixels * COEFFICIENTS);
        Ok(Self {
            width,
            height,
            scale,
            bias,
            coefficients: flipped(coefficients.as_chunks().0, width),
            rgb: flipped(rest[..pixels * 3].as_chunks().0, width),
        })
    }

    pub fn open(path: &Path) -> Result<Self, PtmError> {
        Self::read_from(&mut std::io::BufReader::new(std::fs::File::open(path)?))
    }
}

fn line(input: &mut impl BufRead) -> Result<String, PtmError> {
    let mut bytes = Vec::new();
    // A file that is not a PTM may not have a line end for gigabytes.
    input.by_ref().take(1024).read_until(b'\n', &mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).trim().to_owned())
}

fn numbers<T: std::str::FromStr, const N: usize>(line: &str) -> Result<[T; N], PtmError> {
    let parsed: Option<Vec<T>> = line.split_whitespace().map(|n| n.parse().ok()).collect();
    parsed
        .and_then(|numbers| numbers.try_into().ok())
        .ok_or_else(|| PtmError::Format(format!("expected {N} numbers, got {line:?}")))
}

fn flipped<const N: usize>(pixels: &[[u8; N]], width: usize) -> Vec<[u8; N]> {
    pixels
        .chunks(width.max(1))
        .rev()
        .flatten()
        .copied()
        .collect()
}

/// Maps float coefficients onto bytes: the range of each across the whole image sets its
/// scale and bias. Arithmetic is in the same precision and order as PTMGenerator2's, so the
/// same photographs give the same bytes.
pub fn quantise(
    coefficients: &[[f32; COEFFICIENTS]],
) -> (
    Vec<[u8; COEFFICIENTS]>,
    [f64; COEFFICIENTS],
    [i64; COEFFICIENTS],
) {
    let nothing = || [(f32::INFINITY, f32::NEG_INFINITY); COEFFICIENTS];
    let ranges = coefficients
        .par_iter()
        .fold(nothing, |mut ranges, pixel| {
            for (range, &c) in ranges.iter_mut().zip(pixel) {
                *range = (range.0.min(c), range.1.max(c));
            }
            ranges
        })
        .reduce(nothing, |a, b| {
            std::array::from_fn(|k| (a[k].0.min(b[k].0), a[k].1.max(b[k].1)))
        });

    let mut scale = [1.0; COEFFICIENTS];
    let mut bias = [0; COEFFICIENTS];
    for (k, &(minimum, maximum)) in ranges.iter().enumerate() {
        let (minimum, spread) = (f64::from(minimum), f64::from(maximum) - f64::from(minimum));
        // A constant coefficient has no range to map: scale 1 and bias 0, as PTMfitter does.
        if spread > 0.0 {
            // Rounded to what the header holds *before* use, so that the file means exactly
            // what it was made from.
            scale[k] = six_decimals(spread / 256.0).max(SMALLEST_SCALE);
            bias[k] = (-minimum / scale[k]).round_ties_even() as i64;
        }
    }
    let bytes = coefficients
        .par_iter()
        .map(|pixel| {
            std::array::from_fn(|k| {
                let scaled = (f64::from(pixel[k]) / scale[k]) as f32;
                let shifted = (f64::from(scaled) + bias[k] as f64) as f32;
                shifted.round_ties_even().clamp(0.0, 255.0) as u8
            })
        })
        .collect();
    (bytes, scale, bias)
}

/// Rounds the decimal value correctly, which `(x * 1e6).round() / 1e6` does not.
fn six_decimals(value: f64) -> f64 {
    format!("{value:.6}").parse().unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFERENCE: &[u8] = include_bytes!("../tests/fixtures/reference_8x5.ptm");

    #[test]
    fn a_file_from_ptmfitter_survives_the_round_trip() {
        let ptm = Ptm::read_from(&mut &REFERENCE[..]).unwrap();
        assert_eq!((ptm.width, ptm.height), (8, 5));
        let mut written = Vec::new();
        ptm.write_to(&mut written).unwrap();
        assert_eq!(Ptm::read_from(&mut &written[..]).unwrap(), ptm);
        let payload = 8 * 5 * 9;
        assert_eq!(
            written[written.len() - payload..],
            REFERENCE[REFERENCE.len() - payload..]
        );
    }

    #[test]
    fn rows_are_flipped_at_the_boundary() {
        let ptm = Ptm::read_from(&mut &REFERENCE[..]).unwrap();
        let last_row = &REFERENCE[REFERENCE.len() - 8 * 3..];
        assert_eq!(
            ptm.rgb[..8].as_flattened(),
            last_row,
            "the file ends with the top row"
        );
    }

    #[test]
    fn what_is_not_a_ptm_is_refused_with_a_reason() {
        let refuse = |bytes: &[u8]| Ptm::read_from(&mut &bytes[..]).unwrap_err().to_string();
        assert!(refuse(b"").contains("not a PTM_1.2"));
        assert!(refuse(b"PTM_1.2\nPTM_FORMAT_JPEG_LRGB\n").contains("only PTM_FORMAT_LRGB"));
        assert!(refuse(b"PTM_1.2\nPTM_FORMAT_LRGB\n8\n5\n1 1\n").contains("expected 6 numbers"));
        assert!(refuse(&REFERENCE[..REFERENCE.len() - 1]).contains("too few"));
        let huge = format!(
            "PTM_1.2\nPTM_FORMAT_LRGB\n{0}\n{0}\n1 1 1 1 1 1\n0 0 0 0 0 0\n",
            usize::MAX
        );
        assert!(refuse(huge.as_bytes()).contains("too few"));
    }

    #[test]
    fn a_constant_coefficient_round_trips_unchanged() {
        let (bytes, scale, bias) = quantise(&[[7.0; 6], [7.0; 6]]);
        assert_eq!((bytes[1], scale, bias), ([7; 6], [1.0; 6], [0; 6]));
    }

    #[test]
    fn a_failed_save_leaves_the_old_file_and_no_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let taken = dir.path().join("taken.ptm");
        std::fs::create_dir(&taken).unwrap();
        std::fs::write(taken.join("x"), "").unwrap();
        let ptm = Ptm::read_from(&mut &REFERENCE[..]).unwrap();
        assert!(ptm.save(&taken).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    proptest::proptest! {
        #[test]
        fn arbitrary_bytes_never_panic(bytes: Vec<u8>, cut in 0..REFERENCE.len()) {
            let _ = Ptm::read_from(&mut &bytes[..]);
            let _ = Ptm::read_from(&mut [&REFERENCE[..cut], &bytes].concat().as_slice());
        }

        #[test]
        fn quantising_is_accurate_to_one_step(values: Vec<[i16; 6]>) {
            let floats: Vec<[f32; 6]> = values.iter().map(|p| p.map(|c| f32::from(c) / 100.0)).collect();
            let (bytes, scale, bias) = quantise(&floats);
            for (pixel, stored) in floats.iter().zip(&bytes) {
                for k in 0..6 {
                    // Constant coefficients outside 0..=255 cannot be stored; see quantise.
                    if scale[k] == 1.0 && bias[k] == 0 { continue; }
                    let back = (f64::from(stored[k]) - bias[k] as f64) * scale[k];
                    proptest::prop_assert!((back - f64::from(pixel[k])).abs() <= 1.51 * scale[k] + 1e-3);
                }
            }
        }
    }
}
