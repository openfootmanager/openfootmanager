//! What the in-app updater may do (#583, slice D), decided from the player's settings, whether a
//! career is open, and how this build was installed. The network calls live in `crate::updater`,
//! the only module that talks to the updater plugin; everything here is a pure decision, so it is
//! tested without a network.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::utils::config::BundleType;
use ts_rs::TS;

use crate::application::online::{ensure_online, OnlinePermit};
use crate::release_channel::ReleaseChannel;

/// Refused because a career is open: updates are offered and installed only on the main menu.
pub(crate) const CAREER_OPEN_ERROR: &str = "be.error.update.careerOpen";
/// Refused because this build cannot replace itself (a deb or rpm install, or a dev build).
pub(crate) const NOT_SELF_UPDATING_ERROR: &str = "be.error.update.notSelfUpdating";

/// Where a deb or rpm player downloads the stable build. A constant, never a URL from the feed:
/// the feed itself is not signed, so a link in it could point anywhere.
pub(crate) const STABLE_DOWNLOAD_PAGE: &str =
    "https://github.com/openfootmanager/openfootmanager/releases/latest";
/// Where a deb or rpm player downloads a nightly. Nightlies are prereleases, which
/// `releases/latest` never shows, so this is the list of releases, newest first.
pub(crate) const NIGHTLY_DOWNLOAD_PAGE: &str =
    "https://github.com/openfootmanager/openfootmanager/releases";

/// What the player allowed the updater to do, from the saved settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct UpdatePreferences {
    pub(crate) online_features: bool,
    pub(crate) auto_check: bool,
    pub(crate) auto_install: bool,
}

/// How this build takes an update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum UpdateRoute {
    /// The updater downloads the signed installer and runs it: the AppImage, the Windows
    /// installers, and the macOS app.
    InApp,
    /// A deb or rpm install: the package manager owns the files, and the feed has no package for
    /// it, so the player is told about the update and sent to the download page (#583, D1).
    DownloadPage,
}

/// How this build takes an update, from the format the bundler recorded in it. `None` means it
/// never looks for one: a dev build, or a binary no installer made, has nothing to replace.
pub(crate) fn update_route(dev_build: bool, bundle: Option<&BundleType>) -> Option<UpdateRoute> {
    if dev_build {
        return None;
    }
    match bundle? {
        BundleType::Deb | BundleType::Rpm => Some(UpdateRoute::DownloadPage),
        BundleType::AppImage
        | BundleType::Msi
        | BundleType::Nsis
        | BundleType::App
        | BundleType::Dmg => Some(UpdateRoute::InApp),
    }
}

/// The permit for the main menu's check, with this build's route, when it may run: the player
/// turned on online features and the automatic check, no career is open, and this build can be
/// updated at all. `None` otherwise, and then nothing goes online.
pub(crate) fn check_permit(
    preferences: UpdatePreferences,
    career_open: bool,
    route: Option<UpdateRoute>,
) -> Option<(OnlinePermit, UpdateRoute)> {
    let route = route?;
    if !preferences.auto_check || career_open {
        return None;
    }
    let permit = ensure_online(preferences.online_features).ok()?;
    Some((permit, route))
}

/// Whether this launch has looked for an update yet. The main menu mounts again every time the
/// player leaves a career, and the offer is made once per launch, so "Later" holds until the next.
#[derive(Debug, Default)]
pub(crate) struct CheckedThisLaunch(AtomicBool);

impl CheckedThisLaunch {
    /// True the first time it is asked in a launch, false after.
    pub(crate) fn first_check(&self) -> bool {
        !self.0.swap(true, Ordering::SeqCst)
    }
}

/// The main menu's check for this launch, when it may run now: `check_permit` first, and only
/// then the launch's one check is claimed, so a menu that was not allowed to look (auto-check
/// off) leaves it for a later menu in the same launch, once the player turns auto-check on.
pub(crate) fn claim_check(
    checked: &CheckedThisLaunch,
    preferences: UpdatePreferences,
    career_open: bool,
    route: Option<UpdateRoute>,
) -> Option<(OnlinePermit, UpdateRoute)> {
    if !checked.first_check() {
        return None;
    }
    check_permit(preferences, career_open, route)
}

/// The permit to install an update the player confirmed (or auto-install accepted). Read again at
/// install time, so turning online features off, or opening a career, in between stops it.
pub(crate) fn install_permit(
    preferences: UpdatePreferences,
    career_open: bool,
    route: Option<UpdateRoute>,
) -> Result<OnlinePermit, String> {
    if career_open {
        return Err(CAREER_OPEN_ERROR.to_string());
    }
    if route != Some(UpdateRoute::InApp) {
        return Err(NOT_SELF_UPDATING_ERROR.to_string());
    }
    ensure_online(preferences.online_features)
}

/// Whether an announced version may be offered to this build: newer than the one running, and
/// from this build's own channel. A nightly takes only nightlies and a stable build only
/// releases, so neither is ever offered the other's build, whatever its feed says.
pub(crate) fn may_offer(
    channel: ReleaseChannel,
    current: &semver::Version,
    offered: &semver::Version,
) -> bool {
    let from_this_channel = match channel {
        ReleaseChannel::Stable => offered.pre.is_empty(),
        ReleaseChannel::Nightly => offered.pre.as_str().starts_with("nightly."),
    };
    from_this_channel && offered > current
}

/// An update a check found, as the updater reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FoundUpdate {
    pub(crate) version: String,
    pub(crate) current_version: String,
    pub(crate) notes: Option<String>,
    pub(crate) published_at: Option<String>,
}

/// The update the main menu shows the player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct UpdateOffer {
    pub version: String,
    pub current_version: String,
    /// The release notes from the feed, shown as plain text: the feed is not signed.
    pub notes: String,
    /// When the update was published (RFC 3339), when the feed says.
    pub published_at: Option<String>,
    pub route: UpdateRoute,
    /// This channel's download page, for a build that cannot install the update itself.
    pub download_page: String,
    /// Install at once, without asking: the player turned auto-install on, and this build can
    /// install the update itself.
    pub install_without_asking: bool,
}

/// What the player is offered for an update the check found.
pub(crate) fn offer(
    found: FoundUpdate,
    route: UpdateRoute,
    channel: ReleaseChannel,
    preferences: UpdatePreferences,
) -> UpdateOffer {
    let download_page = match channel {
        ReleaseChannel::Stable => STABLE_DOWNLOAD_PAGE,
        ReleaseChannel::Nightly => NIGHTLY_DOWNLOAD_PAGE,
    };
    UpdateOffer {
        version: found.version,
        current_version: found.current_version,
        notes: found.notes.unwrap_or_default(),
        published_at: found.published_at,
        route,
        download_page: download_page.to_string(),
        install_without_asking: preferences.auto_install && route == UpdateRoute::InApp,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALLOWED: UpdatePreferences = UpdatePreferences {
        online_features: true,
        auto_check: true,
        auto_install: false,
    };

    fn version(text: &str) -> semver::Version {
        semver::Version::parse(text).expect("a test version parses")
    }

    fn found() -> FoundUpdate {
        FoundUpdate {
            version: String::from("0.4.1"),
            current_version: String::from("0.4.0"),
            notes: Some(String::from("Faster matches.")),
            published_at: Some(String::from("2027-01-10T03:40:00Z")),
        }
    }

    /// Given the main menu with online features on, auto-check on, no career open, and a build
    ///      that can be updated
    /// When it asks whether to check
    /// Then it may, and it gets the permit to go online.
    #[test]
    fn the_main_menu_checks_when_the_player_allowed_it() {
        let route = |route| check_permit(ALLOWED, false, Some(route)).map(|(_, route)| route);

        assert_eq!(route(UpdateRoute::InApp), Some(UpdateRoute::InApp));
        assert_eq!(
            route(UpdateRoute::DownloadPage),
            Some(UpdateRoute::DownloadPage)
        );
    }

    /// Given online features on but the automatic check off (how both start, #583)
    /// When the main menu asks whether to check
    /// Then it may not: nothing goes online.
    #[test]
    fn no_check_until_the_player_turns_the_automatic_check_on() {
        let preferences = UpdatePreferences {
            auto_check: false,
            ..ALLOWED
        };

        assert!(check_permit(preferences, false, Some(UpdateRoute::InApp)).is_none());
    }

    /// Given the automatic check on but online features off
    /// When the main menu asks whether to check
    /// Then it may not: the online-features switch is the master switch.
    #[test]
    fn no_check_while_online_features_are_off() {
        let preferences = UpdatePreferences {
            online_features: false,
            ..ALLOWED
        };

        assert!(check_permit(preferences, false, Some(UpdateRoute::InApp)).is_none());
    }

    /// Given a career open
    /// When a check is asked for
    /// Then it may not run: updates are looked for only on the main menu, never mid-career.
    #[test]
    fn no_check_while_a_career_is_open() {
        assert!(check_permit(ALLOWED, true, Some(UpdateRoute::InApp)).is_none());
    }

    /// Given a dev build, or a binary no installer made
    /// When a check is asked for
    /// Then it may not run: there is no installed build to replace.
    #[test]
    fn no_check_from_a_build_that_cannot_be_updated() {
        assert!(check_permit(ALLOWED, false, None).is_none());
    }

    /// Given a launch in which the main menu already looked for an update
    /// When the player leaves a career and the main menu opens again
    /// Then it does not look again: the player who chose "Later" is not asked twice in a launch.
    #[test]
    fn the_main_menu_looks_once_per_launch() {
        let checked = CheckedThisLaunch::default();

        assert!(checked.first_check());
        assert!(!checked.first_check());
        assert!(!checked.first_check());
    }

    /// Given a launch whose first main menu was not allowed to look (auto-check off)
    /// When the player turns auto-check on and the main menu opens again, and then once more
    /// Then the second menu looks, because the refused one did not use up the launch's check,
    ///      and the third does not.
    #[test]
    fn a_refused_check_leaves_the_launch_its_one_look() {
        let checked = CheckedThisLaunch::default();
        let auto_check_off = UpdatePreferences {
            auto_check: false,
            ..ALLOWED
        };

        assert!(claim_check(&checked, auto_check_off, false, Some(UpdateRoute::InApp)).is_none());
        assert!(claim_check(&checked, ALLOWED, false, Some(UpdateRoute::InApp)).is_some());
        assert!(claim_check(&checked, ALLOWED, false, Some(UpdateRoute::InApp)).is_none());
    }

    /// Given each format the bundler can record
    /// When the updater asks how this build takes an update
    /// Then deb and rpm go to the download page, the self-replacing formats install in the app,
    ///      and a dev build or an unbundled binary takes none.
    #[test]
    fn each_install_format_takes_its_own_route() {
        for (bundle, route) in [
            (BundleType::Deb, UpdateRoute::DownloadPage),
            (BundleType::Rpm, UpdateRoute::DownloadPage),
            (BundleType::AppImage, UpdateRoute::InApp),
            (BundleType::Nsis, UpdateRoute::InApp),
            (BundleType::Msi, UpdateRoute::InApp),
            (BundleType::App, UpdateRoute::InApp),
            (BundleType::Dmg, UpdateRoute::InApp),
        ] {
            assert_eq!(
                update_route(false, Some(&bundle)),
                Some(route),
                "{bundle:?}"
            );
            assert_eq!(update_route(true, Some(&bundle)), None, "dev {bundle:?}");
        }
        assert_eq!(update_route(false, None), None);
    }

    /// Given a stable build at 0.4.0
    /// When its feed announces a version
    /// Then only a newer release is offered: never the same one, an older one, or a prerelease.
    #[test]
    fn a_stable_build_is_offered_only_a_newer_release() {
        let current = version("0.4.0");
        let offered = |text: &str| may_offer(ReleaseChannel::Stable, &current, &version(text));

        assert!(offered("0.4.1"));
        assert!(offered("1.0.0"));
        assert!(!offered("0.4.0"));
        assert!(!offered("0.3.9"));
        assert!(!offered("0.5.0-nightly.900"));
        assert!(!offered("0.5.0-beta.1"));
    }

    /// Given a nightly at run 412
    /// When its feed announces a version
    /// Then only a later nightly is offered, by run number and across a version bump; never the
    ///      same run, an earlier one, or a stable release, even one that ranks higher.
    #[test]
    fn a_nightly_is_offered_only_a_later_nightly() {
        let current = version("0.3.0-nightly.412");
        let offered = |text: &str| may_offer(ReleaseChannel::Nightly, &current, &version(text));

        assert!(offered("0.3.0-nightly.413"));
        assert!(offered("0.3.0-nightly.1000"));
        assert!(offered("0.4.0-nightly.1"));
        assert!(!offered("0.3.0-nightly.412"));
        assert!(!offered("0.3.0-nightly.99"));
        assert!(!offered("0.3.0"));
        assert!(!offered("0.4.0"));
        assert!(!offered("0.4.0-beta.1"));
    }

    /// Given an update found for a build that installs in the app
    /// When the player has auto-install off, then on
    /// Then it is shown and asked about first, then installed without asking.
    #[test]
    fn auto_install_decides_whether_the_player_is_asked() {
        let asked = offer(found(), UpdateRoute::InApp, ReleaseChannel::Stable, ALLOWED);
        let automatic = offer(
            found(),
            UpdateRoute::InApp,
            ReleaseChannel::Stable,
            UpdatePreferences {
                auto_install: true,
                ..ALLOWED
            },
        );

        assert!(!asked.install_without_asking);
        assert!(automatic.install_without_asking);
    }

    /// Given an update found for a deb or rpm install, with auto-install on
    /// When it is offered
    /// Then it is never installed: the player gets the notice and their channel's download page.
    #[test]
    fn a_package_install_gets_the_download_page_and_is_never_installed() {
        let preferences = UpdatePreferences {
            auto_install: true,
            ..ALLOWED
        };
        let stable = offer(
            found(),
            UpdateRoute::DownloadPage,
            ReleaseChannel::Stable,
            preferences,
        );
        let nightly = offer(
            found(),
            UpdateRoute::DownloadPage,
            ReleaseChannel::Nightly,
            preferences,
        );

        assert!(!stable.install_without_asking);
        assert_eq!(stable.route, UpdateRoute::DownloadPage);
        assert_eq!(nightly.route, UpdateRoute::DownloadPage);
        assert_eq!(stable.download_page, STABLE_DOWNLOAD_PAGE);
        assert_eq!(nightly.download_page, NIGHTLY_DOWNLOAD_PAGE);
    }

    /// Given an update with release notes, and one without
    /// When it is offered
    /// Then the notes are carried as they are, and a missing note is empty, not an error.
    #[test]
    fn the_offer_carries_the_release_notes() {
        let with_notes = offer(found(), UpdateRoute::InApp, ReleaseChannel::Stable, ALLOWED);
        let without = offer(
            FoundUpdate {
                notes: None,
                ..found()
            },
            UpdateRoute::InApp,
            ReleaseChannel::Stable,
            ALLOWED,
        );

        assert_eq!(with_notes.notes, "Faster matches.");
        assert_eq!(with_notes.version, "0.4.1");
        assert_eq!(with_notes.current_version, "0.4.0");
        assert_eq!(
            with_notes.published_at.as_deref(),
            Some("2027-01-10T03:40:00Z")
        );
        assert_eq!(with_notes.route, UpdateRoute::InApp);
        assert_eq!(without.notes, "");
    }

    /// Given an update the player confirmed
    /// When it is about to install, with online features off, a career open, or a build that
    ///      cannot replace itself
    /// Then each is refused with its reason, and it installs only when none applies. The
    ///      automatic check's own switch does not matter here: the player chose this install.
    #[test]
    fn an_install_is_refused_unless_online_on_the_main_menu_in_a_self_updating_build() {
        let offline = UpdatePreferences {
            online_features: false,
            ..ALLOWED
        };
        let no_auto_check = UpdatePreferences {
            auto_check: false,
            ..ALLOWED
        };

        assert_eq!(
            install_permit(offline, false, Some(UpdateRoute::InApp)).err(),
            Some(String::from(crate::application::online::ONLINE_OFF_ERROR))
        );
        assert_eq!(
            install_permit(ALLOWED, true, Some(UpdateRoute::InApp)).err(),
            Some(String::from(CAREER_OPEN_ERROR))
        );
        for route in [Some(UpdateRoute::DownloadPage), None] {
            assert_eq!(
                install_permit(ALLOWED, false, route).err(),
                Some(String::from(NOT_SELF_UPDATING_ERROR)),
                "{route:?}"
            );
        }
        assert!(install_permit(no_auto_check, false, Some(UpdateRoute::InApp)).is_ok());
    }
}
