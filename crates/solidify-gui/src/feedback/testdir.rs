// Copyright (c) 2026 Edoardo Guerra
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional terms (GPLv3 section 7): see the file NOTICE.

//! A folder for a test that is removed when the test ends, also when it fails (a test that
//! fails halfway must not leave its files in the temporary folder).

use std::ops::Deref;
use std::path::{Path, PathBuf};

/// A folder of the test's own, empty, removed when this is dropped.
pub(crate) struct TempDir(PathBuf);

impl TempDir {
    /// A new empty folder in the temporary folder, called `solidify_gui_test_<tag>_<pid>_<n>`.
    pub(crate) fn new(tag: &str) -> TempDir {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "solidify_gui_test_{tag}_{}_{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder in the temporary folder");
        TempDir(dir)
    }

    /// The folder, as an owned path.
    pub(crate) fn path(&self) -> PathBuf {
        self.0.clone()
    }
}

impl Deref for TempDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_there_while_the_guard_lives_and_gone_after_even_a_failure() {
        let path;
        {
            let dir = TempDir::new("guard");
            path = dir.path();
            std::fs::write(dir.join("file"), "x").unwrap();
            assert!(path.join("file").exists());
        }
        assert!(!path.exists());
        // A test that panics leaves nothing either: the guard is dropped while it unwinds.
        let kept = std::panic::catch_unwind(|| {
            let dir = TempDir::new("guard_panic");
            std::fs::write(dir.join("file"), "x").unwrap();
            let moved = dir.path();
            let _ = std::panic::catch_unwind(|| ());
            std::panic::panic_any(moved);
        })
        .unwrap_err()
        .downcast::<PathBuf>()
        .unwrap();
        assert!(!kept.exists(), "{kept:?}");
    }
}
