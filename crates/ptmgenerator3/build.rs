//! Puts the icon and the version into the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/PTMGenerator3.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("../../assets/PTMGenerator3.ico")
        .set("ProductName", "PTMGenerator3")
        .set("FileDescription", "PTMGenerator3")
        .set("CompanyName", "PaleoBytes")
        .set("LegalCopyright", "© 2018-2026 Jikhan Jung");
    if let Err(e) = resource.compile() {
        // A program without its icon still works; a build that hides why it has none does not.
        panic!("could not compile the Windows resources: {e}");
    }
}
