//! Each build's one-time offer to copy the other channel's saves (#583).
//!
//! Stable and nightly are separate installs with separate data folders. A fresh nightly starts
//! with no saves, and a player switching back to stable left careers in the nightly. When the
//! other build's folder has saves this build can open, the main menu asks once whether to copy
//! them, and Settings can copy them again later. The copy is in `db::save_copy`, which never
//! writes to the other build's folder; this module decides when to ask and remembers the answer.

use std::path::PathBuf;
use std::sync::Arc;

use db::save_copy::{
    copy_saves_into, copy_saves_into_offered, plan_save_copy, set_aside_played_since, CopySource,
    SaveCopyPlan, SaveCopyReport,
};
use db::save_manager::SaveManager;
use serde::{Deserialize, Serialize};
use tauri::{Manager, State};
use ts_rs::TS;

use super::game::map_save_manager_lock_error;
use crate::release_channel::ReleaseChannel;
use crate::SaveManagerState;

/// Kept in the nightly's data folder once its player answers, so the offer is made once. The
/// name predates the stable build's offer, and nightlies already wrote it.
const NIGHTLY_ANSWER_FILE: &str = "stable-save-copy.json";
/// The same, in the stable build's data folder.
const STABLE_ANSWER_FILE: &str = "nightly-save-copy.json";
/// Locked for the whole of an answer, so two windows of one build never import at once.
const NIGHTLY_LOCK_FILE: &str = "stable-save-copy.lock";
const STABLE_LOCK_FILE: &str = "nightly-save-copy.lock";
/// Another window is changing this build's saves.
pub(super) const BUSY_ERROR: &str = "be.error.saveCopy.busy";
/// The player's answer could not be written to the answer file.
const ANSWER_NOT_RECORDED_ERROR: &str = "be.error.saveCopy.answerNotRecorded";

/// Where this build keeps its data, where the other channel's build keeps its, and which build
/// this is.
pub(crate) struct DataFolders {
    channel: ReleaseChannel,
    own: PathBuf,
    other: PathBuf,
}

impl DataFolders {
    pub(crate) fn of<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Result<Self, String> {
        let unavailable = |_| crate::SAVE_MANAGER_UNAVAILABLE_ERROR.to_string();
        let paths = app.path();
        let channel = ReleaseChannel::from_identifier(&app.config().identifier);
        // Tauri's app_data_dir() is data_dir() joined with the running identifier, so the other
        // build's folder on this machine is data_dir() joined with the other identifier.
        Ok(Self {
            channel,
            own: paths.app_data_dir().map_err(unavailable)?,
            other: paths
                .data_dir()
                .map_err(unavailable)?
                .join(channel.other().identifier()),
        })
    }

    pub(crate) fn other_saves(&self) -> PathBuf {
        self.other.join("saves")
    }

    /// Which build this is.
    pub(crate) fn channel(&self) -> ReleaseChannel {
        self.channel
    }

    /// Both builds' folders under `root`, laid out as Tauri lays them out under the OS data
    /// directory, for `channel`'s build.
    #[cfg(test)]
    pub(crate) fn under(root: &std::path::Path, channel: ReleaseChannel) -> Self {
        Self {
            channel,
            own: root.join(channel.identifier()),
            other: root.join(channel.other().identifier()),
        }
    }

    fn answer_file(&self) -> PathBuf {
        self.own.join(match self.channel {
            ReleaseChannel::Nightly => NIGHTLY_ANSWER_FILE,
            ReleaseChannel::Stable => STABLE_ANSWER_FILE,
        })
    }

    pub(crate) fn lock_file(&self) -> PathBuf {
        self.own.join(match self.channel {
            ReleaseChannel::Nightly => NIGHTLY_LOCK_FILE,
            ReleaseChannel::Stable => STABLE_LOCK_FILE,
        })
    }
}

/// Saves another build could hand this one, and which channel that build is: the offer's and
/// Settings' wording names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct ChannelSaveCopyOffer {
    pub from: ReleaseChannel,
    pub plan: SaveCopyPlan,
}

impl DataFolders {
    /// The other build's saves folder, as a copy's source.
    fn source<'a>(&self, saves_dir: &'a std::path::Path) -> CopySource<'a> {
        CopySource {
            saves_dir,
            channel: match self.channel.other() {
                ReleaseChannel::Stable => "stable",
                ReleaseChannel::Nightly => "nightly",
            },
            name_second_career: crate::commands::game::second_career_name,
        }
    }

    fn offer(&self, plan: SaveCopyPlan) -> ChannelSaveCopyOffer {
        ChannelSaveCopyOffer {
            from: self.channel.other(),
            plan,
        }
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Answer {
    Copied,
    Declined,
}

#[derive(Debug, Serialize, Deserialize)]
struct RecordedAnswer {
    answer: Answer,
}

/// The other build's saves to offer, or `None` when there is no offer to make: the player
/// already answered, or nothing there can be opened here that is not here already.
///
/// A nightly asks at its first launch, so only while it has no saves of its own (slice A). The
/// stable build already has careers when a player comes back from the nightly, so it asks
/// whenever the nightly holds ones it does not have.
pub(crate) fn channel_save_copy_offer_internal(
    folders: &DataFolders,
    own_saves: &mut SaveManager,
) -> Result<Option<ChannelSaveCopyOffer>, String> {
    if !offer_still_open(folders) {
        return Ok(None);
    }
    let here = careers_here(own_saves)?;
    if folders.channel == ReleaseChannel::Nightly && !here.is_empty() {
        return Ok(None);
    }
    let mut plan = plan_against(folders, &here);
    // A save's file name is its id, so a career copied once is listed here under the same name.
    plan.copyable
        .retain(|save| !here.iter().any(|own| own.db_filename == save.db_filename));
    let something_to_offer = !plan.copyable.is_empty() || !plan.played_since.is_empty();
    Ok(something_to_offer.then(|| folders.offer(plan)))
}

/// The other build's saves, read against the careers here: one played on there since it was
/// copied is set aside, to arrive as a second career (#583).
fn plan_against(folders: &DataFolders, here: &[db::save_index::SaveEntry]) -> SaveCopyPlan {
    let other_saves = folders.other_saves();
    let mut plan = plan_save_copy(&other_saves);
    set_aside_played_since(&mut plan, here, folders.source(&other_saves).channel);
    plan
}

/// Record the player's answer, copying first if they said yes. Once answered, later calls do
/// nothing. A copy that brought nothing over because every save failed is not an answer: the
/// offer stays open.
pub(crate) fn answer_channel_save_copy_offer_internal(
    folders: &DataFolders,
    own_saves: &mut SaveManager,
    copy: bool,
) -> Result<SaveCopyReport, String> {
    // Held to the end of this function: plan, copy, publish, index and the recorded answer all
    // happen with no other window of this build importing. Checked for an answer only once
    // held, so a window that waited its turn sees the first one's answer.
    let _import_lock = lock_import(folders)?;
    if !offer_still_open(folders) {
        return Ok(SaveCopyReport::default());
    }
    let (report, answer) = if copy {
        (
            copy_offered_saves(own_saves, folders.source(&folders.other_saves()))?,
            Answer::Copied,
        )
    } else {
        (SaveCopyReport::default(), Answer::Declined)
    };
    // Nothing reached this build (a full disk, every save mid-write in a running stable build,
    // or the stable saves gone since the offer): leave the offer open so the next launch can
    // try again.
    let nothing_arrived = report.copied.is_empty()
        && report.copied_as_new.is_empty()
        && report.already_present.is_empty();
    // Unless every save was refused for a reason no later attempt can change (made by a newer
    // version, a development build or in a legacy format; #1528): asking again on every launch
    // could never end differently, so that counts as answered.
    let all_refused_for_good = !report.failed.is_empty()
        && report
            .failed
            .iter()
            .all(db::save_copy::SaveCopyFailure::is_permanent);
    if copy && nothing_arrived && !all_refused_for_good {
        return Ok(report);
    }
    // Nothing to show for the answer but the file: a decline, or a copy that brought nothing
    // over because every save was refused for good.
    let answer_is_all_there_is = answer == Answer::Declined || nothing_arrived;
    if let Err(error) =
        crate::atomic_file::write_json(&folders.answer_file(), &RecordedAnswer { answer })
    {
        log::warn!("[channel_save_copy] could not record the answer: {error}");
        // Such an answer only counts once it is on disk: report it, so the player knows why the
        // offer may come back. A copy that brought saves over has happened whatever becomes of
        // this file, so its report still goes back, and the player is not asked again anyway:
        // this build now has saves.
        if answer_is_all_there_is {
            return Err(ANSWER_NOT_RECORDED_ERROR.to_string());
        }
    }
    Ok(report)
}

/// Copy the other build's saves, reporting only what the offer named. A career already here before
/// the copy was left out of the offer; reported back as already present, it would count as
/// arriving and close an offer that brought none of its careers over (#1611).
fn copy_offered_saves(
    own_saves: &mut SaveManager,
    source: CopySource<'_>,
) -> Result<SaveCopyReport, String> {
    let here_before: Vec<String> = careers_here(own_saves)?
        .into_iter()
        .map(|save| save.db_filename)
        .collect();
    let mut report = copy_saves_into_offered(own_saves, source);
    report
        .already_present
        .retain(|save| !here_before.contains(&save.db_filename));
    Ok(report)
}

/// An offer must leave both folders alone, even when the index needs a rebuild or names.
fn careers_here(own_saves: &SaveManager) -> Result<Vec<db::save_index::SaveEntry>, String> {
    let mut here = own_saves.saves_on_disk()?;
    here.retain(|entry| !entry.file_is_missing(own_saves.saves_dir()));
    Ok(here)
}

/// What Settings can offer to copy from the other build (#1482): its saves, sorted as the
/// first-launch offer sorts them, whatever the player answered then. `None` shows no entry.
///
/// The nightly always has the entry, to copy from stable. The stable build has it only once the
/// nightly has a saves folder, so a player who never ran a nightly is not offered a copy from it.
pub(crate) fn channel_save_copy_plan_internal(
    folders: &DataFolders,
    own_saves: &mut SaveManager,
) -> Result<Option<ChannelSaveCopyOffer>, String> {
    let shown = match folders.channel {
        ReleaseChannel::Nightly => true,
        ReleaseChannel::Stable => folders.other_saves().is_dir(),
    };
    if !shown {
        return Ok(None);
    }
    let here = careers_here(own_saves)?;
    Ok(Some(folders.offer(plan_against(folders, &here))))
}

/// Copy the other build's saves this build can open, from Settings (#1482): the same copy as
/// the first-launch offer, under the same import lock, but it answers nothing. The recorded
/// answer, if there is one, stays as it was.
pub(crate) fn copy_other_channel_saves_internal(
    folders: &DataFolders,
    own_saves: &mut SaveManager,
) -> Result<SaveCopyReport, String> {
    let _import_lock = lock_import(folders)?;
    Ok(copy_saves_into(
        own_saves,
        folders.source(&folders.other_saves()),
    ))
}

#[tauri::command]
pub async fn channel_save_copy_plan(
    app: tauri::AppHandle,
    sm_state: State<'_, Arc<SaveManagerState>>,
) -> Result<Option<ChannelSaveCopyOffer>, String> {
    let folders = DataFolders::of(&app)?;
    let mut own_saves = map_save_manager_lock_error(sm_state.0.lock())?;
    channel_save_copy_plan_internal(&folders, &mut own_saves)
}

#[tauri::command]
pub async fn copy_other_channel_saves(
    app: tauri::AppHandle,
    sm_state: State<'_, Arc<SaveManagerState>>,
) -> Result<SaveCopyReport, String> {
    log::info!("[cmd] copy_other_channel_saves");
    let folders = DataFolders::of(&app)?;
    let mut own_saves = map_save_manager_lock_error(sm_state.0.lock())?;
    copy_other_channel_saves_internal(&folders, &mut own_saves)
}

/// Take the import lock, an OS file lock in this build's folder (`lock_file`). The save manager's
/// mutex is per process and nothing stops two windows of one build running, so this is
/// what keeps two imports from interleaving. Released when the returned file is dropped, or by
/// the OS if the process dies. A second window is told the copy is busy rather than made to wait.
pub(crate) fn lock_import(folders: &DataFolders) -> Result<std::fs::File, String> {
    match db::save_index_manager::try_lock_import(&folders.lock_file()) {
        Ok(Some(lock)) => Ok(lock),
        Ok(None) => Err(BUSY_ERROR.to_string()),
        Err(_) => Err(crate::SAVE_MANAGER_UNAVAILABLE_ERROR.to_string()),
    }
}

fn offer_still_open(folders: &DataFolders) -> bool {
    !folders.answer_file().exists()
}

#[tauri::command]
pub async fn channel_save_copy_offer(
    app: tauri::AppHandle,
    sm_state: State<'_, Arc<SaveManagerState>>,
) -> Result<Option<ChannelSaveCopyOffer>, String> {
    let folders = DataFolders::of(&app)?;
    let mut own_saves = map_save_manager_lock_error(sm_state.0.lock())?;
    channel_save_copy_offer_internal(&folders, &mut own_saves)
}

#[tauri::command]
pub async fn answer_channel_save_copy_offer(
    app: tauri::AppHandle,
    sm_state: State<'_, Arc<SaveManagerState>>,
    copy: bool,
) -> Result<SaveCopyReport, String> {
    log::info!("[cmd] answer_channel_save_copy_offer: copy={copy}");
    let folders = DataFolders::of(&app)?;
    let mut own_saves = map_save_manager_lock_error(sm_state.0.lock())?;
    answer_channel_save_copy_offer_internal(&folders, &mut own_saves, copy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::release_channel::{NIGHTLY_IDENTIFIER, STABLE_IDENTIFIER};
    use chrono::{TimeZone, Utc};
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;
    use std::path::Path;

    struct Machine {
        root: tempfile::TempDir,
        folders: DataFolders,
    }

    impl Machine {
        /// Where the stable build keeps its saves, spelled out the way `lib.rs` lays out a data
        /// folder rather than asked of the code under test.
        fn stable_saves_dir(&self) -> std::path::PathBuf {
            self.root.path().join(STABLE_IDENTIFIER).join("saves")
        }

        /// Where the nightly keeps its saves, spelled out the same way.
        fn nightly_saves_dir(&self) -> std::path::PathBuf {
            self.root.path().join(NIGHTLY_IDENTIFIER).join("saves")
        }
    }

    /// A machine with both builds' data folders under one temporary root, as Tauri lays them out,
    /// running `channel`'s build.
    fn machine(channel: ReleaseChannel) -> Machine {
        let root = tempfile::tempdir().unwrap();
        let (own, other) = match channel {
            ReleaseChannel::Nightly => (NIGHTLY_IDENTIFIER, STABLE_IDENTIFIER),
            ReleaseChannel::Stable => (STABLE_IDENTIFIER, NIGHTLY_IDENTIFIER),
        };
        let folders = DataFolders {
            channel,
            own: root.path().join(own),
            other: root.path().join(other),
        };
        Machine { root, folders }
    }

    fn names(saves: &[db::save_copy::SaveCopyCandidate]) -> Vec<&str> {
        saves.iter().map(|save| save.name.as_str()).collect()
    }

    fn own_saves(folders: &DataFolders) -> SaveManager {
        SaveManager::init(&folders.own.join("saves")).unwrap()
    }

    fn career() -> Game {
        let start = Utc.with_ymd_and_hms(2026, 7, 1, 0, 0, 0).unwrap();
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

    fn save_career(saves_dir: &Path, name: &str) -> String {
        SaveManager::init(saves_dir)
            .unwrap()
            .create_save(&career(), name)
            .unwrap()
    }

    /// Make a save claim one migration more than this build has: `user_version` is the
    /// big-endian integer at byte 60 of the SQLite header.
    /// Blank every entry's manager and club names in `saves_dir`'s index, as an index written
    /// before they were recorded has them: listing the saves fills them in and writes the index.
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

    /// The names of the careers `saves_dir`'s index lists on disk, sorted.
    fn indexed_names(saves_dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = SaveManager::init(saves_dir)
            .unwrap()
            .list_saves()
            .iter()
            .map(|entry| entry.name.clone())
            .collect();
        names.sort();
        names
    }

    /// Given the stable build with a career whose index is missing, and a nightly career it lacks,
    /// when the main menu asks for the offer,
    /// then the nightly's career is offered without publishing a rebuild.
    #[test]
    fn the_offer_writes_no_index_when_there_is_none() {
        let machine = machine(ReleaseChannel::Stable);
        let own_dir = machine.stable_saves_dir();
        save_career(&own_dir, "Stable Career");
        std::fs::remove_file(own_dir.join("save_index.json")).unwrap();
        save_career(&machine.nightly_saves_dir(), "Nightly Career");
        let mut own = own_saves(&machine.folders);

        let offer = channel_save_copy_offer_internal(&machine.folders, &mut own).unwrap();

        assert_eq!(
            names(&offer.expect("an offer").plan.copyable),
            vec!["Nightly Career"]
        );
        assert!(!own_dir.join("save_index.json").exists());
    }

    /// Given a nightly with a career whose index is missing, and a stable career,
    /// when Settings plans a copy,
    /// then the plan is read and no index is written, for the same reason as the offer.
    #[test]
    fn planning_writes_no_index_when_there_is_none() {
        let machine = machine(ReleaseChannel::Nightly);
        let own_dir = machine.nightly_saves_dir();
        save_career(&own_dir, "Nightly Career");
        std::fs::remove_file(own_dir.join("save_index.json")).unwrap();
        save_career(&machine.stable_saves_dir(), "Stable Career");
        let mut own = own_saves(&machine.folders);

        let offer = channel_save_copy_plan_internal(&machine.folders, &mut own).unwrap();

        assert_eq!(
            names(&offer.expect("an entry").plan.copyable),
            vec!["Stable Career"]
        );
        assert!(!own_dir.join("save_index.json").exists());
    }

    /// Given a window of the nightly that read its index while a career there had no names
    /// recorded, and another window of the nightly that then copied a stable career in,
    /// when the first window's Settings plans a copy,
    /// then the other window's career stays in the index: planning reads the index afresh and
    /// writes nothing back, so it cannot put back a list from before that copy.
    #[test]
    fn planning_keeps_a_career_another_window_copied_in() {
        let machine = machine(ReleaseChannel::Nightly);
        let own_dir = machine.nightly_saves_dir();
        save_career(&own_dir, "Legacy");
        index_without_names(&own_dir);
        save_career(&machine.stable_saves_dir(), "Treble");
        let mut this_window = own_saves(&machine.folders);
        let mut other_window = own_saves(&machine.folders);
        let copied =
            copy_other_channel_saves_internal(&machine.folders, &mut other_window).unwrap();
        assert_eq!(names(&copied.copied), vec!["Treble"]);

        channel_save_copy_plan_internal(&machine.folders, &mut this_window).unwrap();

        assert_eq!(indexed_names(&own_dir), vec!["Legacy", "Treble"]);
    }

    fn mark_newer(saves_dir: &Path, save_id: &str) {
        use std::io::{Seek, SeekFrom, Write};
        let path = saves_dir.join(format!("{save_id}.db"));
        let mut file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
        file.seek(SeekFrom::Start(60)).unwrap();
        let newer = i32::try_from(db::migrations::MIGRATION_COUNT).unwrap() + 1;
        file.write_all(&newer.to_be_bytes()).unwrap();
    }

    /// Stamp a save with a save format one newer than this build reads, its schema unchanged.
    fn mark_future_format(saves_dir: &Path, save_id: &str) {
        let save = db::game_database::GameDatabase::open(&saves_dir.join(format!("{save_id}.db")))
            .unwrap();
        let future = i64::from(db::repositories::meta_repo::CURRENT_SAVE_FORMAT_VERSION) + 1;
        save.conn()
            .execute(
                "UPDATE game_meta SET save_format_version = ?1 WHERE id = 'singleton'",
                [future],
            )
            .unwrap();
    }

    fn recorded_answer(folders: &DataFolders) -> Option<Answer> {
        let text = std::fs::read_to_string(folders.answer_file()).ok()?;
        serde_json::from_str::<RecordedAnswer>(&text)
            .ok()
            .map(|recorded| recorded.answer)
    }

    /// Given the nightly configured with its import lock, when Settings copies a career
    /// under that lock, then the copy takes a separate index lock and lists the career.
    #[test]
    fn a_copy_uses_a_separate_index_lock_while_holding_the_import_lock() {
        let machine = machine(ReleaseChannel::Nightly);
        save_career(&machine.stable_saves_dir(), "Treble");
        let mut own = own_saves(&machine.folders);
        own.guard_index_writes_with(machine.folders.lock_file());
        let folder = machine.nightly_saves_dir();
        std::fs::write(
            folder.join("save_index.json"),
            r#"{"version":1,"saves":[]}"#,
        )
        .unwrap();

        let report = copy_other_channel_saves_internal(&machine.folders, &mut own).unwrap();

        assert_eq!(report.copied.len(), 1);
        assert_eq!(indexed_names(&folder), ["Treble"]);
        assert!(folder.join("save_index.lock").is_file());
    }

    /// Given a nightly with no saves yet, and a stable build with one career,
    /// when the main menu asks for the offer,
    /// then the offer lists that career.
    #[test]
    fn a_fresh_nightly_offers_the_stable_saves() {
        let machine = machine(ReleaseChannel::Nightly);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        let mut own = own_saves(&machine.folders);

        let offer = channel_save_copy_offer_internal(&machine.folders, &mut own).unwrap();

        let offer = offer.expect("an offer");
        assert_eq!(offer.from, ReleaseChannel::Stable);
        assert_eq!(names(&offer.plan.copyable), vec!["Stable Career"]);
    }

    /// Given the stable build, with careers in its own folder and none in the nightly's,
    /// when the main menu asks for the offer,
    /// then there is none: a build never offers its own saves back to itself.
    #[test]
    fn the_stable_build_does_not_offer_its_own_saves() {
        let machine = machine(ReleaseChannel::Stable);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        let mut own = own_saves(&machine.folders);

        let offer = channel_save_copy_offer_internal(&machine.folders, &mut own).unwrap();

        assert!(offer.is_none());
    }

    /// Given a nightly that already has a career of its own,
    /// when the main menu asks for the offer,
    /// then there is none.
    #[test]
    fn a_nightly_with_saves_makes_no_offer() {
        let machine = machine(ReleaseChannel::Nightly);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        save_career(&machine.folders.own.join("saves"), "Nightly Career");
        let mut own = own_saves(&machine.folders);

        let offer = channel_save_copy_offer_internal(&machine.folders, &mut own).unwrap();

        assert!(offer.is_none());
    }

    /// Given a fresh nightly and a stable folder that is missing, or holds only saves from a
    /// newer build,
    /// when the main menu asks for the offer,
    /// then there is none: nothing could be copied.
    #[test]
    fn no_offer_when_no_stable_save_can_be_opened() {
        let machine = machine(ReleaseChannel::Nightly);
        let mut own = own_saves(&machine.folders);
        assert!(channel_save_copy_offer_internal(&machine.folders, &mut own)
            .unwrap()
            .is_none());

        let stable_saves = machine.stable_saves_dir();
        let id = save_career(&stable_saves, "From The Future");
        mark_newer(&stable_saves, &id);

        let offer = channel_save_copy_offer_internal(&machine.folders, &mut own).unwrap();

        assert!(offer.is_none());
    }

    /// Given the offer on screen,
    /// when the player accepts,
    /// then the career is copied into the nightly's own folder, the answer is recorded, and the
    /// copy is listed by a nightly started afresh.
    #[test]
    fn accepting_copies_the_saves_and_records_the_answer() {
        let machine = machine(ReleaseChannel::Nightly);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        let mut own = own_saves(&machine.folders);

        let report =
            answer_channel_save_copy_offer_internal(&machine.folders, &mut own, true).unwrap();

        let copied: Vec<&str> = report
            .copied
            .iter()
            .map(|save| save.name.as_str())
            .collect();
        assert_eq!(copied, vec!["Stable Career"]);
        assert_eq!(recorded_answer(&machine.folders), Some(Answer::Copied));
        let listed = own_saves(&machine.folders).load_saves().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Stable Career");
    }

    /// Given the offer on screen,
    /// when the player declines,
    /// then nothing is copied, and the offer is not made again even though the nightly still
    /// has no saves of its own.
    #[test]
    fn declining_copies_nothing_and_the_offer_never_returns() {
        let machine = machine(ReleaseChannel::Nightly);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        let mut own = own_saves(&machine.folders);

        let report =
            answer_channel_save_copy_offer_internal(&machine.folders, &mut own, false).unwrap();

        assert_eq!(report, SaveCopyReport::default());
        assert_eq!(recorded_answer(&machine.folders), Some(Answer::Declined));
        let mut restarted = own_saves(&machine.folders);
        assert!(restarted.load_saves().unwrap().is_empty());
        assert!(
            channel_save_copy_offer_internal(&machine.folders, &mut restarted)
                .unwrap()
                .is_none()
        );
    }

    /// Given a player who already declined,
    /// when an answer arrives again (a second window, a double click),
    /// then nothing is copied and the recorded answer stands.
    #[test]
    fn a_second_answer_changes_nothing() {
        let machine = machine(ReleaseChannel::Nightly);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        let mut own = own_saves(&machine.folders);
        answer_channel_save_copy_offer_internal(&machine.folders, &mut own, false).unwrap();

        let report =
            answer_channel_save_copy_offer_internal(&machine.folders, &mut own, true).unwrap();

        assert_eq!(report, SaveCopyReport::default());
        assert_eq!(recorded_answer(&machine.folders), Some(Answer::Declined));
        assert!(own.load_saves().unwrap().is_empty());
    }

    /// Given the offer on screen and a stable build in the middle of writing the only career,
    /// when the player accepts and nothing can be copied,
    /// then the answer is not recorded, so the next launch offers the career again.
    #[test]
    fn a_copy_that_copied_nothing_is_offered_again() {
        let machine = machine(ReleaseChannel::Nightly);
        let stable_saves = machine.stable_saves_dir();
        let id = save_career(&stable_saves, "Mid Write");
        // A write-ahead log: a write the stable build has not checkpointed yet.
        std::fs::write(stable_saves.join(format!("{id}.db-wal")), b"").unwrap();
        let mut own = own_saves(&machine.folders);

        let report =
            answer_channel_save_copy_offer_internal(&machine.folders, &mut own, true).unwrap();

        assert!(report.copied.is_empty());
        assert_eq!(report.failed.len(), 1);
        assert_eq!(recorded_answer(&machine.folders), None);
        std::fs::remove_file(stable_saves.join(format!("{id}.db-wal"))).unwrap();
        let mut restarted = own_saves(&machine.folders);
        let offer = channel_save_copy_offer_internal(&machine.folders, &mut restarted).unwrap();
        assert!(offer.is_some());
    }

    /// Given an offer made, and the stable saves gone by the time the player answers (the
    /// stable build deleted them, or the folder was moved),
    /// when the player accepts and nothing comes over and nothing fails,
    /// then the answer is not recorded, so a later launch can still offer what it finds.
    #[test]
    fn a_copy_that_found_nothing_is_not_an_answer() {
        let machine = machine(ReleaseChannel::Nightly);
        let mut own = own_saves(&machine.folders);

        let report =
            answer_channel_save_copy_offer_internal(&machine.folders, &mut own, true).unwrap();

        assert_eq!(report, SaveCopyReport::default());
        assert_eq!(recorded_answer(&machine.folders), None);
    }

    /// Given two stable careers, one of them mid-write in a running stable build,
    /// when the player accepts,
    /// then the other is copied and the answer is recorded: the nightly now has a career, and the
    /// offer is not made again. (Decision to confirm with the maintainer, #583.)
    #[test]
    fn a_copy_that_brought_something_over_closes_the_offer() {
        let machine = machine(ReleaseChannel::Nightly);
        let stable_saves = machine.stable_saves_dir();
        save_career(&stable_saves, "Copied");
        let busy = save_career(&stable_saves, "Mid Write");
        std::fs::write(stable_saves.join(format!("{busy}.db-wal")), b"").unwrap();
        let mut own = own_saves(&machine.folders);

        let report =
            answer_channel_save_copy_offer_internal(&machine.folders, &mut own, true).unwrap();

        assert_eq!(report.copied.len(), 1);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(recorded_answer(&machine.folders), Some(Answer::Copied));
        let mut restarted = own_saves(&machine.folders);
        assert!(
            channel_save_copy_offer_internal(&machine.folders, &mut restarted)
                .unwrap()
                .is_none()
        );
    }

    /// Given one nightly window holding the import lock while it copies,
    /// when a second window accepts the offer,
    /// then the second is told the copy is busy, and it copies nothing and records nothing.
    #[test]
    fn a_second_window_does_not_import_while_the_first_holds_the_lock() {
        let machine = machine(ReleaseChannel::Nightly);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        let first_window = lock_import(&machine.folders).unwrap();
        let mut second_window = own_saves(&machine.folders);

        let answer =
            answer_channel_save_copy_offer_internal(&machine.folders, &mut second_window, true);

        assert_eq!(answer.unwrap_err(), BUSY_ERROR);
        assert!(second_window.load_saves().unwrap().is_empty());
        assert_eq!(recorded_answer(&machine.folders), None);
        drop(first_window);
    }

    /// Given one window mid-import of a save it will refuse (a newer save format): its copy sits
    /// in the nightly's folder, not yet validated, while it holds the lock,
    /// when a second window accepts the offer, and the first then rejects and removes its copy,
    /// then the second did not count that copy as already there, and the offer is still open:
    /// no answer closed it over a save that never arrived.
    #[test]
    fn a_rejected_copy_in_one_window_does_not_close_the_offer_in_another() {
        let machine = machine(ReleaseChannel::Nightly);
        let stable_saves = machine.stable_saves_dir();
        let id = save_career(&stable_saves, "Future Format");
        let first_window = lock_import(&machine.folders).unwrap();
        let unvalidated = machine.folders.own.join("saves").join(format!("{id}.db"));
        std::fs::create_dir_all(unvalidated.parent().unwrap()).unwrap();
        std::fs::copy(stable_saves.join(format!("{id}.db")), &unvalidated).unwrap();
        let mut second_window = own_saves(&machine.folders);

        let answer =
            answer_channel_save_copy_offer_internal(&machine.folders, &mut second_window, true);
        std::fs::remove_file(&unvalidated).unwrap();
        drop(first_window);

        assert_eq!(answer.unwrap_err(), BUSY_ERROR);
        assert_eq!(recorded_answer(&machine.folders), None);
        let mut restarted = own_saves(&machine.folders);
        assert!(
            channel_save_copy_offer_internal(&machine.folders, &mut restarted)
                .unwrap()
                .is_some()
        );
    }

    /// Given a nightly whose folder will not take the answer file (its scratch name is taken),
    /// when the player declines,
    /// then the decline fails with a reason the dialog can show, instead of looking recorded
    /// while the next launch asks again.
    #[test]
    fn a_decline_that_cannot_be_written_is_an_error() {
        let machine = machine(ReleaseChannel::Nightly);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        std::fs::create_dir_all(machine.folders.own.join("stable-save-copy.json.part")).unwrap();
        let mut own = own_saves(&machine.folders);

        let answer = answer_channel_save_copy_offer_internal(&machine.folders, &mut own, false);

        assert_eq!(answer.unwrap_err(), ANSWER_NOT_RECORDED_ERROR);
        assert_eq!(recorded_answer(&machine.folders), None);
    }

    /// Given a stable folder whose only save was written in a newer save format (its schema
    /// matches, so it is offered),
    /// when the player accepts and the copy is refused as made by a newer version,
    /// then the answer is recorded, so the offer does not come back on every launch for a
    /// save this build can never take.
    #[test]
    fn an_offer_whose_saves_are_all_too_new_is_closed_after_the_copy() {
        let machine = machine(ReleaseChannel::Nightly);
        let stable_saves = machine.stable_saves_dir();
        let id = save_career(&stable_saves, "Future Format");
        mark_future_format(&stable_saves, &id);
        let mut own = own_saves(&machine.folders);
        assert!(channel_save_copy_offer_internal(&machine.folders, &mut own)
            .unwrap()
            .is_some());

        let report =
            answer_channel_save_copy_offer_internal(&machine.folders, &mut own, true).unwrap();

        assert!(report.copied.is_empty());
        assert_eq!(report.failed.len(), 1);
        assert_eq!(recorded_answer(&machine.folders), Some(Answer::Copied));
        let mut restarted = own_saves(&machine.folders);
        assert!(
            channel_save_copy_offer_internal(&machine.folders, &mut restarted)
                .unwrap()
                .is_none()
        );
    }

    /// Make a save's tables contradict its version, as a development build of an unmerged branch
    /// left three on the maintainer's machine (#1528): a column this build's migrations never add.
    fn mark_development_build(saves_dir: &Path, save_id: &str) {
        let save = db::game_database::GameDatabase::open(&saves_dir.join(format!("{save_id}.db")))
            .unwrap();
        save.conn()
            .execute_batch(
                "ALTER TABLE teams ADD COLUMN slot_roles_json TEXT NOT NULL DEFAULT '[]'",
            )
            .unwrap();
    }

    /// Given a stable folder whose only career came from a development build (it is offered: its
    /// version is one this build reads),
    /// when the player accepts and the copy refuses it as such,
    /// then the answer is recorded, so the offer does not come back on every launch for a career
    /// no later attempt could copy.
    #[test]
    fn an_offer_whose_saves_all_came_from_development_builds_is_closed_after_the_copy() {
        let machine = machine(ReleaseChannel::Nightly);
        let stable_saves = machine.stable_saves_dir();
        let id = save_career(&stable_saves, "Branch Career");
        mark_development_build(&stable_saves, &id);
        let mut own = own_saves(&machine.folders);
        assert!(channel_save_copy_offer_internal(&machine.folders, &mut own)
            .unwrap()
            .is_some());

        let report =
            answer_channel_save_copy_offer_internal(&machine.folders, &mut own, true).unwrap();

        assert!(report.copied.is_empty());
        assert_eq!(report.failed[0].error, "be.error.saveCopy.developmentBuild");
        assert_eq!(recorded_answer(&machine.folders), Some(Answer::Copied));
        let mut restarted = own_saves(&machine.folders);
        assert!(
            channel_save_copy_offer_internal(&machine.folders, &mut restarted)
                .unwrap()
                .is_none()
        );
    }

    /// Given a stable folder whose only save is too new, and a nightly folder that will not take
    /// the answer file,
    /// when the player accepts and the copy is refused as made by a newer version,
    /// then the answer is reported as not recorded: nothing came over, so a lost answer would
    /// bring the offer back with no word of why.
    #[test]
    fn an_unrecorded_answer_after_an_all_too_new_copy_is_an_error() {
        let machine = machine(ReleaseChannel::Nightly);
        let stable_saves = machine.stable_saves_dir();
        let id = save_career(&stable_saves, "Future Format");
        mark_future_format(&stable_saves, &id);
        std::fs::create_dir_all(machine.folders.own.join("stable-save-copy.json.part")).unwrap();
        let mut own = own_saves(&machine.folders);

        let answer = answer_channel_save_copy_offer_internal(&machine.folders, &mut own, true);

        assert_eq!(answer.unwrap_err(), ANSWER_NOT_RECORDED_ERROR);
        assert_eq!(recorded_answer(&machine.folders), None);
    }

    /// Given a nightly whose player declined the first-launch offer,
    /// when Settings asks what it can copy,
    /// then it still lists the stable careers: a decline closes the offer, not the Settings entry.
    #[test]
    fn settings_still_offers_the_stable_saves_after_a_decline() {
        let machine = machine(ReleaseChannel::Nightly);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        let mut own = own_saves(&machine.folders);
        answer_channel_save_copy_offer_internal(&machine.folders, &mut own, false).unwrap();

        let entry = channel_save_copy_plan_internal(&machine.folders, &mut own)
            .unwrap()
            .expect("an entry on the nightly");

        assert_eq!(entry.from, ReleaseChannel::Stable);
        assert_eq!(names(&entry.plan.copyable), vec!["Stable Career"]);
    }

    /// Given the stable build on a machine where the nightly was never run, and then once the
    /// nightly has a career,
    /// when Settings asks what it can copy,
    /// then there is no entry at first (a stable-only player never sees one), and then an entry
    /// that copies from the nightly.
    #[test]
    fn settings_on_the_stable_build_has_an_entry_once_the_nightly_has_saves() {
        let machine = machine(ReleaseChannel::Stable);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        let mut own = own_saves(&machine.folders);
        assert!(channel_save_copy_plan_internal(&machine.folders, &mut own)
            .unwrap()
            .is_none());

        save_career(&machine.nightly_saves_dir(), "Nightly Career");
        let entry = channel_save_copy_plan_internal(&machine.folders, &mut own)
            .unwrap()
            .expect("an entry once the nightly has saves");

        assert_eq!(entry.from, ReleaseChannel::Nightly);
        assert_eq!(names(&entry.plan.copyable), vec!["Nightly Career"]);
    }

    /// Given the stable build with a career of its own, and a nightly with one the stable build
    /// does not have,
    /// when the main menu asks for the offer,
    /// then it offers the nightly's career, and only that one, naming the nightly as the source.
    #[test]
    fn a_stable_build_offers_the_nightly_saves_it_does_not_have() {
        let machine = machine(ReleaseChannel::Stable);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        save_career(&machine.nightly_saves_dir(), "Nightly Career");
        let mut own = own_saves(&machine.folders);

        let offer = channel_save_copy_offer_internal(&machine.folders, &mut own)
            .unwrap()
            .expect("an offer");

        assert_eq!(offer.from, ReleaseChannel::Nightly);
        assert_eq!(names(&offer.plan.copyable), vec!["Nightly Career"]);
    }

    /// Given a stable career the nightly copied (the same save, under the same id) and nothing
    /// else in the nightly,
    /// when the stable build asks for the offer,
    /// then there is none: that career is already here.
    #[test]
    fn the_stable_offer_leaves_out_careers_already_here() {
        let machine = machine(ReleaseChannel::Stable);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        let mut nightly = SaveManager::init(&machine.nightly_saves_dir()).unwrap();
        let stable_saves = machine.stable_saves_dir();
        let copied_by_the_nightly = copy_saves_into(
            &mut nightly,
            CopySource {
                saves_dir: &stable_saves,
                channel: "stable",
                name_second_career: crate::commands::game::second_career_name,
            },
        );
        assert_eq!(names(&copied_by_the_nightly.copied), vec!["Stable Career"]);
        let mut own = own_saves(&machine.folders);

        let offer = channel_save_copy_offer_internal(&machine.folders, &mut own).unwrap();

        assert!(offer.is_none());
    }

    /// Given the stable build holding a career, and the nightly holding that career's copy plus a
    /// new career it is still writing,
    /// when the player accepts the offer of the new career and it cannot be copied,
    /// then the career already here is not reported as brought over, the answer is not recorded,
    /// and once the nightly finishes writing the new career is offered again.
    #[test]
    fn a_stable_copy_that_brought_over_none_it_offered_is_offered_again() {
        let machine = machine(ReleaseChannel::Stable);
        save_career(&machine.stable_saves_dir(), "Shared Career");
        let mut nightly = SaveManager::init(&machine.nightly_saves_dir()).unwrap();
        let stable_saves = machine.stable_saves_dir();
        copy_saves_into(
            &mut nightly,
            CopySource {
                saves_dir: &stable_saves,
                channel: "stable",
                name_second_career: crate::commands::game::second_career_name,
            },
        );
        let new = save_career(&machine.nightly_saves_dir(), "Nightly Career");
        let wal = machine.nightly_saves_dir().join(format!("{new}.db-wal"));
        std::fs::write(&wal, b"").unwrap();
        let mut own = own_saves(&machine.folders);
        let offer = channel_save_copy_offer_internal(&machine.folders, &mut own)
            .unwrap()
            .expect("an offer of the new career");
        assert_eq!(names(&offer.plan.copyable), vec!["Nightly Career"]);

        let report =
            answer_channel_save_copy_offer_internal(&machine.folders, &mut own, true).unwrap();

        assert!(report.already_present.is_empty());
        assert_eq!(report.failed.len(), 1);
        assert_eq!(recorded_answer(&machine.folders), None);
        std::fs::remove_file(&wal).unwrap();
        let mut restarted = own_saves(&machine.folders);
        let again = channel_save_copy_offer_internal(&machine.folders, &mut restarted)
            .unwrap()
            .expect("the new career offered again");
        assert_eq!(names(&again.plan.copyable), vec!["Nightly Career"]);
    }

    /// Given the stable build's offer of a nightly career,
    /// when the player accepts,
    /// then the career is copied into the stable folder and listed there, the nightly's file is
    /// left exactly as it was, and the stable build records its answer in its own answer file.
    #[test]
    fn accepting_on_the_stable_build_copies_the_nightly_saves() {
        let machine = machine(ReleaseChannel::Stable);
        let nightly_id = save_career(&machine.nightly_saves_dir(), "Nightly Career");
        let nightly_file = machine.nightly_saves_dir().join(format!("{nightly_id}.db"));
        let before = std::fs::read(&nightly_file).unwrap();
        let mut own = own_saves(&machine.folders);

        let report =
            answer_channel_save_copy_offer_internal(&machine.folders, &mut own, true).unwrap();

        assert_eq!(names(&report.copied), vec!["Nightly Career"]);
        let listed: Vec<String> = own_saves(&machine.folders)
            .load_saves()
            .unwrap()
            .into_iter()
            .map(|save| save.name)
            .collect();
        assert_eq!(listed, vec!["Nightly Career"]);
        assert_eq!(std::fs::read(&nightly_file).unwrap(), before);
        assert!(machine.folders.own.join("nightly-save-copy.json").exists());
        assert!(!machine.folders.own.join("stable-save-copy.json").exists());
    }

    /// Given the stable build and a nightly career,
    /// when the player copies from Settings,
    /// then the career is copied into the stable folder.
    #[test]
    fn settings_on_the_stable_build_copies_the_nightly_saves() {
        let machine = machine(ReleaseChannel::Stable);
        save_career(&machine.nightly_saves_dir(), "Nightly Career");
        let mut own = own_saves(&machine.folders);

        let report = copy_other_channel_saves_internal(&machine.folders, &mut own).unwrap();

        assert_eq!(names(&report.copied), vec!["Nightly Career"]);
    }

    /// Given a nightly whose player declined the first-launch offer,
    /// when they copy from Settings,
    /// then the career is copied and listed, and the recorded decline stays as it was.
    #[test]
    fn settings_copies_the_stable_saves_after_a_decline() {
        let machine = machine(ReleaseChannel::Nightly);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        let mut own = own_saves(&machine.folders);
        answer_channel_save_copy_offer_internal(&machine.folders, &mut own, false).unwrap();

        let report = copy_other_channel_saves_internal(&machine.folders, &mut own).unwrap();

        let copied: Vec<&str> = report
            .copied
            .iter()
            .map(|save| save.name.as_str())
            .collect();
        assert_eq!(copied, vec!["Stable Career"]);
        assert_eq!(own_saves(&machine.folders).load_saves().unwrap().len(), 1);
        assert_eq!(recorded_answer(&machine.folders), Some(Answer::Declined));
    }

    /// Given a stable career written in a newer save format than this nightly reads (the planner
    /// cannot see the format without opening the stable file, so it is offered)
    /// when the player copies it from Settings,
    /// then it is not copied and not counted as already here: it is reported as not copied, with
    /// the loader's own translated reason.
    #[test]
    fn a_settings_copy_leaves_a_too_new_save_behind_with_its_reason() {
        let machine = machine(ReleaseChannel::Nightly);
        let stable_saves = machine.stable_saves_dir();
        let id = save_career(&stable_saves, "Future Format");
        mark_future_format(&stable_saves, &id);
        let mut own = own_saves(&machine.folders);

        let report = copy_other_channel_saves_internal(&machine.folders, &mut own).unwrap();

        assert!(report.copied.is_empty());
        assert!(report.already_present.is_empty());
        assert_eq!(report.failed.len(), 1);
        assert_eq!(report.failed[0].save.name, "Future Format");
        assert!(
            report.failed[0]
                .error
                .starts_with("be.error.saveLoad.incompatibleVersion"),
            "{}",
            report.failed[0].error
        );
        assert!(own.load_saves().unwrap().is_empty());
    }

    /// Given a nightly whose player has not answered the first-launch offer yet,
    /// when they copy from Settings,
    /// then no answer is recorded: the Settings copy is not an answer, and recording one would
    /// silence the first-launch offer for good.
    #[test]
    fn a_settings_copy_on_an_unanswered_nightly_records_no_answer() {
        let machine = machine(ReleaseChannel::Nightly);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        let mut own = own_saves(&machine.folders);

        let report = copy_other_channel_saves_internal(&machine.folders, &mut own).unwrap();

        assert_eq!(report.copied.len(), 1);
        assert!(!machine.folders.answer_file().exists());
        assert_eq!(recorded_answer(&machine.folders), None);
    }

    /// Given a career already copied into the nightly,
    /// when the player copies from Settings again,
    /// then it is reported as already there, not copied twice.
    #[test]
    fn settings_reports_saves_already_in_the_nightly() {
        let machine = machine(ReleaseChannel::Nightly);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        let mut own = own_saves(&machine.folders);
        copy_other_channel_saves_internal(&machine.folders, &mut own).unwrap();

        let again = copy_other_channel_saves_internal(&machine.folders, &mut own).unwrap();

        assert!(again.copied.is_empty());
        let present: Vec<&str> = again
            .already_present
            .iter()
            .map(|save| save.name.as_str())
            .collect();
        assert_eq!(present, vec!["Stable Career"]);
        assert_eq!(own.load_saves().unwrap().len(), 1);
    }

    /// Given another nightly window importing (it holds the import lock),
    /// when the player copies from Settings,
    /// then they are told it is busy and nothing is copied.
    #[test]
    fn settings_copy_waits_for_another_window_importing() {
        let machine = machine(ReleaseChannel::Nightly);
        save_career(&machine.stable_saves_dir(), "Stable Career");
        let other_window = lock_import(&machine.folders).unwrap();
        let mut own = own_saves(&machine.folders);

        let copy = copy_other_channel_saves_internal(&machine.folders, &mut own);

        assert_eq!(copy.unwrap_err(), BUSY_ERROR);
        assert!(own.load_saves().unwrap().is_empty());
        drop(other_window);
    }

    /// The player carries on with `save_id` in the build that owns `saves_dir`: its last-played
    /// time moves on, in the save and in that build's index.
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
            }
        }
        std::fs::write(&index_path, index.to_string()).unwrap();
    }

    const LATER: &str = "2099-03-01T18:00:00+00:00";

    /// The stable build, with a nightly career it copied from Settings and that the player then
    /// played on in the nightly.
    fn stable_with_a_career_played_on_in_the_nightly() -> (Machine, SaveManager) {
        let machine = machine(ReleaseChannel::Stable);
        let id = save_career(&machine.nightly_saves_dir(), "Treble");
        let mut own = own_saves(&machine.folders);
        let first = copy_other_channel_saves_internal(&machine.folders, &mut own).unwrap();
        assert_eq!(names(&first.copied), vec!["Treble"]);
        play_on(&machine.nightly_saves_dir(), &id, LATER);
        (machine, own)
    }

    /// Given an index left behind by a failed write, when Settings plans the copy,
    /// then it offers the original career again.
    #[test]
    fn a_deleted_file_still_in_the_index_is_offered_as_the_original() {
        let (machine, mut own) = stable_with_a_career_played_on_in_the_nightly();
        let path = own.save_db_path(&own.list_saves()[0].id).unwrap();
        std::fs::remove_file(path).unwrap();

        let offer = channel_save_copy_plan_internal(&machine.folders, &mut own)
            .unwrap()
            .unwrap();

        assert_eq!(names(&offer.plan.copyable), vec!["Treble"]);
        assert!(offer.plan.played_since.is_empty());
    }

    /// Given an index left behind by a failed write, when the player copies again,
    /// then the save returns under its original id.
    #[test]
    fn copying_after_a_failed_index_write_restores_the_original_file() {
        let (machine, mut own) = stable_with_a_career_played_on_in_the_nightly();
        let path = own.save_db_path(&own.list_saves()[0].id).unwrap();
        std::fs::remove_file(&path).unwrap();

        let report = copy_other_channel_saves_internal(&machine.folders, &mut own).unwrap();

        assert_eq!(names(&report.copied), vec!["Treble"]);
        assert!(report.copied_as_new.is_empty());
        assert!(path.is_file());
        let fresh = own_saves(&machine.folders);
        assert_eq!(fresh.list_saves().len(), 1);
        assert_eq!(fresh.list_saves()[0].copied_from_played_at, LATER);
    }

    /// Given the stable build, and a nightly career it copied once that was played on since,
    /// when Settings asks what it can copy,
    /// then that career is listed apart, as one that will arrive as a second career.
    #[test]
    fn settings_lists_a_career_played_on_in_the_other_build_apart() {
        let (machine, mut own) = stable_with_a_career_played_on_in_the_nightly();

        let entry = channel_save_copy_plan_internal(&machine.folders, &mut own)
            .unwrap()
            .expect("an entry");

        assert_eq!(names(&entry.plan.played_since), vec!["Treble"]);
        assert!(entry.plan.copyable.is_empty(), "{:?}", entry.plan);
    }

    /// Given the stable build, and a nightly career it copied once that was played on since,
    /// when the first-launch offer is still unanswered,
    /// then the offer is made, for that career, as a second career.
    #[test]
    fn the_offer_includes_a_career_played_on_in_the_other_build() {
        let (machine, mut own) = stable_with_a_career_played_on_in_the_nightly();

        let offer = channel_save_copy_offer_internal(&machine.folders, &mut own)
            .unwrap()
            .expect("an offer");

        assert_eq!(names(&offer.plan.played_since), vec!["Treble"]);
        assert!(offer.plan.copyable.is_empty());
    }

    /// Given the stable build, and a nightly career it copied once that was played on since,
    /// when Settings copies,
    /// then it arrives as a second career named with the nightly key, beside the first.
    #[test]
    fn settings_copies_a_career_played_on_in_the_other_build_as_a_second_career() {
        let (machine, mut own) = stable_with_a_career_played_on_in_the_nightly();

        let report = copy_other_channel_saves_internal(&machine.folders, &mut own).unwrap();

        assert_eq!(names(&report.copied_as_new), vec!["Treble"]);
        let mut listed: Vec<String> = own
            .load_saves()
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        listed.sort();
        assert_eq!(
            listed,
            vec![
                "Treble".to_string(),
                crate::commands::game::second_career_name("Treble", "nightly", LATER),
            ]
        );
    }
}
