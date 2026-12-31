//! Copying saves from another build's folder into this build's (#583).
//!
//! The nightly build has its own data folder, and offers once to copy the stable build's saves
//! into it. The maintainer's rule (25 Nov 2026): saves move only toward a build that can open
//! them. A save's SQLite `user_version` is the number of migrations it has had; one above this
//! build's `MIGRATION_COUNT` was written by a newer build and stays where it is.
//!
//! The source folder belongs to another build, which may be running, and is never written. A
//! quiet source is opened read-only and read through SQLite's online backup, which snapshots one
//! committed state even if the stable build writes and rolls back meanwhile (#1536). No migration
//! runs on the source, and the read-only connection holds its lock only for the snapshot. Its
//! index is read as plain JSON, and a save's version is read from the SQLite header bytes. Only
//! the copy is ever opened for this build's schema, once it sits in this build's folder, where it
//! is validated and indexed exactly as an index rebuild would read it.
//!
//! A rollback journal beside a source save is read the way SQLite reads it, but the route is
//! chosen by lock state, not by journal bytes: a live writer's journal is hot once it spills, so
//! bytes alone cannot tell a crash from a save under way. The snapshot is tried first; a live
//! writer answers Busy and is waited out or refused as in use. Only a hot journal with no holder
//! (`SQLITE_READONLY_ROLLBACK`, a genuine cut-short write) falls back to copying the save and its
//! journal together and rolling the write back on the copy, leaving the career as it was before
//! it; the source keeps its journal for the stable build to recover from. A write-ahead log,
//! whether the header says WAL or a `-wal` file sits beside a rollback-mode save, is refused: a
//! read-only connection would create its `-shm`/`-wal` sidecars in the source folder.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use ts_rs::TS;

use crate::migrations::MIGRATION_COUNT;
use crate::save_index::{SaveEntry, SaveIndex, load_index};
use crate::save_load_error::SaveLoadError;
use crate::save_manager::SaveManager;

/// The source save changed while it was copied (the stable build wrote to it), or has a
/// write-ahead log beside it: a write not yet checkpointed into the file.
const SOURCE_IN_USE_ERROR: &str = "be.error.saveCopy.sourceInUse";
/// The file could not be copied into this build's folder (disk full, permissions).
const COPY_FAILED_ERROR: &str = "be.error.saveCopy.copyFailed";
/// The file is not an SQLite database, or is too short to have a header.
const UNREADABLE_ERROR: &str = "be.error.saveCopy.unreadable";
/// The format development builds wrote in early March 2026, before the save index (#1528): its
/// own tables, and no migration of ours. No release wrote it, and nothing migrates it.
const LEGACY_FORMAT_ERROR: &str = "be.error.saveCopy.legacyFormat";
/// The save's tables are not those of the version it claims. Every such save found so far came
/// from a development build of an unmerged branch that numbered its own migrations (#1528).
const DEVELOPMENT_BUILD_ERROR: &str = "be.error.saveCopy.developmentBuild";

/// Every SQLite 3 database starts with these 16 bytes.
const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";
/// `user_version` is the big-endian 32-bit integer at this offset of the 100-byte header.
const USER_VERSION_OFFSET: usize = 60;
/// The schema cookie, at this offset, changes whenever a table is created: zero for a file
/// with no tables.
const SCHEMA_COOKIE_OFFSET: usize = 40;
/// The file change counter, at this offset, moves with every write SQLite commits to the file in
/// rollback-journal mode, whatever the write does to its length or modification time.
const CHANGE_COUNTER_OFFSET: usize = 24;
const SQLITE_HEADER_LEN: usize = 100;

/// Where a copy comes from: the other build's saves folder, and what a career that arrives as a
/// second one is called (#583).
#[derive(Clone, Copy)]
pub struct CopySource<'a> {
    pub saves_dir: &'a Path,
    /// `"stable"` or `"nightly"`: part of a second career's id, so a career played on in either
    /// build never shares an id with one played on in the other.
    pub channel: &'a str,
    /// The name a second career gets, from its name there, the channel, and when it was last
    /// played there. A translation key, which the app crate owns.
    pub name_second_career: fn(&str, &str, &str) -> String,
}

/// One save in the source folder, described from the source's index (or its file name).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct SaveCopyCandidate {
    pub db_filename: String,
    pub name: String,
    pub manager_name: String,
    pub team_name: String,
    pub last_played_at: String,
    /// What the source's index records of where this save was copied from, if it is itself a
    /// copy (see [`SaveEntry::copied_from_played_at`]). Read by the planner only; the screens
    /// never see it.
    #[serde(skip)]
    #[ts(skip)]
    pub copied_from_played_at: String,
}

/// What a copy would do, read without writing anything.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
pub struct SaveCopyPlan {
    /// Written by this build or an older one, so this build can open them.
    pub copyable: Vec<SaveCopyCandidate>,
    /// Written by a newer build. Left where they are.
    pub newer: Vec<SaveCopyCandidate>,
    /// Already here, but played on in the source since they were copied: each arrives as a
    /// second career beside the one here, never over it (#583). Set aside by
    /// [`set_aside_played_since`].
    pub played_since: Vec<SaveCopyCandidate>,
    /// Not a save this build can read, each with the reason (a `be.error.*` key), so the player
    /// is told why before choosing. Left where they are.
    pub unreadable: Vec<SaveCopyFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct SaveCopyFailure {
    pub save: SaveCopyCandidate,
    /// A `be.error.*` key.
    pub error: String,
}

impl SaveCopyFailure {
    /// Refused because a newer build wrote it, which this build will never read: the same
    /// "newer version" error `load_game` gives, whatever the version numbers in it.
    pub fn made_by_a_newer_version(&self) -> bool {
        let newer = crate::save_load_error::SaveLoadError::IncompatibleVersion {
            save_version: 0,
            supported: 0,
        }
        .i18n_key();
        let key_of = |key: &str| key.split('?').next().map(str::to_owned);
        key_of(&self.error) == key_of(&newer)
    }

    /// Refused for a reason a later attempt cannot change: written by a newer build, not a save
    /// this build can read, in the legacy development format, or from a development build. A
    /// save mid-write, or a full disk, may copy next time.
    pub fn is_permanent(&self) -> bool {
        self.made_by_a_newer_version()
            || [
                UNREADABLE_ERROR,
                LEGACY_FORMAT_ERROR,
                DEVELOPMENT_BUILD_ERROR,
            ]
            .contains(&self.error.as_str())
    }
}

/// What a copy did, save by save. One save failing never stops the others.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
pub struct SaveCopyReport {
    pub copied: Vec<SaveCopyCandidate>,
    /// Played on in the source since an earlier copy: copied beside the career here as a second
    /// career, with an id and a name of its own (#583).
    pub copied_as_new: Vec<SaveCopyCandidate>,
    /// Already in this build's folder from an earlier copy, so not copied again.
    pub already_present: Vec<SaveCopyCandidate>,
    /// Written by a newer build. Left where they are.
    pub newer: Vec<SaveCopyCandidate>,
    pub failed: Vec<SaveCopyFailure>,
}

/// Sort the saves in `source_saves_dir` by whether this build can open them. Reads only.
/// A folder that does not exist, or cannot be listed, has nothing to copy.
pub fn plan_save_copy(source_saves_dir: &Path) -> SaveCopyPlan {
    // A missing or unreadable index only costs the display names: each save is still found.
    let index = load_index(&source_saves_dir.join("save_index.json"))
        .ok()
        .flatten();
    let mut plan = SaveCopyPlan::default();
    for path in save_files_in(source_saves_dir) {
        let candidate = describe(&path, index.as_ref());
        sort_into(&mut plan, candidate, header_of(&path));
    }
    plan
}

/// Put one save where the plan says it goes, by what its header read gave.
fn sort_into(
    plan: &mut SaveCopyPlan,
    save: SaveCopyCandidate,
    header: std::io::Result<Option<SqliteHeader>>,
) {
    let refuse = |save: SaveCopyCandidate, error: &str| SaveCopyFailure {
        save,
        error: error.to_string(),
    };
    match header {
        Ok(Some(header)) if header.is_legacy_development_format() => {
            plan.unreadable.push(refuse(save, LEGACY_FORMAT_ERROR));
        }
        Ok(Some(header)) if (0..=MIGRATION_COUNT as i64).contains(&header.user_version) => {
            plan.copyable.push(save);
        }
        Ok(Some(header)) if header.user_version > MIGRATION_COUNT as i64 => {
            plan.newer.push(save);
        }
        // Could not be read just now (access denied, say): a later attempt may read it, so it is
        // not refused for good, and does not close the first-launch offer.
        Err(_) => plan.unreadable.push(refuse(save, COPY_FAILED_ERROR)),
        _ => plan.unreadable.push(refuse(save, UNREADABLE_ERROR)),
    }
}

/// Move each copyable save that `here` already lists, but that was played on in the source since,
/// to `played_since` (#583). One whose second career for that play is already here stays
/// copyable, where it is reported as already here.
pub fn set_aside_played_since(plan: &mut SaveCopyPlan, here: &[SaveEntry], channel: &str) {
    let (played_since, copyable): (Vec<_>, Vec<_>) = std::mem::take(&mut plan.copyable)
        .into_iter()
        .partition(|save| becomes_second_career(save, here, channel));
    plan.copyable = copyable;
    plan.played_since.extend(played_since);
}

fn becomes_second_career(save: &SaveCopyCandidate, here: &[SaveEntry], channel: &str) -> bool {
    let listed = |file: &str| here.iter().find(|own| own.db_filename == file);
    let Some(own) = listed(&save.db_filename) else {
        return false;
    };
    played_on_since_copied(save, own) && listed(&second_career_file(save, channel)).is_none()
}

/// Whether the career there was played on since the two builds last shared it, by what the
/// copy recorded (#583): the later record of where each copy came from, since a career that went
/// to the other build and came back can carry a record on both sides. Both times come from the
/// source build's own index, so a copy neither build has played compares equal. With neither
/// recorded (a copy made before copies were recorded, or an index rebuilt since), never: with no
/// telling whether a career was played on, a duplicate is worse than none.
fn played_on_since_copied(there: &SaveCopyCandidate, own: &SaveEntry) -> bool {
    let copied_at = if own.copied_from_played_at.is_empty()
        || played_later(&there.copied_from_played_at, &own.copied_from_played_at)
    {
        &there.copied_from_played_at
    } else {
        &own.copied_from_played_at
    };
    played_later(&there.last_played_at, copied_at)
}

/// Whether `there` is a later time than `here`. A time that does not parse is never later:
/// with no telling whether a career was played on, a duplicate is worse than none.
pub(crate) fn played_later(there: &str, here: &str) -> bool {
    let parse = |at: &str| chrono::DateTime::parse_from_rfc3339(at).ok();
    matches!((parse(there), parse(here)), (Some(there), Some(here)) if there > here)
}

/// A second career's file name, which is its id plus `.db`. Derived from the career's file
/// there, the channel and when it was last played there: copying the same play twice lands on
/// the same file, which is then already here, while any play since lands on another. No ledger
/// or column records it, so nothing migrates.
fn second_career_file(save: &SaveCopyCandidate, channel: &str) -> String {
    second_career_file_for(&save.db_filename, channel, &save.last_played_at)
}

fn second_career_file_for(db_filename: &str, channel: &str, played: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!("{db_filename}\n{channel}\n{played}").as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    format!("{}.db", uuid::Builder::from_custom_bytes(bytes).into_uuid())
}

/// What a second career takes in place of the career's own id and name.
struct NewIdentity<'a> {
    save_id: &'a str,
    source: CopySource<'a>,
    played: &'a str,
}

/// Give the staged copy its new id and name: one narrow update of `game_meta`, made before
/// anything migrates it, so it works on a copy in an older layout. `Ok(false)` when the copy
/// has no single `game_meta` row to update. The play time is set too, so an unindexed second
/// career left by a stopped run keeps the time its file name was derived from.
fn take_new_identity(staging: &Path, identity: &NewIdentity<'_>) -> rusqlite::Result<bool> {
    let conn = rusqlite::Connection::open(staging)?;
    let own_name: String =
        conn.query_row("SELECT save_name FROM game_meta", [], |row| row.get(0))?;
    let name =
        (identity.source.name_second_career)(&own_name, identity.source.channel, identity.played);
    let changed = conn.execute(
        "UPDATE game_meta SET save_id = ?1, save_name = ?2, last_played_at = ?3",
        rusqlite::params![identity.save_id, name, identity.played],
    )?;
    Ok(changed == 1)
}

/// Copy every save this build can open from `source` into `manager`'s folder, and index each
/// copy, including recovering historical second careers for careers already here (Settings can
/// repeat a copy at any time). Never writes to the source folder.
pub fn copy_saves_into(manager: &mut SaveManager, source: CopySource<'_>) -> SaveCopyReport {
    copy_saves_into_scope(manager, source, true)
}

/// Copy the saves a startup offer names: only the source saves not already here, plus the
/// played-since second careers it offers. Historical recovery of careers that are already here
/// is left to Settings, so accepting the first-launch offer does not register an older snapshot
/// of a career the offer excluded. Never writes to the source folder.
pub fn copy_saves_into_offered(
    manager: &mut SaveManager,
    source: CopySource<'_>,
) -> SaveCopyReport {
    copy_saves_into_scope(manager, source, false)
}

fn copy_saves_into_scope(
    manager: &mut SaveManager,
    source: CopySource<'_>,
    recover_already_here: bool,
) -> SaveCopyReport {
    let source_saves_dir = source.saves_dir;
    let mut plan = plan_save_copy(source_saves_dir);
    let mut report = SaveCopyReport {
        // Taken, not moved: the plan is still needed whole to set aside the played-on careers.
        newer: std::mem::take(&mut plan.newer),
        failed: std::mem::take(&mut plan.unreadable),
        ..SaveCopyReport::default()
    };
    if let Err(error) = manager.reread_index() {
        report
            .failed
            .extend(plan.copyable.into_iter().map(|save| SaveCopyFailure {
                save,
                error: error.clone(),
            }));
        return report;
    }
    let mut here = manager.list_saves().to_vec();
    here.retain(|entry| !entry.file_is_missing(manager.saves_dir()));
    set_aside_played_since(&mut plan, &here, source.channel);
    let base_listed = |filename: &str| here.iter().any(|own| own.db_filename == filename);
    for save in plan.copyable {
        if recover_already_here && base_listed(&save.db_filename) {
            let file = second_career_file(&save, source.channel);
            absorb_stale_adoptions(manager, &save, source.channel, &file, &mut report);
        }
        match copy_one(manager, source_saves_dir, &save, &save.db_filename, None) {
            Ok(CopyOutcome::Copied) => report.copied.push(save),
            Ok(CopyOutcome::AlreadyPresent) => report.already_present.push(save),
            Err(error) => report.failed.push(SaveCopyFailure { save, error }),
        }
    }
    for save in plan.played_since {
        let file = second_career_file(&save, source.channel);
        absorb_stale_adoptions(manager, &save, source.channel, &file, &mut report);
        let identity = NewIdentity {
            save_id: file.trim_end_matches(".db"),
            source,
            played: &save.last_played_at,
        };
        match copy_one(manager, source_saves_dir, &save, &file, Some(&identity)) {
            Ok(CopyOutcome::Copied) => report.copied_as_new.push(save),
            Ok(CopyOutcome::AlreadyPresent) => report.already_present.push(save),
            Err(error) => report.failed.push(SaveCopyFailure { save, error }),
        }
    }
    report
}

fn absorb_stale_adoptions(
    manager: &mut SaveManager,
    save: &SaveCopyCandidate,
    channel: &str,
    current_destination: &str,
    report: &mut SaveCopyReport,
) {
    for stale in adopt_stale_second_careers(manager, save, channel, current_destination) {
        match stale {
            Ok(adopted) => report.copied_as_new.push(adopted),
            Err(failure) => report.failed.push(failure),
        }
    }
}

/// Adopt unindexed second careers for `save` whose source played on again before a stopped run
/// could be retried: their file name is no longer the one for the source's current play, so
/// only the play time stored in the file ties them back to this career's file and channel.
/// Each adopted file is reported with its own name and play time; a failure is returned beside
/// any successes so one unreadable file neither hides them nor blocks the current copy.
fn adopt_stale_second_careers(
    manager: &mut SaveManager,
    save: &SaveCopyCandidate,
    channel: &str,
    current_destination: &str,
) -> Vec<Result<SaveCopyCandidate, SaveCopyFailure>> {
    let mut results = Vec::new();
    let (paths, complete) = save_files_with_errors(manager.saves_dir());
    if !complete {
        results.push(Err(SaveCopyFailure {
            save: save.clone(),
            error: COPY_FAILED_ERROR.to_string(),
        }));
    }
    for path in paths {
        let Some(filename) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        // By name first: reading a save cut short mid-write copies it whole.
        if filename == current_destination
            || !is_second_career_filename(filename)
            || manager.lists_save_file(filename)
        {
            continue;
        }
        let Some(identity) = second_career_identity(&path) else {
            results.push(Err(SaveCopyFailure {
                save: SaveCopyCandidate {
                    db_filename: filename.to_string(),
                    last_played_at: String::new(),
                    ..save.clone()
                },
                error: COPY_FAILED_ERROR.to_string(),
            }));
            continue;
        };
        if identity.save_id != filename.trim_end_matches(".db")
            || second_career_file_for(&save.db_filename, channel, &identity.played) != filename
        {
            continue;
        }
        let stale = SaveCopyCandidate {
            db_filename: filename.to_string(),
            name: save.name.clone(),
            manager_name: identity.manager_name,
            team_name: identity.team_name,
            last_played_at: identity.played,
            copied_from_played_at: String::new(),
        };
        match adopt_published(manager, &path, None, Published::Earlier) {
            Ok(CopyOutcome::Copied) => results.push(Ok(stale)),
            Ok(CopyOutcome::AlreadyPresent) => {}
            Err(error) => results.push(Err(SaveCopyFailure { save: stale, error })),
        }
    }
    results
}

/// Whether `filename` is a second-career file name: a `.db` whose stem is the version 8 UUID
/// `second_career_file_for` derives. An unreadable file by such a name is reported as a stale
/// recovery failure instead of being silently skipped as an unrelated save.
pub(crate) fn is_second_career_filename(filename: &str) -> bool {
    filename
        .strip_suffix(".db")
        .and_then(|stem| uuid::Uuid::parse_str(stem).ok())
        .is_some_and(|id| id.get_version_num() == 8)
}

/// What an unindexed second-career save carries in its own database, read without migrating or
/// writing it. Manager and team names are best-effort, so a file that cannot
/// load still reports its identity for the failure list.
struct StaleSecondCareer {
    save_id: String,
    played: String,
    manager_name: String,
    team_name: String,
}

/// A second career whose conversion was cut short has a journal beside it that a read-only
/// connection cannot roll back, so its identity is read from a copy where it is (#1709). `None`
/// for one with a write-ahead log, which even a read-only connection adds files to.
fn second_career_identity(path: &Path) -> Option<StaleSecondCareer> {
    if uses_write_ahead_log(path) {
        return None;
    }
    if !is_hot_journal(&sidecar(path, "-journal")).ok()? {
        return identity_in(path);
    }
    let folder = tempfile::tempdir().ok()?;
    let as_it_was = consistent_copy(path, folder.path(), path.file_name()?.to_str()?).ok()?;
    identity_in(&as_it_was)
}

fn identity_in(path: &Path) -> Option<StaleSecondCareer> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let (save_id, played, manager_id): (String, String, Option<String>) = conn
        .query_row(
            "SELECT save_id, last_played_at, manager_id FROM game_meta",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .ok()?;
    let mut manager_name = String::new();
    let mut team_name = String::new();
    if let Some(manager_id) = manager_id {
        let manager: rusqlite::Result<(String, String, Option<String>)> = conn.query_row(
            "SELECT first_name, last_name, team_id FROM managers WHERE id = ?1",
            rusqlite::params![manager_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        );
        if let Ok((first_name, last_name, team_id)) = manager {
            manager_name = format!("{first_name} {last_name}");
            if let Some(team_id) = team_id {
                let team: rusqlite::Result<String> = conn.query_row(
                    "SELECT name FROM teams WHERE id = ?1",
                    rusqlite::params![team_id],
                    |row| row.get(0),
                );
                if let Ok(name) = team {
                    team_name = name;
                }
            }
        }
    }
    Some(StaleSecondCareer {
        save_id,
        played,
        manager_name,
        team_name,
    })
}

enum CopyOutcome {
    Copied,
    AlreadyPresent,
}

/// Copy `save` to `destination_name` in this build's folder. With `identity`, the copy becomes
/// a second career: it takes that id and name before it is published.
fn copy_one(
    manager: &mut SaveManager,
    source_saves_dir: &Path,
    save: &SaveCopyCandidate,
    destination_name: &str,
    identity: Option<&NewIdentity<'_>>,
) -> Result<CopyOutcome, String> {
    // A save's file name is its save id, so the same name here is the same save. It only
    // counts as already there once the index lists it: a run that stopped between publishing and
    // indexing leaves the file unlisted, and that file is indexed now rather than replaced. The
    // destination's name, not the source's: a second career lands under a name of its own.
    let destination = manager.saves_dir().join(destination_name);
    if regular_file_present(&destination).map_err(|_| COPY_FAILED_ERROR.to_string())? {
        if manager.lists_save_file(destination_name) {
            return Ok(CopyOutcome::AlreadyPresent);
        }
        // Nothing ties a file an earlier attempt left to what the source holds now: it is
        // indexed with its own play time and no record of its source.
        return adopt_published(manager, &destination, None, Published::Earlier);
    }
    let source = source_saves_dir.join(&save.db_filename);
    let staging = consistent_copy(&source, manager.saves_dir(), &save.db_filename)
        .map_err(|failure| failure.error_key())?;
    let Ok(copied_from) = verified_play_time(source_saves_dir, save, &staging) else {
        discard_staging(&staging);
        return Err(SOURCE_IN_USE_ERROR.to_string());
    };
    if let Some(identity) = identity
        && !matches!(take_new_identity(&staging, identity), Ok(true))
    {
        discard_staging(&staging);
        return Err(COPY_FAILED_ERROR.to_string());
    }
    match publish_without_replacing(&staging, &destination) {
        Ok(true) => {}
        Ok(false) => return Ok(CopyOutcome::AlreadyPresent),
        Err(_) => return Err(COPY_FAILED_ERROR.to_string()),
    }
    let had_no_copies = matches!(crate::before_upgrade::bytes_kept(&destination), Ok(None));
    let outcome = adopt_published(
        manager,
        &destination,
        copied_from.as_deref(),
        Published::Now,
    );
    // The career did not stay, so neither does the copy its upgrade made: the source has it still.
    if had_no_copies && !destination.exists() {
        crate::before_upgrade::delete_copies(&destination);
        return outcome.map_err(with_no_copy_kept);
    }
    outcome
}

/// `error`, an i18n key, for a career of which nothing stayed here: without the copy that an upgrade
/// of the player's own career would have kept.
fn with_no_copy_kept(error: String) -> String {
    if error == SaveLoadError::DiskFullCopyKept.i18n_key() {
        SaveLoadError::DiskFull.i18n_key()
    } else if error == SaveLoadError::UpgradeFailedCopyKept.i18n_key() {
        COPY_FAILED_ERROR.to_string()
    } else {
        error
    }
}

/// The play time the source's index gives the copied save, once the copy is checked against
/// it: that index still gives the planned time, and the save's own game_meta, which saving
/// stamps before the index, is no later. A save written after planning fails one or the other,
/// even between its file being written and its index stamped (#583).
///
/// `Ok(None)` when there is nothing to check against: the source's index did not list the save,
/// or a time does not parse. The copy then records no source. `Err` when the copy holds a later
/// save than the one planned: it is refused, and the next attempt plans again.
fn verified_play_time(
    source_saves_dir: &Path,
    save: &SaveCopyCandidate,
    staging: &Path,
) -> Result<Option<String>, ()> {
    if save.last_played_at.is_empty() {
        return Ok(None);
    }
    let index_now = load_index(&source_saves_dir.join("save_index.json"))
        .ok()
        .flatten();
    let still_planned = index_now.as_ref().is_some_and(|index| {
        index.saves.iter().any(|entry| {
            entry.db_filename == save.db_filename && entry.last_played_at == save.last_played_at
        })
    });
    if !still_planned {
        return Err(());
    }
    let planned = chrono::DateTime::parse_from_rfc3339(&save.last_played_at).ok();
    let written =
        staged_played_at(staging).and_then(|at| chrono::DateTime::parse_from_rfc3339(&at).ok());
    match (planned, written) {
        (Some(planned), Some(written)) if written > planned => Err(()),
        (Some(_), Some(_)) => Ok(Some(save.last_played_at.clone())),
        _ => Ok(None),
    }
}

/// The play time the staged copy's own game_meta gives, read before anything migrates it.
fn staged_played_at(staging: &Path) -> Option<String> {
    let conn = rusqlite::Connection::open(staging).ok()?;
    conn.query_row("SELECT last_played_at FROM game_meta", [], |row| row.get(0))
        .ok()
}

/// Who put the file at the destination: this attempt, or an earlier one that stopped before
/// indexing it. Only a file this attempt created is ever removed; the other may be the only
/// nightly copy of the save.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Published {
    Now,
    Earlier,
}

/// Index a save published into the manager's folder. When it cannot be listed, remove it if this
/// attempt created it.
fn adopt_published(
    manager: &mut SaveManager,
    destination: &Path,
    copied_from: Option<&str>,
    published: Published,
) -> Result<CopyOutcome, String> {
    // Before anything migrates it: a save whose tables contradict its version would be migrated
    // into something half-built and then fail on a read with no useful reason (#1528).
    let outcome = crate::game_database::check_save_before_migrating(destination)
        .map_err(|error| match error {
            SaveLoadError::IncompatibleLayout { .. } => DEVELOPMENT_BUILD_ERROR.to_string(),
            other => other.i18n_key(),
        })
        .and_then(|()| manager.adopt_save_file(destination, copied_from));
    // Already listed under another file (keep that one, so it is not listed twice), or refused.
    if !matches!(outcome, Ok(true)) && published == Published::Now {
        remove_leftover(destination);
    }
    match outcome {
        Ok(true) => Ok(CopyOutcome::Copied),
        Ok(false) => Ok(CopyOutcome::AlreadyPresent),
        Err(error) => Err(error),
    }
}

fn staging_name(db_filename: &str) -> String {
    format!("{db_filename}.{}.copying", uuid::Uuid::new_v4())
}

/// Whether `name` is that of a staging file of the save `db_filename`, or of its journal. Every
/// part has to match: `<save>.backup` is the player's own, and `<save>.db.<id>.copying` belongs to
/// another save.
pub(crate) fn is_staging_name(name: &str, db_filename: &str) -> bool {
    const HYPHENATED_ID: usize = 36;
    name.strip_prefix(db_filename)
        .and_then(|rest| rest.strip_prefix('.'))
        .map(|rest| rest.strip_suffix("-journal").unwrap_or(rest))
        .and_then(|rest| rest.strip_suffix(".copying"))
        .is_some_and(|id| id.len() == HYPHENATED_ID && uuid::Uuid::try_parse(id).is_ok())
}

/// Copy `source` into a staging file in `dir`, under a name no index rebuild picks up: a copy
/// cut short leaves a `.copying` file, never a `.db` that looks like a save. The name is unique
/// and the file is created exclusively, because nothing stops two nightly windows copying the
/// same save at once: the save manager's lock is per process.
fn stage_copy(source: &Path, dir: &Path, db_filename: &str) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let staging = dir.join(staging_name(db_filename));
    let mut target = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staging)?;
    let copied = fs::File::open(source)
        .and_then(|mut from| std::io::copy(&mut from, &mut target))
        .and_then(|_| target.sync_all());
    drop(target);
    if let Err(error) = copied {
        remove_leftover(&staging);
        return Err(error);
    }
    Ok(staging)
}

/// One committed state of `source`, staged in `dir` under a name no index rebuild picks up, read
/// without writing to `source`. Shared by the copy from the other build's folder and the index
/// rebuild in this build's own (#1640), so both read a save another connection may be writing
/// the same way.
pub(crate) fn consistent_copy(
    source: &Path,
    dir: &Path,
    db_filename: &str,
) -> Result<PathBuf, SnapshotFailure> {
    // A write-ahead log is refused whether its header says WAL or a `-wal` file is beside a
    // rollback-mode file: opening either read-only can create `-shm` in the source folder.
    if uses_write_ahead_log(source) {
        return Err(SnapshotFailure::InUse);
    }
    let journal = sidecar(source, "-journal");
    // A journal that is not a regular file (a link, a folder) is never one SQLite left, and is
    // refused before anything follows it: neither this check nor SQLite opens what a link points
    // at (#1640). One that cannot be read may hold what a cut-short write replaced: refused before
    // anything opens the source, whatever the snapshot would answer. (Its bytes do not route the
    // copy; see below.)
    if let Ok(metadata) = fs::symlink_metadata(&journal)
        && (!metadata.is_file() || is_hot_journal(&journal).is_err())
    {
        return Err(SnapshotFailure::CopyFailed);
    }

    // Route by lock state: try the snapshot first, so a live writer (whose spilled journal is
    // hot) is waited out or refused as in use, never byte-copied mid-write (#1536). Only a hot
    // journal no process holds — a write truly cut short — falls back to the staged copy.
    match snapshot_into_classified(source, dir, db_filename) {
        Err(SnapshotFailure::HotJournal) => roll_back_on_a_copy(source, &journal, dir, db_filename),
        result => result,
    }
}

/// A save whose write was cut short, copied with its journal and rolled back on the copy: the
/// career as it was before that write. The source keeps its journal for its own build.
fn roll_back_on_a_copy(
    source: &Path,
    journal: &Path,
    dir: &Path,
    db_filename: &str,
) -> Result<PathBuf, SnapshotFailure> {
    // A journal that cannot be read, or that is not in fact hot, contradicts the rollback
    // answer: the save cannot be trusted either way.
    let Ok(true) = is_hot_journal(journal) else {
        return Err(SnapshotFailure::CopyFailed);
    };
    let before = fingerprint(source);
    let staging = stage_copy(source, dir, db_filename)?;
    // A write cut short is in the file only in part; its journal holds what that part replaced.
    // Both are copied, the save first: SQLite writes a page's original to the journal before it
    // overwrites the page, so a journal copied after the save holds every page the copied save
    // had overwritten.
    if let Err(error) = fs::copy(journal, sidecar(&staging, "-journal")) {
        discard_staging(&staging);
        return Err(error.into());
    }
    // The other build may be running. A write that began, ended or went on during the copy
    // leaves pages from before and after it in the copy, which can still read as a save and only
    // fail on load. Checked once, after the copy, for the save and its journal alike.
    if !copied_cleanly(before, source) {
        discard_staging(&staging);
        return Err(SnapshotFailure::InUse);
    }
    #[cfg(test)]
    test_cleared_away::at(test_cleared_away::Moment::ToRollBack, &staging);
    let rolled_back = roll_back_cut_short_write(&staging);
    // Asked last: the journal is only cleared away after the copy, so it was there for a copy that
    // still is.
    if !staging.exists() {
        discard_staging(&staging);
        return Err(CLEARED_AWAY);
    }
    if rolled_back.is_err() {
        discard_staging(&staging);
        return Err(SnapshotFailure::CopyFailed);
    }
    Ok(staging)
}

/// Nothing at all at `path`, not even a broken link. Anything else there, or an error asking,
/// is something.
pub(crate) fn is_absent(path: &Path) -> bool {
    matches!(regular_file_present(path), Ok(false))
}

pub(crate) const SQLITE_SIDECARS: [&str; 3] = ["-journal", "-wal", "-shm"];

/// Neither the database nor its SQLite files may be links or folders.
pub(crate) fn regular_file_present(path: &Path) -> std::io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(true),
        Ok(_) => Err(std::io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// A database removed by an older build or moved by hand can leave pages
/// SQLite would replay into the new copy. Keep them outside SQLite's names.
fn publish_copy(staging: &Path, destination: &Path) -> std::io::Result<bool> {
    if regular_file_present(destination)? {
        return Ok(false);
    }
    for suffix in SQLITE_SIDECARS {
        let path = sidecar(destination, suffix);
        if !regular_file_present(&path)? {
            continue;
        }
        let mut kept = sidecar(&path, ".leftover");
        if regular_file_present(&kept)? {
            kept = sidecar(&path, &format!(".{}.leftover", uuid::Uuid::new_v4()));
        }
        // Another window can save the career again while this copy is staged.
        if regular_file_present(destination)? {
            return Ok(false);
        }
        if !put_in_place(&path, &kept)? {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
        log::warn!("[save_copy] moved {path:?} to {kept:?} before copying");
        // The hard-link fallback can leave both names if unlinking failed.
        if !is_absent(&path) {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
    }
    put_in_place(staging, destination)
}

/// Drop the staging name even if a leftover could not be moved.
fn publish_without_replacing(staging: &Path, destination: &Path) -> std::io::Result<bool> {
    let published = publish_copy(staging, destination);
    remove_leftover(staging);
    published
}

/// Put `staging` at `destination` unless something is already there. `Ok(false)` when the
/// destination was taken, which another window's copy (since played and saved) can do after this
/// copy checked it. A plain `rename` would replace that file. The staging name can still be there
/// afterwards.
pub(crate) fn put_in_place(staging: &Path, destination: &Path) -> std::io::Result<bool> {
    put_in_place_by(move_without_replacing, staging, destination)
}

/// [`put_in_place`], by `move_without_replacing` or what a test does in its place.
///
/// A disk that can neither move a file without replacing one nor hard-link it (some drivers for
/// exFAT) is the only one where the destination is looked at and then renamed to, which leaves a
/// moment between the two.
fn put_in_place_by(
    move_without_replacing: impl Fn(&Path, &Path) -> std::io::Result<()>,
    staging: &Path,
    destination: &Path,
) -> std::io::Result<bool> {
    use std::io::ErrorKind;

    match move_without_replacing(staging, destination) {
        Ok(()) => return Ok(true),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => return Ok(false),
        Err(error) if !is_unsupported(&error) => return Err(error),
        Err(_) => {}
    }
    match fs::symlink_metadata(destination) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            fs::rename(staging, destination).map(|()| true)
        }
        Err(error) => Err(error),
    }
}

/// In one step for every other program: with the system's own move that never replaces, or a hard
/// link where the disk has no such move.
fn move_without_replacing(staging: &Path, destination: &Path) -> std::io::Result<()> {
    let mut staged = tempfile::TempPath::try_from_path(staging)?;
    // Whoever staged the file still has a use for it when it cannot be moved.
    staged.disable_cleanup(true);
    staged
        .persist_noclobber(destination)
        .map_err(|failure| failure.error)
}

/// Whether the disk has no such move and no hard links, rather than refusing this one. The standard
/// library has no kind of its own for two of the answers: EPERM, which Unix gives for a hard link and
/// is not a lack of permission (EACCES), and ENOTSUP, which macOS gives for the move.
fn is_unsupported(error: &std::io::Error) -> bool {
    const EPERM: i32 = 1;
    const MACOS_ENOTSUP: i32 = 45;
    let code = error.raw_os_error();
    error.kind() == std::io::ErrorKind::Unsupported
        || (cfg!(unix) && code == Some(EPERM))
        || (cfg!(target_os = "macos") && code == Some(MACOS_ENOTSUP))
}

/// A file's length and modification time, or `None` when it is not there.
type FileStamp = Option<(u64, std::time::SystemTime)>;

fn stamp(path: &Path) -> FileStamp {
    let metadata = fs::metadata(path).ok()?;
    Some((metadata.len(), metadata.modified().ok()?))
}

/// The source save as it stood before a copy: the file, SQLite's change counter in it, its
/// rollback journal, and whether a write-ahead log sat beside it. Length and modification time
/// alone miss a write in place within one tick of the file system's clock; the counter does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fingerprint {
    save: FileStamp,
    change_counter: Option<u32>,
    journal: FileStamp,
    has_wal: bool,
}

fn fingerprint(path: &Path) -> Fingerprint {
    Fingerprint {
        save: stamp(path),
        change_counter: change_counter_of(path),
        journal: stamp(&sidecar(path, "-journal")),
        has_wal: sidecar(path, "-wal").exists(),
    }
}

/// SQLite's file change counter, read from the header bytes; `None` when they cannot be read.
pub(crate) fn change_counter_of(path: &Path) -> Option<u32> {
    let mut header = [0u8; CHANGE_COUNTER_OFFSET + 4];
    fs::File::open(path).ok()?.read_exact(&mut header).ok()?;
    let mut counter = [0u8; 4];
    counter.copy_from_slice(&header[CHANGE_COUNTER_OFFSET..]);
    Some(u32::from_be_bytes(counter))
}

/// Whether the source stayed still while it was copied: the save and its journal are what they
/// were before, and no write-ahead log holds a write the file does not have yet.
fn copied_cleanly(before: Fingerprint, source: &Path) -> bool {
    before.save.is_some() && !before.has_wal && fingerprint(source) == before
}

/// The file SQLite keeps beside `db_path` under `suffix` (`-journal`, `-wal`).
pub(crate) fn sidecar(db_path: &Path, suffix: &str) -> PathBuf {
    let mut path = db_path.as_os_str().to_owned();
    path.push(suffix);
    PathBuf::from(path)
}

/// Whether SQLite would roll `journal` back: its first byte is not zero. One that is not there,
/// is empty, or starts with a zero is not hot: a finished write in PERSIST mode zeroes the
/// header, and in TRUNCATE mode empties the file. A journal that cannot be read is an error,
/// never "not hot": the save copied without it could hold half a write. So is one that is no
/// regular file, which is not opened: SQLite never leaves a link there, and a pipe would hang.
pub(crate) fn is_hot_journal(journal: &Path) -> std::io::Result<bool> {
    match fs::symlink_metadata(journal) {
        Ok(metadata) if !metadata.is_file() => {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        _ => {}
    }
    let mut file = fs::File::open(journal)?;
    let mut first = [0u8; 1];
    Ok(file.read(&mut first)? == 1 && first[0] != 0)
}

/// Roll back the write cut short in the staged copy, using the journal copied beside it, the way
/// SQLite does when it next reads a database with a hot journal. Never run on a source file. A copy
/// that is not there is not made: SQLite would take an empty file for a sound database.
fn roll_back_cut_short_write(staging: &Path) -> Result<(), rusqlite::Error> {
    let journal = sidecar(staging, "-journal");
    if !journal.exists() {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let conn = Connection::open_with_flags(staging, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let tables: i64 = conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))?;
    drop(conn);
    if tables == 0 || journal.exists() {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(())
}

/// Remove a staged copy and then the journal staged beside it, in that order: the copy without its
/// journal would pass for a whole one. So the journal stays when the copy does, as on Windows while
/// another window has it open.
pub(crate) fn discard_staging(staging: &Path) {
    if remove_leftover(staging) {
        remove_leftover(&sidecar(staging, "-journal"));
    }
}

/// SQLite's file-format version is 2 in WAL mode (and 1 for a rollback journal). Read from the
/// header without opening the file as a database.
fn is_wal(path: &Path) -> bool {
    let mut header = [0u8; 20];
    if fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut header))
        .is_err()
    {
        return false;
    }
    &header[..SQLITE_MAGIC.len()] == SQLITE_MAGIC && (header[18] == 2 || header[19] == 2)
}

/// Whether `source` uses a write-ahead log: its header says WAL, or a `-wal` file sits beside a
/// rollback-mode save. Either is refused before the source is opened.
pub(crate) fn uses_write_ahead_log(source: &Path) -> bool {
    sidecar(source, "-wal").exists() || is_wal(source)
}

/// How long the source may stay locked before the copy gives up, in one continuous stretch.
const LOCK_WAIT: Duration = Duration::from_millis(250);
/// SQLite starts a backup over whenever the source changes. This long, and this many times, are
/// waited out before a source that keeps changing is given up on. A copy that only gets on slowly
/// has no limit: a long career on a slow disk takes minutes.
const RESTARTS_WAIT: Duration = Duration::from_secs(30);
const RESTARTS_WAITED_OUT: u32 = 3;

/// Tells a backup that gets on, however slowly, from one that never will.
struct BackupBudget {
    restarts_deadline: Instant,
    restarts: u32,
    pages_copied: i32,
    busy_since: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
enum BackupVerdict {
    Continue,
    Stop,
}

impl BackupBudget {
    fn new(now: Instant) -> Self {
        Self {
            restarts_deadline: now + RESTARTS_WAIT,
            restarts: 0,
            pages_copied: 0,
            busy_since: None,
        }
    }

    /// Judge a step that is not `Done`. `More` copied pages, so it clears any lock wait, but a step
    /// that leaves no more of them copied than the one before has started over. A retryable result
    /// starts the lock clock, which only counts continuous contention.
    fn judge(
        &mut self,
        step: &rusqlite::backup::StepResult,
        progress: rusqlite::backup::Progress,
        now: Instant,
    ) -> BackupVerdict {
        if matches!(step, rusqlite::backup::StepResult::More) {
            self.busy_since = None;
            let pages_copied = progress.pagecount - progress.remaining;
            let started_over = pages_copied <= self.pages_copied;
            self.pages_copied = pages_copied;
            if !started_over {
                return BackupVerdict::Continue;
            }
            self.restarts += 1;
            return if self.restarts >= RESTARTS_WAITED_OUT && now >= self.restarts_deadline {
                BackupVerdict::Stop
            } else {
                BackupVerdict::Continue
            };
        }
        let since = *self.busy_since.get_or_insert(now);
        if now.saturating_duration_since(since) >= LOCK_WAIT {
            BackupVerdict::Stop
        } else {
            BackupVerdict::Continue
        }
    }
}

/// Snapshot `source` into a staging file in `dir`, under a name no index rebuild picks up: a copy
/// cut short leaves a `.copying` file, never a `.db` that looks like a save. The name is unique,
/// and SQLite creates the destination.
///
/// The source is opened read-only and never migrated. SQLite's online backup reads one committed
/// state through its own locks, so a writer that spills and rolls back during the snapshot cannot
/// leave one of its uncommitted pages in the copy (#1536). A WAL-mode source is refused before it
/// is opened, because a read-only connection would create its sidecars in the source folder.
/// Why a snapshot could not be taken, as the copy routes on it: a source another connection is
/// writing (waited out, then refused), one no process holds but whose hot journal must be rolled
/// back first (a genuine cut-short write, staged and rolled back on the copy instead), a source
/// that is not an SQLite database at all, or one that could not be read or copied. The index
/// rebuild tells the third (a verdict on the file) from the others (a moment that may pass).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SnapshotFailure {
    InUse,
    HotJournal,
    NotADatabase,
    /// No room for the copy.
    DiskFull,
    CopyFailed,
}

impl From<std::io::Error> for SnapshotFailure {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => Self::DiskFull,
            _ => Self::CopyFailed,
        }
    }
}

impl SnapshotFailure {
    fn error_key(&self) -> String {
        match self {
            SnapshotFailure::InUse => SOURCE_IN_USE_ERROR.to_string(),
            SnapshotFailure::HotJournal
            | SnapshotFailure::NotADatabase
            | SnapshotFailure::DiskFull
            | SnapshotFailure::CopyFailed => COPY_FAILED_ERROR.to_string(),
        }
    }
}

fn snapshot_into_classified(
    source: &Path,
    dir: &Path,
    db_filename: &str,
) -> Result<PathBuf, SnapshotFailure> {
    if uses_write_ahead_log(source) {
        return Err(SnapshotFailure::InUse);
    }
    fs::create_dir_all(dir)?;
    let staging = dir.join(staging_name(db_filename));
    let from = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|error| snapshot_failure(&error))?;
    // A copy runs at first launch: wait only long enough for a writer that is finishing a page,
    // not for a whole save. The loop below paces retries itself.
    from.busy_timeout(Duration::ZERO)
        .map_err(|error| snapshot_failure(&error))?;

    let mut begun = false;
    let result = (|| -> Result<bool, rusqlite::Error> {
        let mut copy = Connection::open(&staging)?;
        begun = true;
        let backup = rusqlite::backup::Backup::new(&from, &mut copy)?;
        let mut budget = BackupBudget::new(Instant::now());
        loop {
            let step = backup.step(128)?;
            if matches!(step, rusqlite::backup::StepResult::Done) {
                return Ok(true);
            }
            let now = Instant::now();
            #[cfg(test)]
            let now = now + test_slow_disk::time_lost();
            let verdict = budget.judge(&step, backup.progress(), now);
            if matches!(verdict, BackupVerdict::Stop) {
                return Ok(false);
            }
            #[cfg(test)]
            test_cleared_away::at(test_cleared_away::Moment::Underway, &staging);
            if !matches!(step, rusqlite::backup::StepResult::More) {
                #[cfg(test)]
                test_busy_hook::notify(source);
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    })();
    match result {
        Ok(true) => {}
        Ok(false) => {
            discard_staging(&staging);
            return Err(SnapshotFailure::InUse);
        }
        // A disk that filled up leaves the copy's own journal behind too.
        Err(error) => {
            let failure = if begun && !staging.exists() {
                CLEARED_AWAY
            } else {
                snapshot_failure(&error)
            };
            discard_staging(&staging);
            return Err(failure);
        }
    }
    drop(from);
    #[cfg(test)]
    test_cleared_away::at(test_cleared_away::Moment::Finished, &staging);

    match fs::OpenOptions::new()
        .write(true)
        .open(&staging)
        .and_then(|file| file.sync_all())
    {
        Ok(()) => Ok(staging),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(CLEARED_AWAY),
        Err(error) => {
            discard_staging(&staging);
            Err(error.into())
        }
    }
}

/// Why a copy that is suddenly gone was not made: another window opened the same career, and cleared
/// the copy away, with its journal, as one that a killed game had left. SQLite fails when it finds
/// the journal gone, and otherwise the sync at the end finds no file.
const CLEARED_AWAY: SnapshotFailure = SnapshotFailure::InUse;

/// Why a snapshot could not be taken: a source another connection is writing, or a source that is
/// no longer readable as a database. A busy source is not a corrupt one, and the player is told the
/// stable build is using it rather than that the save is broken. A hot journal no process holds
/// answers `SQLITE_READONLY_ROLLBACK` on a read-only connection: that is the crash case the
/// staged copy exists for, told apart from a live writer's Busy by its extended code.
fn snapshot_failure(error: &rusqlite::Error) -> SnapshotFailure {
    use rusqlite::ErrorCode;
    let rusqlite::Error::SqliteFailure(failure, _) = error else {
        return SnapshotFailure::CopyFailed;
    };
    if failure.extended_code == rusqlite::ffi::SQLITE_READONLY_ROLLBACK {
        return SnapshotFailure::HotJournal;
    }
    if matches!(
        failure.code,
        ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt
    ) {
        return SnapshotFailure::NotADatabase;
    }
    if failure.code == ErrorCode::DiskFull {
        return SnapshotFailure::DiskFull;
    }
    if matches!(
        failure.code,
        ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked | ErrorCode::ReadOnly
    ) {
        SnapshotFailure::InUse
    } else {
        SnapshotFailure::CopyFailed
    }
}

/// TEST-ONLY: has every step of this thread's snapshots seem to take a minute, as they would on a
/// very slow disk.
#[cfg(test)]
pub(crate) mod test_slow_disk {
    use std::cell::Cell;
    use std::time::Duration;

    thread_local! {
        static STEPS: Cell<Option<u32>> = const { Cell::new(None) };
    }

    /// The disk is as fast as it is again once this is dropped.
    pub(crate) struct SlowDisk;

    impl Drop for SlowDisk {
        fn drop(&mut self) {
            STEPS.set(None);
        }
    }

    pub(crate) fn install() -> SlowDisk {
        STEPS.set(Some(0));
        SlowDisk
    }

    /// How much longer than it did the snapshot seems to have taken, counting one more step.
    pub(super) fn time_lost() -> Duration {
        let steps = STEPS.get().map(|steps| steps + 1);
        STEPS.set(steps);
        Duration::from_secs(60) * steps.unwrap_or(0)
    }

    /// The steps slowed down so far.
    pub(crate) fn steps() -> u32 {
        STEPS.get().unwrap_or(0)
    }
}

/// TEST-ONLY: has this thread's next snapshot cleared away, as another window does that opens the
/// same career.
#[cfg(test)]
mod test_cleared_away {
    use std::cell::Cell;
    use std::path::Path;

    #[derive(Clone, Copy, PartialEq)]
    pub(super) enum Moment {
        Underway,
        Finished,
        /// Copied with the journal of a write cut short, which is still to be rolled back.
        ToRollBack,
    }

    thread_local! {
        static NEXT: Cell<Option<Moment>> = const { Cell::new(None) };
    }

    pub(super) fn install(moment: Moment) {
        NEXT.set(Some(moment));
    }

    pub(super) fn at(moment: Moment, staging: &Path) {
        if NEXT.get() == Some(moment) {
            NEXT.set(None);
            super::discard_staging(staging);
        }
    }
}

/// TEST-ONLY: tells a writer's thread that the snapshot has met its lock, so a rollback can be
/// released into the copy instead of racing a fixed sleep.
#[cfg(test)]
mod test_busy_hook {
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::sync::{Mutex, OnceLock};

    type BusySlot = Option<(PathBuf, Sender<()>)>;

    static BUSY: OnceLock<Mutex<BusySlot>> = OnceLock::new();

    fn slot() -> &'static Mutex<BusySlot> {
        BUSY.get_or_init(|| Mutex::new(None))
    }

    /// Watch `path` for its first Busy result. Only one test may watch at a time.
    pub(super) fn install(path: &Path) -> Receiver<()> {
        let (sender, receiver) = channel();
        *slot().lock().expect("the busy hook lock") = Some((path.to_path_buf(), sender));
        receiver
    }

    pub(super) fn clear() {
        *slot().lock().expect("the busy hook lock") = None;
    }

    pub(super) fn notify(path: &Path) {
        let guard = slot().lock().expect("the busy hook lock");
        if let Some((watched, sender)) = guard.as_ref()
            && watched == path
        {
            let _ = sender.send(());
        }
    }
}

/// Whether nothing is at `path` now.
fn remove_leftover(path: &Path) -> bool {
    match fs::remove_file(path) {
        Ok(()) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => true,
        Err(error) => {
            log::warn!("[save_copy] could not remove {}: {}", path.display(), error);
            false
        }
    }
}

/// The `.db` files directly in `dir`, by file name. Snapshots (`.db.snap-*`) and journals are
/// not saves.
fn save_files_in(dir: &Path) -> Vec<PathBuf> {
    save_files_with_errors(dir).0
}

/// [`save_files_in`], plus whether every folder entry could be inspected. Discovery keeps every
/// file it did read when one entry fails, and returns `false` so callers that must never mistake
/// a partial list for a complete one can report it.
fn save_files_with_errors(dir: &Path) -> (Vec<PathBuf>, bool) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (Vec::new(), false);
    };
    let mut complete = true;
    // Regular files only: a symlink alias would be offered twice, and its journal looked for
    // beside the link rather than the save. Text names only: the index records a file name as
    // text, and a lossy rendering of one name can collide with another file's.
    let mut files = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                complete = false;
                continue;
            }
        };
        let kind = match entry.file_type() {
            Ok(kind) => kind,
            Err(_) => {
                complete = false;
                continue;
            }
        };
        if !kind.is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "db")
            && path.file_name().and_then(|name| name.to_str()).is_some()
        {
            files.push(path);
        }
    }
    files.sort();
    (files, complete)
}

fn describe(path: &Path, index: Option<&SaveIndex>) -> SaveCopyCandidate {
    let db_filename = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    match index.and_then(|index| {
        index
            .saves
            .iter()
            .find(|entry| entry.db_filename == db_filename)
    }) {
        Some(entry) => SaveCopyCandidate {
            db_filename,
            name: entry.name.clone(),
            manager_name: entry.manager_name.clone(),
            team_name: entry.team_name.clone(),
            last_played_at: entry.last_played_at.clone(),
            copied_from_played_at: entry.copied_from_played_at.clone(),
        },
        None => SaveCopyCandidate {
            name: path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default(),
            db_filename,
            manager_name: String::new(),
            team_name: String::new(),
            last_played_at: String::new(),
            copied_from_played_at: String::new(),
        },
    }
}

/// What the planner reads of a save's SQLite header.
pub(crate) struct SqliteHeader {
    /// The number of migrations the save has had.
    user_version: i64,
    /// Zero for a file with no tables.
    schema_cookie: u32,
}

impl SqliteHeader {
    /// Tables, but no migration of ours: every save a release or this build writes has had at
    /// least one, so this is the early development format (#1528).
    fn is_legacy_development_format(&self) -> bool {
        self.user_version == 0 && self.schema_cookie != 0
    }

    pub(crate) fn user_version(&self) -> i64 {
        self.user_version
    }

    /// Whether the file has any tables: zero is a file SQLite made but nothing was written to.
    pub(crate) fn has_tables(&self) -> bool {
        self.schema_cookie != 0
    }
}

/// The save's header, read from the file without opening it as a database. `Ok(None)` when the
/// file is not an SQLite database (or too short to have a header); an error when it could not be
/// read at all.
pub(crate) fn header_of(path: &Path) -> std::io::Result<Option<SqliteHeader>> {
    let mut header = [0u8; SQLITE_HEADER_LEN];
    match fs::File::open(path)?.read_exact(&mut header) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    if &header[..SQLITE_MAGIC.len()] != SQLITE_MAGIC {
        return Ok(None);
    }
    let word_at = |offset: usize| -> [u8; 4] {
        let mut word = [0u8; 4];
        word.copy_from_slice(&header[offset..offset + 4]);
        word
    };
    Ok(Some(SqliteHeader {
        user_version: i64::from(i32::from_be_bytes(word_at(USER_VERSION_OFFSET))),
        schema_cookie: u32::from_be_bytes(word_at(SCHEMA_COOKIE_OFFSET)),
    }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::migrations::all_migrations;
    use chrono::{TimeZone, Utc};
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;
    use rusqlite::Connection;
    use std::collections::BTreeMap;
    use std::time::SystemTime;

    pub(crate) fn career() -> Game {
        let start = Utc.with_ymd_and_hms(2026, 7, 1, 0, 0, 0).unwrap();
        let mut manager = domain::manager::Manager::new(
            "mgr-user".to_string(),
            "Ada".to_string(),
            "Lovelace".to_string(),
            "1990-01-15".to_string(),
            "GB".to_string(),
        );
        manager.hire("team-001".to_string());
        let team = domain::team::Team::new(
            "team-001".to_string(),
            "London FC".to_string(),
            "LFC".to_string(),
            "GB".to_string(),
            "London".to_string(),
            "London Stadium".to_string(),
            50000,
        );
        Game::new(
            GameClock::new(start),
            manager,
            vec![team],
            vec![],
            vec![],
            vec![],
        )
    }

    /// A stable folder the way the stable build leaves it: real saves and their index.
    fn stable_saves(dir: &Path, names: &[&str]) -> Vec<String> {
        let mut stable = SaveManager::init(dir).unwrap();
        names
            .iter()
            .map(|name| {
                let id = stable.create_save(&career(), name).unwrap();
                format!("{id}.db")
            })
            .collect()
    }

    fn set_user_version(path: &Path, version: i64) {
        let conn = Connection::open(path).unwrap();
        conn.pragma_update(None, "user_version", version).unwrap();
    }

    /// An SQLite file that has had `migrations` migrations and holds no career.
    fn database_at_version(path: &Path, migrations: usize) {
        let mut conn = Connection::open(path).unwrap();
        all_migrations().to_version(&mut conn, migrations).unwrap();
    }

    fn schema_version_of(path: &Path) -> Option<i64> {
        header_of(path)
            .ok()
            .flatten()
            .map(|header| header.user_version)
    }

    /// A career written by an older build: the tables of `MIGRATION_COUNT - 1` migrations, a
    /// `user_version` that says so, and a whole career in it, so it reads back as `load_game`
    /// reads it once this build has migrated the copy.
    ///
    /// Today's writer only knows today's schema, so the career is written at the full schema and
    /// copied into a file built by the real migrations up to `MIGRATION_COUNT - 1`, column by
    /// column for the columns both have. Whatever the next migration adds, the older file keeps
    /// the older layout, and this fixture does not need touching.
    fn older_save(path: &Path, save_id: &str, save_name: &str) {
        older_save_at(path, save_id, save_name, MIGRATION_COUNT - 1);
    }

    /// A career written by a build at `migrations` migrations, the way [`older_save`] builds one.
    fn older_save_at(path: &Path, save_id: &str, save_name: &str, migrations: usize) {
        let current = tempfile::tempdir().unwrap();
        let current_path = current.path().join("current.db");
        let db = crate::game_database::GameDatabase::open(&current_path).unwrap();
        crate::game_persistence::GamePersistenceWriter::write_game(
            &db,
            &career(),
            save_id,
            save_name,
        )
        .unwrap();
        drop(db);

        let mut conn = Connection::open(path).unwrap();
        all_migrations().to_version(&mut conn, migrations).unwrap();
        conn.execute(
            "ATTACH DATABASE ?1 AS current",
            [current_path.to_str().unwrap()],
        )
        .unwrap();
        let tables: Vec<String> = conn
            .prepare("SELECT name FROM main.sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        for table in tables {
            let older = table_columns(&conn, "main", &table);
            let newer = table_columns(&conn, "current", &table);
            let shared: Vec<String> = older
                .into_iter()
                .filter(|column| newer.contains(column))
                .map(|column| format!("\"{column}\""))
                .collect();
            if shared.is_empty() {
                continue;
            }
            let columns = shared.join(", ");
            conn.execute_batch(&format!(
                "DELETE FROM main.\"{table}\";
                 INSERT INTO main.\"{table}\" ({columns}) SELECT {columns} FROM current.\"{table}\";"
            ))
            .unwrap();
        }
        conn.execute("DETACH DATABASE current", []).unwrap();
    }

    /// A career from a development build of an unmerged branch, as the maintainer's stable folder
    /// held three (#1528): develop's layout at 42 migrations, plus the column that branch's own
    /// 43rd migration added (`teams.slot_roles_json`), stamped 43. Develop's 43rd migration is a
    /// different one, so the file's layout matches no version this build knows.
    fn development_build_save(path: &Path, save_name: &str) {
        older_save_at(path, "dev-build", save_name, 42);
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "ALTER TABLE teams ADD COLUMN slot_roles_json TEXT NOT NULL DEFAULT '[]';
             PRAGMA user_version = 43;",
        )
        .unwrap();
    }

    /// A save in the format development builds wrote in early March 2026, before the save index
    /// (#1528): tables kept by the `refinery` migrator, and a `user_version` it never set. No
    /// release wrote it.
    fn legacy_development_save(path: &Path) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE refinery_schema_history (
                 version INTEGER PRIMARY KEY, name TEXT, applied_on TEXT, checksum TEXT);
             INSERT INTO refinery_schema_history VALUES (1, 'initial_schema', '2026-03-04', '1');
             CREATE TABLE game_metadata (id TEXT PRIMARY KEY, manager_name TEXT);
             INSERT INTO game_metadata VALUES ('singleton', 'Joseph Morin');",
        )
        .unwrap();
    }

    /// Leave beside `db_path` the journal a finished write leaves in `journal_mode`: PERSIST
    /// zeroes its header, TRUNCATE empties it. SQLite never rolls either back.
    fn journal_of_a_finished_write(db_path: &Path, journal_mode: &str) -> PathBuf {
        let conn = Connection::open(db_path).unwrap();
        conn.pragma_update(None, "journal_mode", journal_mode)
            .unwrap();
        conn.execute_batch(
            "CREATE TABLE finished_write (x); INSERT INTO finished_write VALUES (1);",
        )
        .unwrap();
        drop(conn);
        let mut journal = db_path.as_os_str().to_owned();
        journal.push("-journal");
        PathBuf::from(journal)
    }

    /// Leave `db_path` as a crash mid-write leaves it: pages of an unfinished transaction already
    /// in the file (it zeroes every `ballast` row, more than the page cache holds, so SQLite has
    /// to spill them), and beside it the hot journal holding what they replaced. Returns the
    /// file's bytes from before the write.
    fn write_cut_short(db_path: &Path) -> Vec<u8> {
        let conn = Connection::open(db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE ballast (x BLOB);
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 300)
             INSERT INTO ballast SELECT randomblob(3000) FROM n;",
        )
        .unwrap();
        drop(conn);
        let before = fs::read(db_path).unwrap();

        let mut journal = db_path.as_os_str().to_owned();
        journal.push("-journal");
        let journal = PathBuf::from(journal);
        let crashed = tempfile::tempdir().unwrap();
        let conn = Connection::open(db_path).unwrap();
        conn.execute_batch(
            "PRAGMA cache_size = 10;
             BEGIN;
             UPDATE ballast SET x = zeroblob(3000);
             UPDATE managers SET first_name = 'Cut Short';",
        )
        .unwrap();
        // The files as a crash at this moment would leave them.
        fs::copy(db_path, crashed.path().join("db")).unwrap();
        fs::copy(&journal, crashed.path().join("journal")).unwrap();
        conn.execute_batch("ROLLBACK").unwrap();
        drop(conn);
        fs::copy(crashed.path().join("db"), db_path).unwrap();
        fs::copy(crashed.path().join("journal"), &journal).unwrap();

        // The fixture is only worth its name if the write reached the file and the journal is hot.
        assert_ne!(
            fs::read(db_path).unwrap(),
            before,
            "no page reached the file"
        );
        assert_ne!(fs::read(&journal).unwrap()[0], 0, "the journal is not hot");
        before
    }

    fn table_columns(conn: &Connection, schema: &str, table: &str) -> Vec<String> {
        conn.prepare(&format!("PRAGMA {schema}.table_info(\"{table}\")"))
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// A stand-in for the app crate's key: plain, so a test can read what it was given.
    fn second_career_name(own_name: &str, channel: &str, played: &str) -> String {
        format!("{own_name} [{channel} {played}]")
    }

    fn from_stable(saves_dir: &Path) -> CopySource<'_> {
        CopySource {
            saves_dir,
            channel: "stable",
            name_second_career: second_career_name,
        }
    }

    const LATER: &str = "2099-03-01T18:00:00+00:00";
    const LATER_INDEX: &str = "2099-03-01T18:00:01+00:00";
    const LATER_STILL: &str = "2099-04-12T21:30:00+00:00";
    const LATER_AGAIN: &str = "2099-05-20T10:15:00+00:00";

    /// The player carries on with `db_filename` in the build that owns `dir`: its last-played
    /// time moves on, in the save and in that build's index, as a save there would move it.
    pub(crate) fn play_on(dir: &Path, db_filename: &str, at: &str) {
        let conn = Connection::open(dir.join(db_filename)).unwrap();
        let changed = conn
            .execute("UPDATE game_meta SET last_played_at = ?1", [at])
            .unwrap();
        assert_eq!(changed, 1);
        drop(conn);
        stamp_index(dir, db_filename, at);
        refresh_checksum(dir, db_filename);
    }

    /// Record the file's checksum in `dir`'s index, as saving does once it has written the file.
    fn refresh_checksum(dir: &Path, db_filename: &str) {
        let index_path = dir.join("save_index.json");
        let mut index: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&index_path).unwrap()).unwrap();
        let entry = index["saves"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|entry| entry["db_filename"] == db_filename)
            .unwrap();
        entry["checksum"] = crate::save_index::compute_checksum(&dir.join(db_filename))
            .unwrap()
            .into();
        fs::write(&index_path, serde_json::to_string(&index).unwrap()).unwrap();
    }

    /// Set the play time `dir`'s index gives `db_filename`, and nothing else: saving stamps the
    /// index a moment after the save's own game_meta, so the two never quite agree.
    fn stamp_index(dir: &Path, db_filename: &str, at: &str) {
        let index_path = dir.join("save_index.json");
        let mut index: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&index_path).unwrap()).unwrap();
        let entry = index["saves"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|entry| entry["db_filename"] == db_filename)
            .unwrap();
        entry["last_played_at"] = at.into();
        fs::write(&index_path, serde_json::to_string(&index).unwrap()).unwrap();
    }

    /// Inspect the import itself. Opening Load Game would recover interrupted copies.
    fn listed(dir: &Path) -> Vec<(String, String)> {
        let mut listed: Vec<(String, String)> = load_index(&dir.join("save_index.json"))
            .unwrap()
            .expect("the import published an index")
            .saves
            .into_iter()
            .map(|entry| (entry.db_filename, entry.name))
            .collect();
        listed.sort();
        listed
    }

    /// A stable career copied here once, then played on in the stable build until `at`.
    /// Given a stable career whose index entry is stamped later than its own game_meta, as saving
    /// stamps them,
    /// when it is copied,
    /// then the copy is listed here with the play time the stable index gives, not the save's
    /// own: the two builds compare index times, and a copy neither has played since must compare
    /// equal (#583).
    #[test]
    fn a_copy_is_listed_with_the_play_time_the_other_index_gives() {
        let stable = tempfile::tempdir().unwrap();
        let here = tempfile::tempdir().unwrap();
        let file = stable_saves(stable.path(), &["Treble"]).remove(0);
        stamp_index(stable.path(), &file, LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(names(&report.copied), vec!["Treble"]);
        let listed = SaveManager::init(here.path())
            .unwrap()
            .load_saves()
            .unwrap();
        assert_eq!(listed[0].last_played_at, LATER);
    }

    /// The play time a save's own game_meta gives: what an index rebuild reads, and what saving
    /// stamps a moment before the index.
    fn game_meta_played_at(dir: &Path, db_filename: &str) -> String {
        Connection::open(dir.join(db_filename))
            .unwrap()
            .query_row("SELECT last_played_at FROM game_meta", [], |row| row.get(0))
            .unwrap()
    }

    /// `dir`'s index entry for `db_filename`.
    fn entry_for(dir: &Path, db_filename: &str) -> SaveEntry {
        SaveManager::init(dir)
            .unwrap()
            .load_saves()
            .unwrap()
            .into_iter()
            .find(|entry| entry.db_filename == db_filename)
            .unwrap()
    }

    /// The `.db` files in `dir`, listed or not.
    fn db_files_in(dir: &Path) -> Vec<String> {
        save_files_in(dir)
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    /// Given a stable career whose index entry is stamped later than its own game_meta, as saving
    /// stamps them,
    /// when it is copied,
    /// then the entry here records the stable index's time as the one it was copied from.
    #[test]
    fn a_copy_records_the_play_time_it_was_copied_from() {
        let stable = tempfile::tempdir().unwrap();
        let here = tempfile::tempdir().unwrap();
        let file = stable_saves(stable.path(), &["Treble"]).remove(0);
        stamp_index(stable.path(), &file, LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();

        copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(entry_for(here.path(), &file).copied_from_played_at, LATER);
    }

    /// Given a stable career copied here by a build that recorded nothing of the copy, so the
    /// entry here has the save's own game_meta time, a moment before the stable index's,
    /// when the saves are copied again, neither build having played it since,
    /// then nothing arrives: a copy whose source is not known never becomes a second career.
    #[test]
    fn a_copy_made_before_copies_were_recorded_is_not_copied_again() {
        let stable = tempfile::tempdir().unwrap();
        let here = tempfile::tempdir().unwrap();
        let file = stable_saves(stable.path(), &["Treble"]).remove(0);
        stamp_index(stable.path(), &file, LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();
        copy_saves_into(&mut manager, from_stable(stable.path()));
        let own_time = game_meta_played_at(here.path(), &file);
        forget_where_copied_from(here.path(), &file, &own_time);
        let mut upgraded = SaveManager::init(here.path()).unwrap();

        let report = copy_saves_into(&mut upgraded, from_stable(stable.path()));

        assert!(report.copied_as_new.is_empty(), "{report:?}");
        assert_eq!(names(&report.already_present), vec!["Treble"]);
        assert_eq!(listed(here.path()).len(), 1);
    }

    /// Rewrite `dir`'s entry for `db_filename` as a build before #583's copy record wrote it:
    /// played at `own_time`, nothing recorded of the copy.
    fn forget_where_copied_from(dir: &Path, db_filename: &str, own_time: &str) {
        let index_path = dir.join("save_index.json");
        let mut index: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&index_path).unwrap()).unwrap();
        let entry = index["saves"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|entry| entry["db_filename"] == db_filename)
            .unwrap();
        entry["last_played_at"] = own_time.into();
        entry
            .as_object_mut()
            .unwrap()
            .remove("copied_from_played_at");
        fs::write(&index_path, serde_json::to_string(&index).unwrap()).unwrap();
    }

    /// Given a stable career copied here, after which the index here was lost and rebuilt from
    /// the files, which gives the copy its game_meta time and no record of the copy,
    /// when the saves are copied again, neither build having played it since,
    /// then nothing arrives.
    #[test]
    fn copying_again_after_the_index_here_is_rebuilt_adds_nothing() {
        let stable = tempfile::tempdir().unwrap();
        let here = tempfile::tempdir().unwrap();
        let file = stable_saves(stable.path(), &["Treble"]).remove(0);
        stamp_index(stable.path(), &file, LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();
        copy_saves_into(&mut manager, from_stable(stable.path()));
        fs::remove_file(here.path().join("save_index.json")).unwrap();
        assert_eq!(
            SaveManager::init(here.path())
                .unwrap()
                .load_saves()
                .unwrap()
                .len(),
            1,
            "the index was not rebuilt"
        );
        let mut rebuilt = SaveManager::init(here.path()).unwrap();

        let report = copy_saves_into(&mut rebuilt, from_stable(stable.path()));

        assert!(report.copied_as_new.is_empty(), "{report:?}");
        assert_eq!(listed(here.path()).len(), 1);
    }

    /// Given a stable career planned for copying, which the stable build then saved again: the
    /// save written, its index not yet stamped,
    /// when it is copied under that plan,
    /// then it is refused as in use and nothing lands here: the planned time does not describe
    /// what the file holds now.
    #[test]
    fn a_save_written_there_after_planning_is_refused_before_its_index_moves() {
        let stable = tempfile::tempdir().unwrap();
        let here = tempfile::tempdir().unwrap();
        let file = stable_saves(stable.path(), &["Treble"]).remove(0);
        let planned = plan_save_copy(stable.path()).copyable.remove(0);
        Connection::open(stable.path().join(&file))
            .unwrap()
            .execute("UPDATE game_meta SET last_played_at = ?1", [LATER])
            .unwrap();
        let mut manager = SaveManager::init(here.path()).unwrap();

        let outcome = copy_one(&mut manager, stable.path(), &planned, &file, None);

        assert_eq!(outcome.err().as_deref(), Some(SOURCE_IN_USE_ERROR));
        assert!(db_files_in(here.path()).is_empty());
    }

    /// Given a stable career planned for copying, which the stable build then saved again, its
    /// index stamped too,
    /// when it is copied under that plan,
    /// then it is refused as in use and nothing lands here.
    #[test]
    fn a_save_made_there_after_planning_is_refused() {
        let stable = tempfile::tempdir().unwrap();
        let here = tempfile::tempdir().unwrap();
        let file = stable_saves(stable.path(), &["Treble"]).remove(0);
        let planned = plan_save_copy(stable.path()).copyable.remove(0);
        play_on(stable.path(), &file, LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();

        let outcome = copy_one(&mut manager, stable.path(), &planned, &file, None);

        assert_eq!(outcome.err().as_deref(), Some(SOURCE_IN_USE_ERROR));
        assert!(db_files_in(here.path()).is_empty());
    }

    /// Given a stable career planned for copying, whose index the stable build then stamped
    /// later without changing the file,
    /// when it is copied under that plan,
    /// then it is refused as in use: recorded under the planned time, the copy would look
    /// played on there since on the next copy, and arrive again as a second career.
    #[test]
    fn a_save_whose_index_moved_after_planning_is_refused() {
        let stable = tempfile::tempdir().unwrap();
        let here = tempfile::tempdir().unwrap();
        let file = stable_saves(stable.path(), &["Treble"]).remove(0);
        let planned = plan_save_copy(stable.path()).copyable.remove(0);
        stamp_index(stable.path(), &file, LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();

        let outcome = copy_one(&mut manager, stable.path(), &planned, &file, None);

        assert_eq!(outcome.err().as_deref(), Some(SOURCE_IN_USE_ERROR));
        assert!(db_files_in(here.path()).is_empty());
    }

    /// Given a copy a stopped run left here unindexed, after which the stable build played the
    /// career on,
    /// when the saves are copied again and that file is indexed,
    /// then it keeps its own play time and records no source: nothing ties that file to the
    /// stable build's later play.
    #[test]
    fn an_unindexed_copy_adopted_after_the_source_moved_on_takes_none_of_its_time() {
        let stable = tempfile::tempdir().unwrap();
        let here = tempfile::tempdir().unwrap();
        let file = stable_saves(stable.path(), &["Interrupted"]).remove(0);
        let mut manager = SaveManager::init(here.path()).unwrap();
        assert!(manager.load_saves().unwrap().is_empty());
        fs::copy(stable.path().join(&file), here.path().join(&file)).unwrap();
        play_on(stable.path(), &file, LATER);

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(names(&report.copied), vec!["Interrupted"], "{report:?}");
        let entry = entry_for(here.path(), &file);
        assert_ne!(entry.last_played_at, LATER);
        assert!(entry.copied_from_played_at.is_empty(), "{entry:?}");
    }

    /// Given a career that began here, copied into the stable build and played on there,
    /// when it is copied back,
    /// then it arrives as a second career: the stable index's record of where its copy came
    /// from shows the play since.
    #[test]
    fn a_career_copied_there_and_played_on_there_comes_back_as_a_second_career() {
        let here = tempfile::tempdir().unwrap();
        let stable = tempfile::tempdir().unwrap();
        let file = stable_saves(here.path(), &["Treble"]).remove(0);
        let mut stable_manager = SaveManager::init(stable.path()).unwrap();
        let there = copy_saves_into(
            &mut stable_manager,
            CopySource {
                saves_dir: here.path(),
                channel: "nightly",
                name_second_career: second_career_name,
            },
        );
        assert_eq!(names(&there.copied), vec!["Treble"]);
        play_on(stable.path(), &file, LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(names(&report.copied_as_new), vec!["Treble"], "{report:?}");
    }

    fn copied_then_played_on(at: &str) -> (tempfile::TempDir, tempfile::TempDir, String) {
        let stable = tempfile::tempdir().unwrap();
        let here = tempfile::tempdir().unwrap();
        let file = stable_saves(stable.path(), &["Treble"]).remove(0);
        let mut manager = SaveManager::init(here.path()).unwrap();
        let first = copy_saves_into(&mut manager, from_stable(stable.path()));
        assert_eq!(names(&first.copied), vec!["Treble"]);
        play_on(stable.path(), &file, at);
        (stable, here, file)
    }

    fn names(saves: &[SaveCopyCandidate]) -> Vec<&str> {
        saves.iter().map(|save| save.name.as_str()).collect()
    }

    fn filenames(saves: &[SaveCopyCandidate]) -> Vec<&str> {
        saves.iter().map(|save| save.db_filename.as_str()).collect()
    }

    /// Each save left behind, by file name, with the reason given for it.
    fn refusals(failures: &[SaveCopyFailure]) -> Vec<(&str, &str)> {
        failures
            .iter()
            .map(|failure| (failure.save.db_filename.as_str(), failure.error.as_str()))
            .collect()
    }

    /// Every file in a folder with its bytes and modification time, plus the folder's own mtime.
    fn snapshot(dir: &Path) -> (BTreeMap<String, (Vec<u8>, SystemTime)>, SystemTime) {
        let files = fs::read_dir(dir)
            .unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                let modified = fs::metadata(&path).unwrap().modified().unwrap();
                (name, (fs::read(&path).unwrap(), modified))
            })
            .collect();
        (files, fs::metadata(dir).unwrap().modified().unwrap())
    }

    /// Given saves with 66, 67 and 68 migrations' worth of `user_version` and a build at 67,
    /// when the copy is planned,
    /// then the older save and the one at this build's version can be copied, and the newer one
    /// is listed as left behind.
    #[test]
    fn plan_sorts_saves_by_whether_this_build_can_open_them() {
        let source = tempfile::tempdir().unwrap();
        database_at_version(&source.path().join("older.db"), MIGRATION_COUNT - 1);
        database_at_version(&source.path().join("same.db"), MIGRATION_COUNT);
        database_at_version(&source.path().join("newer.db"), MIGRATION_COUNT);
        set_user_version(&source.path().join("newer.db"), MIGRATION_COUNT as i64 + 1);

        let plan = plan_save_copy(source.path());

        assert_eq!(filenames(&plan.copyable), vec!["older.db", "same.db"]);
        assert_eq!(filenames(&plan.newer), vec!["newer.db"]);
        assert!(plan.unreadable.is_empty());
    }

    /// Given a `.db` file that is not an SQLite database, and one cut short inside the header,
    /// when the copy is planned,
    /// then both are listed as unreadable, each with that reason, and neither as copyable.
    #[test]
    fn plan_lists_files_that_are_not_sqlite_as_unreadable() {
        let source = tempfile::tempdir().unwrap();
        fs::write(source.path().join("notes.db"), b"not a database at all").unwrap();
        fs::write(source.path().join("short.db"), &SQLITE_MAGIC[..]).unwrap();

        let plan = plan_save_copy(source.path());

        assert!(plan.copyable.is_empty());
        assert_eq!(
            refusals(&plan.unreadable),
            vec![
                ("notes.db", UNREADABLE_ERROR),
                ("short.db", UNREADABLE_ERROR)
            ]
        );
    }

    /// Given a stable folder with an index, and a save file the index does not list,
    /// when the copy is planned,
    /// then indexed saves carry the name the player gave them and the other its file name.
    #[test]
    fn plan_names_saves_from_the_source_index_or_the_file_name() {
        let source = tempfile::tempdir().unwrap();
        let indexed = stable_saves(source.path(), &["Treble Season"]);
        database_at_version(&source.path().join("stray.db"), MIGRATION_COUNT);

        let plan = plan_save_copy(source.path());

        let by_file: BTreeMap<&str, &str> = plan
            .copyable
            .iter()
            .map(|save| (save.db_filename.as_str(), save.name.as_str()))
            .collect();
        assert_eq!(by_file.get(indexed[0].as_str()), Some(&"Treble Season"));
        assert_eq!(by_file.get("stray.db"), Some(&"stray"));
        let treble = plan
            .copyable
            .iter()
            .find(|save| save.name == "Treble Season")
            .unwrap();
        assert_eq!(treble.manager_name, "Ada Lovelace");
    }

    /// Given no stable folder at all (the stable build was never installed),
    /// when the copy is planned,
    /// then there is nothing to copy, and no folder is created.
    #[test]
    fn plan_of_a_missing_folder_is_empty() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("saves");

        let plan = plan_save_copy(&missing);

        assert_eq!(plan, SaveCopyPlan::default());
        assert!(!missing.exists());
    }

    /// Given two stable saves this build can open,
    /// when they are copied into the nightly's empty folder,
    /// then both are copied, both are listed by the nightly, and a nightly started afresh over
    /// the same folder lists them too.
    #[test]
    fn copy_brings_readable_saves_into_this_builds_folder_and_index() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        stable_saves(stable.path(), &["First", "Second"]);
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        let mut copied = names(&report.copied);
        copied.sort_unstable();
        assert_eq!(copied, vec!["First", "Second"]);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(manager.load_saves().unwrap().len(), 2);
        let mut fresh = SaveManager::init(nightly.path()).unwrap();
        let mut reloaded: Vec<String> = fresh
            .load_saves()
            .unwrap()
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        reloaded.sort_unstable();
        assert_eq!(reloaded, vec!["First", "Second"]);
        let first_id = fresh.load_saves().unwrap()[0].id.clone();
        let loaded = fresh.load_game(&first_id).unwrap();
        assert_eq!(loaded.manager.first_name, "Ada");
    }

    /// Given a stable folder holding a save written by a newer build,
    /// when the saves are copied,
    /// then that save is reported as left behind and nothing of it reaches the nightly's folder.
    #[test]
    fn copy_leaves_saves_from_a_newer_build_where_they_are() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Readable", "From The Future"]);
        set_user_version(&stable.path().join(&files[1]), MIGRATION_COUNT as i64 + 1);
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(names(&report.copied), vec!["Readable"]);
        assert_eq!(names(&report.newer), vec!["From The Future"]);
        assert!(!nightly.path().join(&files[1]).exists());
        let listed: Vec<String> = manager
            .load_saves()
            .unwrap()
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        assert_eq!(listed, vec!["Readable"]);
    }

    /// Given saves already copied once,
    /// when the copy runs again,
    /// then nothing is copied twice: each save is reported as already present, and the
    /// nightly still lists each save once.
    #[test]
    fn copy_is_idempotent() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        stable_saves(stable.path(), &["Only Career"]);
        let mut manager = SaveManager::init(nightly.path()).unwrap();
        let first = copy_saves_into(&mut manager, from_stable(stable.path()));
        assert_eq!(names(&first.copied), vec!["Only Career"]);
        let nightly_before = snapshot(nightly.path());

        let second = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert!(second.copied.is_empty());
        assert_eq!(names(&second.already_present), vec!["Only Career"]);
        assert_eq!(snapshot(nightly.path()), nightly_before);
        assert_eq!(manager.load_saves().unwrap().len(), 1);
    }

    /// Given a stable folder with saves (one from an older build, which the nightly migrates, one
    /// too new to copy, one not a save) and no index file,
    /// when the copy is planned and run,
    /// then every file in the stable folder has the same bytes and modification time as before,
    /// the folder itself is unchanged, and no index, journal or staging file appears in it.
    #[test]
    fn copy_never_touches_the_source_folder() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Keep", "Too New"]);
        set_user_version(&stable.path().join(&files[1]), MIGRATION_COUNT as i64 + 1);
        fs::write(stable.path().join("junk.db"), b"junk").unwrap();
        older_save(&stable.path().join("older.db"), "older", "Older Build");
        fs::remove_file(stable.path().join("save_index.json")).unwrap();
        let before = snapshot(stable.path());
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        plan_save_copy(stable.path());
        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(report.copied.len(), 2, "{:?}", report.failed);
        assert_eq!(snapshot(stable.path()), before);
        assert!(!stable.path().join("save_index.json").exists());
    }

    /// Given a nightly folder holding a copy of a stable save under another file name, and no
    /// index yet (the nightly has never listed its saves),
    /// when the stable saves are copied,
    /// then the save is still reported as already present and listed once: the index is read
    /// before the incoming file lands, so a rebuild cannot list both files.
    #[test]
    fn copy_skips_a_save_already_there_even_before_the_index_exists() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Renamed"]);
        fs::copy(
            stable.path().join(&files[0]),
            nightly.path().join("renamed.db"),
        )
        .unwrap();
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert!(report.copied.is_empty(), "{:?}", report.copied);
        assert_eq!(names(&report.already_present), vec!["Renamed"]);
        assert!(!nightly.path().join(&files[0]).exists());
        let listed = SaveManager::init(nightly.path())
            .unwrap()
            .load_saves()
            .unwrap();
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].db_filename, "renamed.db");
    }

    /// Given two nightly windows that both read the same empty index, each importing a different
    /// stable save, one after the other,
    /// when a fresh nightly lists its saves,
    /// then both are there: the second import re-read the index the first one wrote instead of
    /// writing back its own stale copy.
    #[test]
    fn two_windows_importing_different_saves_keep_both() {
        let first_stable = tempfile::tempdir().unwrap();
        let second_stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        stable_saves(first_stable.path(), &["First Window"]);
        stable_saves(second_stable.path(), &["Second Window"]);
        let mut first_window = SaveManager::init(nightly.path()).unwrap();
        let mut second_window = SaveManager::init(nightly.path()).unwrap();
        assert!(first_window.load_saves().unwrap().is_empty());
        assert!(second_window.load_saves().unwrap().is_empty());

        let first = copy_saves_into(&mut first_window, from_stable(first_stable.path()));
        let second = copy_saves_into(&mut second_window, from_stable(second_stable.path()));

        assert_eq!(names(&first.copied), vec!["First Window"]);
        assert_eq!(names(&second.copied), vec!["Second Window"]);
        let mut listed: Vec<String> = SaveManager::init(nightly.path())
            .unwrap()
            .load_saves()
            .unwrap()
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        listed.sort_unstable();
        assert_eq!(listed, vec!["First Window", "Second Window"]);
    }

    /// Given a copy published into the nightly's folder by an earlier run that stopped before
    /// indexing it (the index on disk is written and does not list it),
    /// when the saves are copied again,
    /// then that file is indexed now and reported copied: a file only counts as already there
    /// when the index lists it, and it is never replaced.
    #[test]
    fn an_unindexed_copy_left_by_a_stopped_run_is_adopted() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Interrupted"]);
        let mut manager = SaveManager::init(nightly.path()).unwrap();
        assert!(manager.load_saves().unwrap().is_empty());
        assert!(nightly.path().join("save_index.json").exists());
        fs::copy(
            stable.path().join(&files[0]),
            nightly.path().join(&files[0]),
        )
        .unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(names(&report.copied), vec!["Interrupted"], "{report:?}");
        assert!(report.already_present.is_empty());
        let listed = SaveManager::init(nightly.path())
            .unwrap()
            .load_saves()
            .unwrap();
        assert_eq!(listed.len(), 1);
    }

    /// Given the only nightly copy of a save, left unindexed by an interrupted import, whose
    /// career cannot be read back,
    /// when the saves are copied again and adopting that file fails,
    /// then the failure is reported and the file is kept: this attempt did not create it, so it
    /// does not delete it.
    #[test]
    fn a_failed_adoption_keeps_a_file_this_attempt_did_not_create() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Interrupted"]);
        let mut manager = SaveManager::init(nightly.path()).unwrap();
        assert!(manager.load_saves().unwrap().is_empty());
        let orphan = nightly.path().join(&files[0]);
        fs::copy(stable.path().join(&files[0]), &orphan).unwrap();
        let conn = Connection::open(&orphan).unwrap();
        conn.execute("DELETE FROM managers", []).unwrap();
        drop(conn);

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert!(report.copied.is_empty());
        assert_eq!(report.failed.len(), 1);
        assert!(orphan.exists());
    }

    /// A save folder with no index and two files holding the same save: one as it was when it
    /// was created, one after a month more play. `played_file` and `stale_file` name them.
    /// Returns the save id and the date the played copy reached.
    fn one_save_in_two_files(
        dir: &Path,
        played_file: &str,
        stale_file: &str,
    ) -> (String, chrono::DateTime<Utc>) {
        let scratch = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(scratch.path()).unwrap();
        let id = manager.create_save(&career(), "Twice On Disk").unwrap();
        let original = scratch.path().join(format!("{id}.db"));
        fs::copy(&original, dir.join(stale_file)).unwrap();
        let mut game = manager.load_game(&id).unwrap();
        game.clock.current_date += chrono::Duration::days(30);
        manager.save_game(&game, &id).unwrap();
        fs::copy(&original, dir.join(played_file)).unwrap();
        (id, game.clock.current_date)
    }

    /// Given a save folder with no index and two files holding the same save, where the file
    /// whose name sorts first is an interrupted import's stale leftover,
    /// when the index is rebuilt and the save loaded,
    /// then the copy with more play is the one listed and loaded, once.
    #[test]
    fn a_rebuilt_index_lists_the_most_recently_saved_copy_of_a_save() {
        let saves = tempfile::tempdir().unwrap();
        let played = "zz-played.db";
        let (id, reached) = one_save_in_two_files(saves.path(), played, "00-leftover.db");

        let mut manager = SaveManager::init(saves.path()).unwrap();
        let listed = manager.load_saves().unwrap();

        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].db_filename, played);
        assert_eq!(manager.load_game(&id).unwrap().clock.current_date, reached);
        assert!(saves.path().join("00-leftover.db").exists());
    }

    /// Given the same two copies with the names the other way round (the played copy sorts first),
    /// when the index is rebuilt and the save loaded,
    /// then the played copy is still the one listed and loaded: the rule is the save's own
    /// progress, never the file name.
    #[test]
    fn a_rebuilt_index_picks_the_played_copy_whichever_name_sorts_first() {
        let saves = tempfile::tempdir().unwrap();
        let played = "00-played.db";
        let (id, reached) = one_save_in_two_files(saves.path(), played, "zz-leftover.db");

        let mut manager = SaveManager::init(saves.path()).unwrap();
        let listed = manager.load_saves().unwrap();

        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].db_filename, played);
        assert_eq!(manager.load_game(&id).unwrap().clock.current_date, reached);
        assert!(saves.path().join("zz-leftover.db").exists());
    }

    /// Stamp a save file with a save format one newer than this build reads, its schema unchanged.
    fn mark_future_format(path: &Path) {
        let conn = Connection::open(path).unwrap();
        conn.execute(
            "UPDATE game_meta SET save_format_version = ?1 WHERE id = 'singleton'",
            [i64::from(crate::repositories::meta_repo::CURRENT_SAVE_FORMAT_VERSION) + 1],
        )
        .unwrap();
    }

    /// Given two files holding one save, where the later-saved copy was written in a newer save
    /// format (after moving back to an older build) and the older copy is playable here,
    /// when the index is rebuilt and the save loaded,
    /// then the playable copy is listed and opens: a copy this build cannot load never hides one
    /// it can (#1492).
    #[test]
    fn a_rebuilt_index_lists_the_copy_this_build_can_load_over_a_newer_format() {
        let saves = tempfile::tempdir().unwrap();
        let (id, _) = one_save_in_two_files(saves.path(), "zz-newer-format.db", "00-playable.db");
        mark_future_format(&saves.path().join("zz-newer-format.db"));

        let mut manager = SaveManager::init(saves.path()).unwrap();
        let listed = manager.load_saves().unwrap();

        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].db_filename, "00-playable.db");
        assert!(manager.load_game(&id).is_ok());
        assert!(saves.path().join("zz-newer-format.db").exists());
    }

    /// Given the same two copies with the names the other way round (the newer-format copy sorts
    /// first),
    /// when the index is rebuilt and the save loaded,
    /// then the playable copy is still the one listed and opened.
    #[test]
    fn a_rebuilt_index_lists_the_loadable_copy_whichever_name_sorts_first() {
        let saves = tempfile::tempdir().unwrap();
        let (id, _) = one_save_in_two_files(saves.path(), "00-newer-format.db", "zz-playable.db");
        mark_future_format(&saves.path().join("00-newer-format.db"));

        let mut manager = SaveManager::init(saves.path()).unwrap();
        let listed = manager.load_saves().unwrap();

        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].db_filename, "zz-playable.db");
        assert!(manager.load_game(&id).is_ok());
        assert!(saves.path().join("00-newer-format.db").exists());
    }

    /// Given two files holding one save, where the later-saved copy's tables do not match its
    /// version (an extra column), which `load_game` refuses before touching it,
    /// when the index is rebuilt and the save loaded,
    /// then the intact copy is listed and opens: loadability is judged the way `load_game` opens a
    /// save, layout check included.
    #[test]
    fn a_rebuilt_index_lists_the_intact_copy_over_one_whose_layout_lies() {
        let saves = tempfile::tempdir().unwrap();
        let (id, _) = one_save_in_two_files(saves.path(), "zz-extra-column.db", "00-intact.db");
        let conn = Connection::open(saves.path().join("zz-extra-column.db")).unwrap();
        conn.execute("ALTER TABLE game_meta ADD COLUMN surprise TEXT", [])
            .unwrap();
        drop(conn);

        let mut manager = SaveManager::init(saves.path()).unwrap();
        let listed = manager.load_saves().unwrap();

        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].db_filename, "00-intact.db");
        assert!(manager.load_game(&id).is_ok());
    }

    /// Given two copies of one save that this build can load neither of (both a newer format),
    /// when the index is rebuilt,
    /// then the most recently saved is listed, as before: refusing both would hide the save from
    /// a build that can read it.
    #[test]
    fn with_no_loadable_copy_the_most_recently_saved_is_listed() {
        let saves = tempfile::tempdir().unwrap();
        one_save_in_two_files(saves.path(), "zz-played.db", "00-leftover.db");
        mark_future_format(&saves.path().join("zz-played.db"));
        mark_future_format(&saves.path().join("00-leftover.db"));

        let listed = SaveManager::init(saves.path())
            .unwrap()
            .load_saves()
            .unwrap();

        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(listed[0].db_filename, "zz-played.db");
    }

    /// Given a stable save with a cell the reader cannot parse, which reading it moves into
    /// unreadable_records (a write to the file),
    /// when it is copied and indexed,
    /// then the index's checksum is the copy's bytes as they are after that read.
    #[test]
    fn an_adopted_copy_is_checksummed_after_it_is_read() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Odd Cell"]);
        let conn = Connection::open(stable.path().join(&files[0])).unwrap();
        conn.execute(
            "UPDATE game_meta SET emitted_events_json = '{not json' WHERE id = 'singleton'",
            [],
        )
        .unwrap();
        drop(conn);
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(names(&report.copied), vec!["Odd Cell"], "{report:?}");
        let listed = SaveManager::init(nightly.path())
            .unwrap()
            .load_saves()
            .unwrap();
        assert_eq!(
            listed[0].checksum,
            crate::save_index::compute_checksum(&nightly.path().join(&files[0])).unwrap()
        );
    }

    /// Given a stable save whose career cannot be read back (its manager row is gone), though
    /// its schema, format and metadata are fine,
    /// when it is copied,
    /// then it is refused with the reason load_game would give, and not kept or listed.
    #[test]
    fn copy_refuses_a_save_whose_career_cannot_be_read() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["No Manager"]);
        let conn = Connection::open(stable.path().join(&files[0])).unwrap();
        conn.execute("DELETE FROM managers", []).unwrap();
        drop(conn);
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert!(report.copied.is_empty());
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].error, "be.error.saveLoad.missingData");
        assert!(!nightly.path().join(&files[0]).exists());
        assert!(manager.load_saves().unwrap().is_empty());
    }

    /// Given a symlink in the stable folder pointing at a save in it,
    /// when the copy is planned,
    /// then only the real file is listed: an alias would be offered twice and its journal
    /// would be looked for beside the link, not beside the save.
    #[cfg(unix)]
    #[test]
    fn plan_ignores_symlinks_to_saves() {
        let stable = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Real"]);
        std::os::unix::fs::symlink(
            stable.path().join(&files[0]),
            stable.path().join("alias.db"),
        )
        .unwrap();

        let plan = plan_save_copy(stable.path());

        assert_eq!(filenames(&plan.copyable), vec![files[0].as_str()]);
        assert!(plan.unreadable.is_empty());
    }

    /// Given a save file whose name is not valid UTF-8,
    /// when the copy is planned,
    /// then it is left out: the index records file names as text, and a lossy name could
    /// collide with another file's.
    #[cfg(unix)]
    #[test]
    fn plan_leaves_out_a_file_whose_name_is_not_text() {
        use std::os::unix::ffi::OsStrExt;
        let stable = tempfile::tempdir().unwrap();
        let odd = stable
            .path()
            .join(std::ffi::OsStr::from_bytes(b"caf\xe9.db"));
        database_at_version(&odd, MIGRATION_COUNT);

        let plan = plan_save_copy(stable.path());

        assert_eq!(plan, SaveCopyPlan::default());
    }

    /// Given a career written by an older build,
    /// when it is copied,
    /// then the copy is migrated to this build's schema and listed by a nightly started afresh,
    /// while the stable file still says the older version.
    #[test]
    fn an_older_save_is_copied_migrated_and_listed() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        older_save(&stable.path().join("older.db"), "older", "Older Build");
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(
            filenames(&report.copied),
            vec!["older.db"],
            "{:?}",
            report.failed
        );
        assert_eq!(
            header_of(&stable.path().join("older.db"))
                .unwrap()
                .map(|header| header.user_version),
            Some(MIGRATION_COUNT as i64 - 1)
        );
        assert_eq!(
            header_of(&nightly.path().join("older.db"))
                .unwrap()
                .map(|header| header.user_version),
            Some(MIGRATION_COUNT as i64)
        );
        let listed: Vec<String> = SaveManager::init(nightly.path())
            .unwrap()
            .load_saves()
            .unwrap()
            .into_iter()
            .map(|entry| entry.name)
            .collect();
        assert_eq!(listed, vec!["Older Build"]);
    }

    /// Given a career in the other version's folder that this version cannot upgrade
    /// When it is copied here
    /// Then the reason does not speak of a copy that was kept: nothing of it stays here, and the
    ///      career is where it was.
    #[test]
    fn a_career_that_cannot_be_upgraded_here_is_said_to_be_only_there() {
        let (stable, career) = crate::v020_saves::v020_saves();
        // In the way of a table the upgrade makes.
        Connection::open(&career)
            .unwrap()
            .execute_batch("CREATE INDEX match_stat_ids ON players (id)")
            .unwrap();
        let before = fs::read(&career).unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].error, COPY_FAILED_ERROR);
        assert_eq!(
            with_no_copy_kept(SaveLoadError::DiskFullCopyKept.i18n_key()),
            SaveLoadError::DiskFull.i18n_key()
        );
        assert!(!nightly.path().join(career.file_name().unwrap()).exists());
        for folder in fs::read_dir(nightly.path().join("before-upgrade")).unwrap() {
            let folder = folder.unwrap().path();
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 0, "{folder:?}");
        }
        assert!(fs::read(&career).unwrap() == before);
    }

    /// Given a stable save removed after the copy was planned (the stable build deleted it),
    /// when its copy is attempted,
    /// then it is reported as not copied, for that reason, and nothing of it is left in the
    /// nightly's folder.
    #[test]
    fn a_save_gone_before_its_copy_is_reported_not_copied() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Deleted"]);
        let planned = plan_save_copy(stable.path()).copyable.remove(0);
        fs::remove_file(stable.path().join(&files[0])).unwrap();
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let outcome = copy_one(
            &mut manager,
            stable.path(),
            &planned,
            &planned.db_filename,
            None,
        );

        assert_eq!(outcome.err().as_deref(), Some(COPY_FAILED_ERROR));
        let left: Vec<String> = fs::read_dir(nightly.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(files[0].trim_end_matches(".db")))
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }

    /// Given something left at the name an older copy staged under (a crash mid-copy),
    /// when the save is copied again,
    /// then the copy still goes through: each copy stages under a name of its own.
    #[test]
    fn a_leftover_from_an_earlier_copy_does_not_block_a_new_one() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Retried"]);
        fs::create_dir(nightly.path().join(format!("{}.copying", files[0]))).unwrap();
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(
            names(&report.copied),
            vec!["Retried"],
            "{:?}",
            report.failed
        );
    }

    /// Given a folder where a journal would go, when the copy cannot make
    /// the destination safe, then it publishes nothing and leaves the folder alone.
    #[test]
    fn a_blocked_journal_prevents_publication() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Cup"]);
        let destination = nightly.path().join(&files[0]);
        let journal = sidecar(&destination, "-journal");
        fs::create_dir(&journal).unwrap();
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(report.failed[0].error, COPY_FAILED_ERROR);
        assert!(journal.is_dir());
        assert!(!destination.exists());
        assert!(manager.list_saves().is_empty());
    }

    /// Given a second window writing the destination, when a staged copy
    /// is ready to publish, then the writer keeps its journal.
    #[test]
    fn publishing_preserves_the_journal_of_a_save_that_came_back() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("cup.db.copying");
        let destination = dir.path().join("cup.db");
        let journal = sidecar(&destination, "-journal");
        fs::write(&staging, b"copy").unwrap();
        fs::write(&destination, b"new progress").unwrap();
        fs::write(&journal, b"rollback").unwrap();

        assert!(!publish_without_replacing(&staging, &destination).unwrap());

        assert_eq!(fs::read(journal).unwrap(), b"rollback");
        assert!(!staging.exists());
    }

    /// Given a log and shared memory from an earlier save, when copying into
    /// the empty slot, then both files survive under names SQLite ignores.
    #[test]
    fn copying_moves_the_write_ahead_log_and_shared_memory_aside() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("cup.db.copying");
        let destination = dir.path().join("cup.db");
        fs::write(&staging, b"copy").unwrap();
        fs::write(dir.path().join("cup.db-wal"), b"log").unwrap();
        fs::write(dir.path().join("cup.db-shm"), b"memory").unwrap();

        assert!(publish_without_replacing(&staging, &destination).unwrap());

        assert_eq!(fs::read(destination).unwrap(), b"copy");
        for (suffix, bytes) in [("wal", "log"), ("shm", "memory")] {
            assert!(!dir.path().join(format!("cup.db-{suffix}")).exists());
            let kept = dir.path().join(format!("cup.db-{suffix}.leftover"));
            assert_eq!(fs::read_to_string(kept).unwrap(), bytes);
        }
    }

    /// Given a journal already kept from a previous copy, when another is
    /// found, then copying keeps both journals without replacing either.
    #[test]
    fn a_second_leftover_never_overwrites_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("cup.db.copying");
        let destination = dir.path().join("cup.db");
        let first = dir.path().join("cup.db-journal.leftover");
        fs::write(&first, b"first").unwrap();
        fs::write(dir.path().join("cup.db-journal"), b"second").unwrap();
        fs::write(&staging, b"copy").unwrap();

        assert!(publish_without_replacing(&staging, &destination).unwrap());

        assert_eq!(fs::read(&first).unwrap(), b"first");
        let other = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path != &first && path.extension().is_some_and(|ext| ext == "leftover"))
            .unwrap();
        assert_eq!(fs::read(other).unwrap(), b"second");
        assert!(!dir.path().join("cup.db-journal").exists());
    }

    /// Given a folder blocking the move, when the journal cannot be put
    /// aside, then the copy leaves the journal in place and publishes nothing.
    #[test]
    fn a_blocked_move_keeps_the_journal_and_stops_publication() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("cup.db.copying");
        let destination = dir.path().join("cup.db");
        let journal = dir.path().join("cup.db-journal");
        fs::write(&staging, b"copy").unwrap();
        fs::write(&journal, b"rollback").unwrap();
        fs::create_dir(dir.path().join("cup.db-journal.leftover")).unwrap();

        assert!(publish_without_replacing(&staging, &destination).is_err());

        assert_eq!(fs::read(journal).unwrap(), b"rollback");
        assert!(!destination.exists());
        assert!(!staging.exists());
    }

    /// Given a linked journal, when copying to an empty destination,
    /// then neither the link nor its target is moved.
    #[cfg(unix)]
    #[test]
    fn a_linked_journal_at_the_destination_stops_publication() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("cup.db.copying");
        let destination = dir.path().join("cup.db");
        let journal = dir.path().join("cup.db-journal");
        fs::write(&staging, b"copy").unwrap();
        let target = dir.path().join("another.db-journal");
        fs::write(&target, b"rollback").unwrap();
        std::os::unix::fs::symlink(&target, &journal).unwrap();

        assert!(publish_without_replacing(&staging, &destination).is_err());

        assert!(journal.is_symlink());
        assert_eq!(fs::read(target).unwrap(), b"rollback");
        assert!(!destination.exists());
    }

    // Use a playable database as the leftover so reading it by mistake would
    // yield a real career. Remove the new copy to isolate the leftover.
    fn folder_with_only_a_leftover() -> tempfile::TempDir {
        let source = tempfile::tempdir().unwrap();
        let file = stable_saves(source.path(), &["Old"]).remove(0);
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("cup.db.copying");
        let destination = dir.path().join("cup.db");
        fs::copy(source.path().join(file), dir.path().join("cup.db-wal")).unwrap();
        fs::write(&staging, b"copy").unwrap();
        assert!(publish_without_replacing(&staging, &destination).unwrap());
        fs::remove_file(destination).unwrap();
        assert!(dir.path().join("cup.db-wal.leftover").is_file());
        dir
    }

    /// Given a renamed log, when Load Game reads the folder, then it lists no career.
    #[test]
    fn load_game_ignores_a_renamed_log() {
        let dir = folder_with_only_a_leftover();
        let mut saves = SaveManager::init(dir.path()).unwrap();

        assert!(saves.load_saves().unwrap().is_empty());
        assert!(saves.unread_save_files().is_empty());
    }

    /// Given a renamed log, when rebuilding the index, then it is never examined as a save.
    #[test]
    fn an_index_rebuild_skips_a_renamed_log() {
        let dir = folder_with_only_a_leftover();

        let (index, checks) = crate::save_index::rebuild_index(dir.path()).unwrap();

        assert!(checks.is_empty());
        assert!(index.saves.is_empty());
        assert!(index.unread_files.is_empty());
    }

    /// Given a renamed log, when counting unread saves, then the log does not count.
    #[test]
    fn a_renamed_log_does_not_count_as_an_unread_save() {
        let dir = folder_with_only_a_leftover();

        let unread =
            crate::save_index::unread_files_remaining(dir.path(), &["cup.db-wal.leftover".into()]);

        assert_eq!(unread, 0);
    }

    /// Given a renamed log, when the other build plans a copy, then it offers nothing.
    #[test]
    fn a_copy_plan_ignores_a_renamed_log() {
        let dir = folder_with_only_a_leftover();

        assert_eq!(plan_save_copy(dir.path()), SaveCopyPlan::default());
    }

    /// Given two copies of the same save running at once (two nightly windows),
    /// when both stage it,
    /// then each writes a staging file of its own, so neither can corrupt the other's.
    #[test]
    fn two_copies_of_one_save_stage_to_different_files() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Twice"]);
        let source = stable.path().join(&files[0]);

        let first = stage_copy(&source, nightly.path(), &files[0]).unwrap();
        let second = stage_copy(&source, nightly.path(), &files[0]).unwrap();

        assert_ne!(first, second);
        assert_eq!(fs::read(&first).unwrap(), fs::read(&source).unwrap());
        assert_eq!(fs::read(&second).unwrap(), fs::read(&source).unwrap());
    }

    /// Given a save that another copy (a second nightly window) put in place after this copy
    /// checked the destination, and that the player has since played and saved,
    /// when this copy publishes its staged file,
    /// then the save already there is left exactly as it is, and the staged file is gone.
    #[test]
    fn publishing_never_replaces_a_save_already_there() {
        let nightly = tempfile::tempdir().unwrap();
        let staging = nightly.path().join("career.db.ours.copying");
        let destination = nightly.path().join("career.db");
        fs::write(&staging, b"the stable save as it was").unwrap();
        fs::write(&destination, b"the other window's copy, played since").unwrap();

        let published = publish_without_replacing(&staging, &destination).unwrap();

        assert!(!published);
        assert_eq!(
            fs::read(&destination).unwrap(),
            b"the other window's copy, played since"
        );
        assert!(!staging.exists());
    }

    /// Given a finished copy, and another window that saves a career under its name at the last moment
    /// When the copy is moved there
    /// Then that career is left as it is, and so is the copy.
    #[test]
    fn a_career_saved_at_the_last_moment_is_not_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("career.db.ours.copying");
        let destination = dir.path().join("career.db");
        fs::write(&staging, b"ours").unwrap();

        let put = put_in_place_by(
            |staging, destination| {
                fs::write(destination, b"theirs").unwrap();
                move_without_replacing(staging, destination)
            },
            &staging,
            &destination,
        );

        assert!(!put.unwrap());
        assert_eq!(fs::read(&destination).unwrap(), b"theirs");
        assert_eq!(fs::read(&staging).unwrap(), b"ours");
    }

    /// Given a finished copy, on a disk that refuses to move it
    /// When the disk only lacks the means, and when it fails in any other way
    /// Then the copy is renamed in the first case, and the failure passed on in the second.
    #[test]
    #[cfg(unix)]
    fn a_copy_is_only_renamed_where_nothing_better_exists() {
        use std::io::{Error, ErrorKind};
        const EPERM: i32 = 1;
        const EACCES: i32 = 13;

        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("career.db.ours.copying");
        let destination = dir.path().join("career.db");
        fs::write(&staging, b"ours").unwrap();
        let put =
            |failure: fn() -> Error| put_in_place_by(|_, _| Err(failure()), &staging, &destination);

        for failure in [
            || Error::from(ErrorKind::StorageFull),
            || Error::from(ErrorKind::PermissionDenied),
            || Error::from_raw_os_error(EACCES),
        ] {
            assert_eq!(put(failure).unwrap_err().kind(), failure().kind());
            assert!(staging.exists() && !destination.exists());
        }
        assert!(put(|| Error::from_raw_os_error(EPERM)).unwrap());
        assert_eq!(fs::read(&destination).unwrap(), b"ours");

        fs::write(&staging, b"ours again").unwrap();
        assert!(!put(|| Error::from(ErrorKind::Unsupported)).unwrap());
        assert_eq!(fs::read(&destination).unwrap(), b"ours");
    }

    /// Given a save of the same schema but a newer save format (a build that changed what the
    /// tables hold without adding a migration),
    /// when it is copied,
    /// then it is refused with the loader's own reason, and nothing of it is kept or listed.
    #[test]
    fn copy_refuses_a_save_whose_format_is_newer() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Future Format"]);
        let conn = Connection::open(stable.path().join(&files[0])).unwrap();
        conn.execute(
            "UPDATE game_meta SET save_format_version = ?1 WHERE id = 'singleton'",
            [i64::from(crate::repositories::meta_repo::CURRENT_SAVE_FORMAT_VERSION) + 1],
        )
        .unwrap();
        drop(conn);
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert!(report.copied.is_empty());
        assert_eq!(report.failed.len(), 1);
        assert!(
            report.failed[0]
                .error
                .starts_with("be.error.saveLoad.incompatibleVersion"),
            "{}",
            report.failed[0].error
        );
        assert!(!nightly.path().join(&files[0]).exists());
        assert!(manager.load_saves().unwrap().is_empty());
    }

    /// Given a stable save with a write-ahead log beside it (a write not yet checkpointed),
    /// when the saves are copied,
    /// then it is reported as mid-write and not copied, as with a rollback journal.
    #[test]
    fn copy_leaves_a_save_with_a_write_ahead_log() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Logged"]);
        fs::write(stable.path().join(format!("{}-wal", files[0])), b"").unwrap();
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert!(report.copied.is_empty());
        assert_eq!(report.failed[0].error, SOURCE_IN_USE_ERROR);
        assert!(!nightly.path().join(&files[0]).exists());
    }

    /// Given a save the nightly already lists under another file name,
    /// when the stable saves are copied,
    /// then it is reported as already present, not copied, and no second file of it is left in
    /// the nightly's folder for a later index rebuild to list twice.
    #[test]
    fn copy_skips_a_save_already_listed_under_another_file_name() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Renamed"]);
        fs::copy(
            stable.path().join(&files[0]),
            nightly.path().join("renamed.db"),
        )
        .unwrap();
        let mut manager = SaveManager::init(nightly.path()).unwrap();
        assert_eq!(manager.load_saves().unwrap().len(), 1);

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert!(report.copied.is_empty(), "{:?}", report.copied);
        assert_eq!(names(&report.already_present), vec!["Renamed"]);
        assert!(!nightly.path().join(&files[0]).exists());
        assert_eq!(manager.load_saves().unwrap().len(), 1);
    }

    /// Given a source save copied while nothing touched it,
    /// when the copy is checked against the source,
    /// then it counts as a clean copy.
    #[test]
    fn a_source_left_alone_is_a_clean_copy() {
        let source = tempfile::tempdir().unwrap();
        let path = source.path().join("career.db");
        database_at_version(&path, MIGRATION_COUNT);
        let before = fingerprint(&path);

        assert!(copied_cleanly(before, &path));
    }

    /// Given the stable build writing to a save while it is copied (its length changes),
    /// when the copy is checked against the source,
    /// then it is not a clean copy, so it is not kept.
    #[test]
    fn a_source_written_during_the_copy_is_not_a_clean_copy() {
        let source = tempfile::tempdir().unwrap();
        let path = source.path().join("career.db");
        database_at_version(&path, MIGRATION_COUNT);
        let before = fingerprint(&path);

        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE written_meanwhile (x); INSERT INTO written_meanwhile VALUES (1);",
        )
        .unwrap();
        drop(conn);

        assert!(!copied_cleanly(before, &path));
    }

    /// Given the stable build starting a write while a save is copied (its journal appears),
    /// when the copy is checked against the source,
    /// then it is not a clean copy.
    #[test]
    fn a_source_whose_write_began_during_the_copy_is_not_a_clean_copy() {
        let source = tempfile::tempdir().unwrap();
        let path = source.path().join("career.db");
        database_at_version(&path, MIGRATION_COUNT);
        let before = fingerprint(&path);

        fs::write(source.path().join("career.db-journal"), b"").unwrap();

        assert!(!copied_cleanly(before, &path));
    }

    /// Given a stable folder with a good save, a database that holds no career, a save with a
    /// write-ahead log beside it (a write in progress), and a file that is not a database,
    /// when the saves are copied,
    /// then the good save is copied and each of the others is reported with its own reason,
    /// and none of them is left half-copied in the nightly's folder.
    #[test]
    fn copy_reports_each_failure_and_carries_on() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        // The failing files are named to sort before the good save's `<uuid>.db` ('-' sorts
        // before every hex digit), so a copy that stopped at the first failure would never
        // reach the good one.
        let good = stable_saves(stable.path(), &["Good", "Mid Write"]);
        fs::rename(
            stable.path().join(&good[1]),
            stable.path().join("00-mid-write.db"),
        )
        .unwrap();
        fs::write(stable.path().join("00-mid-write.db-wal"), b"").unwrap();
        database_at_version(&stable.path().join("00-empty.db"), MIGRATION_COUNT);
        fs::write(stable.path().join("00-junk.db"), b"junk").unwrap();
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(filenames(&report.copied), vec![good[0].as_str()]);
        let reasons: BTreeMap<&str, &str> = report
            .failed
            .iter()
            .map(|failure| (failure.save.db_filename.as_str(), failure.error.as_str()))
            .collect();
        assert_eq!(
            reasons,
            BTreeMap::from([
                ("00-empty.db", "be.error.gamePersistence.gameMetaMissing"),
                ("00-junk.db", UNREADABLE_ERROR),
                ("00-mid-write.db", SOURCE_IN_USE_ERROR),
            ])
        );
        let left_in_nightly: Vec<String> = fs::read_dir(nightly.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("00-"))
            .collect();
        assert!(left_in_nightly.is_empty(), "{left_in_nightly:?}");
    }

    /// Given a save in the format development builds wrote in early March 2026 (#1528),
    /// when the copy is planned,
    /// then it is left behind with that reason, not offered as a save this build can migrate.
    #[test]
    fn plan_refuses_a_legacy_development_save_with_its_reason() {
        let stable = tempfile::tempdir().unwrap();
        legacy_development_save(&stable.path().join("save_85fed1d4.db"));

        let plan = plan_save_copy(stable.path());

        assert!(plan.copyable.is_empty());
        assert_eq!(
            refusals(&plan.unreadable),
            vec![("save_85fed1d4.db", "be.error.saveCopy.legacyFormat")]
        );
    }

    /// Given that legacy save beside a good career,
    /// when the saves are copied,
    /// then the career comes over, the legacy save is reported with its reason, and the stable
    /// folder is unchanged.
    #[test]
    fn copy_leaves_a_legacy_development_save_with_its_reason() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let good = stable_saves(stable.path(), &["Good"]);
        legacy_development_save(&stable.path().join("save_85fed1d4.db"));
        let before = snapshot(stable.path());
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(filenames(&report.copied), vec![good[0].as_str()]);
        assert_eq!(
            refusals(&report.failed),
            vec![("save_85fed1d4.db", "be.error.saveCopy.legacyFormat")]
        );
        assert!(!nightly.path().join("save_85fed1d4.db").exists());
        assert_eq!(snapshot(stable.path()), before);
    }

    /// Given a career from a development build whose migrations were numbered differently from
    /// this build's (develop's layout at 42 plus a branch's own column, stamped 43; #1528),
    /// when the saves are copied,
    /// then it is refused as made by a development build, before anything migrates it, and
    /// nothing of it is kept or listed in the nightly.
    #[test]
    fn copy_refuses_a_save_from_a_development_build_as_such() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        development_build_save(&stable.path().join("dev-build.db"), "Branch Career");
        let before = snapshot(stable.path());
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert!(report.copied.is_empty());
        assert_eq!(
            refusals(&report.failed),
            vec![("dev-build.db", "be.error.saveCopy.developmentBuild")]
        );
        assert!(!nightly.path().join("dev-build.db").exists());
        assert!(manager.load_saves().unwrap().is_empty());
        assert_eq!(snapshot(stable.path()), before);
    }

    /// Given a stable save with the journal a finished write leaves in PERSIST mode beside it
    /// (its header zeroed, as on the maintainer's machine since 10 Mar 2026; #1528),
    /// when the saves are copied,
    /// then it is copied: no write is in progress, and SQLite would never roll that journal back.
    #[test]
    fn a_journal_left_by_a_finished_write_does_not_stop_the_copy() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Finished Write"]);
        let journal = journal_of_a_finished_write(&stable.path().join(&files[0]), "PERSIST");
        let leftover = fs::read(&journal).unwrap();
        assert!(
            !leftover.is_empty() && leftover[0] == 0,
            "not a zeroed journal"
        );
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(
            names(&report.copied),
            vec!["Finished Write"],
            "{:?}",
            report.failed
        );
        assert_eq!(manager.load_saves().unwrap().len(), 1);
    }

    /// Given a stable save with the empty journal a finished write leaves in TRUNCATE mode,
    /// when the saves are copied,
    /// then it is copied.
    #[test]
    fn an_emptied_journal_does_not_stop_the_copy() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Emptied Journal"]);
        let journal = journal_of_a_finished_write(&stable.path().join(&files[0]), "TRUNCATE");
        assert_eq!(
            fs::metadata(&journal).unwrap().len(),
            0,
            "not an emptied journal"
        );
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(
            names(&report.copied),
            vec!["Emptied Journal"],
            "{:?}",
            report.failed
        );
    }

    /// Given a stable save whose write was cut short (part of it in the file, a hot journal
    /// beside it),
    /// when the saves are copied,
    /// then the copy holds the career as it was before that write, as SQLite itself would roll
    /// it back, and no journal is left in the nightly's folder.
    #[test]
    fn a_save_cut_short_mid_write_is_copied_as_it_was_before_the_write() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Cut Short"]);
        write_cut_short(&stable.path().join(&files[0]));
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(
            names(&report.copied),
            vec!["Cut Short"],
            "{:?}",
            report.failed
        );
        let copy = Connection::open(nightly.path().join(&files[0])).unwrap();
        let zeroed: i64 = copy
            .query_row(
                "SELECT count(*) FROM ballast WHERE x = zeroblob(3000)",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(zeroed, 0, "the unfinished write survived in the copy");
        drop(copy);
        let id = manager.load_saves().unwrap()[0].id.clone();
        assert_eq!(manager.load_game(&id).unwrap().manager.first_name, "Ada");
        let journals: Vec<String> = fs::read_dir(nightly.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with("-journal"))
            .collect();
        assert!(journals.is_empty(), "{journals:?}");
    }

    /// Given a save cut short mid-write whose hot journal was moved outside its folder, a link to
    ///       it left in the journal's place
    /// When it is copied to be checked
    /// Then the copy is refused: the link is not followed, so the journal it points at is neither
    ///      rolled back into a copy nor changed, and the save is left as it was. A journal that
    ///      the game never makes cannot vouch for the save either way (#1640)
    #[cfg(unix)]
    #[test]
    fn a_linked_hot_journal_is_refused_not_followed() {
        let saves = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let files = stable_saves(saves.path(), &["Linked"]);
        let source = saves.path().join(&files[0]);
        write_cut_short(&source);
        let journal = sidecar(&source, "-journal");
        let outside = elsewhere.path().join("journal");
        fs::rename(&journal, &outside).unwrap();
        std::os::unix::fs::symlink(&outside, &journal).unwrap();
        let journal_before = fs::read(&outside).unwrap();
        let save_before = fs::read(&source).unwrap();

        let copied = consistent_copy(&source, scratch.path(), &files[0]);

        assert!(
            matches!(copied, Err(SnapshotFailure::CopyFailed)),
            "a linked hot journal was followed: {copied:?}"
        );
        assert_eq!(fs::read(&outside).unwrap(), journal_before);
        assert_eq!(fs::read(&source).unwrap(), save_before);
        assert_eq!(fs::read_dir(scratch.path()).unwrap().count(), 0);
    }

    /// Given that save cut short mid-write,
    /// when the saves are copied,
    /// then the stable folder is exactly as it was: its journal is rolled back on the copy only,
    /// and is still there for the stable build to recover from.
    #[test]
    fn a_save_cut_short_mid_write_is_rolled_back_on_the_copy_only() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Cut Short"]);
        write_cut_short(&stable.path().join(&files[0]));
        let before = snapshot(stable.path());
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(snapshot(stable.path()), before);
    }

    /// Given a stable save cut short mid-write whose journal cannot be read (a directory stands
    /// where the journal should be, which no user, root included, can read as a file),
    /// when the saves are copied,
    /// then nothing is published: without the journal the copy could hold half a write. It is
    /// refused with an error a later attempt may not meet, and the offer is not closed for it.
    #[test]
    fn a_save_whose_journal_cannot_be_read_is_not_copied() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Unreadable Journal"]);
        let save = stable.path().join(&files[0]);
        write_cut_short(&save);
        let journal = sidecar(&save, "-journal");
        fs::remove_file(&journal).unwrap();
        fs::create_dir(&journal).unwrap();
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert!(report.copied.is_empty(), "{:?}", report.copied);
        assert_eq!(
            refusals(&report.failed),
            vec![(files[0].as_str(), COPY_FAILED_ERROR)]
        );
        assert!(!report.failed[0].is_permanent());
        let left_in_nightly: Vec<String> = fs::read_dir(nightly.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(files[0].as_str()))
            .collect();
        assert!(left_in_nightly.is_empty(), "{left_in_nightly:?}");
    }

    /// Given a stable save whose header could not be read just then (permission denied while
    /// the player answered, say),
    /// when the copy is planned,
    /// then it is left behind for now with an error a later attempt may not meet, not as
    /// unreadable for good: that would close the first-launch offer for a career that never came.
    #[test]
    fn a_save_that_cannot_be_read_just_now_stays_retryable() {
        let mut plan = SaveCopyPlan::default();
        let save = describe(Path::new("career.db"), None);

        sort_into(
            &mut plan,
            save,
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied)),
        );

        assert_eq!(
            refusals(&plan.unreadable),
            vec![("career.db", COPY_FAILED_ERROR)]
        );
        assert!(!plan.unreadable[0].is_permanent());
    }

    /// Given the stable build writing to a save while it is copied, in place, so that the file
    /// keeps its length, and its modification time ends where it was (a coarse clock, or two
    /// writes within one tick),
    /// when the copy is checked against the source,
    /// then it is not a clean copy: SQLite's change counter moved.
    #[test]
    fn a_write_that_keeps_the_length_and_time_is_not_a_clean_copy() {
        let source = tempfile::tempdir().unwrap();
        let path = source.path().join("career.db");
        database_at_version(&path, MIGRATION_COUNT);
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE written (x INTEGER); INSERT INTO written VALUES (1);")
            .unwrap();
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        let before = fingerprint(&path);

        conn.execute("UPDATE written SET x = 2", []).unwrap();
        drop(conn);
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        assert_eq!(
            stamp(&path),
            before.save,
            "the write changed the length or time"
        );

        assert!(!copied_cleanly(before, &path));
    }

    /// Given a career copied from the stable build, then played on there,
    /// when the copy runs again,
    /// then it arrives as a second career beside the first: a file and an id of its own, named
    /// from its name there, the stable channel and when it was last played there.
    #[test]
    fn a_career_played_on_there_arrives_as_a_second_career() {
        let (stable, here, file) = copied_then_played_on(LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(names(&report.copied_as_new), vec!["Treble"], "{report:?}");
        let listed = listed(here.path());
        assert_eq!(listed.len(), 2, "{listed:?}");
        let (second_file, second_name) = listed.iter().find(|(f, _)| *f != file).unwrap();
        assert_eq!(second_name, &format!("Treble [stable {LATER}]"));
        let mut reread = SaveManager::init(here.path()).unwrap();
        let second = reread
            .load_saves()
            .unwrap()
            .into_iter()
            .find(|entry| &entry.db_filename == second_file)
            .unwrap();
        assert_eq!(second_file, &format!("{}.db", second.id));
        assert_ne!(format!("{}.db", second.id), file);
        assert_eq!(second.last_played_at, LATER);
        assert!(reread.load_game(&second.id).is_ok());
    }

    /// Given a published second career under the import lock, when another window lists
    /// saves, then only the importer adopts it and the next listing shows its origin once.
    #[test]
    fn listing_leaves_a_published_second_career_to_the_importer() {
        let (stable, here, file) = copied_then_played_on(LATER);
        let mut importer = SaveManager::init(here.path()).unwrap();
        let lock = here.path().join("import.lock");
        let held = crate::save_index_manager::try_lock_import(&lock)
            .unwrap()
            .unwrap();
        let mut window = SaveManager::init(here.path()).unwrap();
        window.guard_index_writes_with(lock);
        let source = from_stable(stable.path());
        let second = second_career_file_for(&file, source.channel, LATER);
        let path = here.path().join(&second);
        fs::copy(stable.path().join(&file), &path).unwrap();
        assert!(
            take_new_identity(
                &path,
                &NewIdentity {
                    save_id: second.trim_end_matches(".db"),
                    source,
                    played: LATER,
                }
            )
            .unwrap()
        );

        assert_eq!(window.load_saves().unwrap().len(), 1);
        assert_eq!(listed(here.path()).len(), 1);
        assert!(importer.adopt_save_file(&path, Some(LATER)).unwrap());
        drop(held);

        let after = window.load_saves().unwrap();
        assert_eq!(after.len(), 2);
        let imported = after.iter().find(|e| e.db_filename == second).unwrap();
        assert_eq!(imported.copied_from_played_at, LATER);
        assert_eq!(listed(here.path()).len(), 2);
    }

    /// Given a career played on there, whose second career a stopped run published here but never
    /// indexed,
    /// when the saves are copied again,
    /// then that second career is indexed and listed, not reported as already here: the career it
    /// came from is listed, but under another file.
    #[test]
    fn an_unindexed_second_career_left_by_a_stopped_run_is_adopted() {
        let (stable, here, file) = copied_then_played_on(LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();
        let first = copy_saves_into(&mut manager, from_stable(stable.path()));
        assert_eq!(names(&first.copied_as_new), vec!["Treble"]);
        unlist_all_but(here.path(), &file);
        let mut restarted = SaveManager::init(here.path()).unwrap();
        assert_eq!(listed(here.path()).len(), 1);

        let report = copy_saves_into(&mut restarted, from_stable(stable.path()));

        assert_eq!(names(&report.copied_as_new), vec!["Treble"], "{report:?}");
        assert!(report.already_present.is_empty(), "{report:?}");
        assert_eq!(listed(here.path()).len(), 2);
    }

    /// Given a career played on there, whose index is stamped a moment after the save's own
    /// game_meta, whose second career a stopped run published here but never indexed, and then
    /// played on there again,
    /// when the saves are copied again,
    /// then the earlier second career is indexed and listed beside the newer one, keeping the
    /// index time its derived filename came from.
    #[test]
    fn an_unindexed_second_career_is_adopted_after_the_source_moved_on() {
        let (stable, here, file) = copied_then_played_on(LATER);
        // Saving stamps game_meta before the source index, as a real save does.
        stamp_index(stable.path(), &file, LATER_INDEX);
        assert_eq!(
            Connection::open(stable.path().join(&file))
                .unwrap()
                .query_row("SELECT last_played_at FROM game_meta", [], |row| {
                    row.get::<_, String>(0)
                })
                .unwrap(),
            LATER
        );
        let mut manager = SaveManager::init(here.path()).unwrap();
        let first = copy_saves_into(&mut manager, from_stable(stable.path()));
        assert_eq!(names(&first.copied_as_new), vec!["Treble"]);
        let older_second_file = listed(here.path())
            .into_iter()
            .map(|(filename, _)| filename)
            .find(|filename| filename != &file)
            .unwrap();
        assert_eq!(
            Connection::open(here.path().join(&older_second_file))
                .unwrap()
                .query_row("SELECT last_played_at FROM game_meta", [], |row| {
                    row.get::<_, String>(0)
                })
                .unwrap(),
            LATER_INDEX
        );
        unlist_all_but(here.path(), &file);
        play_on(stable.path(), &file, LATER_STILL);
        let mut restarted = SaveManager::init(here.path()).unwrap();

        let report = copy_saves_into(&mut restarted, from_stable(stable.path()));

        assert_eq!(
            names(&report.copied_as_new),
            vec!["Treble", "Treble"],
            "{report:?}"
        );
        let mut reported: Vec<(&str, &str)> = report
            .copied_as_new
            .iter()
            .map(|save| (save.db_filename.as_str(), save.last_played_at.as_str()))
            .collect();
        reported.sort();
        let mut expected = vec![
            (older_second_file.as_str(), LATER_INDEX),
            (file.as_str(), LATER_STILL),
        ];
        expected.sort();
        assert_eq!(reported, expected, "{report:?}");
        let mut names_here: Vec<String> = listed(here.path()).into_iter().map(|(_, n)| n).collect();
        names_here.sort();
        assert_eq!(
            names_here,
            vec![
                "Treble".to_string(),
                format!("Treble [stable {LATER_INDEX}]"),
                format!("Treble [stable {LATER_STILL}]"),
            ]
        );
    }

    /// Given a second career whose conversion here was cut short by a kill, leaving a journal that
    ///       must be rolled back first, and a source played on again since
    /// When the saves are copied again
    /// Then the second career is indexed and listed beside the newer one, and nothing is reported as
    ///      failed.
    #[test]
    fn a_second_career_cut_short_mid_write_is_adopted_after_the_source_moved_on() {
        let (stable, here, file) = copied_then_played_on(LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();
        copy_saves_into(&mut manager, from_stable(stable.path()));
        let second_file = listed(here.path())
            .into_iter()
            .map(|(filename, _)| filename)
            .find(|filename| filename != &file)
            .unwrap();
        unlist_all_but(here.path(), &file);
        write_cut_short(&here.path().join(&second_file));
        play_on(stable.path(), &file, LATER_STILL);
        let mut restarted = SaveManager::init(here.path()).unwrap();

        let report = copy_saves_into(&mut restarted, from_stable(stable.path()));

        assert!(report.failed.is_empty(), "{report:?}");
        let mut names_here: Vec<String> = listed(here.path()).into_iter().map(|(_, n)| n).collect();
        names_here.sort();
        assert_eq!(
            names_here,
            vec![
                "Treble".to_string(),
                format!("Treble [stable {LATER}]"),
                format!("Treble [stable {LATER_STILL}]"),
            ]
        );
    }

    /// Given a link to a save elsewhere, cut short mid-write, where a copied career would go
    /// When the saves are copied
    /// Then the copy is reported as failed, the link is not listed, and the save elsewhere and its
    ///      journal are as they were
    #[cfg(unix)]
    #[test]
    fn a_career_is_never_copied_through_a_link() {
        let stable = tempfile::tempdir().unwrap();
        let here = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let file = stable_saves(stable.path(), &["Treble"]).remove(0);
        stable_saves(here.path(), &["Own"]);
        let outside = elsewhere.path().join("outside.db");
        fs::copy(stable.path().join(&file), &outside).unwrap();
        write_cut_short(&outside);
        let journal = sidecar(&outside, "-journal");
        let before = (fs::read(&outside).unwrap(), fs::read(&journal).unwrap());
        let mut manager = SaveManager::init(here.path()).unwrap();
        std::os::unix::fs::symlink(&outside, here.path().join(&file)).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(report.failed.len(), 1, "{report:?}");
        assert_eq!(report.failed[0].error, COPY_FAILED_ERROR);
        assert!(!manager.lists_save_file(&file));
        assert!(fs::read(&outside).unwrap() == before.0, "the save changed");
        assert!(
            fs::read(&journal).unwrap() == before.1,
            "its journal changed"
        );
    }

    /// A second career this build made, and its file.
    fn second_career() -> (tempfile::TempDir, PathBuf) {
        let (stable, here, file) = copied_then_played_on(LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();
        copy_saves_into(&mut manager, from_stable(stable.path()));
        let second_file = listed(here.path())
            .into_iter()
            .map(|(filename, _)| filename)
            .find(|filename| filename != &file)
            .unwrap();
        let path = here.path().join(second_file);
        (here, path)
    }

    /// Given a second career cut short mid-write, with the journal that must be rolled back
    /// When its identity is read
    /// Then it is found, and the file and its journal are as they were
    #[test]
    fn reading_who_a_cut_short_second_career_is_leaves_its_files_as_they_were() {
        let (_here, path) = second_career();
        write_cut_short(&path);
        let journal = sidecar(&path, "-journal");
        let before = (fs::read(&path).unwrap(), fs::read(&journal).unwrap());

        let identity = second_career_identity(&path).unwrap();

        assert_eq!(identity.played, LATER);
        assert!(fs::read(&path).unwrap() == before.0, "the save changed");
        assert!(
            fs::read(&journal).unwrap() == before.1,
            "its journal changed"
        );
    }

    /// Given a second career in write-ahead mode
    /// When its identity is asked for
    /// Then it is not read, and no log appears beside it
    #[test]
    fn a_second_career_with_a_write_ahead_log_is_left_alone() {
        let (_here, path) = second_career();
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        drop(conn);
        assert!(is_wal(&path));

        assert!(second_career_identity(&path).is_none());

        assert!(!sidecar(&path, "-wal").exists());
        assert!(!sidecar(&path, "-shm").exists());
    }

    /// Given an unlisted file that has no second career's name and does not read
    /// When a career played on since is copied again
    /// Then the file is not opened to see whose it is, so nothing is reported as failed
    #[test]
    fn a_file_with_another_name_is_not_searched_for_a_second_career() {
        let (stable, here, _) = copied_then_played_on(LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();
        fs::write(here.path().join("notes.db"), b"not a save").unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(names(&report.copied_as_new), vec!["Treble"]);
        assert!(report.failed.is_empty(), "{report:?}");
    }

    /// Given a second career with a link where its journal would be
    /// When its identity is asked for
    /// Then the link is not followed, and the career is not read
    #[cfg(unix)]
    #[test]
    fn a_second_career_with_a_link_for_a_journal_is_not_read() {
        let (here, path) = second_career();
        let outside = here.path().join("outside");
        fs::write(&outside, b"\0no journal").unwrap();
        let journal = sidecar(&path, "-journal");
        std::os::unix::fs::symlink(&outside, &journal).unwrap();

        assert!(is_hot_journal(&journal).is_err());
        assert!(second_career_identity(&path).is_none());
    }

    /// Given a career whose older unindexed second career cannot be adopted and whose source was
    /// then played on again,
    /// when the saves are copied,
    /// then the current play is still copied, the failure names the stale file and its play time,
    /// and the stale file is retained.
    #[test]
    fn a_failed_stale_second_career_is_reported_beside_a_successful_current_copy() {
        let (stable, here, file) = copied_then_played_on(LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();
        copy_saves_into(&mut manager, from_stable(stable.path()));
        let stale_file = listed(here.path())
            .into_iter()
            .map(|(filename, _)| filename)
            .find(|filename| filename != &file)
            .unwrap();
        unlist_file(here.path(), &stale_file);
        break_managers_row(&here.path().join(&stale_file));
        play_on(stable.path(), &file, LATER_STILL);
        let mut restarted = SaveManager::init(here.path()).unwrap();

        let report = copy_saves_into(&mut restarted, from_stable(stable.path()));

        assert_eq!(names(&report.copied_as_new), vec!["Treble"], "{report:?}");
        assert_eq!(report.copied_as_new[0].db_filename, file);
        assert_eq!(report.copied_as_new[0].last_played_at, LATER_STILL);
        assert_eq!(report.failed.len(), 1, "{report:?}");
        assert_eq!(report.failed[0].save.db_filename, stale_file);
        assert_eq!(report.failed[0].save.last_played_at, LATER);
        assert!(report.failed[0].save.manager_name.is_empty());
        assert!(report.failed[0].save.team_name.is_empty());
        assert!(here.path().join(&stale_file).exists());
        let mut names_here: Vec<String> = listed(here.path()).into_iter().map(|(_, n)| n).collect();
        names_here.sort();
        assert_eq!(
            names_here,
            vec![
                "Treble".to_string(),
                format!("Treble [stable {LATER_STILL}]"),
            ],
            "{names_here:?}"
        );
    }

    /// Given a career whose current second career is already indexed and whose older second
    /// career was left unindexed by a stopped run,
    /// when the saves are copied again,
    /// then the older second career is still adopted.
    #[test]
    fn stale_second_career_is_adopted_when_the_current_one_is_already_here() {
        let (stable, here, file) = copied_then_played_on(LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();
        copy_saves_into(&mut manager, from_stable(stable.path()));
        let stale_file = listed(here.path())
            .into_iter()
            .map(|(filename, _)| filename)
            .find(|filename| filename != &file)
            .unwrap();
        let stale_path = here.path().join(&stale_file);
        let conn = Connection::open(&stale_path).unwrap();
        conn.execute(
            "UPDATE managers SET first_name = 'Grace', last_name = 'Hopper'",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE teams SET name = 'Paris FC' WHERE id = 'team-001'",
            [],
        )
        .unwrap();
        drop(conn);
        unlist_file(here.path(), &stale_file);
        play_on(stable.path(), &file, LATER_STILL);
        let mut manager = SaveManager::init(here.path()).unwrap();
        copy_saves_into(&mut manager, from_stable(stable.path()));
        unlist_file(here.path(), &stale_file);
        assert!(
            listed(here.path())
                .iter()
                .any(|(_, name)| name == &format!("Treble [stable {LATER_STILL}]")),
            "{:?}",
            listed(here.path())
        );
        let mut restarted = SaveManager::init(here.path()).unwrap();

        let report = copy_saves_into(&mut restarted, from_stable(stable.path()));

        assert_eq!(names(&report.copied_as_new), vec!["Treble"], "{report:?}");
        assert_eq!(report.copied_as_new[0].db_filename, stale_file);
        assert_eq!(report.copied_as_new[0].last_played_at, LATER);
        assert_eq!(report.copied_as_new[0].manager_name, "Grace Hopper");
        assert_eq!(report.copied_as_new[0].team_name, "Paris FC");
        assert!(report.failed.is_empty(), "{report:?}");
        let mut names_here: Vec<String> = listed(here.path()).into_iter().map(|(_, n)| n).collect();
        names_here.sort();
        assert_eq!(
            names_here,
            vec![
                "Treble".to_string(),
                format!("Treble [stable {LATER}]"),
                format!("Treble [stable {LATER_STILL}]"),
            ]
        );
    }

    /// Given a career with two unindexed older second careers, one valid and one that cannot be
    /// loaded, and a source played on again,
    /// when the saves are copied,
    /// then the valid one is adopted despite the failure, the failure names the broken one, and
    /// the current play is copied.
    #[test]
    fn a_stale_adoption_failure_does_not_hide_another_adoption_or_the_current_copy() {
        let (stable, here, file) = copied_then_played_on(LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();
        copy_saves_into(&mut manager, from_stable(stable.path()));
        let valid_stale_file = listed(here.path())
            .into_iter()
            .map(|(filename, _)| filename)
            .find(|filename| filename != &file)
            .unwrap();
        play_on(stable.path(), &file, LATER_STILL);
        copy_saves_into(&mut manager, from_stable(stable.path()));
        let broken_stale_file = listed(here.path())
            .into_iter()
            .map(|(filename, _)| filename)
            .find(|filename| filename != &file && filename != &valid_stale_file)
            .unwrap();
        unlist_file(here.path(), &valid_stale_file);
        unlist_file(here.path(), &broken_stale_file);
        break_managers_row(&here.path().join(&broken_stale_file));
        play_on(stable.path(), &file, LATER_AGAIN);
        let mut restarted = SaveManager::init(here.path()).unwrap();

        let report = copy_saves_into(&mut restarted, from_stable(stable.path()));

        let mut reported: Vec<(&str, &str)> = report
            .copied_as_new
            .iter()
            .map(|save| (save.db_filename.as_str(), save.last_played_at.as_str()))
            .collect();
        reported.sort();
        let mut expected = vec![
            (valid_stale_file.as_str(), LATER),
            (file.as_str(), LATER_AGAIN),
        ];
        expected.sort();
        assert_eq!(reported, expected, "{report:?}");
        assert_eq!(report.failed.len(), 1, "{report:?}");
        assert_eq!(report.failed[0].save.db_filename, broken_stale_file);
        assert_eq!(report.failed[0].save.last_played_at, LATER_STILL);
        assert!(here.path().join(&broken_stale_file).exists());
        let mut names_here: Vec<String> = listed(here.path()).into_iter().map(|(_, n)| n).collect();
        names_here.sort();
        assert_eq!(
            names_here,
            vec![
                "Treble".to_string(),
                format!("Treble [stable {LATER}]"),
                format!("Treble [stable {LATER_AGAIN}]"),
            ]
        );
    }

    /// Given a career already here whose current second career is indexed and an older second
    /// career left unindexed by a stopped run,
    /// when the startup offer copies what it offered,
    /// then it leaves that older file unindexed for Settings, and a later Settings copy adopts it.
    #[test]
    fn the_startup_offer_leaves_recovery_of_already_here_careers_to_settings() {
        let (stable, here, file) = copied_then_played_on(LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();
        copy_saves_into(&mut manager, from_stable(stable.path()));
        let stale_file = listed(here.path())
            .into_iter()
            .map(|(filename, _)| filename)
            .find(|filename| filename != &file)
            .unwrap();
        play_on(stable.path(), &file, LATER_STILL);
        copy_saves_into(&mut manager, from_stable(stable.path()));
        unlist_file(here.path(), &stale_file);
        let mut offered = SaveManager::init(here.path()).unwrap();

        let offer_report = copy_saves_into_offered(&mut offered, from_stable(stable.path()));

        assert!(offer_report.copied_as_new.is_empty(), "{offer_report:?}");
        assert!(offer_report.failed.is_empty(), "{offer_report:?}");
        assert_eq!(listed(here.path()).len(), 2);
        assert!(here.path().join(&stale_file).exists());
        let mut settings = SaveManager::init(here.path()).unwrap();

        let settings_report = copy_saves_into(&mut settings, from_stable(stable.path()));

        assert_eq!(
            names(&settings_report.copied_as_new),
            vec!["Treble"],
            "{settings_report:?}"
        );
        assert_eq!(settings_report.copied_as_new[0].db_filename, stale_file);
        assert_eq!(listed(here.path()).len(), 3);
    }

    /// Given an unindexed file with a second-career name that cannot be read as a database,
    /// when the saves are copied,
    /// then the failure names that file even though its stored play time cannot be read, and the
    /// current play is still copied.
    #[test]
    fn an_unreadable_second_career_file_is_reported_with_its_filename() {
        let (stable, here, file) = copied_then_played_on(LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();
        copy_saves_into(&mut manager, from_stable(stable.path()));
        let stale_file = listed(here.path())
            .into_iter()
            .map(|(filename, _)| filename)
            .find(|filename| filename != &file)
            .unwrap();
        unlist_file(here.path(), &stale_file);
        fs::write(here.path().join(&stale_file), b"not a database").unwrap();
        play_on(stable.path(), &file, LATER_STILL);
        let mut restarted = SaveManager::init(here.path()).unwrap();

        let report = copy_saves_into(&mut restarted, from_stable(stable.path()));

        assert_eq!(names(&report.copied_as_new), vec!["Treble"], "{report:?}");
        assert_eq!(report.failed.len(), 1, "{report:?}");
        assert_eq!(report.failed[0].save.db_filename, stale_file);
        assert!(report.failed[0].save.last_played_at.is_empty());
        assert_eq!(report.failed[0].error, COPY_FAILED_ERROR);
        assert_eq!(listed(here.path()).len(), 2);
    }

    /// Drop every entry but `db_filename`'s from `dir`'s index, leaving their files: what a run
    /// that stopped between publishing a copy and indexing it leaves.
    fn unlist_all_but(dir: &Path, db_filename: &str) {
        let index_path = dir.join("save_index.json");
        let mut index: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&index_path).unwrap()).unwrap();
        index["saves"]
            .as_array_mut()
            .unwrap()
            .retain(|entry| entry["db_filename"] == db_filename);
        fs::write(&index_path, serde_json::to_string(&index).unwrap()).unwrap();
    }

    /// Drop `db_filename`'s entry from `dir`'s index, leaving its file.
    fn unlist_file(dir: &Path, db_filename: &str) {
        let index_path = dir.join("save_index.json");
        let mut index: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&index_path).unwrap()).unwrap();
        index["saves"]
            .as_array_mut()
            .unwrap()
            .retain(|entry| entry["db_filename"] != db_filename);
        fs::write(&index_path, serde_json::to_string(&index).unwrap()).unwrap();
    }

    /// Remove the manager rows so a stale file passes the identity checks but fails to load.
    fn break_managers_row(path: &Path) {
        let conn = Connection::open(path).unwrap();
        let deleted = conn.execute("DELETE FROM managers", []).unwrap();
        assert!(deleted > 0, "the fixture had no manager row to remove");
    }

    /// Given a career copied from the stable build, then played on there,
    /// when the copy brings it over as a second career,
    /// then the career already here is left exactly as it was: same bytes, same name.
    #[test]
    fn a_second_career_never_overwrites_the_one_here() {
        let (stable, here, file) = copied_then_played_on(LATER);
        let before = fs::read(here.path().join(&file)).unwrap();
        let mut manager = SaveManager::init(here.path()).unwrap();

        copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(fs::read(here.path().join(&file)).unwrap(), before);
        assert!(listed(here.path()).contains(&(file.clone(), "Treble".to_string())));
    }

    /// Given a second career already brought over,
    /// when the copy runs again with nothing played since,
    /// then it is not made twice: it is reported as already here.
    #[test]
    fn a_second_career_is_made_only_once() {
        let (stable, here, _) = copied_then_played_on(LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();
        let first = copy_saves_into(&mut manager, from_stable(stable.path()));
        assert_eq!(names(&first.copied_as_new), vec!["Treble"]);

        let again = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert!(again.copied_as_new.is_empty(), "{again:?}");
        assert!(again.copied.is_empty(), "{again:?}");
        assert_eq!(listed(here.path()).len(), 2);
    }

    /// Given a second career brought over, then the career played on again in the stable build,
    /// when the copy runs again,
    /// then a third career arrives, told apart from the second by when it was last played there.
    #[test]
    fn playing_on_again_makes_another_second_career_dated_apart() {
        let (stable, here, file) = copied_then_played_on(LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();
        copy_saves_into(&mut manager, from_stable(stable.path()));
        play_on(stable.path(), &file, LATER_STILL);

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(names(&report.copied_as_new), vec!["Treble"], "{report:?}");
        let mut names_here: Vec<String> = listed(here.path()).into_iter().map(|(_, n)| n).collect();
        names_here.sort();
        assert_eq!(
            names_here,
            vec![
                "Treble".to_string(),
                format!("Treble [stable {LATER}]"),
                format!("Treble [stable {LATER_STILL}]"),
            ]
        );
    }

    /// Given a career copied once and not played since in the stable build,
    /// when the copy runs again,
    /// then it is already here, and no second career is made.
    #[test]
    fn a_copied_career_not_played_since_is_already_here() {
        let stable = tempfile::tempdir().unwrap();
        let here = tempfile::tempdir().unwrap();
        stable_saves(stable.path(), &["Treble"]);
        let mut manager = SaveManager::init(here.path()).unwrap();
        copy_saves_into(&mut manager, from_stable(stable.path()));

        let again = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(names(&again.already_present), vec!["Treble"]);
        assert!(again.copied_as_new.is_empty());
        assert_eq!(listed(here.path()).len(), 1);
    }

    /// Given a career copied here at one time, played here, and then copied to the other build
    ///       and back with no play since (so both sides carry a copy record, the one here older)
    /// When the copies run back here
    /// Then it is already here, not offered again as a second career: the later of the two
    ///      records is the latest time the builds shared it (#1617)
    #[test]
    fn a_round_trip_with_copy_records_on_both_sides_is_already_here() {
        let source = tempfile::tempdir().unwrap();
        let here = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let file = stable_saves(source.path(), &["Treble"]).remove(0);
        play_on(source.path(), &file, LATER);
        let mut here_manager = SaveManager::init(here.path()).unwrap();
        copy_saves_into(&mut here_manager, from_stable(source.path()));
        play_on(here.path(), &file, LATER_STILL);

        let mut other_manager = SaveManager::init(other.path()).unwrap();
        let out = copy_saves_into(&mut other_manager, from_stable(here.path()));
        assert_eq!(names(&out.copied), vec!["Treble"], "{out:?}");
        let own = entry_for(here.path(), &file);
        let there = entry_for(other.path(), &file);
        assert_eq!(own.copied_from_played_at, LATER);
        assert_eq!(there.copied_from_played_at, LATER_STILL);
        assert_eq!(own.last_played_at, LATER_STILL);
        assert_eq!(there.last_played_at, LATER_STILL);

        let back = copy_saves_into(&mut here_manager, from_stable(other.path()));

        assert!(back.copied_as_new.is_empty(), "{back:?}");
        assert_eq!(names(&back.already_present), vec!["Treble"], "{back:?}");
        assert_eq!(listed(here.path()).len(), 1);
    }

    /// Given a copied career played on in both builds since the copy, most recently here,
    /// when the copy runs again,
    /// then the play there arrives as a second career and the career here is left exactly as it
    /// was: the copy's record shows the stable build was played on since, and which side was
    /// played last does not make the play there part of the career here (#583, 14 Dec ruling).
    #[test]
    fn a_career_played_on_in_both_builds_arrives_as_a_second_career_beside_the_newer_one_here() {
        let (stable, here, file) = copied_then_played_on(LATER);
        play_on(here.path(), &file, LATER_STILL);
        let before = fs::read(here.path().join(&file)).unwrap();
        let mut manager = SaveManager::init(here.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(names(&report.copied_as_new), vec!["Treble"], "{report:?}");
        assert!(report.already_present.is_empty());
        assert_eq!(listed(here.path()).len(), 2);
        assert_eq!(fs::read(here.path().join(&file)).unwrap(), before);
        assert_eq!(entry_for(here.path(), &file).last_played_at, LATER_STILL);
    }

    /// Given a career copied from an older stable build, then played on there,
    /// when it comes over as a second career,
    /// then the copy, still in the older layout, takes its new id and name and is migrated
    /// and listed like any other.
    #[test]
    fn a_second_career_from_an_older_build_is_migrated() {
        let stable = tempfile::tempdir().unwrap();
        let here = tempfile::tempdir().unwrap();
        older_save(&stable.path().join("older.db"), "older", "Older Build");
        let entry = serde_json::json!({
            "id": "older", "name": "Older Build", "manager_name": "Ada Lovelace",
            "team_name": "London FC", "db_filename": "older.db", "checksum": "",
            "created_at": "2099-01-01T00:00:00+00:00", "last_played_at": "2099-01-01T00:00:00+00:00",
        });
        fs::write(
            stable.path().join("save_index.json"),
            serde_json::json!({ "version": 1, "saves": [entry] }).to_string(),
        )
        .unwrap();
        let mut manager = SaveManager::init(here.path()).unwrap();
        assert_eq!(
            filenames(&copy_saves_into(&mut manager, from_stable(stable.path())).copied),
            vec!["older.db"]
        );
        play_on(stable.path(), "older.db", LATER);

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert_eq!(
            names(&report.copied_as_new),
            vec!["Older Build"],
            "{report:?}"
        );
        let second_name = format!("Older Build [stable {LATER}]");
        assert!(
            listed(here.path())
                .iter()
                .any(|(file, name)| file != "older.db" && *name == second_name),
            "{:?}",
            listed(here.path())
        );
        assert_eq!(
            header_of(&stable.path().join("older.db"))
                .unwrap()
                .map(|h| h.user_version),
            Some(MIGRATION_COUNT as i64 - 1),
            "the source was migrated"
        );
    }

    /// Given a career copied once, then played on in the stable build,
    /// when the plan is read against the careers here,
    /// then that career is set aside as played on there; a career not here yet stays copyable.
    #[test]
    fn the_plan_sets_aside_a_career_played_on_there() {
        let (stable, here, _) = copied_then_played_on(LATER);
        stable_saves(stable.path(), &["Fresh Start"]);
        let mut manager = SaveManager::init(here.path()).unwrap();
        let mut plan = plan_save_copy(stable.path());

        set_aside_played_since(&mut plan, &manager.load_saves().unwrap(), "stable");

        assert_eq!(names(&plan.played_since), vec!["Treble"]);
        assert_eq!(names(&plan.copyable), vec!["Fresh Start"]);
    }

    /// Given a career played on there whose second career has already come over,
    /// when the plan is read against the careers here,
    /// then nothing is set aside: that career is already here, as its second career.
    #[test]
    fn the_plan_sets_nothing_aside_once_the_second_career_is_here() {
        let (stable, here, _) = copied_then_played_on(LATER);
        let mut manager = SaveManager::init(here.path()).unwrap();
        copy_saves_into(&mut manager, from_stable(stable.path()));
        let mut plan = plan_save_copy(stable.path());

        set_aside_played_since(&mut plan, &manager.load_saves().unwrap(), "stable");

        assert!(plan.played_since.is_empty(), "{plan:?}");
        assert_eq!(names(&plan.copyable), vec!["Treble"]);
    }

    /// Given a career whose last-played time here or there cannot be read,
    /// when the plan is read against the careers here,
    /// then it is not set aside: without a time there is no telling it was played on, and a
    /// duplicate career is worse than none.
    #[test]
    fn a_career_with_no_readable_play_time_is_not_set_aside() {
        let (stable, here, file) = copied_then_played_on("not a time");
        let mut manager = SaveManager::init(here.path()).unwrap();
        let mut plan = plan_save_copy(stable.path());

        set_aside_played_since(&mut plan, &manager.load_saves().unwrap(), "stable");

        assert!(plan.played_since.is_empty());
        assert_eq!(filenames(&plan.copyable), vec![file.as_str()]);
    }

    #[test]
    fn a_wal_source_is_refused_without_creating_sidecars() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Logged"]);
        let path = stable.path().join(&files[0]);
        {
            let writer = Connection::open(&path).unwrap();
            writer.pragma_update(None, "journal_mode", "WAL").unwrap();
            writer
                .execute_batch("CREATE TABLE logged (x); INSERT INTO logged VALUES (7);")
                .unwrap();
        }
        let sidecar = |suffix: &str| {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            PathBuf::from(name)
        };
        assert!(!sidecar("-wal").exists(), "the writer closed cleanly");
        assert!(!sidecar("-shm").exists(), "the writer closed cleanly");
        let mut manager = SaveManager::init(nightly.path()).unwrap();

        let report = copy_saves_into(&mut manager, from_stable(stable.path()));

        assert!(report.copied.is_empty());
        assert_eq!(report.failed[0].error, SOURCE_IN_USE_ERROR);
        assert!(!sidecar("-wal").exists(), "the copy must not create a WAL");
        assert!(
            !sidecar("-shm").exists(),
            "the copy must not create a shared-memory file"
        );
        assert!(!nightly.path().join(&files[0]).exists());
    }

    #[test]
    fn two_snapshots_of_one_save_stage_to_different_files() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Twice"]);
        let source = stable.path().join(&files[0]);

        let first = snapshot_into_classified(&source, nightly.path(), &files[0]).unwrap();
        let second = snapshot_into_classified(&source, nightly.path(), &files[0]).unwrap();

        assert_ne!(first, second);
        assert_eq!(schema_version_of(&first), schema_version_of(&source));
        assert_eq!(schema_version_of(&second), schema_version_of(&source));
        // Both are readable databases, not a byte copy that only might be.
        for staged in [&first, &second] {
            let copy = Connection::open(staged).unwrap();
            let check: String = copy
                .query_row("PRAGMA integrity_check", [], |row| row.get(0))
                .unwrap();
            assert_eq!(check, "ok");
        }
    }

    #[test]
    fn a_snapshot_of_a_quiet_save_is_consistent() {
        let source = tempfile::tempdir().unwrap();
        let destination = tempfile::tempdir().unwrap();
        let path = source.path().join("career.db");
        database_at_version(&path, MIGRATION_COUNT);

        let staged = snapshot_into_classified(&path, destination.path(), "career.db").unwrap();

        assert_eq!(schema_version_of(&staged), schema_version_of(&path));
        let copy = Connection::open(&staged).unwrap();
        let check: String = copy
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(check, "ok");
    }

    #[test]
    fn a_snapshot_during_a_writer_that_rolls_back_has_no_uncommitted_rows() {
        let source = tempfile::tempdir().unwrap();
        let destination = tempfile::tempdir().unwrap();
        let path = source.path().join("career.db");
        database_at_version(&path, MIGRATION_COUNT);

        let writer = Connection::open(&path).unwrap();
        writer
            .execute_batch("PRAGMA cache_size = 1; BEGIN IMMEDIATE;")
            .unwrap();
        writer
            .execute_batch("CREATE TABLE uncommitted_rows (x);")
            .unwrap();
        {
            let mut insert = writer
                .prepare("INSERT INTO uncommitted_rows VALUES (?1)")
                .unwrap();
            for value in 0..500 {
                insert.execute([value]).unwrap();
            }
        }

        // The writer spills and rolls back only once the snapshot has met its lock, so the two
        // certainly overlap.
        let busy = test_busy_hook::install(&path);
        let rollback = std::thread::spawn(move || {
            busy.recv_timeout(Duration::from_secs(5))
                .expect("the snapshot must meet the writer's lock");
            writer.execute_batch("ROLLBACK").unwrap();
        });
        let staged = snapshot_into_classified(&path, destination.path(), "career.db").unwrap();
        rollback.join().unwrap();
        test_busy_hook::clear();

        let copy = Connection::open(&staged).unwrap();
        let check: String = copy
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(check, "ok");
        let uncommitted: i64 = copy
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'uncommitted_rows'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            uncommitted, 0,
            "the rolled-back table must not be in the copy"
        );
    }

    /// Given a stable save whose writer has spilled uncommitted pages (so its journal is hot)
    /// When the saves are copied into this build's folder
    /// Then the copy is taken through the snapshot, not the file copy the hot journal used to
    ///      route to: it holds no uncommitted rows, and the writer's rollback is waited out
    ///      rather than raced (#1536)
    #[test]
    fn a_live_spilled_writer_rolls_back_without_leaving_rows_in_the_copy() {
        let stable = tempfile::tempdir().unwrap();
        let nightly = tempfile::tempdir().unwrap();
        let files = stable_saves(stable.path(), &["Live Writer"]);
        let path = stable.path().join(&files[0]);

        let writer = Connection::open(&path).unwrap();
        writer
            .execute_batch("PRAGMA cache_size = 1; BEGIN IMMEDIATE;")
            .unwrap();
        writer
            .execute_batch("CREATE TABLE uncommitted_rows (x);")
            .unwrap();
        {
            let mut insert = writer
                .prepare("INSERT INTO uncommitted_rows VALUES (?1)")
                .unwrap();
            for value in 0..500 {
                insert.execute([value]).unwrap();
            }
        }
        // The spill is what makes the journal hot; routing by its bytes would byte-copy this
        // save mid-write, the mechanism #1536 was opened against.
        assert!(is_hot_journal(&sidecar(&path, "-journal")).unwrap());

        // The writer rolls back only once the copy has met its lock, so the two certainly overlap.
        let busy = test_busy_hook::install(&path);
        let rollback = std::thread::spawn(move || {
            busy.recv_timeout(Duration::from_secs(10))
                .expect("the copy must meet the writer's lock");
            writer.execute_batch("ROLLBACK").unwrap();
        });
        let mut manager = SaveManager::init(nightly.path()).unwrap();
        let report = copy_saves_into(&mut manager, from_stable(stable.path()));
        rollback.join().unwrap();
        test_busy_hook::clear();

        assert_eq!(names(&report.copied), vec!["Live Writer"]);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        let copy = Connection::open(nightly.path().join(&files[0])).unwrap();
        let uncommitted: i64 = copy
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'uncommitted_rows'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            uncommitted, 0,
            "the rolled-back table must not be in the copy"
        );
    }

    #[test]
    fn a_snapshot_of_a_locked_save_is_refused() {
        let source = tempfile::tempdir().unwrap();
        let destination = tempfile::tempdir().unwrap();
        let path = source.path().join("career.db");
        database_at_version(&path, MIGRATION_COUNT);
        let writer = Connection::open(&path).unwrap();
        writer.execute_batch("BEGIN EXCLUSIVE").unwrap();

        let error = snapshot_into_classified(&path, destination.path(), "career.db").unwrap_err();

        assert_eq!(error, SnapshotFailure::InUse);
        assert_eq!(error.error_key(), SOURCE_IN_USE_ERROR);
        assert!(
            fs::read_dir(destination.path()).unwrap().next().is_none(),
            "a refused snapshot leaves no staging file behind"
        );
        writer.execute_batch("ROLLBACK").unwrap();
    }

    /// Given a career that is being copied
    /// When another window opens it too and clears the unfinished copy away
    /// Then the career is in use: nothing is wrong with the disk.
    #[test]
    #[cfg(unix)]
    fn a_copy_another_window_cleared_away_says_the_save_is_in_use() {
        use test_cleared_away::Moment;

        let (_saves, career) = crate::v020_saves::v020_saves();
        for moment in [Moment::Underway, Moment::Finished] {
            let destination = tempfile::tempdir().unwrap();
            test_cleared_away::install(moment);

            let copied = snapshot_into_classified(&career, destination.path(), "career.db");

            assert_eq!(copied, Err(SnapshotFailure::InUse));
            assert_eq!(fs::read_dir(destination.path()).unwrap().count(), 0);
        }
    }

    /// Given a save whose last write was cut short, copied with its journal
    /// When another window clears both away before that write is rolled back on the copy
    /// Then the save is in use, and no empty database takes the copy's place.
    #[test]
    fn a_copy_cleared_away_before_its_rollback_says_the_save_is_in_use() {
        let source = tempfile::tempdir().unwrap();
        let destination = tempfile::tempdir().unwrap();
        let files = stable_saves(source.path(), &["Cut Short"]);
        let save = source.path().join(&files[0]);
        write_cut_short(&save);
        test_cleared_away::install(test_cleared_away::Moment::ToRollBack);

        let copied = consistent_copy(&save, destination.path(), &files[0]);

        assert_eq!(copied, Err(SnapshotFailure::InUse));
        assert_eq!(fs::read_dir(destination.path()).unwrap().count(), 0);
    }

    /// Given a copy whose very first write was cut short
    /// When that write is rolled back
    /// Then the empty database that is left is refused.
    #[test]
    fn a_rollback_that_leaves_no_tables_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (written, staging) = (dir.path().join("new.db"), dir.path().join("staged.db"));
        let writer = Connection::open(&written).unwrap();
        writer
            .execute_batch(
                "PRAGMA cache_size = 1;
                 BEGIN;
                 CREATE TABLE ballast (x BLOB);
                 WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 300)
                 INSERT INTO ballast SELECT randomblob(3000) FROM n;",
            )
            .unwrap();
        fs::copy(&written, &staging).unwrap();
        let journal = sidecar(&staging, "-journal");
        fs::copy(sidecar(&written, "-journal"), &journal).unwrap();
        assert!(is_hot_journal(&journal).unwrap());

        assert!(roll_back_cut_short_write(&staging).is_err());

        assert!(!journal.exists(), "the write was rolled back");
    }

    /// Given a staged copy that can't be removed, with its journal, which could
    /// When they are discarded, and again once the copy is gone
    /// Then both stay at first, and the journal goes too after that.
    #[test]
    fn a_staged_copy_that_cannot_be_removed_keeps_its_journal() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("staged.db");
        let journal = sidecar(&staging, "-journal");
        // No system removes a folder as a file.
        fs::create_dir(&staging).unwrap();
        fs::write(&journal, "journal").unwrap();

        discard_staging(&staging);
        assert!(staging.exists() && journal.exists());

        fs::remove_dir(&staging).unwrap();
        discard_staging(&staging);
        assert!(!journal.exists());
    }

    /// Given a copy that is gone, and one whose journal is gone
    /// When the write cut short is to be rolled back on each
    /// Then each is refused, and none is made anew.
    #[test]
    fn a_rollback_needs_the_copy_and_its_journal() {
        let dir = tempfile::tempdir().unwrap();
        let files = stable_saves(dir.path(), &["Cut Short"]);
        let save = dir.path().join(&files[0]);
        write_cut_short(&save);
        let journal = sidecar(&save, "-journal");
        let (half, hot) = (fs::read(&save).unwrap(), fs::read(&journal).unwrap());

        fs::remove_file(&save).unwrap();
        assert!(roll_back_cut_short_write(&save).is_err());
        assert!(!save.exists());

        fs::write(&save, &half).unwrap();
        fs::remove_file(&journal).unwrap();
        assert!(roll_back_cut_short_write(&save).is_err());

        fs::write(&save, &half).unwrap();
        fs::write(&journal, &hot).unwrap();
        assert!(roll_back_cut_short_write(&save).is_ok());
    }

    /// How far a backup of 1,000 pages is with `copied` of them copied.
    fn progress(copied: i32) -> rusqlite::backup::Progress {
        rusqlite::backup::Progress {
            remaining: 1000 - copied,
            pagecount: 1000,
        }
    }

    /// Given a backup that copies a little more at every step, for an hour
    /// When each step is judged
    /// Then it goes on: a slow disk is no reason to give up.
    #[test]
    fn a_backup_that_gets_on_slowly_is_never_stopped() {
        use rusqlite::backup::StepResult;

        let start = Instant::now();
        let mut budget = BackupBudget::new(start);

        for step in 1..=60 {
            assert_eq!(
                budget.judge(
                    &StepResult::More,
                    progress(step as i32 * 10),
                    start + Duration::from_secs(60) * step
                ),
                BackupVerdict::Continue,
                "after {step} minutes"
            );
        }
    }

    /// Given a save, and another window that writes to it between the steps of its backup
    /// When SQLite starts the backup over each time
    /// Then that is waited out at first, stops a backup that has gone on too long, and no longer
    ///      counts once the save is left alone.
    #[test]
    fn a_backup_that_keeps_starting_over_is_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("career.db");
        let writer = Connection::open(&path).unwrap();
        writer
            .execute_batch(
                "CREATE TABLE play (day INTEGER, x BLOB);
                 WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 100)
                 INSERT INTO play SELECT i, randomblob(5000) FROM n;",
            )
            .unwrap();
        let from = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let start = Instant::now();

        for (after, stops) in [
            (Duration::ZERO, false),
            (RESTARTS_WAIT - Duration::from_millis(1), false),
            (RESTARTS_WAIT, true),
        ] {
            let mut copy = Connection::open_in_memory().unwrap();
            let backup = rusqlite::backup::Backup::new(&from, &mut copy).unwrap();
            let mut budget = BackupBudget::new(start);
            let mut step_at = |now| {
                let step = backup.step(5).unwrap();
                assert!(matches!(step, rusqlite::backup::StepResult::More));
                budget.judge(&step, backup.progress(), now)
            };
            assert_eq!(step_at(start), BackupVerdict::Continue);
            for restart in 1..=RESTARTS_WAITED_OUT {
                assert_eq!(
                    step_at(start),
                    BackupVerdict::Continue,
                    "it gets on before restart {restart}"
                );
                writer.execute("UPDATE play SET day = day + 1", []).unwrap();
                let last = restart == RESTARTS_WAITED_OUT;
                assert_eq!(
                    step_at(start + after) == BackupVerdict::Stop,
                    last && stops,
                    "restart {restart} after {after:?}"
                );
            }
            assert_eq!(
                step_at(start + RESTARTS_WAIT * 10),
                BackupVerdict::Continue,
                "left alone, it gets on again"
            );
        }
    }

    /// Given a career whose copy takes minutes, on a disk that is slow but works
    /// When it is copied from the other version, when the list of saves is rebuilt, and when it is
    ///      upgraded
    /// Then each succeeds, and nobody is said to be using the career.
    #[test]
    fn a_career_on_a_slow_disk_is_copied_listed_and_upgraded() {
        use crate::v020_saves::{SAVE_ID, v020_saves};
        let (stable, _) = v020_saves();
        let this = tempfile::tempdir().unwrap();
        let _slow = test_slow_disk::install();
        let slowed_since = |before: u32| test_slow_disk::steps() > before;

        let report = copy_saves_into(
            &mut SaveManager::init(this.path()).unwrap(),
            from_stable(stable.path()),
        );
        assert_eq!(report.copied.len(), 1, "{:?}", report.failed);
        assert!(slowed_since(0), "the copy took no time");

        let before = test_slow_disk::steps();
        let (index, _) = crate::save_index::rebuild_index(stable.path()).unwrap();
        assert_eq!(index.saves.len(), 1, "unread: {:?}", index.unread_files);
        assert!(slowed_since(before), "the rebuild took no time");

        let before = test_slow_disk::steps();
        SaveManager::init(stable.path())
            .unwrap()
            .load_game(SAVE_ID)
            .expect("it loads");
        assert!(slowed_since(before), "the upgrade took no time");
    }

    #[test]
    fn the_lock_budget_counts_only_continuous_contention() {
        use rusqlite::backup::StepResult;

        let start = Instant::now();
        let mut budget = BackupBudget::new(start);
        let mut judge = |step: StepResult, copied: i32, after: Duration| {
            budget.judge(&step, progress(copied), start + after)
        };
        let late = Duration::from_secs(20);
        let (moment, a_while) = (Duration::from_millis(1), Duration::from_millis(200));

        // A long successful pass does not spend the lock budget.
        assert_eq!(judge(StepResult::More, 10, late), BackupVerdict::Continue);
        assert_eq!(
            judge(StepResult::Busy, 10, late + moment),
            BackupVerdict::Continue
        );
        // Progress clears the wait, so the next busy stretch starts over.
        assert_eq!(
            judge(StepResult::More, 20, late + a_while),
            BackupVerdict::Continue
        );
        assert_eq!(
            judge(StepResult::Busy, 20, late + a_while),
            BackupVerdict::Continue
        );
        assert_eq!(
            judge(StepResult::Locked, 20, late + a_while + LOCK_WAIT - moment),
            BackupVerdict::Continue
        );
        assert_eq!(
            judge(StepResult::Locked, 20, late + a_while + LOCK_WAIT),
            BackupVerdict::Stop
        );
    }
}

#[cfg(test)]
mod date_tests {
    use super::played_later;

    /// Given a save and its copy, when comparing play times, then a different UTC
    /// spelling alone never signals more play but one extra second does.
    #[test]
    fn save_copy_recency_compares_instants_across_both_utc_spellings() {
        for (there, here) in [("Z", "+00:00"), ("+00:00", "Z")] {
            let copied = format!("2026-07-01T00:00:00{here}");
            assert!(!played_later(
                &format!("2026-07-01T00:00:00{there}"),
                &copied
            ));
            assert!(played_later(
                &format!("2026-07-01T00:00:01{there}"),
                &copied
            ));
        }
    }

    /// Given the source index has the planned instant, when the plan is verified,
    /// then changing only the UTC suffix still makes the plan stale.
    #[test]
    fn verifying_a_save_copy_requires_the_original_index_spelling() {
        use super::tests::{career, play_on};
        use crate::save_manager::SaveManager;

        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(dir.path()).unwrap();
        let id = manager.create_save(&career(), "Career").unwrap();
        let path = manager.save_db_path(&id).unwrap();
        let filename = path.file_name().unwrap().to_str().unwrap();
        for (written, other) in [("Z", "+00:00"), ("+00:00", "Z")] {
            let time = format!("2026-07-01T00:00:00{written}");
            play_on(dir.path(), filename, &time);
            let mut plan = super::plan_save_copy(dir.path()).copyable.remove(0);
            assert_eq!(
                super::verified_play_time(dir.path(), &plan, &path),
                Ok(Some(time))
            );
            plan.last_played_at = format!("2026-07-01T00:00:00{other}");
            assert_eq!(super::verified_play_time(dir.path(), &plan, &path), Err(()));
        }
    }
}
