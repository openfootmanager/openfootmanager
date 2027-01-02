//! The save index names files, and never decides more than that (#1709).
//!
//! An entry can name a file outside the saves folder only when the index was edited by hand: that
//! file is not the game's to read, change or delete. And two files can hold one career, so an index
//! that starts to name the other during play must not send the player's progress there.
//!
//! The saves are v0.2.0's own (`tests/fixtures/v0.2.0-save/`, see `v020_save_loads.rs`), which this
//! build upgrades when it opens them: a file opened by mistake is a changed file.

use std::fs;
use std::path::{Path, PathBuf};

use db::save_index::{SaveEntry, SaveIndex, load_index, write_index};
use db::save_manager::SaveManager;
use domain::stats::StatsState;

const SAVE_ID: &str = "9b783b8b-aaf6-4d49-af7d-9f89a13ab4d4";
/// Later than any time a test run stamps.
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
        names_known: false,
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

/// Given an index whose entry names a link to a save outside the folder
/// When the career is listed, loaded, saved, and then deleted
/// Then it is not found, and the save outside and the link to it are as they were
#[cfg(unix)]
#[test]
fn a_link_to_a_save_outside_the_folder_is_never_followed() {
    let edited = EditedIndex::write(|index, _| index.add(entry_naming("linked.db")));
    let link = edited.dir.path().join("saves/linked.db");
    std::os::unix::fs::symlink(&edited.outside, &link).expect("a link");
    let own = tempfile::tempdir().expect("a temp dir");
    v020_save_at(&own.path().join(format!("{SAVE_ID}.db")));
    let (game, stats) = SaveManager::init(own.path())
        .expect("the saves folder opens")
        .load_career(SAVE_ID)
        .expect("a career to save");
    let mut manager = edited.manager();
    let not_found = Some(format!("be.error.saveNotFound?saveId={SAVE_ID}"));

    manager.load_saves().expect("the saves are listed");
    assert_eq!(manager.load_game(SAVE_ID).err(), not_found);
    assert_eq!(manager.load_stats_state(SAVE_ID).err(), not_found);
    assert_eq!(manager.save_db_path(SAVE_ID), None);
    assert_eq!(manager.save_stats_state(&stats, SAVE_ID).err(), not_found);
    assert_eq!(manager.save_game(&game, SAVE_ID).err(), not_found);
    assert_eq!(
        manager.save_game_with_stats(&game, &stats, SAVE_ID).err(),
        not_found
    );
    assert_eq!(manager.delete_save(SAVE_ID), Ok(true));

    edited.assert_the_file_outside_is_as_it_was();
    assert!(link.is_symlink());
}

/// Given an entry that names a file outside the folder and claims later play, and a save of the same
///       career in the folder that is tried again and that this build lists but refuses to load
/// When the saves are listed
/// Then the save in the folder is the one listed
#[test]
fn a_file_outside_the_folder_never_beats_a_save_in_it() {
    let edited = EditedIndex::write(|index, outside| {
        index.add(entry_naming(outside));
        index.unread_files.push("own.db".to_string());
    });
    let own = edited.dir.path().join("saves/own.db");
    v020_save_at(&own);
    db::game_database::GameDatabase::open(&own)
        .expect("the save opens")
        .conn()
        .execute("UPDATE game_meta SET save_format_version = 99999", [])
        .expect("a save from a newer build");

    let listed = edited.manager().load_saves().expect("the saves are listed");

    edited.assert_the_file_outside_is_as_it_was();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].db_filename, "own.db");
}

/// Given an entry that names a file outside the folder, renamed by another window since this one read
///       the list
/// When the career is deleted
/// Then the entry goes, and the file is as it was
#[test]
fn an_entry_for_a_file_outside_the_folder_is_deleted_after_another_window_changed_it() {
    let edited = EditedIndex::write(|index, outside| index.add(entry_naming(outside)));
    let mut manager = edited.manager();
    let index_path = edited.dir.path().join("saves/save_index.json");
    let mut index = load_index(&index_path)
        .expect("the index reads")
        .expect("an index");
    index.saves[0].name = "Renamed".to_string();
    write_index(&index_path, &index).expect("another window's write");

    assert_eq!(manager.delete_save(SAVE_ID), Ok(true));

    edited.assert_the_file_outside_is_as_it_was();
    let index = load_index(&index_path)
        .expect("the index reads")
        .expect("an index");
    assert!(index.saves.is_empty());
}

/// Given a career with a folder where its file should be
/// When it is loaded, saved, and then deleted
/// Then each fails, the folder is as it was, and the career stays in the list
#[test]
fn a_folder_where_a_save_should_be_is_never_changed() {
    let edited = EditedIndex::write(|index, _| index.add(entry_naming("folder.db")));
    let folder = edited.dir.path().join("saves/folder.db");
    fs::create_dir(&folder).expect("a folder");
    fs::write(folder.join("inside"), b"kept").expect("a file in it");
    let own = tempfile::tempdir().expect("a temp dir");
    v020_save_at(&own.path().join(format!("{SAVE_ID}.db")));
    let (game, stats) = SaveManager::init(own.path())
        .expect("the saves folder opens")
        .load_career(SAVE_ID)
        .expect("a career to save");
    let mut manager = edited.manager();

    assert!(manager.load_career(SAVE_ID).is_err());
    assert!(
        manager
            .save_game_with_stats(&game, &stats, SAVE_ID)
            .is_err()
    );
    assert_eq!(
        manager.delete_save(SAVE_ID).err().as_deref(),
        Some("be.error.saveDeleteFailed")
    );

    let inside: Vec<_> = fs::read_dir(&folder).expect("the folder").collect();
    assert_eq!(inside.len(), 1);
    assert_eq!(fs::read(folder.join("inside")).expect("its file"), b"kept");
    assert_eq!(manager.list_saves().len(), 1);
}

/// Given an index whose entry names another career's journal, or the lock beside the index
/// When that entry is deleted
/// Then the file stays, and only the entry goes
#[test]
fn deleting_an_entry_never_deletes_a_file_that_is_no_save() {
    for file_name in ["other.db-journal", "save_index.lock"] {
        let edited = EditedIndex::write(|index, _| index.add(entry_naming(file_name)));
        let file = edited.dir.path().join("saves").join(file_name);
        fs::write(&file, b"kept").expect("the file");
        let mut manager = edited.manager();

        assert_eq!(manager.delete_save(SAVE_ID), Ok(true), "{file_name}");

        assert_eq!(fs::read(&file).expect("the file stays"), b"kept");
        assert!(manager.list_saves().is_empty());
    }
}

fn first_name_in(save: &Path) -> String {
    rusqlite::Connection::open(save)
        .expect("the save opens")
        .query_row(
            "SELECT first_name FROM managers
             WHERE id = (SELECT manager_id FROM game_meta)",
            [],
            |row| row.get(0),
        )
        .expect("the career's manager")
}

/// Given a career in play, and a newer copy of it that could not be read when it was loaded
/// When the copy becomes readable, the saves are listed, and the career is saved
/// Then the career is saved to the file it was loaded from, and the copy is as it was
#[test]
fn listing_during_play_does_not_send_the_career_to_another_copy() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let saves = dir.path().join("saves");
    let own = saves.join(format!("{SAVE_ID}.db"));
    let copy = saves.join("copy.db");
    v020_save_at(&own);
    v020_save_at(&copy);
    rusqlite::Connection::open(&copy)
        .expect("the copy opens")
        .execute("UPDATE game_meta SET last_played_at = ?1", [LATER])
        .expect("the copy is played later");
    let copy_before = fs::read(&copy).expect("the copy's bytes");
    // A write-ahead log beside a save keeps it from being read until it is gone.
    let log = saves.join("copy.db-wal");
    fs::write(&log, b"").expect("a log beside the copy");
    let mut manager = SaveManager::init(&saves).expect("the saves folder opens");
    manager.load_saves().expect("the saves are listed");
    assert_eq!(manager.unread_save_files(), ["copy.db"]);
    let mut game = manager.load_game(SAVE_ID).expect("the career loads");
    let stats = manager.load_stats_state(SAVE_ID).expect("its stats load");

    fs::remove_file(&log).expect("the log goes");
    let listed = manager.load_saves().expect("the saves are listed again");
    assert_eq!(listed[0].db_filename, "copy.db", "the copy took the entry");
    game.manager.first_name = "Played On".to_string();
    game.sync_user_manager_record();
    manager
        .save_game_with_stats(&game, &stats, SAVE_ID)
        .expect("the career is saved");

    assert!(
        fs::read(&copy).expect("the copy's bytes") == copy_before,
        "the career was saved over the other copy"
    );
    assert_eq!(first_name_in(&own), "Played On");
    let index = load_index(&saves.join("save_index.json"))
        .expect("the index reads")
        .expect("an index");
    assert_eq!(index.saves.len(), 1);
}

/// Given a career in play that is still listed, and whose file is gone
/// When its statistics alone are saved, it is loaded, and then the whole game is saved
/// Then the first two find no save and make no file, and the last writes the career again
#[test]
fn only_a_full_save_writes_a_missing_file_again() {
    let saves = tempfile::tempdir().expect("a temp dir");
    let own = saves.path().join(format!("{SAVE_ID}.db"));
    v020_save_at(&own);
    let mut manager = SaveManager::init(saves.path()).expect("the saves folder opens");
    let (mut game, stats) = manager.load_career(SAVE_ID).expect("the career loads");
    fs::remove_file(&own).expect("the file goes");
    let not_found = Some(format!("be.error.saveNotFound?saveId={SAVE_ID}"));

    assert_eq!(manager.save_stats_state(&stats, SAVE_ID).err(), not_found);
    assert_eq!(manager.load_career(SAVE_ID).err(), not_found);
    assert!(!own.exists());

    game.manager.first_name = "Played On".to_string();
    game.sync_user_manager_record();
    manager
        .save_game_with_stats(&game, &stats, SAVE_ID)
        .expect("the career is saved");
    let (_, saved) = manager.load_career(SAVE_ID).expect("it loads again");
    assert_eq!(first_name_in(&own), "Played On");
    assert_eq!(saved.team_matches().len(), stats.team_matches().len());
}

/// A career in play from its own file, while the list has since come to name a newer copy of it that
/// holds no match statistics.
struct CopyListedDuringPlay {
    _dir: tempfile::TempDir,
    manager: SaveManager,
    own: PathBuf,
    copy: PathBuf,
    copy_before: Vec<u8>,
    matches_played: usize,
}

impl CopyListedDuringPlay {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temp dir");
        let elsewhere = dir.path().join("elsewhere");
        let made = elsewhere.join(format!("{SAVE_ID}.db"));
        v020_save_at(&made);
        let mut maker = SaveManager::init(&elsewhere).expect("the folder opens");
        let (game, _) = maker.load_career(SAVE_ID).expect("the career loads");
        maker
            .save_game_with_stats(&game, &StatsState::default(), SAVE_ID)
            .expect("the copy is saved with no statistics");
        rusqlite::Connection::open(&made)
            .expect("the copy opens")
            .execute("UPDATE game_meta SET last_played_at = ?1", [LATER])
            .expect("the copy is played later");

        let saves = dir.path().join("saves");
        let own = saves.join(format!("{SAVE_ID}.db"));
        v020_save_at(&own);
        let mut manager = SaveManager::init(&saves).expect("the saves folder opens");
        let (_, stats) = manager.load_career(SAVE_ID).expect("the career loads");
        assert!(stats.team_matches().next().is_some());
        let copy = saves.join("copy.db");
        fs::copy(&made, &copy).expect("the copy");
        fs::remove_file(saves.join("save_index.json")).expect("the list goes");
        manager.reread_index().expect("the list is made again");
        assert_eq!(manager.list_saves()[0].db_filename, "copy.db");
        Self {
            copy_before: fs::read(&copy).expect("the copy's bytes"),
            matches_played: stats.team_matches().len(),
            _dir: dir,
            manager,
            own,
            copy,
        }
    }

    fn assert_the_copy_is_as_it_was(&self) {
        assert!(
            fs::read(&self.copy).expect("the copy's bytes") == self.copy_before,
            "the career was saved over the other copy"
        );
    }
}

/// Given a career in play, and a list that has since come to name another copy of it
/// When its statistics are read
/// Then they are those of the career in play
#[test]
fn statistics_are_read_from_the_file_in_play() {
    let mut playing = CopyListedDuringPlay::new();

    let stats = playing
        .manager
        .load_stats_state(SAVE_ID)
        .expect("its stats");

    assert_eq!(stats.team_matches().len(), playing.matches_played);
}

/// Given a career in play, and a list that has since come to name another copy of it
/// When its statistics alone are saved
/// Then they go to the file in play, and the copy is as it was
#[test]
fn statistics_are_saved_to_the_file_in_play() {
    let mut playing = CopyListedDuringPlay::new();
    let stats = playing
        .manager
        .load_stats_state(SAVE_ID)
        .expect("its stats");
    let mut teams: Vec<_> = stats.team_matches().map(|r| r.into_owned()).collect();
    teams.pop();
    let stats = StatsState::from_records(vec![], teams);

    playing
        .manager
        .save_stats_state(&stats, SAVE_ID)
        .expect("the statistics are saved");

    playing.assert_the_copy_is_as_it_was();
    let saved = playing
        .manager
        .load_stats_state(SAVE_ID)
        .expect("its stats");
    assert_eq!(saved.team_matches().len(), playing.matches_played - 1);
}

/// Given a career in play, and a list that has since come to name another copy of it
/// When the game alone is saved
/// Then it goes to the file in play, and the copy is as it was
#[test]
fn the_game_alone_is_saved_to_the_file_in_play() {
    let mut playing = CopyListedDuringPlay::new();
    let elsewhere = tempfile::tempdir().expect("a temp dir");
    v020_save_at(&elsewhere.path().join(format!("{SAVE_ID}.db")));
    let mut game = SaveManager::init(elsewhere.path())
        .expect("the folder opens")
        .load_game(SAVE_ID)
        .expect("a career to save");
    game.manager.first_name = "Played On".to_string();
    game.sync_user_manager_record();

    playing
        .manager
        .save_game(&game, SAVE_ID)
        .expect("the career is saved");

    playing.assert_the_copy_is_as_it_was();
    assert_eq!(first_name_in(&playing.own), "Played On");
}
