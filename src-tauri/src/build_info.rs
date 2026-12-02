//! What this binary was built from, answerable without starting the app.
//!
//! `--build-revision` prints the version and the source revision and exits before the crash hook,
//! the graphics configuration, or Tauri and the toolkit are touched, so it works with no display.
//! The MCP server reports the same string from `initialize`.

/// The flag that asks for the version line.
const FLAG: &str = "--build-revision";

/// The package version, with the sources the binary was built from as semver build metadata
/// (`0.3.0+<revision>`), so a client can tell a stale binary from a current one. Without a
/// revision (git could not say when it was built) it is the bare version.
pub fn build_version() -> String {
    version_with(env!("CARGO_PKG_VERSION"), env!("OFM_BUILD_REVISION"))
}

fn version_with(package_version: &str, revision: &str) -> String {
    match revision {
        "" => package_version.to_string(),
        revision => format!("{package_version}+{revision}"),
    }
}

/// Who built this binary, from what and when, for anything sent beyond the machine: a bug report's
/// diagnostics, the crash record, the version header the hub stores (#1487).
///
/// Read at compile time from variables the release workflows set on the build step:
/// `OFM_CHANNEL` (`stable` or `nightly`), `OFM_BUILD_COMMIT` (the full commit) and
/// `OFM_BUILD_DATE` (`YYYYMMDD`, the nightly's date from `prepare-nightly`). A local build sets
/// none of them and is `dev` with no commit or date.
///
/// `channel` here is a label for people. Behaviour that differs by channel reads
/// `release_channel::ReleaseChannel`, which comes from the identifier the app runs with; this one
/// is needed where there is no app to ask (the panic hook) and has to say `dev` for a local build.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BuildIdentity {
    #[serde(default)]
    pub channel: String,
    /// The first seven characters of the commit, lower case.
    #[serde(default)]
    pub commit: Option<String>,
    /// `YYYYMMDD`.
    #[serde(default)]
    pub build_date: Option<String>,
    /// `0.3.0-nightly.20261130+abc1234` for a nightly, `0.4.0` for a stable release, built the
    /// same way the nightly workflow builds the release's version.
    #[serde(default)]
    pub display_version: String,
}

/// This binary's identity.
pub fn build_identity() -> BuildIdentity {
    identity_from(
        env!("CARGO_PKG_VERSION"),
        option_env!("OFM_CHANNEL"),
        option_env!("OFM_BUILD_COMMIT"),
        option_env!("OFM_BUILD_DATE"),
    )
}

fn identity_from(
    semver: &str,
    channel: Option<&str>,
    commit: Option<&str>,
    build_date: Option<&str>,
) -> BuildIdentity {
    let channel = channel
        .filter(|channel| !channel.is_empty())
        .unwrap_or("dev")
        .to_owned();
    let commit = commit.and_then(short_commit);
    let build_date = build_date
        .filter(|date| date.len() == 8 && date.bytes().all(|byte| byte.is_ascii_digit()))
        .map(str::to_owned);
    // The nightly workflow's `prepare-nightly` builds the release's version the same way:
    // `<semver>-nightly.<YYYYMMDD>+<commit7>`. A stable release is its bare semver.
    let display_version = if channel == "stable" {
        semver.to_owned()
    } else {
        let mut version = format!("{semver}-{channel}");
        if let Some(date) = &build_date {
            version.push('.');
            version.push_str(date);
        }
        if let Some(commit) = &commit {
            version.push('+');
            version.push_str(commit);
        }
        version
    };
    BuildIdentity {
        channel,
        commit,
        build_date,
        display_version,
    }
}

/// The first seven characters of a commit, lower case; `None` for anything that is not one. Never
/// panics: slicing goes through `get`, which refuses a cut inside a character.
fn short_commit(commit: &str) -> Option<String> {
    let short = commit.get(..7)?;
    commit
        .bytes()
        .all(|byte| byte.is_ascii_hexdigit())
        .then(|| short.to_ascii_lowercase())
}

/// Whether the process was asked for its build version instead of being started.
///
/// Takes the raw arguments: this runs before the crash hook, and `std::env::args()` panics on an
/// argument that is not valid Unicode (a path on Linux can be any bytes), which would abort the
/// launch with no crash report and no log.
pub fn requested<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    args.into_iter()
        .any(|arg| arg.as_ref() == std::ffi::OsStr::new(FLAG))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given a package version and a source revision
    /// When the version line is built
    /// Then the revision is semver build metadata, and a missing one leaves the bare version.
    #[test]
    fn the_version_line_carries_the_revision_as_build_metadata() {
        assert_eq!(version_with("0.3.0", "abc123def456"), "0.3.0+abc123def456");
        assert_eq!(version_with("0.3.0", ""), "0.3.0");
    }

    /// Given the arguments of a launch
    /// When they are searched for the flag
    /// Then only the exact flag asks for the version; a normal launch and similar flags do not.
    #[test]
    fn only_the_exact_flag_asks_for_the_version_line() {
        assert!(requested(["--build-revision"]));
        assert!(requested(["--mcp-port", "3001", "--build-revision"]));
        assert!(!requested(["--mcp-port", "3001"]));
        assert!(!requested(["--build-revision-please"]));
        assert!(!requested(Vec::<String>::new()));
    }

    /// Given a launch with an argument that is not valid Unicode (a path of arbitrary bytes)
    /// When the arguments are searched for the flag
    /// Then the search neither panics nor mistakes it for the flag, and still finds the flag next
    ///      to it.
    #[cfg(unix)]
    #[test]
    fn an_argument_that_is_not_unicode_is_not_the_flag_and_does_not_panic() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let not_unicode = OsString::from_vec(vec![0xff, 0xfe]);

        assert!(!requested([not_unicode.clone()]));
        assert!(requested([not_unicode, OsString::from("--build-revision")]));
    }

    const COMMIT: &str = "ABC1234def5678901234567890123456789abcde";

    /// Given the variables the nightly workflow sets on its build step
    /// When the build identity is read from them
    /// Then it is the nightly channel, the short commit and the date, and the display version is
    ///      the one the release carries.
    #[test]
    fn a_nightly_build_names_its_channel_commit_and_date() {
        let identity = identity_from("0.3.0", Some("nightly"), Some(COMMIT), Some("20261130"));

        assert_eq!(identity.channel, "nightly");
        assert_eq!(identity.commit.as_deref(), Some("abc1234"));
        assert_eq!(identity.build_date.as_deref(), Some("20261130"));
        assert_eq!(identity.display_version, "0.3.0-nightly.20261130+abc1234");
    }

    /// Given the variables the stable release workflow sets
    /// When the build identity is read from them
    /// Then the display version is the bare semver, and the commit and date are still known.
    #[test]
    fn a_stable_build_shows_its_bare_version_and_keeps_its_commit() {
        let identity = identity_from("0.4.0", Some("stable"), Some(COMMIT), Some("20261201"));

        assert_eq!(identity.channel, "stable");
        assert_eq!(identity.display_version, "0.4.0");
        assert_eq!(identity.commit.as_deref(), Some("abc1234"));
        assert_eq!(identity.build_date.as_deref(), Some("20261201"));
    }

    /// Given a local build, where no workflow set anything (or set it empty)
    /// When the build identity is read
    /// Then it is a dev build with no commit or date, and says so in its display version.
    #[test]
    fn a_local_build_is_dev_with_no_commit_or_date() {
        for (channel, commit, date) in [(None, None, None), (Some(""), Some(""), Some(""))] {
            let identity = identity_from("0.3.0", channel, commit, date);

            assert_eq!(identity.channel, "dev");
            assert_eq!(identity.commit, None);
            assert_eq!(identity.build_date, None);
            assert_eq!(identity.display_version, "0.3.0-dev");
        }
    }

    /// Given a commit or date that is not one (too short, not hex, not eight digits)
    /// When the build identity is read
    /// Then that part is unknown rather than garbage, and nothing panics: the crash record is
    ///      written from inside the panic hook.
    #[test]
    fn a_malformed_commit_or_date_is_unknown() {
        for (commit, date) in [
            ("abc", "2026-11-30"),
            ("not-a-sha!", "2026113"),
            ("é1234567", "202611301"),
        ] {
            let identity = identity_from("0.3.0", Some("nightly"), Some(commit), Some(date));

            assert_eq!(identity.commit, None, "{commit}");
            assert_eq!(identity.build_date, None, "{date}");
            assert_eq!(identity.display_version, "0.3.0-nightly");
        }
    }

    /// Given the workflow that publishes nightlies
    /// When tauri-action builds them
    /// Then its build step is told the channel, the commit and the nightly's date, the same date
    ///      prepare-nightly puts in the release's version, so the binary and the release agree.
    #[test]
    fn the_nightly_workflow_hands_the_build_its_identity() {
        use crate::workflow_yaml::{step_env, tauri_action_steps, workflow};
        let steps = tauri_action_steps(&workflow("nightly-tauri-action.yml"));

        assert_eq!(steps.len(), 1);
        assert_eq!(
            step_env(&steps[0], "OFM_CHANNEL").as_deref(),
            Some("nightly")
        );
        assert_eq!(
            step_env(&steps[0], "OFM_BUILD_COMMIT").as_deref(),
            Some("${{ github.sha }}")
        );
        assert_eq!(
            step_env(&steps[0], "OFM_BUILD_DATE").as_deref(),
            Some("${{ needs.prepare-nightly.outputs.build_date }}")
        );
    }

    /// Given the workflow that publishes stable releases
    /// When tauri-action builds them
    /// Then its build step is told the stable channel, the commit and a build date.
    #[test]
    fn the_stable_workflow_hands_the_build_its_identity() {
        use crate::workflow_yaml::{step_env, tauri_action_steps, workflow};
        let steps = tauri_action_steps(&workflow("tauri-action.yml"));

        assert_eq!(steps.len(), 1);
        assert_eq!(
            step_env(&steps[0], "OFM_CHANNEL").as_deref(),
            Some("stable")
        );
        assert_eq!(
            step_env(&steps[0], "OFM_BUILD_COMMIT").as_deref(),
            Some("${{ github.sha }}")
        );
        assert!(step_env(&steps[0], "OFM_BUILD_DATE").is_some_and(|date| !date.is_empty()));
    }

    /// Given the binary under test
    /// When it names its own version
    /// Then the line starts with the package version, which the harness reads back.
    #[test]
    fn the_binary_names_its_own_version() {
        assert!(build_version().starts_with(env!("CARGO_PKG_VERSION")));
    }
}
