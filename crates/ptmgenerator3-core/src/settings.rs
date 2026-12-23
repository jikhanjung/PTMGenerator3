//! The preferences the application runs on.
//!
//! Keys and value types are PTMGenerator2's, so its file can be taken over as it is.

use serde_json::Value;

use crate::i18n::Language;
use crate::lights::LED_COUNT;
use crate::preferences::Preferences;

/// Ticks to let the camera settle after the shutter, before looking for a file.
pub const PREPARATION_TICKS: u32 = 2;
/// The tick, counted from the shutter, after which to retake or give up.
pub const POLLING_TIMEOUT: u32 = 5;

pub const MAX_RETRIES: u32 = 100;
pub const MAX_ADJUSTMENT: i32 = 360;
pub const MAX_POLLING_SECONDS: f64 = 60.0;

const SERIAL_PORT: &str = "serial_port";
const LANGUAGE: &str = "language";
const NUMBER_OF_LEDS: &str = "Number_of_LEDs";
const RETRY_COUNT: &str = "RetryCount";
const LIGHT_POSITION_ADJUSTMENT: &str = "light_position_adjustment";
const POST_SHUTTER_POLLING: &str = "post_shutter_polling";
const REMEMBER_GEOMETRY: &str = "WindowGeometry/RememberGeometry";
const GEOMETRY: &str = "WindowGeometry/MainWindow";
const MAXIMIZED: &str = "IsMaximized/MainWindow";

/// What is worth taking over from PTMGenerator2.
pub const IMPORTED: [&str; 9] = [
    SERIAL_PORT,
    LANGUAGE,
    NUMBER_OF_LEDS,
    RETRY_COUNT,
    LIGHT_POSITION_ADJUSTMENT,
    POST_SHUTTER_POLLING,
    REMEMBER_GEOMETRY,
    GEOMETRY,
    MAXIMIZED,
];

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub serial_port: Option<String>,
    pub language: Language,
    pub number_of_leds: usize,
    pub retry_count: u32,
    /// Degrees to turn the dome about the vertical axis.
    pub light_position_adjustment: i32,
    /// Seconds to wait before each look for a new photograph.
    pub post_shutter_polling: f64,
    pub remember_geometry: bool,
    /// x, y, width, height.
    pub geometry: [f32; 4],
    pub maximized: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            serial_port: None,
            language: Language::English,
            number_of_leds: LED_COUNT,
            retry_count: 3,
            light_position_adjustment: 0,
            post_shutter_polling: 1.0,
            remember_geometry: true,
            geometry: [100.0, 100.0, 1400.0, 800.0],
            maximized: false,
        }
    }
}

/// A number, also from the text the old dialog and the old .ini stored.
fn number(value: &Value) -> Option<f64> {
    let number = match value {
        Value::String(text) => text.trim().parse().ok()?,
        other => other.as_f64()?,
    };
    f64::is_finite(number).then_some(number)
}

fn boolean(value: &Value) -> Option<bool> {
    match value {
        Value::String(text) => Some(text.eq_ignore_ascii_case("true")),
        other => other.as_bool(),
    }
}

impl Settings {
    /// Reads what is there. Anything missing or senseless is the default, and numbers are
    /// brought into range: a hand-edited file must not keep the application from starting.
    pub fn load(preferences: &Preferences) -> Self {
        let default = Self::default();
        let get = |key| preferences.get(key);
        let within = |key, low: f64, high: f64, default: f64| {
            get(key)
                .and_then(number)
                .unwrap_or(default)
                .clamp(low, high)
        };
        let adjustment = f64::from(MAX_ADJUSTMENT);
        Self {
            // Old files say "None" when there was no port.
            serial_port: get(SERIAL_PORT)
                .and_then(Value::as_str)
                .filter(|port| !port.is_empty() && *port != "None")
                .map(str::to_owned),
            language: get(LANGUAGE)
                .and_then(Value::as_str)
                .and_then(Language::from_code)
                .unwrap_or(default.language),
            number_of_leds: within(NUMBER_OF_LEDS, 1.0, LED_COUNT as f64, LED_COUNT as f64)
                as usize,
            retry_count: within(RETRY_COUNT, 0.0, f64::from(MAX_RETRIES), 3.0) as u32,
            light_position_adjustment: within(
                LIGHT_POSITION_ADJUSTMENT,
                -adjustment,
                adjustment,
                0.0,
            ) as i32,
            post_shutter_polling: within(POST_SHUTTER_POLLING, 0.0, MAX_POLLING_SECONDS, 1.0),
            remember_geometry: get(REMEMBER_GEOMETRY).and_then(boolean).unwrap_or(true),
            geometry: get(GEOMETRY)
                .and_then(rectangle)
                .unwrap_or(default.geometry),
            maximized: get(MAXIMIZED).and_then(boolean).unwrap_or(false),
        }
    }

    pub fn store(&self, preferences: &mut Preferences) {
        preferences.set(SERIAL_PORT, self.serial_port.clone().into());
        preferences.set(LANGUAGE, self.language.code().into());
        preferences.set(NUMBER_OF_LEDS, self.number_of_leds.into());
        preferences.set(RETRY_COUNT, self.retry_count.into());
        preferences.set(
            LIGHT_POSITION_ADJUSTMENT,
            self.light_position_adjustment.into(),
        );
        preferences.set(POST_SHUTTER_POLLING, self.post_shutter_polling.into());
        preferences.set(REMEMBER_GEOMETRY, self.remember_geometry.into());
        preferences.set(
            GEOMETRY,
            self.geometry.map(|v| v.round() as i64).to_vec().into(),
        );
        preferences.set(MAXIMIZED, self.maximized.into());
    }
}

fn rectangle(value: &Value) -> Option<[f32; 4]> {
    let numbers: Option<Vec<f32>> = value
        .as_array()?
        .iter()
        .map(|v| Some(number(v)? as f32))
        .collect();
    let rectangle: [f32; 4] = numbers?.try_into().ok()?;
    let sensible = rectangle.iter().all(|v| v.abs() < 32_000.0);
    (sensible && rectangle[2] >= 1.0 && rectangle[3] >= 1.0).then_some(rectangle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn load(json: Value) -> Settings {
        Settings::load(&Preferences::from_json(json))
    }

    #[test]
    fn nothing_stored_means_the_defaults() {
        assert_eq!(load(json!({})), Settings::default());
    }

    #[test]
    fn everything_survives_the_round_trip() {
        let settings = Settings {
            serial_port: Some("COM3".into()),
            language: Language::Korean,
            number_of_leds: 12,
            retry_count: 0,
            light_position_adjustment: -45,
            post_shutter_polling: 0.5,
            remember_geometry: false,
            geometry: [-10.0, 20.0, 900.0, 700.0],
            maximized: true,
        };
        let mut preferences = Preferences::from_json(json!({"unknown": 1}));
        settings.store(&mut preferences);
        assert_eq!(Settings::load(&preferences), settings);
        assert_eq!(preferences.get("unknown"), Some(&json!(1)));
    }

    #[test]
    fn the_file_ptmgenerator2_writes() {
        // Its dialog stores numbers as text.
        let settings = load(json!({
            "serial_port": "COM4", "language": "ko", "fitter": "external",
            "Number_of_LEDs": "48", "RetryCount": "2", "light_position_adjustment": "-15",
            "post_shutter_polling": "1.5",
            "WindowGeometry": {"MainWindow": [5, 6, 1000, 600], "RememberGeometry": "false"},
            "IsMaximized": {"MainWindow": true}
        }));
        assert_eq!(
            settings,
            Settings {
                serial_port: Some("COM4".into()),
                language: Language::Korean,
                number_of_leds: 48,
                retry_count: 2,
                light_position_adjustment: -15,
                post_shutter_polling: 1.5,
                remember_geometry: false,
                geometry: [5.0, 6.0, 1000.0, 600.0],
                maximized: true,
            }
        );
    }

    #[test]
    fn nonsense_is_brought_into_range_or_ignored() {
        let settings = load(json!({
            "serial_port": "None", "language": "xx", "Number_of_LEDs": 500, "RetryCount": "",
            "post_shutter_polling": "nan", "light_position_adjustment": -9999,
            "WindowGeometry": {"MainWindow": [0, 0, 0, 0]}
        }));
        let expected = Settings {
            light_position_adjustment: -360,
            ..Settings::default()
        };
        assert_eq!(settings, expected);
    }
}
