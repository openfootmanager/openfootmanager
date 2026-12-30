//! Careers here that the other build has played on since it copied them (#583, slice E2-2).
//!
//! The build a career was copied from keeps its own copy. Once the player has carried on with
//! the career in the other build, the copy here is behind, and Settings offers to delete it. This
//! module only decides which careers those are; deleting goes through this build's own
//! [`SaveManager::delete_save`](crate::save_manager::SaveManager::delete_save), and the other
//! build's folder is only ever read: its index as JSON and its saves' headers as bytes, with no
//! SQLite connection opened on a file there.
//!
//! A career is listed only when what the copy between the builds recorded shows the save there
//! holds everything the career here does, and more (the maintainer's ruling, 14 Dec 2026):
//! - the save there is a copy of the career here, which has not been played here since it was
//!   copied, and has been played there since; or
//! - the career here is a copy of the save there, not played here since it was copied, and the
//!   save there has been played since.
//!
//! A career played on in both builds since the copy is listed in neither: the play on each side
//! is missing from the other. A copy that records nothing of where it came from (made before
//! copies were recorded, or listed by an index rebuild) is never listed.
//!
//! "Played since" is STRICTLY later. Both builds can be open at once and neither may write or
//! lock the other's folder, so a copy that neither has played since is listed in neither: were it
//! listed in both, both could delete and the career would be gone from both. With a strict order,
//! at most one side lists a career.
//!
//! The save there must also be whole: a regular file, not a link, whose bytes are the ones the
//! other build's index records. A copy cut short on disk keeps its header, and must not stand in
//! for the career here.

use std::path::{Path, PathBuf};

use serde::Serialize;
use ts_rs::TS;

use crate::save_copy::{header_of, is_hot_journal, played_later, sidecar};
use crate::save_index::{SaveEntry, compute_checksum, load_index};

/// A career here whose copy in the other build has been played since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct PlayedOnThere {
    pub save_id: String,
    pub name: String,
    pub manager_name: String,
    pub team_name: String,
    pub last_played_here: String,
    pub last_played_there: String,
}

/// The careers in `here` (this build's index of `here_saves_dir`) whose save in
/// `other_saves_dir` holds everything here and more: listed there under the same id, shown by the
/// copy's record to hold the career here and to have been played since, in a whole save file
/// that is not mid-write. The file here must be whole and settled too: saving writes the file
/// before the index, so a game that stopped between the two leaves a file with play its index
/// entry does not show, and the record compares that entry; and a write-ahead log or hot journal
/// beside it can hold play the file itself does not show yet. Either fails closed.
pub fn played_on_there(
    here: &[SaveEntry],
    here_saves_dir: &Path,
    other_saves_dir: &Path,
) -> Vec<PlayedOnThere> {
    // No index there, one that cannot be read, or one that is not a file of that folder (a
    // link): nothing can be shown to be played on there.
    let index_path = other_saves_dir.join("save_index.json");
    if !is_regular_file(&index_path) {
        return Vec::new();
    }
    let Some(there) = load_index(&index_path).ok().flatten() else {
        return Vec::new();
    };
    here.iter()
        .filter_map(|own| {
            let copy = there.find(&own.id)?;
            let file = file_in(other_saves_dir, &copy.db_filename)?;
            let own_file = file_in(here_saves_dir, &own.db_filename)?;
            (holds_everything_here(own, copy)
                && is_settled_save(&file)
                && is_whole_save(&file, &copy.checksum)
                && is_settled_save(&own_file)
                && is_whole_save(&own_file, &own.checksum))
            .then(|| PlayedOnThere {
                save_id: own.id.clone(),
                name: own.name.clone(),
                manager_name: own.manager_name.clone(),
                team_name: own.team_name.clone(),
                last_played_here: own.last_played_at.clone(),
                last_played_there: copy.last_played_at.clone(),
            })
        })
        .collect()
}

/// Whether the save `there` holds everything the career `own` here does, and has been played
/// since, by what the copy between them recorded. An empty record never matches: `played_later`
/// is never true of a time that does not parse.
fn holds_everything_here(own: &SaveEntry, there: &SaveEntry) -> bool {
    // A copy there of the career here, which has not moved here since.
    let copied_from_here = there.copied_from_played_at == own.last_played_at
        && played_later(&there.last_played_at, &there.copied_from_played_at);
    // A copy here of the career there, not played here since it was copied.
    let copied_from_there = own.copied_from_played_at == own.last_played_at
        && played_later(&there.last_played_at, &own.copied_from_played_at);
    copied_from_here || copied_from_there
}

/// A regular file, not a link (the journal beside a link says nothing of the file it points
/// to), whose bytes are the ones the other build's index records.
fn is_whole_save(path: &Path, checksum: &str) -> bool {
    is_regular_file(path)
        && !checksum.is_empty()
        && compute_checksum(path).is_ok_and(|read| read == checksum)
}

/// A file itself, not a link to one: what a link points to is no part of the folder it is in.
fn is_regular_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_file())
}

/// Nothing at all at `path`, not even a broken link. Anything else there, or an error asking,
/// is something.
fn is_absent(path: &Path) -> bool {
    matches!(std::fs::symlink_metadata(path), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
}

/// `db_filename` in `dir`, or `None` when the name reaches outside it (a path, `..`): the other
/// build's index is read, never trusted to point anywhere else.
fn file_in(dir: &Path, db_filename: &str) -> Option<PathBuf> {
    let name = Path::new(db_filename);
    (name.file_name() == Some(name.as_os_str())).then(|| dir.join(name))
}

/// A save with tables and no write under way: no hot rollback journal and no write-ahead log
/// beside it, either of which could still take the file back to before the play there. A journal
/// is read only when it is a file of that folder; a link at a journal's or log's name, even a
/// broken one, fails closed. Nothing is opened unless it is a file of its folder: a link's target
/// is not read, and a named pipe, which would block the open, is not opened.
fn is_settled_save(path: &Path) -> bool {
    if !is_regular_file(path) {
        return false;
    }
    let has_tables = matches!(header_of(path), Ok(Some(header)) if header.has_tables());
    let journal = sidecar(path, "-journal");
    let no_hot_journal = is_absent(&journal)
        || (is_regular_file(&journal) && matches!(is_hot_journal(&journal), Ok(false)));
    has_tables && no_hot_journal && is_absent(&sidecar(path, "-wal"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save_copy::tests::{career, play_on};
    use crate::save_copy::{CopySource, copy_saves_into};
    use crate::save_manager::SaveManager;
    use std::fs;
    use std::path::{Path, PathBuf};

    const LATER: &str = "2099-03-01T18:00:00+00:00";

    /// A second career keeps its name here: these tests never look at it.
    fn same_name(name: &str, _channel: &str, _played: &str) -> String {
        name.to_string()
    }

    /// Two builds' saves folders: `owner` made the career "Treble", and `other` copied it.
    struct Builds {
        owner: tempfile::TempDir,
        other: tempfile::TempDir,
        file: String,
    }

    impl Builds {
        fn owner_index(&self) -> Vec<SaveEntry> {
            SaveManager::init(self.owner.path())
                .unwrap()
                .load_saves()
                .unwrap()
        }

        fn other_index(&self) -> Vec<SaveEntry> {
            SaveManager::init(self.other.path())
                .unwrap()
                .load_saves()
                .unwrap()
        }

        fn copy_there(&self) -> PathBuf {
            self.other.path().join(&self.file)
        }
    }

    fn copied_to_the_other_build() -> Builds {
        let owner = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let id = SaveManager::init(owner.path())
            .unwrap()
            .create_save(&career(), "Treble")
            .unwrap();
        let mut there = SaveManager::init(other.path()).unwrap();
        let report = copy_saves_into(
            &mut there,
            CopySource {
                saves_dir: owner.path(),
                channel: "stable",
                name_second_career: same_name,
            },
        );
        assert_eq!(report.copied.len(), 1, "the other build copied the career");
        Builds {
            owner,
            other,
            file: format!("{id}.db"),
        }
    }

    const LATER_STILL: &str = "2099-04-12T21:30:00+00:00";

    /// Rewrite `dir`'s entry for `db_filename` as a build before #583's copy record wrote it:
    /// nothing recorded of where the copy came from.
    fn forget_where_copied_from(dir: &Path, db_filename: &str) {
        let index_path = dir.join("save_index.json");
        let mut index: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&index_path).unwrap()).unwrap();
        let entry = index["saves"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|entry| entry["db_filename"] == db_filename)
            .unwrap();
        entry
            .as_object_mut()
            .unwrap()
            .remove("copied_from_played_at");
        fs::write(&index_path, serde_json::to_string(&index).unwrap()).unwrap();
    }

    /// Given a career the other build copied, after which the player played on here, and then
    /// later still on the copy there,
    /// when this build lists its careers played on there,
    /// then it is not listed: the copy there never had the play here, which deleting the career
    /// here would lose.
    #[test]
    fn a_career_played_on_in_both_builds_since_the_copy_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.owner.path(), &builds.file, LATER);
        play_on(builds.other.path(), &builds.file, LATER_STILL);

        assert!(
            played_on_there(
                &builds.owner_index(),
                builds.owner.path(),
                builds.other.path()
            )
            .is_empty()
        );
    }

    /// Given a copy the player played on in the build that made it, after which the career it
    /// came from was played on later still,
    /// when the build with the copy lists its careers played on in the other,
    /// then it is not listed: the career there never had the play on the copy.
    #[test]
    fn a_copy_played_on_in_both_builds_since_it_was_made_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        play_on(builds.owner.path(), &builds.file, LATER_STILL);

        assert!(
            played_on_there(
                &builds.other_index(),
                builds.other.path(),
                builds.owner.path()
            )
            .is_empty()
        );
    }

    /// Given a copy there made by a build that recorded nothing of where it came from, and
    /// played on there since,
    /// when this build lists its careers played on there,
    /// then it is not listed: nothing shows the copy holds everything here.
    #[test]
    fn a_copy_that_records_no_source_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        forget_where_copied_from(builds.other.path(), &builds.file);

        assert!(
            played_on_there(
                &builds.owner_index(),
                builds.owner.path(),
                builds.other.path()
            )
            .is_empty()
        );
    }

    /// Given a copy there played on since, whose file was then cut short on disk: its header and
    /// the other build's index entry are as they were,
    /// when this build lists its careers played on there,
    /// then it is not listed: the copy would not load, and the career here is the one left.
    #[test]
    fn a_copy_cut_short_on_disk_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        fs::OpenOptions::new()
            .write(true)
            .open(builds.copy_there())
            .unwrap()
            .set_len(100)
            .unwrap();

        assert!(
            played_on_there(
                &builds.owner_index(),
                builds.owner.path(),
                builds.other.path()
            )
            .is_empty()
        );
    }

    /// Given a copy there played on since, whose file there is a link to the save kept elsewhere,
    /// when this build lists its careers played on there,
    /// then it is not listed: a journal beside the link says nothing of the file it points to.
    #[cfg(unix)]
    #[test]
    fn a_copy_that_is_a_link_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        let elsewhere = tempfile::tempdir().unwrap();
        let kept = elsewhere.path().join(&builds.file);
        fs::rename(builds.copy_there(), &kept).unwrap();
        std::os::unix::fs::symlink(&kept, builds.copy_there()).unwrap();

        assert!(
            played_on_there(
                &builds.owner_index(),
                builds.owner.path(),
                builds.other.path()
            )
            .is_empty()
        );
    }

    /// Move `path` into a folder elsewhere and leave a link to it in its place.
    #[cfg(unix)]
    fn link_from_elsewhere(path: &Path, elsewhere: &Path) {
        let kept = elsewhere.join(path.file_name().unwrap());
        fs::rename(path, &kept).unwrap();
        std::os::unix::fs::symlink(&kept, path).unwrap();
    }

    /// A link at `path` to a file elsewhere that starts with a zero byte: read through the link,
    /// a journal that is not hot.
    #[cfg(unix)]
    fn link_to_a_cold_journal(path: &Path, elsewhere: &Path) {
        let kept = elsewhere.join("cold-journal");
        fs::write(&kept, [0u8; 8]).unwrap();
        std::os::unix::fs::symlink(&kept, path).unwrap();
    }

    /// Whether `builds`' career is listed as played on in the other build.
    fn listed_from_owner(builds: &Builds) -> bool {
        !played_on_there(
            &builds.owner_index(),
            builds.owner.path(),
            builds.other.path(),
        )
        .is_empty()
    }

    /// Given a copy there played on since, whose build's index there is a link to a file
    /// elsewhere,
    /// when this build lists its careers played on there,
    /// then it is not listed: an index outside that folder says nothing of the saves in it.
    #[cfg(unix)]
    #[test]
    fn a_copy_whose_index_there_is_a_link_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        assert!(
            listed_from_owner(&builds),
            "listed before the index is linked"
        );
        let elsewhere = tempfile::tempdir().unwrap();
        link_from_elsewhere(
            &builds.other.path().join("save_index.json"),
            elsewhere.path(),
        );

        assert!(!listed_from_owner(&builds));
    }

    /// Given a copy there played on since, with a link beside it as its journal, to a file
    /// elsewhere that reads as a journal that is not hot,
    /// when this build lists its careers played on there,
    /// then it is not listed: only a journal that is a file of that folder can be read as settled.
    #[cfg(unix)]
    #[test]
    fn a_copy_whose_journal_there_is_a_link_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        let elsewhere = tempfile::tempdir().unwrap();
        link_to_a_cold_journal(&sidecar(&builds.copy_there(), "-journal"), elsewhere.path());

        assert!(!listed_from_owner(&builds));
    }

    /// Given a copy there played on since, whose career here has a link beside it as its journal,
    /// to a file elsewhere that reads as a journal that is not hot,
    /// when this build lists its careers played on there,
    /// then it is not listed.
    #[cfg(unix)]
    #[test]
    fn a_career_whose_journal_here_is_a_link_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        let elsewhere = tempfile::tempdir().unwrap();
        let here = builds.owner.path().join(&builds.file);
        link_to_a_cold_journal(&sidecar(&here, "-journal"), elsewhere.path());

        assert!(!listed_from_owner(&builds));
    }

    /// Put a named pipe at `path` in place of its file: opening it to read waits for a writer
    /// that never comes.
    #[cfg(unix)]
    fn pipe_at(path: &Path) {
        fs::remove_file(path).unwrap();
        let made = std::process::Command::new("mkfifo")
            .arg(path)
            .status()
            .unwrap();
        assert!(made.success(), "mkfifo {}", path.display());
    }

    /// Whether `builds`' career is listed, or `None` when the listing has not answered within a
    /// few seconds (it is waiting on something that will not come).
    #[cfg(unix)]
    fn listed_in_time(builds: Builds) -> Option<bool> {
        let (sent, received) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sent.send(listed_from_owner(&builds));
        });
        received
            .recv_timeout(std::time::Duration::from_secs(5))
            .ok()
    }

    /// Given a copy there played on since, whose file there has been replaced by a named pipe,
    /// when this build lists its careers played on there,
    /// then the list answers, without it: nothing that is not a file of that folder is opened.
    #[cfg(unix)]
    #[test]
    fn a_copy_that_is_a_pipe_there_is_not_opened() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        pipe_at(&builds.copy_there());

        assert_eq!(listed_in_time(builds), Some(false));
    }

    /// Given a copy there played on since, whose career's file here has been replaced by a named
    /// pipe,
    /// when this build lists its careers played on there,
    /// then the list answers, without it.
    #[cfg(unix)]
    #[test]
    fn a_career_that_is_a_pipe_here_is_not_opened() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        pipe_at(&builds.owner.path().join(&builds.file));

        assert_eq!(listed_in_time(builds), Some(false));
    }

    /// Given a copy there played on since, with a link that points nowhere beside it as its
    /// write-ahead log,
    /// when this build lists its careers played on there,
    /// then it is not listed: anything at a log's name fails closed, a broken link included.
    #[cfg(unix)]
    #[test]
    fn a_copy_with_a_broken_link_as_its_log_there_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        let nowhere = builds.other.path().join("gone");
        std::os::unix::fs::symlink(&nowhere, sidecar(&builds.copy_there(), "-wal")).unwrap();

        assert!(!listed_from_owner(&builds));
    }

    fn names(listed: &[PlayedOnThere]) -> Vec<&str> {
        listed.iter().map(|career| career.name.as_str()).collect()
    }

    /// Given a career the other build copied and the player then played on there,
    /// when this build lists its careers played on there,
    /// then that career is listed, with when it was last played on each side.
    #[test]
    fn a_career_played_on_there_since_is_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        let here = builds.owner_index();

        let listed = played_on_there(&here, builds.owner.path(), builds.other.path());

        assert_eq!(names(&listed), vec!["Treble"]);
        assert_eq!(listed[0].save_id, here[0].id);
        assert_eq!(listed[0].last_played_here, here[0].last_played_at);
        assert_eq!(listed[0].last_played_there, LATER);
    }

    /// Given a copy neither build has played since (the same last-played time on both sides),
    /// when each build lists its careers played on in the other,
    /// then neither lists it: were it listed in both, both could delete it, and it would be
    /// gone from both.
    #[test]
    fn a_copy_played_in_neither_build_since_is_listed_in_neither() {
        let builds = copied_to_the_other_build();

        assert!(
            played_on_there(
                &builds.owner_index(),
                builds.owner.path(),
                builds.other.path()
            )
            .is_empty()
        );
        assert!(
            played_on_there(
                &builds.other_index(),
                builds.other.path(),
                builds.owner.path()
            )
            .is_empty()
        );
    }

    /// Given a career the player carried on with here after the other build copied it,
    /// when each build lists its careers played on in the other,
    /// then this build does not list it, and the other build does: only the one behind lists it.
    #[test]
    fn only_the_build_that_is_behind_lists_a_career() {
        let builds = copied_to_the_other_build();
        play_on(builds.owner.path(), &builds.file, LATER);

        assert!(
            played_on_there(
                &builds.owner_index(),
                builds.owner.path(),
                builds.other.path()
            )
            .is_empty()
        );
        assert_eq!(
            names(&played_on_there(
                &builds.other_index(),
                builds.other.path(),
                builds.owner.path()
            )),
            vec!["Treble"]
        );
    }

    /// Given a career here that the other build never copied,
    /// when this build lists its careers played on there,
    /// then it is not listed.
    #[test]
    fn a_career_the_other_build_does_not_have_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        SaveManager::init(builds.owner.path())
            .unwrap()
            .create_save(&career(), "Only Here")
            .unwrap();

        let listed = played_on_there(
            &builds.owner_index(),
            builds.owner.path(),
            builds.other.path(),
        );

        assert_eq!(names(&listed), vec!["Treble"]);
    }

    /// Given a copy the other build's index lists as played on, but whose file is gone,
    /// when this build lists its careers played on there,
    /// then it is not listed: there is no copy to fall back on.
    #[test]
    fn a_copy_whose_file_is_gone_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        fs::remove_file(builds.copy_there()).unwrap();

        assert!(
            played_on_there(
                &builds.owner_index(),
                builds.owner.path(),
                builds.other.path()
            )
            .is_empty()
        );
    }

    /// Given a copy played on there that is not an SQLite save any more,
    /// when this build lists its careers played on there,
    /// then it is not listed.
    #[test]
    fn a_copy_that_is_not_a_save_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        fs::write(builds.copy_there(), b"not a database").unwrap();

        assert!(
            played_on_there(
                &builds.owner_index(),
                builds.owner.path(),
                builds.other.path()
            )
            .is_empty()
        );
    }

    /// Given a copy played on there with a write under way beside it (a hot rollback journal),
    /// when this build lists its careers played on there,
    /// then it is not listed: the copy may be rolled back to before that play.
    #[test]
    fn a_copy_with_a_write_under_way_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        let mut journal = builds.copy_there().into_os_string();
        journal.push("-journal");
        fs::write(&journal, [0xd9, 0xd5, 0x05, 0xf9]).unwrap();

        assert!(
            played_on_there(
                &builds.owner_index(),
                builds.owner.path(),
                builds.other.path()
            )
            .is_empty()
        );
    }

    /// Given a copy played on there with a write-ahead log beside it (a write not yet
    /// checkpointed into the file),
    /// when this build lists its careers played on there,
    /// then it is not listed.
    #[test]
    fn a_copy_with_a_write_ahead_log_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        let mut wal = builds.copy_there().into_os_string();
        wal.push("-wal");
        fs::write(&wal, b"pending").unwrap();

        assert!(
            played_on_there(
                &builds.owner_index(),
                builds.owner.path(),
                builds.other.path()
            )
            .is_empty()
        );
    }

    /// Given a copy whose last-played time there cannot be read as a time,
    /// when this build lists its careers played on there,
    /// then it is not listed: with no telling whether it was played on, it is never later.
    #[test]
    fn a_copy_with_an_unreadable_play_time_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, "last Tuesday");

        assert!(
            played_on_there(
                &builds.owner_index(),
                builds.owner.path(),
                builds.other.path()
            )
            .is_empty()
        );
    }

    /// Given a career played on there and copied back here as a second career (#583, E2-1b),
    /// when this build lists its careers played on there,
    /// then only the original is listed: the second career has an id of its own, which the
    /// other build does not have.
    #[test]
    fn a_second_career_never_matches_the_career_there() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        let mut here = SaveManager::init(builds.owner.path()).unwrap();
        let back = copy_saves_into(
            &mut here,
            CopySource {
                saves_dir: builds.other.path(),
                channel: "nightly",
                name_second_career: |_, _, _| "Treble (nightly)".to_string(),
            },
        );
        assert_eq!(
            back.copied_as_new.len(),
            1,
            "the play there came back as a second career"
        );

        let listed = played_on_there(
            &builds.owner_index(),
            builds.owner.path(),
            builds.other.path(),
        );

        assert_eq!(names(&listed), vec!["Treble"]);
    }

    /// Given the other build's index naming a file outside its saves folder,
    /// when this build lists its careers played on there,
    /// then nothing outside that folder is read, and the career is not listed.
    #[test]
    fn a_copy_named_outside_the_other_folder_is_not_listed() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        let index_path = builds.other.path().join("save_index.json");
        let mut index: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&index_path).unwrap()).unwrap();
        let outside = builds.owner.path().join(&builds.file);
        index["saves"][0]["db_filename"] = outside.to_string_lossy().into_owned().into();
        fs::write(&index_path, serde_json::to_string(&index).unwrap()).unwrap();
        fs::remove_file(builds.copy_there()).unwrap();

        assert!(
            played_on_there(
                &builds.owner_index(),
                builds.owner.path(),
                builds.other.path()
            )
            .is_empty()
        );
    }

    /// Given a career played on there,
    /// when this build lists its careers played on there,
    /// then nothing in the other build's folder is created, removed or changed.
    #[test]
    fn listing_never_writes_the_other_folder() {
        let builds = copied_to_the_other_build();
        play_on(builds.other.path(), &builds.file, LATER);
        let snapshot = |dir: &Path| {
            let mut files: Vec<(String, Vec<u8>)> = fs::read_dir(dir)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .map(|path| {
                    let name = path.file_name().unwrap().to_string_lossy().into_owned();
                    (name, fs::read(&path).unwrap_or_default())
                })
                .collect();
            files.sort();
            files
        };
        let before = snapshot(builds.other.path());

        let listed = played_on_there(
            &builds.owner_index(),
            builds.owner.path(),
            builds.other.path(),
        );

        assert_eq!(names(&listed), vec!["Treble"]);
        assert_eq!(snapshot(builds.other.path()), before);
    }

    /// Given a career played on elsewhere, when checking whether the other copy
    /// includes this one, then the recorded source must match the local text exactly.
    #[test]
    fn a_change_of_utc_suffix_breaks_the_link_to_the_recorded_source() {
        let builds = copied_to_the_other_build();
        let mut own = builds.owner_index().remove(0);
        let mut other = builds.other_index().remove(0);
        other.last_played_at = LATER.into();
        for (local, alternate) in [("Z", "+00:00"), ("+00:00", "Z")] {
            own.last_played_at = format!("2026-07-01T00:00:00{local}");
            other.copied_from_played_at = own.last_played_at.clone();
            assert!(holds_everything_here(&own, &other));
            other.copied_from_played_at = format!("2026-07-01T00:00:00{alternate}");
            assert!(!holds_everything_here(&own, &other));
        }
    }
}
