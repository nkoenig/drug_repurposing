//! Helpers for this crate's unit tests.

use std::path::PathBuf;
use tempfile::TempDir;

/// A path that does not exist yet, inside a directory that is removed with
/// everything under it when the returned guard drops -- on panic as well as
/// on success. Keep the guard bound (`let (_tmp, p)`, never `let (_, p)`)
/// for as long as the path is used.
pub fn scratch(name: &str) -> (TempDir, PathBuf) {
    let dir = tempfile::Builder::new()
        .prefix(&format!("dr-{name}-"))
        .tempdir()
        .unwrap();
    let path = dir.path().join(name);
    (dir, path)
}
