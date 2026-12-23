//! Fitting a PTM from photographs and their light directions.
//!
//! Luminance is `R + G + B`, a biquadratic is fitted to it by least squares, and the stored
//! colour is the mean colour divided by the mean luminance. All pixels share the lights, so
//! the pseudo-inverse of the design matrix is computed once, and the coefficients are a sum
//! of one contribution per photograph. Each is therefore decoded once and then dropped.
//!
//! Decoding is over nine tenths of the time (PTMGenerator2 devlog 010), so photographs are
//! decoded several at a time, but added strictly in order: the result does not depend on the
//! number of threads.

use std::fmt;

use image::RgbImage;
use rayon::prelude::*;

use crate::ptm::{COEFFICIENTS, Ptm, quantise};

/// Decoded photographs held at once stay below this, except that one always fits.
const DECODE_BUDGET: usize = 768 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FitError {
    Cancelled,
    TooFewImages(usize),
    /// A photograph that could not be read, or does not match the others.
    Image(String),
    OutOfMemory,
}

impl fmt::Display for FitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => write!(f, "cancelled"),
            Self::TooFewImages(n) => {
                write!(
                    f,
                    "a biquadratic needs at least {COEFFICIENTS} images, got {n}"
                )
            }
            Self::Image(why) => why.fmt(f),
            Self::OutOfMemory => write!(f, "there is not enough memory for images this large"),
        }
    }
}

impl std::error::Error for FitError {}

/// Fits `lights.len()` photographs. `load(i)` decodes one and is called from several threads;
/// `progress(done)` returns false to cancel.
pub fn fit(
    lights: &[[f64; 3]],
    load: impl Fn(usize) -> Result<RgbImage, String> + Sync,
    mut progress: impl FnMut(usize) -> bool,
) -> Result<Ptm, FitError> {
    if lights.len() < COEFFICIENTS {
        return Err(FitError::TooFewImages(lights.len()));
    }
    let solver: Vec<[f32; COEFFICIENTS]> = pseudo_inverse(lights)
        .into_iter()
        .map(|column| column.map(|c| c as f32))
        .collect();

    let first = load(0).map_err(FitError::Image)?;
    let size = first.dimensions();
    let (width, height) = (size.0 as usize, size.1 as usize);
    let pixels = width * height;
    let mut coefficients: Vec<[f32; COEFFICIENTS]> = zeroed(pixels)?;
    let mut colour: Vec<[f32; 3]> = zeroed(pixels)?;
    absorb(&first, &solver[0], &mut coefficients, &mut colour);
    drop(first);
    if !progress(1) {
        return Err(FitError::Cancelled);
    }

    let at_once = (DECODE_BUDGET / (pixels * 3).max(1)).clamp(1, rayon::current_num_threads());
    let rest: Vec<usize> = (1..lights.len()).collect();
    for batch in rest.chunks(at_once) {
        let decoded: Vec<_> = batch.par_iter().map(|&i| load(i)).collect();
        for (&i, image) in batch.iter().zip(decoded) {
            let image = image.map_err(FitError::Image)?;
            if image.dimensions() != size {
                let (w, h) = image.dimensions();
                return Err(FitError::Image(format!(
                    "image {} is {w}x{h}, but the first was {width}x{height}",
                    i + 1
                )));
            }
            absorb(&image, &solver[i], &mut coefficients, &mut colour);
            if !progress(i + 1) {
                return Err(FitError::Cancelled);
            }
        }
    }

    let (bytes, scale, bias) = quantise(&coefficients);
    drop(coefficients);
    let rgb = colour
        .par_iter()
        .map(|sum| {
            let luminance = sum[0] + sum[1] + sum[2];
            // A pixel black in every photograph has no colour to preserve.
            let luminance = if luminance == 0.0 { 1.0 } else { luminance };
            sum.map(|c| (c * 255.0 / luminance).clamp(0.0, 255.0).round_ties_even() as u8)
        })
        .collect();
    Ok(Ptm {
        width,
        height,
        scale,
        bias,
        coefficients: bytes,
        rgb,
    })
}

/// Running out of memory must be a message, not the end of the process.
fn zeroed<T: Default + Clone>(length: usize) -> Result<Vec<T>, FitError> {
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(length)
        .map_err(|_| FitError::OutOfMemory)?;
    buffer.resize(length, T::default());
    Ok(buffer)
}

/// Adds one photograph's contribution to every pixel.
fn absorb(
    image: &RgbImage,
    solver: &[f32; COEFFICIENTS],
    coefficients: &mut [[f32; COEFFICIENTS]],
    colour: &mut [[f32; 3]],
) {
    const ROWS: usize = 1 << 14;
    coefficients
        .par_chunks_mut(ROWS)
        .zip(colour.par_chunks_mut(ROWS))
        .zip(image.as_raw().as_chunks::<3>().0.par_chunks(ROWS))
        .for_each(|((coefficients, colour), pixels)| {
            for ((sums, colour), pixel) in coefficients.iter_mut().zip(colour).zip(pixels) {
                let rgb = pixel.map(f32::from);
                let luminance = rgb[0] + rgb[1] + rgb[2];
                for (sum, s) in sums.iter_mut().zip(solver) {
                    *sum += luminance * s;
                }
                for (sum, c) in colour.iter_mut().zip(rgb) {
                    *sum += c;
                }
            }
        });
}

/// The pseudo-inverse of the design matrix with rows `[u², v², uv, u, v, 1]`, one column per
/// light. By one-sided Jacobi SVD: accurate for small matrices, and lights that do not
/// determine all six terms give the smallest solution instead of a wild one.
fn pseudo_inverse(lights: &[[f64; 3]]) -> Vec<[f64; COEFFICIENTS]> {
    const N: usize = COEFFICIENTS;
    // The columns of A, turned until they are orthogonal: then A V = U S.
    let mut a: [Vec<f64>; N] = std::array::from_fn(|k| {
        let term = |&[u, v, _]: &[f64; 3]| [u * u, v * v, u * v, u, v, 1.0][k];
        lights.iter().map(term).collect()
    });
    let mut v: [[f64; N]; N] =
        std::array::from_fn(|i| std::array::from_fn(|j| if i == j { 1.0 } else { 0.0 }));
    let dot = |x: &[f64], y: &[f64]| x.iter().zip(y).map(|(x, y)| x * y).sum::<f64>();
    let turn = |x: &mut [f64], y: &mut [f64], (sin, cos): (f64, f64)| {
        for (x, y) in x.iter_mut().zip(y) {
            (*x, *y) = (cos * *x - sin * *y, sin * *x + cos * *y);
        }
    };
    for _sweep in 0..60 {
        let mut turned = false;
        for p in 0..N {
            for q in p + 1..N {
                let (pp, qq, pq) = (dot(&a[p], &a[p]), dot(&a[q], &a[q]), dot(&a[p], &a[q]));
                if pq.abs() <= 1e-16 * (pp * qq).sqrt() {
                    continue;
                }
                turned = true;
                let zeta = (qq - pp) / (2.0 * pq);
                let tan = zeta.signum() / (zeta.abs() + zeta.hypot(1.0));
                let cos = 1.0 / tan.hypot(1.0);
                let (left, right) = a.split_at_mut(q);
                turn(&mut left[p], &mut right[0], (cos * tan, cos));
                let (left, right) = v.split_at_mut(q);
                turn(&mut left[p], &mut right[0], (cos * tan, cos));
            }
        }
        if !turned {
            break;
        }
    }
    let squares: [f64; N] = std::array::from_fn(|j| dot(&a[j], &a[j]));
    let largest = squares.iter().copied().fold(0.0, f64::max);
    let cutoff = largest * (lights.len() as f64 * f64::EPSILON).powi(2);
    (0..lights.len())
        .map(|i| {
            std::array::from_fn(|k| {
                (0..N)
                    .filter(|&j| squares[j] > cutoff)
                    .map(|j| v[j][k] * a[j][i] / squares[j])
                    .sum()
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lights::light_vectors;

    fn flat(value: u8) -> RgbImage {
        RgbImage::from_pixel(4, 3, image::Rgb([value, value, value]))
    }

    #[test]
    fn the_pseudo_inverse_inverts() {
        let lights = light_vectors(0);
        let inverse = pseudo_inverse(&lights);
        for r in 0..6 {
            for c in 0..6 {
                let term = |[u, v, _]: [f64; 3]| [u * u, v * v, u * v, u, v, 1.0][c];
                let sum: f64 = lights
                    .iter()
                    .zip(&inverse)
                    .map(|(&l, column)| column[r] * term(l))
                    .sum();
                assert!(
                    (sum - f64::from(u8::from(r == c))).abs() < 1e-12,
                    "{r},{c}: {sum}"
                );
            }
        }
    }

    #[test]
    fn lights_that_do_not_determine_the_fit_stay_finite() {
        let inverse = pseudo_inverse(&[[0.3, 0.4, 0.866]; 8]);
        // The smallest solution for eight equal rows r is r / (8 r·r).
        let row = [0.09, 0.16, 0.12, 0.3, 0.4, 1.0];
        let square: f64 = row.iter().map(|x| x * x).sum();
        for column in inverse {
            for (got, x) in column.iter().zip(row) {
                assert!((got - x / (8.0 * square)).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn every_image_is_loaded_once_and_reported_in_order() {
        let loads = std::sync::Mutex::new(vec![0; 20]);
        let mut seen = Vec::new();
        fit(
            &light_vectors(0)[..20],
            |i| {
                loads.lock().unwrap()[i] += 1;
                Ok(flat(100))
            },
            |done| {
                seen.push(done);
                true
            },
        )
        .unwrap();
        assert_eq!(*loads.lock().unwrap(), [1; 20]);
        assert_eq!(seen, (1..=20).collect::<Vec<_>>());
    }

    #[test]
    fn it_can_be_cancelled() {
        let result = fit(&light_vectors(0), |_| Ok(flat(1)), |done| done < 3);
        assert_eq!(result, Err(FitError::Cancelled));
    }

    #[test]
    fn unusable_sets_are_refused() {
        let lights = light_vectors(0);
        assert_eq!(
            fit(&lights[..5], |_| Ok(flat(1)), |_| true),
            Err(FitError::TooFewImages(5))
        );
        let odd_one = |i| Ok(if i == 6 { RgbImage::new(3, 3) } else { flat(1) });
        let error = fit(&lights[..8], odd_one, |_| true)
            .unwrap_err()
            .to_string();
        assert_eq!(error, "image 7 is 3x3, but the first was 4x3");
        let unreadable = |i| {
            if i == 2 {
                Err("b.jpg: broken".to_owned())
            } else {
                Ok(flat(1))
            }
        };
        let error = fit(&lights[..8], unreadable, |_| true).unwrap_err();
        assert_eq!(error, FitError::Image("b.jpg: broken".to_owned()));
    }
}
