//! The main menu's update check and install (#583, slice D), and the Settings channel switch
//! (slice E1). Each command reads the player's settings, whether a career is open, this build's
//! channel and how it was installed, and leaves the decision to `application::updates` or
//! `application::channel_switch`; only then does `crate::updater` go online.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ofm_core::state::StateManager;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::application::channel_switch::{
    self, ChannelSwitchPlan, SwitchOutcome, SwitchRoute, SWITCH_BY_PAGE_ERROR, SWITCH_FAILED_ERROR,
};
use crate::application::updates::{self, ThisMenu, UpdateOffer, UpdateRoute};
use crate::application::{app_beside, installer_beside};
use crate::commands::settings::{online_features_enabled, update_preferences};
use crate::release_channel::ReleaseChannel;
use crate::updater::{self, LaunchUpdate};

/// How this running build was installed: a dev build or not, the format the bundler recorded in
/// it, and, for macOS, whether it really runs from an app bundle.
struct Installed {
    dev_build: bool,
    bundle: Option<tauri::utils::config::BundleType>,
    in_app_bundle: bool,
}

fn installed() -> Installed {
    Installed {
        dev_build: tauri::is_dev(),
        bundle: tauri::utils::platform::bundle_type(),
        in_app_bundle: tauri::utils::platform::current_exe()
            .is_ok_and(|executable| updates::runs_inside_app_bundle(&executable)),
    }
}

/// How this running build takes an update.
fn installed_route() -> Option<UpdateRoute> {
    let installed = installed();
    updates::update_route(
        installed.dev_build,
        installed.bundle.as_ref(),
        installed.in_app_bundle,
    )
}

/// How this running build gets the other channel's build.
fn installed_switch_route() -> SwitchRoute {
    let installed = installed();
    channel_switch::switch_route(
        installed.dev_build,
        installed.bundle.as_ref(),
        installed.in_app_bundle,
    )
}

fn career_open(state: &StateManager) -> bool {
    state.get_game(|_| ()).is_some()
}

/// The update the main menu offers, or `None`: when the player has not allowed a check, a career
/// is open, this build cannot be updated, the player already answered this launch's update, or
/// the feed has nothing newer for this channel.
#[tauri::command]
pub async fn check_for_update(
    app: AppHandle,
    state: State<'_, Arc<StateManager>>,
    launch: State<'_, LaunchUpdate>,
) -> Result<Option<UpdateOffer>, String> {
    let channel = ReleaseChannel::from_identifier(&app.config().identifier);
    let menu = ThisMenu {
        preferences: update_preferences(&app),
        career_open: career_open(&state),
        route: installed_route(),
        channel,
    };
    let feed_app = app.clone();
    updates::offer_for_this_menu(
        launch.inner(),
        menu,
        move |permit| async move { updater::fetch(&feed_app, &permit, channel).await },
        updater::describe,
    )
    .await
}

/// Install the update the player was offered, `version` being the one they confirmed, then
/// relaunch. Refused offline, mid-career, or in a build that cannot replace itself, and asked
/// again before the install and before the restart, so a career opened during the download is
/// never ended by it. Held before the install, the update is offered again at the next main
/// menu; held after it, the new version starts the next time the game does.
#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    state: State<'_, Arc<StateManager>>,
    launch: State<'_, LaunchUpdate>,
    version: String,
) -> Result<(), String> {
    let update = updater::confirmed(launch.inner(), &version)?;
    let still_allowed = || {
        updates::install_permit(
            update_preferences(&app),
            career_open(&state),
            installed_route(),
        )
    };
    let update = &update;
    updates::install_then_restart(
        launch.inner(),
        still_allowed,
        move |permit| async move { updater::download(update, &permit).await },
        |package: Vec<u8>| updater::install(update, &package),
        || {
            app.restart();
        },
    )
    .await
}

/// The player answered the update offer without installing ("Later", or closing it): no main
/// menu offers it again this launch.
#[tauri::command]
pub fn dismiss_update(launch: State<'_, LaunchUpdate>) {
    launch.answer();
}

/// What the Settings channel entry offers this build: the other channel, how this build gets it,
/// and that channel's download page. Reads nothing online.
#[tauri::command]
pub fn channel_switch_plan(app: AppHandle) -> ChannelSwitchPlan {
    let channel = ReleaseChannel::from_identifier(&app.config().identifier);
    channel_switch::switch_plan(channel, installed_switch_route())
}

/// Switch to the other channel's build: look on its feed, download it, and put it beside this
/// build (Windows: start its installer; macOS: unpack its app next to this one). This build is
/// never closed or replaced, so an open career is safe. Refused offline, and for a build that
/// switches by the download page; any failure offers that page.
#[tauri::command]
pub async fn switch_channel(app: AppHandle) -> Result<SwitchOutcome, String> {
    let channel = ReleaseChannel::from_identifier(&app.config().identifier);
    let route = installed_switch_route();
    let target_name = channel.other().product_name();
    let still_allowed = || channel_switch::switch_permit(online_features_enabled(&app), route);
    let feed_app = app.clone();
    channel_switch::switch_channel(
        still_allowed,
        move |permit| async move {
            updater::fetch_other_channel(&feed_app, &permit, channel)
                .await
                .map_err(|_| SWITCH_FAILED_ERROR.to_string())
        },
        |found, permit| async move {
            updater::download(&found, &permit)
                .await
                .map_err(|_| SWITCH_FAILED_ERROR.to_string())
        },
        |package: Vec<u8>| match route {
            SwitchRoute::Installer => installer_beside::start_installer(
                &package,
                &std::env::temp_dir(),
                target_name,
                |installer| start_installer(&app, installer),
            ),
            SwitchRoute::AppBeside => running_app().map_or_else(
                || Err(SWITCH_BY_PAGE_ERROR.to_string()),
                |running| {
                    app_beside::place_app_beside(&package, &running, target_name, |from, to| {
                        std::fs::rename(from, to)
                    })
                },
            ),
            SwitchRoute::DownloadPage => Err(SWITCH_BY_PAGE_ERROR.to_string()),
        },
    )
    .await
}

/// The `.app` this build runs from (`<name>.app/Contents/MacOS/<binary>`), if it runs from one.
fn running_app() -> Option<PathBuf> {
    let executable = tauri::utils::platform::current_exe().ok()?;
    if !updates::runs_inside_app_bundle(&executable) {
        return None;
    }
    executable.ancestors().nth(3).map(Path::to_path_buf)
}

/// Start a saved installer the way Windows starts a program the player opens (`ShellExecute`), so
/// it can ask for elevation if it needs it.
fn start_installer(app: &AppHandle, installer: &Path) -> std::io::Result<()> {
    app.opener()
        .open_path(installer.to_string_lossy(), None::<&str>)
        .map_err(std::io::Error::other)
}
