//! Embeds the icon and the version information in the Windows executable, so
//! Explorer, the taskbar and the file properties show openSTL instead of a
//! generic program. The icon is `assets/icons/openstl.ico`, built from the logo
//! by `scripts/make_icons.py`.
//!
//! It is a nicety, never a reason to fail: if the resource compiler is missing
//! (it comes with the Windows SDK, part of the Visual Studio Build Tools) the
//! build goes on with a warning and the program simply has no icon in Explorer.
//! The window itself gets its icon at run time (see `app.rs`).
//!
//! It also defines the `xdg` configuration for the systems that follow the
//! freedesktop conventions (Linux and the BSDs: every Unix but macOS), where the
//! window needs code of its own (X11 or Wayland, the desktop portal, the
//! desktop's look).
//!
//! Only builds made on Windows embed the icon. A cross-compiling build (from Linux, with
//! `cargo-zigbuild`, say) has no resource compiler and skips this step.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icons/openstl.ico");
    println!("cargo:rustc-check-cfg=cfg(xdg)");
    // The target, not the host, decides: this script runs on the host.
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if std::env::var_os("CARGO_CFG_UNIX").is_some()
        && !matches!(os.as_str(), "macos" | "ios" | "android")
    {
        println!("cargo:rustc-cfg=xdg");
    }
    embed_windows_resources();
}

#[cfg(windows)]
fn embed_windows_resources() {
    // The target, not the host, decides: this script runs on the host.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resources = winresource::WindowsResource::new();
    resources
        .set_icon("assets/icons/openstl.ico")
        .set("ProductName", "openSTL")
        .set("FileDescription", "openSTL, STL to CAD converter")
        .set("InternalName", "openstl-gui")
        .set("OriginalFilename", "openstl-gui.exe")
        .set("LegalCopyright", "Apache License 2.0");
    if let Err(error) = resources.compile() {
        println!("cargo:warning=the icon was not embedded in the executable: {error}");
    }
}

#[cfg(not(windows))]
fn embed_windows_resources() {}
