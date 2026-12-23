//! Load-bearing identifiers (guides/branding.md §2, desktop/file-locations.md §6).
//!
//! These are keys, not labels: config and data paths, the installer and macOS derive
//! from them. Changing one after the first release splits the installed base.
//! Define them here only and derive everything else.

/// Vendor (brand) segment of install, config and data paths.
pub const VENDOR: &str = "PaleoBytes";

/// Application name.
pub const APP_NAME: &str = "PTMGenerator3";

/// The Python application this one was ported from; its preferences are imported once.
pub const PREDECESSOR: &str = "PTMGenerator2";

/// macOS bundle identifier (`CFBundleIdentifier`).
pub const BUNDLE_ID: &str = "com.paleobytes.ptmgenerator3";

/// Windows installer `AppId`. A fresh GUID, deliberately not PTMGenerator2's, so both can
/// be installed side by side. installer/PTMGenerator3.iss.template repeats it; a test
/// checks that the two agree.
pub const INSTALLER_APP_ID: &str = "{22C698CA-27BF-4201-BCA0-B86882843224}";

pub const TAGLINE: &str = "Automated Polynomial Texture Mapping capture";
pub const COPYRIGHT: &str = "© 2018-2026 Jikhan Jung";
pub const LICENSE: &str = "MIT";
pub const HOMEPAGE: &str = env!("CARGO_PKG_REPOSITORY");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_id_is_lowercase_vendor_and_app() {
        let expected = format!("com.{}.{}", VENDOR.to_lowercase(), APP_NAME.to_lowercase());
        assert_eq!(BUNDLE_ID, expected);
    }

    #[test]
    fn the_installer_template_uses_the_same_app_id() {
        let template = include_str!("../../../installer/PTMGenerator3.iss.template");
        // Inno escapes a literal "{" by doubling it.
        let expected = format!("AppId={{{INSTALLER_APP_ID}");
        assert!(template.lines().any(|line| line == expected));
        assert!(
            !template.contains("3AF7491F"),
            "that is PTMGenerator2's AppId"
        );
    }
}
