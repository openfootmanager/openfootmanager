//! The main menu's update check and install (#583, slice D). Each command reads the player's
//! settings, whether a career is open, this build's channel and how it was installed, and leaves
//! the decision to `application::updates`; only then does `crate::updater` go online.

use std::sync::Arc;

use ofm_core::state::StateManager;
use tauri::{AppHandle, State};

use crate::application::updates::{self, ThisMenu, UpdateOffer, UpdateRoute};
use crate::commands::settings::update_preferences;
use crate::release_channel::ReleaseChannel;
use crate::updater::{self, LaunchUpdate};

/// How this running build takes an update, from the format the bundler recorded in it and, for
/// macOS, whether it really runs from an app bundle.
fn installed_route() -> Option<UpdateRoute> {
    let in_app_bundle = tauri::utils::platform::current_exe()
        .is_ok_and(|executable| updates::runs_inside_app_bundle(&executable));
    updates::update_route(
        tauri::is_dev(),
        tauri::utils::platform::bundle_type().as_ref(),
        in_app_bundle,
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
    let outcome = updates::install_then_restart(
        launch.inner(),
        still_allowed,
        move |permit| async move { updater::download(update, &permit).await },
        |package: Vec<u8>| updater::install(update, &package),
        || {
            app.restart();
        },
    )
    .await;
    if outcome
        .as_ref()
        .is_err_and(|error| error == updates::RESTART_HELD_ERROR)
    {
        // Installed: the new version starts next time, so it is not offered again this launch.
        launch.answer();
    }
    outcome
}

/// The player answered the update offer without installing ("Later", or closing it): no main
/// menu offers it again this launch.
#[tauri::command]
pub fn dismiss_update(launch: State<'_, LaunchUpdate>) {
    launch.answer();
}
