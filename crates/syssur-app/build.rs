#[cfg(windows)]
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=../../packaging/icons/syssur.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../packaging/icons/syssur.ico");
    res.set("ProductName", "Syssur");
    res.set(
        "FileDescription",
        "Syssur — SysML v2 Systems Modeling Workbench",
    );
    res.set("LegalCopyright", "MIT OR Apache-2.0");
    if let Err(err) = res.compile() {
        println!("cargo:warning=winresource skipped: {err}");
    }
}

#[cfg(not(windows))]
fn main() {}
