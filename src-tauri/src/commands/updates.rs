//! The main menu's update check and install (#583, slice D). Each command reads the player's
//! settings, whether a career is open, this build's channel and how it was installed, and leaves
//! the decision to `application::updates`; only then does `crate::updater` go online.

use std::sync::Arc;

use ofm_core::state::StateManager;
use tauri::{AppHandle, State};

use crate::application::updates::{self, CheckedThisLaunch, UpdateOffer, UpdateRoute};
use crate::commands::settings::update_preferences;
use crate::release_channel::ReleaseChannel;
use crate::updater;

/// How this running build takes an update, from the format the bundler recorded in it.
fn installed_route() -> Option<UpdateRoute> {
    updates::update_route(
        tauri::is_dev(),
        tauri::utils::platform::bundle_type().as_ref(),
    )
}

fn career_open(state: &StateManager) -> bool {
    state.get_game(|_| ()).is_some()
}

/// The update the main menu offers, or `None`: when the player has not allowed a check, a career
/// is open, this build cannot be updated, this launch already looked, or the feed has nothing
/// newer for this channel.
#[tauri::command]
pub async fn check_for_update(
    app: AppHandle,
    state: State<'_, Arc<StateManager>>,
    checked: State<'_, CheckedThisLaunch>,
) -> Result<Option<UpdateOffer>, String> {
    let preferences = update_preferences(&app);
    let Some((permit, route)) =
        updates::check_permit(preferences, career_open(&state), installed_route())
    else {
        return Ok(None);
    };
    // Claimed only once a check is allowed: a player who turns auto-check on mid-launch still
    // gets this launch's check the next time the main menu opens.
    if !checked.first_check() {
        return Ok(None);
    }
    let channel = ReleaseChannel::from_identifier(&app.config().identifier);
    let found = updater::check(&app, &permit, channel).await?;
    Ok(found.map(|found| updates::offer(found, route, channel, preferences)))
}

/// Install the update the player was offered, `version` being the one they confirmed, then
/// relaunch. Refused offline, mid-career, or in a build that cannot replace itself.
#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    state: State<'_, Arc<StateManager>>,
    version: String,
) -> Result<(), String> {
    let permit = updates::install_permit(
        update_preferences(&app),
        career_open(&state),
        installed_route(),
    )?;
    updater::install(&app, &permit, &version).await
}
