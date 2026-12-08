//! The channel switch in Settings (#583, slice E1): a stable player tries the nightly, or a
//! nightly player goes back to stable. The two builds have their own identities, so the other one
//! installs beside this one and never replaces it (slice A).
//!
//! Pure policy, so it is tested without the plugin: how this build gets the other one
//! ([`switch_route`]), which announced version it may switch to ([`may_switch_to`]), and the
//! order a switch runs in ([`switch_channel`]).

use std::future::Future;

use serde::Serialize;
use tauri::utils::config::BundleType;
use ts_rs::TS;

use crate::application::online::{ensure_online, OnlinePermit};
use crate::application::updates::{self, BundlePlace};
use crate::release_channel::ReleaseChannel;

/// How this build gets the other channel's build.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum SwitchRoute {
    /// Windows: run the other build's installer, with its own window, which installs it in its
    /// own folder with its own shortcuts.
    Installer,
    /// macOS: unpack the other build's app into the folder this app runs from.
    AppBeside,
    /// The other channel's download page: Linux (maintainer ruling E1a), and any build that cannot
    /// place the other one itself.
    DownloadPage,
}

/// This build cannot place the other one itself: the download page is the switch.
pub(crate) const SWITCH_BY_PAGE_ERROR: &str = "be.error.channelSwitch.byPage";
/// The download, its signature check, or placing the other build failed. The player can try
/// again, or use the download page.
pub(crate) const SWITCH_FAILED_ERROR: &str = "be.error.channelSwitch.failed";

/// What a switch did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum SwitchOutcome {
    /// Windows: the other build's installer is open. The player follows it; this game runs on.
    InstallerStarted,
    /// macOS: the other build's app is now in the folder this app runs from.
    InstalledBeside,
    /// macOS: the other build is already in that folder, and nothing was replaced.
    AlreadyInstalled,
    /// The other channel's feed has nothing this build may switch to: no feed yet, nothing for
    /// this platform, or, from a nightly, no stable release newer than it.
    Unavailable,
}

/// The permit to switch by installing: online features on, and a route that installs. The update
/// check's own setting plays no part: a switch is the player's own action, not a check.
pub(crate) fn switch_permit(
    online_features: bool,
    route: SwitchRoute,
) -> Result<OnlinePermit, String> {
    if route == SwitchRoute::DownloadPage {
        return Err(SWITCH_BY_PAGE_ERROR.to_string());
    }
    ensure_online(online_features)
}

/// Run a switch: look on the other channel's feed, download what it offers, and place it beside
/// this build. `still_allowed` is asked before the look, before the download and before the
/// placing, so turning online features off meanwhile stops it. `probe` runs before the look and
/// needs no network: an outcome or a refusal from it settles the switch with nothing looked up or
/// downloaded. Nothing on the feed is [`SwitchOutcome::Unavailable`], with nothing downloaded.
pub(crate) async fn switch_channel<Found, Package, Look, Looked, Download, Downloaded>(
    still_allowed: impl Fn() -> Result<OnlinePermit, String>,
    probe: impl FnOnce() -> Result<Option<SwitchOutcome>, String>,
    look: Look,
    download: Download,
    place: impl FnOnce(Package) -> Result<SwitchOutcome, String>,
) -> Result<SwitchOutcome, String>
where
    Look: FnOnce(OnlinePermit) -> Looked,
    Looked: Future<Output = Result<Option<Found>, String>>,
    Download: FnOnce(Found, OnlinePermit) -> Downloaded,
    Downloaded: Future<Output = Result<Package, String>>,
{
    let permit = still_allowed()?;
    if let Some(settled) = probe()? {
        return Ok(settled);
    }
    let Some(found) = look(permit).await? else {
        return Ok(SwitchOutcome::Unavailable);
    };
    let package = download(found, still_allowed()?).await?;
    // Asked once more: online features turned off during a long download stop the placing, as
    // they stop an update's install.
    still_allowed()?;
    place(package)
}

/// The channel a switch goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum SwitchTarget {
    Stable,
    Nightly,
}

/// What the Settings channel entry offers this build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct ChannelSwitchPlan {
    pub target: SwitchTarget,
    pub route: SwitchRoute,
    /// The target channel's download page: the whole switch on Linux, and where any switch that
    /// cannot finish sends the player.
    pub download_page: String,
}

/// Where a switch from a build on `from` goes, and how, for a build that switches by `route`.
pub(crate) fn switch_plan(from: ReleaseChannel, route: SwitchRoute) -> ChannelSwitchPlan {
    let target = match from.other() {
        ReleaseChannel::Stable => SwitchTarget::Stable,
        ReleaseChannel::Nightly => SwitchTarget::Nightly,
    };
    ChannelSwitchPlan {
        target,
        route,
        download_page: updates::download_page(from.other()).to_string(),
    }
}

/// How a build installed as `bundle` gets the other channel's build.
///
/// A dev build, or a binary no installer made, opens the download page: it has no install of its
/// own for the other build to sit beside. On macOS an unbundled binary reads as `App`, as in
/// `updates::update_route`, so `place` decides: only a writable `.app` has the other app put
/// beside it.
pub(crate) fn switch_route(
    dev_build: bool,
    bundle: Option<&BundleType>,
    place: BundlePlace,
) -> SwitchRoute {
    if dev_build {
        return SwitchRoute::DownloadPage;
    }
    match bundle {
        Some(BundleType::Nsis | BundleType::Msi) => SwitchRoute::Installer,
        Some(BundleType::App | BundleType::Dmg) if place == BundlePlace::Writable => {
            SwitchRoute::AppBeside
        }
        Some(
            BundleType::App
            | BundleType::Dmg
            | BundleType::AppImage
            | BundleType::Deb
            | BundleType::Rpm,
        )
        | None => SwitchRoute::DownloadPage,
    }
}

/// The product name of the build a switch from `from` places: the other channel's, never this
/// one's (which would find this very app "already installed").
pub(crate) fn switch_target_name(from: ReleaseChannel) -> &'static str {
    from.other().product_name()
}

/// Whether a build announced on the other channel's feed may be switched to, from a build on
/// `from` running `running`.
///
/// - **To the nightly:** any nightly. A nightly's version ranks below its release
///   (`0.3.0-nightly.7` < `0.3.0`), so the update rule (`updates::may_offer`) would refuse it.
/// - **To stable:** a release newer than the running nightly, never an older one: the nightly's
///   saves may already be past what an older release can open.
pub(crate) fn may_switch_to(
    from: ReleaseChannel,
    running: &semver::Version,
    announced: &semver::Version,
) -> bool {
    let newer_if_stable = match from {
        ReleaseChannel::Stable => true,
        ReleaseChannel::Nightly => announced > running,
    };
    ReleaseChannel::of_version(announced) == Some(from.other()) && newer_if_stable
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::application::online::ONLINE_OFF_ERROR;

    /// What a switch did, step by step, with a fake feed, download and placement.
    struct Switch {
        result: Result<SwitchOutcome, String>,
        looked: bool,
        downloaded: bool,
        placed: Option<Vec<u8>>,
    }

    /// A switch whose permit is refused from the `refuse_from`th ask on, whose feed answers
    /// `feed`, and whose download answers `package`; its probe lets it go ahead.
    fn run_switch(
        refuse_from: Option<u32>,
        feed: Result<Option<&'static str>, String>,
        package: Result<Vec<u8>, String>,
    ) -> Switch {
        run_probed_switch(Ok(None), refuse_from, feed, package)
    }

    /// As [`run_switch`], with the probe before the look answering `probe`.
    fn run_probed_switch(
        probe: Result<Option<SwitchOutcome>, String>,
        refuse_from: Option<u32>,
        feed: Result<Option<&'static str>, String>,
        package: Result<Vec<u8>, String>,
    ) -> Switch {
        let asks = Cell::new(0);
        let looked = Cell::new(false);
        let downloaded = Cell::new(false);
        let placed = std::cell::RefCell::new(None);
        let result = tauri::async_runtime::block_on(switch_channel(
            || {
                asks.set(asks.get() + 1);
                if refuse_from.is_some_and(|from| asks.get() >= from) {
                    Err(ONLINE_OFF_ERROR.to_string())
                } else {
                    ensure_online(true)
                }
            },
            || probe,
            |_permit| {
                looked.set(true);
                std::future::ready(feed)
            },
            |found: &'static str, _permit| {
                assert_eq!(found, "0.3.0-nightly.7");
                downloaded.set(true);
                std::future::ready(package)
            },
            |bytes: Vec<u8>| {
                *placed.borrow_mut() = Some(bytes);
                Ok(SwitchOutcome::InstallerStarted)
            },
        ));
        Switch {
            result,
            looked: looked.get(),
            downloaded: downloaded.get(),
            placed: placed.into_inner(),
        }
    }

    /// Given the other build already beside this one (the probe finds it)
    /// When the player switches
    /// Then it says so, and nothing is looked up or downloaded.
    #[test]
    fn an_installed_other_build_is_not_downloaded_again() {
        let switch = run_probed_switch(
            Ok(Some(SwitchOutcome::AlreadyInstalled)),
            None,
            Ok(Some("0.3.0-nightly.7")),
            Ok(vec![1]),
        );

        assert_eq!(switch.result, Ok(SwitchOutcome::AlreadyInstalled));
        assert!(!switch.looked);
        assert!(!switch.downloaded);
        assert_eq!(switch.placed, None);
    }

    /// Given a folder the other build cannot be put in (the probe refuses)
    /// When the player switches
    /// Then the download page is the switch, and nothing is looked up or downloaded.
    #[test]
    fn a_probe_that_refuses_reads_nothing() {
        let switch = run_probed_switch(
            Err(SWITCH_BY_PAGE_ERROR.to_string()),
            None,
            Ok(Some("0.3.0-nightly.7")),
            Ok(vec![1]),
        );

        assert_eq!(switch.result, Err(SWITCH_BY_PAGE_ERROR.to_string()));
        assert!(!switch.looked);
        assert!(!switch.downloaded);
    }

    /// Given a build that switches by the download page (a Linux install)
    /// When it asks to switch by installing
    /// Then it is refused: the page is its whole switch.
    #[test]
    fn a_build_that_switches_by_the_page_may_not_install() {
        assert_eq!(
            switch_permit(true, SwitchRoute::DownloadPage).unwrap_err(),
            SWITCH_BY_PAGE_ERROR
        );
        assert!(switch_permit(true, SwitchRoute::Installer).is_ok());
        assert!(switch_permit(true, SwitchRoute::AppBeside).is_ok());
    }

    /// Given online features off
    /// When the player switches by installing
    /// Then it is refused, with the online-features error, whatever the route.
    #[test]
    fn a_switch_needs_online_features() {
        for route in [SwitchRoute::Installer, SwitchRoute::AppBeside] {
            assert_eq!(switch_permit(false, route).unwrap_err(), ONLINE_OFF_ERROR);
        }
    }

    /// Given the other channel's feed has a build this one may switch to
    /// When the player switches
    /// Then it is downloaded and placed, and the placement's outcome is the switch's.
    #[test]
    fn a_found_build_is_downloaded_and_placed() {
        let switch = run_switch(None, Ok(Some("0.3.0-nightly.7")), Ok(vec![1, 2, 3]));

        assert_eq!(switch.result, Ok(SwitchOutcome::InstallerStarted));
        assert_eq!(switch.placed, Some(vec![1, 2, 3]));
    }

    /// Given the other channel's feed has nothing for this build (no feed yet, say)
    /// When the player switches
    /// Then the switch is unavailable, and nothing is downloaded or placed.
    #[test]
    fn nothing_on_the_other_feed_is_unavailable() {
        let switch = run_switch(None, Ok(None), Ok(vec![1]));

        assert_eq!(switch.result, Ok(SwitchOutcome::Unavailable));
        assert!(switch.looked);
        assert!(!switch.downloaded);
        assert_eq!(switch.placed, None);
    }

    /// Given each channel
    /// When a switch names the build it places
    /// Then it is the other channel's product, never this one's.
    #[test]
    fn a_switch_places_the_other_channels_build() {
        assert_eq!(
            switch_target_name(ReleaseChannel::Stable),
            "Openfoot Manager Nightly"
        );
        assert_eq!(
            switch_target_name(ReleaseChannel::Nightly),
            "Openfoot Manager"
        );
    }

    /// Given the other channel's feed failing (no network, a bad answer)
    /// When the player switches
    /// Then the failure is reported, not taken for "nothing there yet", and nothing is downloaded
    ///      or placed.
    #[test]
    fn a_feed_that_fails_is_reported() {
        let switch = run_switch(None, Err(SWITCH_FAILED_ERROR.to_string()), Ok(vec![1]));

        assert_eq!(switch.result, Err(SWITCH_FAILED_ERROR.to_string()));
        assert!(switch.looked);
        assert!(!switch.downloaded);
        assert_eq!(switch.placed, None);
    }

    /// Given a download that fails (or whose signature does not verify)
    /// When the player switches
    /// Then its error is the switch's, and nothing is placed.
    #[test]
    fn a_failed_download_places_nothing() {
        let switch = run_switch(
            None,
            Ok(Some("0.3.0-nightly.7")),
            Err(String::from("be.error.update.installFailed")),
        );

        assert_eq!(
            switch.result,
            Err(String::from("be.error.update.installFailed"))
        );
        assert_eq!(switch.placed, None);
    }

    /// Given online features turned off while the feed was being read
    /// When the switch would download
    /// Then it does not: refused, nothing downloaded or placed.
    #[test]
    fn online_features_turned_off_during_the_look_stop_the_download() {
        let switch = run_switch(Some(2), Ok(Some("0.3.0-nightly.7")), Ok(vec![1]));

        assert_eq!(switch.result, Err(ONLINE_OFF_ERROR.to_string()));
        assert!(switch.looked);
        assert!(!switch.downloaded);
        assert_eq!(switch.placed, None);
    }

    /// Given online features turned off while the other build was downloading
    /// When the switch would place it (start the installer, or unpack the app)
    /// Then it does not: refused, the download dropped, nothing placed.
    #[test]
    fn online_features_turned_off_during_the_download_stop_the_placing() {
        let switch = run_switch(Some(3), Ok(Some("0.3.0-nightly.7")), Ok(vec![1]));

        assert_eq!(switch.result, Err(ONLINE_OFF_ERROR.to_string()));
        assert!(switch.downloaded);
        assert_eq!(switch.placed, None);
    }

    /// Given online features off from the start
    /// When the player switches
    /// Then the feed is not read.
    #[test]
    fn a_refused_switch_reads_nothing() {
        let switch = run_switch(Some(1), Ok(Some("0.3.0-nightly.7")), Ok(vec![1]));

        assert_eq!(switch.result, Err(ONLINE_OFF_ERROR.to_string()));
        assert!(!switch.looked);
    }

    fn version(text: &str) -> semver::Version {
        semver::Version::parse(text).expect("a test version parses")
    }

    /// Given each way the game can be installed
    /// When the player switches channel
    /// Then Windows runs the other installer, a macOS app unpacks the other app beside it, and
    ///      every Linux install opens the download page (E1a).
    #[test]
    fn each_install_format_switches_its_own_way() {
        let cases = [
            (BundleType::Nsis, SwitchRoute::Installer),
            (BundleType::Msi, SwitchRoute::Installer),
            (BundleType::App, SwitchRoute::AppBeside),
            (BundleType::Dmg, SwitchRoute::AppBeside),
            (BundleType::AppImage, SwitchRoute::DownloadPage),
            (BundleType::Deb, SwitchRoute::DownloadPage),
            (BundleType::Rpm, SwitchRoute::DownloadPage),
        ];
        for (bundle, expected) in cases {
            assert_eq!(
                switch_route(false, Some(&bundle), BundlePlace::Writable),
                expected,
                "{bundle:?}"
            );
        }
    }

    /// Given a macOS binary that does not run from a `.app` (the bundler records it as `App`)
    /// When the player switches channel
    /// Then it opens the download page: there is no app folder to put the other build beside.
    #[test]
    fn an_unbundled_macos_binary_switches_by_the_download_page() {
        assert_eq!(
            switch_route(false, Some(&BundleType::App), BundlePlace::Outside),
            SwitchRoute::DownloadPage
        );
        assert_eq!(
            switch_route(false, Some(&BundleType::Dmg), BundlePlace::Outside),
            SwitchRoute::DownloadPage
        );
    }

    /// Given a macOS app run from a disk image or a translocated copy
    /// When the player switches channel
    /// Then it opens the download page: nothing may be put beside it.
    #[test]
    fn an_app_in_a_read_only_place_switches_by_the_download_page() {
        assert_eq!(
            switch_route(false, Some(&BundleType::App), BundlePlace::ReadOnly),
            SwitchRoute::DownloadPage
        );
    }

    /// Given a dev build, and a binary no installer made
    /// When the player switches channel
    /// Then both open the download page.
    #[test]
    fn a_build_no_installer_made_switches_by_the_download_page() {
        assert_eq!(
            switch_route(true, Some(&BundleType::Nsis), BundlePlace::Writable),
            SwitchRoute::DownloadPage
        );
        assert_eq!(
            switch_route(false, None, BundlePlace::Writable),
            SwitchRoute::DownloadPage
        );
    }

    /// Given a stable build that switches by its installer
    /// When Settings asks where a switch goes
    /// Then it goes to the nightly, by that route, with the nightly's download page to fall back
    ///      on.
    #[test]
    fn a_stable_build_switches_to_the_nightly() {
        assert_eq!(
            switch_plan(ReleaseChannel::Stable, SwitchRoute::Installer),
            ChannelSwitchPlan {
                target: SwitchTarget::Nightly,
                route: SwitchRoute::Installer,
                download_page: updates::NIGHTLY_DOWNLOAD_PAGE.to_string(),
            }
        );
    }

    /// Given a nightly that switches by the download page (a Linux install)
    /// When Settings asks where a switch goes
    /// Then it goes back to stable, by the stable download page.
    #[test]
    fn a_nightly_switches_back_to_stable() {
        assert_eq!(
            switch_plan(ReleaseChannel::Nightly, SwitchRoute::DownloadPage),
            ChannelSwitchPlan {
                target: SwitchTarget::Stable,
                route: SwitchRoute::DownloadPage,
                download_page: updates::STABLE_DOWNLOAD_PAGE.to_string(),
            }
        );
    }

    /// Given a stable build and what the nightly feed might announce
    /// When the player chooses the nightly
    /// Then any nightly may be installed, even one whose version ranks below this release, and
    ///      nothing that is not a nightly.
    #[test]
    fn a_stable_build_switches_to_any_nightly() {
        let running = version("0.3.0");
        let cases = [
            ("0.3.0-nightly.7", true),
            ("0.2.0-nightly.1", true),
            ("0.4.0-nightly.12", true),
            ("0.3.1", false),
            ("0.4.0-beta.1", false),
        ];
        for (announced, expected) in cases {
            assert_eq!(
                may_switch_to(ReleaseChannel::Stable, &running, &version(announced)),
                expected,
                "{announced}"
            );
        }
    }

    /// Given a nightly and what the stable feed might announce
    /// When the player goes back to stable
    /// Then only a release newer than the nightly may be installed: never an older one, and
    ///      never a prerelease.
    #[test]
    fn a_nightly_switches_only_to_a_newer_release() {
        let running = version("0.3.0-nightly.7");
        let cases = [
            ("0.3.0", true),
            ("0.3.1", true),
            ("0.2.1", false),
            ("0.3.0-nightly.9", false),
            ("0.3.0-rc.1", false),
        ];
        for (announced, expected) in cases {
            assert_eq!(
                may_switch_to(ReleaseChannel::Nightly, &running, &version(announced)),
                expected,
                "{announced}"
            );
        }
    }
}
