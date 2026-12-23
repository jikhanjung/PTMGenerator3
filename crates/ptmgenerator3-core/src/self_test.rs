//! Checks for the *packaged* program, run by `PTMGenerator3 --self-test`.

use crate::fit;
use crate::i18n::KOREAN;
use crate::lights::{LED_COUNT, light_vectors};
use crate::ptm::Ptm;

type Check = fn() -> Result<String, String>;

/// Runs every check; true if all passed.
pub fn run() -> bool {
    let checks: [(&str, Check); 3] = [
        ("light table", light_table),
        ("fit", fit_and_store),
        ("translations", translations),
    ];
    let mut ok = true;
    for (name, check) in checks {
        match check() {
            Ok(what) => println!("  {name}: {what}"),
            Err(why) => {
                println!("  {name}: FAILED: {why}");
                ok = false;
            }
        }
    }
    ok
}

fn light_table() -> Result<String, String> {
    for (led, [x, y, z]) in light_vectors(0).into_iter().enumerate() {
        let length = (x * x + y * y + z * z).sqrt();
        if (length - 1.0).abs() > 1e-9 {
            return Err(format!(
                "LED {} is not a unit vector (length {length})",
                led + 1
            ));
        }
    }
    Ok(format!("{LED_COUNT} light vectors"))
}

/// Fits photographs of an evenly lit surface and reads the file back.
fn fit_and_store() -> Result<String, String> {
    let lights = light_vectors(0);
    let shade = |i: usize| (200.0 * lights[i][2]) as u8;
    let load = |i| {
        Ok(image::RgbImage::from_pixel(
            16,
            8,
            image::Rgb([shade(i); 3]),
        ))
    };
    let ptm = fit::fit(&lights, load, |_| true).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    ptm.write_to(&mut bytes).map_err(|e| e.to_string())?;
    let back = Ptm::read_from(&mut bytes.as_slice()).map_err(|e| e.to_string())?;
    if back != ptm {
        return Err("the file does not hold what was written".to_owned());
    }
    Ok(format!("{} bytes written and read", bytes.len()))
}

fn translations() -> Result<String, String> {
    Ok(format!("{} texts", KOREAN.len()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn it_passes() {
        assert!(super::run());
    }
}
