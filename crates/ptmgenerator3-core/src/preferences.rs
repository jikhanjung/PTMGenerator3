//! The preferences file: JSON, with `/` in a key meaning nesting.
//!
//! PTMGenerator2's settings are copied in on the first read, wherever that happens, and only
//! when there is no file of our own yet. The original is never changed or deleted.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::logging::log;
use crate::{paths, settings};

#[derive(Debug, Default)]
pub struct Preferences {
    path: PathBuf,
    values: Map<String, Value>,
}

impl Preferences {
    /// Opens the user's preferences.
    pub fn open() -> Self {
        Self::open_at(
            &paths::preferences_path(),
            &paths::predecessor_preferences(),
        )
    }

    /// Opens `path`, or takes over the first of `predecessors` that has something in it.
    pub fn open_at(path: &Path, predecessors: &[PathBuf]) -> Self {
        let mut preferences = Self {
            path: path.to_owned(),
            values: read_json(path).unwrap_or_default(),
        };
        if path.exists() {
            return preferences;
        }
        for old in predecessors {
            let is_json = old.extension().is_some_and(|e| e == "json");
            let found = if is_json {
                read_json(old)
            } else {
                read_ini(old)
            };
            let found = Self {
                path: PathBuf::new(),
                values: found.unwrap_or_default(),
            };
            let mut imported = false;
            for key in settings::IMPORTED {
                if let Some(value) = found.get(key) {
                    preferences.set(key, value.clone());
                    imported = true;
                }
            }
            if imported {
                log(&format!("Imported preferences from {}", old.display()));
                if let Err(e) = preferences.save() {
                    log(&format!("Could not save them: {e}"));
                }
                break;
            }
        }
        preferences
    }

    #[cfg(test)]
    pub(crate) fn from_json(json: Value) -> Self {
        let Value::Object(values) = json else {
            panic!("not an object")
        };
        Self {
            path: PathBuf::new(),
            values,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        let mut parts = key.split('/');
        let first = self.values.get(parts.next()?)?;
        parts
            .try_fold(first, |node, part| node.get(part))
            .filter(|v| !v.is_null())
    }

    pub fn set(&mut self, key: &str, value: Value) {
        let mut node = &mut self.values;
        let mut parts: Vec<&str> = key.split('/').collect();
        let leaf = parts.pop().unwrap_or_default();
        for part in parts {
            let child = node.entry(part).or_insert(Value::Null);
            if !child.is_object() {
                *child = Value::Object(Map::new());
            }
            let Value::Object(child) = child else { return };
            node = child;
        }
        node.insert(leaf.to_owned(), value);
    }

    /// Writes the whole file, by way of a temporary one so that it is never half there.
    pub fn save(&self) -> std::io::Result<()> {
        if let Some(directory) = self.path.parent() {
            std::fs::create_dir_all(directory)?;
        }
        let mut text = serde_json::to_string_pretty(&self.values)?;
        text.push('\n');
        let partial = self.path.with_extension("json.partial");
        std::fs::write(&partial, text)?;
        std::fs::rename(&partial, &self.path)
    }
}

/// `None` for a file that is missing or not a JSON object; the defaults then apply.
fn read_json(path: &Path) -> Option<Map<String, Value>> {
    let text = std::fs::read_to_string(path).ok()?;
    match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(Value::Object(values)) => Some(values),
        _ => {
            log(&format!(
                "{} is not a preferences file; ignored",
                path.display()
            ));
            None
        }
    }
}

/// The settings file Qt wrote for PTMGenerator2 0.1. Keys outside a named section are under
/// `[General]`. Structured values such as `@Rect(...)` are dropped.
fn read_ini(path: &Path) -> Option<Map<String, Value>> {
    let text = String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned();
    let mut found = Preferences::default();
    let mut section = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = if name == "General" {
                String::new()
            } else {
                format!("{name}/")
            };
        } else if let Some((key, value)) = line.split_once('=') {
            let value = value.trim().trim_matches('"');
            if !line.starts_with(';') && !value.is_empty() && !value.starts_with('@') {
                found.set(&format!("{section}{}", key.trim()), value.into());
            }
        }
    }
    Some(found.values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use serde_json::json;

    #[test]
    fn keys_nest_and_the_file_is_readable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("made/up/preferences.json");
        let mut preferences = Preferences::open_at(&path, &[]);
        preferences.set("WindowGeometry/MainWindow", json!([1, 2, 3, 4]));
        preferences.set("note", "한국어".into());
        preferences.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("한국어") && text.ends_with("}\n"));
        let again = Preferences::open_at(&path, &[]);
        assert_eq!(
            again.get("WindowGeometry/MainWindow"),
            Some(&json!([1, 2, 3, 4]))
        );
        assert_eq!(again.get("note/deeper"), None);
        assert_eq!(
            std::fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1
        );
    }

    #[test]
    fn a_corrupt_file_means_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        for text in ["{not json", "[1, 2]", ""] {
            std::fs::write(&path, text).unwrap();
            let loaded = Settings::load(&Preferences::open_at(&path, &[]));
            assert_eq!(loaded, Settings::default());
        }
    }

    #[test]
    fn the_predecessor_is_copied_once_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let (new, old) = (
            dir.path().join("3/preferences.json"),
            dir.path().join("2.json"),
        );
        let original = r#"{"serial_port": "COM4", "fitter": "external", "ptm_fitter": "x.exe"}"#;
        std::fs::write(&old, original).unwrap();

        let mut preferences = Preferences::open_at(&new, std::slice::from_ref(&old));
        assert_eq!(preferences.get("serial_port"), Some(&json!("COM4")));
        assert_eq!(
            preferences.get("fitter"),
            None,
            "there is no external fitter here"
        );
        assert_eq!(std::fs::read_to_string(&old).unwrap(), original);

        // A setting changed since then must not come back.
        preferences.set("serial_port", Value::Null);
        preferences.save().unwrap();
        assert_eq!(Preferences::open_at(&new, &[old]).get("serial_port"), None);
    }

    #[test]
    fn the_qt_settings_of_0_1() {
        let dir = tempfile::tempdir().unwrap();
        let ini = dir.path().join("PTMGenerator2.ini");
        std::fs::write(
            &ini,
            "[General]\r\nserial_port=COM7\r\nNumber_of_LEDs=48\r\nlanguage=ko\r\n\r\n\
             [WindowGeometry]\r\nMainWindow=@Rect(1 2 3 4)\r\nRememberGeometry=false\r\n",
        )
        .unwrap();
        let missing = dir.path().join("missing.json");
        let preferences = Preferences::open_at(&dir.path().join("new.json"), &[missing, ini]);
        let settings = Settings::load(&preferences);
        assert_eq!(settings.serial_port.as_deref(), Some("COM7"));
        assert_eq!(settings.number_of_leds, 48);
        assert!(!settings.remember_geometry);
        assert_eq!(settings.geometry, Settings::default().geometry);
    }
}
