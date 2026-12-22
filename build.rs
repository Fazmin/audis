//! Gives `audis.exe` its icon and version details. Does nothing for other targets.
fn main() {
    println!("cargo:rerun-if-changed=build/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("build/icon.ico");
    res.set("ProductName", "Audis");
    res.set("FileDescription", "Audis");
    if let Err(e) = res.compile() {
        println!("cargo:warning=no icon embedded in audis.exe: {e}");
    }
}
