//! Version consistency (desktop/packaging-release.md §5): the binary reports the workspace
//! version, and CHANGELOG.md has a section for it.

use std::process::Command;

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[test]
fn binary_reports_workspace_version() {
    let out = Command::new(env!("CARGO_BIN_EXE_PTMGenerator3"))
        .arg("--version")
        .output()
        .unwrap_or_else(|e| panic!("could not run PTMGenerator3: {e}"));
    assert!(out.status.success());
    let printed = String::from_utf8_lossy(&out.stdout);
    assert_eq!(printed.trim(), format!("PTMGenerator3 {VERSION}"));
}

#[test]
fn changelog_has_a_section_for_the_current_version() {
    let changelog = include_str!("../../../CHANGELOG.md");
    let heading = format!("## [{VERSION}]");
    assert!(
        changelog.lines().any(|l| l.starts_with(&heading)),
        "CHANGELOG.md has no `{heading}` section"
    );
}
