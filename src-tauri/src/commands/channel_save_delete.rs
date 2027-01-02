//! The owner's delete offer (#583, slice E2-2): Settings lists the careers here that the other
//! build has played on since it copied them, and deletes one here at the player's word.
//!
//! Which careers qualify is `db::played_on_there`, read-only on the other build's folder. A
//! delete checks again, for that one career, under this build's save manager lock and import
//! lock, and goes through `delete_save_internal`, so this build's own folder is the only one
//! written. The career open in this window is never deleted.

use std::sync::Arc;

use db::played_on_there::{played_on_there, PlayedOnThere};
use db::save_manager::SaveManager;
use ofm_core::state::StateManager;
use serde::Serialize;
use tauri::State;
use ts_rs::TS;

use super::channel_save_copy::{lock_import, DataFolders};
use super::game::{delete_save_internal, map_save_manager_lock_error};
use crate::release_channel::ReleaseChannel;
use crate::SaveManagerState;

/// The careers here that the other build has played on since, and which build that is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct CareersPlayedOnThere {
    pub there: ReleaseChannel,
    pub careers: Vec<PlayedOnThere>,
}

/// What a delete did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum DeleteHereOutcome {
    Deleted,
    /// The save or its index entry was already gone when the player confirmed.
    Missing,
    /// The career is open in this window, so it stays.
    StillOpen,
    /// No longer played on there more recently than here (played on here since the list was
    /// read, or the copy there is gone or mid-write), so it stays.
    NotPlayedOnThere,
}

/// Settings' list, or `None` when the other build has no saves folder on this machine.
pub(crate) fn careers_played_on_there_internal(
    folders: &DataFolders,
    own_saves: &mut SaveManager,
) -> Result<Option<CareersPlayedOnThere>, String> {
    let there = folders.other_saves();
    if !there.is_dir() {
        return Ok(None);
    }
    // Viewing the offer must leave both folders alone, even with a missing index.
    let here = own_saves.saves_on_disk()?;
    Ok(Some(CareersPlayedOnThere {
        there: folders.channel().other(),
        careers: played_on_there(&here, own_saves.saves_dir(), &there),
    }))
}

/// Delete `save_id` here if, checked again now, the other build has played it on since.
pub(crate) fn delete_career_played_on_there_internal(
    folders: &DataFolders,
    state: &StateManager,
    own_saves: &mut SaveManager,
    save_id: &str,
) -> Result<DeleteHereOutcome, String> {
    // Held to the end, so a copy in another window of this build cannot land between the check
    // and the delete.
    let _import_lock = lock_import(folders)?;
    if state.get_save_id().as_deref() == Some(save_id) {
        return Ok(DeleteHereOutcome::StillOpen);
    }
    // Afresh: another window of this build may have saved the career since this one read its
    // list. A save made after this read is not held back by the import lock, which ordinary
    // saving does not take; the window that remains is the delete itself.
    let here = own_saves.saves_on_disk()?;
    let Some(entry) = here.iter().find(|entry| entry.id == save_id) else {
        return Ok(DeleteHereOutcome::Missing);
    };
    if played_on_there(
        std::slice::from_ref(entry),
        own_saves.saves_dir(),
        &folders.other_saves(),
    )
    .is_empty()
    {
        return Ok(if entry.file_is_missing(own_saves.saves_dir()) {
            DeleteHereOutcome::Missing
        } else {
            DeleteHereOutcome::NotPlayedOnThere
        });
    }
    // Select the file from the current listing before deleting it.
    own_saves.reread_index()?;
    Ok(if delete_save_internal(state, own_saves, save_id)? {
        DeleteHereOutcome::Deleted
    } else {
        DeleteHereOutcome::Missing
    })
}

#[tauri::command]
pub async fn careers_played_on_there(
    app: tauri::AppHandle,
    sm_state: State<'_, Arc<SaveManagerState>>,
) -> Result<Option<CareersPlayedOnThere>, String> {
    let folders = DataFolders::of(&app)?;
    let mut own_saves = map_save_manager_lock_error(sm_state.0.lock())?;
    careers_played_on_there_internal(&folders, &mut own_saves)
}

#[tauri::command]
pub async fn delete_career_played_on_there(
    app: tauri::AppHandle,
    state: State<'_, Arc<StateManager>>,
    sm_state: State<'_, Arc<SaveManagerState>>,
    save_id: String,
) -> Result<DeleteHereOutcome, String> {
    log::info!("[cmd] delete_career_played_on_there: save_id={save_id}");
    let folders = DataFolders::of(&app)?;
    let mut own_saves = map_save_manager_lock_error(sm_state.0.lock())?;
    delete_career_played_on_there_internal(&folders, &state, &mut own_saves, &save_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::channel_save_copy::{
        channel_save_copy_plan_internal, copy_other_channel_saves_internal,
    };
    use crate::commands::settings::clear_all_saves_internal;
    use crate::release_channel::{NIGHTLY_IDENTIFIER, STABLE_IDENTIFIER};
    use domain::date::Day;
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;
    use std::path::{Path, PathBuf};

    const LATER: &str = "2099-03-01T18:00:00+00:00";

    /// Both builds' data folders under one temporary root, as Tauri lays them out.
    struct Machine {
        root: tempfile::TempDir,
    }

    impl Machine {
        fn new() -> Self {
            Self {
                root: tempfile::tempdir().unwrap(),
            }
        }

        fn folders(&self, channel: ReleaseChannel) -> DataFolders {
            DataFolders::under(self.root.path(), channel)
        }

        fn saves_dir(&self, channel: ReleaseChannel) -> PathBuf {
            let identifier = match channel {
                ReleaseChannel::Stable => STABLE_IDENTIFIER,
                ReleaseChannel::Nightly => NIGHTLY_IDENTIFIER,
            };
            self.root.path().join(identifier).join("saves")
        }

        fn saves(&self, channel: ReleaseChannel) -> SaveManager {
            SaveManager::init(&self.saves_dir(channel)).unwrap()
        }
    }

    fn career() -> Game {
        let start = Day::from_ymd(2026, 7, 1).unwrap().midnight();
        let manager = domain::manager::Manager::new(
            "mgr-user".to_string(),
            "Ada".to_string(),
            "Lovelace".to_string(),
            "1990-01-15".to_string(),
            "GB".to_string(),
        );
        Game::new(
            GameClock::new(start),
            manager,
            vec![],
            vec![],
            vec![],
            vec![],
        )
    }

    /// The player carries on with `save_id` in the build that owns `saves_dir`, until `at`.
    fn play_on(saves_dir: &Path, save_id: &str, at: &str) {
        let save = db::game_database::GameDatabase::open(&saves_dir.join(format!("{save_id}.db")))
            .unwrap();
        save.conn()
            .execute("UPDATE game_meta SET last_played_at = ?1", [at])
            .unwrap();
        drop(save);
        let index_path = saves_dir.join("save_index.json");
        let mut index: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&index_path).unwrap()).unwrap();
        for entry in index["saves"].as_array_mut().unwrap() {
            if entry["id"] == save_id {
                entry["last_played_at"] = at.into();
                // As saving does once it has written the file.
                entry["checksum"] =
                    db::save_index::compute_checksum(&saves_dir.join(format!("{save_id}.db")))
                        .unwrap()
                        .into();
            }
        }
        std::fs::write(&index_path, serde_json::to_string(&index).unwrap()).unwrap();
    }

    /// A stable career "Treble" that the nightly copied, and the player then played on there.
    fn played_on_in_the_nightly(machine: &Machine) -> String {
        let id = machine
            .saves(ReleaseChannel::Stable)
            .create_save(&career(), "Treble")
            .unwrap();
        let nightly = machine.folders(ReleaseChannel::Nightly);
        let report = copy_other_channel_saves_internal(
            &nightly,
            &mut machine.saves(ReleaseChannel::Nightly),
        )
        .unwrap();
        assert_eq!(report.copied.len(), 1, "the nightly copied the career");
        play_on(&machine.saves_dir(ReleaseChannel::Nightly), &id, LATER);
        id
    }

    /// Given a career played on in the nightly, when stable clears its saves,
    /// then Delete here drops it and Copy offers it under its original name again.
    #[test]
    fn clearing_removes_the_delete_offer_and_restores_the_original_copy_offer() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        let stable = machine.folders(ReleaseChannel::Stable);
        let mut saves = machine.saves(ReleaseChannel::Stable);
        let before = channel_save_copy_plan_internal(&stable, &mut saves)
            .unwrap()
            .unwrap()
            .plan;
        let file = format!("{id}.db");
        assert_eq!(before.played_since[0].db_filename, file);
        assert_eq!(stable_list(&machine).careers[0].save_id, id);

        clear_all_saves_internal(&StateManager::new(), &mut saves, &stable).unwrap();

        let after = channel_save_copy_plan_internal(&stable, &mut saves)
            .unwrap()
            .unwrap()
            .plan;
        assert!(after.played_since.is_empty());
        assert_eq!(after.copyable.len(), 1);
        assert_eq!(after.copyable[0].db_filename, file);
        let list = careers_played_on_there_internal(&stable, &mut saves)
            .unwrap()
            .unwrap();
        assert!(list.careers.is_empty());
    }

    // Keep the actual database and rollback journal at the point SQLite has
    // spilled uncommitted pages. Closing the connection would undo the write.
    fn interrupt_save(file: &Path) -> PathBuf {
        let journal = file.with_extension("db-journal");
        let before = std::fs::read(file).unwrap();
        let writer = db::game_database::GameDatabase::open(file).unwrap();
        writer
            .conn()
            .execute_batch(
                "PRAGMA journal_mode = DELETE;
                 PRAGMA synchronous = FULL;
                 PRAGMA cache_size = 1;
                 BEGIN IMMEDIATE;
                 UPDATE game_meta SET last_played_at = 'unfinished';
                 CREATE TABLE unfinished (data BLOB);
                 INSERT INTO unfinished VALUES (zeroblob(262144));",
            )
            .unwrap();
        let pages = std::fs::read(file).unwrap();
        let rollback = std::fs::read(&journal).unwrap();
        assert!(pages != before, "SQLite spilled no pages");
        assert!(rollback.starts_with(HOT_JOURNAL));
        writer.conn().execute_batch("ROLLBACK").unwrap();
        drop(writer);
        std::fs::write(file, pages).unwrap();
        std::fs::write(&journal, rollback).unwrap();
        journal
    }

    fn copy_back_and_check_play_time(machine: &Machine, id: &str) {
        let stable = machine.folders(ReleaseChannel::Stable);
        let mut saves = machine.saves(ReleaseChannel::Stable);
        let report = copy_other_channel_saves_internal(&stable, &mut saves).unwrap();
        assert_eq!(report.copied.len(), 1, "{:?}", report.failed);
        let reader = machine.saves(ReleaseChannel::Stable);
        let file = reader.save_db_path(id).unwrap();
        let copy = db::game_database::GameDatabase::open(&file).unwrap();
        let played: String = copy
            .conn()
            .query_row("SELECT last_played_at FROM game_meta", [], |row| row.get(0))
            .unwrap();
        assert_eq!(played, LATER);
    }

    /// Given a stable save interrupted after spilling pages, when it is cleared
    /// and copied back, then the nightly progress survives the first opening.
    #[test]
    fn clearing_a_crashed_save_then_copying_it_back_keeps_the_nightly_progress() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        let stable = machine.folders(ReleaseChannel::Stable);
        let mut saves = machine.saves(ReleaseChannel::Stable);
        let file = saves.save_db_path(&id).unwrap();
        let journal = interrupt_save(&file);

        clear_all_saves_internal(&StateManager::new(), &mut saves, &stable).unwrap();

        assert!(!file.exists());
        assert!(!journal.exists());
        copy_back_and_check_play_time(&machine, &id);
    }

    /// Given a hot journal left by an older build, when the career is copied
    /// back, then the nightly progress loads and the original journal is kept.
    #[test]
    fn copying_beside_an_old_hot_journal_preserves_its_bytes_and_the_nightly_progress() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        let mut saves = machine.saves(ReleaseChannel::Stable);
        let file = saves.save_db_path(&id).unwrap();
        let journal = interrupt_save(&file);
        let rollback = std::fs::read(&journal).unwrap();
        saves.delete_save(&id).unwrap();
        std::fs::write(&journal, &rollback).unwrap();

        copy_back_and_check_play_time(&machine, &id);

        assert!(!journal.exists());
        assert_eq!(
            std::fs::read(file.with_extension("db-journal.leftover")).unwrap(),
            rollback
        );
    }

    fn listed_ids(manager: &mut SaveManager) -> Vec<String> {
        manager
            .load_saves()
            .unwrap()
            .into_iter()
            .map(|entry| entry.id)
            .collect()
    }

    /// Given a stable career the nightly copied and the player played on there,
    /// when the stable build's Settings asks for its careers played on in the other build,
    /// then that career is listed, and the list names the nightly.
    #[test]
    fn settings_lists_a_career_played_on_in_the_nightly() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        let stable = machine.folders(ReleaseChannel::Stable);

        let list =
            careers_played_on_there_internal(&stable, &mut machine.saves(ReleaseChannel::Stable))
                .unwrap()
                .expect("the nightly has a saves folder");

        assert_eq!(list.there, ReleaseChannel::Nightly);
        let ids: Vec<&str> = list.careers.iter().map(|c| c.save_id.as_str()).collect();
        assert_eq!(ids, vec![id.as_str()]);
    }

    /// Given a stable build on a machine where the nightly never ran,
    /// when Settings asks for its careers played on in the other build,
    /// then there is no list, and Settings shows no section.
    #[test]
    fn no_list_when_the_other_build_has_no_saves() {
        let machine = Machine::new();
        machine
            .saves(ReleaseChannel::Stable)
            .create_save(&career(), "Treble")
            .unwrap();
        let stable = machine.folders(ReleaseChannel::Stable);

        let list =
            careers_played_on_there_internal(&stable, &mut machine.saves(ReleaseChannel::Stable))
                .unwrap();

        assert_eq!(list, None);
    }

    /// Given a stable career the nightly copied, which neither build has played since,
    /// when each build's Settings asks for its careers played on in the other,
    /// then neither lists it, so the two builds can never both delete it.
    #[test]
    fn neither_build_lists_a_copy_neither_has_played_since() {
        let machine = Machine::new();
        machine
            .saves(ReleaseChannel::Stable)
            .create_save(&career(), "Treble")
            .unwrap();
        let nightly = machine.folders(ReleaseChannel::Nightly);
        copy_other_channel_saves_internal(&nightly, &mut machine.saves(ReleaseChannel::Nightly))
            .unwrap();

        for channel in [ReleaseChannel::Stable, ReleaseChannel::Nightly] {
            let list = careers_played_on_there_internal(
                &machine.folders(channel),
                &mut machine.saves(channel),
            )
            .unwrap()
            .expect("both builds have a saves folder");
            assert!(
                list.careers.is_empty(),
                "{channel:?} lists the unplayed copy"
            );
        }
    }

    /// Given a checked delete offer and both locks held by the deleting window,
    /// when another window saves before removal, then the file at risk already holds new play.
    #[test]
    fn even_both_locks_let_a_save_overtake_the_delete_check() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        let stable = machine.folders(ReleaseChannel::Stable);
        let folder = machine.saves_dir(ReleaseChannel::Stable);
        let mut other = machine.saves(ReleaseChannel::Stable);
        other.guard_index_writes_with(stable.lock_file());
        let _import = lock_import(&stable).unwrap();
        let index_lock = std::fs::File::create(folder.join("save_index.lock")).unwrap();
        index_lock.try_lock().unwrap();
        assert_eq!(stable_list(&machine).careers[0].save_id, id);
        let checked = other.list_saves()[0].clone();

        let mut game = career();
        game.manager.first_name = "Grace".to_string();
        game.manager.refresh_display_name();
        other.save_game(&game, &id).unwrap();

        let fresh = machine.saves(ReleaseChannel::Stable);
        let saved = &fresh.list_saves()[0];
        assert_eq!(saved.db_filename, checked.db_filename);
        assert_ne!(saved.checksum, checked.checksum);
        assert_eq!(
            saved.checksum,
            db::save_index::compute_checksum(&folder.join(&saved.db_filename)).unwrap()
        );
        assert_eq!(saved.manager_name, "Grace Lovelace");
        assert!(stable_list(&machine).careers.is_empty());
    }

    /// Given a stable build configured with its import lock, when the player accepts the
    /// delete offer under that lock, then deletion takes its own index lock and succeeds.
    #[test]
    fn an_offer_deletes_under_a_separate_index_lock() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        let stable = machine.folders(ReleaseChannel::Stable);
        let mut saves = machine.saves(ReleaseChannel::Stable);
        saves.guard_index_writes_with(stable.lock_file());
        let folder = machine.saves_dir(ReleaseChannel::Stable);
        let lock = folder.join("save_index.lock");
        if lock.exists() {
            std::fs::remove_file(&lock).unwrap();
        }

        let outcome =
            delete_career_played_on_there_internal(&stable, &StateManager::new(), &mut saves, &id)
                .unwrap();

        assert_eq!(outcome, DeleteHereOutcome::Deleted);
        assert!(indexed_ids(&folder).is_empty());
        assert!(lock.is_file());
    }

    /// Given a stable career played on in the nightly,
    /// when the player deletes it from the stable build's Settings,
    /// then it is gone here, and the nightly's copy is untouched.
    #[test]
    fn deleting_removes_the_career_here_only() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        let nightly_copy = machine
            .saves_dir(ReleaseChannel::Nightly)
            .join(format!("{id}.db"));
        let copy_before = std::fs::read(&nightly_copy).unwrap();
        let mut stable_saves = machine.saves(ReleaseChannel::Stable);

        let outcome = delete_career_played_on_there_internal(
            &machine.folders(ReleaseChannel::Stable),
            &StateManager::new(),
            &mut stable_saves,
            &id,
        )
        .unwrap();

        assert_eq!(outcome, DeleteHereOutcome::Deleted);
        assert!(listed_ids(&mut stable_saves).is_empty());
        assert_eq!(std::fs::read(&nightly_copy).unwrap(), copy_before);
        assert_eq!(
            listed_ids(&mut machine.saves(ReleaseChannel::Nightly)),
            vec![id]
        );
    }

    /// Given a stable career listed as played on in the nightly, which the player then played on
    /// here (later still) before pressing delete,
    /// when the delete checks again,
    /// then the career stays here: it is no longer behind.
    #[test]
    fn a_career_played_on_here_since_the_list_was_read_stays() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        play_on(
            &machine.saves_dir(ReleaseChannel::Stable),
            &id,
            "2099-04-12T21:30:00+00:00",
        );
        let mut stable_saves = machine.saves(ReleaseChannel::Stable);

        let outcome = delete_career_played_on_there_internal(
            &machine.folders(ReleaseChannel::Stable),
            &StateManager::new(),
            &mut stable_saves,
            &id,
        )
        .unwrap();

        assert_eq!(outcome, DeleteHereOutcome::NotPlayedOnThere);
        assert_eq!(listed_ids(&mut stable_saves), vec![id]);
    }

    /// Given a stable career listed as played on in the nightly, and this window's list of its
    /// own careers read before another window of the stable build (an MCP agent, say) played the
    /// career on here later still,
    /// when the delete checks again,
    /// then the career stays: the check reads this build's index afresh, not the list this
    /// window read before.
    #[test]
    fn a_career_another_window_played_on_here_since_stays() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        let mut stable_saves = machine.saves(ReleaseChannel::Stable);
        assert_eq!(listed_ids(&mut stable_saves), vec![id.clone()]);
        play_on(
            &machine.saves_dir(ReleaseChannel::Stable),
            &id,
            "2099-04-12T21:30:00+00:00",
        );

        let outcome = delete_career_played_on_there_internal(
            &machine.folders(ReleaseChannel::Stable),
            &StateManager::new(),
            &mut stable_saves,
            &id,
        )
        .unwrap();

        assert_eq!(outcome, DeleteHereOutcome::NotPlayedOnThere);
        assert!(machine
            .saves_dir(ReleaseChannel::Stable)
            .join(format!("{id}.db"))
            .exists());
    }

    /// Blank every entry's manager and club names in `saves_dir`'s index, as an index written
    /// before they were recorded has them: `load_saves` fills them in and writes the index.
    fn index_without_names(saves_dir: &Path) {
        let index_path = saves_dir.join("save_index.json");
        let mut index: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&index_path).unwrap()).unwrap();
        for entry in index["saves"].as_array_mut().unwrap() {
            entry["manager_name"] = "".into();
            entry["team_name"] = "".into();
        }
        std::fs::write(&index_path, index.to_string()).unwrap();
    }

    /// The ids `saves_dir`'s index lists on disk, sorted.
    fn indexed_ids(saves_dir: &Path) -> Vec<String> {
        let mut ids: Vec<String> = SaveManager::init(saves_dir)
            .unwrap()
            .list_saves()
            .iter()
            .map(|entry| entry.id.clone())
            .collect();
        ids.sort();
        ids
    }

    /// Given a window of the stable build that read its index while a career there had no names
    /// recorded, and another window of the stable build that then copied a nightly career in,
    /// when the first window's Settings lists its careers played on in the other build,
    /// then the copied career stays in the index: the list is read afresh and writes nothing.
    #[test]
    fn listing_keeps_a_career_another_window_copied_in() {
        let machine = Machine::new();
        let stable_dir = machine.saves_dir(ReleaseChannel::Stable);
        let legacy = machine
            .saves(ReleaseChannel::Stable)
            .create_save(&career(), "Legacy")
            .unwrap();
        index_without_names(&stable_dir);
        let copied = machine
            .saves(ReleaseChannel::Nightly)
            .create_save(&career(), "Treble")
            .unwrap();
        let stable = machine.folders(ReleaseChannel::Stable);
        let mut this_window = machine.saves(ReleaseChannel::Stable);
        let mut other_window = machine.saves(ReleaseChannel::Stable);
        let report = copy_other_channel_saves_internal(&stable, &mut other_window).unwrap();
        assert_eq!(report.copied.len(), 1);

        careers_played_on_there_internal(&stable, &mut this_window).unwrap();

        let mut expected = vec![legacy, copied];
        expected.sort();
        assert_eq!(indexed_ids(&stable_dir), expected);
    }

    /// Given a stable career played on in the nightly, whose index here is missing,
    /// when the stable build's Settings lists its careers played on in the other build,
    /// then the listing leaves the index missing.
    #[test]
    fn listing_writes_no_index_when_there_is_none() {
        let machine = Machine::new();
        played_on_in_the_nightly(&machine);
        let stable_dir = machine.saves_dir(ReleaseChannel::Stable);
        std::fs::remove_file(stable_dir.join("save_index.json")).unwrap();

        careers_played_on_there_internal(
            &machine.folders(ReleaseChannel::Stable),
            &mut machine.saves(ReleaseChannel::Stable),
        )
        .unwrap()
        .expect("a list");

        assert!(!stable_dir.join("save_index.json").exists());
    }

    /// Given a stable career played on in the nightly, a window of the stable build that read its
    /// index before another window copied a second nightly career in,
    /// when the first window deletes the career that is behind,
    /// then it is deleted and the copied career stays in the index: the delete writes the index
    /// from what is on disk.
    #[test]
    fn a_delete_keeps_a_career_another_window_copied_in() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        let stable_dir = machine.saves_dir(ReleaseChannel::Stable);
        let stable = machine.folders(ReleaseChannel::Stable);
        let mut this_window = machine.saves(ReleaseChannel::Stable);
        let second = machine
            .saves(ReleaseChannel::Nightly)
            .create_save(&career(), "Double")
            .unwrap();
        let report =
            copy_other_channel_saves_internal(&stable, &mut machine.saves(ReleaseChannel::Stable))
                .unwrap();
        assert!(
            report.copied.iter().any(|save| save.name == "Double"),
            "{report:?}"
        );

        let outcome = delete_career_played_on_there_internal(
            &stable,
            &StateManager::new(),
            &mut this_window,
            &id,
        )
        .unwrap();

        assert_eq!(outcome, DeleteHereOutcome::Deleted);
        let indexed = indexed_ids(&stable_dir);
        assert!(indexed.contains(&second), "{indexed:?}");
        assert!(!indexed.contains(&id), "{indexed:?}");
    }

    /// A stable career played on in the nightly, with `bytes` written beside its file here as
    /// `suffix` (`-wal` or `-journal`): a write under way, or one cut short, holding play the
    /// file and its index entry do not show yet.
    fn played_on_with_a_sidecar_here(machine: &Machine, suffix: &str, bytes: &[u8]) -> String {
        let id = played_on_in_the_nightly(machine);
        let file = machine
            .saves_dir(ReleaseChannel::Stable)
            .join(format!("{id}.db{suffix}"));
        std::fs::write(file, bytes).unwrap();
        id
    }

    fn stable_list(machine: &Machine) -> CareersPlayedOnThere {
        careers_played_on_there_internal(
            &machine.folders(ReleaseChannel::Stable),
            &mut machine.saves(ReleaseChannel::Stable),
        )
        .unwrap()
        .expect("a list")
    }

    fn delete_in_stable(machine: &Machine, id: &str) -> DeleteHereOutcome {
        delete_career_played_on_there_internal(
            &machine.folders(ReleaseChannel::Stable),
            &StateManager::new(),
            &mut machine.saves(ReleaseChannel::Stable),
            id,
        )
        .unwrap()
    }

    /// The first bytes of a rollback journal that SQLite has not yet cleared: a hot journal.
    const HOT_JOURNAL: &[u8] = &[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];

    /// Given a stable career played on in the nightly, with a write-ahead log beside its file
    /// here,
    /// when the stable build's Settings lists its careers played on in the other build,
    /// then it is not listed: the log may hold play the file here does not show yet.
    #[test]
    fn a_career_with_a_write_ahead_log_here_is_not_listed() {
        let machine = Machine::new();
        played_on_with_a_sidecar_here(&machine, "-wal", b"committed play");

        assert!(stable_list(&machine).careers.is_empty());
    }

    /// Given a stable career played on in the nightly, with a write-ahead log beside its file
    /// here,
    /// when the player deletes it,
    /// then it stays.
    #[test]
    fn a_career_with_a_write_ahead_log_here_is_not_deleted() {
        let machine = Machine::new();
        let id = played_on_with_a_sidecar_here(&machine, "-wal", b"committed play");

        assert_eq!(
            delete_in_stable(&machine, &id),
            DeleteHereOutcome::NotPlayedOnThere
        );
        assert!(machine
            .saves_dir(ReleaseChannel::Stable)
            .join(format!("{id}.db"))
            .exists());
    }

    /// Given a stable career played on in the nightly, with a hot journal beside its file here
    /// (a write cut short),
    /// when the stable build's Settings lists its careers played on in the other build,
    /// then it is not listed: the file here is mid-write.
    #[test]
    fn a_career_with_a_hot_journal_here_is_not_listed() {
        let machine = Machine::new();
        played_on_with_a_sidecar_here(&machine, "-journal", HOT_JOURNAL);

        assert!(stable_list(&machine).careers.is_empty());
    }

    /// Given a stable career played on in the nightly, with a hot journal beside its file here,
    /// when the player deletes it,
    /// then it stays.
    #[test]
    fn a_career_with_a_hot_journal_here_is_not_deleted() {
        let machine = Machine::new();
        let id = played_on_with_a_sidecar_here(&machine, "-journal", HOT_JOURNAL);

        assert_eq!(
            delete_in_stable(&machine, &id),
            DeleteHereOutcome::NotPlayedOnThere
        );
        assert!(machine
            .saves_dir(ReleaseChannel::Stable)
            .join(format!("{id}.db"))
            .exists());
    }

    /// The game wrote `save_id`'s file in `saves_dir`, played until `at`, and stopped before its
    /// index entry followed: the file is ahead of what the index says.
    fn write_without_index(saves_dir: &Path, save_id: &str, at: &str) {
        let save = db::game_database::GameDatabase::open(&saves_dir.join(format!("{save_id}.db")))
            .unwrap();
        save.conn()
            .execute("UPDATE game_meta SET last_played_at = ?1", [at])
            .unwrap();
    }

    /// Given a stable career played on in the nightly, whose file here a later save then wrote
    /// without its index entry following (the game stopped between the two),
    /// when the stable build's Settings lists its careers played on in the other build,
    /// then it is not listed: the file here may hold play the index here does not show.
    #[test]
    fn a_career_whose_file_here_is_ahead_of_its_index_is_not_listed() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        write_without_index(
            &machine.saves_dir(ReleaseChannel::Stable),
            &id,
            "2099-04-12T21:30:00+00:00",
        );

        let listed = careers_played_on_there_internal(
            &machine.folders(ReleaseChannel::Stable),
            &mut machine.saves(ReleaseChannel::Stable),
        )
        .unwrap()
        .expect("a list");

        assert!(listed.careers.is_empty(), "{listed:?}");
    }

    /// Given a stable career played on in the nightly, whose file here a later save then wrote
    /// without its index entry following,
    /// when the player deletes it,
    /// then it stays: the file here may hold the only copy of that play.
    #[test]
    fn a_career_whose_file_here_is_ahead_of_its_index_is_not_deleted() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        let stable_dir = machine.saves_dir(ReleaseChannel::Stable);
        write_without_index(&stable_dir, &id, "2099-04-12T21:30:00+00:00");
        let mut stable_saves = machine.saves(ReleaseChannel::Stable);

        let outcome = delete_career_played_on_there_internal(
            &machine.folders(ReleaseChannel::Stable),
            &StateManager::new(),
            &mut stable_saves,
            &id,
        )
        .unwrap();

        assert_eq!(outcome, DeleteHereOutcome::NotPlayedOnThere);
        assert!(stable_dir.join(format!("{id}.db")).exists());
    }

    /// Given a delete offer, when another window deletes the save before confirmation,
    /// then the old offer reports it missing.
    #[test]
    fn a_career_deleted_in_another_window_is_missing_here() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        let mut here = machine.saves(ReleaseChannel::Stable);
        assert_eq!(stable_list(&machine).careers[0].save_id, id);
        assert!(machine
            .saves(ReleaseChannel::Stable)
            .delete_save(&id)
            .unwrap());

        let outcome = delete_career_played_on_there_internal(
            &machine.folders(ReleaseChannel::Stable),
            &StateManager::new(),
            &mut here,
            &id,
        )
        .unwrap();

        assert_eq!(outcome, DeleteHereOutcome::Missing);
    }

    /// Given a stale index, when the local file is already gone, then it cannot be kept.
    #[test]
    fn a_missing_file_is_missing_even_if_still_indexed() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        let path = machine
            .saves(ReleaseChannel::Stable)
            .save_db_path(&id)
            .unwrap();
        std::fs::remove_file(path).unwrap();

        assert_eq!(delete_in_stable(&machine, &id), DeleteHereOutcome::Missing);
    }

    /// Given a stable career played on in the nightly, whose copy there was then removed,
    /// when the player deletes it here,
    /// then it stays: there is no copy to fall back on.
    #[test]
    fn a_career_whose_copy_there_is_gone_stays() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        std::fs::remove_file(
            machine
                .saves_dir(ReleaseChannel::Nightly)
                .join(format!("{id}.db")),
        )
        .unwrap();
        let mut stable_saves = machine.saves(ReleaseChannel::Stable);

        let outcome = delete_career_played_on_there_internal(
            &machine.folders(ReleaseChannel::Stable),
            &StateManager::new(),
            &mut stable_saves,
            &id,
        )
        .unwrap();

        assert_eq!(outcome, DeleteHereOutcome::NotPlayedOnThere);
        assert_eq!(listed_ids(&mut stable_saves), vec![id]);
    }

    /// Given a stable career played on in the nightly that is open in this window,
    /// when the player deletes it,
    /// then it stays.
    #[test]
    fn the_open_career_is_never_deleted() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        let state = StateManager::new();
        state.set_save_id(id.clone());
        let mut stable_saves = machine.saves(ReleaseChannel::Stable);

        let outcome = delete_career_played_on_there_internal(
            &machine.folders(ReleaseChannel::Stable),
            &state,
            &mut stable_saves,
            &id,
        )
        .unwrap();

        assert_eq!(outcome, DeleteHereOutcome::StillOpen);
        assert_eq!(listed_ids(&mut stable_saves), vec![id]);
    }

    /// Given another window of the stable build holding the import lock (a copy under way),
    /// when the player deletes a career played on in the nightly,
    /// then the delete is refused as busy, and the career stays.
    #[test]
    fn a_delete_waits_for_a_copy_under_way() {
        let machine = Machine::new();
        let id = played_on_in_the_nightly(&machine);
        let stable = machine.folders(ReleaseChannel::Stable);
        let _other_window = crate::commands::channel_save_copy::lock_import(&stable).unwrap();
        let mut stable_saves = machine.saves(ReleaseChannel::Stable);

        let result = delete_career_played_on_there_internal(
            &stable,
            &StateManager::new(),
            &mut stable_saves,
            &id,
        );

        assert_eq!(result, Err("be.error.saveCopy.busy".to_string()));
        assert_eq!(listed_ids(&mut stable_saves), vec![id]);
    }
}
