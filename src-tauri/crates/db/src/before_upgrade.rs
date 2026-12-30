//! The copy of a career kept from before this build upgraded it (#1704).
//!
//! An upgrade changes a career's file in place, and the version that wrote it then refuses it. So
//! the file is copied first, as it was, and nothing is upgraded until that copy is known to be
//! whole. [`GameDatabase`](crate::game_database::GameDatabase) asks for the copy wherever it is about
//! to upgrade a career, whatever the upgrade is, so a later migration needs nothing added here.
//!
//! The copies are in a folder of the saves folder, by the format of the save (its schema version and
//! its save format), under the career's own file name:
//!
//! ```text
//! saves/<career>.db
//! saves/before-upgrade/v26.1/<career>.db      as 0.2.0 wrote it
//! saves/before-upgrade/v26.1-2/<career>.db    another, of later play: no copy replaces another
//! ```
//!
//! A player goes back by copying the file over the one in `saves`. Listing the saves, rebuilding the
//! index and copying careers to the other version read only the files directly in `saves`, in this
//! version and in the older ones, so a copy is never taken for a career.
//!
//! [`COPIES_KEPT`] of a career are kept: the oldest, from the version the player may want back, and
//! the one just made. One from a newer format than that stays beside them until a later upgrade, and
//! an upgrade that fails drops none.

use std::cmp::Ordering;
use std::fs;
use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::save_copy::{
    SnapshotFailure, change_counter_of, consistent_copy, discard_staging, is_hot_journal,
    is_staging_name, put_in_place, sidecar,
};
use crate::save_load_error::SaveLoadError;

const FOLDER: &str = "before-upgrade";

/// How many copies of one career are kept, each as large as the career was: the one just
/// made, and the oldest ones for the rest.
const COPIES_KEPT: usize = 2;

/// Keep the career in the file `save` as it is now, unless a copy of the same play is kept already.
/// `Ok` only once that copy is whole on disk; `save` itself is only read. No copy is dropped yet:
/// [`drop_copies_in_between`] is for once the upgrade has succeeded.
///
/// `upgrading_from` is the format the upgrade was decided on. A career in another by now was upgraded
/// by another window meanwhile, and is not kept.
pub(crate) fn keep(save: &Path, upgrading_from: Option<Format>) -> Result<KeptCopy, SaveLoadError> {
    let (Some(folder), Some(file_name)) = (folder_of(save), save.file_name()) else {
        return Err(SaveLoadError::CopyNotKept);
    };
    let file_name = file_name.to_string_lossy();
    discard_unfinished(&folder, &file_name);
    let cut_short = matches!(is_hot_journal(&sidecar(save, "-journal")), Ok(true));
    // A file with a write to roll back first cannot be read as it is: only its copy can.
    if !cut_short && let Some(kept) = same_play_kept(save, save)? {
        return settled(kept, save);
    }
    #[cfg(test)]
    if let Some(meanwhile) = BEFORE_THE_COPY.take() {
        meanwhile(save);
    }
    let writes_before = change_counter_of(save);
    let staged =
        consistent_copy(save, &folder, &file_name).map_err(|failure| not_kept(&failure, save))?;
    #[cfg(test)]
    if let Some(spoil) = SPOIL.take() {
        spoil(&staged);
    }
    let kept = keep_staged(save, &staged, cut_short, writes_before, upgrading_from);
    discard_staging(&staged);
    kept
}

/// Keep `staged`, a copy of the career in the file `save`, once it is known to be whole.
fn keep_staged(
    save: &Path,
    staged: &Path,
    cut_short: bool,
    writes_before: Option<u32>,
    upgrading_from: Option<Format>,
) -> Result<KeptCopy, SaveLoadError> {
    if cut_short && let Some(kept) = same_play_kept(save, staged)? {
        return settled(kept, save);
    }
    // A career rolled back on the copy has no file to compare it with.
    let whole = if cut_short {
        reads_whole(staged)
    } else {
        same_content(save, staged).unwrap_or(false)
    };
    if !whole {
        log::error!("[before_upgrade] the copy of {save:?} is not what the file holds");
        let written_meanwhile = change_counter_of(save) != writes_before;
        return Err(in_use_or(
            SaveLoadError::CopyNotKept,
            staged,
            written_meanwhile,
        ));
    }
    if let (Some(from), Ok(now)) = (upgrading_from, Format::of(staged))
        && now != from
    {
        return Err(SaveLoadError::InUse);
    }
    let kept = publish(staged, save, put_in_place)
        .map_err(|failure| in_use_or(not_kept(&failure, save), staged, false))?;
    settled(kept, save)
}

/// `kept`, once the names that lead to it last. A copy that was there already goes through this too:
/// the attempt that made it can have stopped before.
fn settled(kept: KeptCopy, save: &Path) -> Result<KeptCopy, SaveLoadError> {
    settle(&kept.path).map_err(|error| not_kept(&error.into(), save))?;
    Ok(kept)
}

/// Another window can write the career while it is copied, or open it too and clear the copy away as
/// unfinished ([`discard_unfinished`]). Neither is a fault of the disk.
fn in_use_or(otherwise: SaveLoadError, staged: &Path, written_meanwhile: bool) -> SaveLoadError {
    if written_meanwhile || !staged.exists() {
        SaveLoadError::InUse
    } else {
        otherwise
    }
}

/// How many bytes the copies of the career in the file `save` take, or `None` when it has none. An
/// error when nobody can tell.
pub(crate) fn bytes_kept(save: &Path) -> std::io::Result<Option<u64>> {
    let copies = copies_of(save)?;
    if copies.is_empty() {
        return Ok(None);
    }
    let mut bytes = 0;
    for copy in &copies {
        bytes += fs::metadata(&copy.path)?.len();
    }
    Ok(Some(bytes))
}

/// Delete the copies of the career in the file `save`, once it is deleted itself. They are matched
/// by the file's whole name.
pub(crate) fn delete_copies(save: &Path) {
    for copy in copies_found(save) {
        remove(&copy.path);
    }
    if let (Some(folder), Some(file_name)) = (folder_of(save), save.file_name()) {
        discard_unfinished(&folder, &file_name.to_string_lossy());
    }
}

pub(crate) struct KeptCopy {
    format: Format,
    /// 1 for the first copy of the career in this format, and counting.
    number: u32,
    path: PathBuf,
}

/// What a save has to be read with.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Format {
    schema: i64,
    save_format: i64,
}

impl Format {
    fn of(save: &Path) -> rusqlite::Result<Self> {
        Self::read(&Connection::open_with_flags(
            save,
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?)
    }

    pub(crate) fn read(conn: &Connection) -> rusqlite::Result<Self> {
        Ok(Self {
            schema: conn.pragma_query_value(None, "user_version", |row| row.get(0))?,
            // The first save format had no column for it.
            save_format: conn
                .query_row("SELECT save_format_version FROM game_meta", [], |row| {
                    row.get(0)
                })
                .unwrap_or(1),
        })
    }

    fn folder_name(self, number: u32) -> String {
        let format = format!("v{}.{}", self.schema, self.save_format);
        if number == 1 {
            format
        } else {
            format!("{format}-{number}")
        }
    }

    /// The format and the number a folder of copies is named after.
    fn named(folder_name: &str) -> Option<(Self, u32)> {
        let (format, number) = match folder_name.split_once('-') {
            Some((format, number)) => (format, number.parse().ok()?),
            None => (folder_name, 1),
        };
        let (schema, save_format) = format.strip_prefix('v')?.split_once('.')?;
        let format = Self {
            schema: schema.parse().ok()?,
            save_format: save_format.parse().ok()?,
        };
        Some((format, number))
    }
}

fn folder_of(save: &Path) -> Option<PathBuf> {
    save.parent().map(|saves| saves.join(FOLDER))
}

/// The copies kept of the career in the file `save`, from the oldest format to the newest. An error
/// when they cannot all be listed, which is not the same as there being none.
///
/// The game puts no link there, so what one points at is no copy: it can be the career itself, or a
/// career of the other version. None is read, counted or deleted.
fn copies_of(save: &Path) -> std::io::Result<Vec<KeptCopy>> {
    let (Some(folder), Some(file_name)) = (folder_of(save), save.file_name()) else {
        return Ok(Vec::new());
    };
    match kind_of(&folder)? {
        None => return Ok(Vec::new()),
        Some(kind) if !kind.is_dir() => return Err(std::io::ErrorKind::NotADirectory.into()),
        Some(_) => {}
    }
    let mut copies = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let Some((format, number)) = entry.file_name().to_str().and_then(Format::named) else {
            continue;
        };
        let path = entry.path().join(file_name);
        if entry.file_type()?.is_dir() && kind_of(&path)?.is_some_and(|kind| kind.is_file()) {
            copies.push(KeptCopy {
                format,
                number,
                path,
            });
        }
    }
    copies.sort_by_key(|copy| (copy.format, copy.number));
    Ok(copies)
}

/// [`copies_of`], where a folder that cannot be listed leaves nothing to do.
fn copies_found(save: &Path) -> Vec<KeptCopy> {
    copies_of(save).unwrap_or_else(|error| {
        log::warn!("[before_upgrade] could not list the copies of {save:?}: {error}");
        Vec::new()
    })
}

/// What is at `path` itself, where a link is a link, or `None` for nothing.
fn kind_of(path: &Path) -> std::io::Result<Option<fs::FileType>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata.file_type())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The newest whole copy kept for `save` that holds the play `as_read` does. Every save of the game stamps
/// the time, and an upgrade does not, so this also knows a career whose upgrade was cut short
/// between its two steps.
fn same_play_kept(save: &Path, as_read: &Path) -> Result<Option<KeptCopy>, SaveLoadError> {
    let copies = copies_of(save).map_err(|error| not_kept(&error.into(), save))?;
    let Some(play) = last_played_in(as_read) else {
        return Ok(None);
    };
    let Ok(format) = Format::of(as_read) else {
        return Ok(None);
    };
    Ok(copies.into_iter().rev().find(|copy| {
        last_played_in(&copy.path).as_ref() == Some(&play)
            && match copy.format.cmp(&format) {
                Ordering::Equal => same_content(as_read, &copy.path).unwrap_or(false),
                // The career has been upgraded since: there is nothing left to compare with.
                Ordering::Less => reads_whole(&copy.path),
                Ordering::Greater => false,
            }
    }))
}

fn last_played_in(file: &Path) -> Option<(String, String)> {
    Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|conn| {
            conn.query_row("SELECT save_id, last_played_at FROM game_meta", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
        })
        .ok()
}

fn reads_whole(copy: &Path) -> bool {
    Connection::open_with_flags(copy, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|conn| conn.query_row("PRAGMA quick_check(1)", [], |row| row.get::<_, String>(0)))
        .is_ok_and(|answer| answer == "ok")
}

/// Compared a piece at a time: a long career's file is hundreds of megabytes.
const PIECE_BYTES: u64 = 1024 * 1024;
const SHORTEST_DATABASE_BYTES: u64 = 512;
/// SQLite's page at this offset holds nothing but its locks, and is not copied.
const LOCK_PAGE_OFFSET: u64 = 0x4000_0000;
/// What SQLite's backup writes for itself in the header of a copy: the change counter, the schema
/// cookie, and the version of SQLite that wrote last.
const WRITTEN_BY_THE_COPY: [Range<usize>; 3] = [24..28, 40..44, 92..100];

/// Whether `copy` holds, page for page, what `save` does.
fn same_content(save: &Path, copy: &Path) -> std::io::Result<bool> {
    let mut saved = fs::File::open(save)?;
    let mut copied = fs::File::open(copy)?;
    let copied_bytes = copied.metadata()?.len();
    if copied_bytes < SHORTEST_DATABASE_BYTES {
        return Ok(false);
    }
    let mut page_bytes = 0;
    let mut offset = 0;
    while offset < copied_bytes {
        let length = PIECE_BYTES.min(copied_bytes - offset);
        let mut pieces = [Vec::new(), Vec::new()];
        for (file, piece) in [&mut saved, &mut copied].into_iter().zip(&mut pieces) {
            file.take(length).read_to_end(piece)?;
            if piece.len() as u64 != length {
                return Ok(false);
            }
            if offset == 0 {
                // The size of a page, where 1 stands for 65,536.
                page_bytes = match usize::from(u16::from_be_bytes([piece[16], piece[17]])) {
                    1 => 65_536,
                    bytes => bytes,
                };
                // The header counts the pages: a copy cut short is not all of them.
                let pages = u32::from_be_bytes([piece[28], piece[29], piece[30], piece[31]]);
                if u64::from(pages) * page_bytes as u64 != copied_bytes {
                    return Ok(false);
                }
                for range in WRITTEN_BY_THE_COPY {
                    piece[range].fill(0);
                }
            }
            if offset == LOCK_PAGE_OFFSET {
                let page = piece.len().min(page_bytes);
                piece[..page].fill(0);
            }
        }
        if pieces[0] != pieces[1] {
            return Ok(false);
        }
        offset += length;
    }
    Ok(true)
}

/// Put the finished copy under the format that wrote it, beside any copy already there: the player
/// went back to that one, and has played on since. [`settled`] is still to come.
///
/// `put_in_place` is [`put_in_place`], or what a test does around it.
fn publish(
    staged: &Path,
    save: &Path,
    put_in_place: impl Fn(&Path, &Path) -> std::io::Result<bool>,
) -> Result<KeptCopy, SnapshotFailure> {
    let (Some(folder), Some(file_name)) = (folder_of(save), save.file_name()) else {
        return Err(SnapshotFailure::CopyFailed);
    };
    let format = Format::of(staged).map_err(|_| SnapshotFailure::CopyFailed)?;
    let last_number = copies_of(save)?
        .iter()
        .filter(|copy| copy.format == format)
        .map(|copy| copy.number)
        .max()
        .unwrap_or(0);
    // The next number can be taken: by another window's copy since, or by what is no copy.
    for number in last_number.saturating_add(1)..=u32::MAX {
        let folder = folder.join(format.folder_name(number));
        match fs::create_dir(&folder) {
            Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
                return Err(error.into());
            }
            _ => {}
        }
        if kind_of(&folder)?.is_none_or(|kind| !kind.is_dir()) {
            continue;
        }
        let path = folder.join(file_name);
        if put_in_place(staged, &path)? {
            return Ok(KeptCopy {
                format,
                number,
                path,
            });
        }
    }
    Err(SnapshotFailure::CopyFailed)
}

/// Make the names that lead to `copy` last through a power cut, before the upgrade that relies on
/// them: its own, its folder's, and that of [`FOLDER`] in the saves folder.
#[cfg(unix)]
fn settle(copy: &Path) -> std::io::Result<()> {
    for changed in copy.ancestors().skip(1).take(3) {
        fs::File::open(changed)?.sync_all()?;
    }
    Ok(())
}

/// A folder cannot be opened for this on Windows, which orders its own metadata.
#[cfg(not(unix))]
fn settle(_copy: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Drop the copies between the oldest, which stay up to [`COPIES_KEPT`] with `ours`, and `ours`. One
/// that comes after `ours` is never dropped: another window can have just made it, and dropped
/// `ours` in its favour.
///
/// Only for once the career has been upgraded from what `ours` holds. Until then another window can
/// have upgraded it from later play, and the copy of that would be one of those in between.
pub(crate) fn drop_copies_in_between(save: &Path, ours: &KeptCopy) {
    let copies = copies_found(save);
    let in_between = copies
        .iter()
        .skip(COPIES_KEPT.saturating_sub(1))
        .filter(|copy| (copy.format, copy.number) < (ours.format, ours.number));
    for copy in in_between {
        remove(&copy.path);
    }
}

/// Remove what a copy cut short left, which can be as large as the career.
fn discard_unfinished(folder: &Path, file_name: &str) {
    if !matches!(kind_of(folder), Ok(Some(kind)) if kind.is_dir()) {
        return;
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        if entry.file_type().is_ok_and(|kind| kind.is_file())
            && let Some(name) = entry.file_name().to_str()
            && is_staging_name(name, file_name)
        {
            discard_staging(&folder.join(name.strip_suffix("-journal").unwrap_or(name)));
        }
    }
}

fn remove(path: &Path) {
    if let Err(error) = fs::remove_file(path) {
        log::warn!("[before_upgrade] could not remove {path:?}: {error}");
    }
}

/// The room a career needs for its copy, and as much again for the upgrade after it. That has been
/// measured to take a third of the career's size when it is mostly match statistics and nine tenths
/// when it is mostly news, with SQLite's temporary files on the same disk.
fn megabytes_to_upgrade(career_bytes: u64) -> u64 {
    (career_bytes * 2).div_ceil(1024 * 1024)
}

fn not_kept(failure: &SnapshotFailure, save: &Path) -> SaveLoadError {
    log::error!("[before_upgrade] no copy of {save:?} before its upgrade: {failure:?}");
    match failure {
        SnapshotFailure::DiskFull => SaveLoadError::NoRoomForCopy {
            megabytes: fs::metadata(save)
                .map(|metadata| megabytes_to_upgrade(metadata.len()))
                .unwrap_or_default(),
        },
        SnapshotFailure::InUse => SaveLoadError::InUse,
        SnapshotFailure::HotJournal
        | SnapshotFailure::NotADatabase
        | SnapshotFailure::CopyFailed => SaveLoadError::CopyNotKept,
    }
}

/// TEST-ONLY: that one copy is kept of the career in the file `save`, and holds `as_it_was`.
#[cfg(test)]
pub(crate) fn assert_one_copy_holds(save: &Path, as_it_was: &[u8]) {
    let copies = copies_of(save).unwrap();
    assert_eq!(copies.len(), 1);
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("as-it-was.db");
    fs::write(&original, as_it_was).unwrap();
    assert!(
        same_content(&original, &copies[0].path).unwrap(),
        "the copy is not what the career was"
    );
}

/// TEST-ONLY: the folders that hold a copy of the career in the file `save`, from the oldest format
/// to the newest.
#[cfg(test)]
pub(crate) fn folders_of_copies(save: &Path) -> Vec<String> {
    copies_of(save)
        .unwrap()
        .iter()
        .map(|copy| copy.format.folder_name(copy.number))
        .collect()
}

/// TEST-ONLY: keep a copy in `folder` of the career in the file `save`, last played at `played_at`.
#[cfg(test)]
pub(crate) fn plant_copy(save: &Path, folder: &str, played_at: &str) {
    let folder = folder_of(save).unwrap().join(folder);
    fs::create_dir_all(&folder).unwrap();
    let copy = folder.join(save.file_name().unwrap());
    fs::copy(save, &copy).unwrap();
    Connection::open(&copy)
        .unwrap()
        .execute("UPDATE game_meta SET last_played_at = ?1", [played_at])
        .unwrap();
}

#[cfg(test)]
thread_local! {
    /// TEST-ONLY: what another window does to this thread's next career after its kept copies have
    /// been looked through, and before it is copied.
    static BEFORE_THE_COPY: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
    /// TEST-ONLY: what this thread's next copy goes through before it is checked.
    static SPOIL: std::cell::Cell<Option<fn(&Path)>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_database::GameDatabase;

    /// A save of `rows` rows, a page and more each.
    fn save_of(dir: &Path, rows: usize) -> PathBuf {
        let save = dir.join("career.db");
        Connection::open(&save)
            .unwrap()
            .execute_batch(&format!(
                "CREATE TABLE play (x BLOB);
                 WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {rows})
                 INSERT INTO play SELECT randomblob(5000) FROM n;"
            ))
            .unwrap();
        save
    }

    fn copy_of(save: &Path, dir: &Path) -> PathBuf {
        consistent_copy(save, &dir.join("copies"), "career.db").unwrap()
    }

    /// Given a save larger than one piece, and the copy SQLite makes of it
    /// When the two are compared
    /// Then they hold the same.
    #[test]
    fn a_whole_copy_holds_what_the_save_does() {
        let dir = tempfile::tempdir().unwrap();
        let save = save_of(dir.path(), 500);
        assert!(fs::metadata(&save).unwrap().len() > PIECE_BYTES);

        assert!(same_content(&save, &copy_of(&save, dir.path())).unwrap());
    }

    /// Given a copy with one byte changed near its end, one cut short, and one that is empty
    /// When each is compared with the save
    /// Then none passes for a copy of it.
    #[test]
    fn a_damaged_copy_is_not_taken_for_the_save() {
        let dir = tempfile::tempdir().unwrap();
        let save = save_of(dir.path(), 500);
        let copy = copy_of(&save, dir.path());
        let whole = fs::read(&copy).unwrap();
        let mut one_byte_off = whole.clone();
        let near_the_end = whole.len() - 2000;
        one_byte_off[near_the_end] ^= 1;

        let half = whole.len() / 2 / 4096 * 4096;
        for damaged in [
            &one_byte_off[..],
            &whole[..PIECE_BYTES as usize + 100],
            &whole[..half],
            &[],
        ] {
            fs::write(&copy, damaged).unwrap();
            assert!(
                !same_content(&save, &copy).unwrap_or(false),
                "{} bytes",
                damaged.len()
            );
        }
    }

    /// Given a career v0.2.0 saved, and a disk that gives back another byte than the copy was
    ///       written with
    /// When the player loads it
    /// Then it is refused as it was, and nothing of that copy is left.
    #[test]
    fn a_career_whose_copy_is_damaged_is_not_upgraded() {
        let (saves, career) = crate::v020_saves::v020_saves();
        let before = fs::read(&career).unwrap();
        fn change_a_byte(staged: &Path) {
            let mut bytes = fs::read(staged).unwrap();
            let near_the_end = bytes.len() - 2000;
            bytes[near_the_end] ^= 1;
            fs::write(staged, bytes).unwrap();
        }
        SPOIL.set(Some(change_a_byte));

        let refused = crate::save_manager::SaveManager::init(saves.path())
            .unwrap()
            .load_game(crate::v020_saves::SAVE_ID);

        assert_eq!(refused.err(), Some(SaveLoadError::CopyNotKept.i18n_key()));
        assert!(fs::read(&career).unwrap() == before);
        assert_eq!(fs::read_dir(saves.path().join(FOLDER)).unwrap().count(), 0);
        assert!(SPOIL.take().is_none(), "no copy was made");
    }

    /// Given a career with a copy of earlier play, and another window that upgrades it after this one
    ///       found no copy of its latest play
    /// When this window goes on
    /// Then the career is in use, the upgraded one is not kept, and the other window's copy of the
    ///      latest play that v0.2.0 reads is still there.
    #[test]
    fn a_career_another_window_upgraded_first_keeps_the_copy_of_its_latest_play() {
        let (_saves, career) = crate::v020_saves::v020_saves();
        let as_v020_left_it = fs::read(&career).unwrap();
        plant_copy(&career, "v26.1", "2026-01-01T18:00:00+00:00");
        fn upgrade_it(save: &Path) {
            drop(GameDatabase::open_save(save).expect("the other window upgrades it"));
        }
        BEFORE_THE_COPY.set(Some(upgrade_it));

        let told = GameDatabase::open_save(&career).err();

        assert_eq!(told, Some(SaveLoadError::InUse));
        assert_eq!(folders_of_copies(&career), ["v26.1", "v26.1-2"]);
        let original = career.with_extension("as-it-was");
        fs::write(&original, as_v020_left_it).unwrap();
        let latest = &copies_of(&career).unwrap()[1].path;
        assert!(same_content(&original, latest).unwrap());
    }

    /// Given a copy that is not whole
    /// When another window wrote the career meanwhile, or cleared the copy away
    /// Then the career is in use, and only otherwise could no copy be made.
    #[test]
    fn a_copy_another_window_spoiled_says_the_career_is_in_use() {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("career.db.ours.copying");
        fs::write(&staged, "SQLite").unwrap();

        let told = |written| in_use_or(SaveLoadError::CopyNotKept, &staged, written);
        assert_eq!(told(true), SaveLoadError::InUse);
        assert_eq!(told(false), SaveLoadError::CopyNotKept);
        fs::remove_file(&staged).unwrap();
        assert_eq!(told(false), SaveLoadError::InUse);
    }

    /// Given a folder for copies that is not there, and one that cannot be listed
    /// When the copies of a career are looked for
    /// Then there are none in the first, and the second is an error: nobody knows what it holds.
    #[test]
    fn a_folder_that_cannot_be_listed_is_not_an_empty_one() {
        let dir = tempfile::tempdir().unwrap();
        let save = dir.path().join("career.db");

        assert!(copies_of(&save).unwrap().is_empty());
        fs::write(dir.path().join(FOLDER), "in the way").unwrap();
        assert!(copies_of(&save).is_err());
        assert!(bytes_kept(&save).is_err());
    }

    /// Given two windows that keep the same career at once
    /// When the other one takes the number this one is about to
    /// Then this one takes the next, and the other's copy is what it was.
    #[test]
    fn a_copy_never_replaces_the_one_another_window_just_made() {
        let dir = tempfile::tempdir().unwrap();
        let save = save_of(dir.path(), 5);
        let staged = consistent_copy(&save, &dir.path().join(FOLDER), "career.db").unwrap();
        let first = dir.path().join(FOLDER).join("v0.1").join("career.db");

        let kept = publish(&staged, &save, |staged, place| {
            if place == first {
                fs::write(place, "the other window's").unwrap();
            }
            put_in_place(staged, place)
        })
        .unwrap();

        assert_eq!(
            kept.path,
            dir.path().join(FOLDER).join("v0.1-2").join("career.db")
        );
        assert!(same_content(&save, &kept.path).unwrap());
        assert_eq!(fs::read(&first).unwrap(), b"the other window's");
    }

    /// Given a finished copy, and a disk that has no room left for its name
    /// When it is put in its place
    /// Then the player is told how much room is needed, as when the copy itself does not fit.
    #[test]
    fn a_disk_too_full_to_put_the_copy_away_asks_for_room() {
        let dir = tempfile::tempdir().unwrap();
        let save = save_of(dir.path(), 5);
        let staged = consistent_copy(&save, &dir.path().join(FOLDER), "career.db").unwrap();

        let failure = publish(&staged, &save, |_, _| {
            Err(std::io::ErrorKind::StorageFull.into())
        })
        .err()
        .unwrap();

        assert_eq!(
            not_kept(&failure, &save),
            SaveLoadError::NoRoomForCopy { megabytes: 1 }
        );
    }

    /// Given the folders copies are kept in, and others
    /// When their names are read
    /// Then each names its format and number, and any other name is no folder of copies.
    #[test]
    fn a_folder_of_copies_names_its_format() {
        let format = Format {
            schema: 26,
            save_format: 1,
        };
        for number in [1, 2, 10] {
            assert!(Format::named(&format.folder_name(number)) == Some((format, number)));
        }
        assert_eq!(format.folder_name(1), "v26.1");
        for other in ["v26", "26.1", "v26.1-", "v26.x", "notes"] {
            assert!(Format::named(other).is_none(), "{other}");
        }
    }

    /// Given long careers, and the room their first load was measured to take on a disk
    /// When a full disk stops their copy
    /// Then the room the player is told to make is enough
    #[test]
    fn the_room_asked_for_is_enough_for_the_upgrade_too() {
        for (career, taken) in [
            (211_042_304, 395_325_440),
            (224_079_872, 298_823_680),
            (350_896_128, 395_853_824),
            (548_876_288, 681_963_520),
        ] {
            assert!(megabytes_to_upgrade(career) * 1024 * 1024 >= taken);
        }
    }
}
