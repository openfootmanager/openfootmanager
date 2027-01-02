//! Rebuilding a missing save index only reads the saves folder (#1617, item 8).
//!
//! A build with no `save_index.json` lists its saves by opening every `.db` in the folder. Opening
//! a save migrates it, so the rebuild used to upgrade each file it listed, and to follow a link the
//! player made to the other build's save: listing alone made that save unreadable to the build it
//! came from. The maintainer's ruling: the rebuild skips anything that is not a regular file, and
//! changes no file it reads. An older save is still listed, and loading it is what upgrades it.
//!
//! The save is v0.2.0's own (`tests/fixtures/v0.2.0-save/`, see `v020_save_loads.rs`), which this
//! build must migrate. The tracked fixture is never opened in place.

use std::fs;
use std::path::{Path, PathBuf};

use db::save_manager::SaveManager;

const SAVE_ID: &str = "9b783b8b-aaf6-4d49-af7d-9f89a13ab4d4";
const SAVE_NAME: &str = "Fixture Career";
const MANAGER_NAME: &str = "Fixture Manager";
/// v0.2.0's `MIGRATION_COUNT`: the schema version its saves carry.
const V020_SCHEMA_VERSION: i64 = 26;

fn fixture_save() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/v0.2.0-save/saves")
        .join(format!("{SAVE_ID}.db"))
}

/// The v0.2.0 save, copied into `folder` under its own name, with no index beside it.
fn v020_save_in(folder: &Path) -> PathBuf {
    fs::create_dir_all(folder).expect("the folder");
    let path = folder.join(format!("{SAVE_ID}.db"));
    fs::copy(fixture_save(), &path).expect("a copied save");
    path
}

fn schema_version(db_path: &Path) -> i64 {
    rusqlite::Connection::open(db_path)
        .expect("the save opens")
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("a user_version")
}

/// Given a v0.2.0 save in a saves folder with no index, when the main menu lists the folder's
/// saves, rebuilding the index, then the career is listed, and the file is byte for byte what
/// v0.2.0 wrote.
#[test]
fn a_rebuild_lists_an_older_save_without_upgrading_it() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let saves = dir.path().join("saves");
    let save = v020_save_in(&saves);
    let before = fs::read(&save).expect("the save's bytes");

    let mut manager = SaveManager::init(&saves).expect("the saves folder opens");

    let listed = manager.load_saves().expect("the main menu lists the saves");

    let listed: Vec<_> = listed
        .iter()
        .map(|entry| {
            (
                entry.id.as_str(),
                entry.name.as_str(),
                entry.manager_name.as_str(),
            )
        })
        .collect();
    assert_eq!(listed, vec![(SAVE_ID, SAVE_NAME, MANAGER_NAME)]);
    assert_eq!(fs::read(&save).expect("the save's bytes"), before);
    assert_eq!(schema_version(&save), V020_SCHEMA_VERSION);
}

/// Given a v0.2.0 save whose career names a manager it does not hold, in a saves folder with no
///       index: this build refuses it, and lists it as before, with no team or manager name
/// When the main menu lists the folder's saves
/// Then the save is listed, and the file is byte for byte what it was. The listing's team-name
///      backfill, which fills those names for an entry that lacks them, must read a copy too:
///      it used to open the save itself, which migrated it (#1640)
#[test]
fn listing_a_refused_older_save_leaves_it_as_it_was() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let saves = dir.path().join("saves");
    let save = v020_save_in(&saves);
    rusqlite::Connection::open(&save)
        .expect("the copied save opens")
        .execute("UPDATE game_meta SET manager_id = 'nobody'", [])
        .expect("its career names a manager it does not hold");
    let before = fs::read(&save).expect("the save's bytes");
    let mut manager = SaveManager::init(&saves).expect("the saves folder opens");

    let listed = manager.load_saves().expect("the main menu lists the saves");

    let ids: Vec<_> = listed.iter().map(|entry| entry.id.as_str()).collect();
    assert_eq!(ids, vec![SAVE_ID]);
    assert_eq!(fs::read(&save).expect("the save's bytes"), before);
    assert_eq!(schema_version(&save), V020_SCHEMA_VERSION);
}

/// Given a v0.2.0 save that a rebuild listed, when the player loads it, then it loads, and only
/// then is it upgraded.
#[test]
fn an_older_save_a_rebuild_listed_still_loads() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let saves = dir.path().join("saves");
    let save = v020_save_in(&saves);
    let mut manager = SaveManager::init(&saves).expect("the saves folder opens");

    let game = manager.load_game(SAVE_ID).expect("the listed save loads");

    assert_eq!(game.manager.full_name(), MANAGER_NAME);
    assert!(schema_version(&save) > V020_SCHEMA_VERSION);
}

/// Given a link in a saves folder with no index, pointing at a v0.2.0 save elsewhere (the other
/// build's, say), when the main menu lists the folder's saves, rebuilding the index, then the
/// link is not listed, and the save it points at is byte for byte what v0.2.0 wrote.
#[cfg(unix)]
#[test]
fn a_rebuild_neither_lists_nor_changes_a_linked_save() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let target = v020_save_in(&dir.path().join("other-build"));
    let before = fs::read(&target).expect("the target's bytes");
    let saves = dir.path().join("saves");
    fs::create_dir_all(&saves).expect("the saves folder");
    std::os::unix::fs::symlink(&target, saves.join("linked.db")).expect("a link");

    let mut manager = SaveManager::init(&saves).expect("the saves folder opens");

    let listed = manager.load_saves().expect("the main menu lists the saves");

    assert!(listed.is_empty());
    assert_eq!(fs::read(&target).expect("the target's bytes"), before);
    assert_eq!(schema_version(&target), V020_SCHEMA_VERSION);
}

/// Given the same link, when another window reads the folder without writing (the delete offer's
/// listing, which rebuilds in memory), then the link is not listed and its target is unchanged.
#[cfg(unix)]
#[test]
fn a_read_of_the_folder_neither_lists_nor_changes_a_linked_save() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let target = v020_save_in(&dir.path().join("other-build"));
    let before = fs::read(&target).expect("the target's bytes");
    let saves = dir.path().join("saves");
    let own = v020_save_in(&saves);
    let mut manager = SaveManager::init(&saves).expect("the saves folder opens");
    manager.load_saves().expect("the main menu lists the saves");
    fs::remove_file(saves.join("save_index.json")).expect("the index goes");
    std::os::unix::fs::symlink(&target, saves.join("linked.db")).expect("a link");

    let on_disk = manager.saves_on_disk().expect("the folder reads");

    let ids: Vec<_> = on_disk
        .iter()
        .map(|entry| entry.db_filename.as_str())
        .collect();
    assert_eq!(
        ids,
        vec![
            own.file_name()
                .and_then(|name| name.to_str())
                .expect("a name")
        ]
    );
    assert_eq!(fs::read(&target).expect("the target's bytes"), before);
}

/// Given a v0.2.0 save, which this build migrates whenever it opens one
/// When a rebuild lists it and writes the index
/// Then the entry, and the index on disk, carry the checksum of the file as v0.2.0 wrote it, not
///      of the migrated copy the checks ran on (#1640)
#[test]
fn a_rebuilt_entry_carries_the_original_files_checksum() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let saves = dir.path().join("saves");
    let save = v020_save_in(&saves);
    let original = db::save_index::compute_checksum(&save).expect("the save's checksum");

    let mut manager = SaveManager::init(&saves).expect("the saves folder opens");
    let listed = manager.load_saves().expect("the main menu lists the saves");

    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].checksum, original);
    let on_disk = db::save_index::load_index(&saves.join("save_index.json"))
        .expect("the index reads")
        .expect("the rebuild wrote an index");
    let entry = on_disk.find(SAVE_ID).expect("the index lists the save");
    assert_eq!(entry.checksum, original);
}

/// Given two files holding the same v0.2.0 career: the honest one, and a copy saved later whose
///      tables already include one a later migration makes, so it claims v26 without being laid
///      out as v26 and loading it is refused
/// When a rebuild lists the folder
/// Then it lists the honest file: whether a copy loads is judged before the check migrates it,
///      when migrating would quietly make the later copy look loadable (#1640)
#[test]
fn a_rebuild_judges_whether_a_copy_loads_before_migrating_it() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let saves = dir.path().join("saves");
    v020_save_in(&saves);
    let ahead = saves.join("ahead-of-its-version.db");
    fs::copy(fixture_save(), &ahead).expect("a second copy");
    rusqlite::Connection::open(&ahead)
        .expect("the second copy opens")
        .execute_batch(concat!(
            include_str!("../src/sql/v049_competition_edition_archive.sql"),
            "UPDATE game_meta SET last_played_at = '2099-01-01T00:00:00+00:00';"
        ))
        .expect("the second copy is laid out ahead of its version, and saved later");

    let mut manager = SaveManager::init(&saves).expect("the saves folder opens");
    let listed = manager.load_saves().expect("the main menu lists the saves");

    let files: Vec<_> = listed
        .iter()
        .map(|entry| entry.db_filename.as_str())
        .collect();
    assert_eq!(files, vec![format!("{SAVE_ID}.db").as_str()]);
}

/// The last schema version whose match statistics a migration rewrites and then drops.
const BEFORE_COMPACT_STATISTICS: usize = 70;

/// The v0.2.0 career in `folder` as another branch's build could leave it: at v70, with a column of
/// its own, filled in, on a table v71 drops. This build refuses it, and must not lose that column.
fn save_with_a_column_no_migration_knows(folder: &Path) -> PathBuf {
    let save = v020_save_in(folder);
    let mut conn = rusqlite::Connection::open(&save).expect("the copied save opens");
    db::migrations::all_migrations()
        .to_version(&mut conn, BEFORE_COMPACT_STATISTICS)
        .expect("the save is brought to v70");
    conn.execute_batch(
        "ALTER TABLE team_match_stats ADD COLUMN expected_goals REAL;
         UPDATE team_match_stats SET expected_goals = 1.5;",
    )
    .expect("another build's column");
    save
}

/// Given a v70 save with a filled-in column no migration knows, on a table v71 drops
/// When the menu lists it, first with no index, then from an index that lacks its team's name
/// Then it is listed both times, and the file is byte for byte what it was
#[test]
fn listing_a_save_with_an_unknown_column_leaves_the_column_alone() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let saves = dir.path().join("saves");
    let save = save_with_a_column_no_migration_knows(&saves);
    let before = fs::read(&save).expect("the save's bytes");
    let list = || {
        SaveManager::init(&saves)
            .expect("the saves folder opens")
            .load_saves()
            .expect("the main menu lists the saves")
    };

    assert_eq!(list().len(), 1);
    assert!(fs::read(&save).expect("the save's bytes") == before);

    let index_path = saves.join("save_index.json");
    let mut index = db::save_index::load_index(&index_path)
        .expect("the index reads")
        .expect("the rebuild wrote an index");
    index.saves[0].team_name.clear();
    index.saves[0].names_known = false;
    db::save_index::write_index(&index_path, &index).expect("the index is written");

    assert_eq!(list().len(), 1);
    assert!(fs::read(&save).expect("the save's bytes") == before);
}

/// Given the same save
/// When its career is loaded, and when its statistics are read without loading it
/// Then both are refused as an incompatible layout, and the file is byte for byte what it was: a
///      read of the statistics alone used to migrate the save unchecked, and drop the column
#[test]
fn no_way_into_a_save_with_an_unknown_column_migrates_it() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let saves = dir.path().join("saves");
    let save = save_with_a_column_no_migration_knows(&saves);
    let before = fs::read(&save).expect("the save's bytes");
    let mut manager = SaveManager::init(&saves).expect("the saves folder opens");
    let refused = Some("be.error.saveLoad.incompatibleLayout".to_string());

    assert_eq!(manager.load_stats_state(SAVE_ID).err(), refused);
    assert!(fs::read(&save).expect("the save's bytes") == before);

    assert_eq!(manager.load_game(SAVE_ID).err(), refused);
    assert!(fs::read(&save).expect("the save's bytes") == before);
}
