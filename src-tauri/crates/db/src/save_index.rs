use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use ts_rs::TS;

use domain::date::Moment;
use ofm_core::game::Game;

use crate::game_database::GameDatabase;
use crate::game_persistence::GamePersistenceReader;
use crate::migrations::MIGRATION_COUNT;
use crate::repositories::meta_repo::{self, CURRENT_SAVE_FORMAT_VERSION};

/// A single entry in the save index, representing one save session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct SaveEntry {
    pub id: String,
    pub name: String,
    pub manager_name: String,
    #[serde(default)]
    pub team_name: String,
    /// An empty team name can mean no club or an old index that never recorded it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(skip)]
    pub names_known: bool,
    pub db_filename: String,
    pub checksum: String,
    pub created_at: String,
    pub last_played_at: String,
    /// For a copy from the other build's folder (#583): the play time that build's index gave
    /// the save when it was copied, checked against the copied file. Empty for a career that
    /// began here, and for a copy whose source is not known: one made before this was recorded,
    /// or listed again by an index rebuild, which only reads the file. Only the index holds it;
    /// saving keeps it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub copied_from_played_at: String,
}

impl SaveEntry {
    /// A delete can remove the file but fail to write the index. An error inspecting
    /// a file is not evidence that it is gone.
    pub fn file_is_missing(&self, saves_dir: &Path) -> bool {
        matches!(named_file(saves_dir, &self.db_filename), NamedFile::Free(_))
    }

    /// Includes an inaccessible file or a directory blocking deletion. An unsafe
    /// index path or link is never a local career.
    pub fn names_a_save_in(&self, saves_dir: &Path) -> bool {
        matches!(named_file(saves_dir, &self.db_filename), NamedFile::Save(_))
    }

    pub(crate) fn play_time(&self) -> Option<Moment> {
        Moment::parse_rfc3339(&self.last_played_at)
    }
}

/// The save index file that tracks all save sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveIndex {
    pub version: u32,
    pub saves: Vec<SaveEntry>,
    /// The save files a rebuild found but could not read just now: no usable temporary folder,
    /// another connection writing the file, a disk that filled while the copy was checked. Kept
    /// in the index so that the omission is never silent and never final: each listing of the
    /// saves tries them again, lists the ones it can now read, and forgets the ones gone from
    /// disk (#1640). An older build ignores the field, and drops it if it writes the index.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread_files: Vec<String>,
    /// Losing these checks costs another examination. An unread file keeps only whose copy it was,
    /// so that deleting that career still leaves it out.
    #[serde(
        default,
        deserialize_with = "checks_or_none",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub(crate) checked_files: BTreeMap<String, (FileStamp, Verdict)>,
}

// The SQLite change counter catches a second save within one filesystem clock tick.
type FileStamp = (u64, Duration, Option<u32>);
type CheckedCopies = HashMap<String, (SaveEntry, FileStamp, bool)>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Verdict {
    NotASave,
    Unsupported {
        #[serde(default)]
        schema: usize,
    },
    OtherCopy {
        #[serde(default)]
        id: String,
        #[serde(default)]
        listed: String,
        #[serde(default)]
        listed_stamp: FileStamp,
        #[serde(default)]
        schema: usize,
        // Which copy loads can change with the format alone.
        #[serde(default)]
        save_format: u32,
    },
    // The player deleted the listed career. Leave their own unchanged backups alone.
    DeletedCopy,
}

impl Verdict {
    /// Worth keeping while the file cannot be read: a career deleted meanwhile must stay deleted.
    fn names_a_career(&self) -> bool {
        matches!(self, Self::OtherCopy { .. } | Self::DeletedCopy)
    }
}

/// A later build may keep checks this one has no word for. They only save time, so they are dropped
/// rather than leave the player without a list of careers.
fn checks_or_none<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, (FileStamp, Verdict)>, D::Error> {
    let checks = serde_json::Value::deserialize(deserializer)?;
    match serde_json::from_value(checks) {
        Ok(checks) => Ok(checks),
        Err(error) => {
            log::warn!("[save_index] the kept file checks are not readable ({error}); made again");
            Ok(BTreeMap::new())
        }
    }
}

fn save_index_checksum_error() -> String {
    "be.error.saveIndex.checksumReadFailed".to_string()
}

fn save_index_load_error() -> String {
    "be.error.saveIndex.loadFailed".to_string()
}

fn game_meta_missing_error() -> String {
    "be.error.gamePersistence.gameMetaMissing".to_string()
}

fn save_index_write_error() -> String {
    "be.error.saveIndex.writeFailed".to_string()
}

impl SaveIndex {
    /// Create a new empty save index.
    pub fn new() -> Self {
        Self {
            version: 1,
            saves: Vec::new(),
            unread_files: Vec::new(),
            checked_files: BTreeMap::new(),
        }
    }

    /// Add a save entry to the index. Its file is no longer named as unread: it has been read.
    pub fn add(&mut self, entry: SaveEntry) {
        self.checked_files.remove(&entry.db_filename);
        self.unread_files.retain(|name| *name != entry.db_filename);
        self.saves.push(entry);
    }

    pub(crate) fn has_other_copies(&self) -> bool {
        self.checked_files
            .values()
            .any(|(_, verdict)| matches!(verdict, Verdict::OtherCopy { .. }))
    }

    pub(crate) fn lists_a_clubless_manager(&self) -> bool {
        self.saves.iter().any(|save| save.team_name.is_empty())
    }

    pub(crate) fn forget_deleted_career(&mut self, id: &str) -> bool {
        if !self.remove(id) {
            return false;
        }
        for (name, (_, verdict)) in &mut self.checked_files {
            if matches!(verdict, Verdict::OtherCopy { id: career, .. } if career.as_str() == id) {
                *verdict = Verdict::DeletedCopy;
                self.unread_files.retain(|unread| unread != name);
            }
        }
        true
    }

    fn is_deleted_copy(&self, name: &str) -> bool {
        matches!(
            self.checked_files.get(name),
            Some((_, Verdict::DeletedCopy))
        )
    }

    fn still_checked(&self, folder: &Path, name: &str) -> bool {
        let Some((stamp, verdict)) = self.checked_files.get(name) else {
            return false;
        };
        if file_in(folder, name).as_deref().and_then(file_stamp) != Some(*stamp) {
            return false;
        }
        match verdict {
            Verdict::NotASave | Verdict::DeletedCopy => true,
            Verdict::Unsupported { schema } => *schema == MIGRATION_COUNT,
            Verdict::OtherCopy {
                id,
                listed,
                listed_stamp,
                schema,
                save_format,
            } => {
                *schema == MIGRATION_COUNT
                    && *save_format == CURRENT_SAVE_FORMAT_VERSION
                    && self
                        .find(id)
                        .is_some_and(|entry| entry.db_filename == *listed)
                    && file_in(folder, listed).is_some_and(|path| {
                        file_stamp(&path) == Some(*listed_stamp)
                            && !crate::save_copy::uses_write_ahead_log(&path)
                            && still_readable(&path, id).unwrap_or(false)
                    })
            }
        }
    }

    /// An import may still be publishing a new file. Never examine it here.
    pub(crate) fn files_to_check(&self, folder: &Path) -> Vec<String> {
        let known: HashSet<_> = self.saves.iter().map(|e| e.db_filename.as_str()).collect();
        let mut names = Vec::new();
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) => {
                log::warn!("[save_index] cannot look for unlisted saves in {folder:?} ({error})");
                return names;
            }
        };
        for result in entries {
            match result {
                Ok(entry) => {
                    let Ok(name) = entry.file_name().into_string() else {
                        continue;
                    };
                    if name.ends_with(".db") {
                        names.push(name);
                    }
                }
                Err(error) => log::warn!("[save_index] cannot read a directory entry ({error})"),
            }
        }
        if self.unread_files.is_empty()
            && names
                .iter()
                .all(|name| known.contains(name.as_str()) || self.still_checked(folder, name))
        {
            return Vec::new();
        }
        // A fresh index could have lost even a name still listed in this window.
        names.sort();
        names
    }

    /// Under the import lock, the fresh index may already name a file we just saw.
    pub(crate) fn queue_unlisted(&mut self, folder: &Path, names: Vec<String>) -> bool {
        let before = self.unread_files.len();
        let listed: HashSet<_> = self.saves.iter().map(|e| e.db_filename.as_str()).collect();
        for name in names {
            if listed.contains(name.as_str()) || self.unread_files.contains(&name) {
                continue;
            }
            if file_in(folder, &name).is_none() || self.still_checked(folder, &name) {
                continue;
            }
            self.unread_files.push(name);
        }
        self.unread_files.len() != before
    }

    fn examine(
        &mut self,
        path: &Path,
        name: &str,
        scratch: ScratchFolder,
        copies: &mut CheckedCopies,
    ) -> Checked {
        let before = file_stamp(path);
        if let Some((entry, stamp, loads)) = copies.get(name)
            && before == Some(*stamp)
        {
            return Checked::Listed(Box::new(entry.clone()), *loads);
        }
        copies.remove(name);
        let checked = check_without_writing(path, name, scratch);
        // A concurrent replacement must not inherit a verdict on the previous file.
        if let Some(stamp) = before
            && file_stamp(path) == Some(stamp)
        {
            match &checked {
                Checked::NotASave(_) => {
                    self.checked_files
                        .insert(name.to_owned(), (stamp, Verdict::NotASave));
                }
                Checked::Unsupported(_) => {
                    let verdict = Verdict::Unsupported {
                        schema: MIGRATION_COUNT,
                    };
                    self.checked_files.insert(name.to_owned(), (stamp, verdict));
                }
                Checked::Listed(entry, loads) => {
                    copies.insert(name.to_owned(), (entry.as_ref().clone(), stamp, *loads));
                }
                Checked::Unread(_) => {}
            }
        }
        checked
    }

    /// Wait for the final winner. A third copy can beat both earlier ones.
    fn remember_other_copies(&mut self, copies: &CheckedCopies) {
        for (name, (copy, stamp, _)) in copies {
            let Some(entry) = self.find(&copy.id) else {
                continue;
            };
            let listed = &entry.db_filename;
            let Some((winner, listed_stamp, winner_loads)) = copies.get(listed) else {
                continue;
            };
            if listed != name && winner.id == copy.id {
                let verdict = Verdict::OtherCopy {
                    id: copy.id.clone(),
                    listed: listed.clone(),
                    listed_stamp: *listed_stamp,
                    // Zero is no build's schema: beside a file this build refuses, compare again
                    // at every listing, and still know whose copy this is if the player deletes it.
                    schema: if *winner_loads { MIGRATION_COUNT } else { 0 },
                    save_format: CURRENT_SAVE_FORMAT_VERSION,
                };
                self.checked_files.insert(name.clone(), (*stamp, verdict));
            }
        }
    }

    /// Update an existing entry by id. Returns false if not found.
    pub fn update(&mut self, entry: &SaveEntry) -> bool {
        if let Some(existing) = self.saves.iter_mut().find(|e| e.id == entry.id) {
            existing.name = entry.name.clone();
            existing.manager_name = entry.manager_name.clone();
            existing.team_name = entry.team_name.clone();
            existing.names_known = entry.names_known;
            existing.checksum = entry.checksum.clone();
            existing.last_played_at = entry.last_played_at.clone();
            true
        } else {
            false
        }
    }

    /// Take `entry` whole in place of the one listed for its career: its file and lineage too,
    /// which `update` keeps because it records a save of the file already listed.
    pub(crate) fn replace(&mut self, entry: &SaveEntry) {
        if let Some(listed) = self.saves.iter_mut().find(|listed| listed.id == entry.id) {
            listed.clone_from(entry);
        }
    }

    /// The competing file was just saved. A retry may have selected a file this build
    /// refuses, so carry its verdict through to the same comparison a rebuild makes.
    pub(crate) fn list_latest(&mut self, entry: &SaveEntry, saves_dir: &Path, listed_loads: bool) {
        let (Some(listed), Some(path)) =
            (self.find(&entry.id), file_in(saves_dir, &entry.db_filename))
        else {
            return;
        };
        let loadable = HashMap::from([
            (listed.db_filename.clone(), listed_loads),
            (entry.db_filename.clone(), true),
        ]);
        list_most_recent_copy(self, &loadable, entry, &path, saves_dir);
        self.unread_files.retain(|name| *name != entry.db_filename);
    }

    /// Remove a save entry by id. Returns true if removed.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.saves.len();
        self.saves.retain(|e| e.id != id);
        self.saves.len() < before
    }

    /// Find a save entry by id.
    pub fn find(&self, id: &str) -> Option<&SaveEntry> {
        self.saves.iter().find(|e| e.id == id)
    }
}

impl Default for SaveIndex {
    fn default() -> Self {
        Self::new()
    }
}

/// How much of a save is in memory at once while its checksum is computed. A long career's file is
/// hundreds of megabytes.
const CHECKSUM_PIECE_BYTES: u64 = 1024 * 1024;

/// Compute SHA-256 checksum of a file. Returns hex string.
pub fn compute_checksum(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|_| save_index_checksum_error())?;
    let mut hasher = Sha256::new();
    let mut piece = Vec::with_capacity(CHECKSUM_PIECE_BYTES as usize);
    loop {
        piece.clear();
        Read::by_ref(&mut file)
            .take(CHECKSUM_PIECE_BYTES)
            .read_to_end(&mut piece)
            .map_err(|_| save_index_checksum_error())?;
        if piece.is_empty() {
            break;
        }
        hasher.update(&piece);
    }
    let result = hasher.finalize();
    Ok(result.iter().map(|byte| format!("{:02x}", byte)).collect())
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file()
        || !crate::save_copy::is_absent(&crate::save_copy::sidecar(path, "-wal"))
        || !matches!(
            crate::save_copy::is_hot_journal(&crate::save_copy::sidecar(path, "-journal")),
            Ok(false)
        )
    {
        return None;
    }
    Some((
        metadata.len(),
        metadata
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?,
        crate::save_copy::change_counter_of(path),
    ))
}

/// A lock or permission change need not change the stamp. Read only the identity,
/// leaving any wait for the full check under the import lock.
fn still_readable(path: &Path, id: &str) -> rusqlite::Result<bool> {
    let conn =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    conn.busy_timeout(Duration::ZERO)?;
    conn.query_row("SELECT save_id FROM game_meta", [], |row| {
        Ok(row.get::<_, String>(0)? == id)
    })
}

/// The path `db_filename` names in `dir`, or `None` when it is no name of a save there: it reaches
/// outside the folder (a path, `..`), or is not a `.db` name, as a career's own journal and the index
/// are not. An index is read, never trusted to point anywhere else: joining an absolute path to a
/// folder drops the folder (#1709).
pub(crate) fn file_in(dir: &Path, db_filename: &str) -> Option<PathBuf> {
    let name = Path::new(db_filename);
    let is_a_save_name = name.file_name() == Some(name.as_os_str())
        && db_filename.ends_with(".db")
        // On Windows a colon names a stream inside another file.
        && !(cfg!(windows) && db_filename.contains(':'));
    is_a_save_name.then(|| dir.join(name))
}

/// What an index entry's file name stands for in the saves folder.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NamedFile {
    /// A regular file. Also a folder, or one that cannot be examined just now: opening or deleting
    /// it fails, and that failure is what the player is told.
    Save(PathBuf),
    /// Nothing is there: a save can be written.
    Free(PathBuf),
    /// Nothing the game may open, write or delete: a name outside the folder, one no save has, or a
    /// link, which the game never puts there.
    NotASave,
}

pub(crate) fn named_file(dir: &Path, db_filename: &str) -> NamedFile {
    let Some(path) = file_in(dir, db_filename) else {
        return NamedFile::NotASave;
    };
    match fs::symlink_metadata(&path) {
        Ok(metadata) if !metadata.is_file() && !metadata.is_dir() => NamedFile::NotASave,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => NamedFile::Free(path),
        _ => NamedFile::Save(path),
    }
}

/// Load save index from a JSON file. Returns None if the file doesn't exist.
pub fn load_index(index_path: &Path) -> Result<Option<SaveIndex>, String> {
    if !index_path.exists() {
        return Ok(None);
    }
    let data = fs::read_to_string(index_path).map_err(|_| save_index_load_error())?;
    let index: SaveIndex = serde_json::from_str(&data).map_err(|_| save_index_load_error())?;
    Ok(Some(index))
}

/// Rename beside the destination so readers of either the link or its target see a whole index.
pub fn write_index(index_path: &Path, index: &SaveIndex) -> Result<(), String> {
    let data = serde_json::to_string_pretty(index).map_err(|_| save_index_write_error())?;
    let target = index_destination(index_path)?;
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|_| save_index_write_error())?;
    let temporary = parent.join(format!(".save_index.json.{}.tmp", uuid::Uuid::new_v4()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    // A failed exclusive open gives us no file of our own to clean up.
    let file = options
        .open(&temporary)
        .map_err(|_| save_index_write_error())?;
    if let Err(error) = publish_index(file, &temporary, &target, data.as_bytes()) {
        log::warn!("[save_index] cannot publish {target:?} ({error})");
        return failed_index_write(&temporary, |message| log::warn!("{message}"));
    }
    Ok(())
}

fn publish_index(
    mut file: fs::File,
    temporary: &Path,
    target: &Path,
    data: &[u8],
) -> std::io::Result<()> {
    file.write_all(data)?;
    #[cfg(unix)]
    preserve_existing_permissions(&file, target)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temporary, target)
}

/// Resolve the final component ourselves because a missing target is a valid first write.
/// Relative links start in the folder of the link, including at the next hop.
fn index_destination(index_path: &Path) -> Result<PathBuf, String> {
    let mut path = index_path.to_owned();
    for depth in 0..=40 {
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_symlink() => {
                let link = fs::read_link(&path).map_err(|_| save_index_write_error())?;
                path = path.parent().ok_or_else(save_index_write_error)?.join(link);
            }
            Ok(meta) => {
                // A link may have been redirected since the index was read. Never
                // replace a career or any other unrelated file through that link.
                if depth > 0 && (!meta.is_file() || load_index(&path).ok().flatten().is_none()) {
                    return Err(save_index_write_error());
                }
                return Ok(path);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(path),
            Err(_) => return Err(save_index_write_error()),
        }
    }
    Err(save_index_write_error())
}

fn failed_index_write(temporary: &Path, warn: impl FnOnce(String)) -> Result<(), String> {
    if let Err(error) = fs::remove_file(temporary)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        warn(format!(
            "[save_index] cannot remove {temporary:?} after a failed write ({error})"
        ));
    }
    Err(save_index_write_error())
}

#[cfg(unix)]
fn preserve_existing_permissions(staging: &fs::File, index_path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{MetadataExt, fchown};

    let previous = match fs::symlink_metadata(index_path) {
        Ok(metadata) if metadata.is_file() => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
        Ok(_) => return Err(std::io::ErrorKind::InvalidInput.into()),
    };
    apply_index_mode(staging, previous.mode(), previous.gid(), |group| {
        fchown(staging, None, Some(group))
    })
}

#[cfg(unix)]
fn apply_index_mode(
    staging: &fs::File,
    mode: u32,
    group: u32,
    change_group: impl FnOnce(u32) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let mut access = mode & 0o777;
    if staging.metadata()?.gid() != group
        && let Err(error) = change_group(group)
    {
        // A member of the old group might now get the permissions for everyone else.
        // Keep only the owner's original rights when the group cannot be retained.
        log::warn!("[save_index] cannot keep group {group} ({error}), restricting access");
        access &= 0o700;
    }
    staging.set_permissions(fs::Permissions::from_mode(access))
}

// A copy or delete can already hold the import lock. The index lock is always the inner
// lock, and its file stays in place so all windows lock the same file across writes.
fn lock_index(index_path: &Path) -> Option<fs::File> {
    const WAIT: Duration = Duration::from_millis(150);
    let start = Instant::now();
    let path = index_path.with_extension("lock");
    let file = match fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
    {
        Ok(file) => file,
        Err(error) => {
            log::warn!("[save_index] cannot open index lock ({error}), continuing unlocked");
            return None;
        }
    };
    loop {
        match file.try_lock() {
            Ok(()) => return Some(file),
            Err(fs::TryLockError::WouldBlock) if start.elapsed() < WAIT => {
                std::thread::sleep(
                    Duration::from_millis(5).min(WAIT.saturating_sub(start.elapsed())),
                );
            }
            Err(error) => {
                log::warn!("[save_index] cannot lock index ({error:?}), continuing unlocked");
                return None;
            }
        }
    }
}

/// Keeps the final read and publication together, even when the index first has to be rebuilt.
pub(crate) struct IndexWrite {
    pub(crate) index: SaveIndex,
    rebuilt: Option<Vec<DbValidation>>,
    _lock: Option<fs::File>,
}

impl IndexWrite {
    pub(crate) fn was_rebuilt(&self) -> bool {
        self.rebuilt.is_some()
    }

    pub(crate) fn read(
        index_path: &Path,
        saves_dir: &Path,
        scratch: ScratchFolder,
    ) -> Result<Self, String> {
        if let Some(parent) = index_path.parent() {
            fs::create_dir_all(parent).map_err(|_| save_index_write_error())?;
        }
        if index_path.exists() {
            let lock = lock_index(index_path);
            if let Some(index) = load_index(index_path)? {
                return Ok(Self {
                    index,
                    rebuilt: None,
                    _lock: lock,
                });
            }
        }
        let (candidate, validations) = rebuild_index_using(saves_dir, scratch)?;
        // A window that finished first knows about writes made during this scan.
        let lock = lock_index(index_path);
        let (index, rebuilt) = match load_index(index_path)? {
            Some(index) => (index, None),
            None => (candidate, Some(validations)),
        };
        Ok(Self {
            index,
            rebuilt,
            _lock: lock,
        })
    }
}

/// Result of validating a single database file during rebuild.
#[derive(Debug)]
pub enum DbValidation {
    /// Database is valid and has this metadata.
    Valid(SaveEntry),
    /// Database file is corrupted or has invalid schema.
    Invalid { filename: String, reason: String },
    /// Database file could not be read just now; named in `SaveIndex::unread_files`.
    Unread { filename: String, reason: String },
}

/// Rebuild the save index by scanning a directory for `.db` files,
/// validating each one, and constructing a new index.
pub fn rebuild_index(saves_dir: &Path) -> Result<(SaveIndex, Vec<DbValidation>), String> {
    rebuild_index_using(saves_dir, tempfile::tempdir)
}

/// Where a rebuild makes the copies it checks: a fresh temporary folder, removed with it. A
/// parameter so a test can stand in for a temporary folder that is full or missing.
pub(crate) type ScratchFolder = fn() -> std::io::Result<tempfile::TempDir>;

/// [`rebuild_index`], checking each save on a copy in a folder from `scratch`.
pub(crate) fn rebuild_index_using(
    saves_dir: &Path,
    scratch: ScratchFolder,
) -> Result<(SaveIndex, Vec<DbValidation>), String> {
    rebuild_matching(saves_dir, scratch, |_| true)
}

pub(crate) fn rebuild_matching(
    saves_dir: &Path,
    scratch: ScratchFolder,
    include: impl Fn(&str) -> bool,
) -> Result<(SaveIndex, Vec<DbValidation>), String> {
    let mut index = SaveIndex::new();
    let mut validations = Vec::new();
    let mut copies = CheckedCopies::new();

    if !saves_dir.exists() {
        return Ok((index, validations));
    }

    // In file-name order, so that the outcome never depends on the order the folder lists them.
    let mut paths = fs::read_dir(saves_dir)
        .map_err(|_| save_index_load_error())?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| save_index_load_error())?;
    paths.sort();

    // Whether this build can load each listed file, as its check on the copy found.
    let mut loadable = HashMap::new();
    for path in paths {
        let filename = match path.file_name().and_then(|n| n.to_str()) {
            Some(name) if name.ends_with(".db") && include(name) => name.to_string(),
            _ => continue,
        };
        // Only the files the folder holds. A link, which the game never makes, is not listed and
        // what it points at is not opened: a link to the other build's save would otherwise be
        // migrated by a listing, and become unreadable to that build (#1617, item 8). A file whose
        // metadata could not be read just now is named, like one that could not be read (#1640).
        let checked = match presence(fs::symlink_metadata(&path)) {
            Presence::RegularFile => index.examine(&path, &filename, scratch, &mut copies),
            Presence::Gone => continue,
            Presence::Unknown => Checked::Unread("its metadata could not be read".to_string()),
        };

        match checked {
            Checked::Listed(save_entry, loads_here) => {
                loadable.insert(save_entry.db_filename.clone(), loads_here);
                list_most_recent_copy(&mut index, &loadable, &save_entry, &path, saves_dir);
                validations.push(DbValidation::Valid(*save_entry));
            }
            Checked::NotASave(reason) | Checked::Unsupported(reason) => {
                validations.push(DbValidation::Invalid {
                    filename: filename.clone(),
                    reason,
                });
            }
            // Named rather than left out: a file that could not be read just now says nothing
            // about the career in it, and the next listing tries it again (#1640).
            Checked::Unread(reason) => {
                index.unread_files.push(filename.clone());
                validations.push(DbValidation::Unread { filename, reason });
            }
        }
    }

    index.remember_other_copies(&copies);
    Ok((index, validations))
}

/// Check again each file `index` names as not read just now (#1640): list the ones that can be
/// read now, forget the ones gone from the folder or found to be no save, and keep naming the
/// rest. Returns whether the index changed.
pub(crate) fn check_unread_files_again(
    index: &mut SaveIndex,
    saves_dir: &Path,
    scratch: ScratchFolder,
    loadable: &mut HashMap<String, bool>,
) -> bool {
    let mut changed = false;
    let mut copies = CheckedCopies::new();
    for file_name in std::mem::take(&mut index.unread_files) {
        let Some(path) = file_in(saves_dir, &file_name) else {
            log::warn!("[save_index] {file_name} is no file of the saves folder; no longer named");
            changed = true;
            continue;
        };
        match presence(fs::symlink_metadata(&path)) {
            Presence::RegularFile => {}
            Presence::Gone => {
                changed = true;
                continue;
            }
            // Not examined is not gone: the name stays, and is tried at the next listing.
            Presence::Unknown => {
                index.unread_files.push(file_name);
                continue;
            }
        }
        if index
            .saves
            .iter()
            .any(|entry| entry.db_filename == file_name)
        {
            changed = true;
            continue;
        }
        // The player deleted its career while it could not be read, and it has not been played since.
        if index.is_deleted_copy(&file_name) && index.still_checked(saves_dir, &file_name) {
            changed = true;
            continue;
        }
        let previous = index.checked_files.remove(&file_name);
        match index.examine(&path, &file_name, scratch, &mut copies) {
            Checked::Unread(_) => {
                if let Some(check) = previous.filter(|(_, verdict)| verdict.names_a_career()) {
                    index.checked_files.insert(file_name.clone(), check);
                }
                index.unread_files.push(file_name);
            }
            Checked::NotASave(reason) | Checked::Unsupported(reason) => {
                log::warn!("[save_index] {file_name} is no save ({reason}); no longer named");
                changed = true;
            }
            Checked::Listed(entry, loads_here) => {
                loadable.insert(file_name.clone(), loads_here);
                let known_backup = loads_here
                    && matches!(previous, Some((_, Verdict::OtherCopy { id, .. })) if id == entry.id);
                if list_beside_the_listed_copy(
                    index,
                    &entry,
                    loadable,
                    &mut copies,
                    saves_dir,
                    scratch,
                    known_backup,
                ) {
                    changed = true;
                } else {
                    index.unread_files.push(file_name);
                }
            }
        }
    }
    index.remember_other_copies(&copies);
    changed
}

/// What stands at a save file's path, from its `symlink_metadata`.
#[derive(Debug, PartialEq, Eq)]
enum Presence {
    /// A regular file: a save file the game may have written.
    RegularFile,
    /// Nothing, or something the game never writes there (a link, a folder).
    Gone,
    /// Not known: the path could not be examined just now.
    Unknown,
}

/// Count only files still in this folder. Leave recovery to the next listing:
/// retrying here could turn a file the player never saw into a delete target.
pub fn unread_files_remaining(saves_dir: &Path, unread: &[String]) -> usize {
    unread
        .iter()
        .filter_map(|name| file_in(saves_dir, name))
        .filter(|path| presence(fs::symlink_metadata(path)) != Presence::Gone)
        .collect::<std::collections::HashSet<_>>()
        .len()
}

fn presence(metadata: std::io::Result<fs::Metadata>) -> Presence {
    match metadata {
        Ok(metadata) if metadata.is_file() => Presence::RegularFile,
        Ok(_) => Presence::Gone,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Presence::Gone,
        Err(_) => Presence::Unknown,
    }
}

/// A first comparison must wait for both files. A previously checked backup can
/// stand in for a winner that has since become unreadable, until it recovers.
fn list_beside_the_listed_copy(
    index: &mut SaveIndex,
    entry: &SaveEntry,
    loadable: &mut HashMap<String, bool>,
    copies: &mut CheckedCopies,
    saves_dir: &Path,
    scratch: ScratchFolder,
    known_backup: bool,
) -> bool {
    let mut listed_file_played_at = None;
    if let Some(listed) = index.find(&entry.id).map(|e| e.db_filename.clone()) {
        let checked = file_in(saves_dir, &listed).and_then(|path| {
            match presence(fs::symlink_metadata(&path)) {
                Presence::RegularFile => Some(index.examine(&path, &listed, scratch, copies)),
                Presence::Unknown => Some(Checked::Unread(save_index_load_error())),
                Presence::Gone => None,
            }
        });
        let listed_loads = match checked {
            Some(Checked::Listed(as_held, loads)) if as_held.id != entry.id => {
                // The old name now holds another career. Never save it under a stale ID.
                index.replace(entry);
                loadable.insert(listed.clone(), loads);
                if index.find(&as_held.id).is_none() {
                    index.add(*as_held);
                } else {
                    index.unread_files.push(listed);
                }
                return true;
            }
            Some(Checked::Listed(as_held, loads)) => {
                listed_file_played_at = Some(as_held.last_played_at);
                loads
            }
            Some(Checked::Unread(_)) if known_backup => {
                index.unread_files.push(listed);
                index.replace(entry);
                return true;
            }
            Some(Checked::Unread(_)) => return false,
            Some(Checked::NotASave(_) | Checked::Unsupported(_)) | None => {
                index.replace(entry);
                return true;
            }
        };
        loadable.insert(listed, listed_loads);
    }
    list_most_recent_copy_weighing(
        index,
        loadable,
        entry,
        &saves_dir.join(&entry.db_filename),
        saves_dir,
        listed_file_played_at.as_deref(),
    );
    true
}

/// The manager's and the team's names in the save `file_name` in `saves_dir`, read from a copy as
/// a rebuild reads it, so the file is left as it is (#1640). A save this build refuses to load is
/// named too, where its names can be read. `None` leaves them for a later try.
pub(crate) fn names_read_without_writing(
    saves_dir: &Path,
    file_name: &str,
    scratch: ScratchFolder,
) -> Option<(String, String)> {
    let path = file_in(saves_dir, file_name)?;
    if presence(fs::symlink_metadata(&path)) != Presence::RegularFile {
        return None;
    }
    let Checked::Listed(entry, _) = check_without_writing(&path, file_name, scratch) else {
        return None;
    };
    entry
        .names_known
        .then_some((entry.manager_name, entry.team_name))
}

/// Keep changes made while the retry was checking files. When both chose a file for one
/// career, a later save can overtake the copy selected by the retry.
pub(crate) fn keep_writes_made_since(
    read: &SaveIndex,
    now: &SaveIndex,
    written: &mut SaveIndex,
    saves_dir: &Path,
    loadable: &HashMap<String, bool>,
) {
    written.version = now.version;
    for entry in &now.saves {
        let before = read.find(&entry.id);
        if before == Some(entry) {
            continue;
        }
        match written.find(&entry.id) {
            None => written.add(entry.clone()),
            Some(retried) if Some(retried) == before => written.replace(entry),
            Some(retried) => {
                let loads = loadable.get(&retried.db_filename).copied().unwrap_or(true);
                written.list_latest(entry, saves_dir, loads);
            }
        }
    }
    for as_read in &read.saves {
        if now.find(&as_read.id).is_none() && written.find(&as_read.id) == Some(as_read) {
            written.remove(&as_read.id);
        }
    }
    // A delete can finish while discovery is checking a backup. It hides only those exact bytes,
    // never progress saved since the comparison. The record itself always stays: a file that
    // cannot be compared just now is compared at a later listing, by the stamp kept in it.
    for (name, check) in &now.checked_files {
        if let (stamp, Verdict::DeletedCopy) = check
            && read.checked_files.get(name) != Some(check)
        {
            if file_in(saves_dir, name).as_deref().and_then(file_stamp) == Some(*stamp) {
                written.saves.retain(|entry| entry.db_filename != *name);
                written.unread_files.retain(|unread| unread != name);
            }
            written.checked_files.insert(name.clone(), check.clone());
        }
    }
    // Discovery can add names that neither copy of the index knew about.
    written
        .unread_files
        .retain(|name| !read.unread_files.contains(name) || now.unread_files.contains(name));
    for name in &now.unread_files {
        if !read.unread_files.contains(name) && !written.unread_files.contains(name) {
            written.unread_files.push(name.clone());
        }
    }
    for save in &written.saves {
        written
            .unread_files
            .retain(|name| *name != save.db_filename);
        written.checked_files.remove(&save.db_filename);
    }
    let unread = &written.unread_files;
    written
        .checked_files
        .retain(|name, (_, verdict)| verdict.names_a_career() || !unread.contains(name));
}

/// What a rebuild found in one file.
enum Checked {
    /// A save, and whether this build can load it (`save_manager::loadability`).
    Listed(Box<SaveEntry>, bool),
    /// A career a later build may support even if its file never changes.
    Unsupported(String),
    /// No database or no career.
    NotASave(String),
    /// Not read just now, and why: no verdict on the file, which is named and tried again.
    Unread(String),
}

/// The save in the regular file `path`, checked without writing to it.
///
/// Opening a save migrates it, and reading one can set aside cells it cannot parse, so the checks
/// run on a copy in a folder from `scratch`: a rebuild lists an older save as it is, and loading it
/// is what upgrades it (#1617, item 8). The copy is one committed state, taken the way a copy from
/// the other build is (`save_copy::consistent_copy`): a save another connection is writing is
/// waited out or left unread, never copied half-written. The checksum is the file's own.
///
/// Only a named verdict makes a file no save: not an SQLite database, or one holding no career.
/// Every other failure, whatever caused it (a full disk, a permission, a writer, a migration that
/// could not write), leaves the file unread, so that a moment's trouble never drops a career from
/// the list for good (#1640).
fn check_without_writing(path: &Path, file_name: &str, scratch: ScratchFolder) -> Checked {
    // This build never writes a write-ahead log, and opening one would create its sidecars in the
    // saves folder.
    if crate::save_copy::uses_write_ahead_log(path) {
        return not_read(
            path,
            "it uses a write-ahead log, which this build never writes",
        );
    }
    let Ok(folder) = scratch() else {
        return not_read(path, "no temporary folder for its copy");
    };
    let staged = match crate::save_copy::consistent_copy(path, folder.path(), file_name) {
        Ok(staged) => staged,
        Err(crate::save_copy::SnapshotFailure::NotADatabase) => {
            return Checked::NotASave(save_index_load_error());
        }
        Err(failure) => return not_read(path, &format!("its copy failed: {failure:?}")),
    };
    // Under the save's own name, which the entry records as its file.
    let copy = folder.path().join(file_name);
    if fs::rename(&staged, &copy).is_err() {
        return not_read(path, "its copy could not be named");
    }
    let Ok(checksum) = compute_checksum(path) else {
        return not_read(path, "its checksum could not be read");
    };
    match holds_a_career(&copy) {
        Ok(true) => {}
        Ok(false) => return Checked::NotASave(game_meta_missing_error()),
        Err(error) => return not_read(path, &error.to_string()),
    }
    // Before the plain migration below, which would let a save whose tables contradict
    // its version pass for loadable: the save is judged as it is on disk. A refusal is a verdict
    // on the file, listed as before; a failure to read it is not (#1640).
    let loads_here =
        match crate::save_manager::loadability(&copy, GameDatabase::open_save_throwaway_copy) {
            crate::save_manager::Loadability::Loads => true,
            crate::save_manager::Loadability::Refused(_) => false,
            crate::save_manager::Loadability::NotRead(key) => return not_read(path, &key),
        };
    match GameDatabase::open_throwaway_copy(&copy).and_then(|db| save_entry_in(&db, &copy)) {
        Ok(mut entry) => {
            entry.checksum = checksum;
            Checked::Listed(Box::new(entry), loads_here)
        }
        // A schema this build's migrations do not reach (`validate_schema`) is a verdict.
        Err(key) if key == save_index_load_error() => Checked::Unsupported(key),
        // So is a schema newer than this build's, which no migration ever runs on: left out, as
        // it always was. Any other refused save whose plain migration fails is named, since that
        // migration writes, and a write can fail for want of disk (#1640).
        Err(key) if !loads_here && schema_is_ahead_of_this_build(&copy) => {
            Checked::Unsupported(key)
        }
        Err(key) => not_read(path, &key),
    }
}

fn not_read(path: &Path, why: &str) -> Checked {
    log::warn!(
        "[save_index] {} could not be read just now ({why}); named, and tried again at the next \
         listing",
        path.display()
    );
    Checked::Unread(why.to_string())
}

/// Whether the SQLite database at `copy` holds a career: a `game_meta` row, which every save has
/// had since the first schema. Read only, before anything migrates it.
fn holds_a_career(copy: &Path) -> rusqlite::Result<bool> {
    let conn =
        rusqlite::Connection::open_with_flags(copy, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let has_table: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'game_meta')",
        [],
        |row| row.get(0),
    )?;
    if !has_table {
        return Ok(false);
    }
    conn.query_row("SELECT EXISTS (SELECT 1 FROM game_meta)", [], |row| {
        row.get(0)
    })
}

/// Whether the database at `copy` claims a schema newer than this build's migrations, read
/// without writing. A read that fails says nothing, so it answers no.
fn schema_is_ahead_of_this_build(copy: &Path) -> bool {
    let version =
        rusqlite::Connection::open_with_flags(copy, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .and_then(|conn| {
                conn.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            });
    version.is_ok_and(|version| {
        usize::try_from(version).is_ok_and(|version| version > MIGRATION_COUNT)
    })
}

/// List `entry`, unless the index already holds the same save from another file. Two files can
/// hold one save when an interrupted import leaves a copy beside it; the copy saved most recently
/// is the one with the player's progress, so it is the one listed. The other is logged and left
/// on disk, never deleted. `loadable` says, by file name, whether this build can load each.
fn list_most_recent_copy(
    index: &mut SaveIndex,
    loadable: &HashMap<String, bool>,
    entry: &SaveEntry,
    path: &Path,
    saves_dir: &Path,
) {
    list_most_recent_copy_weighing(index, loadable, entry, path, saves_dir, None);
}

/// [`list_most_recent_copy`], with the listed copy's play time read from its file just now, when
/// there is one: the listed copy counts as saved at the later of that and its entry's time. Its
/// entry is kept as it is when it wins.
fn list_most_recent_copy_weighing(
    index: &mut SaveIndex,
    loadable: &HashMap<String, bool>,
    entry: &SaveEntry,
    path: &Path,
    saves_dir: &Path,
    listed_file_played_at: Option<&str>,
) {
    let Some(at) = index.saves.iter().position(|listed| listed.id == entry.id) else {
        index.add(entry.clone());
        return;
    };
    let listed = &index.saves[at];
    // A listed name that is no save of the folder has nothing to weigh, and is not looked up.
    let listed_path = match named_file(saves_dir, &listed.db_filename) {
        NamedFile::Save(path) | NamedFile::Free(path) => path,
        NamedFile::NotASave => {
            index.saves[at] = entry.clone();
            return;
        }
    };
    // A copy this build can load beats one it cannot, whatever their dates: a newer-format copy
    // left by a newer build must not hide a playable one (#1492). Between two copies alike in
    // that, the one saved more recently has the player's progress.
    let loads_here = |entry: &SaveEntry| loadable.get(&entry.db_filename).copied().unwrap_or(false);
    let preference = |entry: &SaveEntry, path: &Path| (loads_here(entry), last_saved(entry, path));
    let listed_preference = {
        let (loads, (entry_played_at, modified)) = preference(listed, &listed_path);
        let file_played_at = listed_file_played_at.and_then(Moment::parse_rfc3339);
        (loads, (entry_played_at.max(file_played_at), modified))
    };
    let (kept, skipped) = if preference(entry, path) > listed_preference {
        let skipped = listed.db_filename.clone();
        index.saves[at] = entry.clone();
        (entry.db_filename.clone(), skipped)
    } else {
        (listed.db_filename.clone(), entry.db_filename.clone())
    };
    log::warn!(
        "[save_index] save {} is in {kept} and {skipped}; listing {kept}, which this build can \
         load or was saved more recently",
        entry.id
    );
}

/// When a copy was last saved: the career's own `last_played_at`, then the file's modification
/// time. A tie keeps the copy listed first, from the file name that sorts first.
fn last_saved(entry: &SaveEntry, path: &Path) -> (Option<Moment>, Option<std::time::SystemTime>) {
    (
        entry.play_time(),
        fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .ok(),
    )
}

pub fn save_entry_metadata_from_game(game: &Game) -> (String, String) {
    let manager_name = game.manager.display_name.clone();
    let team_name = game
        .manager
        .team_id
        .as_ref()
        .and_then(|team_id| game.teams.iter().find(|team| team.id == *team_id))
        .map(|team| team.name.clone())
        .unwrap_or_default();
    (manager_name, team_name)
}

/// Validate a single `.db` file: check schema and extract metadata. Opening it migrates it, unless
/// its tables contradict its version: then it is refused.
pub(crate) fn validate_db_file(path: &Path) -> Result<SaveEntry, String> {
    save_entry_in(&GameDatabase::open(path)?, path)
}

fn save_entry_in(db: &GameDatabase, path: &Path) -> Result<SaveEntry, String> {
    if !db.validate_schema()? {
        return Err(save_index_load_error());
    }

    let meta = meta_repo::load_meta(db.conn())?.ok_or_else(game_meta_missing_error)?;

    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown.db")
        .to_string();

    let names = GamePersistenceReader::read_game(db)
        .ok()
        .map(|game| save_entry_metadata_from_game(&game));
    let names_known = names.is_some();
    let (manager_name, team_name) = names.unwrap_or_default();
    // After the read: reading can move a cell it cannot parse into unreadable_records, and the
    // checksum is meant to describe the bytes on disk.
    let checksum = compute_checksum(path)?;

    Ok(SaveEntry {
        id: meta.save_id.clone(),
        name: meta.save_name,
        manager_name,
        team_name,
        names_known,
        db_filename: filename,
        checksum,
        created_at: meta.created_at,
        last_played_at: meta.last_played_at,
        copied_from_played_at: String::new(),
    })
}

/// Load or rebuild the save index.
/// If the index file exists, load it. Otherwise, rebuild from the saves directory.
pub fn load_or_rebuild_index(
    index_path: &Path,
    saves_dir: &Path,
) -> Result<(SaveIndex, Vec<DbValidation>), String> {
    load_or_rebuild_index_using(index_path, saves_dir, tempfile::tempdir)
}

pub(crate) fn load_or_rebuild_index_using(
    index_path: &Path,
    saves_dir: &Path,
    scratch: ScratchFolder,
) -> Result<(SaveIndex, Vec<DbValidation>), String> {
    if let Some(index) = load_index(index_path)? {
        return Ok((index, Vec::new()));
    }

    let disk = IndexWrite::read(index_path, saves_dir, scratch)?;
    if disk.was_rebuilt() {
        write_index(index_path, &disk.index)?;
    }
    Ok((disk.index, disk.rebuilt.unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::meta_repo::{GameMeta, upsert_meta};

    /// Given a career whose manager, Grace Hopper, is known as Amazing Grace
    /// When the save list asks what to show for it
    /// Then it names her as the game does, and a manager with no such name by first and last name
    #[test]
    fn the_save_list_uses_the_name_the_manager_is_known_by() {
        let mut manager = domain::manager::Manager::new(
            "mgr_user".to_string(),
            "Grace".to_string(),
            "Hopper".to_string(),
            "1980-12-09".to_string(),
            "England".to_string(),
        );
        let listed = |manager: &domain::manager::Manager| {
            let clock = ofm_core::clock::GameClock::new(
                domain::date::Day::from_ymd(2026, 7, 1).unwrap().midnight(),
            );
            let game = Game::new(clock, manager.clone(), vec![], vec![], vec![], vec![]);
            save_entry_metadata_from_game(&game).0
        };

        assert_eq!(listed(&manager), "Grace Hopper");
        manager.set_known_as(Some("Amazing Grace".to_string()));
        assert_eq!(listed(&manager), "Amazing Grace");
    }

    /// Given a save file's path that could not be examined (permission refused), one that is not
    ///      there, and one where a folder stands
    /// When the retry asks what stands there
    /// Then only the missing path and the folder count as gone: a path it could not examine says
    ///      nothing about the save, whose name is kept (#1640)
    #[test]
    fn only_a_confirmed_absence_counts_as_gone() {
        let dir = tempfile::tempdir().unwrap();

        let refused = presence(Err(std::io::Error::from(
            std::io::ErrorKind::PermissionDenied,
        )));
        let missing = presence(fs::symlink_metadata(dir.path().join("missing.db")));
        let folder = presence(fs::symlink_metadata(dir.path()));

        assert_eq!(refused, Presence::Unknown);
        assert_eq!(missing, Presence::Gone);
        assert_eq!(folder, Presence::Gone);
    }

    // A loop in a parent fails even for a user who can bypass file permissions.
    #[cfg(unix)]
    fn inaccessible_folder(root: &Path) -> PathBuf {
        let folder = root.join("saves");
        std::os::unix::fs::symlink("saves", &folder).unwrap();
        let error = fs::symlink_metadata(folder.join("cup.db")).unwrap_err();
        assert_ne!(error.kind(), std::io::ErrorKind::NotFound);
        folder
    }

    /// Given a listed file that cannot be examined, when planning a copy,
    /// then its name is not treated as free.
    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_examined_is_not_missing() {
        let dir = tempfile::tempdir().unwrap();
        let folder = inaccessible_folder(dir.path());

        assert!(!career("cup", "").file_is_missing(&folder));
    }

    /// Given an unread file that cannot be examined, when clearing counts what stayed,
    /// then the file still counts.
    #[cfg(unix)]
    #[test]
    fn an_unread_file_that_cannot_be_examined_still_counts() {
        let dir = tempfile::tempdir().unwrap();
        let folder = inaccessible_folder(dir.path());

        assert_eq!(unread_files_remaining(&folder, &["cup.db".into()]), 1);
    }

    fn career(id: &str, last_played_at: &str) -> SaveEntry {
        SaveEntry {
            id: id.to_string(),
            name: format!("{id} career"),
            manager_name: String::new(),
            team_name: String::new(),
            names_known: false,
            db_filename: format!("{id}.db"),
            checksum: String::new(),
            created_at: String::new(),
            last_played_at: last_played_at.to_string(),
            copied_from_played_at: String::new(),
        }
    }

    fn index_of(saves: Vec<SaveEntry>, unread_files: &[&str]) -> SaveIndex {
        SaveIndex {
            saves,
            unread_files: unread_files.iter().map(|name| name.to_string()).collect(),
            ..SaveIndex::default()
        }
    }

    /// Given a window that read the index, listed an unread save in its copy, and another window
    ///      that created a career meanwhile
    /// When the first window keeps the writes made since it read the index
    /// Then its copy lists both: the save it listed and the career the other window created
    #[test]
    fn a_career_created_meanwhile_is_kept() {
        let read = index_of(vec![career("alpha", "1")], &["charlie.db"]);
        let now = index_of(
            vec![career("alpha", "1"), career("bravo", "2")],
            &["charlie.db"],
        );
        let mut written = index_of(vec![career("alpha", "1"), career("charlie", "3")], &[]);

        keep_writes_made_since(&read, &now, &mut written, Path::new("."), &HashMap::new());

        let ids: Vec<_> = written
            .saves
            .iter()
            .map(|entry| entry.id.as_str())
            .collect();
        assert_eq!(ids, ["alpha", "charlie", "bravo"]);
        assert!(written.unread_files.is_empty());
    }

    /// Given a window that read the index, and another window that saved one of its careers
    ///      meanwhile, which the first did not change
    /// When the first window keeps the writes made since it read the index
    /// Then its copy holds that career as the other window saved it, not as it was read
    #[test]
    fn a_career_saved_meanwhile_keeps_its_new_entry() {
        let read = index_of(vec![career("alpha", "1")], &[]);
        let now = index_of(vec![career("alpha", "2")], &[]);
        let mut written = index_of(vec![career("alpha", "1")], &[]);

        keep_writes_made_since(&read, &now, &mut written, Path::new("."), &HashMap::new());

        assert_eq!(written.saves, vec![career("alpha", "2")]);
    }

    /// Given a window that read the index, and another window that changed which file one of its
    ///      careers is listed from meanwhile (its own retry chose another copy), with that file's
    ///      checksum, time and lineage
    /// When the first window keeps the writes made since it read the index
    /// Then its copy holds the other window's entry whole: never that file's checksum and time
    ///      beside the old file's name (#1640, CodeRabbit on save_index.rs:359)
    #[test]
    fn a_career_listed_from_another_file_meanwhile_is_taken_whole() {
        let read = index_of(vec![career("alpha", "1")], &[]);
        let other_copy = SaveEntry {
            db_filename: "alpha-copy.db".to_string(),
            checksum: "the copy's".to_string(),
            created_at: "0".to_string(),
            copied_from_played_at: "2".to_string(),
            ..career("alpha", "2")
        };
        let now = index_of(vec![other_copy.clone()], &[]);
        let mut written = index_of(vec![career("alpha", "1")], &[]);

        keep_writes_made_since(&read, &now, &mut written, Path::new("."), &HashMap::new());

        assert_eq!(written.saves, vec![other_copy]);
    }

    /// Given a window that read the index, and another window that deleted one of its careers
    ///      meanwhile, which the first did not change
    /// When the first window keeps the writes made since it read the index
    /// Then that career is gone from its copy too, and one the first window changed itself stays
    ///      as the first window wrote it
    #[test]
    fn a_career_deleted_meanwhile_stays_deleted() {
        let read = index_of(vec![career("alpha", "1"), career("bravo", "1")], &[]);
        let now = index_of(vec![career("bravo", "2")], &[]);
        let mut written = index_of(vec![career("alpha", "1"), career("bravo", "3")], &[]);

        keep_writes_made_since(&read, &now, &mut written, Path::new("."), &HashMap::new());

        assert_eq!(written.saves, vec![career("bravo", "3")]);
    }

    /// A folder with the file "backup.db", and what each window holds after another one deletes the
    /// career it is a backup of: as this window read the index, and as the other wrote it. The stamp
    /// kept with the deletion is not the file's stamp now.
    fn a_deletion_the_backup_does_not_match() -> (tempfile::TempDir, SaveIndex, SaveIndex) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("backup.db"), "a backup").unwrap();
        let stamp = (8, Duration::from_secs(1), Some(1));
        let mut read = index_of(vec![career("alpha", "1")], &[]);
        let verdict = Verdict::OtherCopy {
            id: "alpha".into(),
            listed: "alpha.db".into(),
            listed_stamp: stamp,
            schema: MIGRATION_COUNT,
            save_format: CURRENT_SAVE_FORMAT_VERSION,
        };
        read.checked_files
            .insert("backup.db".into(), (stamp, verdict));
        let mut now = index_of(vec![], &[]);
        now.checked_files
            .insert("backup.db".into(), (stamp, Verdict::DeletedCopy));
        (dir, read, now)
    }

    /// Given another window that deleted a career while its backup could not be opened, so that the
    ///      backup's stamp cannot match the one kept
    /// When this window keeps the writes made since it read the index
    /// Then the deletion is remembered, and the backup is compared with it at a later listing
    #[test]
    fn a_deletion_is_remembered_when_the_backup_does_not_match_it_now() {
        let (dir, read, now) = a_deletion_the_backup_does_not_match();
        let mut written = read.clone();

        keep_writes_made_since(&read, &now, &mut written, dir.path(), &HashMap::new());

        assert!(written.saves.is_empty());
        assert_eq!(written.checked_files, now.checked_files);
    }

    /// Given another window that deleted a career, and a backup of it played on since, which this
    ///      window has just listed
    /// When this window keeps the writes made since it read the index
    /// Then the backup stays listed: the deletion was of what it held before
    #[test]
    fn a_deletion_meanwhile_keeps_a_backup_played_on_since_in_the_list() {
        let (dir, read, now) = a_deletion_the_backup_does_not_match();
        let played = SaveEntry {
            db_filename: "backup.db".to_string(),
            ..career("alpha", "2")
        };
        let mut written = index_of(vec![played.clone()], &[]);

        keep_writes_made_since(&read, &now, &mut written, dir.path(), &HashMap::new());

        assert_eq!(written.saves, vec![played]);
        assert!(written.checked_files.is_empty());
    }

    /// Given another window that deleted a career while this one listed its unchanged backup
    /// When this window keeps the writes made since it read the index
    /// Then the backup leaves the list and is not named as unread
    #[test]
    fn a_deletion_meanwhile_takes_an_unchanged_backup_out_of_the_list() {
        let (dir, read, mut now) = a_deletion_the_backup_does_not_match();
        let stamp = file_stamp(&dir.path().join("backup.db")).unwrap();
        now.checked_files.get_mut("backup.db").unwrap().0 = stamp;
        let backup = SaveEntry {
            db_filename: "backup.db".to_string(),
            ..career("alpha", "1")
        };
        let mut written = index_of(vec![backup], &["backup.db"]);

        keep_writes_made_since(&read, &now, &mut written, dir.path(), &HashMap::new());

        assert!(written.saves.is_empty());
        assert!(written.unread_files.is_empty());
        assert_eq!(written.checked_files, now.checked_files);
    }

    /// Given an index that names a save file it could not read
    /// When an entry for that same file is added, the career saved again in this window
    /// Then the file is listed and no longer named, so the menu does not show it both ways (#1640)
    #[test]
    fn a_save_added_to_the_index_is_no_longer_named_as_unread() {
        let mut index = SaveIndex {
            unread_files: vec!["kept.db".to_string(), "other.db".to_string()],
            ..SaveIndex::default()
        };

        index.add(SaveEntry {
            id: "kept".to_string(),
            name: "Kept Career".to_string(),
            manager_name: String::new(),
            team_name: String::new(),
            names_known: false,
            db_filename: "kept.db".to_string(),
            checksum: String::new(),
            created_at: String::new(),
            last_played_at: String::new(),
            copied_from_played_at: String::new(),
        });

        assert_eq!(index.unread_files, vec!["other.db".to_string()]);
        assert_eq!(index.saves.len(), 1);
    }

    /// Given an index written before unread files were recorded
    /// When this build reads it
    /// Then it loads, naming no unread file
    #[test]
    fn an_index_from_before_unread_files_were_recorded_loads() {
        let index: SaveIndex = serde_json::from_str(r#"{"version":1,"saves":[]}"#).unwrap();

        assert!(index.unread_files.is_empty());
    }

    /// Given an index naming an unread file
    /// When it is written and read back
    /// Then the name survives, and an index naming none writes no field an older build would
    ///      have to skip
    #[test]
    fn unread_files_survive_a_write_and_are_left_out_when_there_are_none() {
        let mut index = SaveIndex::new();
        let none = serde_json::to_string(&index).unwrap();
        index.unread_files.push("unread.db".to_string());

        let back: SaveIndex =
            serde_json::from_str(&serde_json::to_string(&index).unwrap()).unwrap();

        assert_eq!(back.unread_files, ["unread.db".to_string()]);
        assert!(!none.contains("unread_files"));
    }

    /// Given an index carrying a field this build does not know, as a later build may write
    /// When this build reads it
    /// Then it loads: an index from a newer build does not hide every career from an older one,
    ///      which is how a build without `unread_files` reads an index that has it
    #[test]
    fn an_index_with_a_field_this_build_does_not_know_loads() {
        let index: SaveIndex =
            serde_json::from_str(r#"{"version":1,"saves":[],"a_later_field":["x"]}"#).unwrap();

        assert!(index.saves.is_empty());
    }

    #[test]
    fn test_save_index_new() {
        let index = SaveIndex::new();
        assert_eq!(index.version, 1);
        assert!(index.saves.is_empty());
    }

    #[test]
    fn test_save_index_add_and_find() {
        let mut index = SaveIndex::new();
        let entry = SaveEntry {
            id: "save-001".to_string(),
            name: "Test Career".to_string(),
            manager_name: "John Smith".to_string(),
            team_name: String::new(),
            names_known: false,
            db_filename: "save-001.db".to_string(),
            checksum: "abc123".to_string(),
            created_at: "2026-01-01".to_string(),
            last_played_at: "2026-01-02".to_string(),
            copied_from_played_at: String::new(),
        };
        index.add(entry);

        assert_eq!(index.saves.len(), 1);
        let found = index.find("save-001").unwrap();
        assert_eq!(found.name, "Test Career");
    }

    #[test]
    fn test_save_index_update() {
        let mut index = SaveIndex::new();
        index.add(SaveEntry {
            id: "save-001".to_string(),
            name: "Old Name".to_string(),
            manager_name: "John".to_string(),
            team_name: String::new(),
            names_known: false,
            db_filename: "save-001.db".to_string(),
            checksum: "old".to_string(),
            created_at: "2026-01-01".to_string(),
            last_played_at: "2026-01-01".to_string(),
            copied_from_played_at: String::new(),
        });

        let updated = index.update(&SaveEntry {
            id: "save-001".to_string(),
            name: "New Name".to_string(),
            manager_name: "John".to_string(),
            team_name: String::new(),
            names_known: false,
            db_filename: "save-001.db".to_string(),
            checksum: "new".to_string(),
            created_at: "2026-01-01".to_string(),
            last_played_at: "2026-01-05".to_string(),
            copied_from_played_at: String::new(),
        });

        assert!(updated);
        assert_eq!(index.find("save-001").unwrap().name, "New Name");
        assert_eq!(index.find("save-001").unwrap().checksum, "new");
    }

    #[test]
    fn test_save_index_update_not_found() {
        let mut index = SaveIndex::new();
        let result = index.update(&SaveEntry {
            id: "nonexistent".to_string(),
            name: "x".to_string(),
            manager_name: "x".to_string(),
            team_name: String::new(),
            names_known: false,
            db_filename: "x.db".to_string(),
            checksum: "x".to_string(),
            created_at: "x".to_string(),
            last_played_at: "x".to_string(),
            copied_from_played_at: String::new(),
        });
        assert!(!result);
    }

    #[test]
    fn test_save_index_remove() {
        let mut index = SaveIndex::new();
        index.add(SaveEntry {
            id: "save-001".to_string(),
            name: "Career".to_string(),
            manager_name: "John".to_string(),
            team_name: String::new(),
            names_known: false,
            db_filename: "save-001.db".to_string(),
            checksum: "abc".to_string(),
            created_at: "2026-01-01".to_string(),
            last_played_at: "2026-01-01".to_string(),
            copied_from_played_at: String::new(),
        });
        assert!(index.remove("save-001"));
        assert!(index.saves.is_empty());
        assert!(!index.remove("save-001")); // already removed
    }

    #[test]
    fn test_load_index_defaults_missing_team_name() {
        let legacy_json = r#"{
            "version": 1,
            "saves": [{
                "id": "save-001",
                "name": "Career",
                "manager_name": "John Smith",
                "db_filename": "save-001.db",
                "checksum": "abc123",
                "created_at": "2026-01-01",
                "last_played_at": "2026-01-02"
            }]
        }"#;

        let index: SaveIndex = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(index.saves[0].team_name, "");
    }

    #[test]
    fn test_save_index_serialization_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let index_path = dir.path().join("save_index.json");

        let mut index = SaveIndex::new();
        index.add(SaveEntry {
            id: "save-001".to_string(),
            name: "Career".to_string(),
            manager_name: "John".to_string(),
            team_name: String::new(),
            names_known: false,
            db_filename: "save-001.db".to_string(),
            checksum: "abc123".to_string(),
            created_at: "2026-01-01".to_string(),
            last_played_at: "2026-01-02".to_string(),
            copied_from_played_at: String::new(),
        });

        write_index(&index_path, &index).unwrap();
        let loaded = load_index(&index_path).unwrap().unwrap();

        assert_eq!(loaded.version, 1);
        assert_eq!(loaded.saves.len(), 1);
        assert_eq!(loaded.saves[0].id, "save-001");
        assert_eq!(loaded.saves[0].checksum, "abc123");
    }

    #[test]
    fn test_load_index_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let index_path = dir.path().join("nonexistent.json");
        let result = load_index(&index_path).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_compute_checksum() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("test.txt");
        fs::write(&file_path, "hello world").unwrap();

        let checksum = compute_checksum(&file_path).unwrap();
        assert!(!checksum.is_empty());
        assert_eq!(checksum.len(), 64); // SHA-256 hex is 64 chars

        // Same content should produce same checksum
        let checksum2 = compute_checksum(&file_path).unwrap();
        assert_eq!(checksum, checksum2);
    }

    /// Given a file longer than two pieces, ending partway through the third
    /// When its checksum is computed
    /// Then it is the checksum of the whole file, as saves written before it was read in pieces
    ///      have it recorded.
    #[test]
    fn a_checksum_read_in_pieces_is_the_checksum_of_the_whole_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("long.db");
        let bytes: Vec<u8> = (0..CHECKSUM_PIECE_BYTES * 2 + 12_345)
            .map(|index| (index % 251) as u8)
            .collect();
        fs::write(&path, &bytes).unwrap();
        let whole: String = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();

        assert_eq!(compute_checksum(&path).unwrap(), whole);
    }

    #[test]
    fn test_compute_checksum_missing_file_uses_backend_key() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("missing.txt");

        let result = compute_checksum(&file_path);

        assert_eq!(result.unwrap_err(), "be.error.saveIndex.checksumReadFailed");
    }

    #[test]
    fn test_load_index_invalid_json_uses_backend_key() {
        let dir = tempfile::tempdir().unwrap();
        let index_path = dir.path().join("save_index.json");
        fs::write(&index_path, "not-json").unwrap();

        let result = load_index(&index_path);

        assert_eq!(result.unwrap_err(), "be.error.saveIndex.loadFailed");
    }

    #[test]
    fn test_write_index_parent_file_uses_backend_key() {
        let dir = tempfile::tempdir().unwrap();
        let blocking_parent = dir.path().join("not-a-directory");
        fs::write(&blocking_parent, "blocking file").unwrap();

        let index_path = blocking_parent.join("save_index.json");
        let index = SaveIndex::new();

        let result = write_index(&index_path, &index);

        assert_eq!(result.unwrap_err(), "be.error.saveIndex.writeFailed");
    }

    /// Given an index already written, when another is written over it, then the new one is
    /// readable and no temporary file is left in the folder (#1617).
    #[test]
    fn write_index_replaces_existing_index_without_leaving_temporary_files() {
        let dir = tempfile::tempdir().unwrap();
        let index_path = dir.path().join("save_index.json");
        let mut first = SaveIndex::new();
        first.add(SaveEntry {
            id: "save-1".to_string(),
            name: "First".to_string(),
            manager_name: "John".to_string(),
            team_name: String::new(),
            names_known: false,
            db_filename: "save-1.db".to_string(),
            checksum: "a".to_string(),
            created_at: "2026-01-01".to_string(),
            last_played_at: "2026-01-02".to_string(),
            copied_from_played_at: String::new(),
        });
        write_index(&index_path, &first).unwrap();

        write_index(&index_path, &SaveIndex::new()).unwrap();

        assert!(load_index(&index_path).unwrap().unwrap().saves.is_empty());
        let entries: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["save_index.json"]);
    }

    /// Given an index already open in a reader, when another is written over the path, then
    /// the open reader still reads the complete original index while a fresh read sees the new
    /// one: the file is replaced, never truncated and rewritten in place (#1617).
    #[test]
    fn write_index_replaces_path_while_an_open_reader_keeps_the_old_index() {
        use std::io::Read;

        let dir = tempfile::tempdir().unwrap();
        let index_path = dir.path().join("save_index.json");
        let mut first = SaveIndex::new();
        first.add(SaveEntry {
            id: "save-1".to_string(),
            name: "First".to_string(),
            manager_name: "John".to_string(),
            team_name: String::new(),
            names_known: false,
            db_filename: "save-1.db".to_string(),
            checksum: "a".to_string(),
            created_at: "2026-01-01".to_string(),
            last_played_at: "2026-01-02".to_string(),
            copied_from_played_at: String::new(),
        });
        write_index(&index_path, &first).unwrap();
        let mut open = fs::File::open(&index_path).unwrap();

        write_index(&index_path, &SaveIndex::new()).unwrap();

        let mut old = Vec::new();
        open.read_to_end(&mut old).unwrap();
        let old: SaveIndex = serde_json::from_slice(&old).unwrap();
        assert_eq!(old.saves.len(), 1);
        assert_eq!(old.saves[0].id, "save-1");
        let fresh = load_index(&index_path).unwrap().unwrap();
        assert!(fresh.saves.is_empty());
    }

    /// Given a chain of relative links to an index in another folder, when it is
    /// written, then both links remain and an open reader keeps the previous bytes.
    #[cfg(unix)]
    #[test]
    fn a_linked_index_is_replaced_atomically_at_its_target() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("save_index.json");
        let folder = dir.path().join("shared");
        fs::create_dir(&folder).unwrap();
        let target = folder.join("careers.json");
        let old = index_of(vec![career("one", "2001-01-01T00:00:00Z")], &[]);
        write_index(&target, &old).unwrap();
        let reader = fs::File::open(&target).unwrap();
        symlink("careers.json", folder.join("current")).unwrap();
        symlink("shared/current", &index).unwrap();

        write_index(&index, &SaveIndex::new()).unwrap();

        assert_eq!(fs::read_link(&index).unwrap(), Path::new("shared/current"));
        assert!(folder.join("current").is_symlink());
        assert_eq!(load_index(&target).unwrap(), Some(SaveIndex::new()));
        assert_eq!(
            serde_json::from_reader::<_, SaveIndex>(reader).unwrap(),
            old
        );
        assert_eq!(fs::read_dir(folder).unwrap().count(), 2);
    }

    /// Given an index link whose target is missing, when writing the first index,
    /// then the target is created and the link stays in place.
    #[cfg(unix)]
    #[test]
    fn a_dangling_index_link_keeps_its_destination() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("save_index.json");
        let target = dir.path().join("elsewhere/list.json");
        std::os::unix::fs::symlink(&target, &index).unwrap();
        let expected = index_of(Vec::new(), &["busy.db"]);

        write_index(&index, &expected).unwrap();

        assert_eq!(fs::read_link(&index).unwrap(), target);
        assert_eq!(load_index(&target).unwrap(), Some(expected));
    }

    /// Given a link to a real career instead of an index, when a write is attempted,
    /// then neither the link nor the career is replaced.
    #[cfg(unix)]
    #[test]
    fn a_link_cannot_turn_a_career_into_an_index() {
        let (dir, career) = crate::v020_saves::v020_saves();
        let index = dir.path().join("save_index.json");
        fs::remove_file(&index).unwrap();
        std::os::unix::fs::symlink(&career, &index).unwrap();
        let before = fs::read(&career).unwrap();

        assert_eq!(
            write_index(&index, &SaveIndex::new()).unwrap_err(),
            "be.error.saveIndex.writeFailed"
        );

        assert_eq!(fs::read_link(index).unwrap(), career);
        assert!(fs::read(career).unwrap() == before);
    }

    /// Given a loop of links, when replacing the index, then the write fails without breaking it.
    #[cfg(unix)]
    #[test]
    fn an_index_link_loop_is_left_intact() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("save_index.json");
        std::os::unix::fs::symlink("save_index.json", &index).unwrap();

        assert!(write_index(&index, &SaveIndex::new()).is_err());

        assert_eq!(fs::read_link(index).unwrap(), Path::new("save_index.json"));
    }

    /// Given a group-writable index, when staging starts in another group,
    /// then its original group is requested before granting group access.
    #[cfg(unix)]
    #[test]
    fn a_replacement_requests_the_original_group() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.tmp");
        let staging = fs::File::create(&path).unwrap();
        staging
            .set_permissions(fs::Permissions::from_mode(0o600))
            .unwrap();
        let group = staging.metadata().unwrap().gid();
        let mut requested = None;

        apply_index_mode(&staging, 0o660, group.wrapping_add(1), |gid| {
            assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
            requested = Some(gid);
            Ok(())
        })
        .unwrap();

        assert_eq!(requested, Some(group.wrapping_add(1)));
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o660
        );
    }

    /// Given a restricted owner mode and a shared index, when changing group is denied,
    /// then the new group gets no access and the owner gets no new rights.
    #[cfg(unix)]
    #[test]
    fn a_denied_group_change_never_widens_access() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.tmp");
        let staging = fs::File::create(&path).unwrap();
        let other = staging.metadata().unwrap().gid().wrapping_add(1);

        apply_index_mode(&staging, 0o464, other, |_| {
            Err(std::io::ErrorKind::PermissionDenied.into())
        })
        .unwrap();

        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o400
        );
    }

    /// Given a failed write with a directory at the temporary name, when cleanup
    /// fails too, then the warning identifies the leftover and the write still fails.
    #[test]
    fn failed_cleanup_reports_the_temporary_path() {
        let dir = tempfile::tempdir().unwrap();
        let temporary = dir.path().join("blocked.tmp");
        fs::create_dir(&temporary).unwrap();
        let mut warning = String::new();

        let result = failed_index_write(&temporary, |message| warning = message);

        assert_eq!(result.unwrap_err(), "be.error.saveIndex.writeFailed");
        assert!(warning.contains("blocked.tmp"), "{warning}");
        assert!(temporary.is_dir());
    }

    /// Given an index with a group-writable mode that differs from the temporary file's
    /// default, when another is written over it, then the intact replacement keeps that mode so
    /// a test without the permission copy cannot pass by accident (#1617).
    #[cfg(unix)]
    #[test]
    fn write_index_keeps_an_existing_indexes_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let index_path = dir.path().join("save_index.json");
        write_index(&index_path, &SaveIndex::new()).unwrap();
        fs::set_permissions(&index_path, fs::Permissions::from_mode(0o660)).unwrap();

        write_index(&index_path, &SaveIndex::new()).unwrap();

        assert_eq!(
            fs::metadata(&index_path).unwrap().permissions().mode() & 0o777,
            0o660
        );
    }

    /// Given a path that cannot be replaced by the index file, when the write fails, then the
    /// error key comes back and the temporary file is cleaned up (#1617).
    #[test]
    fn write_index_that_cannot_be_renamed_cleans_up_its_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let index_path = dir.path().join("save_index.json");
        fs::create_dir(&index_path).unwrap();

        let result = write_index(&index_path, &SaveIndex::new());

        assert_eq!(result.unwrap_err(), "be.error.saveIndex.writeFailed");
        assert!(index_path.is_dir());
        let entries: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["save_index.json"]);
    }

    #[test]
    fn test_rebuild_index_empty_dir() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        fs::create_dir(&saves_dir).unwrap();

        let (index, validations) = rebuild_index(&saves_dir).unwrap();
        assert!(index.saves.is_empty());
        assert!(validations.is_empty());
    }

    #[test]
    fn test_rebuild_index_nonexistent_dir() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("nonexistent");

        let (index, validations) = rebuild_index(&saves_dir).unwrap();
        assert!(index.saves.is_empty());
        assert!(validations.is_empty());
    }

    #[test]
    fn test_rebuild_index_returns_load_failed_when_path_is_not_directory() {
        let dir = tempfile::tempdir().unwrap();
        let saves_path = dir.path().join("not-a-directory");
        fs::write(&saves_path, "occupied").unwrap();

        let result = rebuild_index(&saves_path);

        assert_eq!(result.unwrap_err(), "be.error.saveIndex.loadFailed");
    }

    #[test]
    fn test_rebuild_index_with_valid_db() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        fs::create_dir(&saves_dir).unwrap();

        // Create a valid game database with metadata
        let db_path = saves_dir.join("test-save.db");
        let db = GameDatabase::open(&db_path).unwrap();
        upsert_meta(
            db.conn(),
            &GameMeta {
                save_id: "test-save".to_string(),
                save_name: "Test Career".to_string(),
                manager_id: "mgr-001".to_string(),
                start_date: "2026-07-01".to_string(),
                game_date: "2026-08-01".to_string(),
                created_at: "2026-01-01".to_string(),
                last_played_at: "2026-01-02".to_string(),
                vacant_team_days_json: "{}".to_string(),
                world_history_json: "{}".to_string(),
                available_staff_market_last_activity_date: None,
                save_format_version: 2,
                world_format_version: 2,
                app_version: String::new(),
                source_world_id: String::new(),
                source_world_kind: String::new(),
                followed_region_ids_json: "[]".to_string(),
                followed_competition_ids_json: "[]".to_string(),
                extra_translations_json: "{}".to_string(),
                package_lockfile_json: "[]".to_string(),
                emitted_events_json: "[]".to_string(),
                seed: 0,
                legacy_world_cup_draw: false,
                legacy_tactics_imported: false,
                gate_settled_from: None,
                last_season_rollover_on: None,
                days_since_last_job_offer: None,
                board_json: "{}".to_string(),
                last_season_rollover_journal_len: None,
                world_year_json: "{}".to_string(),
            },
        )
        .unwrap();
        drop(db); // Close the database

        let (index, validations) = rebuild_index(&saves_dir).unwrap();
        assert_eq!(index.saves.len(), 1);
        assert_eq!(index.saves[0].id, "test-save");
        assert_eq!(index.saves[0].name, "Test Career");
        assert!(!index.saves[0].checksum.is_empty());

        assert_eq!(validations.len(), 1);
        assert!(matches!(&validations[0], DbValidation::Valid(_)));
    }

    #[test]
    fn test_rebuild_index_with_invalid_db() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        fs::create_dir(&saves_dir).unwrap();

        // Create a DB file with valid schema but no metadata
        let db_path = saves_dir.join("empty.db");
        let _db = GameDatabase::open(&db_path).unwrap();
        drop(_db);

        let (index, validations) = rebuild_index(&saves_dir).unwrap();
        assert!(index.saves.is_empty());
        assert_eq!(validations.len(), 1);
        assert!(matches!(
            &validations[0],
            DbValidation::Invalid { reason, .. }
                if reason == "be.error.gamePersistence.gameMetaMissing"
        ));
    }

    #[test]
    fn test_rebuild_index_with_corrupt_file() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        fs::create_dir(&saves_dir).unwrap();

        // Create a corrupt .db file
        let db_path = saves_dir.join("corrupt.db");
        fs::write(&db_path, "not a sqlite database").unwrap();

        let (index, validations) = rebuild_index(&saves_dir).unwrap();
        assert!(index.saves.is_empty());
        assert_eq!(validations.len(), 1);
        assert!(matches!(&validations[0], DbValidation::Invalid { .. }));
    }

    #[test]
    fn test_rebuild_index_ignores_non_db_files() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        fs::create_dir(&saves_dir).unwrap();

        fs::write(saves_dir.join("readme.txt"), "not a db").unwrap();
        fs::write(saves_dir.join("data.json"), "{}").unwrap();

        let (index, validations) = rebuild_index(&saves_dir).unwrap();
        assert!(index.saves.is_empty());
        assert!(validations.is_empty());
    }

    #[test]
    fn test_load_or_rebuild_uses_existing_index() {
        let dir = tempfile::tempdir().unwrap();
        let index_path = dir.path().join("save_index.json");
        let saves_dir = dir.path().join("saves");

        let mut index = SaveIndex::new();
        index.add(SaveEntry {
            id: "existing".to_string(),
            name: "Existing".to_string(),
            manager_name: "John".to_string(),
            team_name: String::new(),
            names_known: false,
            db_filename: "existing.db".to_string(),
            checksum: "abc".to_string(),
            created_at: "2026-01-01".to_string(),
            last_played_at: "2026-01-01".to_string(),
            copied_from_played_at: String::new(),
        });
        write_index(&index_path, &index).unwrap();

        let (loaded, validations) = load_or_rebuild_index(&index_path, &saves_dir).unwrap();
        assert_eq!(loaded.saves.len(), 1);
        assert_eq!(loaded.saves[0].id, "existing");
        assert!(validations.is_empty()); // No rebuild needed
    }

    #[test]
    fn test_load_or_rebuild_rebuilds_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let index_path = dir.path().join("save_index.json");
        let saves_dir = dir.path().join("saves");
        fs::create_dir(&saves_dir).unwrap();

        // Create a valid DB
        let db_path = saves_dir.join("my-save.db");
        let db = GameDatabase::open(&db_path).unwrap();
        upsert_meta(
            db.conn(),
            &GameMeta {
                save_id: "my-save".to_string(),
                save_name: "My Career".to_string(),
                manager_id: "mgr-001".to_string(),
                start_date: "2026-07-01".to_string(),
                game_date: "2026-08-01".to_string(),
                created_at: "2026-01-01".to_string(),
                last_played_at: "2026-01-02".to_string(),
                vacant_team_days_json: "{}".to_string(),
                world_history_json: "{}".to_string(),
                available_staff_market_last_activity_date: None,
                save_format_version: 2,
                world_format_version: 2,
                app_version: String::new(),
                source_world_id: String::new(),
                source_world_kind: String::new(),
                followed_region_ids_json: "[]".to_string(),
                followed_competition_ids_json: "[]".to_string(),
                extra_translations_json: "{}".to_string(),
                package_lockfile_json: "[]".to_string(),
                emitted_events_json: "[]".to_string(),
                seed: 0,
                legacy_world_cup_draw: false,
                legacy_tactics_imported: false,
                gate_settled_from: None,
                last_season_rollover_on: None,
                days_since_last_job_offer: None,
                board_json: "{}".to_string(),
                last_season_rollover_journal_len: None,
                world_year_json: "{}".to_string(),
            },
        )
        .unwrap();
        drop(db);

        let (loaded, validations) = load_or_rebuild_index(&index_path, &saves_dir).unwrap();
        assert_eq!(loaded.saves.len(), 1);
        assert_eq!(loaded.saves[0].id, "my-save");
        assert_eq!(validations.len(), 1);

        // Index file should now exist
        assert!(index_path.exists());
    }
}
