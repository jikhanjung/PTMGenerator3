//! Which build this is, not just which version.
//!
//! CI sets the variables when it builds; a local build says so instead of inventing a
//! plausible-looking number.

use crate::VERSION;

pub const BUILD_NUMBER: &str = match option_env!("PTMGENERATOR3_BUILD_NUMBER") {
    Some(n) => n,
    None => "local",
};
pub const BUILD_DATE: &str = match option_env!("PTMGENERATOR3_BUILD_DATE") {
    Some(d) => d,
    None => "development",
};
pub const COMMIT: &str = match option_env!("PTMGENERATOR3_COMMIT") {
    Some(c) => c,
    None => "unknown",
};

/// One line, e.g. `0.1.0 (build 412, 2026-12-23, 1c0ada8)`.
pub fn summary() -> String {
    format!("{VERSION} (build {BUILD_NUMBER}, {BUILD_DATE}, {COMMIT})")
}
