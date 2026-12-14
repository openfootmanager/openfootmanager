use std::path::{Path, PathBuf};

use crate::save_index::{SaveEntry, SaveIndex, load_index, rebuild_index, write_index};

const SAVE_INDEX_WRITE_ERROR: &str = "be.error.saveIndex.writeFailed";

pub struct SaveIndexManager {
    saves_dir: PathBuf,
    index_path: PathBuf,
    index: SaveIndex,
    index_needs_rebuild: bool,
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
        })
    }

    pub fn ensure_loaded(&mut self) -> Result<(), String> {
        if !self.index_needs_rebuild {
            return Ok(());
        }

        let (index, _) = rebuild_index(&self.saves_dir)?;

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
            None => rebuild_index(&self.saves_dir).map(|(index, _)| index),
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

    #[test]
    fn update_save_returns_backend_key_when_entry_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut manager = SaveIndexManager::init(&saves_dir).unwrap();

        let result = manager.update_save(sample_entry());

        assert_eq!(result.unwrap_err(), SAVE_INDEX_WRITE_ERROR);
    }
}
