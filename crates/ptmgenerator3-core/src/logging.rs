//! The day's log file. A windowed build has no console, so this is the only record of a
//! capture that went wrong. One file per day, appended to, never overwritten.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};

use crate::paths;

static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();
static WRITING: Mutex<()> = Mutex::new(());

/// Starts writing to the log directory; until then lines only go to stdout.
pub fn init() {
    let directory = paths::log_dir();
    if let Err(e) = std::fs::create_dir_all(&directory) {
        log(&format!("Could not create {}: {e}", directory.display()));
    }
    let _ = DIRECTORY.set(directory);
}

/// Never fails: a log that cannot be written must not stop a capture.
pub fn log(message: &str) {
    let now = chrono::Local::now();
    let line = format!("{} {message}\n", now.format("%H:%M:%S%.3f"));
    let _guard = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let _ = std::io::stdout().write_all(line.as_bytes());
    if let Some(directory) = DIRECTORY.get() {
        // Opened per line: there are few, and a run may last past midnight.
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(directory.join(paths::log_name(now.date_naive())))
            .and_then(|mut file| file.write_all(line.as_bytes()));
    }
}
