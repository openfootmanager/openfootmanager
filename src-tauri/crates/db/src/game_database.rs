use log::{debug, error, info};
use rusqlite::Connection;
use rusqlite_migration::Migrations;
use std::path::{Path, PathBuf};

use crate::before_upgrade::{self, Format, KeptCopy};
use crate::migrations::{
    MIGRATION_COUNT, WRITTEN_SINCE_ITS_COPY, all_migrations, all_migrations_unless_written_since,
    data_version_of, expected_layout, first_layout_difference, layout_of, migration_owned_tables,
};
use crate::repositories::meta_repo::{CURRENT_SAVE_FORMAT_VERSION, save_format_of};
use crate::save_copy::{header_of, is_hot_journal, sidecar};
use crate::save_load_error::SaveLoadError;

const GAME_DATABASE_OPEN_FAILED: &str = "be.error.gameDatabase.openFailed";
const GAME_DATABASE_MIGRATION_FAILED: &str = "be.error.gameDatabase.migrationFailed";
const GAME_DATABASE_SCHEMA_VERSION_READ_FAILED: &str =
    "be.error.gameDatabase.schemaVersionReadFailed";
const GAME_DATABASE_CURRENT_VERSION_READ_FAILED: &str =
    "be.error.gameDatabase.currentVersionReadFailed";

// Migrating a save and repairing the game in it are separate steps, and the second can fail.
// Persist this marker until the repaired game is written, including across failed loads.
pub(crate) fn mark_missing_weak_foot(conn: &Connection, version: i64) -> rusqlite::Result<()> {
    if (1..11).contains(&version) {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS ofm_pending_weak_foot_backfill (pending INTEGER)",
        )?;
    }
    Ok(())
}

pub(crate) fn clear_weak_foot_backfill(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch("DROP TABLE IF EXISTS ofm_pending_weak_foot_backfill")
}

/// Bring a database to this build's format. What a failure leaves is what was there: the
/// migrations and all that goes with them are one transaction.
fn upgrade(conn: &mut Connection) -> Result<(), rusqlite_migration::Error> {
    upgrade_by(&all_migrations(), conn)
}

fn upgrade_by(
    migrations: &Migrations<'_>,
    conn: &mut Connection,
) -> Result<(), rusqlite_migration::Error> {
    // The last migration ends with this backfill, so only a save that needs none can lack it. Once
    // migrations are committed, nothing may fail: the player would be told that nothing changed.
    let on_the_latest_tables = conn
        .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
        .is_ok_and(|version| version == MIGRATION_COUNT as i64);
    let upgraded = migrations.to_latest(conn).and_then(|()| {
        if on_the_latest_tables {
            crate::league_stats_upgrade::backfill(conn)?;
        }
        Ok(())
    });
    if upgraded.is_err() {
        put_back_what_was_there(conn);
    }
    upgraded
}

/// After a write the disk refused, SQLite leaves the file half-written beside its rollback journal
/// and only puts it back when the file is next read. Read it now: until then the file is broken for
/// anyone who copies it without the journal, and it holds on to the disk space it had taken.
fn put_back_what_was_there(conn: &Connection) {
    if let Err(e) = conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0)) {
        error!("[game_db] the undone upgrade is put back at the next opening: {e}");
    }
}

/// Whether this build brings the save to a newer format: by migrating its tables when it is opened,
/// or by the repairs `load_game` makes to a career of an older save format, which it then writes back.
/// Either way the version that wrote the save refuses it afterwards.
fn needs_upgrade(conn: &Connection) -> rusqlite::Result<bool> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version != MIGRATION_COUNT as i64 {
        return Ok((1..MIGRATION_COUNT as i64).contains(&version));
    }
    let save_format = save_format_of(conn)?;
    Ok(save_format.is_some_and(|format| format < CURRENT_SAVE_FORMAT_VERSION))
}

/// Upgrade the player's career at `path`, open in `conn`, once a copy of it as it is has been kept
/// (#1704).
///
/// A write another window makes after the copy is not in it. No lock can keep that window out from
/// the copy to the upgrade: on Unix, closing any handle to a file drops the locks this process has
/// on it, and reading the file to copy and compare it opens several. So the upgrade itself looks,
/// inside its own transaction, and undoes itself when the career was written since.
///
/// The answer is that copy when the upgrade is not finished: a career of an older save format is only
/// in this build's once the game in it is written ([`GameDatabase::career_written`]).
fn upgrade_career(conn: &mut Connection, path: &Path) -> Result<Option<KeptCopy>, SaveLoadError> {
    upgrade_once_kept(conn, path, before_upgrade::keep)
}

fn upgrade_once_kept(
    conn: &mut Connection,
    path: &Path,
    keep: impl FnOnce(&Path, Option<Format>) -> Result<KeptCopy, SaveLoadError>,
) -> Result<Option<KeptCopy>, SaveLoadError> {
    let unreadable = |e: rusqlite::Error| {
        error!("[game_db] cannot tell the format of {path:?}: {e}");
        SaveLoadError::Corrupted
    };
    // Both read before anything is decided on them: a write or an upgrade by another window from here
    // on is noticed.
    let as_copied = data_version_of(conn).map_err(unreadable)?;
    let upgrading_from = Format::read(conn).map_err(unreadable)?;
    if !needs_upgrade(conn).map_err(unreadable)? {
        return upgrade(conn).map(|()| None).map_err(|e| {
            error!("[game_db] migration failed for {path:?}: {e}");
            upgrade_failure(&e)
        });
    }
    let kept = keep(path, Some(upgrading_from))?;
    // A career that only its save format makes older has no migration to look inside.
    if data_version_of(conn).map_err(unreadable)? != as_copied {
        return Err(SaveLoadError::InUse);
    }
    upgrade_as_copied(conn, path, as_copied)?;
    if needs_upgrade(conn).unwrap_or(true) {
        return Ok(Some(kept));
    }
    before_upgrade::drop_copies_in_between(path, &kept);
    Ok(None)
}

/// Upgrade the career once its copy is kept, unless it was written since `as_copied` was read.
fn upgrade_as_copied(
    conn: &mut Connection,
    path: &Path,
    as_copied: i64,
) -> Result<(), SaveLoadError> {
    upgrade_by(&all_migrations_unless_written_since(as_copied), conn).map_err(|e| {
        error!("[game_db] migration failed for {path:?}, whose copy is kept: {e}");
        match upgrade_failure(&e) {
            SaveLoadError::DiskFull => SaveLoadError::DiskFullCopyKept,
            SaveLoadError::InUse => SaveLoadError::InUse,
            // Another window can have upgraded it first, and these migrations then fail on tables
            // that are there already.
            _ if data_version_of(conn).is_ok_and(|now| now != as_copied) => SaveLoadError::InUse,
            _ => SaveLoadError::UpgradeFailedCopyKept,
        }
    })
}

/// Whether opening the save at `path` migrates it.
pub(crate) fn has_older_tables(path: &Path) -> bool {
    matches!(header_of(path), Ok(Some(header))
        if (1..MIGRATION_COUNT as i64).contains(&header.user_version()))
}

/// Opening a save whose last write was cut short rolls that write back in the file. An older career
/// is copied before even that, with its journal.
fn keep_if_cut_short(path: &Path) -> Result<(), SaveLoadError> {
    if has_older_tables(path) && matches!(is_hot_journal(&sidecar(path, "-journal")), Ok(true)) {
        before_upgrade::keep(path, None)?;
    }
    Ok(())
}

/// Why a save could not be upgraded.
fn upgrade_failure(error: &rusqlite_migration::Error) -> SaveLoadError {
    match error {
        rusqlite_migration::Error::RusqliteError { err, .. }
            if err.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull) =>
        {
            SaveLoadError::DiskFull
        }
        rusqlite_migration::Error::Hook(reason) if reason == WRITTEN_SINCE_ITS_COPY => {
            SaveLoadError::InUse
        }
        _ => SaveLoadError::Corrupted,
    }
}

/// Free pages below this many (4 MB) are left for the next saves to fill.
const FREE_PAGES_WORTH_RECLAIMING: i64 = 1_024;

/// Whether a file of `all` pages, `free` of them unused, is worth shrinking: a quarter or more of it
/// is free space.
fn is_worth_reclaiming(free: i64, all: i64) -> bool {
    free >= FREE_PAGES_WORTH_RECLAIMING && free * 4 >= all
}

fn verify_layout_matches_version(
    conn: &Connection,
    save_version: usize,
    path: &Path,
) -> Result<(), SaveLoadError> {
    let expected = expected_layout(save_version).map_err(|e| {
        error!("[game_db] cannot build the reference layout v{save_version}: {e}");
        SaveLoadError::Unknown
    })?;
    let found = layout_of(conn).map_err(|e| {
        error!("[game_db] cannot read the layout of {path:?}: {e}");
        SaveLoadError::Corrupted
    })?;
    let owned = migration_owned_tables().map_err(|e| {
        error!("[game_db] cannot list the tables the migrations own: {e}");
        SaveLoadError::Unknown
    })?;
    match first_layout_difference(&expected, &found, owned) {
        None => Ok(()),
        Some(first_difference) => {
            error!("[game_db] save {path:?} claims schema v{save_version} but {first_difference}");
            Err(SaveLoadError::IncompatibleLayout { first_difference })
        }
    }
}

/// Open the save at `path` without migrating it, and refuse it when this build cannot migrate it
/// safely: written by a newer build, or holding tables that contradict its version.
fn open_unmigrated_save(path: &Path) -> Result<Connection, SaveLoadError> {
    let conn = Connection::open(path).map_err(|e| {
        error!("[game_db] failed to open save at {:?}: {}", path, e);
        SaveLoadError::Corrupted
    })?;

    // A save from a newer build carries a higher schema version than we can
    // apply; detect it before migrating so the failure is explainable rather
    // than a generic migration error.
    let save_version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap_or(0);
    if save_version > MIGRATION_COUNT as i64 {
        return Err(SaveLoadError::IncompatibleVersion {
            save_version,
            supported: MIGRATION_COUNT as i64,
        });
    }

    // `user_version` alone decides which migrations run, so a file whose tables
    // contradict it would be "migrated" into something half-built. Refuse it
    // before touching a byte.
    verify_layout_matches_version(&conn, save_version as usize, path)?;
    Ok(conn)
}

/// The checks [`GameDatabase::open_save`] makes before it migrates, alone: whether this build can
/// migrate the save at `path`. Nothing is written to the file.
pub(crate) fn check_save_before_migrating(path: &Path) -> Result<(), SaveLoadError> {
    open_unmigrated_save(path).map(|_| ())
}

/// Represents an open per-save game database with migrations applied.
pub struct GameDatabase {
    conn: Connection,
    path: Option<PathBuf>,
    /// The copy kept of a career whose upgrade is only finished once its game is written.
    upgrading_from: Option<KeptCopy>,
}

impl GameDatabase {
    /// Open (or create) a game database at the given path and apply all migrations. A save this
    /// build cannot migrate safely is refused untouched, as [`GameDatabase::open_save`] refuses it.
    pub fn open(path: &Path) -> Result<Self, String> {
        debug!("[game_db] opening database at {:?}", path);
        keep_if_cut_short(path).map_err(|error| error.i18n_key())?;
        let mut conn = Connection::open(path).map_err(|e| {
            error!("[game_db] failed to open database at {:?}: {}", path, e);
            GAME_DATABASE_OPEN_FAILED.to_string()
        })?;
        let version: i64 = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|_| GAME_DATABASE_SCHEMA_VERSION_READ_FAILED.to_string())?;
        // Only a migration can lose what the tables hold beyond their version, and every save of
        // the game comes through here: one already at the latest is spared the check.
        if let Some(older) = usize::try_from(version)
            .ok()
            .filter(|version| *version < MIGRATION_COUNT)
        {
            verify_layout_matches_version(&conn, older, path).map_err(|error| error.i18n_key())?;
        }
        let upgrading_from = upgrade_career(&mut conn, path).map_err(|error| match error {
            SaveLoadError::Corrupted => GAME_DATABASE_MIGRATION_FAILED.to_string(),
            other => other.i18n_key(),
        })?;
        info!("[game_db] database ready at {:?}", path);
        Ok(Self {
            conn,
            path: Some(path.to_path_buf()),
            upgrading_from,
        })
    }

    /// Open a throwaway copy of a save and apply all migrations, even when its tables contradict
    /// its version: a listing still shows a save this build refuses to load. Never for a save the
    /// player keeps, which this can strip of what no migration knows.
    pub(crate) fn open_throwaway_copy(copy: &Path) -> Result<Self, String> {
        let mut conn = Connection::open(copy).map_err(|e| {
            error!("[game_db] failed to open the copy at {:?}: {}", copy, e);
            GAME_DATABASE_OPEN_FAILED.to_string()
        })?;
        upgrade(&mut conn).map_err(|e| {
            error!(
                "[game_db] migration failed for the copy at {:?}: {}",
                copy, e
            );
            match upgrade_failure(&e) {
                SaveLoadError::DiskFull => SaveLoadError::DiskFull.i18n_key(),
                _ => GAME_DATABASE_MIGRATION_FAILED.to_string(),
            }
        })?;
        Ok(Self {
            conn,
            path: Some(copy.to_path_buf()),
            upgrading_from: None,
        })
    }

    /// [`GameDatabase::open_save`] for a throwaway copy: refused and upgraded as the save itself
    /// would be, with nothing kept of it.
    pub(crate) fn open_save_throwaway_copy(copy: &Path) -> Result<Self, SaveLoadError> {
        let mut conn = open_unmigrated_save(copy)?;
        upgrade(&mut conn).map_err(|e| {
            error!(
                "[game_db] migration failed for the copy at {:?}: {}",
                copy, e
            );
            upgrade_failure(&e)
        })?;
        Ok(Self {
            conn,
            path: Some(copy.to_path_buf()),
            upgrading_from: None,
        })
    }

    /// Open an existing save with structured error classification, so the UI
    /// can distinguish a corrupted file from one created by a newer build. Used
    /// by the save-loading path; other callers use [`GameDatabase::open`].
    pub fn open_save(path: &Path) -> Result<Self, SaveLoadError> {
        debug!("[game_db] opening save at {:?}", path);
        keep_if_cut_short(path)?;
        let mut conn = open_unmigrated_save(path)?;
        let upgrading_from = upgrade_career(&mut conn, path)?;
        info!("[game_db] save ready at {:?}", path);
        Ok(Self {
            conn,
            path: Some(path.to_path_buf()),
            upgrading_from,
        })
    }

    /// Create an in-memory game database (useful for tests and pre-save state).
    pub fn open_in_memory() -> Result<Self, String> {
        debug!("[game_db] opening in-memory database");
        let mut conn = Connection::open_in_memory().map_err(|e| {
            error!("[game_db] failed to open in-memory database: {}", e);
            GAME_DATABASE_OPEN_FAILED.to_string()
        })?;

        upgrade(&mut conn).map_err(|e| {
            error!("[game_db] migration failed for in-memory db: {}", e);
            GAME_DATABASE_MIGRATION_FAILED.to_string()
        })?;

        Ok(Self {
            conn,
            path: None,
            upgrading_from: None,
        })
    }

    /// Shrink a file that is at least a quarter free space, as a migration that rewrites a large
    /// table leaves it: every save reads the whole file for its checksum, free space included.
    ///
    /// For the load of a career, once: a file that could not be shrunk (it needs disk space of its
    /// own) stays as it is, whole and usable, and trying again at every save would cost seconds
    /// each time for nothing. The failure is logged and the next load tries again.
    ///
    /// It cannot be part of the migration, since SQLite only does this outside a transaction.
    pub fn reclaim_free_space(&self) {
        let pages = |pragma: &str| {
            self.conn
                .pragma_query_value(None, pragma, |row| row.get::<_, i64>(0))
        };
        let (Ok(free), Ok(all)) = (pages("freelist_count"), pages("page_count")) else {
            return;
        };
        if !is_worth_reclaiming(free, all) {
            return;
        }
        match self.conn.execute_batch("VACUUM") {
            Ok(()) => info!("[game_db] reclaimed {free} free pages of {all}"),
            Err(e) => error!("[game_db] could not reclaim {free} free pages of {all}: {e}"),
        }
    }

    /// The game was written here in this build's save format, and that write is committed. It
    /// finishes an upgrade, so only now can the copies it makes needless go.
    pub(crate) fn career_written(&self) {
        if let (Some(path), Some(kept)) = (&self.path, &self.upgrading_from) {
            before_upgrade::drop_copies_in_between(path, kept);
        }
    }

    /// Get a reference to the underlying connection (for repositories).
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    pub(crate) fn needs_weak_foot_backfill(&self) -> Result<bool, String> {
        self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'ofm_pending_weak_foot_backfill')",
            [],
            |row| row.get(0),
        ).map_err(|_| GAME_DATABASE_SCHEMA_VERSION_READ_FAILED.to_string())
    }

    /// Get the file path, if this is a file-backed database.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Get the current schema version (number of applied migrations).
    pub fn schema_version(&self) -> Result<i64, String> {
        self.conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|_| GAME_DATABASE_SCHEMA_VERSION_READ_FAILED.to_string())
    }

    /// Validate that the database has the expected schema version.
    /// Returns Ok(true) if valid, Ok(false) if version mismatch.
    pub fn validate_schema(&self) -> Result<bool, String> {
        let migrations = all_migrations();
        let current: usize = migrations
            .current_version(&self.conn)
            .map_err(|_| GAME_DATABASE_CURRENT_VERSION_READ_FAILED.to_string())?
            .into();
        // We expect the version to equal the number of migrations (1 for V1)
        let expected = MIGRATION_COUNT;
        Ok(current == expected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrations::MIGRATIONS;
    use rusqlite_migration::{M, Migrations};

    #[test]
    fn test_open_in_memory() {
        let db = GameDatabase::open_in_memory().unwrap();
        assert!(db.path().is_none());
        assert_eq!(
            db.schema_version().unwrap(),
            crate::migrations::MIGRATION_COUNT as i64
        );
    }

    #[test]
    fn test_open_file_database() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("test_game.db");

        let db = GameDatabase::open(&db_path).unwrap();
        assert_eq!(db.path().unwrap(), db_path);
        assert_eq!(
            db.schema_version().unwrap(),
            crate::migrations::MIGRATION_COUNT as i64
        );
        assert!(db.validate_schema().unwrap());
    }

    #[test]
    fn test_reopen_existing_database() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("test_reopen.db");

        // Create and close
        {
            let db = GameDatabase::open(&db_path).unwrap();
            assert_eq!(
                db.schema_version().unwrap(),
                crate::migrations::MIGRATION_COUNT as i64
            );
        }

        // Reopen — migrations should be idempotent
        let db = GameDatabase::open(&db_path).unwrap();
        assert_eq!(
            db.schema_version().unwrap(),
            crate::migrations::MIGRATION_COUNT as i64
        );
        assert!(db.validate_schema().unwrap());
    }

    #[test]
    fn test_validate_schema_on_empty_db() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("empty.db");

        // Create a raw DB without migrations
        {
            let _conn = Connection::open(&db_path).unwrap();
        }

        // Opening via GameDatabase applies migrations, so it should be valid
        let db = GameDatabase::open(&db_path).unwrap();
        assert!(db.validate_schema().unwrap());
    }

    #[test]
    fn test_conn_is_usable() {
        let db = GameDatabase::open_in_memory().unwrap();
        // Verify we can query a table created by the migration
        let count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM teams", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn test_open_directory_path_returns_backend_key() {
        let dir = tempfile::tempdir().unwrap();

        let result = GameDatabase::open(dir.path());

        match result {
            Err(error) => assert_eq!(error, GAME_DATABASE_OPEN_FAILED),
            Ok(_) => panic!("expected directory open to fail"),
        }
    }

    #[test]
    fn open_save_rejects_a_future_version() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("future.db");
        {
            // A save written by a newer build: schema version above ours.
            let conn = Connection::open(&db_path).unwrap();
            conn.pragma_update(None, "user_version", (MIGRATION_COUNT + 5) as i64)
                .unwrap();
        }

        match GameDatabase::open_save(&db_path) {
            Err(SaveLoadError::IncompatibleVersion {
                save_version,
                supported,
            }) => {
                assert_eq!(save_version, (MIGRATION_COUNT + 5) as i64);
                assert_eq!(supported, MIGRATION_COUNT as i64);
            }
            Err(other) => panic!("expected IncompatibleVersion, got {other:?}"),
            Ok(_) => panic!("expected IncompatibleVersion, got an open database"),
        }
    }

    #[test]
    fn open_save_reports_corruption_for_a_non_database_file() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("corrupt.db");
        std::fs::write(&db_path, b"this is not a sqlite database").unwrap();

        match GameDatabase::open_save(&db_path) {
            Err(SaveLoadError::Corrupted) => {}
            Err(other) => panic!("expected Corrupted, got {other:?}"),
            Ok(_) => panic!("expected Corrupted, got an open database"),
        }
    }

    #[test]
    fn open_save_loads_a_current_save() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("current.db");
        // Create a fully-migrated save, then reopen it through open_save.
        GameDatabase::open(&db_path).unwrap();

        let db = GameDatabase::open_save(&db_path).expect("a current save should open");
        assert!(db.validate_schema().unwrap());
    }

    /// Given a file of 4,099 pages, whose quarter is not a whole number of pages
    /// When 1,024 of them are free, just under a quarter, and then one more
    /// Then only the second is worth shrinking; an exact quarter is too, and a small file never is.
    #[test]
    fn only_a_file_at_least_a_quarter_free_is_worth_shrinking() {
        assert!(!is_worth_reclaiming(1_024, 4_099));
        assert!(is_worth_reclaiming(1_025, 4_099));
        assert!(is_worth_reclaiming(1_024, 4_096));
        assert!(!is_worth_reclaiming(1_023, 1_023));
    }

    fn save_claiming_version(dir: &Path, claimed: usize, extra_sql: &str) -> PathBuf {
        let path = dir.join(format!("claims-{claimed}.db"));
        let mut conn = Connection::open(&path).unwrap();
        all_migrations().to_version(&mut conn, claimed).unwrap();
        conn.execute_batch(extra_sql).unwrap();
        path
    }

    /// The version of a save written before the migration in `file`.
    fn version_before(file: &str) -> usize {
        MIGRATIONS
            .iter()
            .position(|(name, _)| *name == file)
            .expect("a registered migration")
    }

    fn page_count(conn: &Connection) -> i64 {
        conn.pragma_query_value(None, "page_count", |row| row.get(0))
            .unwrap()
    }

    /// The save at `path` on a disk where it can take `pages` pages and no more.
    fn with_room_for(path: &Path, pages: i64) -> Connection {
        let conn = Connection::open(path).unwrap();
        conn.pragma_update(None, "max_page_count", pages).unwrap();
        conn
    }

    /// What the migrations' SQL makes of the save at `path`, without what follows it: how a build
    /// that stopped there left a save.
    fn migrated_by_sql_alone(path: &Path) -> PathBuf {
        let migrated = path.with_extension("sql-alone.db");
        std::fs::copy(path, &migrated).unwrap();
        let sql_alone = MIGRATIONS.iter().map(|(_, sql)| M::up(sql)).collect();
        Migrations::new(sql_alone)
            .to_latest(&mut Connection::open(&migrated).unwrap())
            .unwrap();
        migrated
    }

    fn assert_told_the_disk_is_full(mut conn: Connection) {
        let error = upgrade(&mut conn).expect_err("there is no room");
        assert_eq!(upgrade_failure(&error), SaveLoadError::DiskFull, "{error}");
    }

    /// Given an older save and a disk with no room for its migration
    /// When it is migrated
    /// Then the player is told the disk is full, not that the save is corrupted.
    #[test]
    fn a_full_disk_is_not_a_corrupted_save() {
        let dir = tempfile::tempdir().unwrap();
        // The migration that needs room, whatever is added after it: one that only adds a column
        // needs none.
        let before_the_move = version_before("v071_compact_match_stats.sql");
        let path = save_claiming_version(dir.path(), before_the_move, "VACUUM");
        let pages = page_count(&Connection::open(&path).unwrap());

        assert_told_the_disk_is_full(with_room_for(&path, pages));
    }

    /// Given a save from before weak feet were kept, and a disk that fills up during its upgrade
    /// When the upgrade fails
    /// Then the file is byte for byte what it was, with no note left that its weak feet are missing.
    #[test]
    fn a_full_disk_leaves_no_weak_foot_note_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_claiming_version(dir.path(), 10, "VACUUM");
        let before = std::fs::read(&path).unwrap();
        // One page more than it has: the note alone would fit.
        let pages = page_count(&Connection::open(&path).unwrap()) + 1;

        assert_told_the_disk_is_full(with_room_for(&path, pages));

        assert!(std::fs::read(&path).unwrap() == before, "the file changed");
    }

    /// A save from before a player's league matches were split by competition, with a league and
    /// enough players for the split to need room of its own.
    fn save_with_unsplit_league_stats(dir: &Path) -> PathBuf {
        save_with_unsplit_players(dir, 3000)
    }

    fn save_with_unsplit_players(dir: &Path, players: usize) -> PathBuf {
        let rows = r#"INSERT INTO competitions (id, name, season, participant_ids_json, standings_json)
                VALUES ('division', 'Division', 2025, '["club"]',
                    '[{"team_id":"club","played":10,"won":5,"drawn":1,"lost":4,"goals_for":15,"goals_against":12,"points":16}]');
            INSERT INTO players (id, match_name, full_name, date_of_birth, nationality, position,
                attributes, team_id, league_stats)
            WITH RECURSIVE number (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM number WHERE n < @PLAYERS)
            SELECT 'p' || n, 'P', 'Player', '2000-01-01', 'ENG', 'Forward', '{}', 'club',
                '{"goals":10}' FROM number;
            VACUUM;"#;
        save_claiming_version(
            dir,
            version_before("v066_player_competition_stats.sql"),
            &rows.replace("@PLAYERS", &players.to_string()),
        )
    }

    fn players_with_their_league_goals(save: &GameDatabase) -> i64 {
        save.conn()
            .query_row(
                "SELECT COUNT(*) FROM players
                 WHERE json_extract(league_stats_by_competition, '$.division.goals') = 10",
                [],
                |row| row.get(0),
            )
            .unwrap()
    }

    /// Given a v65 save, and a disk with room for the new tables but not for what fills them in
    /// When the upgrade fails after the last migration has run
    /// Then the player is told the disk is full, the file is byte for byte what it was, and it
    ///      opens with every league total once there is room.
    #[test]
    fn a_disk_that_fills_up_after_the_last_migration_leaves_the_save_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_with_unsplit_league_stats(dir.path());
        let before = std::fs::read(&path).unwrap();
        let pages = page_count(&Connection::open(migrated_by_sql_alone(&path)).unwrap());

        assert_told_the_disk_is_full(with_room_for(&path, pages));

        assert!(std::fs::read(&path).unwrap() == before, "the file changed");
        let save = GameDatabase::open_save(&path).expect("it opens with room again");
        assert_eq!(players_with_their_league_goals(&save), 3000);
    }

    /// Given a save an older build brought to the latest tables without filling them in, and a disk
    ///       with no room to do it now
    /// When it is upgraded
    /// Then the player is told the disk is full, and the file is byte for byte what it was.
    #[test]
    fn a_full_disk_leaves_a_half_upgraded_save_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let path = migrated_by_sql_alone(&save_with_unsplit_league_stats(dir.path()));
        let before = std::fs::read(&path).unwrap();
        let pages = page_count(&Connection::open(&path).unwrap());

        assert_told_the_disk_is_full(with_room_for(&path, pages));

        assert!(std::fs::read(&path).unwrap() == before, "the file changed");
    }

    /// Opens an older save with the cells `broken` makes unreadable, on a disk that has no room for
    /// the one in `refused_column` as it is set aside, which makes SQLite undo the whole upgrade by
    /// itself. The player is to be told the disk is full, and the file to be byte for byte what it
    /// was.
    fn assert_undone_upgrade_changes_nothing(broken: &str, refused_column: &str) {
        let dir = tempfile::tempdir().unwrap();
        let path = save_with_unsplit_league_stats(dir.path());
        Connection::open(&path)
            .unwrap()
            .execute_batch(&format!(
                "{broken};
                 CREATE TRIGGER no_room BEFORE INSERT ON unreadable_records
                 WHEN NEW.column_name = '{refused_column}'
                 BEGIN SELECT RAISE(ROLLBACK, 'no room'); END;"
            ))
            .unwrap();
        let before = std::fs::read(&path).unwrap();

        assert_eq!(
            GameDatabase::open_save(&path).err(),
            Some(SaveLoadError::DiskFullCopyKept)
        );

        assert!(std::fs::read(&path).unwrap() == before, "the file changed");
        before_upgrade::assert_one_copy_holds(&path, &before);
    }

    /// Given an older save whose tables refuse what the upgrade writes to them
    /// When it is opened, for a load or for a save
    /// Then the player is told that it could not be upgraded and that a copy is kept, the same one
    ///      both times, and the file is byte for byte what it was.
    #[test]
    fn a_failed_upgrade_says_that_a_copy_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_with_unsplit_league_stats(dir.path());
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "INSERT INTO game_meta (save_id, save_name, manager_id, start_date, game_date,
                    created_at, last_played_at)
                 VALUES ('s', 'S', 'm', '2026-07-01', '2026-08-01', '2026-07-01', '2026-08-02');
                 CREATE TRIGGER refused BEFORE UPDATE ON players
                 BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )
            .unwrap();
        let before = std::fs::read(&path).unwrap();

        let told = SaveLoadError::UpgradeFailedCopyKept;
        assert_eq!(GameDatabase::open_save(&path).err().as_ref(), Some(&told));
        assert_eq!(GameDatabase::open(&path).err(), Some(told.i18n_key()));

        assert!(std::fs::read(&path).unwrap() == before, "the file changed");
        before_upgrade::assert_one_copy_holds(&path, &before);
    }

    /// Given an older save whose players can't be written to from the end of the migrations on
    /// When it is upgraded
    /// Then it is: once the migrations are committed, nothing is left that could fail.
    #[test]
    fn nothing_can_fail_after_the_migrations() {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = Connection::open(save_with_unsplit_league_stats(dir.path())).unwrap();
        let ((_, last), others) = MIGRATIONS.split_last().unwrap();
        let mut migrations: Vec<M> = others.iter().map(|(_, sql)| M::up(sql)).collect();
        migrations.push(M::up_with_hook(last, |upgrade: &rusqlite::Transaction| {
            upgrade.execute_batch(
                "CREATE TRIGGER refused BEFORE UPDATE ON players
                 BEGIN SELECT RAISE(ABORT, 'refused'); END;",
            )?;
            Ok(())
        }));

        let upgraded = upgrade_by(&Migrations::new(migrations), &mut conn);

        assert_eq!(upgraded, Ok(()));
    }

    fn write_from_another_window(path: &Path) {
        Connection::open(path)
            .unwrap()
            .execute_batch("CREATE TABLE another_window (x); DROP TABLE another_window;")
            .unwrap();
    }

    /// Upgrade the save at `path` while another window writes to it once its copy is kept.
    fn upgrade_written_once_kept(path: &Path) -> Result<(), SaveLoadError> {
        let mut conn = Connection::open(path).unwrap();
        upgrade_once_kept(&mut conn, path, |save, upgrading_from| {
            let kept = before_upgrade::keep(save, upgrading_from)?;
            write_from_another_window(save);
            Ok(kept)
        })
        .map(|_| ())
    }

    /// Given an older save, and another window that writes to it once its copy is kept
    /// When it is upgraded
    /// Then it is not: the copy lacks that write. The next opening, with nobody writing, upgrades it.
    #[test]
    fn a_save_written_since_its_copy_is_not_upgraded() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_with_unsplit_league_stats(dir.path());
        let version = |conn: &Connection| -> i64 {
            conn.pragma_query_value(None, "user_version", |row| row.get(0))
                .unwrap()
        };
        let before = version(&Connection::open(&path).unwrap());

        assert_eq!(upgrade_written_once_kept(&path), Err(SaveLoadError::InUse));

        assert_eq!(version(&Connection::open(&path).unwrap()), before);
        let save = GameDatabase::open_save(&path).expect("it opens once nobody writes to it");
        assert_eq!(players_with_their_league_goals(&save), 3000);
    }

    /// Given an older career with two copies of earlier play
    /// When its upgrade fails since another window writes to it after the copy, then only its tables
    ///      are upgraded, and then the player loads it
    /// Then none is dropped until the load has written the career. That drops all between the oldest
    ///      and the one of what that window wrote.
    #[test]
    fn copies_are_only_dropped_once_the_upgrade_has_succeeded() {
        let (saves, career) = crate::v020_saves::v020_saves();
        before_upgrade::plant_copy(&career, "v26.1", "2026-01-01T18:00:00+00:00");
        before_upgrade::plant_copy(&career, "v26.1-2", "2026-01-02T18:00:00+00:00");

        assert_eq!(
            upgrade_written_once_kept(&career),
            Err(SaveLoadError::InUse)
        );
        assert_eq!(
            before_upgrade::folders_of_copies(&career),
            ["v26.1", "v26.1-2", "v26.1-3"]
        );

        drop(GameDatabase::open_save(&career).expect("nobody writes to it now"));
        assert_eq!(
            before_upgrade::folders_of_copies(&career),
            ["v26.1", "v26.1-2", "v26.1-3", "v26.1-4"]
        );

        crate::save_manager::SaveManager::init(saves.path())
            .unwrap()
            .load_game(crate::v020_saves::SAVE_ID)
            .expect("it loads");
        assert_eq!(
            before_upgrade::folders_of_copies(&career),
            ["v26.1", "v26.1-4"]
        );
    }

    /// Given a career that only its tables make older, with two copies of earlier play
    /// When it is opened
    /// Then that is the whole upgrade, and the copy between the oldest and the one just made goes.
    #[test]
    fn an_upgrade_of_the_tables_alone_is_finished_by_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_claiming_version(
            dir.path(),
            MIGRATION_COUNT - 1,
            &format!(
                "INSERT INTO game_meta (save_id, save_name, manager_id, start_date, game_date,
                    last_played_at, save_format_version)
                 VALUES ('s', 'S', 'm', '2026-07-01', '2026-07-01', '2026-08-02',
                    {CURRENT_SAVE_FORMAT_VERSION})"
            ),
        );
        let format = format!("v{}.{CURRENT_SAVE_FORMAT_VERSION}", MIGRATION_COUNT - 1);
        let numbered = |number: u32| format!("{format}-{number}");
        before_upgrade::plant_copy(&path, &format, "2026-01-01T18:00:00+00:00");
        before_upgrade::plant_copy(&path, &numbered(2), "2026-01-02T18:00:00+00:00");

        drop(GameDatabase::open_save(&path).expect("it opens"));

        assert_eq!(
            before_upgrade::folders_of_copies(&path),
            [format.clone(), numbered(3)]
        );
    }

    /// Given a save on the latest tables whose save format is an older one, and another window that
    ///       writes to it once its copy is kept
    /// When it is upgraded
    /// Then it is not either, although no migration would run.
    #[test]
    fn a_save_of_an_older_format_written_since_its_copy_is_not_upgraded() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_claiming_version(
            dir.path(),
            MIGRATION_COUNT,
            "INSERT INTO game_meta (save_id, save_name, manager_id, start_date, game_date,
                save_format_version)
             VALUES ('s', 'S', 'm', '2026-07-01', '2026-07-01', 9)",
        );

        assert_eq!(upgrade_written_once_kept(&path), Err(SaveLoadError::InUse));
    }

    /// Given an older save, and a write from another window as late as when its upgrade begins
    /// When the migrations run
    /// Then they are undone.
    #[test]
    fn a_write_before_the_migrations_begin_undoes_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_with_unsplit_league_stats(dir.path());
        let mut conn = Connection::open(&path).unwrap();
        let as_copied = data_version_of(&conn).unwrap();
        write_from_another_window(&path);
        let before = std::fs::read(&path).unwrap();

        let error = upgrade_by(&all_migrations_unless_written_since(as_copied), &mut conn)
            .expect_err("the copy is out of date");

        assert_eq!(upgrade_failure(&error), SaveLoadError::InUse);
        assert!(std::fs::read(&path).unwrap() == before, "the file changed");
    }

    /// Given an older save, and another window that adds a column its upgrade is about to
    /// When it is upgraded
    /// Then the career is in use: the player is not told that nothing changed it.
    #[test]
    fn an_upgrade_that_another_window_made_fail_says_the_career_is_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_with_unsplit_league_stats(dir.path());
        let mut conn = Connection::open(&path).unwrap();
        let as_copied = data_version_of(&conn).unwrap();
        Connection::open(&path)
            .unwrap()
            .execute_batch("ALTER TABLE players ADD COLUMN league_stats_by_competition TEXT")
            .unwrap();

        assert_eq!(
            upgrade_as_copied(&mut conn, &path, as_copied),
            Err(SaveLoadError::InUse)
        );
    }

    /// Given an older save with a cell that does not read, and no room to set it aside
    /// When it is opened
    /// Then the undone upgrade is noticed, and nothing changes.
    #[test]
    fn an_upgrade_undone_by_sqlite_itself_is_noticed() {
        assert_undone_upgrade_changes_nothing(
            "UPDATE players SET league_stats = 'broken' WHERE id = 'p1'",
            "league_stats",
        );
    }

    /// Given an older save where two cells of a player do not read, and room for the second only
    /// When it is opened
    /// Then the second is not set aside in the file that was to stay as it was.
    #[test]
    fn a_players_next_unreadable_cell_is_not_kept_after_an_undone_upgrade() {
        assert_undone_upgrade_changes_nothing(
            "UPDATE players SET league_stats = 'broken', stats = 'broken' WHERE id = 'p1'",
            "league_stats",
        );
    }

    /// Given an older save where two cells of a competition do not read, and room for the second
    ///       only
    /// When it is opened
    /// Then the second is not set aside in the file that was to stay as it was.
    #[test]
    fn a_competitions_next_unreadable_cell_is_not_kept_after_an_undone_upgrade() {
        assert_undone_upgrade_changes_nothing(
            "UPDATE competitions SET rules_json = 'broken', groups_json = 'broken'",
            "rules_json",
        );
    }

    /// Given an older save, and a system that refuses to let its file grow (a limit on the size of
    ///       files stands in for a full disk: `max_page_count` stops SQLite before it writes)
    /// When its upgrade fails halfway through writing the file
    /// Then the file is byte for byte what it was and no journal is left beside it, with nobody
    ///      having opened it again.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_write_the_system_refuses_leaves_the_file_as_it_was() {
        const SAVE: &str = "OFM_TEST_SAVE_THAT_CANNOT_GROW";
        // The limit is on a whole process, so the test runs itself again under one.
        if let Some(path) = std::env::var_os(SAVE) {
            assert!(GameDatabase::open_save(Path::new(&path)).is_err());
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        // Far more than SQLite keeps in memory, so that it writes to the file, and is refused,
        // before the commit: a refused commit it undoes by itself.
        let path = save_with_unsplit_players(dir.path(), 30_000);
        let before = std::fs::read(&path).unwrap();
        // In blocks of 512 bytes, with room for a journal of every page.
        let limit = before.len() / 512 + 128;

        let limited = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("trap '' XFSZ; ulimit -f {limit}; exec \"$@\""))
            .arg("sh")
            .arg(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "game_database::tests::a_write_the_system_refuses_leaves_the_file_as_it_was",
            ])
            .env(SAVE, &path)
            .output()
            .unwrap();

        let output = String::from_utf8_lossy(&limited.stdout);
        assert!(output.contains("1 passed"), "{output}");
        assert!(!crate::save_copy::sidecar(&path, "-journal").exists());
        assert!(std::fs::read(&path).unwrap() == before, "the file changed");
    }

    /// Given a save whose tables are exactly what its version says
    /// When it is opened
    /// Then it loads and is migrated to the latest.
    #[test]
    fn open_save_migrates_an_honest_older_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_claiming_version(dir.path(), MIGRATION_COUNT - 3, "");

        let db = GameDatabase::open_save(&path).expect("an honest older save loads");

        assert_eq!(db.schema_version().unwrap(), MIGRATION_COUNT as i64);
    }

    /// Given a save at version N that lacks a column migration N built
    /// When it is opened
    /// Then it is refused as an incompatible layout naming the column, and the file is byte-identical.
    #[test]
    fn open_save_refuses_a_layout_that_contradicts_its_version_and_leaves_the_file_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_claiming_version(
            dir.path(),
            MIGRATION_COUNT,
            "CREATE TABLE stray (id INTEGER); DROP TABLE game_meta;",
        );
        let before = std::fs::read(&path).unwrap();

        match GameDatabase::open_save(&path) {
            Err(SaveLoadError::IncompatibleLayout { first_difference }) => {
                assert!(first_difference.contains("game_meta"), "{first_difference}");
            }
            Err(other) => panic!("expected IncompatibleLayout, got {other:?}"),
            Ok(_) => panic!("expected IncompatibleLayout, got an open database"),
        }
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    /// Given an honest save that also carries a table of someone else's
    /// When it is opened
    /// Then it loads: only the migrations' own tables are held to the version.
    #[test]
    fn open_save_tolerates_a_table_no_migration_made() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_claiming_version(dir.path(), MIGRATION_COUNT, "CREATE TABLE probe (x);");

        GameDatabase::open_save(&path).expect("an extra table is not a contradiction");
    }

    /// Given an honest save plus a foreign table whose name contains a double quote
    /// When it is opened
    /// Then it loads: inspecting the layout must not choke on an awkward table name.
    #[test]
    fn open_save_tolerates_a_foreign_table_with_a_quote_in_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let path =
            save_claiming_version(dir.path(), MIGRATION_COUNT, r#"CREATE TABLE "a""b" (x);"#);

        GameDatabase::open_save(&path).expect("an awkward foreign table is not a contradiction");
    }

    fn assert_refused_naming(path: &Path, expected: &str) {
        match GameDatabase::open_save(path) {
            Err(SaveLoadError::IncompatibleLayout { first_difference }) => {
                assert!(first_difference.contains(expected), "{first_difference}");
            }
            Err(other) => panic!("expected IncompatibleLayout, got {other:?}"),
            Ok(_) => panic!("expected IncompatibleLayout, got an open database"),
        }
    }

    /// Given a save at v43 that already holds a `cash_journal` of its own making (v44 creates it)
    /// When it is opened
    /// Then it is refused as an incompatible layout, not migrated into a generic failure.
    #[test]
    fn open_save_refuses_a_table_a_later_migration_would_create() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_claiming_version(dir.path(), 43, "CREATE TABLE cash_journal (id INTEGER);");

        assert_refused_naming(&path, "cash_journal");
    }

    /// Given a save at v14 that already holds a `player_match_stats` of its own making, a table v15
    ///       creates and v71 removes
    /// When it is opened
    /// Then it is refused as an incompatible layout: a table is still the migrations' own after one
    ///      of them removes it.
    #[test]
    fn open_save_refuses_a_table_a_later_migration_creates_and_another_removes() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_claiming_version(
            dir.path(),
            14,
            "CREATE TABLE player_match_stats (id INTEGER);",
        );

        assert_refused_naming(&path, "player_match_stats");
    }

    /// Given a save that claims the compact tables and still holds the ones they replaced
    /// When it is opened
    /// Then it is refused, rather than loaded with whichever history the compact tables hold.
    #[test]
    fn open_save_refuses_a_current_save_that_still_holds_a_removed_table() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_claiming_version(
            dir.path(),
            MIGRATION_COUNT,
            "CREATE TABLE team_match_stats (id INTEGER);",
        );

        assert_refused_naming(&path, "team_match_stats");
    }

    /// Given an honest save with a generated (hidden) column added to one of its tables
    /// When it is opened
    /// Then the stray column is seen and the save refused.
    #[test]
    fn open_save_refuses_a_hidden_generated_column() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_claiming_version(
            dir.path(),
            MIGRATION_COUNT,
            "ALTER TABLE game_meta ADD COLUMN sneaky INTEGER GENERATED ALWAYS AS (1) VIRTUAL;",
        );

        assert_refused_naming(&path, "sneaky");
    }
}
