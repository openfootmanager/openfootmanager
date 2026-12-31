//! TEST-ONLY: a saves folder as v0.2.0 left it, for a test that needs this crate's own hooks
//! (`tests/fixtures/v0.2.0-save/`, see `tests/v020_save_loads.rs`).

use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const SAVE_ID: &str = "9b783b8b-aaf6-4d49-af7d-9f89a13ab4d4";

/// The folder, with one career in it, and that career's file.
pub(crate) fn v020_saves() -> (tempfile::TempDir, PathBuf) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v0.2.0-save/saves");
    let saves = tempfile::tempdir().expect("a temp dir");
    for entry in fs::read_dir(fixture).expect("the fixture's saves folder") {
        let entry = entry.expect("an entry");
        fs::copy(entry.path(), saves.path().join(entry.file_name())).expect("a copied file");
    }
    let career = saves.path().join(format!("{SAVE_ID}.db"));
    (saves, career)
}
