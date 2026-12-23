use std::path::{Path, PathBuf};

use crate::save_index::{
    SaveEntry, SaveIndex, ScratchFolder, load_index, rebuild_index_using, write_index,
};

const SAVE_INDEX_WRITE_ERROR: &str = "be.error.saveIndex.writeFailed";

pub struct SaveIndexManager {
    saves_dir: PathBuf,
    index_path: PathBuf,
    index: SaveIndex,
    index_needs_rebuild: bool,
    /// Where a rebuild makes the copies it checks (see [`rebuild_index_using`]).
    scratch: ScratchFolder,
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
            scratch: tempfile::tempdir,
        })
    }

    pub fn ensure_loaded(&mut self) -> Result<(), String> {
        if !self.index_needs_rebuild {
            return Ok(());
        }

        let (index, _) = rebuild_index_using(&self.saves_dir, self.scratch)?;

        write_index(&self.index_path, &index)?;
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

    pub fn find(&self, save_id: &str) -> Option<&SaveEntry> {
        self.index.find(save_id)
    }

    pub fn record_new_save(&mut self, entry: SaveEntry) -> Result<(), String> {
        let id = entry.id.clone();
        self.index.add(entry);
        // Callers remove the save's file when this fails, so the entry must not outlive the
        // failed write in memory, where the next successful write would persist it.
        self.persist().inspect_err(|_| {
            self.index.remove(&id);
        })
    }

    pub fn update_save(&mut self, entry: SaveEntry) -> Result<(), String> {
        if !self.index.update(&entry) {
            return Err(SAVE_INDEX_WRITE_ERROR.to_string());
        }

        self.persist()
    }

    pub fn remove_save(&mut self, save_id: &str) -> Result<bool, String> {
        let removed = self.index.remove(save_id);
        self.persist()?;
        Ok(removed)
    }

    fn persist(&self) -> Result<(), String> {
        write_index(&self.index_path, &self.index)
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

    /// A saves folder holding one real career, "Kept Career", and no index beside it: where a
    /// rebuild starts. Returns the career's file.
    fn a_career_and_no_index(saves_dir: &Path) -> PathBuf {
        let mut saves = crate::save_manager::SaveManager::init(saves_dir).unwrap();
        let id = saves
            .create_save(&crate::save_copy::tests::career(), "Kept Career")
            .unwrap();
        std::fs::remove_file(saves_dir.join("save_index.json")).unwrap();
        saves_dir.join(format!("{id}.db"))
    }

    fn listed_names(manager: &SaveIndexManager) -> Vec<String> {
        manager
            .list_saves()
            .iter()
            .map(|entry| entry.name.clone())
            .collect()
    }

    /// A temporary folder the rebuild cannot make: full, or gone.
    fn no_scratch_folder() -> std::io::Result<tempfile::TempDir> {
        Err(std::io::Error::other(
            "no space left in the temporary folder",
        ))
    }

    /// Given a career on disk, no index, and a temporary folder the rebuild cannot use
    /// When the index is loaded
    /// Then the failure comes back as one, no index is written and nothing is listed: a copy
    ///      that could not be made says nothing about the save (#1640)
    #[test]
    fn a_rebuild_that_cannot_copy_publishes_no_index() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        a_career_and_no_index(&saves_dir);
        let mut manager = SaveIndexManager::init(&saves_dir).unwrap();
        manager.scratch = no_scratch_folder;

        let error = manager.ensure_loaded().unwrap_err();

        assert_eq!(error, "be.error.saveIndex.rebuildUnavailable");
        assert!(!saves_dir.join("save_index.json").exists());
        assert!(manager.list_saves().is_empty());
    }

    /// Given a rebuild that failed because it could not copy
    /// When the temporary folder is back and the index is loaded again
    /// Then the rebuild runs again and lists the career: the failure was not kept as a verdict
    #[test]
    fn a_rebuild_that_could_not_copy_is_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        a_career_and_no_index(&saves_dir);
        let mut manager = SaveIndexManager::init(&saves_dir).unwrap();
        manager.scratch = no_scratch_folder;
        assert!(manager.ensure_loaded().is_err());

        manager.scratch = tempfile::tempdir;
        manager.ensure_loaded().unwrap();

        assert_eq!(listed_names(&manager), vec!["Kept Career".to_string()]);
        assert!(saves_dir.join("save_index.json").exists());
    }

    /// Given a career another connection is writing, its uncommitted pages spilled into the file
    ///      and its journal hot
    /// When the index is rebuilt meanwhile
    /// Then nothing is built from the half-written file: the rebuild reports the saves as
    ///      unavailable, publishes no index and leaves the file as it was; once the writer has
    ///      finished, the next rebuild lists the career (#1640)
    #[test]
    fn a_rebuild_during_a_write_publishes_nothing() {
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

        let error = manager.ensure_loaded().unwrap_err();

        assert_eq!(error, "be.error.saveIndex.rebuildUnavailable");
        assert!(!saves_dir.join("save_index.json").exists());
        assert_eq!(std::fs::read(&career).unwrap(), during);
        writer.execute_batch("ROLLBACK").unwrap();
        manager.ensure_loaded().unwrap();
        assert_eq!(listed_names(&manager), vec!["Kept Career".to_string()]);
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
