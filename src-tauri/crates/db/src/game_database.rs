use log::{debug, error, info};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

use crate::migrations::{
    MIGRATION_COUNT, all_migrations, expected_layout, first_layout_difference, layout_of,
    migration_owned_tables,
};
use crate::save_load_error::SaveLoadError;

const GAME_DATABASE_OPEN_FAILED: &str = "be.error.gameDatabase.openFailed";
const GAME_DATABASE_MIGRATION_FAILED: &str = "be.error.gameDatabase.migrationFailed";
const GAME_DATABASE_SCHEMA_VERSION_READ_FAILED: &str =
    "be.error.gameDatabase.schemaVersionReadFailed";
const GAME_DATABASE_CURRENT_VERSION_READ_FAILED: &str =
    "be.error.gameDatabase.currentVersionReadFailed";

// A database may be migrated by a metadata read before the game itself is loaded.
// Persist this marker until the repaired game is written, including across failed loads.
fn mark_missing_weak_foot(conn: &Connection, version: i64) -> rusqlite::Result<()> {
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

/// Why a save could not be migrated. The migration runs in one transaction, so either way the file
/// is as it was.
fn migration_failure(error: &rusqlite_migration::Error) -> SaveLoadError {
    match error {
        rusqlite_migration::Error::RusqliteError { err, .. }
            if err.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull) =>
        {
            SaveLoadError::DiskFull
        }
        _ => SaveLoadError::Corrupted,
    }
}

/// Free pages below this many (4 MB) are left for the next saves to fill.
const FREE_PAGES_WORTH_RECLAIMING: i64 = 1_024;

/// Shrink a file that is at least a quarter free space, as a migration that rewrites a large table
/// leaves it: every save reads the whole file for its checksum, free space included.
///
/// It cannot be part of the migration, since SQLite only does this outside a transaction. A file
/// that could not be shrunk (it needs disk space of its own) is whole and stays usable, so the
/// failure is logged and the next open tries again.
fn reclaim_free_space(conn: &Connection) {
    let pages = |pragma: &str| conn.pragma_query_value(None, pragma, |row| row.get::<_, i64>(0));
    let (Ok(free), Ok(all)) = (pages("freelist_count"), pages("page_count")) else {
        return;
    };
    if free < FREE_PAGES_WORTH_RECLAIMING || free < all / 4 {
        return;
    }
    match conn.execute_batch("VACUUM") {
        Ok(()) => info!("[game_db] reclaimed {free} free pages of {all}"),
        Err(e) => error!("[game_db] could not reclaim {free} free pages of {all}: {e}"),
    }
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
/// safely: written by a newer build, or holding tables that contradict its version. Returns the
/// connection and the save's version.
fn open_unmigrated_save(path: &Path) -> Result<(Connection, i64), SaveLoadError> {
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
    Ok((conn, save_version))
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
}

impl GameDatabase {
    /// Open (or create) a game database at the given path and apply all migrations.
    pub fn open(path: &Path) -> Result<Self, String> {
        debug!("[game_db] opening database at {:?}", path);
        let mut conn = Connection::open(path).map_err(|e| {
            error!("[game_db] failed to open database at {:?}: {}", path, e);
            GAME_DATABASE_OPEN_FAILED.to_string()
        })?;

        let version = conn
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|_| GAME_DATABASE_SCHEMA_VERSION_READ_FAILED.to_string())?;
        mark_missing_weak_foot(&conn, version)
            .map_err(|_| GAME_DATABASE_MIGRATION_FAILED.to_string())?;

        let migrations = all_migrations();
        migrations.to_latest(&mut conn).map_err(|e| {
            error!("[game_db] migration failed for {:?}: {}", path, e);
            GAME_DATABASE_MIGRATION_FAILED.to_string()
        })?;

        crate::league_stats_upgrade::backfill(&conn)?;
        reclaim_free_space(&conn);
        info!("[game_db] database ready at {:?}", path);
        Ok(Self {
            conn,
            path: Some(path.to_path_buf()),
        })
    }

    /// Open an existing save with structured error classification, so the UI
    /// can distinguish a corrupted file from one created by a newer build. Used
    /// by the save-loading path; other callers use [`GameDatabase::open`].
    pub fn open_save(path: &Path) -> Result<Self, SaveLoadError> {
        debug!("[game_db] opening save at {:?}", path);
        let (mut conn, save_version) = open_unmigrated_save(path)?;

        mark_missing_weak_foot(&conn, save_version).map_err(|_| SaveLoadError::Corrupted)?;

        let migrations = all_migrations();
        migrations.to_latest(&mut conn).map_err(|e| {
            error!("[game_db] migration failed for save {:?}: {}", path, e);
            migration_failure(&e)
        })?;

        crate::league_stats_upgrade::backfill(&conn).map_err(|_| SaveLoadError::Corrupted)?;
        reclaim_free_space(&conn);
        info!("[game_db] save ready at {:?}", path);
        Ok(Self {
            conn,
            path: Some(path.to_path_buf()),
        })
    }

    /// Create an in-memory game database (useful for tests and pre-save state).
    pub fn open_in_memory() -> Result<Self, String> {
        debug!("[game_db] opening in-memory database");
        let mut conn = Connection::open_in_memory().map_err(|e| {
            error!("[game_db] failed to open in-memory database: {}", e);
            GAME_DATABASE_OPEN_FAILED.to_string()
        })?;

        let migrations = all_migrations();
        migrations.to_latest(&mut conn).map_err(|e| {
            error!("[game_db] migration failed for in-memory db: {}", e);
            GAME_DATABASE_MIGRATION_FAILED.to_string()
        })?;

        crate::league_stats_upgrade::backfill(&conn)?;
        Ok(Self { conn, path: None })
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

    fn save_claiming_version(dir: &Path, claimed: usize, extra_sql: &str) -> PathBuf {
        let path = dir.join(format!("claims-{claimed}.db"));
        let mut conn = Connection::open(&path).unwrap();
        all_migrations().to_version(&mut conn, claimed).unwrap();
        conn.execute_batch(extra_sql).unwrap();
        path
    }

    /// Given an older save and a disk with no room for its migration
    /// When it is migrated
    /// Then the player is told the disk is full, not that the save is corrupted.
    #[test]
    fn a_full_disk_is_not_a_corrupted_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = save_claiming_version(dir.path(), MIGRATION_COUNT - 1, "");
        let mut conn = Connection::open(&path).unwrap();
        conn.execute_batch("VACUUM").unwrap();
        let pages: i64 = conn
            .pragma_query_value(None, "page_count", |row| row.get(0))
            .unwrap();
        conn.pragma_update(None, "max_page_count", pages).unwrap();

        let error = all_migrations().to_latest(&mut conn).unwrap_err();

        assert_eq!(migration_failure(&error), SaveLoadError::DiskFull);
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
