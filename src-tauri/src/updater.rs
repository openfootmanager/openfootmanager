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
//! `plugins.updater.pubkey` is the public half of the maintainer's signing keypair (#583, C1).
//! The private half lives only in the `release` environment's secrets. The release workflows
//! refuse to build with half a keypair (`updater-release.mjs`, `signingPlan`).

use std::time::Duration;

use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::application::channel_switch::may_switch_to;
use crate::application::online::OnlinePermit;
use crate::application::updates::{self, may_offer, FoundUpdate};
use crate::release_channel::ReleaseChannel;

/// The updater plugin. Registering it reads `plugins.updater` from the config, so a build whose
/// config lacks it, or carries one the plugin cannot read, fails at startup.
pub(crate) fn plugin<R: tauri::Runtime>(
) -> tauri::plugin::TauriPlugin<R, tauri_plugin_updater::Config> {
    tauri_plugin_updater::Builder::new().build()
}

/// The stable feed, as `tauri.conf.json` declares it (`plugins.updater.endpoints`).
const STABLE_FEED: &str =
    "https://github.com/openfootmanager/openfootmanager/releases/latest/download/latest.json";
/// The nightly feed, as `tauri.nightly.conf.json` declares it.
const NIGHTLY_FEED: &str =
    "https://github.com/openfootmanager/openfootmanager/releases/download/nightly-feed/latest.json";

/// The feed a channel switch reads from a build on `from`: the other channel's. A build's config
/// names only its own feed, so the switch names the other one here; this module's tests pin both
/// constants to the configs.
fn switch_feed(from: ReleaseChannel) -> &'static str {
    match from.other() {
        ReleaseChannel::Stable => STABLE_FEED,
        ReleaseChannel::Nightly => NIGHTLY_FEED,
    }
}

/// How long a feed may take to answer. It is a small JSON file: a server silent this long will
/// not answer, and the player is waiting on it (the switch dialog has no button while it runs).
const FEED_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a whole download may take, body included (the request's total time). An app or an
/// installer is about 15 MB, so this allows a connection of about 17 KB/s; a download that has
/// stalled ends with the failure that offers the download page.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// The check could not reach or read the feed for a reason other than "there is none yet".
pub(crate) const CHECK_FAILED_ERROR: &str = "be.error.update.checkFailed";
/// The install asked for an update that is not the one the player was shown, or none was found.
pub(crate) const NO_OFFER_ERROR: &str = "be.error.update.noOffer";
/// The download, its signature check, or the installer failed.
pub(crate) const INSTALL_FAILED_ERROR: &str = "be.error.update.installFailed";

/// This launch's update, held until the player answers it (`application::updates`). It is the
/// plugin's own update, so the install runs exactly the update the player was shown, its
/// signature included, rather than whatever the feed says by then.
pub(crate) type LaunchUpdate = updates::LaunchUpdate<Update>;

/// The update this build's own feed offers, if any. The permit is the proof the online-features
/// gate was passed. Only a version `may_offer` accepts is offered, so this build's channel and the
/// "never older" rule are pinned by this crate's tests rather than the plugin's default.
pub(crate) async fn fetch<R: Runtime>(
    app: &AppHandle<R>,
    _permit: &OnlinePermit,
    channel: ReleaseChannel,
) -> Result<Option<Update>, String> {
    let builder = app
        .updater_builder()
        .version_comparator(move |current, release| may_offer(channel, &current, &release.version));
    check(bounded(builder, FEED_TIMEOUT)?).await
}

/// The build on the other channel's feed that this build, on `from`, may switch to
/// (`channel_switch::may_switch_to`), if any. Read and signed like an update: the same public key
/// signs both channels.
pub(crate) async fn fetch_other_channel<R: Runtime>(
    app: &AppHandle<R>,
    _permit: &OnlinePermit,
    from: ReleaseChannel,
) -> Result<Option<Update>, String> {
    let feed = tauri::Url::parse(switch_feed(from)).map_err(|error| {
        log::warn!("[updater] the other channel's feed is not a URL: {error}");
        CHECK_FAILED_ERROR.to_string()
    })?;
    let builder = app
        .updater_builder()
        .endpoints(vec![feed])
        .map_err(setup_failed)?
        .version_comparator(move |current, release| {
            may_switch_to(from, &current, &release.version)
        });
    check(bounded(builder, FEED_TIMEOUT)?).await
}

/// The updater for a feed check, its request bounded by `feed_timeout` (`FEED_TIMEOUT`; a test
/// passes a shorter one). Both feeds are read through this, so neither can wait forever.
fn bounded(
    builder: tauri_plugin_updater::UpdaterBuilder,
    feed_timeout: Duration,
) -> Result<tauri_plugin_updater::Updater, String> {
    builder.timeout(feed_timeout).build().map_err(setup_failed)
}

fn setup_failed(error: tauri_plugin_updater::Error) -> String {
    log::warn!("[updater] could not set up the check: {error}");
    CHECK_FAILED_ERROR.to_string()
}

/// Read a feed. No feed is not a failure: until the first signed release publishes one, the
/// stable feed is a 404 and the nightly feed does not exist, and a feed may lack this platform.
/// Each of those is "nothing found", logged; only other failures are errors.
async fn check(updater: tauri_plugin_updater::Updater) -> Result<Option<Update>, String> {
    match updater.check().await {
        Ok(update) => Ok(update.map(bounded_download)),
        Err(
            error @ (tauri_plugin_updater::Error::ReleaseNotFound
            | tauri_plugin_updater::Error::TargetsNotFound(_)),
        ) => {
            log::info!("[updater] nothing on the feed for this build: {error}");
            Ok(None)
        }
        Err(error) => {
            log::warn!("[updater] the check failed: {error}");
            Err(CHECK_FAILED_ERROR.to_string())
        }
    }
}

/// The plugin builds each update it finds with no timeout of its own, whatever the builder had
/// (2.14: `timeout: None` in `Updater::update_from_release`), so its download is bounded here.
fn bounded_download(mut update: Update) -> Update {
    update.timeout = Some(DOWNLOAD_TIMEOUT);
    update
}

/// What the main menu needs to know about an update the plugin found.
pub(crate) fn describe(update: &Update) -> FoundUpdate {
    FoundUpdate {
        version: update.version.clone(),
        current_version: update.current_version.clone(),
        notes: update.body.clone(),
    }
}

/// This launch's update, when it is the version the player confirmed and they have not answered
/// it otherwise. A copy, so no lock is held across the download, and a failed install can be
/// tried again.
pub(crate) fn confirmed(launch: &LaunchUpdate, version: &str) -> Result<Update, String> {
    launch
        .unanswered()
        .filter(|update| update.version == version)
        .ok_or_else(|| NO_OFFER_ERROR.to_string())
}

/// Download the update and check its signature against the committed public key. Nothing is
/// installed yet.
pub(crate) async fn download(update: &Update, _permit: &OnlinePermit) -> Result<Vec<u8>, String> {
    update.download(|_, _| {}, || {}).await.map_err(|error| {
        log::warn!(
            "[updater] the download of {} failed: {error}",
            update.version
        );
        INSTALL_FAILED_ERROR.to_string()
    })
}

/// Install a downloaded update. On Windows the installer closes the game itself, so nothing after
/// this runs there; on macOS and Linux the files are replaced and the game must restart.
pub(crate) fn install(update: &Update, package: &[u8]) -> Result<(), String> {
    update.install(package).map_err(|error| {
        log::warn!(
            "[updater] the install of {} failed: {error}",
            update.version
        );
        INSTALL_FAILED_ERROR.to_string()
    })?;
    log::info!("[updater] installed {}", update.version);
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{switch_feed, NIGHTLY_FEED, STABLE_FEED};
    use crate::release_channel::tests::config_file;
    use crate::release_channel::ReleaseChannel;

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

    /// Given a stable build and a nightly, each reading its own feed
    /// When the player switches channel
    /// Then each reads the feed the other build's config declares.
    #[test]
    fn a_switch_reads_the_other_channels_feed() {
        assert_eq!(
            feeds(&nightly_config()),
            [switch_feed(ReleaseChannel::Stable)]
        );
        assert_eq!(
            feeds(&stable_config()),
            [switch_feed(ReleaseChannel::Nightly)]
        );
    }

    /// The feed and download bounds, read on a mock app with the updater plugin registered (so
    /// `updater_builder` works without a window) against feeds served on this machine.
    mod bounds {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;
        use std::sync::mpsc;
        use std::thread;
        use std::time::Duration;

        use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};
        use tauri::Url;
        use tauri_plugin_updater::UpdaterExt;

        use super::super::{bounded, check, CHECK_FAILED_ERROR, DOWNLOAD_TIMEOUT, FEED_TIMEOUT};

        /// A feed in the plugin's single-download shape: newer than the mock app's 0.1.0.
        const FEED: &str =
            r#"{"version":"99.0.0","url":"http://127.0.0.1:9/app.tar.gz","signature":"unused"}"#;

        fn app() -> tauri::App<MockRuntime> {
            let mut context = mock_context(noop_assets());
            context
                .config_mut()
                .plugins
                .0
                .insert("updater".into(), serde_json::json!({ "pubkey": "unused" }));
            mock_builder()
                .plugin(super::super::plugin())
                .build(context)
                .expect("a mock app with the updater")
        }

        /// A local feed that answers one request with `FEED` at once.
        fn answering_feed() -> Url {
            let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
            let address = listener.local_addr().expect("its address");
            thread::spawn(move || {
                let Ok((stream, _)) = listener.accept() else {
                    return;
                };
                // The request is read to its blank line, so the answer follows a whole request.
                let mut request = BufReader::new(&stream);
                let mut line = String::new();
                while request.read_line(&mut line).is_ok_and(|read| read > 2) {
                    line.clear();
                }
                let response = format!(
                    concat!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n",
                        "Content-Length: {}\r\nConnection: close\r\n\r\n{}"
                    ),
                    FEED.len(),
                    FEED
                );
                let _ = (&stream).write_all(response.as_bytes());
            });
            Url::parse(&format!("http://{address}/latest.json")).expect("a URL")
        }

        /// A local feed that takes the request and never answers: a server gone silent.
        fn silent_feed() -> Url {
            let listener = TcpListener::bind("127.0.0.1:0").expect("a local port");
            let address = listener.local_addr().expect("its address");
            thread::spawn(move || {
                let Ok((stream, _)) = listener.accept() else {
                    return;
                };
                thread::sleep(Duration::from_secs(60));
                drop(stream);
            });
            Url::parse(&format!("http://{address}/latest.json")).expect("a URL")
        }

        /// The check, given ten seconds to end on its own. A check that would wait for ever fails
        /// here as an assertion, not as a hung test run.
        fn check_within_ten_seconds(
            updater: tauri_plugin_updater::Updater,
        ) -> Result<Option<tauri_plugin_updater::Update>, String> {
            let (sender, receiver) = mpsc::channel();
            thread::spawn(move || {
                let _ = sender.send(tauri::async_runtime::block_on(check(updater)));
            });
            receiver
                .recv_timeout(Duration::from_secs(10))
                .expect("the check ended by itself within ten seconds")
        }

        /// Given a feed that answers at once with a newer build
        /// When the check reads it, bounded as a real check is
        /// Then the update it returns carries the download bound: the plugin would build it with
        ///      none, so its download could wait for ever.
        #[test]
        fn an_update_found_has_its_download_bounded() {
            let app = app();
            let builder = app
                .handle()
                .updater_builder()
                .endpoints(vec![answering_feed()])
                .expect("a local feed")
                .no_proxy();

            let update =
                check_within_ten_seconds(bounded(builder, FEED_TIMEOUT).expect("an updater"))
                    .expect("the check succeeds")
                    .expect("an update is found");

            assert_eq!(update.version, "99.0.0");
            assert_eq!(update.timeout, Some(DOWNLOAD_TIMEOUT));
        }

        /// Given a feed that takes the request and never answers
        /// When the check reads it with a short feed bound
        /// Then the check fails once the bound runs out, as a check failure (the dialog offers
        ///      the download page), instead of waiting for ever.
        #[test]
        fn a_feed_that_never_answers_fails_the_check() {
            let app = app();
            let builder = app
                .handle()
                .updater_builder()
                .endpoints(vec![silent_feed()])
                .expect("a local feed")
                .no_proxy();

            let result = check_within_ten_seconds(
                bounded(builder, Duration::from_millis(300)).expect("an updater"),
            );

            assert_eq!(
                result.map(|update| update.is_some()),
                Err(CHECK_FAILED_ERROR.to_string())
            );
        }
    }
}
