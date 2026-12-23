use std::path::{Path, PathBuf};

use crate::save_index::{
    SaveEntry, SaveIndex, ScratchFolder, check_unread_files_again, load_index, rebuild_index_using,
    write_index,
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

    /// The save files the index records as not read just now (see `SaveIndex::unread_files`).
    pub fn unread_files(&self) -> &[String] {
        &self.index.unread_files
    }

    /// Load the index, then check again each save file it names as not read just now, writing
    /// the index when one is listed or forgotten. For listing the saves: saving and creating a
    /// career only load the index, so they never pay for a copy of a file they do not need.
    pub fn retry_unread(&mut self) -> Result<(), String> {
        // A rebuild has just tried every file; trying the unread ones again at once would only
        // repeat it.
        let rebuilding = self.index_needs_rebuild;
        self.ensure_loaded()?;
        if rebuilding || self.index.unread_files.is_empty() {
            return Ok(());
        }
        let mut index = self.index.clone();
        if check_unread_files_again(&mut index, &self.saves_dir, self.scratch) {
            write_index(&self.index_path, &index)?;
        }
        self.index = index;
        Ok(())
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

    use crate::save_index::load_index;
    use crate::save_manager::SaveManager;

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
        std::fs::copy(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/v0.2.0-save/saves/9b783b8b-aaf6-4d49-af7d-9f89a13ab4d4.db"
            ),
            &save,
        )
        .unwrap();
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

    #[test]
    fn update_save_returns_backend_key_when_entry_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut manager = SaveIndexManager::init(&saves_dir).unwrap();

        let result = manager.update_save(sample_entry());

        assert_eq!(result.unwrap_err(), SAVE_INDEX_WRITE_ERROR);
    }
}
