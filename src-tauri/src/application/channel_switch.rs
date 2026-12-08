//! The channel switch in Settings (#583, slice E1): a stable player tries the nightly, or a
//! nightly player goes back to stable. The two builds have their own identities, so the other one
//! installs beside this one and never replaces it (slice A).
//!
//! Pure policy, so it is tested without the plugin: how this build gets the other one
//! ([`switch_route`]), and which announced version it may switch to ([`may_switch_to`]).

use serde::Serialize;
use tauri::utils::config::BundleType;
use ts_rs::TS;

use crate::application::updates;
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
    let (target, target_channel) = match from {
        ReleaseChannel::Stable => (SwitchTarget::Nightly, ReleaseChannel::Nightly),
        ReleaseChannel::Nightly => (SwitchTarget::Stable, ReleaseChannel::Stable),
    };
    ChannelSwitchPlan {
        target,
        route,
        download_page: updates::download_page(target_channel).to_string(),
    }
}

/// How a build installed as `bundle` gets the other channel's build.
///
/// A dev build, or a binary no installer made, opens the download page: it has no install of its
/// own for the other build to sit beside. On macOS an unbundled binary reads as `App`, as in
/// `updates::update_route`, so `in_app_bundle` decides.
pub(crate) fn switch_route(
    dev_build: bool,
    bundle: Option<&BundleType>,
    in_app_bundle: bool,
) -> SwitchRoute {
    if dev_build {
        return SwitchRoute::DownloadPage;
    }
    match bundle {
        Some(BundleType::Nsis | BundleType::Msi) => SwitchRoute::Installer,
        Some(BundleType::App | BundleType::Dmg) if in_app_bundle => SwitchRoute::AppBeside,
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
    match from {
        ReleaseChannel::Stable => announced.pre.as_str().starts_with("nightly."),
        ReleaseChannel::Nightly => announced.pre.is_empty() && announced > running,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
                switch_route(false, Some(&bundle), true),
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
            switch_route(false, Some(&BundleType::App), false),
            SwitchRoute::DownloadPage
        );
        assert_eq!(
            switch_route(false, Some(&BundleType::Dmg), false),
            SwitchRoute::DownloadPage
        );
    }

    /// Given a dev build, and a binary no installer made
    /// When the player switches channel
    /// Then both open the download page.
    #[test]
    fn a_build_no_installer_made_switches_by_the_download_page() {
        assert_eq!(
            switch_route(true, Some(&BundleType::Nsis), true),
            SwitchRoute::DownloadPage
        );
        assert_eq!(switch_route(false, None, true), SwitchRoute::DownloadPage);
    }

    /// Given a stable build that switches by its installer
    /// When Settings asks where a switch goes
    /// Then it goes to the nightly, by that route, with the nightly's download page to fall back on.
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
