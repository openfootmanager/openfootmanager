//! The save index names files, and never decides more than that (#1709).
//!
//! An entry can name a file outside the saves folder only when the index was edited by hand: that
//! file is not the game's to read, change or delete.
//!
//! The saves are v0.2.0's own (`tests/fixtures/v0.2.0-save/`, see `v020_save_loads.rs`), which this
//! build upgrades when it opens them: a file opened by mistake is a changed file.

use std::fs;
use std::path::{Path, PathBuf};

use db::save_index::{SaveEntry, SaveIndex, write_index};
use db::save_manager::SaveManager;

const SAVE_ID: &str = "9b783b8b-aaf6-4d49-af7d-9f89a13ab4d4";
const LATER: &str = "2099-03-01T18:00:00+00:00";

fn v020_save_at(path: &Path) -> Vec<u8> {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v0.2.0-save/saves")
        .join(format!("{SAVE_ID}.db"));
    fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
    fs::copy(fixture, path).expect("a copied save");
    fs::read(path).expect("the save's bytes")
}

/// An entry with no team name: a listing opens the file it names to fill the name in.
fn entry_naming(db_filename: &str) -> SaveEntry {
    SaveEntry {
        id: SAVE_ID.to_string(),
        name: "Fixture Career".to_string(),
        manager_name: "Fixture Manager".to_string(),
        team_name: String::new(),
        db_filename: db_filename.to_string(),
        checksum: String::new(),
        created_at: LATER.to_string(),
        last_played_at: LATER.to_string(),
        copied_from_played_at: String::new(),
    }
}

/// A saves folder whose index names, by its whole path, a save in another folder.
struct EditedIndex {
    dir: tempfile::TempDir,
    outside: PathBuf,
    before: Vec<u8>,
}

impl EditedIndex {
    fn write(edit: impl FnOnce(&mut SaveIndex, &str)) -> Self {
        let dir = tempfile::tempdir().expect("a temp dir");
        let outside = dir.path().join("elsewhere").join(format!("{SAVE_ID}.db"));
        let before = v020_save_at(&outside);
        fs::create_dir_all(dir.path().join("saves")).expect("the saves folder");
        let mut index = SaveIndex::new();
        edit(&mut index, outside.to_str().expect("a text path"));
        write_index(&dir.path().join("saves/save_index.json"), &index).expect("the index");
        Self {
            dir,
            outside,
            before,
        }
    }

    fn manager(&self) -> SaveManager {
        SaveManager::init(&self.dir.path().join("saves")).expect("the saves folder opens")
    }

    fn assert_the_file_outside_is_as_it_was(&self) {
        assert!(
            fs::read(&self.outside).expect("the file is still there") == self.before,
            "the file outside the saves folder changed"
        );
    }
}

/// Given an index whose entry names a file by its whole path, with no team name
/// When the saves are listed
/// Then that file is as it was, and the entry keeps the name it had, as one that cannot be read
#[test]
fn listing_never_opens_a_file_outside_the_saves_folder() {
    let edited = EditedIndex::write(|index, outside| index.add(entry_naming(outside)));

    let listed = edited.manager().load_saves().expect("the saves are listed");

    edited.assert_the_file_outside_is_as_it_was();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].team_name, "");
}

/// Given an index that names a file outside the folder as one to be tried again
/// When the saves are listed
/// Then that file is as it was, not listed, and no longer named
#[test]
fn an_unread_file_outside_the_saves_folder_is_forgotten() {
    let edited = EditedIndex::write(|index, outside| index.unread_files.push(outside.to_string()));
    let mut manager = edited.manager();

    let listed = manager.load_saves().expect("the saves are listed");

    edited.assert_the_file_outside_is_as_it_was();
    assert!(listed.is_empty(), "{listed:?}");
    assert!(manager.unread_save_files().is_empty());
}

/// Given an index whose entry names a file by its whole path
/// When the career is loaded, and then deleted
/// Then it is not found, and deleting it forgets the entry and leaves the file as it was
#[test]
fn a_file_outside_the_saves_folder_is_neither_loaded_nor_deleted() {
    let edited = EditedIndex::write(|index, outside| index.add(entry_naming(outside)));
    let mut manager = edited.manager();
    let not_found = Some(format!("be.error.saveNotFound?saveId={SAVE_ID}"));

    assert_eq!(manager.load_game(SAVE_ID).err(), not_found);
    assert_eq!(manager.load_stats_state(SAVE_ID).err(), not_found);
    edited.assert_the_file_outside_is_as_it_was();

    assert_eq!(manager.delete_save(SAVE_ID), Ok(true));
    edited.assert_the_file_outside_is_as_it_was();
    assert!(manager.list_saves().is_empty());
}
