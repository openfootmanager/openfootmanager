//! What the in-app updater may do (#583, slice D), decided from the player's settings, whether a
//! career is open, and how this build was installed. The network calls live in `crate::updater`,
//! the only module that talks to the updater plugin; everything here is a pure decision, so it is
//! tested without a network.

use std::ffi::OsStr;
use std::future::Future;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use tauri::utils::config::BundleType;
use ts_rs::TS;

use crate::application::online::{ensure_online, OnlinePermit};
use crate::release_channel::ReleaseChannel;

/// Refused because a career is open: updates are offered and installed only on the main menu.
pub(crate) const CAREER_OPEN_ERROR: &str = "be.error.update.careerOpen";
/// Refused because this build cannot replace itself (a deb or rpm install, or a dev build).
pub(crate) const NOT_SELF_UPDATING_ERROR: &str = "be.error.update.notSelfUpdating";
/// The update is installed, but a career opened before the restart, so the game did not restart
/// under it: the new version starts next time.
pub(crate) const RESTART_HELD_ERROR: &str = "be.error.update.restartHeld";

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

/// Where a binary runs from, as far as a macOS app bundle goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BundlePlace {
    /// Not from a `.app`: a build folder, or a binary no installer made.
    Outside,
    /// From a `.app` nothing may be written over or beside ([`runs_from_a_read_only_place`]).
    ReadOnly,
    /// From a `.app` the updater may replace and a switch may put the other app beside.
    Writable,
}

/// How this build takes an update, from the format the bundler recorded in it. `None` means it
/// never looks for one: a dev build, or a binary no installer made, has nothing to replace.
///
/// On macOS the bundler's record cannot tell those apart: an unbundled binary reads as `App`
/// (tauri-utils' fallback), and the updater would then replace the folder the binary sits in. So
/// `App` and `Dmg` update in place only from a writable `.app`, and by the download page from a
/// read-only one.
pub(crate) fn update_route(
    dev_build: bool,
    bundle: Option<&BundleType>,
    place: BundlePlace,
) -> Option<UpdateRoute> {
    if dev_build {
        return None;
    }
    match bundle? {
        BundleType::Deb | BundleType::Rpm => Some(UpdateRoute::DownloadPage),
        BundleType::AppImage | BundleType::Msi | BundleType::Nsis => Some(UpdateRoute::InApp),
        BundleType::App | BundleType::Dmg => match place {
            BundlePlace::Writable => Some(UpdateRoute::InApp),
            BundlePlace::ReadOnly => Some(UpdateRoute::DownloadPage),
            BundlePlace::Outside => None,
        },
    }
}

/// The macOS app bundle `executable` runs from (`<name>.app/Contents/MacOS/<binary>`), if any:
/// the only place the updater may replace on macOS, and the app a channel switch puts the other
/// one beside.
fn app_bundle_of(executable: &Path) -> Option<&Path> {
    let mac_os = executable.parent()?;
    let contents = mac_os.parent()?;
    let bundle = contents.parent()?;
    let is_app = bundle
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| name.ends_with(".app"));
    (mac_os.file_name() == Some(OsStr::new("MacOS"))
        && contents.file_name() == Some(OsStr::new("Contents"))
        && is_app)
        .then_some(bundle)
}

/// Whether a macOS app runs from somewhere nothing may be written beside it or over it: a
/// translocated copy (a quarantined app opened where it was downloaded runs from a random
/// read-only mount under `AppTranslocation`), or a mounted volume such as the disk image it came
/// in. An app kept on an external disk is under `/Volumes` too, and is treated the same: its
/// download page is the way to update it or to switch.
pub(crate) fn runs_from_a_read_only_place(app: &Path) -> bool {
    app.starts_with("/Volumes")
        || app
            .components()
            .any(|component| component.as_os_str() == "AppTranslocation")
}

/// Where `executable` runs from: outside a `.app`, or in one that is read-only or writable.
pub(crate) fn bundle_place(executable: &Path) -> BundlePlace {
    match app_bundle_of(executable) {
        None => BundlePlace::Outside,
        Some(app) if runs_from_a_read_only_place(app) => BundlePlace::ReadOnly,
        Some(_) => BundlePlace::Writable,
    }
}

/// The app bundle this build runs from, if it may be updated in place or have the other build put
/// beside it: [`app_bundle_of`], unless it [`runs_from_a_read_only_place`].
pub(crate) fn installed_app_bundle(executable: &Path) -> Option<&Path> {
    app_bundle_of(executable).filter(|app| !runs_from_a_read_only_place(app))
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

/// Where this launch's one look for an update has got to.
enum Look<T> {
    NotYet,
    /// A main menu asked, and the feed has not answered yet.
    Looking,
    /// The feed answered: the update found, or none. A failed look counts: the launch looked.
    Found(Option<T>),
    /// The player answered the offer ("Later", or closing it), or the update is installed.
    Answered,
}

/// This launch's update, kept in the backend until the player answers it, so a main menu that
/// went away before the answer came (the player clicked Continue) does not lose it: the next main
/// menu shows it. `T` is the updater plugin's update in the game, and a stand-in in tests.
pub(crate) struct LaunchUpdate<T>(Mutex<Look<T>>);

impl<T> Default for LaunchUpdate<T> {
    fn default() -> Self {
        Self(Mutex::new(Look::NotYet))
    }
}

impl<T> LaunchUpdate<T> {
    fn look(&self) -> MutexGuard<'_, Look<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The player answered the offer, or the update is installed: no main menu offers it again
    /// this launch.
    pub(crate) fn answer(&self) {
        *self.look() = Look::Answered;
    }
}

impl<T: Clone> LaunchUpdate<T> {
    /// The update found this launch, while the player has not answered it.
    pub(crate) fn unanswered(&self) -> Option<T> {
        match &*self.look() {
            Look::Found(found) => found.clone(),
            Look::NotYet | Look::Looking | Look::Answered => None,
        }
    }
}

/// What a main menu asking for the update is, and what the player allows.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ThisMenu {
    pub(crate) preferences: UpdatePreferences,
    pub(crate) career_open: bool,
    pub(crate) route: Option<UpdateRoute>,
    pub(crate) channel: ReleaseChannel,
}

/// The offer for the main menu that asks, or `None`. Gated by `check_permit` on every ask. The
/// launch looks once: the first allowed ask runs `fetch`, a menu that asks while it runs gets
/// nothing (the next one gets its answer), and the update found is offered to every menu until
/// the player answers it. The offer is built from the preferences of the ask, so auto-install
/// turned off in between is honoured.
pub(crate) async fn offer_for_this_menu<T, Fetch, Fetched>(
    launch: &LaunchUpdate<T>,
    menu: ThisMenu,
    fetch: Fetch,
    describe: impl Fn(&T) -> FoundUpdate,
) -> Result<Option<UpdateOffer>, String>
where
    T: Clone,
    Fetch: FnOnce(OnlinePermit) -> Fetched,
    Fetched: Future<Output = Result<Option<T>, String>>,
{
    let Some((permit, route)) = check_permit(menu.preferences, menu.career_open, menu.route) else {
        return Ok(None);
    };
    let found = match claim_look(launch) {
        Claim::Found(found) => found,
        Claim::Nothing => return Ok(None),
        Claim::Look => finish_look(launch, fetch(permit)).await?,
    };
    Ok(found.map(|update| offer(describe(&update), route, menu.channel, menu.preferences)))
}

/// What a main menu's ask gets from the launch's look.
enum Claim<T> {
    /// The look ended: its update, or none.
    Found(Option<T>),
    /// Another menu's look is waiting for the feed, or the player answered.
    Nothing,
    /// No look yet: this ask makes it.
    Look,
}

fn claim_look<T: Clone>(launch: &LaunchUpdate<T>) -> Claim<T> {
    let mut look = launch.look();
    match &*look {
        Look::Found(found) => Claim::Found(found.clone()),
        Look::Looking | Look::Answered => Claim::Nothing,
        Look::NotYet => {
            *look = Look::Looking;
            Claim::Look
        }
    }
}

/// Wait for the feed and keep its answer. A failed read is kept as "nothing found", so the launch
/// does not look again; an abandoned one (its request dropped) is put back to "not yet".
async fn finish_look<T: Clone>(
    launch: &LaunchUpdate<T>,
    fetched: impl Future<Output = Result<Option<T>, String>>,
) -> Result<Option<T>, String> {
    let mut under_way = LookUnderWay {
        launch,
        finished: false,
    };
    let result = fetched.await;
    under_way.finished = true;
    *launch.look() = Look::Found(result.as_ref().ok().cloned().flatten());
    result
}

/// Puts a look that never finished back to "not yet" when it is dropped.
struct LookUnderWay<'a, T> {
    launch: &'a LaunchUpdate<T>,
    finished: bool,
}

impl<T> Drop for LookUnderWay<'_, T> {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let mut look = self.launch.look();
        if matches!(*look, Look::Looking) {
            *look = Look::NotYet;
        }
    }
}

/// Download the update, install it, and restart into it, asking `still_allowed` again before the
/// install and before the restart: a career can open during the download (a new game
/// generating, a load, an agent), and a restart under it would end it unsaved. A restart held
/// that way answers the launch's update: it is installed, so no main menu offers it again.
pub(crate) async fn install_then_restart<T, Package, Download, Downloaded>(
    launch: &LaunchUpdate<T>,
    still_allowed: impl Fn() -> Result<OnlinePermit, String>,
    download: Download,
    install: impl FnOnce(Package) -> Result<(), String>,
    restart: impl FnOnce(),
) -> Result<(), String>
where
    Download: FnOnce(OnlinePermit) -> Downloaded,
    Downloaded: Future<Output = Result<Package, String>>,
{
    let permit = still_allowed()?;
    let package = download(permit).await?;
    // A career opened during the download: nothing is installed, and the update stays offered
    // for the next main menu. On Windows the install closes the game itself, so this is the only
    // gate there.
    still_allowed()?;
    install(package)?;
    // A career opened during the install (macOS and Linux replace the files, then restart).
    if still_allowed().is_err() {
        launch.answer();
        return Err(RESTART_HELD_ERROR.to_string());
    }
    restart();
    Ok(())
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
    ReleaseChannel::of_version(offered) == Some(channel) && offered > current
}

/// An update a check found, as the updater reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FoundUpdate {
    pub(crate) version: String,
    pub(crate) current_version: String,
    pub(crate) notes: Option<String>,
}

/// The update the main menu shows the player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct UpdateOffer {
    pub version: String,
    pub current_version: String,
    /// The release notes from the feed, shown as plain text: the feed is not signed.
    pub notes: String,
    pub route: UpdateRoute,
    /// This channel's download page, for a build that cannot install the update itself.
    pub download_page: String,
    /// Install at once, without asking: the player turned auto-install on, and this build can
    /// install the update itself.
    pub install_without_asking: bool,
}

/// A channel's download page, for a build that cannot install that channel's build itself.
pub(crate) fn download_page(channel: ReleaseChannel) -> &'static str {
    match channel {
        ReleaseChannel::Stable => STABLE_DOWNLOAD_PAGE,
        ReleaseChannel::Nightly => NIGHTLY_DOWNLOAD_PAGE,
    }
}

/// What the player is offered for an update the check found.
pub(crate) fn offer(
    found: FoundUpdate,
    route: UpdateRoute,
    channel: ReleaseChannel,
    preferences: UpdatePreferences,
) -> UpdateOffer {
    UpdateOffer {
        version: found.version,
        current_version: found.current_version,
        notes: found.notes.unwrap_or_default(),
        route,
        download_page: download_page(channel).to_string(),
        install_without_asking: preferences.auto_install && route == UpdateRoute::InApp,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::task::{Context, Waker};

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

    /// Given each format the bundler can record, from a binary inside a macOS app bundle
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
                update_route(false, Some(&bundle), BundlePlace::Writable),
                Some(route),
                "{bundle:?}"
            );
            assert_eq!(
                update_route(true, Some(&bundle), BundlePlace::Writable),
                None,
                "dev {bundle:?}"
            );
        }
        assert_eq!(update_route(false, None, BundlePlace::Outside), None);
    }

    /// Given a macOS binary built without a bundle (`tauri build --no-bundle`), which the bundler
    ///      records as `App` all the same
    /// When the updater asks how it takes an update
    /// Then it takes none: installing would replace the build folder it runs from. Every other
    ///      format's route does not depend on a macOS bundle.
    #[test]
    fn an_unbundled_macos_binary_never_updates() {
        assert_eq!(
            update_route(false, Some(&BundleType::App), BundlePlace::Outside),
            None
        );
        assert_eq!(
            update_route(false, Some(&BundleType::Dmg), BundlePlace::Outside),
            None
        );
        assert_eq!(
            update_route(false, Some(&BundleType::AppImage), BundlePlace::Outside),
            Some(UpdateRoute::InApp)
        );
        assert_eq!(
            update_route(false, Some(&BundleType::Deb), BundlePlace::Outside),
            Some(UpdateRoute::DownloadPage)
        );
    }

    /// Given a macOS app run from a read-only place (a disk image, a translocated copy)
    /// When the updater asks how it takes an update
    /// Then by the download page: it cannot be replaced in place, but the player still hears of
    ///      the update.
    #[test]
    fn an_app_in_a_read_only_place_is_updated_by_the_download_page() {
        for bundle in [BundleType::App, BundleType::Dmg] {
            assert_eq!(
                update_route(false, Some(&bundle), BundlePlace::ReadOnly),
                Some(UpdateRoute::DownloadPage),
                "{bundle:?}"
            );
        }
    }

    /// Given binaries in a build folder, in a disk image, in a translocated copy and in
    /// /Applications
    /// When the updater asks where each runs from
    /// Then outside a bundle, read-only, read-only, and writable.
    #[test]
    fn each_binary_knows_where_it_runs_from() {
        let place = |path: &str| bundle_place(Path::new(path));

        assert_eq!(
            place("/Users/dev/openfootmanager/src-tauri/target/release/openfootmanager"),
            BundlePlace::Outside
        );
        assert_eq!(
            place("/Volumes/Openfoot Manager/Openfoot Manager.app/Contents/MacOS/openfootmanager"),
            BundlePlace::ReadOnly
        );
        assert_eq!(
            place(concat!(
                "/private/var/folders/x1/T/AppTranslocation/0A1B/d/",
                "Openfoot Manager.app/Contents/MacOS/openfootmanager"
            )),
            BundlePlace::ReadOnly
        );
        assert_eq!(
            place("/Applications/Openfoot Manager.app/Contents/MacOS/openfootmanager"),
            BundlePlace::Writable
        );
    }

    /// Given where a binary runs from
    /// When the updater asks whether it is inside a macOS app bundle
    /// Then only `<name>.app/Contents/MacOS/<binary>` is: not a build folder, nor a folder that
    ///      merely ends in `Contents/MacOS`.
    #[test]
    fn only_a_binary_inside_an_app_bundle_counts_as_bundled() {
        let bundled = |path: &str| app_bundle_of(Path::new(path)).is_some();

        assert!(bundled(
            "/Applications/OpenFoot Manager.app/Contents/MacOS/openfootmanager"
        ));
        assert!(!bundled(
            "/Users/dev/openfootmanager/src-tauri/target/release/openfootmanager"
        ));
        assert!(!bundled("/Users/dev/Contents/MacOS/openfootmanager"));
        assert!(!bundled("openfootmanager"));
    }

    /// Given an app run from a translocated copy, from a mounted disk image, and from /Applications
    /// When the updater and the channel switch ask which app bundle they may work with
    /// Then only the one in /Applications counts: the others take the download page, decided
    ///      before anything goes online.
    #[test]
    fn an_app_run_from_a_read_only_place_counts_as_unbundled() {
        // A fn, not a closure: a closure cannot return a borrow of its argument.
        fn bundle(path: &str) -> Option<&Path> {
            installed_app_bundle(Path::new(path))
        }

        assert_eq!(
            bundle(concat!(
                "/private/var/folders/x1/T/AppTranslocation/0A1B/d/",
                "Openfoot Manager.app/Contents/MacOS/openfootmanager"
            )),
            None
        );
        assert_eq!(
            bundle("/Volumes/Openfoot Manager/Openfoot Manager.app/Contents/MacOS/openfootmanager"),
            None
        );
        assert_eq!(
            bundle("/Applications/Openfoot Manager.app/Contents/MacOS/openfootmanager"),
            Some(Path::new("/Applications/Openfoot Manager.app"))
        );
        assert_eq!(
            bundle("/Users/me/Volumes/Openfoot Manager.app/Contents/MacOS/openfootmanager"),
            Some(Path::new("/Users/me/Volumes/Openfoot Manager.app")),
            "only the top-level /Volumes is a mounted volume"
        );
    }

    /// Given a binary inside a macOS app bundle, and one that is not
    /// When a channel switch asks which app this build runs from (to put the other one beside it)
    /// Then it is the `.app` folder itself, and none outside a bundle.
    #[test]
    fn the_app_bundle_is_the_app_folder_the_binary_runs_from() {
        assert_eq!(
            app_bundle_of(Path::new(
                "/Applications/Openfoot Manager.app/Contents/MacOS/openfootmanager"
            )),
            Some(Path::new("/Applications/Openfoot Manager.app"))
        );
        assert_eq!(
            app_bundle_of(Path::new("/Users/dev/Contents/MacOS/openfootmanager")),
            None
        );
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

    fn update(version: &str) -> FoundUpdate {
        FoundUpdate {
            version: version.to_string(),
            ..found()
        }
    }

    fn menu(preferences: UpdatePreferences) -> ThisMenu {
        ThisMenu {
            preferences,
            career_open: false,
            route: Some(UpdateRoute::InApp),
            channel: ReleaseChannel::Stable,
        }
    }

    /// Runs one main menu's ask, with a feed that answers `feed` and counts how often it is read.
    fn ask(
        launch: &LaunchUpdate<FoundUpdate>,
        menu: ThisMenu,
        feed: Result<Option<FoundUpdate>, String>,
        reads: &Cell<u32>,
    ) -> Result<Option<UpdateOffer>, String> {
        tauri::async_runtime::block_on(offer_for_this_menu(
            launch,
            menu,
            |_permit| {
                reads.set(reads.get() + 1);
                std::future::ready(feed)
            },
            Clone::clone,
        ))
    }

    /// Given a launch whose first main menu was not allowed to look (auto-check off)
    /// When the player turns auto-check on and the main menu opens again
    /// Then that menu looks: a refused ask does not use up the launch's look.
    #[test]
    fn a_refused_ask_leaves_the_launch_its_look() {
        let launch = LaunchUpdate::default();
        let reads = Cell::new(0);
        let auto_check_off = UpdatePreferences {
            auto_check: false,
            ..ALLOWED
        };

        let refused = ask(&launch, menu(auto_check_off), Ok(Some(found())), &reads);
        let allowed = ask(&launch, menu(ALLOWED), Ok(Some(found())), &reads);

        assert_eq!(refused, Ok(None));
        assert_eq!(
            allowed.map(|offer| offer.map(|offer| offer.version)),
            Ok(Some(String::from("0.4.1")))
        );
        assert_eq!(reads.get(), 1);
    }

    /// Given an update found for a main menu the player left before it could show it (they
    ///      clicked Continue during the check)
    /// When the main menu opens again in the same launch
    /// Then it gets the same update, without reading the feed again.
    #[test]
    fn a_later_menu_gets_the_update_an_earlier_one_could_not_show() {
        let launch = LaunchUpdate::default();
        let reads = Cell::new(0);

        let first = ask(&launch, menu(ALLOWED), Ok(Some(update("0.4.1"))), &reads);
        let again = ask(&launch, menu(ALLOWED), Ok(Some(update("0.9.9"))), &reads);

        assert_eq!(first, again);
        assert_eq!(
            again.map(|offer| offer.map(|offer| offer.version)),
            Ok(Some(String::from("0.4.1")))
        );
        assert_eq!(reads.get(), 1);
    }

    /// Given an update found and offered, with auto-install on
    /// When the player turns auto-install off in Settings and comes back to the main menu
    /// Then the same update is offered, and now asks before installing.
    #[test]
    fn an_offer_follows_the_settings_of_the_menu_that_shows_it() {
        let launch = LaunchUpdate::default();
        let reads = Cell::new(0);
        let auto_install = UpdatePreferences {
            auto_install: true,
            ..ALLOWED
        };

        let first = ask(&launch, menu(auto_install), Ok(Some(found())), &reads);
        let again = ask(&launch, menu(ALLOWED), Ok(Some(found())), &reads);

        assert_eq!(
            first.map(|offer| offer.map(|offer| offer.install_without_asking)),
            Ok(Some(true))
        );
        assert_eq!(
            again.map(|offer| offer.map(|offer| offer.install_without_asking)),
            Ok(Some(false))
        );
    }

    /// Given an update the player answered ("Later", or closing it after a failed install)
    /// When the main menu opens again in the same launch
    /// Then nothing is offered, and the feed is not read again.
    #[test]
    fn an_answered_update_is_not_offered_again_this_launch() {
        let launch = LaunchUpdate::default();
        let reads = Cell::new(0);

        assert!(matches!(
            ask(&launch, menu(ALLOWED), Ok(Some(found())), &reads),
            Ok(Some(_))
        ));
        launch.answer();

        assert_eq!(
            ask(&launch, menu(ALLOWED), Ok(Some(found())), &reads),
            Ok(None)
        );
        assert_eq!(launch.unanswered(), None);
        assert_eq!(reads.get(), 1);
    }

    /// Given an update found
    /// When a career is open, and then the player is back on the main menu
    /// Then nothing is offered mid-career, and the update is offered again on the main menu.
    #[test]
    fn an_update_found_waits_out_a_career() {
        let launch = LaunchUpdate::default();
        let reads = Cell::new(0);
        assert!(matches!(
            ask(&launch, menu(ALLOWED), Ok(Some(found())), &reads),
            Ok(Some(_))
        ));

        let mid_career = ThisMenu {
            career_open: true,
            ..menu(ALLOWED)
        };

        assert_eq!(ask(&launch, mid_career, Ok(None), &reads), Ok(None));
        assert!(matches!(
            ask(&launch, menu(ALLOWED), Ok(None), &reads),
            Ok(Some(_))
        ));
    }

    /// Given a check whose feed could not be read
    /// When the main menu opens again in the same launch
    /// Then it does not look again: a failed look is the launch's look, as the setting says.
    #[test]
    fn a_failed_look_is_the_launchs_look() {
        let launch = LaunchUpdate::default();
        let reads = Cell::new(0);

        let failed = ask(
            &launch,
            menu(ALLOWED),
            Err(String::from("be.error.update.checkFailed")),
            &reads,
        );
        let again = ask(&launch, menu(ALLOWED), Ok(Some(found())), &reads);

        assert_eq!(failed, Err(String::from("be.error.update.checkFailed")));
        assert_eq!(again, Ok(None));
        assert_eq!(reads.get(), 1);
    }

    /// Given a main menu that asks while another menu's look is still waiting for the feed
    /// When it asks
    /// Then it gets nothing and reads nothing (the next menu gets the answer), and the first
    ///      menu's look still ends with its update.
    #[test]
    fn a_menu_that_asks_during_the_look_gets_nothing_and_reads_nothing() {
        let launch = LaunchUpdate::default();
        let reads = Cell::new(0);

        let first = tauri::async_runtime::block_on(offer_for_this_menu(
            &launch,
            menu(ALLOWED),
            |_permit| async {
                // Awaited, not `ask`: a nested `block_on` would panic inside this runtime.
                let during = offer_for_this_menu(
                    &launch,
                    menu(ALLOWED),
                    |_permit| {
                        reads.set(reads.get() + 1);
                        std::future::ready(Ok(Some(update("0.9.9"))))
                    },
                    Clone::clone,
                )
                .await;
                assert_eq!(during, Ok(None));
                Ok(Some(found()))
            },
            Clone::clone,
        ));

        assert_eq!(
            first.map(|offer| offer.map(|offer| offer.version)),
            Ok(Some(String::from("0.4.1")))
        );
        assert_eq!(reads.get(), 0);
        assert_eq!(launch.unanswered(), Some(found()));
    }

    /// Given a look abandoned before the feed answered (its request was dropped)
    /// When the main menu opens again
    /// Then it looks: an abandoned look does not leave the launch stuck "looking".
    #[test]
    fn an_abandoned_look_is_tried_again() {
        let launch = LaunchUpdate::default();
        let reads = Cell::new(0);
        {
            let abandoned = offer_for_this_menu(
                &launch,
                menu(ALLOWED),
                |_permit| std::future::pending::<Result<Option<FoundUpdate>, String>>(),
                Clone::clone,
            );
            let mut abandoned = std::pin::pin!(abandoned);
            let mut context = Context::from_waker(Waker::noop());
            assert!(abandoned.as_mut().poll(&mut context).is_pending());
        }

        assert!(matches!(
            ask(&launch, menu(ALLOWED), Ok(Some(found())), &reads),
            Ok(Some(_))
        ));
        assert_eq!(reads.get(), 1);
    }

    /// What `install_then_restart` did, with `still_allowed` refusing from its `refuse_from`th
    /// call on (1-based; `None` never refuses).
    struct Install {
        result: Result<(), String>,
        downloaded: bool,
        installed: bool,
        restarted: bool,
    }

    /// A launch whose main menu found an update and offered it.
    fn launch_with_update() -> LaunchUpdate<FoundUpdate> {
        let launch = LaunchUpdate::default();
        let reads = Cell::new(0);
        assert!(matches!(
            ask(&launch, menu(ALLOWED), Ok(Some(found())), &reads),
            Ok(Some(_))
        ));
        launch
    }

    fn run_install(launch: &LaunchUpdate<FoundUpdate>, refuse_from: Option<u32>) -> Install {
        let asks = Cell::new(0);
        let downloaded = Cell::new(false);
        let installed = Cell::new(false);
        let restarted = Cell::new(false);
        let result = tauri::async_runtime::block_on(install_then_restart(
            launch,
            || {
                asks.set(asks.get() + 1);
                if refuse_from.is_some_and(|from| asks.get() >= from) {
                    Err(CAREER_OPEN_ERROR.to_string())
                } else {
                    ensure_online(true)
                }
            },
            |_permit| {
                downloaded.set(true);
                std::future::ready(Ok::<_, String>(vec![1_u8, 2, 3]))
            },
            |package: Vec<u8>| {
                assert_eq!(package, vec![1, 2, 3]);
                installed.set(true);
                Ok(())
            },
            || restarted.set(true),
        ));
        Install {
            result,
            downloaded: downloaded.get(),
            installed: installed.get(),
            restarted: restarted.get(),
        }
    }

    /// Given an update the player confirmed, on the main menu throughout
    /// When it installs
    /// Then it downloads, installs, and restarts the game into it.
    #[test]
    fn the_game_restarts_into_an_installed_update() {
        let install = run_install(&launch_with_update(), None);

        assert_eq!(install.result, Ok(()));
        assert!(install.downloaded && install.installed && install.restarted);
    }

    /// Given an install refused before it starts (a career open, online features off)
    /// When it is asked for
    /// Then nothing is downloaded.
    #[test]
    fn a_refused_install_downloads_nothing() {
        let install = run_install(&launch_with_update(), Some(1));

        assert_eq!(install.result, Err(CAREER_OPEN_ERROR.to_string()));
        assert!(!install.downloaded && !install.installed && !install.restarted);
    }

    /// Given auto-install downloading, and the player starts a new game meanwhile, so a career
    ///      opens before the download ends
    /// When the download ends
    /// Then nothing is installed and the game does not restart: the new career, not saved yet,
    ///      is not ended. The update stays offered for the next main menu.
    #[test]
    fn a_career_opened_during_the_download_stops_the_install() {
        let launch = launch_with_update();
        let install = run_install(&launch, Some(2));

        assert_eq!(install.result, Err(CAREER_OPEN_ERROR.to_string()));
        assert!(install.downloaded);
        assert!(!install.installed && !install.restarted);
        assert_eq!(launch.unanswered(), Some(found()));
    }

    /// Given an update installed while a career opened (macOS and Linux install, then restart)
    /// When the game would restart into it
    /// Then it does not: the career goes on, and the new version starts next time.
    #[test]
    fn a_career_opened_during_the_install_holds_the_restart() {
        let install = run_install(&launch_with_update(), Some(3));

        assert_eq!(install.result, Err(RESTART_HELD_ERROR.to_string()));
        assert!(install.installed);
        assert!(!install.restarted);
    }

    /// Given an update installed while a career opened, so the restart was held
    /// When the player is back on the main menu in the same launch
    /// Then the installed version is not offered again, and the feed is not read.
    #[test]
    fn an_update_installed_under_a_career_is_not_offered_again() {
        let launch = launch_with_update();
        let install = run_install(&launch, Some(3));
        let reads = Cell::new(0);

        assert_eq!(install.result, Err(RESTART_HELD_ERROR.to_string()));
        assert_eq!(
            ask(&launch, menu(ALLOWED), Ok(Some(found())), &reads),
            Ok(None)
        );
        assert_eq!(reads.get(), 0);
    }
}
