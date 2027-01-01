//! Which release this build is, stable or nightly (#583).
//!
//! The channel comes from the identifier the app is running with and from nothing else. The
//! identifier is what picks the data folder (`app_data_dir()` is the OS data directory joined
//! with it), so a channel read from anywhere else could disagree with the folder the saves are
//! actually in. The nightly workflow sets it by passing `tauri.nightly.conf.json` to
//! `tauri build --config`; `tauri.conf.json` is the stable build, untouched.
//!
//! `OFM_CHANNEL` is a different thing: a label for people, which the frontend prints after the
//! version number and bug reports and crash records carry (`build_info::BuildIdentity`). It decides
//! nothing.

use serde::Serialize;
use ts_rs::TS;

/// The stable build's identifier, as `tauri.conf.json` declares it. Its data folder is
/// `<OS data dir>/<this>`, which is where a nightly looks for saves it can offer to copy.
pub(crate) const STABLE_IDENTIFIER: &str = "com.sturdyrobot.openfootmanager";

/// The nightly build's identifier, as `tauri.nightly.conf.json` declares it.
pub(crate) const NIGHTLY_IDENTIFIER: &str = "com.sturdyrobot.openfootmanager.nightly";

/// The stable build's product name, as `tauri.conf.json` declares it. Its macOS app is
/// `<this>.app`, which a channel switch from the nightly places (#583, E1).
pub(crate) const STABLE_PRODUCT_NAME: &str = "Openfoot Manager";

/// The nightly's product name, as `tauri.nightly.conf.json` declares it.
pub(crate) const NIGHTLY_PRODUCT_NAME: &str = "Openfoot Manager Nightly";

/// A release channel: the stable releases, or the nightly builds of `develop`. The frontend reads
/// it as `"stable"` or `"nightly"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseChannel {
    Stable,
    Nightly,
}

impl ReleaseChannel {
    /// Only the exact nightly identifier is the nightly. Anything else, including a fork's own
    /// identifier, is treated as stable, so nightly-only behaviour never runs by accident.
    pub(crate) fn from_identifier(identifier: &str) -> Self {
        if identifier == NIGHTLY_IDENTIFIER {
            Self::Nightly
        } else {
            Self::Stable
        }
    }

    /// The identifier this channel's build runs with, which names its data folder.
    pub(crate) fn identifier(self) -> &'static str {
        match self {
            Self::Stable => STABLE_IDENTIFIER,
            Self::Nightly => NIGHTLY_IDENTIFIER,
        }
    }

    /// The channel a switch from this one goes to.
    pub(crate) fn other(self) -> Self {
        match self {
            Self::Stable => Self::Nightly,
            Self::Nightly => Self::Stable,
        }
    }

    /// The channel a version was released on: a release has no prerelease part, a nightly's is
    /// `nightly.<n>`. Anything else (an rc, a beta) is on neither.
    pub(crate) fn of_version(version: &semver::Version) -> Option<Self> {
        if version.pre.is_empty() {
            Some(Self::Stable)
        } else if version.pre.as_str().starts_with("nightly.") {
            Some(Self::Nightly)
        } else {
            None
        }
    }

    /// This channel's product name: the name of its app, its install folder, its shortcuts.
    pub(crate) fn product_name(self) -> &'static str {
        match self {
            Self::Stable => STABLE_PRODUCT_NAME,
            Self::Nightly => NIGHTLY_PRODUCT_NAME,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A config file beside `Cargo.toml`, parsed. Shared with `updater`'s tests.
    pub(crate) fn config_file(name: &str) -> serde_json::Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("{} must exist: {error}", path.display()));
        serde_json::from_str(&text)
            .unwrap_or_else(|error| panic!("{} must be JSON: {error}", path.display()))
    }

    fn string_field<'a>(config: &'a serde_json::Value, key: &str) -> Option<&'a str> {
        config.get(key).and_then(serde_json::Value::as_str)
    }

    /// Given the data folders used for packages and saves, when a reader follows the platform
    /// table, then each column ends in the identifier of the corresponding build.
    #[test]
    fn the_data_folder_table_matches_both_channels() {
        let guide = include_str!("../../docs/SAVE_SYSTEM_DESIGN.md");
        for platform in ["Linux", "macOS", "Windows"] {
            let prefix = format!("| {platform} |");
            let row = guide
                .lines()
                .find(|line| line.starts_with(&prefix))
                .unwrap();
            let mut paths = row.split('|').skip(2);
            for id in [STABLE_IDENTIFIER, NIGHTLY_IDENTIFIER] {
                let path = paths.next().unwrap().trim().trim_matches('`');
                assert_eq!(
                    path.rsplit(['/', '\\']).find(|part| !part.is_empty()),
                    Some(id),
                    "{platform}: {path}"
                );
            }
        }
    }

    /// Given the stable build's config,
    /// when the copy offer looks for the stable data folder by `STABLE_IDENTIFIER`,
    /// then that constant is the identifier the stable build really runs with.
    #[test]
    fn stable_identifier_matches_the_stable_config() {
        let stable = config_file("tauri.conf.json");

        assert_eq!(string_field(&stable, "identifier"), Some(STABLE_IDENTIFIER));
    }

    /// Given the overlay the nightly workflow passes to `tauri build --config`,
    /// when it is merged over the stable config,
    /// then the nightly gets its own identifier, so its own data folder.
    #[test]
    fn nightly_overlay_gives_the_nightly_its_own_identifier() {
        let overlay = config_file("tauri.nightly.conf.json");

        assert_eq!(
            string_field(&overlay, "identifier"),
            Some(NIGHTLY_IDENTIFIER)
        );
        assert_ne!(NIGHTLY_IDENTIFIER, STABLE_IDENTIFIER);
    }

    /// Given both builds installed on one machine,
    /// when their installers write the app and its binary,
    /// then nothing the nightly installs has the stable build's name: a distinct product name
    /// (app bundle, Windows install folder, desktop entry) and a distinct binary (`/usr/bin`
    /// in the deb and rpm, which would otherwise collide).
    #[test]
    fn nightly_overlay_names_the_app_and_binary_apart_from_stable() {
        let stable = config_file("tauri.conf.json");
        let overlay = config_file("tauri.nightly.conf.json");

        assert_eq!(
            string_field(&overlay, "productName"),
            Some("Openfoot Manager Nightly")
        );
        assert_ne!(
            string_field(&overlay, "productName"),
            string_field(&stable, "productName")
        );
        // Without `mainBinaryName` the binary is the Cargo package name, the stable build's.
        assert_eq!(
            string_field(&overlay, "mainBinaryName"),
            Some("openfootmanager-nightly")
        );
        assert!(string_field(&stable, "mainBinaryName").is_none());
    }

    /// Given versions as the feeds announce them
    /// When the updater asks which channel each was released on
    /// Then a release is stable, `-nightly.<n>` is the nightly, and any other prerelease is
    ///      neither, so no rule mistakes an rc for either channel.
    #[test]
    fn a_version_says_which_channel_it_is_from() {
        let channel = |text: &str| {
            ReleaseChannel::of_version(&semver::Version::parse(text).expect("a test version"))
        };

        assert_eq!(channel("0.4.0"), Some(ReleaseChannel::Stable));
        assert_eq!(channel("0.4.1-nightly.12"), Some(ReleaseChannel::Nightly));
        assert_eq!(channel("0.4.1-rc.1"), None);
        assert_eq!(channel("0.4.1-nightlyish"), None);
    }

    /// Given each build's config
    /// When a channel switch names the other build's app (`<product name>.app` on macOS)
    /// Then the name is the product name that build really has.
    #[test]
    fn each_channel_knows_its_product_name() {
        let stable = config_file("tauri.conf.json");
        let overlay = config_file("tauri.nightly.conf.json");

        assert_eq!(
            string_field(&stable, "productName"),
            Some(ReleaseChannel::Stable.product_name())
        );
        assert_eq!(
            string_field(&overlay, "productName"),
            Some(ReleaseChannel::Nightly.product_name())
        );
    }

    /// Given the stable build and the nightly, each installed on Windows by its NSIS installer
    /// When one runs the other's installer (a channel switch, #583 E1)
    /// Then it installs beside the running build, never over it. Tauri's NSIS template puts the
    /// install folder (`<Program Files or LocalAppData>\${PRODUCTNAME}`), the uninstall entry and
    /// the "already installed" registry key (`<manufacturer>\${PRODUCTNAME}`) all under the
    /// product name, so the names must differ the way Windows compares them, ignoring case, and
    /// neither build may bring its own template, which could name one folder for both.
    #[test]
    fn the_windows_installers_install_into_separate_folders() {
        let stable = config_file("tauri.conf.json");
        let overlay = config_file("tauri.nightly.conf.json");
        let stable_name = string_field(&stable, "productName").expect("stable names its product");
        let nightly_name =
            string_field(&overlay, "productName").expect("nightly names its product");

        assert_ne!(
            stable_name.to_lowercase(),
            nightly_name.to_lowercase(),
            "Windows folder and registry names ignore case"
        );
        for config in [&stable, &overlay] {
            assert!(
                config.pointer("/bundle/windows/nsis/template").is_none(),
                "a custom NSIS template could install both builds into one folder"
            );
        }
    }

    /// Given the overlay is a JSON merge patch, which replaces arrays whole,
    /// when it is merged over the stable config,
    /// then it changes only the build's names and the feed its updater reads: no window list (one
    /// entry would drop every other window setting), no icons, no version, and of the updater's
    /// settings only `endpoints`, so the public key and the signing rules stay the stable build's.
    #[test]
    fn nightly_overlay_changes_only_the_names_and_the_feed() {
        let overlay = config_file("tauri.nightly.conf.json");
        let keys: Vec<&str> = overlay
            .as_object()
            .expect("the overlay is a JSON object")
            .keys()
            .map(String::as_str)
            .collect();

        for key in &keys {
            assert!(
                [
                    "$schema",
                    "identifier",
                    "productName",
                    "mainBinaryName",
                    "plugins"
                ]
                .contains(key),
                "the nightly overlay must not override `{key}`"
            );
        }
        let plugins = overlay["plugins"]
            .as_object()
            .expect("the overlay sets plugins");
        assert_eq!(plugins.keys().collect::<Vec<_>>(), ["updater"]);
        let updater = plugins["updater"]
            .as_object()
            .expect("the overlay sets plugins.updater");
        assert_eq!(updater.keys().collect::<Vec<_>>(), ["endpoints"]);
    }

    const NIGHTLY_OVERLAY_ARG: &str = "--config src-tauri/tauri.nightly.conf.json";

    /// The `args` input of every tauri-action step in a workflow, as tauri-action receives it:
    /// read as YAML, so a comment on the line is not part of it.
    fn tauri_action_args(workflow_yaml: &str) -> Vec<String> {
        crate::workflow_yaml::tauri_action_steps(workflow_yaml)
            .iter()
            .filter_map(|step| step.get("with")?.get("args")?.as_str().map(str::to_owned))
            .collect()
    }

    /// Given the workflow that publishes nightlies,
    /// when tauri-action builds them,
    /// then it passes the overlay, or the nightly would share the stable build's identifier
    /// and data folder.
    #[test]
    fn the_nightly_workflow_builds_with_the_overlay() {
        let args = tauri_action_args(&crate::workflow_yaml::workflow("nightly-tauri-action.yml"));

        assert_eq!(args.len(), 1, "{args:?}");
        assert!(args[0].contains(NIGHTLY_OVERLAY_ARG), "{}", args[0]);
    }

    /// Given a tauri-action step whose `--config` is only in a YAML comment,
    /// when its `args` are read,
    /// then the overlay is not among them: a commented-out flag never reaches tauri-action.
    #[test]
    fn a_commented_out_overlay_is_not_passed() {
        let workflow_yaml = r#"
jobs:
  publish:
    steps:
      - uses: tauri-apps/tauri-action@1deb371b0cd8bd54025b384f1cd735e725c4060f
        with:
          args: ${{ matrix.args }} # --config src-tauri/tauri.nightly.conf.json
"#;

        let args = tauri_action_args(workflow_yaml);

        assert_eq!(args.len(), 1, "{args:?}");
        assert!(!args[0].contains(NIGHTLY_OVERLAY_ARG), "{}", args[0]);
    }

    /// Given the workflow that publishes stable releases,
    /// when tauri-action builds them,
    /// then it never passes the nightly overlay.
    #[test]
    fn the_stable_workflow_builds_without_the_overlay() {
        let stable = crate::workflow_yaml::workflow("tauri-action.yml");

        assert!(!stable.contains("tauri.nightly.conf.json"));
    }

    /// Given the nightly build's identifier,
    /// when the backend asks which channel it is,
    /// then it is the nightly.
    #[test]
    fn the_nightly_identifier_is_the_nightly_channel() {
        assert_eq!(
            ReleaseChannel::from_identifier(NIGHTLY_IDENTIFIER),
            ReleaseChannel::Nightly
        );
    }

    /// Given the stable build's identifier, or any other (a contributor's own build),
    /// when the backend asks which channel it is,
    /// then it is stable, so nothing nightly-only (the copy offer) runs by accident.
    #[test]
    fn any_other_identifier_is_the_stable_channel() {
        assert_eq!(
            ReleaseChannel::from_identifier(STABLE_IDENTIFIER),
            ReleaseChannel::Stable
        );
        assert_eq!(
            ReleaseChannel::from_identifier("org.example.my-fork"),
            ReleaseChannel::Stable
        );
    }

    /// Given each channel
    /// When the save copy asks which data folder it uses
    /// Then the stable build's is the stable identifier and the nightly's the nightly one: the
    ///      folder each build reads the other's saves from.
    #[test]
    fn each_channel_knows_its_identifier() {
        assert_eq!(ReleaseChannel::Stable.identifier(), STABLE_IDENTIFIER);
        assert_eq!(ReleaseChannel::Nightly.identifier(), NIGHTLY_IDENTIFIER);
    }
}
