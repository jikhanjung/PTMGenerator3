//! PTMGenerator3 core: everything that can run without a window.
//!
//! A port of PTMGenerator2's `core/` package. No GUI dependency, ever: the capture policy,
//! the serial protocol, the file formats and the fit are tested headless on every OS.

pub mod build_info;
pub mod capture_session;
pub mod capture_table;
pub mod capture_worker;
pub mod fit;
pub mod generate;
pub mod i18n;
pub mod identity;
pub mod images;
pub mod lights;
pub mod logging;
pub mod paths;
pub mod preferences;
pub mod ptm;
pub mod self_test;
pub mod serial;
pub mod settings;

/// The workspace version, the only one there is.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
