//! A career is copied before this build upgrades it (#1704).
//!
//! The careers are v0.2.0's own (`tests/fixtures/v0.2.0-save/`, see `v020_save_loads.rs`): what a
//! player who tries this build and goes back needs to find again.

use std::fs;
use std::path::{Path, PathBuf};

use db::game_database::GameDatabase;
use db::save_copy::{CopySource, copy_saves_into};
use db::save_manager::SaveManager;
use rusqlite::Connection;

const SAVE_ID: &str = "9b783b8b-aaf6-4d49-af7d-9f89a13ab4d4";
/// Later than any time a test run stamps.
const LATER: &str = "2099-03-01T18:00:00+00:00";

/// A saves folder as v0.2.0 left it, with one career.
struct Saves {
    dir: tempfile::TempDir,
    as_v020_left_it: Vec<u8>,
}

impl Saves {
    fn new() -> Self {
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v0.2.0-save/saves");
        let dir = tempfile::tempdir().expect("a temp dir");
        for entry in fs::read_dir(fixture).expect("the fixture's saves folder") {
            let entry = entry.expect("an entry");
            fs::copy(entry.path(), dir.path().join(entry.file_name())).expect("a copied file");
        }
        let as_v020_left_it =
            fs::read(dir.path().join(format!("{SAVE_ID}.db"))).expect("the career's bytes");
        Self {
            dir,
            as_v020_left_it,
        }
    }

    fn career(&self) -> PathBuf {
        self.dir.path().join(format!("{SAVE_ID}.db"))
    }

    fn copy(&self, format: &str) -> PathBuf {
        self.dir
            .path()
            .join("before-upgrade")
            .join(format)
            .join(format!("{SAVE_ID}.db"))
    }

    /// The folders that hold a copy of the career, in order.
    fn formats_kept(&self) -> Vec<String> {
        let Ok(folders) = fs::read_dir(self.dir.path().join("before-upgrade")) else {
            return Vec::new();
        };
        let mut kept: Vec<String> = folders
            .map(|folder| folder.expect("a folder").path())
            .filter(|folder| folder.join(format!("{SAVE_ID}.db")).exists())
            .map(|folder| folder.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        kept.sort();
        kept
    }

    fn manager(&self) -> SaveManager {
        SaveManager::init(self.dir.path()).expect("the saves folder opens")
    }

    /// The player goes back to the copy in `format`, by hand.
    fn restore(&self, format: &str) {
        fs::copy(self.copy(format), self.career()).expect("the copy is put back");
    }
}

/// A save without what SQLite's backup writes for itself: the change counter, the schema cookie and
/// the version of SQLite.
fn play_in(bytes: &[u8]) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    for range in [24..28, 40..44, 92..100] {
        bytes[range].fill(0);
    }
    bytes
}

fn assert_holds(copy: &Path, original: &[u8]) {
    let copy = fs::read(copy).expect("the copy is there");
    assert!(
        play_in(&copy) == play_in(original),
        "the copy is not what the career was"
    );
}

fn play_until(career: &Path, at: &str) {
    let changed = Connection::open(career)
        .expect("the career opens")
        .execute("UPDATE game_meta SET last_played_at = ?1", [at])
        .expect("the play time is recorded");
    assert_eq!(changed, 1);
}

/// Given a career v0.2.0 saved
/// When the player loads it, and loads it again
/// Then what v0.2.0 left is kept, page for page, and there is one copy of it.
#[test]
fn an_older_career_is_copied_once_before_it_is_upgraded() {
    let saves = Saves::new();

    saves.manager().load_game(SAVE_ID).expect("it loads");

    assert_eq!(saves.formats_kept(), ["v26.1"]);
    assert_holds(&saves.copy("v26.1"), &saves.as_v020_left_it);
    let copy = fs::read(saves.copy("v26.1")).unwrap();
    saves.manager().load_game(SAVE_ID).expect("it loads again");
    assert_eq!(saves.formats_kept(), ["v26.1"]);
    assert!(fs::read(saves.copy("v26.1")).unwrap() == copy);
}

/// Given a career already in this build's format
/// When it is loaded and saved
/// Then no copy is made.
#[test]
fn a_career_that_needs_no_upgrade_is_not_copied() {
    let saves = Saves::new();
    let mut manager = saves.manager();
    let game = manager.load_game(SAVE_ID).expect("it loads");
    fs::remove_dir_all(saves.dir.path().join("before-upgrade")).expect("the copies are gone");

    manager.save_game(&game, SAVE_ID).expect("it saves");
    manager.load_game(SAVE_ID).expect("it loads again");

    assert!(!saves.dir.path().join("before-upgrade").exists());
}

/// Given a career on this build's tables that an older save format wrote
/// When it is loaded
/// Then it is copied too: `load_game` upgrades it, without any migration.
#[test]
fn a_career_of_an_older_save_format_is_copied() {
    let saves = Saves::new();
    saves.manager().load_game(SAVE_ID).expect("it loads");
    let conn = Connection::open(saves.career()).unwrap();
    conn.execute("UPDATE game_meta SET save_format_version = 9", [])
        .unwrap();
    let schema: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    drop(conn);
    let before = fs::read(saves.career()).unwrap();

    saves.manager().load_game(SAVE_ID).expect("it loads");

    let format = format!("v{schema}.9");
    assert_eq!(saves.formats_kept(), ["v26.1", format.as_str()]);
    assert_holds(&saves.copy(&format), &before);
}

/// Given a career on this build's tables whose save format is no number, or too large for one
/// When it is loaded
/// Then it is copied: the load takes it for an old format, and upgrades it.
#[test]
fn a_career_whose_save_format_does_not_read_is_copied() {
    for unreadable in ["'bad'", "4294967296"] {
        let saves = Saves::new();
        saves.manager().load_game(SAVE_ID).expect("it loads");
        let conn = Connection::open(saves.career()).unwrap();
        conn.execute_batch(&format!(
            "UPDATE game_meta SET save_format_version = {unreadable}"
        ))
        .unwrap();
        let schema: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        drop(conn);
        let before = fs::read(saves.career()).unwrap();

        saves.manager().load_game(SAVE_ID).expect("it loads");

        let format = format!("v{schema}.2");
        assert_eq!(saves.formats_kept(), ["v26.1", format.as_str()]);
        assert_holds(&saves.copy(&format), &before);
    }
}

/// Given a career that only its save format makes older, with two copies of earlier play
/// When the player loads it and the upgraded career can't be written, and then when it can
/// Then the failure leaves all three copies, and the success the oldest and the newest.
#[test]
fn an_upgraded_career_that_is_not_written_drops_no_copy() {
    let saves = Saves::new();
    saves.manager().load_game(SAVE_ID).expect("it loads");
    let another = saves.copy("v26.1-2");
    fs::create_dir_all(another.parent().unwrap()).unwrap();
    fs::copy(saves.copy("v26.1"), &another).unwrap();
    play_until(&another, "2026-01-02T18:00:00+00:00");
    let conn = Connection::open(saves.career()).unwrap();
    conn.execute_batch(
        "UPDATE game_meta SET save_format_version = 9, last_played_at = '2026-08-02T18:00:00+00:00';
         CREATE TRIGGER refused BEFORE INSERT ON game_meta
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    )
    .unwrap();
    let schema: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    drop(conn);
    let of_the_failure = format!("v{schema}.9");

    assert_eq!(
        saves.manager().load_game(SAVE_ID).err().as_deref(),
        Some("be.error.saveLoad.notLoadedAfterUpgrade")
    );
    assert_eq!(
        saves.formats_kept(),
        ["v26.1", "v26.1-2", of_the_failure.as_str()]
    );

    Connection::open(saves.career())
        .unwrap()
        .execute("DROP TRIGGER refused", [])
        .unwrap();
    saves.manager().load_game(SAVE_ID).expect("it loads now");
    // Without the trigger the file is no longer what the last copy holds, so there is another.
    let newest = format!("v{schema}.9-2");
    assert_eq!(saves.formats_kept(), ["v26.1", newest.as_str()]);
}

/// Given an older career, and something in the way of the folder for copies
/// When the player loads it
/// Then it is refused with the reason, and nothing about it changes.
#[test]
fn a_career_that_cannot_be_copied_is_not_upgraded() {
    let saves = Saves::new();
    fs::write(saves.dir.path().join("before-upgrade"), "in the way").unwrap();

    let refused = saves.manager().load_game(SAVE_ID);

    assert_eq!(
        refused.err().as_deref(),
        Some("be.error.saveLoad.copyNotKept")
    );
    assert!(fs::read(saves.career()).unwrap() == saves.as_v020_left_it);
}

/// Given an older career whose last write was cut short, with its hot journal beside it
/// When the player loads it
/// Then the copy is the career before that write, complete without a journal, and there is one.
#[test]
fn a_career_cut_short_mid_write_is_copied_as_it_was_before_that_write() {
    let saves = Saves::new();
    let journal = cut_short(&saves.career());

    let game = saves.manager().load_game(SAVE_ID).expect("it loads");

    assert_eq!(game.manager.first_name, "Fixture");
    assert_eq!(saves.formats_kept(), ["v26.1"]);
    assert!(!journal.exists());
    let copy = Connection::open(saves.copy("v26.1")).unwrap();
    let (health, manager, half_written): (String, String, i64) = copy
        .query_row(
            "SELECT (SELECT * FROM pragma_integrity_check), (SELECT first_name FROM managers),
                    (SELECT count(*) FROM ballast WHERE x = zeroblob(3000))",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (health.as_str(), manager.as_str(), half_written),
        ("ok", "Fixture", 0)
    );
    let files: Vec<_> = fs::read_dir(saves.dir.path().join("before-upgrade/v26.1"))
        .unwrap()
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
}

/// Given an older career whose last write was cut short, and something in the way of the folder for
///       copies
/// When the player loads it
/// Then neither the career nor its journal changes: not even that write is undone without a copy.
#[test]
fn a_career_cut_short_that_cannot_be_copied_keeps_its_journal() {
    let saves = Saves::new();
    let journal = cut_short(&saves.career());
    let before = (
        fs::read(saves.career()).unwrap(),
        fs::read(&journal).unwrap(),
    );
    fs::write(saves.dir.path().join("before-upgrade"), "in the way").unwrap();

    let refused = saves.manager().load_game(SAVE_ID);

    assert_eq!(
        refused.err().as_deref(),
        Some("be.error.saveLoad.copyNotKept")
    );
    assert!(fs::read(saves.career()).unwrap() == before.0);
    assert!(fs::read(&journal).expect("the journal is still there") == before.1);
}

/// Leave `save` as a crash in the middle of a write does: pages of it in the file, and a hot journal
/// beside it holding what they replaced.
fn cut_short(save: &Path) -> PathBuf {
    let journal = save.with_extension("db-journal");
    Connection::open(save)
        .unwrap()
        .execute_batch(
            "CREATE TABLE ballast (x BLOB);
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 300)
             INSERT INTO ballast SELECT randomblob(3000) FROM n;",
        )
        .unwrap();
    let whole = fs::read(save).unwrap();
    let conn = Connection::open(save).unwrap();
    conn.execute_batch(
        "PRAGMA cache_size = 10;
         BEGIN;
         UPDATE managers SET first_name = 'Cut Short';
         UPDATE ballast SET x = zeroblob(3000);",
    )
    .unwrap();
    let (half, hot) = (fs::read(save).unwrap(), fs::read(&journal).unwrap());
    conn.execute_batch("ROLLBACK").unwrap();
    drop(conn);
    fs::write(save, &half).unwrap();
    fs::write(&journal, &hot).unwrap();
    assert!(half != whole, "no page of the write reached the file");
    assert_ne!(hot[0], 0, "the journal is not hot");
    journal
}

/// Given a career whose upgrade stopped between its two steps, after the migrations
/// When it is loaded again
/// Then the copy of what v0.2.0 left stands, alone: the half-upgraded career is no play of its own.
#[test]
fn an_upgrade_cut_short_does_not_copy_the_half_upgraded_career() {
    let saves = Saves::new();
    drop(GameDatabase::open_save(&saves.career()).expect("the migrations run"));

    saves.manager().load_game(SAVE_ID).expect("it loads");

    assert_eq!(saves.formats_kept(), ["v26.1"]);
    assert_holds(&saves.copy("v26.1"), &saves.as_v020_left_it);
}

/// Given what a copy cut short left, for this career and for others, and files the player put there
/// When this career is loaded, and when it is deleted
/// Then its own are cleared away and never taken for the copy, and every other file stays.
#[test]
fn an_unfinished_copy_is_cleared_away() {
    const ID: &str = "0b0b3a52-3c43-4b9b-9d0e-6f5b1a2c3d4e";
    let saves = Saves::new();
    let folder = saves.dir.path().join("before-upgrade");
    fs::create_dir_all(&folder).unwrap();
    let write_all = |names: &[String]| {
        for name in names {
            fs::write(folder.join(name), "SQLite").unwrap();
        }
    };
    let there = |names: &[String]| -> Vec<bool> {
        names
            .iter()
            .map(|name| folder.join(name).exists())
            .collect()
    };
    let unfinished = [
        format!("{SAVE_ID}.db.{ID}.copying"),
        format!("{SAVE_ID}.db.{ID}.copying-journal"),
    ];
    let others = [
        format!("another.db.{ID}.copying"),
        // The other career's file is `<career>.db.db`.
        format!("{SAVE_ID}.db.db.{ID}.copying"),
        format!("{SAVE_ID}.db.backup"),
        format!("{SAVE_ID}.db.mine.copying"),
        format!("{SAVE_ID}.db.{ID}.copying.backup"),
    ];
    write_all(&unfinished);
    write_all(&others);

    let mut manager = saves.manager();
    manager.load_game(SAVE_ID).expect("it loads");

    assert_eq!(there(&unfinished), [false; 2]);
    assert_eq!(there(&others), [true; 5]);
    assert_holds(&saves.copy("v26.1"), &saves.as_v020_left_it);

    write_all(&unfinished);
    assert_eq!(manager.delete_save(SAVE_ID), Ok(true));
    assert_eq!(there(&unfinished), [false; 2]);
    assert_eq!(there(&others), [true; 5]);
}

/// Given links where copies go, to a career in another folder
/// When this career is upgraded, and then deleted
/// Then it gets a copy of its own beside them, and the other career is neither taken for that copy
///      nor counted, replaced or deleted.
#[cfg(unix)]
#[test]
fn a_link_among_the_copies_is_never_followed() {
    use std::os::unix::fs::symlink;
    let saves = Saves::new();
    let elsewhere = Saves::new();
    let folder = saves.dir.path().join("before-upgrade");
    fs::create_dir_all(folder.join("v26.1-2")).unwrap();
    symlink(elsewhere.dir.path(), folder.join("v26.1")).unwrap();
    symlink(elsewhere.career(), saves.copy("v26.1-2")).unwrap();

    let mut manager = saves.manager();
    manager.load_game(SAVE_ID).expect("it loads");

    let copy = saves.copy("v26.1-3");
    assert_holds(&copy, &saves.as_v020_left_it);
    assert_eq!(
        manager.bytes_kept_from_before_upgrades(SAVE_ID),
        Ok(Some(fs::metadata(&copy).unwrap().len()))
    );
    assert_eq!(manager.delete_save(SAVE_ID), Ok(true));
    assert!(!copy.exists());
    assert!(fs::read(elsewhere.career()).unwrap() == elsewhere.as_v020_left_it);
}

/// Given a folder for copies that is a link to another
/// When an older career is loaded
/// Then it is refused, and nothing changes in either.
#[cfg(unix)]
#[test]
fn a_linked_folder_of_copies_is_refused() {
    let saves = Saves::new();
    let elsewhere = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), saves.dir.path().join("before-upgrade")).unwrap();

    let refused = saves.manager().load_game(SAVE_ID);

    assert_eq!(
        refused.err().as_deref(),
        Some("be.error.saveLoad.copyNotKept")
    );
    assert!(fs::read(saves.career()).unwrap() == saves.as_v020_left_it);
    assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
}

/// Given a player who went back to the copy and played on in v0.2.0
/// When this build upgrades the career again, twice
/// Then the first copy is untouched, the newest is kept beside it, and the one between them goes.
#[test]
fn the_oldest_copy_and_the_newest_are_kept() {
    let saves = Saves::new();
    saves.manager().load_game(SAVE_ID).expect("it loads");
    let mut newest = Vec::new();

    for at in [LATER, "2099-04-01T18:00:00+00:00"] {
        saves.restore("v26.1");
        play_until(&saves.career(), at);
        newest = fs::read(saves.career()).unwrap();
        saves.manager().load_game(SAVE_ID).expect("it loads");
    }

    assert_eq!(saves.formats_kept(), ["v26.1", "v26.1-3"]);
    assert_holds(&saves.copy("v26.1"), &saves.as_v020_left_it);
    assert_holds(&saves.copy("v26.1-3"), &newest);
}

/// Given a copy of the career as it is, among copies of other play, and what another copy cut short
///       left: an attempt that stopped before it had put everything in order
/// When the career is upgraded
/// Then that copy is used, the copies between the oldest and it are dropped with the leftovers, and
///      one newer than it stays, which another window can have made.
#[test]
fn an_attempt_that_stopped_after_its_copy_is_finished() {
    let kept_after = |current: &str| {
        let saves = Saves::new();
        for (format, played) in [
            ("v26.1", "2026-01-01T18:00:00+00:00"),
            ("v26.1-2", "2026-01-02T18:00:00+00:00"),
            ("v26.1-3", "2026-01-03T18:00:00+00:00"),
        ] {
            let copy = saves.copy(format);
            fs::create_dir_all(copy.parent().unwrap()).unwrap();
            fs::copy(saves.career(), &copy).unwrap();
            if format != current {
                play_until(&copy, played);
            }
        }
        let leftover = saves.dir.path().join(format!(
            "before-upgrade/{SAVE_ID}.db.0b0b3a52-3c43-4b9b-9d0e-6f5b1a2c3d4e.copying"
        ));
        fs::write(&leftover, "SQLite").unwrap();

        saves.manager().load_game(SAVE_ID).expect("it loads");

        assert!(!leftover.exists());
        assert_holds(&saves.copy(current), &saves.as_v020_left_it);
        saves.formats_kept()
    };

    assert_eq!(kept_after("v26.1-3"), ["v26.1", "v26.1-3"]);
    assert_eq!(kept_after("v26.1-2"), ["v26.1", "v26.1-2", "v26.1-3"]);
    assert_eq!(kept_after("v26.1"), ["v26.1", "v26.1-2", "v26.1-3"]);
}

/// Given a career put back as v0.2.0 left it, whose copy has been changed since
/// When it is upgraded again
/// Then that copy does not pass for the career, and another is made.
#[test]
fn a_copy_that_is_no_longer_whole_is_not_relied_on() {
    let saves = Saves::new();
    saves.manager().load_game(SAVE_ID).expect("it loads");
    saves.restore("v26.1");
    Connection::open(saves.copy("v26.1"))
        .unwrap()
        .execute("DELETE FROM managers", [])
        .unwrap();

    saves.manager().load_game(SAVE_ID).expect("it loads again");

    assert_eq!(saves.formats_kept(), ["v26.1", "v26.1-2"]);
    assert_holds(&saves.copy("v26.1-2"), &saves.as_v020_left_it);
}

/// Given a career whose upgrade stopped between its two steps, and a copy that no longer reads
/// When it is loaded again
/// Then what there is of the career is copied before the rest of the upgrade.
#[test]
fn a_half_upgraded_career_is_copied_when_its_copy_does_not_read() {
    let saves = Saves::new();
    drop(GameDatabase::open_save(&saves.career()).expect("the migrations run"));
    let copy = saves.copy("v26.1");
    let mut bytes = fs::read(&copy).unwrap();
    let half = bytes.len() / 2 / 4096 * 4096;
    bytes[half..].fill(0xff);
    fs::write(&copy, bytes).unwrap();

    saves.manager().load_game(SAVE_ID).expect("it loads");

    assert_eq!(saves.formats_kept().len(), 2);
}

/// Given a career of v0.2.0, and a copy of the same play that a nightly had upgraded
/// When the career is upgraded
/// Then it is copied all the same: v0.2.0 could not open the other copy. Both are kept.
#[test]
fn a_copy_from_a_newer_format_does_not_pass_for_the_career() {
    let saves = Saves::new();
    let of_a_nightly = saves.copy("v70.10");
    fs::create_dir_all(of_a_nightly.parent().unwrap()).unwrap();
    fs::copy(saves.career(), &of_a_nightly).unwrap();

    saves.manager().load_game(SAVE_ID).expect("it loads");

    assert_eq!(saves.formats_kept(), ["v26.1", "v70.10"]);
    assert_holds(&saves.copy("v26.1"), &saves.as_v020_left_it);
}

/// Given a career and its copy
/// When the saves are listed, with their index and with it rebuilt
/// Then there is one career, and no file is reported as unread.
#[test]
fn a_copy_is_never_listed_as_a_career() {
    let saves = Saves::new();
    saves.manager().load_game(SAVE_ID).expect("it loads");

    for _ in 0..2 {
        let mut manager = saves.manager();
        let listed = manager.load_saves().expect("the saves are listed");
        assert_eq!(listed.len(), 1);
        assert!(manager.unread_save_files().is_empty());
        fs::remove_file(saves.dir.path().join("save_index.json")).unwrap();
    }
}

/// Given an older career in the stable version's folder, with a copy kept there
/// When it is copied to the nightly version, which upgrades it
/// Then the nightly keeps a copy of its own from before that, and brings over no other.
#[test]
fn a_career_copied_from_the_other_version_is_copied_before_its_upgrade() {
    let stable = Saves::new();
    let kept_in_stable = stable.copy("v25.1");
    fs::create_dir_all(kept_in_stable.parent().unwrap()).unwrap();
    fs::write(&kept_in_stable, &stable.as_v020_left_it).unwrap();
    let nightly = tempfile::tempdir().unwrap();
    let mut manager = SaveManager::init(nightly.path()).unwrap();

    let report = copy_saves_into(
        &mut manager,
        CopySource {
            saves_dir: stable.dir.path(),
            channel: "stable",
            name_second_career: |name, _, _| name.to_string(),
        },
    );

    assert_eq!(report.copied.len(), 1, "{:?}", report.failed);
    let nightly = Saves {
        dir: nightly,
        as_v020_left_it: stable.as_v020_left_it.clone(),
    };
    assert_eq!(nightly.formats_kept(), ["v26.1"]);
    assert_holds(&nightly.copy("v26.1"), &stable.as_v020_left_it);
    assert!(fs::read(stable.career()).unwrap() == stable.as_v020_left_it);
}

/// Given two careers with copies, one's id beginning with the other's
/// When the player asks what a delete takes, and deletes one
/// Then its copy goes with it and the other's stays.
#[test]
fn deleting_a_career_deletes_its_own_copies() {
    let saves = Saves::new();
    let mut manager = saves.manager();
    manager.load_game(SAVE_ID).expect("it loads");
    let copy = saves.copy("v26.1");
    let of_another = copy.with_file_name(format!("{SAVE_ID}.db.db"));
    fs::copy(&copy, &of_another).unwrap();
    assert_eq!(
        manager.bytes_kept_from_before_upgrades(SAVE_ID),
        Ok(Some(fs::metadata(&copy).unwrap().len()))
    );

    assert_eq!(manager.delete_save(SAVE_ID), Ok(true));

    assert!(!saves.career().exists());
    assert!(!copy.exists());
    assert!(of_another.exists());
    assert_eq!(manager.bytes_kept_from_before_upgrades(SAVE_ID), Ok(None));
}

/// Given a career v0.2.0 saved, which upgrades but then does not read
/// When the player loads it
/// Then the message says it was updated and that a copy was kept, and the copy is what it was.
#[test]
fn a_career_that_does_not_load_after_its_upgrade_says_a_copy_was_kept() {
    let saves = Saves::new();
    Connection::open(saves.career())
        .unwrap()
        .execute("DELETE FROM managers", [])
        .unwrap();
    let before = fs::read(saves.career()).unwrap();

    let refused = saves.manager().load_game(SAVE_ID);

    assert_eq!(
        refused.err().as_deref(),
        Some("be.error.saveLoad.notLoadedAfterUpgrade")
    );
    assert_holds(&saves.copy("v26.1"), &before);
}

/// Given a career in this version's save format whose tables are older, as a nightly leaves it, and
/// which does not read
/// When the player loads it
/// Then the message says that it was updated and that a copy was kept.
#[test]
fn a_nightly_career_that_does_not_load_after_its_upgrade_says_a_copy_was_kept() {
    let saves = Saves::new();
    let mut conn = Connection::open(saves.career()).unwrap();
    db::migrations::all_migrations()
        .to_version(&mut conn, db::migrations::MIGRATION_COUNT - 1)
        .unwrap();
    conn.execute(
        "UPDATE game_meta SET save_format_version = ?1",
        [db::repositories::meta_repo::CURRENT_SAVE_FORMAT_VERSION],
    )
    .unwrap();
    conn.execute("DELETE FROM managers", []).unwrap();
    drop(conn);

    let refused = saves.manager().load_game(SAVE_ID);

    assert_eq!(
        refused.err().as_deref(),
        Some("be.error.saveLoad.notLoadedAfterUpgrade")
    );
    assert_eq!(saves.formats_kept().len(), 1);
}

/// Given a career of an older save format whose statistics do not read
/// When the player loads it
/// Then the message says that a copy was kept, as when the rest of the career does not read. A
///      second attempt upgrades nothing, and is about the career alone.
#[test]
fn statistics_that_do_not_load_after_an_upgrade_say_a_copy_was_kept() {
    let saves = Saves::new();
    saves.manager().load_game(SAVE_ID).expect("it loads");
    Connection::open(saves.career())
        .unwrap()
        .execute_batch(
            "UPDATE game_meta SET save_format_version = 9;
             INSERT INTO match_stat_players VALUES
                 (999999, 999999, 1, 1, 1, 90, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 6.0);",
        )
        .unwrap();

    let refused = || saves.manager().load_game(SAVE_ID).err();

    assert_eq!(
        refused().as_deref(),
        Some("be.error.saveLoad.notLoadedAfterUpgrade")
    );
    assert_eq!(saves.formats_kept().len(), 2);
    assert_eq!(
        refused().as_deref(),
        Some("be.error.gamePersistence.loadFailed")
    );
}

/// Given a career already in this version's format that does not read
/// When the player loads it
/// Then the message is about the career alone: nothing was updated, and no copy was made.
#[test]
fn a_damaged_career_that_needed_no_upgrade_is_not_said_to_be_updated() {
    let saves = Saves::new();
    saves.manager().load_game(SAVE_ID).expect("it loads");
    fs::remove_dir_all(saves.dir.path().join("before-upgrade")).unwrap();
    Connection::open(saves.career())
        .unwrap()
        .execute("DELETE FROM managers", [])
        .unwrap();

    let refused = saves.manager().load_game(SAVE_ID);

    assert_eq!(
        refused.err().as_deref(),
        Some("be.error.saveLoad.missingData")
    );
    assert!(saves.formats_kept().is_empty());
}

/// Given a window that has listed the saves, and another that then copies an older career here
/// When the first is asked what deleting that career takes
/// Then it knows of the copy, and says so when the copies cannot be listed.
#[test]
fn the_copies_of_a_career_another_window_brought_are_known() {
    let stable = Saves::new();
    let nightly = tempfile::tempdir().unwrap();
    let mut first = SaveManager::init(nightly.path()).unwrap();
    assert!(first.load_saves().expect("the saves are listed").is_empty());
    let report = copy_saves_into(
        &mut SaveManager::init(nightly.path()).unwrap(),
        CopySource {
            saves_dir: stable.dir.path(),
            channel: "stable",
            name_second_career: |name, _, _| name.to_string(),
        },
    );
    assert_eq!(report.copied.len(), 1, "{:?}", report.failed);

    let kept = first.bytes_kept_from_before_upgrades(SAVE_ID);

    assert_eq!(kept, Ok(Some(stable.as_v020_left_it.len() as u64)));
    fs::remove_dir_all(nightly.path().join("before-upgrade")).unwrap();
    fs::write(nightly.path().join("before-upgrade"), "in the way").unwrap();
    assert!(first.bytes_kept_from_before_upgrades(SAVE_ID).is_err());
}

/// Given a window that lists a career with a kept copy, and another whose list names a second file of
///       that career, or no longer names it at all
/// When the first is asked what deleting that career takes
/// Then it cannot tell, rather than say that nothing is kept: it would delete its own file.
#[test]
fn a_career_listed_from_another_file_since_has_unknown_copies() {
    let saves = Saves::new();
    let mut manager = saves.manager();
    manager.load_game(SAVE_ID).expect("it loads");
    let kept = Ok(Some(saves.as_v020_left_it.len() as u64));
    assert_eq!(manager.bytes_kept_from_before_upgrades(SAVE_ID), kept);
    fs::copy(saves.career(), saves.dir.path().join("second.db")).unwrap();
    let index = saves.dir.path().join("save_index.json");
    let listed = fs::read_to_string(&index).unwrap();
    let elsewhere = listed.replace(&format!("{SAVE_ID}.db"), "second.db");
    assert_ne!(elsewhere, listed);

    for changed in [elsewhere.as_str(), r#"{"version":1,"saves":[]}"#] {
        fs::write(&index, changed).unwrap();
        assert!(manager.bytes_kept_from_before_upgrades(SAVE_ID).is_err());
    }
}

/// Given a career whose file cannot be removed
/// When the player deletes it
/// Then the delete fails and the copy stays.
#[test]
fn a_failed_delete_keeps_the_copies() {
    let saves = Saves::new();
    let mut manager = saves.manager();
    manager.load_game(SAVE_ID).expect("it loads");
    fs::remove_file(saves.career()).unwrap();
    fs::create_dir(saves.career()).unwrap();

    assert!(manager.delete_save(SAVE_ID).is_err());

    assert!(saves.copy("v26.1").exists());
}
