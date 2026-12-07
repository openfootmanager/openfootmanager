//! The in-app updater (#583): the plugin, the feed each build reads (slice C), and the check and
//! install the main menu runs (slice D). This is the only module that talks to the plugin.
//!
//! The check and the install run from Rust, each with an `OnlinePermit`, and only when
//! `application::updates` allows them. That is why `capabilities/` grants the webview no
//! `updater:` permission: a check started from JavaScript would go online without passing the
//! online-features gate.
//!
//! Each build reads only its own channel's feed (`plugins.updater.endpoints`):
//! - **stable** (`tauri.conf.json`): `latest.json` on the newest stable release. GitHub's
//!   `releases/latest` never resolves to a prerelease, and every nightly is one, so a stable build
//!   is never offered a nightly.
//! - **nightly** (`tauri.nightly.conf.json`): `latest.json` on the fixed `nightly-feed` release,
//!   which each published nightly overwrites (`.github/scripts/updater-release.mjs`).
//!
//! An update must be signed for the version the feed announces (`requireSignedVersion`). The feed
//! itself is not signed, so without it a feed could pair a high version number with an older
//! release's signed installer and downgrade the player. Every release this project signs is signed
//! by a CLI that records the version, so no earlier signed release needs to stay installable.
//!
//! `plugins.updater.pubkey` is a placeholder until the maintainer generates the signing keypair
//! (#583, C1). The release workflows refuse to publish a stable release with it, and a nightly
//! built with it ships without updater files (`updater-release.mjs`, `signingPlan`).

use std::sync::{Mutex, PoisonError};

use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_updater::UpdaterExt;

use crate::application::online::OnlinePermit;
use crate::application::updates::{may_offer, FoundUpdate};
use crate::release_channel::ReleaseChannel;

/// The updater plugin. Registering it reads `plugins.updater` from the config, so a build whose
/// config lacks it, or carries one the plugin cannot read, fails at startup.
pub(crate) fn plugin<R: tauri::Runtime>(
) -> tauri::plugin::TauriPlugin<R, tauri_plugin_updater::Config> {
    tauri_plugin_updater::Builder::new().build()
}

/// The check could not reach or read the feed for a reason other than "there is none yet".
pub(crate) const CHECK_FAILED_ERROR: &str = "be.error.update.checkFailed";
/// The install asked for an update that is not the one the player was shown, or none was found.
pub(crate) const NO_OFFER_ERROR: &str = "be.error.update.noOffer";
/// The download, its signature check, or the installer failed.
pub(crate) const INSTALL_FAILED_ERROR: &str = "be.error.update.installFailed";

/// The update the last check found, kept until the player answers, so the install runs exactly
/// the update they were shown (its signature included) rather than whatever the feed says by
/// then.
#[derive(Default)]
pub(crate) struct PendingUpdate(Mutex<Option<tauri_plugin_updater::Update>>);

impl PendingUpdate {
    fn replace(&self, update: Option<tauri_plugin_updater::Update>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = update;
    }

    /// A copy of the pending update when it is the version the player confirmed. A copy, so the
    /// lock is never held across the download, and a failed install can be tried again.
    fn confirmed(&self, version: &str) -> Option<tauri_plugin_updater::Update> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .filter(|update| update.version == version)
            .cloned()
    }
}

/// The update this build's own feed offers, if any. The permit is the proof the online-features
/// gate was passed. Only a version `may_offer` accepts is offered, so this build's channel and the
/// "never older" rule are pinned by this crate's tests rather than the plugin's default.
///
/// No feed is not a failure: until the first signed release publishes one, the stable feed is a
/// 404 and the nightly feed does not exist, and a feed may lack this platform. Each of those is
/// "no update", logged; only other failures are errors, and the main menu shows none of them.
pub(crate) async fn check<R: Runtime>(
    app: &AppHandle<R>,
    _permit: &OnlinePermit,
    channel: ReleaseChannel,
) -> Result<Option<FoundUpdate>, String> {
    let updater = app
        .updater_builder()
        .version_comparator(move |current, release| may_offer(channel, &current, &release.version))
        .build()
        .map_err(|error| {
            log::warn!("[updater] could not set up the check: {error}");
            CHECK_FAILED_ERROR.to_string()
        })?;
    let update = match updater.check().await {
        Ok(update) => update,
        Err(
            error @ (tauri_plugin_updater::Error::ReleaseNotFound
            | tauri_plugin_updater::Error::TargetsNotFound(_)),
        ) => {
            log::info!("[updater] no update offered: {error}");
            None
        }
        Err(error) => {
            log::warn!("[updater] the check failed: {error}");
            return Err(CHECK_FAILED_ERROR.to_string());
        }
    };
    let found = update.as_ref().map(|update| FoundUpdate {
        version: update.version.clone(),
        current_version: update.current_version.clone(),
        notes: update.body.clone(),
        published_at: update
            .raw_json
            .get("pub_date")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned),
    });
    app.state::<PendingUpdate>().replace(update);
    Ok(found)
}

/// Download, verify and install the update the player confirmed, then relaunch. On Windows the
/// installer closes the game itself; on macOS and Linux the game restarts into the new version.
/// The signature is checked against the committed public key before anything is installed.
pub(crate) async fn install<R: Runtime>(
    app: &AppHandle<R>,
    _permit: &OnlinePermit,
    confirmed_version: &str,
) -> Result<(), String> {
    let update = app
        .state::<PendingUpdate>()
        .confirmed(confirmed_version)
        .ok_or_else(|| NO_OFFER_ERROR.to_string())?;
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|error| {
            log::warn!("[updater] the install of {confirmed_version} failed: {error}");
            INSTALL_FAILED_ERROR.to_string()
        })?;
    log::info!("[updater] installed {confirmed_version}; restarting");
    app.restart()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use crate::release_channel::tests::config_file;

    const STABLE_FEED: &str =
        "https://github.com/openfootmanager/openfootmanager/releases/latest/download/latest.json";
    const NIGHTLY_FEED: &str =
        "https://github.com/openfootmanager/openfootmanager/releases/download/nightly-feed/latest.json";

    /// RFC 7396 JSON merge patch, the way `tauri build --config <overlay>` merges an overlay.
    fn merge_patch(target: &mut Value, patch: &Value) {
        let Value::Object(patch) = patch else {
            *target = patch.clone();
            return;
        };
        if !target.is_object() {
            *target = Value::Object(serde_json::Map::new());
        }
        let Value::Object(target) = target else {
            return;
        };
        for (key, value) in patch {
            if value.is_null() {
                target.remove(key);
            } else {
                merge_patch(target.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
    }

    fn stable_config() -> Value {
        config_file("tauri.conf.json")
    }

    fn nightly_config() -> Value {
        let mut config = stable_config();
        merge_patch(&mut config, &config_file("tauri.nightly.conf.json"));
        config
    }

    /// The updater settings the plugin reads from a build's config, as it reads them.
    fn updater_settings(config: &Value) -> tauri_plugin_updater::Config {
        let settings = config["plugins"]["updater"].clone();
        assert!(!settings.is_null(), "the config has no plugins.updater");
        serde_json::from_value(settings)
            .unwrap_or_else(|error| panic!("the plugin cannot read plugins.updater: {error}"))
    }

    fn feeds(config: &Value) -> Vec<String> {
        updater_settings(config)
            .endpoints
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    /// Given the stable build's config
    /// When its updater looks for an update
    /// Then it reads latest.json on the newest stable release, and nothing else.
    #[test]
    fn the_stable_build_reads_its_updates_from_the_newest_stable_release() {
        assert_eq!(feeds(&stable_config()), [STABLE_FEED]);
    }

    /// Given the nightly overlay merged over the stable config, as the nightly workflow builds it
    /// When its updater looks for an update
    /// Then it reads the nightly feed, never the stable one, with the same public key.
    #[test]
    fn the_nightly_build_reads_its_updates_from_the_nightly_feed() {
        let nightly = nightly_config();

        assert_eq!(feeds(&nightly), [NIGHTLY_FEED]);
        assert_eq!(
            updater_settings(&nightly).pubkey,
            updater_settings(&stable_config()).pubkey
        );
    }

    /// Given either build's updater settings
    /// When a feed announces an update
    /// Then it installs only a newer version signed for exactly the version announced, over a
    ///      verified HTTPS connection: no downgrade, and no older installer under a newer number.
    #[test]
    fn an_update_must_be_newer_and_signed_for_the_version_it_announces() {
        for (channel, config) in [("stable", stable_config()), ("nightly", nightly_config())] {
            let settings = updater_settings(&config);

            assert!(settings.require_signed_version, "{channel}");
            assert!(!settings.allow_downgrades, "{channel}");
            assert!(!settings.dangerous_insecure_transport_protocol, "{channel}");
            assert!(!settings.dangerous_accept_invalid_certs, "{channel}");
            assert!(!settings.dangerous_accept_invalid_hostnames, "{channel}");
        }
    }

    /// Given the updater plugin and the stable build's own `plugins.updater`
    /// When the app is built
    /// Then the plugin starts: a config it could not read would stop the game at launch.
    #[test]
    fn the_app_starts_with_the_updater_and_its_config() {
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context.config_mut().plugins.0.insert(
            "updater".to_owned(),
            stable_config()["plugins"]["updater"].clone(),
        );

        let app = tauri::test::mock_builder()
            .plugin(super::plugin())
            .build(context);

        assert!(app.is_ok(), "{:?}", app.err());
    }

    /// Given every capability the webview is granted
    /// When its permissions are read
    /// Then none reaches the updater, so no check can start from JavaScript, past the
    ///      online-features gate.
    #[test]
    fn the_webview_has_no_way_to_the_updater() {
        let capabilities = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
        let mut read = 0;
        for entry in std::fs::read_dir(&capabilities).expect("the capabilities folder") {
            let path = entry.expect("an entry").path();
            let text = std::fs::read_to_string(&path).expect("a capability file");
            let capability: Value = serde_json::from_str(&text).expect("a JSON capability");
            for permission in capability["permissions"].as_array().expect("permissions") {
                let identifier = permission
                    .as_str()
                    .or_else(|| permission["identifier"].as_str())
                    .unwrap_or_default();
                assert!(
                    !identifier.starts_with("updater:"),
                    "{} grants {identifier}",
                    path.display()
                );
            }
            read += 1;
        }
        assert!(read > 0, "no capability was read");
    }
}
