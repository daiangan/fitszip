//! Gives fitszip-gui its icon and version in Windows. Without the feature `gui`, it does nothing.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(feature = "gui")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new().set_icon("assets/icon.ico").set("ProductName", "fitszip").set("FileDescription", "fitszip").compile().expect("resource compiler");
    }
}
