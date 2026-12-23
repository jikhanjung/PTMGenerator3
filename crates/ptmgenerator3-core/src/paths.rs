//! Where preferences and logs live (desktop/file-locations.md).
//!
//! Configuration does not live with data: preferences are in the OS's per-machine config
//! location, the log is under `~/PaleoBytes/PTMGenerator3`. The vendor segment is joined here
//! on all three platforms. Neither is under the install directory, which uninstalling deletes.

use std::path::{Path, PathBuf};

use crate::identity::{APP_NAME, PREDECESSOR, VENDOR};

/// Redirect the two locations, for tests and trials.
pub const CONFIG_DIR_ENV: &str = "PTMGENERATOR3_CONFIG_DIR";
pub const DATA_DIR_ENV: &str = "PTMGENERATOR3_DATA_DIR";

const PREFERENCES: &str = "preferences.json";

fn overridden(variable: &str) -> Option<PathBuf> {
    std::env::var_os(variable)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// `%LOCALAPPDATA%`, not the roaming profile: a serial port belongs to one machine.
fn config_root() -> PathBuf {
    dirs::config_local_dir().unwrap_or_else(|| home().join(".config"))
}

pub fn config_dir() -> PathBuf {
    overridden(CONFIG_DIR_ENV).unwrap_or_else(|| config_root().join(VENDOR).join(APP_NAME))
}

pub fn preferences_path() -> PathBuf {
    config_dir().join(PREFERENCES)
}

/// The application's own files; so far only the log.
pub fn data_dir() -> PathBuf {
    overridden(DATA_DIR_ENV).unwrap_or_else(|| home().join(VENDOR).join(APP_NAME))
}

/// With the data on purpose: logging starts before preferences are read.
pub fn log_dir() -> PathBuf {
    data_dir().join("logs")
}

pub fn log_name(day: chrono::NaiveDate) -> String {
    format!("{APP_NAME}_{}.log", day.format("%Y%m%d"))
}

pub fn log_path_today() -> PathBuf {
    log_dir().join(log_name(chrono::Local::now().date_naive()))
}

/// Preferences of PTMGenerator2, newest layout first: the JSON of 0.2, the Qt settings of 0.1.
/// None while the config directory is redirected, so that a test never reads real settings.
pub fn predecessor_preferences() -> Vec<PathBuf> {
    if overridden(CONFIG_DIR_ENV).is_some() {
        return Vec::new();
    }
    let qt_root = if cfg!(windows) {
        dirs::config_dir()
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
    };
    let qt_root = qt_root.unwrap_or_else(|| home().join(".config"));
    let extension = if cfg!(windows) { "ini" } else { "conf" };
    vec![
        config_root()
            .join(VENDOR)
            .join(PREDECESSOR)
            .join(PREFERENCES),
        qt_root
            .join(VENDOR)
            .join(Path::new(PREDECESSOR).with_extension(extension)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_locations_carry_the_vendor_and_are_apart() {
        let tail = Path::new("PaleoBytes").join("PTMGenerator3");
        assert!(config_root().join(VENDOR).join(APP_NAME).ends_with(&tail));
        assert!(home().join(VENDOR).join(APP_NAME).ends_with(&tail));
        assert_ne!(config_root(), home());
    }

    #[test]
    fn one_log_per_day() {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 7, 28).unwrap();
        assert_eq!(log_name(day), "PTMGenerator3_20260728.log");
    }
}
