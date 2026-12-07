use log::info;
use ofm_core::currency::{self, CurrencyDefinition};
use std::sync::Arc;
use tauri::Manager as TauriManager;

use crate::application::updates::UpdatePreferences;
use crate::SAVE_MANAGER_UNAVAILABLE_ERROR;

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

#[tauri::command]
pub fn clear_all_saves(
    sm_state: tauri::State<'_, Arc<crate::SaveManagerState>>,
) -> Result<(), String> {
    log::warn!("[cmd] clear_all_saves: deleting all save data!");
    let mut sm = sm_state
        .0
        .lock()
        .map_err(|_| SAVE_MANAGER_UNAVAILABLE_ERROR.to_string())?;
    let save_ids: Vec<String> = sm.load_saves()?.into_iter().map(|s| s.id).collect();
    for id in save_ids {
        sm.delete_save(&id)?;
    }
    Ok(())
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
