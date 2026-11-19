// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! Embeds the icon and the version information in the Windows executable, so
//! Explorer, the taskbar and the file properties show Solidify instead of a
//! generic program. The icon is `assets/icons/solidify.ico`, built from the logo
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
//!
//! The third thing it does is to say which commit is being built (`SOLIDIFY_GIT`: the short
//! hash, `-dirty` when tracked files have changed, or `unknown`), so that a report of a
//! problem names the test build it comes from: every build says 0.1.0.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icons/solidify.ico");
    println!("cargo:rustc-check-cfg=cfg(xdg)");
    println!("cargo:rustc-env=SOLIDIFY_GIT={}", git_commit());
    // The target, not the host, decides: this script runs on the host.
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if std::env::var_os("CARGO_CFG_UNIX").is_some()
        && !matches!(os.as_str(), "macos" | "ios" | "android")
    {
        println!("cargo:rustc-cfg=xdg");
    }
    embed_windows_resources();
}

/// The commit being built: `ab12cd3`, `ab12cd3-dirty` (a tracked file differs from it) or
/// `unknown`: no `git`, not a git checkout, or a checkout of another project that happens to
/// hold this folder (a tarball unpacked inside a repository). It never fails the build.
fn git_commit() -> String {
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from);
    manifest
        .and_then(|manifest| commit_of(&manifest))
        .unwrap_or_else(|| "unknown".to_string())
}

/// What `git` prints for `args`, run in `folder`; `None` if it is missing or fails.
fn git(folder: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn commit_of(manifest: &Path) -> Option<String> {
    // The workspace is two folders up (`crates/solidify-gui`), and git must say the same.
    let root = manifest.parent()?.parent()?.canonicalize().ok()?;
    let top = PathBuf::from(git(manifest, &["rev-parse", "--show-toplevel"])?);
    if top.canonicalize().ok()? != root {
        return None;
    }
    let hash = git(manifest, &["rev-parse", "--short", "HEAD"]).filter(|hash| !hash.is_empty())?;
    let dirty = git(manifest, &["status", "--porcelain", "--untracked-files=no"])
        .is_some_and(|changes| !changes.is_empty());

    // What can change the answer: the commit that HEAD names (HEAD itself, and the branch that
    // it points to). The index is not watched: `git status`, `git add` and a plain `git diff`
    // refresh it, and the window would be built again each time with the same answer. Whether
    // tracked files differ is looked at again when the sources change (below). A worktree has
    // a `.git` file, not a folder, and keeps HEAD apart from the branches: ask git where each
    // of them is.
    let mut watched = vec!["HEAD".to_string(), "packed-refs".to_string()];
    watched.extend(git(manifest, &["symbolic-ref", "-q", "HEAD"]));
    for name in watched {
        if let Some(path) = git(manifest, &["rev-parse", "--git-path", &name]) {
            let path = manifest.join(path);
            if path.exists() {
                println!("cargo:rerun-if-changed={}", path.display());
            }
        }
    }
    // Whether the tree is dirty changes with any edit of the code.
    for folder in [
        "src",
        "../solidify-core/src",
        "../solidify-view/src",
        "../../Cargo.lock",
    ] {
        println!("cargo:rerun-if-changed={folder}");
    }
    Some(if dirty { format!("{hash}-dirty") } else { hash })
}

#[cfg(windows)]
fn embed_windows_resources() {
    // The target, not the host, decides: this script runs on the host.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resources = winresource::WindowsResource::new();
    resources
        .set_icon("assets/icons/solidify.ico")
        .set("ProductName", "Solidify")
        .set("FileDescription", "Solidify, STL to CAD converter")
        .set("InternalName", "solidify-gui")
        .set("OriginalFilename", "solidify-gui.exe")
        .set(
            "LegalCopyright",
            "Copyright (c) 2026 Edoardo Guerra. GNU GPL version 3 or later",
        );
    if let Err(error) = resources.compile() {
        println!("cargo:warning=the icon was not embedded in the executable: {error}");
    }
}

#[cfg(not(windows))]
fn embed_windows_resources() {}
