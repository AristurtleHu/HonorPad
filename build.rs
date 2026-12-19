// Generates the exe icon resource (reuses the drawing in src/icon.rs so tray/window/exe icons match).
use std::path::PathBuf;

#[path = "src/icon.rs"]
mod icon;

fn main() {
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico_path = out_dir.join("honorpad.ico");
    std::fs::write(&ico_path, icon::ico_bytes()).expect("write icon");

    // Only compile the resource on Windows; skip on non-Windows.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut res = winresource::WindowsResource::new();
    res.set_icon(ico_path.to_str().expect("utf-8 path"));
    res.set("ProductName", "HonorPad");
    res.set("FileDescription", "HONOR MagicBook Art 14 触控板设置");
    res.set("FileVersion", env!("CARGO_PKG_VERSION"));
    res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
    if let Err(err) = res.compile() {
        panic!("failed to compile Windows resource: {err}");
    }
}
