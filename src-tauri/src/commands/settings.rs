use db::save_manager::SaveManager;
use log::info;
use ofm_core::currency::{self, CurrencyDefinition};
use ofm_core::state::StateManager;
use std::sync::Arc;
use tauri::Manager as TauriManager;

use super::game::{delete_save_internal, map_save_manager_lock_error};
use crate::application::updates::UpdatePreferences;

const SETTINGS_LOAD_FAILED_ERROR: &str = "be.error.settings.loadFailed";
const SETTINGS_PARSE_FAILED_ERROR: &str = "be.error.settings.parseFailed";
const SETTINGS_SAVE_FAILED_ERROR: &str = "be.error.settings.saveFailed";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AppSettings {
    pub theme: String, // "dark" | "light" | "system"
    #[serde(default = "default_language")]
    pub language: String, // "en" | "es" | "pt" | "fr" | "de"
    pub currency: String, // "EUR" | "GBP" | "USD"
    pub default_match_mode: String, // "live" | "spectator" | "delegate"
    pub auto_save: bool,
    pub match_speed: String, // "slow" | "normal" | "fast"
    pub show_match_commentary: bool,
    pub confirm_advance: bool,
    #[serde(default = "default_ui_scale")]
    pub ui_scale: String, // "small" | "normal" | "large" | "xlarge"
    #[serde(default)]
    pub high_contrast: bool,
    /// When true, the Continue button rolls forward several days until the next
    /// event (user match, blocker, transfer deadline, high-priority inbox).
    #[serde(default)]
    pub continue_to_next_event: bool,
    /// The open sidebar's width: "compact" | "standard" | "wide".
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: String,
    /// How the sidebar opens: "normal" | "hover" | "click" | "icons".
    #[serde(default = "default_sidebar_behaviour")]
    pub sidebar_behaviour: String,
    /// Whether the player folded the sidebar to its icon rail, remembered across launches.
    #[serde(default)]
    pub sidebar_collapsed: bool,
    /// When true, a shootout starts in the automatic penalty order without showing the picker.
    #[serde(default)]
    pub skip_shootout_picker: bool,
    /// Whether the game may connect to the internet: bug-report upload today, update checks later
    /// (#583). Off by default and for every settings file written before it existed, so no
    /// install starts going online without the player choosing it.
    #[serde(default)]
    pub online_features: bool,
    /// Whether the main menu looks for an update of this build's own channel (#583, slice D),
    /// while online features are on. Off for every settings file written before it, so turning
    /// online features on never starts update checks by itself (maintainer, 25 Nov).
    #[serde(default)]
    pub auto_update_check: bool,
    /// Whether an update that check finds installs without asking first. Off by default: the
    /// player is shown what the update brings and chooses.
    #[serde(default)]
    pub auto_update_install: bool,
    /// How every list (players, clubs, managers, staff) opens: "table" | "cards". One choice for
    /// the whole game, not one per page (maintainer, 21 Oct).
    #[serde(default = "default_list_view")]
    pub list_view: String,
    /// When a player has no face image, whether the game draws a generated portrait. Off, the
    /// initials placeholder shows instead. On by default, so a settings file written before this
    /// setting existed keeps today's look.
    #[serde(default = "default_generate_player_portraits")]
    pub generate_player_portraits: bool,
    /// The attributes the squad list shows as columns of their own, by their names on a player.
    /// None in a settings file written before they could be chosen, which is the list as it was.
    #[serde(default)]
    pub squad_attribute_columns: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AppSettingsResponse {
    pub settings: AppSettings,
    pub currency: CurrencyDefinition,
    pub supported_currencies: Vec<CurrencyDefinition>,
}

fn default_language() -> String {
    "en".to_string()
}
fn default_ui_scale() -> String {
    "normal".to_string()
}

const SIDEBAR_WIDTHS: [&str; 3] = ["compact", "standard", "wide"];
const SIDEBAR_BEHAVIOURS: [&str; 4] = ["normal", "hover", "click", "icons"];

fn default_sidebar_width() -> String {
    "standard".to_string()
}
fn default_sidebar_behaviour() -> String {
    "normal".to_string()
}

const LIST_VIEWS: [&str; 2] = ["table", "cards"];

fn default_list_view() -> String {
    "table".to_string()
}

fn default_generate_player_portraits() -> bool {
    true
}

/// Like the sidebar's, a list view this build doesn't know falls back to the table.
fn normalize_list_view(settings: &mut AppSettings) {
    if !LIST_VIEWS.contains(&settings.list_view.as_str()) {
        settings.list_view = default_list_view();
    }
}

/// A sidebar value this build doesn't know (one written by a newer build, or edited by hand)
/// falls back to its default. The fields are strings, so such a value parses anyway; this keeps
/// the frontend from ever receiving one outside its TypeScript union.
fn normalize_sidebar(settings: &mut AppSettings) {
    if !SIDEBAR_WIDTHS.contains(&settings.sidebar_width.as_str()) {
        settings.sidebar_width = default_sidebar_width();
    }
    if !SIDEBAR_BEHAVIOURS.contains(&settings.sidebar_behaviour.as_str()) {
        settings.sidebar_behaviour = default_sidebar_behaviour();
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            language: "en".to_string(),
            currency: "EUR".to_string(),
            default_match_mode: "live".to_string(),
            auto_save: true,
            match_speed: "normal".to_string(),
            show_match_commentary: true,
            confirm_advance: false,
            ui_scale: "normal".to_string(),
            high_contrast: false,
            continue_to_next_event: false,
            sidebar_width: default_sidebar_width(),
            sidebar_behaviour: default_sidebar_behaviour(),
            sidebar_collapsed: false,
            skip_shootout_picker: false,
            online_features: false,
            auto_update_check: false,
            auto_update_install: false,
            list_view: default_list_view(),
            generate_player_portraits: default_generate_player_portraits(),
            squad_attribute_columns: Vec::new(),
        }
    }
}

fn response_for_settings(settings: AppSettings) -> AppSettingsResponse {
    let currency = currency::currency_definition(&settings.currency)
        .unwrap_or_else(|| currency::currency_definition(currency::DEFAULT_CURRENCY_CODE).unwrap());

    AppSettingsResponse {
        settings,
        currency,
        supported_currencies: currency::supported_currencies(),
    }
}

fn normalize_loaded_settings(mut settings: AppSettings) -> AppSettings {
    settings.currency = currency::normalize_currency_code(&settings.currency)
        .unwrap_or(currency::DEFAULT_CURRENCY_CODE)
        .to_string();
    normalize_sidebar(&mut settings);
    normalize_list_view(&mut settings);
    settings
}

fn validate_settings(mut settings: AppSettings) -> Result<AppSettings, String> {
    settings.currency = currency::normalize_currency_code(&settings.currency)
        .ok_or("be.error.settings.invalidCurrency".to_string())?
        .to_string();
    normalize_sidebar(&mut settings);
    normalize_list_view(&mut settings);
    Ok(settings)
}

/// The settings file in the app's data directory: written by the Settings screen and read by the
/// advance commands' auto-save check, which must look in the same place.
const SETTINGS_FILE: &str = "settings.json";

fn settings_path<R: tauri::Runtime>(
    app_handle: &tauri::AppHandle<R>,
    error_key: &str,
) -> Result<std::path::PathBuf, String> {
    let dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|_| error_key.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|_| error_key.to_string())?;
    Ok(dir.join(SETTINGS_FILE))
}

/// The saved settings file's text, or `None` when there is none yet or it cannot be read. Read
/// only: unlike `settings_path`, this never creates the app's data directory.
fn stored_settings_text<R: tauri::Runtime>(app_handle: &tauri::AppHandle<R>) -> Option<String> {
    app_handle
        .path()
        .app_data_dir()
        .ok()
        .and_then(|dir| std::fs::read_to_string(dir.join(SETTINGS_FILE)).ok())
}

/// Whether the player's Auto-Save setting is on, for the advance commands (#1181): the saved
/// setting, or the default (on) when there is no settings file yet or it cannot be read.
pub(crate) fn auto_save_enabled<R: tauri::Runtime>(app_handle: &tauri::AppHandle<R>) -> bool {
    auto_save_from(stored_settings_text(app_handle).as_deref())
}

/// Whether the player turned online features on: the saved setting, or off when there is no
/// settings file yet or it cannot be read. Read where the network is about to be reached, so a
/// change takes effect at once.
pub(crate) fn online_features_enabled<R: tauri::Runtime>(app_handle: &tauri::AppHandle<R>) -> bool {
    online_features_from(stored_settings_text(app_handle).as_deref())
}

/// What the player allowed the updater to do (#583, slice D): the saved settings, or nothing at
/// all when there is no settings file yet or it cannot be read. Read when the updater is about to
/// act, so a change takes effect at once.
pub(crate) fn update_preferences<R: tauri::Runtime>(
    app_handle: &tauri::AppHandle<R>,
) -> UpdatePreferences {
    update_preferences_from(stored_settings_text(app_handle).as_deref())
}

fn update_preferences_from(stored: Option<&str>) -> UpdatePreferences {
    stored
        .and_then(|json| serde_json::from_str::<AppSettings>(json).ok())
        .map_or_else(UpdatePreferences::default, |settings| UpdatePreferences {
            online_features: settings.online_features,
            auto_check: settings.auto_update_check,
            auto_install: settings.auto_update_install,
        })
}

fn online_features_from(stored: Option<&str>) -> bool {
    stored
        .and_then(|json| serde_json::from_str::<AppSettings>(json).ok())
        .is_some_and(|settings| settings.online_features)
}

fn auto_save_from(stored: Option<&str>) -> bool {
    stored
        .and_then(|json| serde_json::from_str::<AppSettings>(json).ok())
        .map_or(AppSettings::default().auto_save, |settings| {
            settings.auto_save
        })
}

#[tauri::command]
pub fn get_settings(app_handle: tauri::AppHandle) -> Result<AppSettingsResponse, String> {
    log::debug!("[cmd] get_settings");
    let path = settings_path(&app_handle, SETTINGS_LOAD_FAILED_ERROR)?;
    if !path.exists() {
        return Ok(response_for_settings(AppSettings::default()));
    }
    let json =
        std::fs::read_to_string(&path).map_err(|_| SETTINGS_LOAD_FAILED_ERROR.to_string())?;
    let settings =
        serde_json::from_str(&json).map_err(|_| SETTINGS_PARSE_FAILED_ERROR.to_string())?;
    Ok(response_for_settings(normalize_loaded_settings(settings)))
}

#[tauri::command]
pub fn save_settings(app_handle: tauri::AppHandle, settings: AppSettings) -> Result<(), String> {
    let settings = validate_settings(settings)?;
    info!(
        "[cmd] save_settings: theme={}, lang={}",
        settings.theme, settings.language
    );
    let path = settings_path(&app_handle, SETTINGS_SAVE_FAILED_ERROR)?;
    let json = serde_json::to_string_pretty(&settings)
        .map_err(|_| SETTINGS_SAVE_FAILED_ERROR.to_string())?;
    std::fs::write(&path, json).map_err(|_| SETTINGS_SAVE_FAILED_ERROR.to_string())
}

/// The save left in place because its career is open.
#[derive(Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
pub struct KeptCareer {
    pub save_id: String,
    pub name: String,
}

/// What stayed in the saves folder after clearing.
#[derive(Debug, Default, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
pub struct ClearSavesReport {
    pub kept: Option<KeptCareer>,
    pub failed_names: Vec<String>,
    pub unread_count: usize,
    pub index_update_failed: bool,
}

pub(super) fn clear_all_saves_internal(
    state: &StateManager,
    saves: &mut SaveManager,
    folders: &super::channel_save_copy::DataFolders,
) -> Result<ClearSavesReport, String> {
    // As in saving::exit_to_menu, take the lifecycle lock after the save manager.
    // A replacement career cannot become active partway through the deletes.
    // As with index writes, a disk without file locks still supports clearing.
    let _import_lock = match db::save_index_manager::try_lock_import(&folders.lock_file()) {
        Ok(Some(lock)) => Some(lock),
        Ok(None) => return Err(super::channel_save_copy::BUSY_ERROR.to_string()),
        Err(error) => {
            log::warn!("[saves] cannot lock the folder ({error}), clearing without a lock");
            None
        }
    };
    let _operation = crate::application::live_session::operation();
    saves.reread_index()?;
    Ok(clear_listed_saves(state, saves))
}

fn clear_listed_saves(state: &StateManager, saves: &mut SaveManager) -> ClearSavesReport {
    let open_id = state.get_save_id();
    let (remaining, index_error) = delete_other_saves(state, saves, open_id.as_deref());
    clear_report(saves, remaining, open_id.as_deref(), index_error)
}

fn delete_other_saves(
    state: &StateManager,
    saves: &mut SaveManager,
    open_id: Option<&str>,
) -> (Vec<db::save_index::SaveEntry>, bool) {
    // A delete refreshes the index. Take one list without retrying unread files,
    // which would silently add any recovered careers to this clear.
    let mut remaining = saves.list_saves().to_vec();
    let mut index_update_failed = false;
    remaining.retain(|save| {
        if open_id == Some(save.id.as_str()) {
            return true;
        }
        // A full save can bring a deleted career back before the report.
        // An index write error also comes after the file was removed.
        match delete_save_internal(state, saves, &save.id) {
            Ok(deleted) => !deleted,
            Err(error) => {
                log::warn!("[saves] could not finish deleting {}: {error}", save.id);
                let index_error = error == db::save_index_manager::SAVE_INDEX_WRITE_ERROR;
                index_update_failed |= index_error;
                !index_error
            }
        }
    });
    (remaining, index_update_failed)
}

fn clear_report(
    saves: &SaveManager,
    remaining: Vec<db::save_index::SaveEntry>,
    open_id: Option<&str>,
    index_update_failed: bool,
) -> ClearSavesReport {
    let mut report = ClearSavesReport {
        index_update_failed,
        unread_count: db::save_index::unread_files_remaining(
            saves.saves_dir(),
            &saves.unread_save_files(),
        ),
        ..Default::default()
    };
    // A failed delete can still be followed by removal in another window.
    for save in remaining {
        if open_id == Some(save.id.as_str()) {
            if saves
                .save_db_path(&save.id)
                .is_some_and(|path| path.is_file())
            {
                report.kept = Some(KeptCareer {
                    save_id: save.id,
                    name: save.name,
                });
            }
        } else if save.names_a_save_in(saves.saves_dir()) {
            report.failed_names.push(save.name);
        }
    }
    report
}

#[tauri::command]
pub async fn clear_all_saves(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<StateManager>>,
    sm_state: tauri::State<'_, Arc<crate::SaveManagerState>>,
) -> Result<ClearSavesReport, String> {
    log::warn!("[cmd] clear_all_saves: deleting saves except the open career");
    let mut saves = map_save_manager_lock_error(sm_state.0.lock())?;
    let folders = super::channel_save_copy::DataFolders::of(&app)?;
    clear_all_saves_internal(&state, &mut saves, &folders)
}

#[cfg(test)]
mod clear_saves_tests {
    use super::{clear_all_saves_internal, clear_listed_saves, ClearSavesReport, KeptCareer};
    use crate::application::{auto_save, career::install_career, saving};
    use crate::commands::game::testkit::make_bootstrap_test_game;
    use db::save_manager::SaveManager;
    use ofm_core::state::{Career, StateManager};
    use std::fs;
    use std::sync::Mutex;

    use crate::commands::channel_save_copy::{lock_import, DataFolders};
    use crate::release_channel::ReleaseChannel;

    fn clear(state: &StateManager, saves: &mut SaveManager) -> Result<ClearSavesReport, String> {
        let folders = DataFolders::under(saves.saves_dir(), ReleaseChannel::Stable);
        clear_all_saves_internal(state, saves, &folders)
    }

    /// Given another window clearing or copying, when a clear competes with it,
    /// then it stops before deleting anything and can be retried once the lock is free.
    #[test]
    fn clearing_is_refused_while_another_window_holds_the_folder() {
        let root = tempfile::tempdir().unwrap();
        let folders = DataFolders::under(root.path(), ReleaseChannel::Stable);
        let mut saves = SaveManager::init(
            &root
                .path()
                .join(ReleaseChannel::Stable.identifier())
                .join("saves"),
        )
        .unwrap();
        let id = saves
            .create_save(&make_bootstrap_test_game(), "Cup")
            .unwrap();
        let path = saves.save_db_path(&id).unwrap();
        let lock = lock_import(&folders).unwrap();
        let menu = StateManager::new();

        let result = clear_all_saves_internal(&menu, &mut saves, &folders);

        assert_eq!(result.unwrap_err(), "be.error.saveCopy.busy");
        assert!(path.is_file());
        drop(lock);
        clear_all_saves_internal(&menu, &mut saves, &folders).unwrap();
        assert!(!path.exists());
    }

    /// Given a lock file that cannot be opened, when the player clears,
    /// then clearing still works on that disk.
    #[test]
    fn clearing_still_works_when_the_folder_lock_cannot_be_opened() {
        let mut open = OpenCareer::new();
        let folders = DataFolders::under(open.dir.path(), ReleaseChannel::Stable);
        fs::create_dir_all(folders.lock_file()).unwrap();
        let path = open.saves.save_db_path(&open.id).unwrap();

        let report =
            clear_all_saves_internal(&StateManager::new(), &mut open.saves, &folders).unwrap();

        assert_eq!(report, ClearSavesReport::default());
        assert!(!path.exists());
    }

    /// Given an exit holding the operation lock, when clearing starts during the exit,
    /// then it waits and reads which career is open only after the exit finishes.
    #[test]
    fn clearing_waits_for_the_current_operation_before_choosing_what_to_keep() {
        let mut open = OpenCareer::new();
        let path = open.saves.save_db_path(&open.id).unwrap();
        let operation = crate::application::live_session::operation();
        let (sender, receiver) = std::sync::mpsc::channel();
        let state = &open.state;
        let saves = &mut open.saves;

        std::thread::scope(|scope| {
            let worker = scope.spawn(move || {
                crate::application::live_session::GATE_ATTEMPT
                    .with(|hook| *hook.borrow_mut() = Some(sender));
                clear(state, saves)
            });
            let attempted = receiver.recv_timeout(std::time::Duration::from_secs(2));
            let waiting = !worker.is_finished() && path.is_file();
            state.clear_game();
            state.clear_save_id();
            drop(operation);

            attempted.expect("clear reached the operation lock");
            assert!(waiting);
            assert_eq!(worker.join().unwrap().unwrap(), ClearSavesReport::default());
        });
        assert!(!path.exists());
    }

    struct OpenCareer {
        dir: tempfile::TempDir,
        saves: SaveManager,
        state: StateManager,
        id: String,
        career: Career,
    }

    impl OpenCareer {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let mut saves = SaveManager::init(dir.path()).unwrap();
            let state = StateManager::new();
            let game = make_bootstrap_test_game();
            let id = saves.create_save(&game, "Treble").unwrap();
            let token = install_career(&state, game, Default::default(), Some(id.clone()));
            Self {
                dir,
                saves,
                state,
                id,
                career: Career::Token(token),
            }
        }

        fn clear_and_advance(&mut self) -> chrono::NaiveDate {
            clear(&self.state, &mut self.saves).unwrap();
            let before = auto_save::game_date(&self.state).unwrap();
            self.state
                .update_game_for(self.career, |game| game.clock.advance_days(7))
                .unwrap();
            before
        }
    }

    fn assert_listed_and_saved(dir: &std::path::Path, id: &str, before: chrono::NaiveDate) {
        let mut reader = SaveManager::init(dir).unwrap();
        assert!(reader
            .load_saves()
            .unwrap()
            .iter()
            .any(|entry| entry.id == id));
        let game = reader.load_game(id).unwrap();
        assert_eq!(
            game.clock.current_date.date_naive(),
            before + chrono::Days::new(7)
        );
    }

    /// Given an open career and two others, one with the same name,
    /// when saves are cleared, then only the open file and its index entry survive.
    #[test]
    fn clearing_keeps_only_the_open_career_and_reports_its_identity() {
        let mut open = OpenCareer::new();
        let game = make_bootstrap_test_game();
        let other = open.saves.create_save(&game, "Other").unwrap();
        let namesake = open.saves.create_save(&game, "Treble").unwrap();
        let other_file = open.saves.save_db_path(&other).unwrap();
        let namesake_file = open.saves.save_db_path(&namesake).unwrap();
        let active_file = open.saves.save_db_path(&open.id).unwrap();
        assert!(other_file.is_file() && namesake_file.is_file());

        let report = clear(&open.state, &mut open.saves).unwrap();

        assert!(active_file.is_file());
        assert!(!other_file.exists() && !namesake_file.exists());
        let listed = SaveManager::init(open.dir.path())
            .unwrap()
            .load_saves()
            .unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, open.id);
        assert_eq!(open.state.get_save_id().as_ref(), Some(&open.id));
        assert_eq!(
            report.kept,
            Some(KeptCareer {
                save_id: open.id,
                name: "Treble".into()
            })
        );
    }

    /// Given copies kept from before an upgrade, of the open career and of another,
    /// when saves are cleared, then only the other's copy goes.
    #[test]
    fn clearing_keeps_the_copies_of_the_open_career_only() {
        let mut open = OpenCareer::new();
        let other = open
            .saves
            .create_save(&make_bootstrap_test_game(), "Other")
            .unwrap();
        let folder = open.dir.path().join("before-upgrade/v26.1");
        std::fs::create_dir_all(&folder).unwrap();
        let [own_copy, other_copy] = [&open.id, &other].map(|id| folder.join(format!("{id}.db")));
        std::fs::write(&own_copy, b"kept").unwrap();
        std::fs::write(&other_copy, b"kept").unwrap();

        clear(&open.state, &mut open.saves).unwrap();

        assert!(own_copy.exists());
        assert!(!other_copy.exists());
    }

    /// Given progress after clearing, when the player saves, then the listed career loads that progress.
    #[test]
    fn saving_after_clearing_writes_the_open_career() {
        let mut open = OpenCareer::new();
        let before = open.clear_and_advance();
        saving::persist_active_game(&open.state, &mut open.saves, open.career).unwrap();
        assert_listed_and_saved(open.dir.path(), &open.id, before);
    }

    /// Given a new week after clearing, when auto-save runs, then the listed career loads the new week.
    #[test]
    fn weekly_auto_save_after_clearing_writes_the_open_career() {
        let mut open = OpenCareer::new();
        let before = open.clear_and_advance();
        let saves = Mutex::new(open.saves);
        assert_eq!(
            auto_save::save_if_a_new_week(&open.state, &saves, || true, Some(before), open.career),
            auto_save::AutoSave::Saved
        );
        assert_listed_and_saved(open.dir.path(), &open.id, before);
    }

    /// Given progress after clearing, when the player exits to the menu, then exit saves and closes the career.
    #[test]
    fn exiting_to_the_menu_after_clearing_saves_and_closes_the_career() {
        let mut open = OpenCareer::new();
        let before = open.clear_and_advance();
        assert!(saving::exit_to_menu(&open.state, &mut open.saves).unwrap());
        assert_eq!(open.state.get_save_id(), None);
        assert!(open.state.get_game(|_| ()).is_none());
        assert_listed_and_saved(open.dir.path(), &open.id, before);
    }

    /// Given no open career, when the player clears saves, then all files and entries are gone.
    #[test]
    fn clearing_from_the_menu_deletes_every_save() {
        let dir = tempfile::tempdir().unwrap();
        let mut saves = SaveManager::init(dir.path()).unwrap();
        let game = make_bootstrap_test_game();
        let files = ["First", "Second"].map(|name| {
            let id = saves.create_save(&game, name).unwrap();
            saves.save_db_path(&id).unwrap()
        });
        assert!(files.iter().all(|file| file.is_file()));

        assert_eq!(
            clear(&StateManager::new(), &mut saves).unwrap(),
            ClearSavesReport::default()
        );
        assert!(files.iter().all(|file| !file.exists()));
        assert!(SaveManager::init(dir.path())
            .unwrap()
            .load_saves()
            .unwrap()
            .is_empty());
    }

    /// Given a career that was never saved, when saves are cleared, then no save is kept.
    #[test]
    fn an_unsaved_career_does_not_protect_other_saves() {
        let dir = tempfile::tempdir().unwrap();
        let mut saves = SaveManager::init(dir.path()).unwrap();
        let state = StateManager::new();
        let game = make_bootstrap_test_game();
        let other = saves.create_save(&game, "Other").unwrap();
        let file = saves.save_db_path(&other).unwrap();
        install_career(&state, game, Default::default(), None);

        assert_eq!(
            clear(&state, &mut saves).unwrap(),
            ClearSavesReport::default()
        );
        assert!(!file.exists());
        assert!(state.get_game(|_| ()).is_some());
    }

    /// Given the open file has disappeared but is still indexed, when clearing,
    /// then the other file is removed and no file is reported as kept.
    #[test]
    fn a_missing_open_file_does_not_protect_other_saves() {
        let mut open = OpenCareer::new();
        let other = open
            .saves
            .create_save(&make_bootstrap_test_game(), "Other")
            .unwrap();
        let file = open.saves.save_db_path(&other).unwrap();
        std::fs::remove_file(open.saves.save_db_path(&open.id).unwrap()).unwrap();

        assert_eq!(
            clear(&open.state, &mut open.saves).unwrap(),
            ClearSavesReport::default()
        );
        assert!(!file.exists());
    }

    /// Given a directory in place of the middle save, when clearing during a career,
    /// then both neighbours go and the blocked save is named separately from the open one.
    #[test]
    fn clearing_continues_past_a_blocked_save_and_names_it() {
        let mut open = OpenCareer::new();
        let game = make_bootstrap_test_game();
        let name = "be.save.defaultName?manager=Jane%20Doe";
        let [first, blocked, last] = ["First", name, "Last"].map(|name| {
            let id = open.saves.create_save(&game, name).unwrap();
            open.saves.save_db_path(&id).unwrap()
        });
        fs::remove_file(&blocked).unwrap();
        fs::create_dir(&blocked).unwrap();
        let folder = open.dir.path().join("before-upgrade/v26.1");
        fs::create_dir_all(&folder).unwrap();
        let copy = folder.join(blocked.file_name().unwrap());
        fs::write(&copy, b"kept").unwrap();

        let report = clear(&open.state, &mut open.saves).unwrap();

        assert_eq!(report.failed_names, [name]);
        assert_eq!(report.kept.unwrap().save_id, open.id);
        assert!(!report.index_update_failed);
        assert!(open.saves.save_db_path(&open.id).unwrap().is_file());
        assert!(blocked.is_dir() && copy.is_file());
        assert!(!first.exists() && !last.exists());
        let fresh = SaveManager::init(open.dir.path()).unwrap();
        assert_eq!(
            fresh
                .list_saves()
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            ["Treble", name]
        );
    }

    /// Given two careers and a file a rebuild cannot read, when clearing twice,
    /// then both reports count the unread file and its bytes stay untouched.
    #[test]
    fn repeated_clears_leave_and_count_unread_files() {
        let mut open = OpenCareer::new();
        let game = make_bootstrap_test_game();
        let second = open.saves.create_save(&game, "Second").unwrap();
        let unread = open.saves.create_save(&game, "Unread").unwrap();
        let path = open.saves.save_db_path(&unread).unwrap();
        let before = fs::read(&path).unwrap();
        fs::write(path.with_extension("db-wal"), b"busy").unwrap();
        fs::remove_file(open.dir.path().join("save_index.json")).unwrap();

        for _ in 0..2 {
            let report = clear(&StateManager::new(), &mut open.saves).unwrap();
            assert_eq!(
                report,
                ClearSavesReport {
                    unread_count: 1,
                    ..Default::default()
                }
            );
            assert_eq!(fs::read(&path).unwrap(), before);
            let fresh = SaveManager::init(open.dir.path()).unwrap();
            assert!(fresh.list_saves().is_empty());
            assert_eq!(fresh.unread_save_files(), [format!("{unread}.db")]);
            assert!(!open.dir.path().join(format!("{second}.db")).exists());
            assert!(!open.dir.path().join(format!("{}.db", open.id)).exists());
        }
    }

    /// Given a file last listed as unread, when it can be read again,
    /// then clearing leaves its recovery to the next visit to Load Game.
    #[test]
    fn clearing_does_not_promote_an_unread_file_to_a_delete_target() {
        let mut open = OpenCareer::new();
        let path = open.saves.save_db_path(&open.id).unwrap();
        let wal = path.with_extension("db-wal");
        fs::write(&wal, b"busy").unwrap();
        fs::remove_file(open.dir.path().join("save_index.json")).unwrap();
        open.saves.reread_index().unwrap();
        assert_eq!(open.saves.unread_save_files().len(), 1);
        fs::remove_file(wal).unwrap();

        let report = clear(&StateManager::new(), &mut open.saves).unwrap();

        assert_eq!(report.unread_count, 1);
        assert_eq!(
            SaveManager::init(open.dir.path())
                .unwrap()
                .load_saves()
                .unwrap()[0]
                .id,
            open.id
        );
    }

    /// Given two unread files and a stale name, when clearing, then both real files are counted.
    #[test]
    fn clearing_counts_each_unread_file_still_in_the_folder() {
        let mut open = OpenCareer::new();
        let game = make_bootstrap_test_game();
        let [first, second, gone] = ["First", "Second", "Gone"].map(|name| {
            let id = open.saves.create_save(&game, name).unwrap();
            let path = open.saves.save_db_path(&id).unwrap();
            fs::write(path.with_extension("db-wal"), b"busy").unwrap();
            path
        });
        fs::remove_file(open.dir.path().join("save_index.json")).unwrap();
        open.saves.reread_index().unwrap();
        assert_eq!(open.saves.unread_save_files().len(), 3);
        fs::remove_file(gone).unwrap();

        let report = clear(&open.state, &mut open.saves).unwrap();

        assert_eq!(report.unread_count, 2);
        assert!(first.is_file() && second.is_file());
        assert_eq!(report.kept.unwrap().save_id, open.id);
    }

    /// Given a stale unread name, when its file is gone, then the count excludes it.
    #[test]
    fn an_unread_file_no_longer_in_the_folder_is_not_counted() {
        let mut open = OpenCareer::new();
        let path = open.saves.save_db_path(&open.id).unwrap();
        fs::write(path.with_extension("db-wal"), b"busy").unwrap();
        fs::remove_file(open.dir.path().join("save_index.json")).unwrap();
        open.saves.reread_index().unwrap();
        assert_eq!(open.saves.unread_save_files().len(), 1);
        fs::remove_file(path).unwrap();

        let report = clear(&StateManager::new(), &mut open.saves).unwrap();

        assert_eq!(report, ClearSavesReport::default());
    }

    /// Given a broken index after the list was read, when deleting removes the files
    /// but cannot update the index, then the copies go too and no career is reported as left.
    #[test]
    fn a_late_index_error_is_not_a_kept_save() {
        let mut open = OpenCareer::new();
        let next = open
            .saves
            .create_save(&make_bootstrap_test_game(), "Next")
            .unwrap();
        let folder = open.dir.path().join("before-upgrade/v26.1");
        fs::create_dir_all(&folder).unwrap();
        let copy = folder.join(format!("{}.db", open.id));
        fs::write(&copy, b"kept").unwrap();
        let index = open.dir.path().join("save_index.json");
        let old = fs::read(&index).unwrap();
        fs::write(&index, b"broken").unwrap();

        let report = clear_listed_saves(&StateManager::new(), &mut open.saves);

        assert_eq!(
            report,
            ClearSavesReport {
                index_update_failed: true,
                ..Default::default()
            }
        );
        assert!(!copy.exists());
        assert!(!open.dir.path().join(format!("{}.db", open.id)).exists());
        assert!(!open.dir.path().join(format!("{next}.db")).exists());
        fs::write(index, old).unwrap();
        assert_eq!(
            clear(&StateManager::new(), &mut open.saves).unwrap(),
            ClearSavesReport::default()
        );
        assert!(SaveManager::init(open.dir.path())
            .unwrap()
            .list_saves()
            .is_empty());
    }

    /// Given a broken index before the clear, when the list cannot be read, then nothing is deleted.
    #[test]
    fn clearing_never_deletes_from_a_cached_list_after_a_read_error() {
        let mut open = OpenCareer::new();
        let path = open.saves.save_db_path(&open.id).unwrap();
        fs::write(open.dir.path().join("save_index.json"), b"broken").unwrap();

        let error = clear(&StateManager::new(), &mut open.saves).unwrap_err();

        assert_eq!(error, "be.error.saveIndex.loadFailed");
        assert!(path.is_file());
    }

    /// Given a successful delete, when another window saves again before the report,
    /// then the new save stays on disk without a false deletion failure.
    #[test]
    fn a_save_recreated_after_deletion_is_not_reported_as_a_failure() {
        let mut other = OpenCareer::new();
        let mut here = SaveManager::init(other.dir.path()).unwrap();
        let (remaining, index_error) =
            super::delete_other_saves(&StateManager::new(), &mut here, None);
        assert!(here.list_saves().is_empty());
        saving::persist_active_game(&other.state, &mut other.saves, other.career).unwrap();

        let report = super::clear_report(&here, remaining, None, index_error);

        assert_eq!(report, ClearSavesReport::default());
        assert!(other.saves.save_db_path(&other.id).unwrap().is_file());
        assert_eq!(
            SaveManager::init(other.dir.path()).unwrap().list_saves()[0].id,
            other.id
        );
    }

    /// Given a delete that removed the file but failed to write the index,
    /// when another window saves again before the report, then only the index warning stays.
    #[test]
    fn a_save_recreated_after_an_index_error_is_not_a_failed_delete() {
        let mut other = OpenCareer::new();
        let mut here = SaveManager::init(other.dir.path()).unwrap();
        let file = here.save_db_path(&other.id).unwrap();
        let index = other.dir.path().join("save_index.json");
        let old = fs::read(&index).unwrap();
        fs::write(&index, b"broken").unwrap();
        let (remaining, index_error) =
            super::delete_other_saves(&StateManager::new(), &mut here, None);
        assert!(!file.exists());
        fs::write(index, old).unwrap();
        saving::persist_active_game(&other.state, &mut other.saves, other.career).unwrap();

        let report = super::clear_report(&here, remaining, None, index_error);

        assert!(file.is_file());
        assert_eq!(
            report,
            ClearSavesReport {
                index_update_failed: true,
                ..Default::default()
            }
        );
    }

    /// Given play in another window, when it saves again after a clear,
    /// then its new progress loads and the next clear sees the new file.
    #[test]
    fn a_second_clear_reads_a_career_saved_again_by_another_window() {
        let mut other = OpenCareer::new();
        let mut here = SaveManager::init(other.dir.path()).unwrap();
        let path = other.saves.save_db_path(&other.id).unwrap();
        let menu = StateManager::new();
        clear(&menu, &mut here).unwrap();
        assert!(!path.exists());
        let before = auto_save::game_date(&other.state).unwrap();
        other
            .state
            .update_game_for(other.career, |game| game.clock.advance_days(7))
            .unwrap();
        saving::persist_active_game(&other.state, &mut other.saves, other.career).unwrap();
        assert_listed_and_saved(other.dir.path(), &other.id, before);

        let report = clear(&menu, &mut here).unwrap();

        assert_eq!(report, ClearSavesReport::default());
        assert!(!path.exists());
        assert!(SaveManager::init(other.dir.path())
            .unwrap()
            .list_saves()
            .is_empty());
    }
}

#[cfg(test)]
mod tests {

    /// Given no settings file, a file with Auto-Save off, and one that does not read; when the
    /// advance asks whether to auto-save; then on (the default), off, and on again (#1181).
    #[test]
    fn auto_save_follows_the_saved_setting_and_defaults_to_on() {
        let off = serde_json::to_string(&AppSettings {
            auto_save: false,
            ..AppSettings::default()
        })
        .unwrap();

        assert!(auto_save_from(None));
        assert!(!auto_save_from(Some(&off)));
        assert!(auto_save_from(Some("not json")));
    }

    /// Given a settings file written before the update settings existed, and one in which the
    ///      player turned on online features only
    /// When the updater reads what it may do
    /// Then it may do nothing: both update switches start off, so turning online features on
    ///      never starts checking by itself (#583).
    #[test]
    fn update_checks_and_installs_start_off() {
        let before_the_setting = r#"{"theme":"dark","language":"en","currency":"EUR","default_match_mode":"live","auto_save":true,"match_speed":"normal","show_match_commentary":true,"confirm_advance":false,"online_features":true}"#;

        assert_eq!(
            update_preferences_from(Some(before_the_setting)),
            UpdatePreferences {
                online_features: true,
                auto_check: false,
                auto_install: false,
            }
        );
        assert_eq!(update_preferences_from(None), UpdatePreferences::default());
        assert_eq!(
            update_preferences_from(Some("not json")),
            UpdatePreferences::default()
        );
    }

    /// Given a settings file in which the player turned on online features, the automatic check
    ///      and auto-install
    /// When the updater reads what it may do
    /// Then it reads each switch as saved.
    #[test]
    fn update_preferences_follow_the_saved_settings() {
        let all_on = serde_json::to_string(&AppSettings {
            online_features: true,
            auto_update_check: true,
            auto_update_install: true,
            ..AppSettings::default()
        })
        .unwrap();
        let check_only = serde_json::to_string(&AppSettings {
            online_features: true,
            auto_update_check: true,
            ..AppSettings::default()
        })
        .unwrap();

        assert_eq!(
            update_preferences_from(Some(&all_on)),
            UpdatePreferences {
                online_features: true,
                auto_check: true,
                auto_install: true,
            }
        );
        assert_eq!(
            update_preferences_from(Some(&check_only)),
            UpdatePreferences {
                online_features: true,
                auto_check: true,
                auto_install: false,
            }
        );
    }

    use super::{
        auto_save_from, normalize_loaded_settings, online_features_from, response_for_settings,
        update_preferences_from, validate_settings, AppSettings, UpdatePreferences,
    };

    /// Given a fresh install (no settings file), a settings file written before online features
    /// existed, and one that does not read
    /// When the game asks whether it may go online
    /// Then the answer is no each time: nobody starts online without choosing it (#583).
    #[test]
    fn online_features_are_off_until_the_player_turns_them_on() {
        let before_the_setting = r#"{"theme":"dark","language":"en","currency":"EUR","default_match_mode":"live","auto_save":true,"match_speed":"normal","show_match_commentary":true,"confirm_advance":false}"#;

        assert!(!online_features_from(None));
        assert!(!online_features_from(Some(before_the_setting)));
        assert!(!online_features_from(Some("not json")));
        assert!(!AppSettings::default().online_features);
    }

    /// Given a settings file in which the player turned online features on
    /// When the game asks whether it may go online
    /// Then it may.
    #[test]
    fn online_features_follow_the_saved_setting() {
        let on = serde_json::to_string(&AppSettings {
            online_features: true,
            ..AppSettings::default()
        })
        .unwrap();

        assert!(online_features_from(Some(&on)));
    }

    fn make_settings(currency: &str) -> AppSettings {
        AppSettings {
            currency: currency.to_string(),
            ..AppSettings::default()
        }
    }

    #[test]
    fn normalizes_loaded_settings_to_supported_currency() {
        let settings = normalize_loaded_settings(make_settings("gbp"));

        assert_eq!(settings.currency, "GBP");
    }

    #[test]
    fn falls_back_to_default_currency_when_loaded_settings_are_invalid() {
        let settings = normalize_loaded_settings(make_settings("CAD"));

        assert_eq!(settings.currency, "EUR");
    }

    #[test]
    fn rejects_invalid_currency_when_saving_settings() {
        let result = validate_settings(make_settings("CAD"));

        assert_eq!(result.unwrap_err(), "be.error.settings.invalidCurrency");
    }

    /// Given a settings file written before the sidebar settings existed
    /// When it is loaded
    /// Then the sidebar is today's: standard width, normal behaviour, not folded.
    #[test]
    fn a_settings_file_from_before_the_sidebar_settings_opens_todays_sidebar() {
        let json = r#"{"theme":"dark","language":"en","currency":"EUR","default_match_mode":"live",
            "auto_save":true,"match_speed":"normal","show_match_commentary":true,
            "confirm_advance":false,"ui_scale":"normal","high_contrast":false}"#;

        let settings: AppSettings = serde_json::from_str(json).expect("an older settings file");

        assert_eq!(settings.sidebar_width, "standard");
        assert_eq!(settings.sidebar_behaviour, "normal");
        assert!(!settings.sidebar_collapsed);
    }

    /// Given a settings file with sidebar values this build doesn't know (written by a newer build)
    /// When it is loaded, or saved
    /// Then each falls back to its default rather than failing the whole file.
    #[test]
    fn an_unknown_sidebar_value_falls_back_to_its_default() {
        let unknown = AppSettings {
            sidebar_width: "enormous".to_string(),
            sidebar_behaviour: "teleport".to_string(),
            ..AppSettings::default()
        };

        let loaded = normalize_loaded_settings(unknown.clone());
        assert_eq!(loaded.sidebar_width, "standard");
        assert_eq!(loaded.sidebar_behaviour, "normal");

        let saved = validate_settings(unknown).expect("an unknown sidebar value is not an error");
        assert_eq!(saved.sidebar_width, "standard");
        assert_eq!(saved.sidebar_behaviour, "normal");
    }

    /// Given a compact sidebar that expands on click and that the player folded
    /// When the settings are written and read back
    /// Then all three survive, and a known value is left as it is.
    #[test]
    fn the_sidebar_settings_survive_a_save_and_a_load() {
        let chosen = AppSettings {
            sidebar_width: "compact".to_string(),
            sidebar_behaviour: "click".to_string(),
            sidebar_collapsed: true,
            ..AppSettings::default()
        };

        let json = serde_json::to_string(&validate_settings(chosen).expect("valid")).expect("json");
        let read: AppSettings = serde_json::from_str(&json).expect("read back");
        let read = normalize_loaded_settings(read);

        assert_eq!(read.sidebar_width, "compact");
        assert_eq!(read.sidebar_behaviour, "click");
        assert!(read.sidebar_collapsed);
    }

    /// Given a settings file written before the shootout picker setting existed
    /// When it is loaded
    /// Then the picker is not skipped: a shootout asks for the penalty order, as it does by default.
    #[test]
    fn a_settings_file_from_before_the_shootout_picker_setting_shows_the_picker() {
        let json = r#"{"theme":"dark","language":"en","currency":"EUR","default_match_mode":"live",
            "auto_save":true,"match_speed":"normal","show_match_commentary":true,
            "confirm_advance":false,"ui_scale":"normal","high_contrast":false,
            "continue_to_next_event":false,"sidebar_width":"standard",
            "sidebar_behaviour":"normal","sidebar_collapsed":false}"#;

        let settings: AppSettings = serde_json::from_str(json).expect("an older settings file");

        assert!(!settings.skip_shootout_picker);
    }

    /// Given a player who chose to skip the shootout picker
    /// When the settings are written and read back
    /// Then the choice survives, so the next shootout uses the automatic order without asking.
    #[test]
    fn skipping_the_shootout_picker_survives_a_save_and_a_load() {
        let chosen = AppSettings {
            skip_shootout_picker: true,
            ..AppSettings::default()
        };

        let json = serde_json::to_string(&validate_settings(chosen).expect("valid")).expect("json");
        let read: AppSettings = serde_json::from_str(&json).expect("read back");
        let read = normalize_loaded_settings(read);

        assert!(read.skip_shootout_picker);
    }

    /// Given a player who chose to see pace and dribbling in the squad list
    /// When the settings are written and read back
    /// Then the choice survives.
    #[test]
    fn the_squad_columns_survive_a_save_and_a_load() {
        let columns = vec!["pace".to_string(), "dribbling".to_string()];
        let chosen = AppSettings {
            squad_attribute_columns: columns.clone(),
            ..AppSettings::default()
        };

        let saved = validate_settings(chosen).expect("valid");
        let json = serde_json::to_string(&saved).expect("json");
        let read: AppSettings = serde_json::from_str(&json).expect("read back");

        assert_eq!(
            normalize_loaded_settings(read).squad_attribute_columns,
            columns
        );
    }

    /// Given a settings file written before the squad list's columns could be chosen
    /// When it is loaded
    /// Then the list has none, as it always has.
    #[test]
    fn settings_from_before_the_squad_columns_load_with_none() {
        let mut json = serde_json::to_value(AppSettings::default()).expect("json");
        json.as_object_mut()
            .expect("an object")
            .remove("squad_attribute_columns")
            .expect("the field was written");

        let older: AppSettings = serde_json::from_value(json).expect("an older settings file");

        assert!(older.squad_attribute_columns.is_empty());
    }

    /// Given a settings file written before lists could be shown as cards
    /// When it is loaded
    /// Then every list opens as a table, as it always has.
    #[test]
    fn a_settings_file_from_before_the_list_view_opens_lists_as_tables() {
        let json = r#"{"theme":"dark","language":"en","currency":"EUR","default_match_mode":"live",
            "auto_save":true,"match_speed":"normal","show_match_commentary":true,
            "confirm_advance":false,"ui_scale":"normal","high_contrast":false}"#;

        let settings: AppSettings = serde_json::from_str(json).expect("an older settings file");

        assert_eq!(settings.list_view, "table");
    }

    /// Given a list view this build doesn't know (written by a newer build, or edited by hand)
    /// When the settings are loaded, or saved
    /// Then lists open as tables rather than the frontend receiving a value outside its union.
    #[test]
    fn an_unknown_list_view_falls_back_to_the_table() {
        let unknown = AppSettings {
            list_view: "carousel".to_string(),
            ..AppSettings::default()
        };

        assert_eq!(
            normalize_loaded_settings(unknown.clone()).list_view,
            "table"
        );
        let saved = validate_settings(unknown).expect("an unknown list view is not an error");
        assert_eq!(saved.list_view, "table");
    }

    /// Given a player who chose cards for every list
    /// When the settings are written and read back
    /// Then lists still open as cards.
    #[test]
    fn the_list_view_survives_a_save_and_a_load() {
        let chosen = AppSettings {
            list_view: "cards".to_string(),
            ..AppSettings::default()
        };

        let json = serde_json::to_string(&validate_settings(chosen).expect("valid")).expect("json");
        let read: AppSettings = serde_json::from_str(&json).expect("read back");

        assert_eq!(normalize_loaded_settings(read).list_view, "cards");
    }

    /// Given a settings file written before the player-portrait setting existed
    /// When it is loaded
    /// Then generated portraits are still on: existing players keep today's look.
    #[test]
    fn a_settings_file_from_before_the_portrait_setting_generates_portraits() {
        let json = r#"{"theme":"dark","language":"en","currency":"EUR","default_match_mode":"live",
            "auto_save":true,"match_speed":"normal","show_match_commentary":true,
            "confirm_advance":false,"ui_scale":"normal","high_contrast":false}"#;

        let settings: AppSettings = serde_json::from_str(json).expect("an older settings file");

        assert!(settings.generate_player_portraits);
    }

    /// Given a player who turned generated portraits off
    /// When the settings are written and read back
    /// Then the choice survives, so faceless players show the initials placeholder.
    #[test]
    fn the_portrait_setting_survives_a_save_and_a_load() {
        let chosen = AppSettings {
            generate_player_portraits: false,
            ..AppSettings::default()
        };

        let json = serde_json::to_string(&validate_settings(chosen).expect("valid")).expect("json");
        let read: AppSettings = serde_json::from_str(&json).expect("read back");
        let read = normalize_loaded_settings(read);

        assert!(!read.generate_player_portraits);
    }

    #[test]
    fn includes_supported_currency_metadata_in_settings_response() {
        let response = response_for_settings(make_settings("USD"));

        assert_eq!(response.currency.code, "USD");
        assert_eq!(response.currency.symbol, "$");
        assert_eq!(response.supported_currencies.len(), 3);
    }
}
