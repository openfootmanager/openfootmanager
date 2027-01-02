use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::save_index::{
    IndexWrite, SaveEntry, SaveIndex, ScratchFolder, check_unread_files_again,
    keep_writes_made_since, load_index, load_or_rebuild_index_using, rebuild_index_using,
    rebuild_matching, write_index,
};

pub const SAVE_INDEX_WRITE_ERROR: &str = "be.error.saveIndex.writeFailed";

pub struct SaveIndexManager {
    saves_dir: PathBuf,
    index_path: PathBuf,
    index: SaveIndex,
    index_needs_rebuild: bool,
    /// A reason for this listing only. Both kinds of file stay in the same retry list.
    uncompared: Vec<String>,
    /// Where a rebuild makes the copies it checks (see [`rebuild_index_using`]).
    scratch: ScratchFolder,
    /// The lock a copy from the other build holds while it writes the index, when this folder
    /// has one (see [`try_lock_import`]).
    import_lock: Option<PathBuf>,
}

/// What [`SaveIndexManager::update_on_disk`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum IndexUpdate {
    Written,
    Unchanged,
    /// Another window or process holds the import lock; nothing was read or written.
    Busy,
}

/// Take the lock a copy from the other build holds while it changes the saves folder and its
/// index, without waiting: `None` while another window or process holds it. A listing takes
/// this lock before retrying unread files so it cannot adopt a copy still in progress.
pub fn try_lock_import(lock_path: &Path) -> std::io::Result<Option<std::fs::File>> {
    if let Some(folder) = lock_path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path)?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(error)) => Err(error),
    }
}

impl SaveIndexManager {
    pub fn init(saves_dir: &Path) -> Result<Self, String> {
        let index_path = saves_dir.join("save_index.json");
        let (index, index_needs_rebuild) = match load_index(&index_path)? {
            Some(index) => (index, false),
            None => (SaveIndex::new(), true),
        };

        Ok(Self {
            saves_dir: saves_dir.to_path_buf(),
            index_path,
            index,
            index_needs_rebuild,
            uncompared: Vec::new(),
            scratch: tempfile::tempdir,
            import_lock: None,
        })
    }

    /// Keep retries out of a copy or delete in progress.
    pub fn guard_writes_with(&mut self, lock_path: PathBuf) {
        self.import_lock = Some(lock_path);
    }

    pub fn ensure_loaded(&mut self) -> Result<(), String> {
        if !self.index_needs_rebuild {
            return Ok(());
        }

        let (index, _) =
            load_or_rebuild_index_using(&self.index_path, &self.saves_dir, self.scratch)?;
        self.index = index;
        self.index_needs_rebuild = false;
        Ok(())
    }

    /// Forget what is in memory and read the index again from disk (or rebuild it): another
    /// process may have written it since this one loaded it.
    pub fn reload(&mut self) -> Result<(), String> {
        let (index, index_needs_rebuild) = match load_index(&self.index_path)? {
            Some(index) => (index, false),
            None => (SaveIndex::new(), true),
        };
        self.index = index;
        self.index_needs_rebuild = index_needs_rebuild;
        self.ensure_loaded()
    }

    /// The index as it is on disk now, or, when there is none, as a rebuild from the files would
    /// make it, without writing it or changing what is in memory.
    pub fn read_on_disk(&self) -> Result<SaveIndex, String> {
        match load_index(&self.index_path)? {
            Some(index) => Ok(index),
            None => rebuild_index_using(&self.saves_dir, self.scratch).map(|(index, _)| index),
        }
    }

    pub fn list_saves(&self) -> &[SaveEntry] {
        &self.index.saves
    }

    /// The save files the index records as not read just now (see `SaveIndex::unread_files`).
    pub fn unread_files(&self) -> &[String] {
        &self.index.unread_files
    }

    pub(crate) fn uncompared_files(&self) -> Vec<String> {
        self.unread_files()
            .iter()
            .filter(|name| self.uncompared.contains(name))
            .cloned()
            .collect()
    }

    /// A listing can find files an older build forgot when it wrote the index.
    /// Ordinary saves never scan for these or wait for the import lock.
    pub fn retry_unread(&mut self) -> Result<(), String> {
        // What an earlier listing could read says nothing of this one.
        self.uncompared.clear();
        // A comparison depends on an entry another window may have removed, and a manager without a
        // club may have found one there.
        if !self.index_needs_rebuild
            && (self.index.has_other_copies() || self.index.lists_a_clubless_manager())
            && let Ok(index) = load_index(&self.index_path)
        {
            match index {
                Some(current) => self.index = current,
                None => self.index_needs_rebuild = true,
            }
        }
        if self.index_needs_rebuild {
            // Another window may have published an index since startup. Only an
            // actual rebuild has already examined all the files.
            if let Some(index) = load_index(&self.index_path)? {
                self.index = index;
                self.index_needs_rebuild = false;
            } else {
                let _import = match self.import_lock.as_deref().map(try_lock_import) {
                    Some(Ok(None)) => {
                        // The import owns any second career it may just have published.
                        // Keep index_needs_rebuild set so the next visit tries again.
                        let (local, _) = rebuild_matching(&self.saves_dir, self.scratch, |name| {
                            !crate::save_copy::is_second_career_filename(name)
                        })?;
                        self.index = local;
                        return Ok(());
                    }
                    Some(Ok(lock)) => lock,
                    Some(Err(error)) => {
                        // The importer cannot run on a system without file locks.
                        log::warn!("[save_index] cannot lock for rebuild ({error})");
                        None
                    }
                    None => None,
                };
                return self.ensure_loaded();
            }
        }
        let names = self.index.files_to_check(&self.saves_dir);
        if names.is_empty() && self.index.unread_files.is_empty() {
            return Ok(());
        }
        let (saves_dir, scratch) = (self.saves_dir.clone(), self.scratch);
        // Trying them again is optional: while the index stays loaded, its careers are listed even
        // when the retry cannot take the lock or write (#1640).
        let mut uncompared = Vec::new();
        let result = self.update_with_checks(|index, loadable| {
            let added = index.queue_unlisted(&saves_dir, names);
            let changed = check_unread_files_again(index, &saves_dir, scratch, loadable);
            // A pending file with a loadability verdict was read. Only the comparison failed.
            uncompared = index
                .unread_files
                .iter()
                .filter(|name| loadable.contains_key(*name))
                .cloned()
                .collect();
            changed || added
        });
        self.uncompared = uncompared;
        match result {
            Ok(IndexUpdate::Busy) => log::info!(
                "[save_index] a copy from the other build holds the saves; unread saves are tried \
                 at the next listing"
            ),
            Ok(IndexUpdate::Written | IndexUpdate::Unchanged) => {}
            // A reload that found no index has emptied this window's copy; listing it would
            // answer "no saves".
            Err(error) if self.index_needs_rebuild => return Err(error),
            Err(error) => log::warn!(
                "[save_index] unread saves could not be tried again ({error}); they are tried at \
                 the next listing"
            ),
        }
        Ok(())
    }

    /// Change the index as it is on disk now, and write it back when `change` says it changed.
    /// From a fresh read, under the import lock when this folder has one: this window's copy of
    /// the index can be older than another window's write, and writing it would drop what that
    /// window wrote (#1640). `Busy`, changing nothing, while another holds the lock.
    pub fn update_on_disk(
        &mut self,
        change: impl FnOnce(&mut SaveIndex) -> bool,
    ) -> Result<IndexUpdate, String> {
        self.update_with_checks(|index, _| change(index))
    }

    fn update_with_checks(
        &mut self,
        change: impl FnOnce(&mut SaveIndex, &mut HashMap<String, bool>) -> bool,
    ) -> Result<IndexUpdate, String> {
        let _lock = match &self.import_lock {
            None => None,
            Some(lock_path) => match try_lock_import(lock_path) {
                Ok(Some(lock)) => Some(lock),
                Ok(None) => return Ok(IndexUpdate::Busy),
                Err(_) => return Err(SAVE_INDEX_WRITE_ERROR.to_string()),
            },
        };
        self.reload()?;
        let mut index = self.index.clone();
        let mut loadable = HashMap::new();
        if !change(&mut index, &mut loadable) || index == self.index {
            return Ok(IndexUpdate::Unchanged);
        }
        // Copying the files can take seconds. Only the final merge competes with saves.
        let disk = self.read_for_write()?;
        keep_writes_made_since(
            &self.index,
            &disk.index,
            &mut index,
            &self.saves_dir,
            &loadable,
        );
        write_index(&self.index_path, &index)?;
        self.index = index;
        Ok(IndexUpdate::Written)
    }

    pub fn find(&self, save_id: &str) -> Option<&SaveEntry> {
        self.index.find(save_id)
    }

    pub fn record_new_save(&mut self, entry: SaveEntry) -> Result<(), String> {
        if self.record_if_absent(entry, false)? {
            Ok(())
        } else {
            Err(SAVE_INDEX_WRITE_ERROR.to_string())
        }
    }

    /// Pass true only when a copy just filled an absent destination without
    /// replacing a file and the old index still listed that destination.
    pub(crate) fn record_if_absent(
        &mut self,
        entry: SaveEntry,
        destination_was_listed: bool,
    ) -> Result<bool, String> {
        let mut disk = self.read_for_write()?;
        if let Some(listed) = disk.index.find(&entry.id) {
            let same_file = listed.db_filename == entry.db_filename;
            // A fresh copy can replace a missing file whose old entry survived a delete.
            // Only replace that exact entry, never a save published since the copy began.
            let stale = destination_was_listed && self.find(&entry.id) == Some(listed);
            if !same_file || !(disk.was_rebuilt() || stale) {
                self.index = disk.index;
                self.index_needs_rebuild = false;
                return Ok(same_file);
            }
            // Only the caller knows the new file's copy origin.
            disk.index.remove(&entry.id);
        }
        disk.index.add(entry);
        // On failure the caller may remove a new file or keep an earlier copy. Neither
        // the new entry nor the removal of an unread name can be published in memory yet.
        write_index(&self.index_path, &disk.index)?;
        self.index = disk.index;
        self.index_needs_rebuild = false;
        Ok(true)
    }

    pub fn update_save(&mut self, entry: SaveEntry) -> Result<(), String> {
        self.record_progress(entry, false)
    }

    /// Only a committed game can put a deleted career back. A stats or metadata update
    /// alone cannot make a playable file.
    pub(crate) fn record_saved_game(&mut self, entry: SaveEntry) -> Result<(), String> {
        self.record_progress(entry, true)
    }

    fn record_progress(&mut self, mut entry: SaveEntry, full_game: bool) -> Result<(), String> {
        let mut disk = self.read_for_write()?;
        if let Some(previous) = self.find(&entry.id)
            && previous.db_filename == entry.db_filename
        {
            entry
                .copied_from_played_at
                .clone_from(&previous.copied_from_played_at);
        }
        match disk.index.find(&entry.id) {
            Some(listed) if listed.db_filename != entry.db_filename => {
                disk.index.list_latest(&entry, &self.saves_dir, true);
            }
            Some(listed) => {
                if self.find(&entry.id) != Some(listed) && listed.play_time() > entry.play_time() {
                    self.index = disk.index;
                    self.index_needs_rebuild = false;
                    return Ok(());
                }
                if !full_game && self.find(&entry.id) != Some(listed) {
                    // A stats-only write carries the names this window last saw.
                    entry.name.clone_from(&listed.name);
                    entry.manager_name.clone_from(&listed.manager_name);
                    entry.team_name.clone_from(&listed.team_name);
                    entry.names_known = listed.names_known;
                }
                if disk.was_rebuilt() {
                    disk.index.replace(&entry);
                } else {
                    disk.index.update(&entry);
                }
            }
            None if full_game && entry.names_a_save_in(&self.saves_dir) => {
                disk.index.add(entry);
            }
            None => return Err(SAVE_INDEX_WRITE_ERROR.to_string()),
        }
        self.publish(disk)
    }

    pub(crate) fn backfill_names(&mut self, before: &SaveEntry) -> Result<(), String> {
        let Some((manager_name, team_name)) = crate::save_index::names_read_without_writing(
            &self.saves_dir,
            &before.db_filename,
            self.scratch,
        ) else {
            return Ok(());
        };
        let mut named = before.clone();
        named.team_name = team_name;
        named.names_known = true;
        if named.manager_name.is_empty() {
            named.manager_name = manager_name;
        }
        // The listing can still show the names if the index becomes unreadable.
        if self.find(&before.id) == Some(before) {
            self.index.update(&named);
        }
        if self.index_needs_rebuild {
            return Ok(());
        }
        let mut disk = self.read_for_write()?;
        // A save or retry since the lookup supersedes names read from the old file.
        if disk.index.find(&before.id) != Some(before) {
            self.index = disk.index;
            return Ok(());
        }
        disk.index.update(&named);
        self.publish(disk)
    }

    pub fn remove_save(&mut self, save_id: &str) -> Result<bool, String> {
        let mut disk = self.read_for_write()?;
        // The caller removed the file it knew. A retry may now list a different file.
        let removed = self
            .find(save_id)
            .zip(disk.index.find(save_id))
            .is_some_and(|(old, now)| {
                old.db_filename == now.db_filename
                    && (old == now || !now.names_a_save_in(&self.saves_dir))
            })
            && disk.index.forget_deleted_career(save_id);
        self.publish(disk)?;
        Ok(removed)
    }

    fn read_for_write(&self) -> Result<IndexWrite, String> {
        IndexWrite::read(&self.index_path, &self.saves_dir, self.scratch)
            .map_err(|_| SAVE_INDEX_WRITE_ERROR.to_string())
    }

    fn publish(&mut self, disk: IndexWrite) -> Result<(), String> {
        // Unlike creation, a save or deletion has already changed the file even if the
        // index write fails. Keep that change visible in this window.
        let result = write_index(&self.index_path, &disk.index);
        self.index = disk.index;
        self.index_needs_rebuild = false;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry() -> SaveEntry {
        SaveEntry {
            id: "save-1".to_string(),
            name: "Career".to_string(),
            manager_name: "John Smith".to_string(),
            team_name: "London FC".to_string(),
            names_known: true,
            db_filename: "save-1.db".to_string(),
            checksum: "checksum".to_string(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            last_played_at: "2026-01-02T00:00:00Z".to_string(),
            copied_from_played_at: String::new(),
        }
    }

    /// Given an index that cannot be written (its folder's place is taken by a file),
    /// when a new save is recorded,
    /// then the write error comes back and the save is not listed in memory either, so a later
    /// successful write cannot persist an entry whose file the caller has already removed.
    #[test]
    fn a_new_save_whose_index_write_fails_is_not_listed() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut manager = SaveIndexManager::init(&saves_dir).unwrap();
        std::fs::write(&saves_dir, b"a file where the folder should be").unwrap();

        let result = manager.record_new_save(sample_entry());

        assert_eq!(result.unwrap_err(), SAVE_INDEX_WRITE_ERROR);
        assert!(manager.list_saves().is_empty());
        assert!(manager.find("save-1").is_none());
    }

    /// Given a file an earlier copy from the other build left in the folder, which a listing named
    ///      as not read, and an index that cannot be written
    /// When that file is recorded as a save and the write fails
    /// Then it is still named, in memory: the caller keeps a file an earlier attempt left, and the
    ///      next successful write would otherwise leave it neither listed nor named (#1640)
    #[test]
    fn a_save_whose_index_write_fails_is_still_named_as_unread() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut manager = SaveIndexManager::init(&saves_dir).unwrap();
        manager.index.unread_files = vec!["save-1.db".to_string()];
        std::fs::write(&saves_dir, b"a file where the folder should be").unwrap();

        let result = manager.record_new_save(sample_entry());

        assert_eq!(result.unwrap_err(), SAVE_INDEX_WRITE_ERROR);
        assert_eq!(manager.unread_files(), ["save-1.db"]);
        assert!(manager.list_saves().is_empty());
    }

    use crate::save_index::load_index;
    use crate::save_manager::SaveManager;

    /// The v0.2.0 save committed as a fixture: schema 26.
    const V020_SAVE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/v0.2.0-save/saves/9b783b8b-aaf6-4d49-af7d-9f89a13ab4d4.db"
    );

    /// Careers saved under `names`, one file each, and no index beside them: where a rebuild
    /// starts. Returns their files, in the order of `names`.
    fn careers_and_no_index(saves_dir: &Path, names: &[&str]) -> Vec<PathBuf> {
        let mut saves = SaveManager::init(saves_dir).unwrap();
        let files = names
            .iter()
            .map(|name| {
                let id = saves
                    .create_save(&crate::save_copy::tests::career(), name)
                    .unwrap();
                saves_dir.join(format!("{id}.db"))
            })
            .collect();
        std::fs::remove_file(saves_dir.join("save_index.json")).unwrap();
        files
    }

    fn a_career_and_no_index(saves_dir: &Path) -> PathBuf {
        careers_and_no_index(saves_dir, &["Kept Career"]).remove(0)
    }

    fn file_name(path: &Path) -> String {
        path.file_name().unwrap().to_str().unwrap().to_string()
    }

    /// Makes `save` unreadable for now, whoever runs the test (root included): a folder stands
    /// where its journal goes, so it cannot be told whether a write was cut short.
    fn block_reading(save: &Path) {
        std::fs::create_dir(crate::save_copy::sidecar(save, "-journal")).unwrap();
    }

    fn unblock_reading(save: &Path) {
        std::fs::remove_dir(crate::save_copy::sidecar(save, "-journal")).unwrap();
    }

    fn listed_names(manager: &SaveIndexManager) -> Vec<String> {
        manager
            .list_saves()
            .iter()
            .map(|entry| entry.name.clone())
            .collect()
    }

    fn sorted_names(saves: Vec<SaveEntry>) -> Vec<String> {
        let mut names: Vec<_> = saves.into_iter().map(|entry| entry.name).collect();
        names.sort();
        names
    }

    /// The index as written on disk, read back by a fresh reader.
    fn index_on_disk(saves_dir: &Path) -> SaveIndex {
        load_index(&saves_dir.join("save_index.json"))
            .unwrap()
            .expect("an index on disk")
    }

    fn old_index(folder: &Path) {
        std::fs::write(
            folder.join("save_index.json"),
            r#"{"version":1,"saves":[]}"#,
        )
        .unwrap();
    }

    /// Given a career an older index forgot, when Load Game opens, then its entry returns
    /// and the original v0.2.0 file stays byte for byte the same.
    #[test]
    fn listing_recovers_an_unnamed_career_without_upgrading_it() {
        let (dir, path) = crate::v020_saves::v020_saves();
        old_index(dir.path());
        let before = std::fs::read(&path).unwrap();

        let saves = SaveManager::init(dir.path()).unwrap().load_saves().unwrap();

        assert_eq!(saves.len(), 1);
        assert_eq!(saves[0].id, crate::v020_saves::SAVE_ID);
        assert_eq!(index_on_disk(dir.path()).saves, saves);
        assert!(std::fs::read(path).unwrap() == before);
        assert!(!dir.path().join("before-upgrade").exists());
    }

    /// Given a blocked database the index missed, when listed and then unblocked,
    /// then its name survives a restart and the next listing recovers it.
    #[test]
    fn an_unnamed_busy_file_is_named_and_retried() {
        let (dir, path) = crate::v020_saves::v020_saves();
        old_index(dir.path());
        block_reading(&path);
        let mut first = SaveManager::init(dir.path()).unwrap();

        assert!(first.load_saves().unwrap().is_empty());
        assert_eq!(first.unread_save_files(), [file_name(&path)]);
        assert_eq!(index_on_disk(dir.path()).unread_files, [file_name(&path)]);
        unblock_reading(&path);

        let mut next = SaveManager::init(dir.path()).unwrap();
        assert_eq!(next.load_saves().unwrap()[0].id, crate::v020_saves::SAVE_ID);
        assert!(index_on_disk(dir.path()).unread_files.is_empty());
    }

    /// Given a window that remembers an unread file, when an older build forgets it
    /// and the file becomes readable, then that window recovers it on the first visit.
    #[test]
    fn a_cached_unread_name_survives_an_older_writer() {
        let (dir, path) = crate::v020_saves::v020_saves();
        let mut index = SaveIndex::new();
        index.unread_files.push(file_name(&path));
        write_index(&dir.path().join("save_index.json"), &index).unwrap();
        let mut window = SaveManager::init(dir.path()).unwrap();
        old_index(dir.path());

        let saves = window.load_saves().unwrap();

        assert_eq!(saves[0].id, crate::v020_saves::SAVE_ID);
        assert_eq!(index_on_disk(dir.path()).saves, saves);
    }

    /// Given a stale window that still lists a file an older writer dropped, when a
    /// new database prompts a fresh read, then the first career stays visible too.
    #[test]
    fn discovering_a_file_keeps_a_career_an_older_index_forgot() {
        let (dir, _) = crate::v020_saves::v020_saves();
        let mut window = SaveManager::init(dir.path()).unwrap();
        unrelated_database(dir.path());

        let saves = window.load_saves().unwrap();

        assert_eq!(saves[0].id, crate::v020_saves::SAVE_ID);
        assert_eq!(index_on_disk(dir.path()).saves, saves);
    }

    /// Given no index and an import still publishing, when listing, then the menu
    /// shows ordinary careers without publishing or adopting the import until the next visit.
    #[test]
    fn a_busy_first_listing_shows_local_careers_without_publishing_the_import() {
        let (dir, career) = crate::v020_saves::v020_saves();
        let second = "12345678-1234-8234-9234-123456789abc";
        let importing = dir.path().join(format!("{second}.db"));
        std::fs::copy(career, &importing).unwrap();
        rusqlite::Connection::open(importing)
            .unwrap()
            .execute("UPDATE game_meta SET save_id = ?1", [second])
            .unwrap();
        let index = dir.path().join("save_index.json");
        std::fs::remove_file(&index).unwrap();
        let lock = dir.path().join("import.lock");
        let held = try_lock_import(&lock).unwrap().unwrap();
        let mut window = SaveManager::init(dir.path()).unwrap();
        window.guard_index_writes_with(lock);

        let local = window.load_saves().unwrap();
        assert_eq!(local.len(), 1);
        assert_eq!(local[0].id, crate::v020_saves::SAVE_ID);
        assert!(!index.exists());
        drop(held);

        let both = window.load_saves().unwrap();
        assert_eq!(both.len(), 2);
        let disk = index_on_disk(dir.path());
        assert_eq!(disk.saves, both);
        assert!(disk.find(second).is_some());
    }

    thread_local! {
        static CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    fn counted_scratch() -> std::io::Result<tempfile::TempDir> {
        CHECKS.set(CHECKS.get() + 1);
        tempfile::tempdir()
    }

    impl SaveIndexManager {
        pub(crate) fn start_counting_checks(&mut self) {
            self.scratch = counted_scratch;
            CHECKS.set(0);
        }

        pub(crate) fn checks() -> usize {
            CHECKS.get()
        }
    }

    fn checks_on_listing(folder: &Path) -> usize {
        let mut manager = SaveIndexManager::init(folder).unwrap();
        manager.start_counting_checks();
        manager.retry_unread().unwrap();
        SaveIndexManager::checks()
    }

    fn career_with_backup() -> (tempfile::TempDir, PathBuf) {
        let (dir, career) = crate::v020_saves::v020_saves();
        let backup = dir.path().join("backup.db");
        std::fs::copy(&career, &backup).unwrap();
        played_at(&backup, "2000-01-01T00:00:00Z");
        (dir, career)
    }

    /// Given an older backup, when three windows list the career, then only the first
    /// compares the files and later listings do not even open the import lock.
    #[test]
    fn an_older_backup_is_compared_only_once() {
        let (dir, career) = career_with_backup();
        assert_eq!(checks_on_listing(dir.path()), 2);
        let lock = dir.path().join("import.lock");
        let mut window = SaveIndexManager::init(dir.path()).unwrap();
        window.guard_writes_with(lock.clone());
        window.scratch = counted_scratch;
        CHECKS.set(0);
        window.retry_unread().unwrap();
        assert_eq!(CHECKS.get(), 0);
        assert!(!lock.exists());
        assert_eq!(checks_on_listing(dir.path()), 0);
        assert_eq!(
            index_on_disk(dir.path()).saves[0].db_filename,
            file_name(&career)
        );
    }

    /// Given two copies but no index, when three listings start with a rebuild,
    /// then even the file that lost the comparison is examined only once.
    #[test]
    fn rebuilding_remembers_the_older_copy() {
        let (dir, career) = career_with_backup();
        std::fs::remove_file(dir.path().join("save_index.json")).unwrap();
        assert_eq!(checks_on_listing(dir.path()), 2);
        assert_eq!(checks_on_listing(dir.path()), 0);
        assert_eq!(checks_on_listing(dir.path()), 0);
        assert_eq!(
            index_on_disk(dir.path()).saves[0].db_filename,
            file_name(&career)
        );
    }

    /// Given a known backup, when the listed file vanishes before the second visit,
    /// then that visit recovers the backup and the third needs no checks.
    #[test]
    fn a_missing_file_brings_its_backup_back() {
        let (dir, career) = career_with_backup();
        assert_eq!(checks_on_listing(dir.path()), 2);
        std::fs::remove_file(career).unwrap();
        assert_eq!(checks_on_listing(dir.path()), 1);
        assert_eq!(checks_on_listing(dir.path()), 0);
        assert_eq!(index_on_disk(dir.path()).saves[0].db_filename, "backup.db");
    }

    /// Given a known backup, when the player deletes the career from the menu,
    /// then two more visits leave the backup intact and out of the list.
    #[test]
    fn deleting_a_career_does_not_restore_its_unchanged_backup() {
        let (dir, career) = career_with_backup();
        let backup = dir.path().join("backup.db");
        let before = std::fs::read(&backup).unwrap();
        assert_eq!(checks_on_listing(dir.path()), 2);
        assert!(
            SaveManager::init(dir.path())
                .unwrap()
                .delete_save(crate::v020_saves::SAVE_ID)
                .unwrap()
        );
        assert!(!career.exists());
        assert_eq!(checks_on_listing(dir.path()), 0);
        assert_eq!(checks_on_listing(dir.path()), 0);
        assert!(index_on_disk(dir.path()).saves.is_empty());
        assert!(std::fs::read(backup).unwrap() == before);
    }

    /// A known backup that could not be read when it had to be compared again.
    fn unread_known_backup() -> (tempfile::TempDir, PathBuf) {
        let (dir, career) = career_with_backup();
        let backup = dir.path().join("backup.db");
        assert_eq!(checks_on_listing(dir.path()), 2);
        played_at(&career, "2099-01-01T00:00:00Z");
        block_reading(&backup);
        assert_eq!(checks_on_listing(dir.path()), 1);
        assert_eq!(index_on_disk(dir.path()).unread_files, ["backup.db"]);
        (dir, backup)
    }

    fn delete_the_career(folder: &Path) {
        assert!(
            SaveManager::init(folder)
                .unwrap()
                .delete_save(crate::v020_saves::SAVE_ID)
                .unwrap()
        );
    }

    /// Given a known backup that cannot be read just now, when the player deletes the career
    /// and the backup can be read again, then the deleted career stays out of the list.
    #[test]
    fn deleting_a_career_does_not_restore_a_backup_that_was_unreadable() {
        let (dir, backup) = unread_known_backup();
        delete_the_career(dir.path());
        assert!(index_on_disk(dir.path()).unread_files.is_empty());
        unblock_reading(&backup);

        assert_eq!(checks_on_listing(dir.path()), 0);

        assert!(index_on_disk(dir.path()).saves.is_empty());
        assert!(backup.exists());
    }

    /// Given the same deletion, when a listing finds the backup still unreadable and the next
    /// one can read it, then the deleted career stays out of the list and nothing is unread.
    #[test]
    fn a_listing_between_the_deletion_and_the_recovery_changes_nothing() {
        let (dir, backup) = unread_known_backup();
        delete_the_career(dir.path());
        assert_eq!(checks_on_listing(dir.path()), 1);
        assert_eq!(index_on_disk(dir.path()).unread_files, ["backup.db"]);
        unblock_reading(&backup);

        assert_eq!(checks_on_listing(dir.path()), 0);

        let disk = index_on_disk(dir.path());
        assert!(disk.saves.is_empty());
        assert!(disk.unread_files.is_empty());
    }

    /// Given a listing that read the index before a menu deletion, when its retry
    /// writes afterwards, then the player's unchanged backup stays out of the menu.
    #[test]
    fn a_retry_cannot_undo_the_deletion_of_a_career_with_a_backup() {
        let (dir, _) = career_with_backup();
        assert_eq!(checks_on_listing(dir.path()), 2);
        let mut retry = SaveIndexManager::init(dir.path()).unwrap();
        let mut player = SaveManager::init(dir.path()).unwrap();
        retry
            .update_on_disk(|index| {
                assert!(player.delete_save(crate::v020_saves::SAVE_ID).unwrap());
                index.unread_files.push("gone.db".into());
                true
            })
            .unwrap();

        assert_eq!(checks_on_listing(dir.path()), 0);
        assert!(index_on_disk(dir.path()).saves.is_empty());
    }

    /// Given the same race while the backup cannot be read, when the backup recovers,
    /// then the deleted career stays out of the menu.
    #[test]
    fn a_retry_cannot_undo_a_deletion_while_the_backup_is_unreadable() {
        let (dir, backup) = unread_known_backup();
        let mut retry = SaveIndexManager::init(dir.path()).unwrap();
        retry
            .update_on_disk(|index| {
                delete_the_career(dir.path());
                index.unread_files.push("gone.db".into());
                true
            })
            .unwrap();
        unblock_reading(&backup);

        assert_eq!(checks_on_listing(dir.path()), 0);
        assert!(index_on_disk(dir.path()).saves.is_empty());
    }

    /// Given the same race, when the player goes on playing the backup before it recovers,
    /// then the new play is listed.
    #[test]
    fn a_deletion_during_a_retry_never_hides_new_play_in_an_unreadable_backup() {
        let (dir, backup) = unread_known_backup();
        let mut retry = SaveIndexManager::init(dir.path()).unwrap();
        retry
            .update_on_disk(|index| {
                delete_the_career(dir.path());
                index.unread_files.push("gone.db".into());
                true
            })
            .unwrap();
        unblock_reading(&backup);
        played_at(&backup, "2099-01-01T00:00:00Z");

        checks_on_listing(dir.path());

        assert_eq!(index_on_disk(dir.path()).saves[0].db_filename, "backup.db");
    }

    /// Given a previously compared pair, when another career replaces the listed file,
    /// then each career appears under its own name and ID.
    #[test]
    fn replacing_the_winner_with_a_different_career_keeps_both() {
        let (dir, career) = career_with_backup();
        assert_eq!(checks_on_listing(dir.path()), 2);
        rusqlite::Connection::open(&career)
            .unwrap()
            .execute("UPDATE game_meta SET save_id = 'other'", [])
            .unwrap();

        assert_eq!(checks_on_listing(dir.path()), 2);
        assert_eq!(checks_on_listing(dir.path()), 0);
        let disk = index_on_disk(dir.path());
        assert_eq!(disk.find("other").unwrap().db_filename, file_name(&career));
        assert_eq!(
            disk.find(crate::v020_saves::SAVE_ID).unwrap().db_filename,
            "backup.db"
        );
    }

    /// Given a third copy that beats the listed one, when the player deletes it,
    /// then neither of the earlier backups restores the career.
    #[test]
    fn deleting_the_latest_of_three_copies_keeps_both_backups_out() {
        let (dir, career) = career_with_backup();
        assert_eq!(checks_on_listing(dir.path()), 2);
        let latest = dir.path().join("latest.db");
        std::fs::copy(&career, &latest).unwrap();
        played_at(&latest, "2099-01-01T00:00:00Z");
        assert_eq!(checks_on_listing(dir.path()), 2);
        assert_eq!(index_on_disk(dir.path()).saves[0].db_filename, "latest.db");
        assert!(
            SaveManager::init(dir.path())
                .unwrap()
                .delete_save(crate::v020_saves::SAVE_ID)
                .unwrap()
        );

        assert_eq!(checks_on_listing(dir.path()), 0);
        assert!(index_on_disk(dir.path()).saves.is_empty());
        assert!(dir.path().join("backup.db").exists() && career.exists());
    }

    /// Given a known backup, when the player advances it beyond the listed career,
    /// then it wins on the next visit and the old winner is remembered.
    #[test]
    fn playing_a_backup_reopens_the_comparison() {
        let (dir, _) = career_with_backup();
        assert_eq!(checks_on_listing(dir.path()), 2);
        let backup = dir.path().join("backup.db");
        let modified = std::fs::metadata(&backup).unwrap().modified().unwrap();
        played_at(&backup, "2099-01-01T00:00:00Z");
        std::fs::File::options()
            .write(true)
            .open(backup)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        assert_eq!(checks_on_listing(dir.path()), 2);
        assert_eq!(checks_on_listing(dir.path()), 0);
        assert_eq!(index_on_disk(dir.path()).saves[0].db_filename, "backup.db");
    }

    /// Given a known backup, when its listed sibling becomes unreadable and recovers,
    /// then the backup fills in and the newer file is retried.
    #[test]
    fn a_backup_covers_an_unreadable_winner_until_it_recovers() {
        let (dir, career) = career_with_backup();
        assert_eq!(checks_on_listing(dir.path()), 2);
        block_reading(&career);
        assert_eq!(checks_on_listing(dir.path()), 2);
        let disk = index_on_disk(dir.path());
        assert_eq!(disk.saves[0].db_filename, "backup.db");
        assert_eq!(disk.unread_files, [file_name(&career)]);
        unblock_reading(&career);
        assert_eq!(checks_on_listing(dir.path()), 2);
        assert_eq!(
            index_on_disk(dir.path()).saves[0].db_filename,
            file_name(&career)
        );
    }

    /// Given a winner locked without changing its stamp, when the menu opens,
    /// then the backup covers it and the winner returns after the lock clears.
    #[test]
    fn a_lock_alone_can_make_the_backup_needed() {
        let (dir, career) = career_with_backup();
        assert_eq!(checks_on_listing(dir.path()), 2);
        let writer = rusqlite::Connection::open(&career).unwrap();
        writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
        assert_eq!(checks_on_listing(dir.path()), 2);
        assert_eq!(index_on_disk(dir.path()).saves[0].db_filename, "backup.db");
        writer.execute_batch("ROLLBACK").unwrap();

        assert_eq!(checks_on_listing(dir.path()), 2);
        assert_eq!(
            index_on_disk(dir.path()).saves[0].db_filename,
            file_name(&career)
        );
    }

    /// Given a window with a cached comparison, when another writer drops the listed
    /// entry but keeps that comparison, then the window rechecks both files once.
    #[test]
    fn a_missing_index_entry_reopens_the_comparison_in_an_existing_window() {
        let (dir, _) = career_with_backup();
        assert_eq!(checks_on_listing(dir.path()), 2);
        let mut window = SaveIndexManager::init(dir.path()).unwrap();
        window.scratch = counted_scratch;
        let mut disk = index_on_disk(dir.path());
        disk.saves.clear();
        write_index(&dir.path().join("save_index.json"), &disk).unwrap();

        CHECKS.set(0);
        window.retry_unread().unwrap();
        assert_eq!(CHECKS.get(), 2);
        assert_eq!(index_on_disk(dir.path()).saves.len(), 1);
        assert_eq!(checks_on_listing(dir.path()), 0);
    }

    /// Given an existing window that compared two files, when the whole index is lost,
    /// then it rebuilds once and remembers the comparison again.
    #[test]
    fn an_existing_window_rebuilds_a_lost_comparison_index() {
        let (dir, _) = career_with_backup();
        assert_eq!(checks_on_listing(dir.path()), 2);
        let mut window = SaveIndexManager::init(dir.path()).unwrap();
        window.scratch = counted_scratch;
        std::fs::remove_file(dir.path().join("save_index.json")).unwrap();

        CHECKS.set(0);
        window.retry_unread().unwrap();
        assert_eq!(CHECKS.get(), 2);
        assert_eq!(index_on_disk(dir.path()).saves.len(), 1);
        assert_eq!(checks_on_listing(dir.path()), 0);
    }

    /// Given a backup left on disk by a menu deletion, when the player saves new
    /// progress in it, then the next listing brings that progress back.
    #[test]
    fn a_menu_deletion_never_hides_new_play_in_a_backup() {
        let (dir, _) = career_with_backup();
        assert_eq!(checks_on_listing(dir.path()), 2);
        assert!(
            SaveManager::init(dir.path())
                .unwrap()
                .delete_save(crate::v020_saves::SAVE_ID)
                .unwrap()
        );
        played_at(&dir.path().join("backup.db"), "2099-01-01T00:00:00Z");

        assert_eq!(checks_on_listing(dir.path()), 1);
        assert_eq!(checks_on_listing(dir.path()), 0);
        assert_eq!(index_on_disk(dir.path()).saves[0].db_filename, "backup.db");
    }

    fn listed_files(folder: &Path, count: usize) -> SaveIndex {
        let mut index = SaveIndex::new();
        for n in 0..count {
            let name = format!("{n}.db");
            std::fs::write(folder.join(&name), b"already listed").unwrap();
            index.add(SaveEntry {
                id: n.to_string(),
                db_filename: name,
                ..sample_entry()
            });
        }
        index
    }

    /// Given thirty listed careers and a file that stays locked, when listed three times,
    /// then each visit attempts just the blocked file once.
    #[test]
    fn a_busy_file_costs_one_attempt_per_visit() {
        let (dir, career) = crate::v020_saves::v020_saves();
        let mut index = listed_files(dir.path(), 30);
        index.unread_files.push(file_name(&career));
        write_index(&dir.path().join("save_index.json"), &index).unwrap();
        let writer = rusqlite::Connection::open(&career).unwrap();
        writer.execute_batch("BEGIN EXCLUSIVE").unwrap();

        assert_eq!(checks_on_listing(dir.path()), 1);
        assert_eq!(checks_on_listing(dir.path()), 1);
        assert_eq!(checks_on_listing(dir.path()), 1);
        let disk = index_on_disk(dir.path());
        assert_eq!(disk.saves.len(), 30);
        assert_eq!(disk.unread_files, [file_name(&career)]);
    }

    fn newer_schema(path: &Path) {
        let ahead = crate::migrations::MIGRATION_COUNT + 1;
        rusqlite::Connection::open(path)
            .unwrap()
            .pragma_update(None, "user_version", i64::try_from(ahead).unwrap())
            .unwrap();
    }

    /// Given a newer schema, when three windows list saves, then only one examines it.
    #[test]
    fn a_newer_schema_is_checked_once_per_build_schema() {
        let (dir, career) = crate::v020_saves::v020_saves();
        old_index(dir.path());
        newer_schema(&career);
        assert_eq!(checks_on_listing(dir.path()), 1);
        assert_eq!(checks_on_listing(dir.path()), 0);
        assert_eq!(checks_on_listing(dir.path()), 0);
        let disk = index_on_disk(dir.path());
        assert!(disk.saves.is_empty());
        assert!(disk.unread_files.is_empty());
    }

    /// Given a refusal by an earlier schema, when this build lists the unchanged file,
    /// then it makes its own check once.
    #[test]
    fn a_schema_change_reopens_a_refused_file() {
        let (dir, career) = crate::v020_saves::v020_saves();
        old_index(dir.path());
        newer_schema(&career);
        assert_eq!(checks_on_listing(dir.path()), 1);
        let index = dir.path().join("save_index.json");
        let mut disk: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
        let schema = &mut disk["checked_files"][file_name(&career)][1]["Unsupported"]["schema"];
        assert_eq!(
            *schema,
            serde_json::json!(crate::migrations::MIGRATION_COUNT)
        );
        *schema = serde_json::json!(crate::migrations::MIGRATION_COUNT - 1);
        std::fs::write(index, serde_json::to_vec(&disk).unwrap()).unwrap();
        assert_eq!(checks_on_listing(dir.path()), 1);
        assert_eq!(checks_on_listing(dir.path()), 0);
    }

    /// Given a comparison made by a build with another save format but the same schema,
    /// when this build lists the unchanged files, then it compares them once for itself.
    #[test]
    fn a_save_format_change_reopens_the_comparison() {
        let supported = crate::repositories::meta_repo::CURRENT_SAVE_FORMAT_VERSION;
        for other_build in [supported - 1, supported + 1] {
            let (dir, _career) = career_with_backup();
            assert_eq!(checks_on_listing(dir.path()), 2);
            let index = dir.path().join("save_index.json");
            let mut disk: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&index).unwrap()).unwrap();
            let format = &mut disk["checked_files"]["backup.db"][1]["OtherCopy"]["save_format"];
            assert_eq!(*format, serde_json::json!(supported));
            *format = serde_json::json!(other_build);
            std::fs::write(index, serde_json::to_vec(&disk).unwrap()).unwrap();
            assert_eq!(checks_on_listing(dir.path()), 2, "format {other_build}");
            assert_eq!(checks_on_listing(dir.path()), 0, "format {other_build}");
        }
    }

    /// Given a listed career now beyond this build's schema, when it has a playable
    /// older copy, then the playable copy wins and the refusal is remembered.
    #[test]
    fn a_refused_winner_cannot_keep_a_playable_backup_out() {
        let (dir, career) = career_with_backup();
        assert_eq!(checks_on_listing(dir.path()), 2);
        newer_schema(&career);
        assert_eq!(checks_on_listing(dir.path()), 2);
        assert_eq!(checks_on_listing(dir.path()), 0);
        assert_eq!(index_on_disk(dir.path()).saves[0].db_filename, "backup.db");
    }

    /// Given two copies the build can identify but refuses to load, when listed,
    /// then neither is proof of a playable career beside the other.
    #[test]
    fn a_listed_but_unplayable_winner_does_not_settle_a_comparison() {
        let dir = tempfile::tempdir().unwrap();
        let career = a_career_and_no_index(dir.path());
        rusqlite::Connection::open(&career)
            .unwrap()
            .execute("UPDATE game_meta SET save_format_version = 99999", [])
            .unwrap();
        std::fs::copy(&career, dir.path().join("backup.db")).unwrap();
        assert_eq!(checks_on_listing(dir.path()), 2);
        assert_eq!(checks_on_listing(dir.path()), 2);
        assert_eq!(index_on_disk(dir.path()).saves.len(), 1);
    }

    /// Given two copies the build identifies but refuses to load, when the player deletes the
    /// career, then the copy left on disk stays out of the list and is not checked again.
    #[test]
    fn deleting_a_career_this_build_refuses_does_not_restore_its_copy() {
        let dir = tempfile::tempdir().unwrap();
        let career = a_career_and_no_index(dir.path());
        rusqlite::Connection::open(&career)
            .unwrap()
            .execute("UPDATE game_meta SET save_format_version = 99999", [])
            .unwrap();
        std::fs::copy(&career, dir.path().join("backup.db")).unwrap();
        assert_eq!(checks_on_listing(dir.path()), 2);
        let listed = index_on_disk(dir.path()).saves.remove(0);

        assert!(
            SaveManager::init(dir.path())
                .unwrap()
                .delete_save(&listed.id)
                .unwrap()
        );

        assert_eq!(checks_on_listing(dir.path()), 0);
        assert!(index_on_disk(dir.path()).saves.is_empty());
        assert!(!dir.path().join(&listed.db_filename).exists());
        assert_eq!(
            [&career, &dir.path().join("backup.db")]
                .iter()
                .filter(|file| file.exists())
                .count(),
            1
        );
    }

    /// Given a backup this build can list but refuses to load, when the playable
    /// winner disappears, then the menu names the remaining file even if it is older.
    #[test]
    fn a_missing_winner_cannot_beat_the_only_listable_copy() {
        let dir = tempfile::tempdir().unwrap();
        let career = a_career_and_no_index(dir.path());
        let backup = dir.path().join("backup.db");
        std::fs::copy(&career, &backup).unwrap();
        rusqlite::Connection::open(&backup)
            .unwrap()
            .execute("UPDATE game_meta SET save_format_version = 99999", [])
            .unwrap();
        played_at(&backup, "2000-01-01T00:00:00Z");
        assert_eq!(checks_on_listing(dir.path()), 2);
        std::fs::remove_file(career).unwrap();

        assert_eq!(checks_on_listing(dir.path()), 1);
        assert_eq!(checks_on_listing(dir.path()), 0);
        assert_eq!(index_on_disk(dir.path()).saves[0].db_filename, "backup.db");
    }

    fn unrelated_database(folder: &Path) -> PathBuf {
        old_index(folder);
        let path = folder.join("notes.db");
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE notes(text)")
            .unwrap();
        path
    }

    /// Given an unrelated database, when two windows list saves, then only the first checks it.
    #[test]
    fn an_unchanged_non_save_is_checked_once_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        unrelated_database(dir.path());

        assert_eq!(checks_on_listing(dir.path()), 1);
        assert_eq!(checks_on_listing(dir.path()), 0);
        assert!(index_on_disk(dir.path()).unread_files.is_empty());
    }

    /// Given an index whose checks hold a kind only a later build knows, when this build lists the
    /// saves, then every career is still listed and the file is checked again.
    #[test]
    fn an_unknown_kind_of_check_does_not_hide_the_careers() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy(V020_SAVE, dir.path().join("career.db")).unwrap();
        unrelated_database(dir.path());
        std::fs::remove_file(dir.path().join("save_index.json")).unwrap();
        checks_on_listing(dir.path());
        let index_path = dir.path().join("save_index.json");
        let written = std::fs::read_to_string(&index_path).unwrap();
        assert!(written.contains("\"NotASave\""), "{written}");
        std::fs::write(
            &index_path,
            written.replace("\"NotASave\"", "\"FromALaterBuild\""),
        )
        .unwrap();

        assert_eq!(checks_on_listing(dir.path()), 1);
        assert_eq!(index_on_disk(dir.path()).saves.len(), 1);
    }

    /// Given a non-save seen during a rebuild, when its timestamp alone changes,
    /// then it is checked again only after that change.
    #[test]
    fn a_time_change_alone_invalidates_the_rebuild_verdict() {
        let dir = tempfile::tempdir().unwrap();
        let path = unrelated_database(dir.path());
        std::fs::remove_file(dir.path().join("save_index.json")).unwrap();
        assert_eq!(checks_on_listing(dir.path()), 1);
        assert_eq!(checks_on_listing(dir.path()), 0);

        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000))
            .unwrap();

        assert_eq!(checks_on_listing(dir.path()), 1);
    }

    /// Given a non-save replaced by a career with the same timestamp, when listed,
    /// then the new size prompts recovery.
    #[test]
    fn a_size_change_alone_brings_a_career_into_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let path = unrelated_database(dir.path());
        assert_eq!(checks_on_listing(dir.path()), 1);
        let before = std::fs::metadata(&path).unwrap();
        assert_ne!(std::fs::copy(V020_SAVE, &path).unwrap(), before.len());
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(before.modified().unwrap())
            .unwrap();

        assert_eq!(checks_on_listing(dir.path()), 1);
        assert_eq!(index_on_disk(dir.path()).saves[0].db_filename, "notes.db");
    }

    /// Given a cached verdict dropped by an older writer, when listed twice more,
    /// then only one extra examination is needed.
    #[test]
    fn losing_the_cache_costs_one_more_check() {
        let dir = tempfile::tempdir().unwrap();
        unrelated_database(dir.path());
        assert_eq!(checks_on_listing(dir.path()), 1);
        old_index(dir.path());

        assert_eq!(checks_on_listing(dir.path()), 1);
        assert_eq!(checks_on_listing(dir.path()), 0);
    }

    /// Given kept copies and work files containing real career bytes, when listing,
    /// then only the new top-level database is examined.
    #[test]
    fn listing_ignores_kept_copies_and_work_files() {
        let dir = tempfile::tempdir().unwrap();
        old_index(dir.path());
        std::fs::create_dir_all(dir.path().join("before-upgrade/v26.1-2")).unwrap();
        for name in [
            "before-upgrade/v26.1-2/old.db",
            "old.db.snap-20261001-120000.000",
            "old.db-journal",
            "old.db-wal",
            "old.db-shm",
            "old.db-journal.leftover",
            "old.db-wal.id.leftover",
            "old.db.id.copying",
            "old.db.id.copying-journal",
            ".save_index.json.id.tmp",
            "old.db-shm.id.leftover",
            "real.db",
        ] {
            std::fs::copy(V020_SAVE, dir.path().join(name)).unwrap();
        }

        assert_eq!(checks_on_listing(dir.path()), 1);
        let disk = index_on_disk(dir.path());
        assert_eq!(disk.saves.len(), 1);
        assert_eq!(disk.saves[0].db_filename, "real.db");
        assert!(disk.unread_files.is_empty());
    }

    /// Given fifty entries with files, when listed, then no database is checked and
    /// no import lock is opened.
    #[test]
    fn a_complete_list_needs_no_database_checks_or_lock() {
        let dir = tempfile::tempdir().unwrap();
        let index = listed_files(dir.path(), 50);
        write_index(&dir.path().join("save_index.json"), &index).unwrap();
        let lock = dir.path().join("import.lock");
        let mut manager = SaveIndexManager::init(dir.path()).unwrap();
        manager.guard_writes_with(lock.clone());
        manager.scratch = counted_scratch;
        CHECKS.set(0);

        manager.retry_unread().unwrap();

        assert_eq!(CHECKS.get(), 0);
        assert!(!lock.exists());
        assert_eq!(manager.list_saves(), index.saves);
    }

    fn two_windows(saves_dir: &Path) -> (SaveManager, SaveManager, String) {
        let mut first = SaveManager::init(saves_dir).unwrap();
        let id = first
            .create_save(&crate::save_copy::tests::career(), "Alpha")
            .unwrap();
        let second = SaveManager::init(saves_dir).unwrap();
        (first, second, id)
    }

    /// Given two windows listing Alpha, when the second saves Alpha after the first creates
    /// Bravo, then both windows' changes are visible to a fresh reader.
    #[test]
    fn saving_keeps_a_career_created_in_another_window() {
        let dir = tempfile::tempdir().unwrap();
        let (mut first, mut second, id) = two_windows(dir.path());
        let mut game = crate::save_copy::tests::career();
        first.create_save(&game, "Bravo").unwrap();
        game.manager.first_name = "Bea".into();
        game.manager.refresh_display_name();

        second.save_game(&game, &id).unwrap();

        let disk = index_on_disk(dir.path());
        assert_eq!(disk.find(&id).unwrap().manager_name, "Bea Lovelace");
        assert_eq!(sorted_names(disk.saves), ["Alpha", "Bravo"]);
        assert_eq!(second.list_saves().len(), 2);
    }

    /// Given two windows listing Alpha, when each creates a career, then neither creation
    /// displaces the other on disk.
    #[test]
    fn creating_keeps_a_career_created_in_another_window() {
        let dir = tempfile::tempdir().unwrap();
        let (mut first, mut second, _) = two_windows(dir.path());
        let game = crate::save_copy::tests::career();
        first.create_save(&game, "Bravo").unwrap();

        second.create_save(&game, "Charlie").unwrap();

        assert_eq!(
            sorted_names(index_on_disk(dir.path()).saves),
            ["Alpha", "Bravo", "Charlie"]
        );
        assert_eq!(second.list_saves().len(), 3);
    }

    /// Given two windows listing Alpha, when the second deletes Alpha after the first creates
    /// Bravo, then only Bravo remains on disk.
    #[test]
    fn deleting_keeps_a_career_created_in_another_window() {
        let dir = tempfile::tempdir().unwrap();
        let (mut first, mut second, id) = two_windows(dir.path());
        first
            .create_save(&crate::save_copy::tests::career(), "Bravo")
            .unwrap();

        assert!(second.delete_save(&id).unwrap());

        assert_eq!(sorted_names(index_on_disk(dir.path()).saves), ["Bravo"]);
        assert_eq!(second.list_saves()[0].name, "Bravo");
    }

    /// Given a window opened before a copy's origin was recorded, when it saves that file,
    /// then the fresh index keeps the recorded origin even though saving supplies none.
    #[test]
    fn saving_a_copy_keeps_its_origin_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let (_, mut second, id) = two_windows(dir.path());
        let origin = "2020-01-02T03:04:05Z";
        let mut index = index_on_disk(dir.path());
        index.saves[0].copied_from_played_at = origin.into();
        write_index(&dir.path().join("save_index.json"), &index).unwrap();

        second
            .save_game(&crate::save_copy::tests::career(), &id)
            .unwrap();

        assert_eq!(
            index_on_disk(dir.path())
                .find(&id)
                .unwrap()
                .copied_from_played_at,
            origin
        );
    }

    /// Given two saves of the same file, when the earlier save reaches the index last,
    /// then the newer checksum and play time remain together.
    #[test]
    fn a_delayed_update_cannot_undo_a_later_save_of_the_same_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = SaveIndexManager::init(dir.path()).unwrap();
        first.record_new_save(sample_entry()).unwrap();
        let mut delayed = SaveIndexManager::init(dir.path()).unwrap();
        let mut newer = sample_entry();
        newer.checksum = "later".into();
        newer.last_played_at = "2026-01-04T00:00:00Z".into();
        first.update_save(newer.clone()).unwrap();
        let mut earlier = sample_entry();
        earlier.last_played_at = "2026-01-03T00:00:00Z".into();

        delayed.update_save(earlier).unwrap();

        assert_eq!(index_on_disk(dir.path()).saves, [newer]);
    }

    /// Given a copy replacing a missing file, when another window saves first,
    /// then the copy cannot replace the newer index entry.
    #[test]
    fn a_copy_replacing_a_missing_file_keeps_a_concurrent_save() {
        let dir = tempfile::tempdir().unwrap();
        let mut writer = SaveIndexManager::init(dir.path()).unwrap();
        writer.record_new_save(sample_entry()).unwrap();
        let mut copying = SaveIndexManager::init(dir.path()).unwrap();
        let mut newer = sample_entry();
        newer.last_played_at = "2026-02-15T10:00:00Z".into();
        newer.checksum = "new play".into();
        writer.update_save(newer.clone()).unwrap();
        let mut imported = sample_entry();
        imported.copied_from_played_at = "2026-01-20T18:00:00Z".into();

        assert!(copying.record_if_absent(imported, true).unwrap());

        assert_eq!(index_on_disk(dir.path()).saves, [newer]);
    }

    /// Given a delete that already removed the file, when another window saves it again
    /// before removal reaches the index, then the newly written file stays listed.
    #[test]
    fn a_delayed_removal_keeps_a_recreated_file() {
        let dir = tempfile::tempdir().unwrap();
        let (_, mut second, id) = two_windows(dir.path());
        let mut deleting = SaveIndexManager::init(dir.path()).unwrap();
        std::fs::remove_file(dir.path().join(format!("{id}.db"))).unwrap();
        let mut game = crate::save_copy::tests::career();
        game.manager.first_name = "Bea".into();
        game.manager.refresh_display_name();
        second.save_game(&game, &id).unwrap();

        deleting.remove_save(&id).unwrap();

        assert_eq!(
            index_on_disk(dir.path()).find(&id).unwrap().manager_name,
            "Bea Lovelace"
        );
    }

    /// Given a stale window missing the team name, when it fills the name after another
    /// window saves, then the new checksum, play time and manager survive.
    #[test]
    fn filling_a_name_cannot_undo_a_save_of_the_same_career() {
        let dir = tempfile::tempdir().unwrap();
        let (mut first, _, id) = two_windows(dir.path());
        let mut index = index_on_disk(dir.path());
        index.saves[0].team_name.clear();
        index.saves[0].names_known = false;
        write_index(&dir.path().join("save_index.json"), &index).unwrap();
        let mut second = SaveManager::init(dir.path()).unwrap();
        let mut game = crate::save_copy::tests::career();
        game.manager.first_name = "Bea".into();
        game.manager.refresh_display_name();
        first.save_game(&game, &id).unwrap();
        let saved = index_on_disk(dir.path());

        second.load_saves().unwrap();

        assert_eq!(index_on_disk(dir.path()).saves, saved.saves);
    }

    /// Given a window waiting to rebuild and another that has since published an index,
    /// when the first lists saves, then even index-only information survives.
    #[test]
    fn a_lazy_rebuild_keeps_an_index_published_since_startup() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveIndexManager::init(dir.path()).unwrap();
        let mut other = SaveIndexManager::init(dir.path()).unwrap();
        other.record_new_save(sample_entry()).unwrap();

        manager.ensure_loaded().unwrap();

        assert_eq!(index_on_disk(dir.path()).saves, [sample_entry()]);
        assert_eq!(manager.list_saves(), [sample_entry()]);
    }

    /// Given a second career and a lost index, when an older window saves the first,
    /// then the rebuild lists both files exactly once.
    #[test]
    fn saving_after_the_index_disappears_recovers_the_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let (mut first, mut second, id) = two_windows(dir.path());
        let game = crate::save_copy::tests::career();
        first.create_save(&game, "Bravo").unwrap();
        std::fs::remove_file(dir.path().join("save_index.json")).unwrap();

        second.save_game(&game, &id).unwrap();

        assert_eq!(
            sorted_names(index_on_disk(dir.path()).saves),
            ["Alpha", "Bravo"]
        );
    }

    /// Given a career deleted after this window loaded it, when only its metadata is
    /// updated, then the update fails and the deletion stands.
    #[test]
    fn an_index_update_cannot_restore_a_deleted_entry() {
        let dir = tempfile::tempdir().unwrap();
        let (mut first, _, id) = two_windows(dir.path());
        let mut other = SaveIndexManager::init(dir.path()).unwrap();
        let entry = other.find(&id).unwrap().clone();
        first.delete_save(&id).unwrap();

        assert_eq!(
            other.update_save(entry).unwrap_err(),
            SAVE_INDEX_WRITE_ERROR
        );
        assert!(index_on_disk(dir.path()).saves.is_empty());
    }

    /// Given a career deleted elsewhere and a new one in its place, when the player saves
    /// the still-open game, then the newly written progress and the unrelated career are listed.
    #[test]
    fn a_full_save_after_deletion_keeps_the_new_progress_visible() {
        let dir = tempfile::tempdir().unwrap();
        let (mut first, mut second, id) = two_windows(dir.path());
        first.delete_save(&id).unwrap();
        let mut game = crate::save_copy::tests::career();
        first.create_save(&game, "Bravo").unwrap();
        game.manager.first_name = "Bea".into();
        game.manager.refresh_display_name();

        second
            .save_game_with_stats(&game, &domain::stats::StatsState::default(), &id)
            .unwrap();

        let mut fresh = SaveManager::init(dir.path()).unwrap();
        assert_eq!(
            sorted_names(fresh.list_saves().to_vec()),
            ["Alpha", "Bravo"]
        );
        assert_eq!(fresh.load_game(&id).unwrap().manager.first_name, "Bea");
    }

    /// Given a career in play that another window deleted, and a list read again since,
    /// when its statistics alone are saved, and then the whole game,
    /// then the first is refused and leaves no file, and the second brings the career back.
    #[test]
    fn a_full_save_brings_back_a_career_the_list_no_longer_names() {
        let dir = tempfile::tempdir().unwrap();
        let (mut first, mut second, id) = two_windows(dir.path());
        let (mut game, stats) = second.load_career(&id).unwrap();
        first.delete_save(&id).unwrap();
        second.reread_index().unwrap();
        assert!(second.list_saves().is_empty());

        assert!(second.save_stats_state(&stats, &id).is_err());
        assert!(!dir.path().join(format!("{id}.db")).exists());
        game.manager.first_name = "Bea".into();
        game.manager.refresh_display_name();
        second.save_game_with_stats(&game, &stats, &id).unwrap();

        let mut fresh = SaveManager::init(dir.path()).unwrap();
        assert_eq!(sorted_names(fresh.list_saves().to_vec()), ["Alpha"]);
        assert_eq!(fresh.load_game(&id).unwrap().manager.first_name, "Bea");
    }

    /// Given a cached list and an unreadable index, when a window creates a career,
    /// then it reports failure and never replaces the unreadable bytes with its cache.
    #[test]
    fn an_unreadable_index_is_never_replaced_by_the_cache() {
        let dir = tempfile::tempdir().unwrap();
        let (_, mut second, _) = two_windows(dir.path());
        let path = dir.path().join("save_index.json");
        std::fs::write(&path, b"broken").unwrap();

        assert!(
            second
                .create_save(&crate::save_copy::tests::career(), "Bravo")
                .is_err()
        );

        assert_eq!(std::fs::read(&path).unwrap(), b"broken");
        assert_eq!(second.list_saves().len(), 1);
    }

    /// Given another holder of the index lock, when a window saves, then it waits briefly,
    /// finishes while the lock is still held and lists the change beside the other career.
    #[test]
    fn a_busy_index_lock_only_delays_a_save_briefly() {
        use std::time::{Duration, Instant};
        let dir = tempfile::tempdir().unwrap();
        let (mut first, _, id) = two_windows(dir.path());
        let mut second = SaveIndexManager::init(dir.path()).unwrap();
        let mut entry = second.find(&id).unwrap().clone();
        entry.checksum = "changed".into();
        first
            .create_save(&crate::save_copy::tests::career(), "Bravo")
            .unwrap();
        let holder = std::fs::File::create(dir.path().join("save_index.lock")).unwrap();
        holder.try_lock().unwrap();
        let (send, receive) = std::sync::mpsc::channel();

        let writer = std::thread::spawn(move || {
            let start = Instant::now();
            second.update_save(entry).unwrap();
            send.send(start.elapsed()).unwrap();
        });

        let elapsed = receive.recv_timeout(Duration::from_secs(2)).unwrap();
        writer.join().unwrap();
        let disk = index_on_disk(dir.path());
        assert_eq!(disk.find(&id).unwrap().checksum, "changed");
        assert_eq!(sorted_names(disk.saves), ["Alpha", "Bravo"]);
        assert!(elapsed >= Duration::from_millis(40), "{elapsed:?}");
    }

    /// Given the import lock already held by this process, when a copy records a file
    /// and a delete removes it, then neither index write waits for the import timeout.
    #[test]
    fn holding_the_import_lock_does_not_delay_index_writes() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("saves");
        let mut manager = SaveIndexManager::init(&folder).unwrap();
        let import = dir.path().join("import.lock");
        manager.guard_writes_with(import.clone());
        let _held = try_lock_import(&import).unwrap().unwrap();

        // A slow machine can make one round slow. A wait for the lock makes every round slow.
        let quickest = (0..10)
            .map(|_| {
                let start = std::time::Instant::now();
                manager.record_new_save(sample_entry()).unwrap();
                assert!(manager.remove_save("save-1").unwrap());
                start.elapsed()
            })
            .min()
            .unwrap();

        assert!(
            quickest < std::time::Duration::from_millis(100),
            "{quickest:?}"
        );
        assert!(folder.join("save_index.lock").is_file());
        assert!(index_on_disk(&folder).saves.is_empty());
    }

    /// A temporary folder the rebuild cannot make: full, or gone.
    fn no_scratch_folder() -> std::io::Result<tempfile::TempDir> {
        Err(std::io::Error::other(
            "no space left in the temporary folder",
        ))
    }

    /// Given three careers on disk and no index, one of them unreadable just now
    /// When the main menu lists the saves
    /// Then the two it can read are listed, the third is named as not read, and the index on
    ///      disk records its name: one unreadable file no longer hides every career (#1640)
    #[test]
    fn one_unreadable_save_is_named_and_the_others_are_listed() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let files = careers_and_no_index(&saves_dir, &["Alpha", "Bravo", "Charlie"]);
        block_reading(&files[2]);
        let mut saves = SaveManager::init(&saves_dir).unwrap();

        let listed = saves.load_saves().expect("the main menu lists the saves");

        assert_eq!(sorted_names(listed), vec!["Alpha", "Bravo"]);
        assert_eq!(saves.unread_save_files(), vec![file_name(&files[2])]);
        assert_eq!(
            index_on_disk(&saves_dir).unread_files,
            vec![file_name(&files[2])]
        );
    }

    /// Given two careers on disk and no index, the game in one of which cannot be read back: its
    ///       club's name is stored as bytes rather than text, which no file permission changes,
    ///       so it holds for any user, root included
    /// When the main menu lists the saves
    /// Then that save is named as not read, not listed as a save that would fail on load: only a
    ///      career that is not in the file is a verdict on it (#1640)
    #[test]
    fn a_save_whose_game_cannot_be_read_back_is_named_not_listed() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let files = careers_and_no_index(&saves_dir, &["Alpha", "Damaged"]);
        let conn = rusqlite::Connection::open(&files[1]).unwrap();
        conn.execute("UPDATE teams SET name = x'00ff'", []).unwrap();
        drop(conn);
        let mut saves = SaveManager::init(&saves_dir).unwrap();

        let listed = saves.load_saves().expect("the main menu lists the saves");

        assert_eq!(sorted_names(listed), vec!["Alpha"]);
        assert_eq!(saves.unread_save_files(), vec![file_name(&files[1])]);
    }

    /// Given a save named as not read by an earlier listing
    /// When it can be read again and a later session lists the saves
    /// Then it is listed with the others and no longer named, in memory or on disk
    #[test]
    fn an_unread_save_is_listed_once_it_can_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let files = careers_and_no_index(&saves_dir, &["Alpha", "Bravo", "Charlie"]);
        block_reading(&files[2]);
        SaveManager::init(&saves_dir).unwrap().load_saves().unwrap();
        unblock_reading(&files[2]);
        let mut later = SaveManager::init(&saves_dir).unwrap();

        let listed = later.load_saves().unwrap();

        assert_eq!(sorted_names(listed), vec!["Alpha", "Bravo", "Charlie"]);
        assert!(later.unread_save_files().is_empty());
        let on_disk = index_on_disk(&saves_dir);
        assert!(on_disk.unread_files.is_empty());
        assert_eq!(on_disk.saves.len(), 3);
    }

    /// Given a save named as not read
    /// When the player starts a new career and saves an existing one meanwhile
    /// Then both work, the index on disk still names the unread save, and it is listed once it
    ///      can be read: writing the index for another reason never forgets it
    #[test]
    fn creating_and_saving_while_a_save_is_unread_keeps_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let files = careers_and_no_index(&saves_dir, &["Alpha", "Charlie"]);
        block_reading(&files[1]);
        let mut saves = SaveManager::init(&saves_dir).unwrap();
        let alpha = saves.load_saves().unwrap()[0].id.clone();

        saves
            .create_save(&crate::save_copy::tests::career(), "New Career")
            .expect("a new career is created");
        saves
            .save_game(&crate::save_copy::tests::career(), &alpha)
            .expect("an existing career is saved");

        assert_eq!(
            index_on_disk(&saves_dir).unread_files,
            vec![file_name(&files[1])]
        );
        unblock_reading(&files[1]);
        let listed = SaveManager::init(&saves_dir).unwrap().load_saves().unwrap();
        assert_eq!(sorted_names(listed), vec!["Alpha", "Charlie", "New Career"]);
    }

    /// Given a save named as not read
    /// When its file is removed from the folder and the saves are listed again
    /// Then its name is forgotten, in memory and on disk
    #[test]
    fn an_unread_save_gone_from_disk_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let files = careers_and_no_index(&saves_dir, &["Alpha", "Charlie"]);
        block_reading(&files[1]);
        SaveManager::init(&saves_dir).unwrap().load_saves().unwrap();
        unblock_reading(&files[1]);
        std::fs::remove_file(&files[1]).unwrap();
        let mut later = SaveManager::init(&saves_dir).unwrap();

        let listed = later.load_saves().unwrap();

        assert_eq!(sorted_names(listed), vec!["Alpha"]);
        assert!(later.unread_save_files().is_empty());
        assert!(index_on_disk(&saves_dir).unread_files.is_empty());
    }

    /// Given a career listed from its file, and an older copy of the same career beside it that
    ///      could not be read
    /// When the older copy can be read again and the saves are listed
    /// Then the career is still listed from the file saved more recently: the copy read again is
    ///      weighed against the listed one as a rebuild would weigh them, not preferred by default
    #[test]
    fn a_copy_read_again_does_not_displace_the_newer_listed_one() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let newer = a_career_and_no_index(&saves_dir);
        let older = saves_dir.join("an-older-copy.db");
        std::fs::copy(&newer, &older).unwrap();
        rusqlite::Connection::open(&older)
            .unwrap()
            .execute_batch("UPDATE game_meta SET last_played_at = '2000-01-01T00:00:00+00:00';")
            .unwrap();
        block_reading(&older);
        let first = SaveManager::init(&saves_dir).unwrap().load_saves().unwrap();
        assert_eq!(first[0].db_filename, file_name(&newer));
        unblock_reading(&older);
        let mut later = SaveManager::init(&saves_dir).unwrap();

        let listed = later.load_saves().unwrap();

        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].db_filename, file_name(&newer));
        assert!(later.unread_save_files().is_empty());
    }

    /// A temporary folder where the check's copy of `journal-blocked.db` can be made but not
    /// written: its journal's place holds a link to a folder that does not exist, so SQLite
    /// cannot create the journal (a real CANTOPEN, whoever runs the test). A real disk-full error
    /// cannot be had on demand: the page limit that would raise one is per connection, and the
    /// check opens its own.
    #[cfg(unix)]
    fn scratch_where_the_copy_cannot_be_written() -> std::io::Result<tempfile::TempDir> {
        let folder = tempfile::tempdir()?;
        std::os::unix::fs::symlink(
            folder.path().join("no-such-folder").join("journal"),
            folder.path().join("journal-blocked.db-journal"),
        )?;
        Ok(folder)
    }

    /// Given a v0.2.0 save, and a temporary folder where its copy fits but migrating the copy
    ///      fails for want of a writable journal
    /// When the index is rebuilt
    /// Then the save is named as not read, not judged to be no save: the failure was the disk's,
    ///      and the career is listed once the check can run
    #[cfg(unix)]
    #[test]
    fn a_save_whose_check_fails_to_write_is_named_not_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        std::fs::create_dir_all(&saves_dir).unwrap();
        let save = saves_dir.join("journal-blocked.db");
        std::fs::copy(V020_SAVE, &save).unwrap();
        let before = std::fs::read(&save).unwrap();
        let mut manager = SaveIndexManager::init(&saves_dir).unwrap();
        manager.scratch = scratch_where_the_copy_cannot_be_written;

        manager
            .ensure_loaded()
            .expect("the readable saves are published");

        assert!(manager.list_saves().is_empty());
        assert_eq!(manager.unread_files(), ["journal-blocked.db".to_string()]);
        assert_eq!(std::fs::read(&save).unwrap(), before);
        manager.scratch = tempfile::tempdir;
        manager.retry_unread().unwrap();
        assert_eq!(manager.list_saves().len(), 1);
        assert!(manager.unread_files().is_empty());
    }

    /// Given an older save named as not read because converting its copy could not write, and the
    ///      game closed
    /// When the game starts again with room on the disk and lists the saves
    /// Then the career is there: the index written meanwhile did not settle that it was gone
    #[cfg(unix)]
    #[test]
    fn a_save_the_disk_had_no_room_to_check_is_listed_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        std::fs::create_dir_all(&saves_dir).unwrap();
        std::fs::copy(V020_SAVE, saves_dir.join("journal-blocked.db")).unwrap();
        let mut manager = SaveIndexManager::init(&saves_dir).unwrap();
        manager.scratch = scratch_where_the_copy_cannot_be_written;
        manager.ensure_loaded().unwrap();
        assert!(index_on_disk(&saves_dir).saves.is_empty());
        drop(manager);

        let mut restarted = SaveManager::init(&saves_dir).unwrap();

        assert_eq!(restarted.load_saves().unwrap().len(), 1);
        assert!(restarted.unread_save_files().is_empty());
    }

    /// Given a career on disk, no index, and a temporary folder the rebuild cannot use
    /// When the index is loaded
    /// Then an index is written that lists nothing and names the career's file as not read: a
    ///      copy that could not be made says nothing about the save (#1640)
    #[test]
    fn a_rebuild_without_a_temporary_folder_names_the_saves() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let career = a_career_and_no_index(&saves_dir);
        let mut manager = SaveIndexManager::init(&saves_dir).unwrap();
        manager.scratch = no_scratch_folder;

        manager.ensure_loaded().unwrap();

        assert!(manager.list_saves().is_empty());
        assert_eq!(manager.unread_files(), [file_name(&career)]);
        assert_eq!(index_on_disk(&saves_dir).unread_files, [file_name(&career)]);
    }

    /// Given a career named as not read for want of a temporary folder
    /// When the folder is back and the saves are checked again
    /// Then the career is listed and no longer named
    #[test]
    fn a_save_named_for_want_of_a_temporary_folder_is_listed_once_there_is_one() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        a_career_and_no_index(&saves_dir);
        let mut manager = SaveIndexManager::init(&saves_dir).unwrap();
        manager.scratch = no_scratch_folder;
        manager.ensure_loaded().unwrap();

        manager.scratch = tempfile::tempdir;
        manager.retry_unread().unwrap();

        assert_eq!(listed_names(&manager), vec!["Kept Career".to_string()]);
        assert!(manager.unread_files().is_empty());
        assert!(index_on_disk(&saves_dir).unread_files.is_empty());
    }

    /// Given a career another connection is writing, its uncommitted pages spilled into the file
    ///      and its journal hot
    /// When the index is rebuilt meanwhile
    /// Then nothing is built from the half-written file: the career is named as not read and the
    ///      file is left as it was; once the writer has finished, the next check lists it (#1640)
    #[test]
    fn a_save_being_written_is_named_then_listed_once_the_write_ends() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let career = a_career_and_no_index(&saves_dir);
        let writer = rusqlite::Connection::open(&career).unwrap();
        writer
            .execute_batch(
                "PRAGMA cache_size = 1; BEGIN IMMEDIATE; CREATE TABLE uncommitted_rows (x);",
            )
            .unwrap();
        {
            let mut insert = writer
                .prepare("INSERT INTO uncommitted_rows VALUES (?1)")
                .unwrap();
            for value in 0..500 {
                insert.execute([value]).unwrap();
            }
        }
        let journal = crate::save_copy::sidecar(&career, "-journal");
        assert!(crate::save_copy::is_hot_journal(&journal).unwrap());
        let during = std::fs::read(&career).unwrap();
        let mut manager = SaveIndexManager::init(&saves_dir).unwrap();

        manager.ensure_loaded().unwrap();

        assert!(manager.list_saves().is_empty());
        assert_eq!(manager.unread_files(), [file_name(&career)]);
        assert_eq!(std::fs::read(&career).unwrap(), during);
        writer.execute_batch("ROLLBACK").unwrap();
        manager.retry_unread().unwrap();
        assert_eq!(listed_names(&manager), vec!["Kept Career".to_string()]);
    }

    /// Sets the time a save file says it was last played, as a save from that time would.
    fn played_at(save: &Path, when: &str) {
        rusqlite::Connection::open(save)
            .unwrap()
            .execute("UPDATE game_meta SET last_played_at = ?1", [when])
            .unwrap();
    }

    fn unread_alpha_copy(folder: &Path) -> SaveIndexManager {
        let files = careers_and_no_index(folder, &["Alpha", "Charlie", "Delta"]);
        for (path, name) in files.iter().zip(["alpha.db", "charlie.db", "delta.db"]) {
            std::fs::rename(path, folder.join(name)).unwrap();
        }
        let alpha = folder.join("alpha.db");
        let copy = folder.join("alpha-copy.db");
        played_at(&alpha, "2000-01-01T00:00:00Z");
        std::fs::copy(alpha, &copy).unwrap();
        played_at(&copy, "2010-01-01T00:00:00Z");
        for name in ["alpha-copy.db", "charlie.db", "delta.db"] {
            block_reading(&folder.join(name));
        }
        let mut manager = SaveIndexManager::init(folder).unwrap();
        manager.ensure_loaded().unwrap();
        assert_eq!(manager.list_saves()[0].db_filename, "alpha.db");
        assert_eq!(
            manager.unread_files(),
            ["alpha-copy.db", "charlie.db", "delta.db"]
        );
        unblock_reading(&copy);
        manager
    }

    /// Given a readable copy beside a busy listed career and two unreadable files,
    /// when listing, then only the copy awaits comparison and all three stay retryable.
    #[test]
    fn a_readable_copy_waits_for_comparison_separately_from_failed_reads() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = unread_alpha_copy(dir.path());
        block_reading(&dir.path().join("alpha.db"));

        manager.retry_unread().unwrap();

        assert_eq!(manager.uncompared_files(), ["alpha-copy.db"]);
        let disk = index_on_disk(dir.path());
        assert_eq!(disk.saves[0].db_filename, "alpha.db");
        assert_eq!(
            disk.unread_files,
            ["alpha-copy.db", "charlie.db", "delta.db"]
        );
    }

    /// Given Alpha's listed file now holding a copy of Charlie, and a backup of Alpha found,
    /// when listing, then that file was read and only waits to be compared with Charlie's own.
    #[test]
    fn a_file_that_now_holds_a_listed_career_waits_for_comparison() {
        let dir = tempfile::tempdir().unwrap();
        let files = careers_and_no_index(dir.path(), &["Alpha", "Charlie"]);
        let mut manager = SaveIndexManager::init(dir.path()).unwrap();
        manager.ensure_loaded().unwrap();
        std::fs::copy(&files[0], dir.path().join("backup.db")).unwrap();
        std::fs::copy(&files[1], &files[0]).unwrap();

        manager.retry_unread().unwrap();

        assert_eq!(manager.unread_files(), [file_name(&files[0])]);
        assert_eq!(manager.uncompared_files(), [file_name(&files[0])]);
        manager.retry_unread().unwrap();
        assert!(manager.unread_files().is_empty());
        assert_eq!(manager.list_saves().len(), 2);
    }

    /// Given a comparison that could not finish, when the listed file becomes readable,
    /// then the notice clears and the newer copy is listed.
    #[test]
    fn finishing_a_comparison_clears_the_notice() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = unread_alpha_copy(dir.path());
        let listed = dir.path().join("alpha.db");
        block_reading(&listed);
        manager.retry_unread().unwrap();
        assert_eq!(manager.uncompared_files(), ["alpha-copy.db"]);
        unblock_reading(&listed);

        manager.retry_unread().unwrap();

        assert!(manager.uncompared_files().is_empty());
        assert_eq!(
            index_on_disk(dir.path()).saves[0].db_filename,
            "alpha-copy.db"
        );
    }

    /// Given a copy read but not compared, when a copy from the other build holds the saves at
    /// the next listing, then the file is unread again: this listing could not read it.
    #[test]
    fn a_busy_listing_forgets_what_the_last_one_could_read() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = unread_alpha_copy(dir.path());
        block_reading(&dir.path().join("alpha.db"));
        manager.retry_unread().unwrap();
        assert_eq!(manager.uncompared_files(), ["alpha-copy.db"]);
        let lock = dir.path().join("import.lock");
        manager.guard_writes_with(lock.clone());
        let _held = try_lock_import(&lock).unwrap().unwrap();

        manager.retry_unread().unwrap();

        assert!(manager.uncompared_files().is_empty());
        assert_eq!(
            manager.unread_files(),
            ["alpha-copy.db", "charlie.db", "delta.db"]
        );
    }

    /// Given two windows listing alpha.db and three unread files, when one recovers the
    /// newer Alpha and the other creates Bravo during the next retry, then both recoveries,
    /// Bravo and the still unread file survive together.
    #[test]
    fn a_creation_during_the_next_retry_cannot_undo_a_recovered_copy() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = unread_alpha_copy(dir.path());
        let mut second = SaveManager::init(dir.path()).unwrap();
        first.retry_unread().unwrap();
        assert_eq!(first.list_saves()[0].db_filename, "alpha-copy.db");
        unblock_reading(&dir.path().join("charlie.db"));

        first
            .update_with_checks(|index, loadable| {
                let lock = std::fs::OpenOptions::new()
                    .create(true)
                    .truncate(false)
                    .write(true)
                    .open(dir.path().join("save_index.lock"))
                    .unwrap();
                lock.try_lock()
                    .expect("file checks must run outside the index lock");
                drop(lock);
                let changed =
                    check_unread_files_again(index, dir.path(), tempfile::tempdir, loadable);
                second
                    .create_save(&crate::save_copy::tests::career(), "Bravo")
                    .unwrap();
                changed
            })
            .unwrap();

        let disk = index_on_disk(dir.path());
        assert_eq!(
            disk.saves
                .iter()
                .find(|e| e.name == "Alpha")
                .unwrap()
                .db_filename,
            "alpha-copy.db"
        );
        assert_eq!(sorted_names(disk.saves), ["Alpha", "Bravo", "Charlie"]);
        assert_eq!(disk.unread_files, ["delta.db"]);
    }

    /// Given a retry choosing the newer copy, when another window then plays the original
    /// before the retry writes, then the original wins with its own checksum and time.
    #[test]
    fn a_later_save_beats_the_copy_chosen_during_a_retry() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = unread_alpha_copy(dir.path());
        let mut second = SaveManager::init(dir.path()).unwrap();
        let id = first.list_saves()[0].id.clone();

        first
            .update_with_checks(|index, loadable| {
                let changed =
                    check_unread_files_again(index, dir.path(), tempfile::tempdir, loadable);
                assert_eq!(index.find(&id).unwrap().db_filename, "alpha-copy.db");
                second
                    .save_game(&crate::save_copy::tests::career(), &id)
                    .unwrap();
                changed
            })
            .unwrap();

        let disk = index_on_disk(dir.path());
        assert_eq!(disk.find(&id).unwrap(), &second.list_saves()[0]);
        assert_eq!(disk.unread_files, ["charlie.db", "delta.db"]);
    }

    /// Given a retry choosing between two refused files, when another window saves a
    /// playable original, then it beats even a later copy that this build cannot load.
    #[test]
    fn a_playable_save_beats_a_later_refused_copy_during_retry() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = unread_alpha_copy(dir.path());
        let mut second = SaveManager::init(dir.path()).unwrap();
        let id = first.list_saves()[0].id.clone();
        for file in ["alpha.db", "alpha-copy.db"] {
            rusqlite::Connection::open(dir.path().join(file))
                .unwrap()
                .execute("UPDATE game_meta SET save_format_version = 99999", [])
                .unwrap();
        }
        played_at(&dir.path().join("alpha-copy.db"), "2099-01-01T00:00:00Z");

        first
            .update_with_checks(|index, loadable| {
                let changed =
                    check_unread_files_again(index, dir.path(), tempfile::tempdir, loadable);
                assert_eq!(index.find(&id).unwrap().db_filename, "alpha-copy.db");
                second
                    .save_game(&crate::save_copy::tests::career(), &id)
                    .unwrap();
                changed
            })
            .unwrap();

        assert_eq!(
            index_on_disk(dir.path()).find(&id).unwrap().db_filename,
            "alpha.db"
        );
    }

    /// Given a retry that has already moved Alpha, when the older window saves the original
    /// but the recovered copy was played later, then its entire entry stays together.
    #[test]
    fn saving_an_older_copy_cannot_displace_later_progress() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = unread_alpha_copy(dir.path());
        let mut second = SaveManager::init(dir.path()).unwrap();
        played_at(&dir.path().join("alpha-copy.db"), "2099-01-01T00:00:00Z");
        first.retry_unread().unwrap();
        let recovered = &first.list_saves()[0];
        assert_eq!(recovered.db_filename, "alpha-copy.db");

        second
            .save_game(&crate::save_copy::tests::career(), &recovered.id)
            .unwrap();

        assert_eq!(
            index_on_disk(dir.path()).find(&recovered.id),
            Some(recovered)
        );
    }

    /// Given a retry that read two unread files and settled one, when another window has named a
    /// third meanwhile, then the settled one stays forgotten and the other two stay named.
    #[test]
    fn a_file_named_unread_during_a_retry_stays_named() {
        let unread = |names: &[&str]| SaveIndex {
            unread_files: names.iter().map(ToString::to_string).collect(),
            ..SaveIndex::new()
        };
        let read = unread(&["settled.db", "still-unread.db"]);
        let now = unread(&["settled.db", "still-unread.db", "named-since.db"]);
        let mut written = unread(&["still-unread.db"]);

        keep_writes_made_since(&read, &now, &mut written, Path::new(""), &HashMap::new());

        assert_eq!(written.unread_files, ["still-unread.db", "named-since.db"]);
    }

    /// Given a career this window knows by one file, when the index now lists it from another
    /// file that is out of reach, then deleting the first does not take the career off the list.
    #[test]
    fn deleting_a_file_keeps_the_career_listed_from_another() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveIndexManager::init(dir.path()).unwrap();
        let known = sample_entry();
        manager.record_new_save(known.clone()).unwrap();
        let mut disk = index_on_disk(dir.path());
        let elsewhere = SaveEntry {
            db_filename: "out-of-reach.db".to_string(),
            ..known.clone()
        };
        disk.replace(&elsewhere);
        write_index(&dir.path().join("save_index.json"), &disk).unwrap();

        let removed = manager.remove_save(&known.id).unwrap();

        assert!(!removed);
        assert_eq!(index_on_disk(dir.path()).saves, [elsewhere]);
    }

    /// Given a retry that moved Alpha, when the old window deletes its original file,
    /// then the index still points at the recovered file.
    #[test]
    fn deleting_an_old_file_keeps_the_recovered_copy() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = unread_alpha_copy(dir.path());
        let mut second = SaveManager::init(dir.path()).unwrap();
        first.retry_unread().unwrap();
        let recovered = &first.list_saves()[0];

        second.delete_save(&recovered.id).unwrap();

        assert!(dir.path().join("alpha-copy.db").is_file());
        assert_eq!(
            index_on_disk(dir.path()).find(&recovered.id),
            Some(recovered)
        );
    }

    /// Given two windows on one saves folder, the first holding an index that names an unread
    ///      save, and the second starting a new career after the first loaded it
    /// When the unread save can be read again and the first window lists the saves
    /// Then the index on disk keeps the new career: the retry writes the index as it is on disk
    ///      now, not the first window's older copy of it (#1640)
    #[test]
    fn listing_again_keeps_a_career_another_window_created() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let files = careers_and_no_index(&saves_dir, &["Alpha", "Charlie"]);
        block_reading(&files[1]);
        let mut first = SaveManager::init(&saves_dir).unwrap();
        first.load_saves().unwrap();
        SaveManager::init(&saves_dir)
            .unwrap()
            .create_save(&crate::save_copy::tests::career(), "Delta")
            .unwrap();
        unblock_reading(&files[1]);

        let listed = first.load_saves().unwrap();

        assert_eq!(sorted_names(listed), vec!["Alpha", "Charlie", "Delta"]);
        assert_eq!(
            sorted_names(index_on_disk(&saves_dir).saves),
            vec!["Alpha", "Charlie", "Delta"]
        );
    }

    /// Given two windows on one saves folder, a career listed from one file, and an unread copy of
    ///      it played later than the first window's listing says but earlier than the second
    ///      window then saved the career
    /// When the copy can be read again and the first window lists the saves
    /// Then the career is still listed from the file with the latest progress: the copy read again
    ///      is weighed against the listed copy as saved now, not as the first window last saw it
    #[test]
    fn a_copy_read_again_is_weighed_against_the_latest_save_of_the_listed_one() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let listed_file = a_career_and_no_index(&saves_dir);
        played_at(&listed_file, "2000-01-01T00:00:00+00:00");
        let copy = saves_dir.join("a-copy.db");
        std::fs::copy(&listed_file, &copy).unwrap();
        played_at(&copy, "2010-01-01T00:00:00+00:00");
        block_reading(&copy);
        let mut first = SaveManager::init(&saves_dir).unwrap();
        let id = first.load_saves().unwrap()[0].id.clone();
        SaveManager::init(&saves_dir)
            .unwrap()
            .save_game(&crate::save_copy::tests::career(), &id)
            .unwrap();
        unblock_reading(&copy);

        let listed = first.load_saves().unwrap();

        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].db_filename, file_name(&listed_file));
        assert_eq!(
            index_on_disk(&saves_dir).saves[0].db_filename,
            file_name(&listed_file)
        );
    }

    /// Given a career listed from one file at a time older than its file now holds (its last save
    ///      reached the file but not the index), and an unread copy of it played between the two
    /// When the copy can be read again and the saves are listed
    /// Then the career is still listed from the file with the latest progress: the listed copy is
    ///      weighed by the time its file holds, which the retry has just read, not the index's
    #[test]
    fn a_copy_read_again_is_weighed_against_what_the_listed_file_holds() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let listed_file = a_career_and_no_index(&saves_dir);
        played_at(&listed_file, "2000-01-01T00:00:00+00:00");
        let copy = saves_dir.join("a-copy.db");
        std::fs::copy(&listed_file, &copy).unwrap();
        played_at(&copy, "2010-01-01T00:00:00+00:00");
        block_reading(&copy);
        SaveManager::init(&saves_dir).unwrap().load_saves().unwrap();
        played_at(&listed_file, "2020-01-01T00:00:00+00:00");
        unblock_reading(&copy);

        let listed = SaveManager::init(&saves_dir).unwrap().load_saves().unwrap();

        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].db_filename, file_name(&listed_file));
        assert_eq!(
            index_on_disk(&saves_dir).saves[0].db_filename,
            file_name(&listed_file)
        );
    }

    /// Given a career listed from one file at a time later than its file now holds (the index is
    ///      ahead of the file), and an unread copy of it played between the two
    /// When the copy can be read again and the saves are listed
    /// Then the career is still listed from that file: the listed copy is weighed by the later of
    ///      the two times, so a copy is never preferred for progress the index says the listed
    ///      file already had
    #[test]
    fn a_listed_copy_keeps_the_later_time_its_index_entry_holds() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let listed_file = a_career_and_no_index(&saves_dir);
        played_at(&listed_file, "2020-01-01T00:00:00+00:00");
        let copy = saves_dir.join("a-copy.db");
        std::fs::copy(&listed_file, &copy).unwrap();
        played_at(&copy, "2010-01-01T00:00:00+00:00");
        block_reading(&copy);
        SaveManager::init(&saves_dir).unwrap().load_saves().unwrap();
        played_at(&listed_file, "2000-01-01T00:00:00+00:00");
        unblock_reading(&copy);

        let listed = SaveManager::init(&saves_dir).unwrap().load_saves().unwrap();

        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].db_filename, file_name(&listed_file));
    }

    /// Given a window whose index names an unread save, and a saves folder that is then gone,
    ///      a file standing in its place, so the index cannot be read again or rebuilt
    /// When the window lists the saves
    /// Then the listing fails, rather than answering "no saves": the retry emptied the index it
    ///      reloaded, and only a retry that leaves the index as it was may be passed over (#1640)
    #[test]
    fn a_retry_that_loses_the_index_fails_the_listing() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let files = careers_and_no_index(&saves_dir, &["Alpha", "Charlie"]);
        block_reading(&files[1]);
        let mut saves = SaveManager::init(&saves_dir).unwrap();
        saves.load_saves().unwrap();
        unblock_reading(&files[1]);
        std::fs::remove_dir_all(&saves_dir).unwrap();
        std::fs::write(&saves_dir, b"a file where the folder should be").unwrap();

        let listed = saves.load_saves();

        assert!(listed.is_err(), "{listed:?}");
    }

    /// Given a window trying an unread save again, and another window (the MCP server, say) that
    ///      creates a career while the retry checks the file (#1617, item 12)
    /// When the retry writes the index
    /// Then the other window's career is still in it, beside the save the retry listed (#1640)
    #[test]
    fn a_career_created_while_a_retry_runs_stays_listed() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let files = careers_and_no_index(&saves_dir, &["Alpha", "Charlie"]);
        block_reading(&files[1]);
        SaveManager::init(&saves_dir).unwrap().load_saves().unwrap();
        unblock_reading(&files[1]);
        let mut retrying = SaveIndexManager::init(&saves_dir).unwrap();
        retrying.ensure_loaded().unwrap();
        let mut other_window = SaveIndexManager::init(&saves_dir).unwrap();
        other_window.ensure_loaded().unwrap();

        let update = retrying
            .update_on_disk(|index| {
                other_window.record_new_save(sample_entry()).unwrap();
                check_unread_files_again(index, &saves_dir, tempfile::tempdir, &mut HashMap::new())
            })
            .unwrap();

        assert_eq!(update, IndexUpdate::Written);
        let on_disk = index_on_disk(&saves_dir);
        let mut names: Vec<_> = on_disk.saves.iter().map(|e| e.name.clone()).collect();
        names.sort();
        assert_eq!(names, ["Alpha", "Career", "Charlie"]);
        assert!(on_disk.unread_files.is_empty());
    }

    /// Given a window whose index names an unread save, and a copy from the other build holding
    ///      the import lock
    /// When the save can be read again and the window lists the saves meanwhile
    /// Then the listing works and leaves the index alone, still naming the save; once the copy has
    ///      finished, the next listing lists it (#1640)
    #[test]
    fn listing_during_a_copy_from_the_other_build_leaves_the_index_alone() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let lock_path = dir.path().join("save-copy.lock");
        let files = careers_and_no_index(&saves_dir, &["Alpha", "Charlie"]);
        block_reading(&files[1]);
        let mut saves = SaveManager::init(&saves_dir).unwrap();
        saves.guard_index_writes_with(lock_path.clone());
        saves.load_saves().unwrap();
        unblock_reading(&files[1]);
        let copy_in_progress = try_lock_import(&lock_path)
            .unwrap()
            .expect("the lock is free");

        let during = saves.load_saves().expect("the main menu lists the saves");

        assert_eq!(sorted_names(during), vec!["Alpha"]);
        assert_eq!(
            index_on_disk(&saves_dir).unread_files,
            [file_name(&files[1])]
        );
        drop(copy_in_progress);
        let after = saves.load_saves().unwrap();
        assert_eq!(sorted_names(after), vec!["Alpha", "Charlie"]);
    }

    /// Given a window whose readable index names an unread save, and an import lock that cannot
    ///      be taken: a folder stands where the lock file belongs, which refuses root too
    /// When the save can be read again and the window lists the saves
    /// Then the careers the index lists are listed, and the save is still named, to be tried at
    ///      the next listing: trying it again is optional, and its failure must not cost the
    ///      list (#1640)
    #[test]
    fn a_retry_that_cannot_write_still_lists_the_careers() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let lock_path = dir.path().join("save-copy.lock");
        let files = careers_and_no_index(&saves_dir, &["Alpha", "Charlie"]);
        block_reading(&files[1]);
        let mut saves = SaveManager::init(&saves_dir).unwrap();
        saves.load_saves().unwrap();
        unblock_reading(&files[1]);
        std::fs::create_dir(&lock_path).unwrap();
        saves.guard_index_writes_with(lock_path);

        let listed = saves.load_saves().expect("the main menu lists the saves");

        assert_eq!(sorted_names(listed), vec!["Alpha"]);
        assert_eq!(saves.unread_save_files(), [file_name(&files[1])]);
    }

    /// Given a v0.2.0 save whose tables run ahead of its version, so this build refuses to load
    ///      it, and a temporary folder where its copy fits but cannot be written
    /// When the index is rebuilt
    /// Then it is named as not read, not dropped: its refusal is a verdict on loading it, but the
    ///      failed migration that would list it was the disk's (#1640)
    #[cfg(unix)]
    #[test]
    fn a_refused_save_whose_migration_cannot_write_is_named_not_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        std::fs::create_dir_all(&saves_dir).unwrap();
        let save = saves_dir.join("journal-blocked.db");
        std::fs::copy(V020_SAVE, &save).unwrap();
        rusqlite::Connection::open(&save)
            .unwrap()
            .execute_batch(include_str!("sql/v049_competition_edition_archive.sql"))
            .unwrap();
        let mut manager = SaveIndexManager::init(&saves_dir).unwrap();
        manager.scratch = scratch_where_the_copy_cannot_be_written;

        manager.ensure_loaded().unwrap();

        assert!(manager.list_saves().is_empty());
        assert_eq!(manager.unread_files(), ["journal-blocked.db".to_string()]);
        manager.scratch = tempfile::tempdir;
        manager.retry_unread().unwrap();
        assert_eq!(manager.list_saves().len(), 1);
    }

    /// Given a career whose file claims a schema newer than this build's
    /// When the index is rebuilt
    /// Then it is left out, as before, and not named as unread: a newer schema is a verdict
    ///      this build cannot list, and nothing about it will change by trying again
    #[test]
    fn a_save_from_a_newer_schema_is_left_out_not_named() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let career = a_career_and_no_index(&saves_dir);
        newer_schema(&career);
        let mut manager = SaveIndexManager::init(&saves_dir).unwrap();

        manager.ensure_loaded().unwrap();

        assert!(manager.list_saves().is_empty());
        assert!(manager.unread_files().is_empty());
    }

    #[test]
    fn update_save_returns_backend_key_when_entry_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut manager = SaveIndexManager::init(&saves_dir).unwrap();

        let result = manager.update_save(sample_entry());

        assert_eq!(result.unwrap_err(), SAVE_INDEX_WRITE_ERROR);
    }
}
