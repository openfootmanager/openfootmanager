//! Randomness in the game comes from a seed that is kept (#597).
//!
//! The rule, in three parts:
//! - the day path draws only from a stream derived from the game's seed (`Game::rng_for`,
//!   `Game::rng_today`), so a save replays;
//! - a world or a game starts from one seed, drawn by `ofm_core::seed::fresh_seed` and kept on it;
//! - nothing draws an anonymous stream from the operating system, because nothing could replay
//!   what it chose.
//!
//! `clippy.toml` enforces the third part: `clippy::disallowed_methods` fails the build on each of
//! rand's and getrandom's entropy entry points, and `clippy::disallowed_types` on the types of
//! the generators that draw from the operating system, so a new `rand::rng()` or
//! `ThreadRng::default()` cannot land quietly. The type ban covers a type where it is written:
//! `SysRng`, a unit struct, passed only as a value (`&mut SysRng`) gets through. These tests
//! keep that ban in place, since deleting a line of configuration fails nothing else.

use std::path::Path;

/// rand's functions that draw from the operating system rather than from a seed the caller holds.
const ENTROPY_ENTRY_POINTS: &[&str] = &[
    "rand::rng",
    "rand::random",
    "rand::random_iter",
    "rand::random_range",
    "rand::random_bool",
    "rand::random_ratio",
    "rand::fill",
    "rand::make_rng",
    // Not a dependency of any workspace crate today; adding one would otherwise open a quiet route.
    "getrandom::fill",
    "getrandom::fill_uninit",
    "getrandom::u32",
    "getrandom::u64",
    "getrandom::getrandom",
    "getrandom::getrandom_uninit",
];

/// The types of rand's generators that draw from the operating system. Banned where the type is
/// written (`ThreadRng::default()`, a `SysRng` in a signature); `SysRng` passed only as a value
/// is not caught by clippy.
const ENTROPY_GENERATORS: &[&str] = &["rand::rngs::ThreadRng", "rand::rngs::SysRng"];

fn clippy_config() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("clippy.toml");
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The paths a `disallowed-*` list names. The configuration is parsed as TOML, as clippy reads it,
/// so a commented-out entry bans nothing here either. Clippy accepts an entry as a bare path or as
/// a table with a `path`.
fn disallowed_paths(config: &str, list_key: &str) -> Vec<String> {
    let config: toml::Table = config
        .parse()
        .unwrap_or_else(|error| panic!("clippy.toml is not valid TOML: {error}"));
    let Some(list) = config.get(list_key) else {
        return Vec::new();
    };
    let entries = list
        .as_array()
        .unwrap_or_else(|| panic!("{list_key} is not a list"));
    entries
        .iter()
        .map(|entry| match entry {
            toml::Value::String(path) => path.clone(),
            toml::Value::Table(fields) => fields
                .get("path")
                .and_then(toml::Value::as_str)
                .unwrap_or_else(|| panic!("a {list_key} entry has no path: {entry}"))
                .to_string(),
            other => panic!("a {list_key} entry is neither a path nor a table: {other}"),
        })
        .collect()
}

/// The paths of `wanted` that the configuration's `list_key` list does not name.
fn not_banned(config: &str, list_key: &str, wanted: &[&str]) -> Vec<String> {
    let disallowed = disallowed_paths(config, list_key);
    wanted
        .iter()
        .filter(|path| !disallowed.iter().any(|banned| banned == *path))
        .map(|path| path.to_string())
        .collect()
}

/// Given the workspace's clippy configuration, when its disallowed methods are read, then every
/// one of rand's and getrandom's entropy entry points is among them.
#[test]
fn every_entropy_entry_point_is_disallowed() {
    let allowed = not_banned(&clippy_config(), "disallowed-methods", ENTROPY_ENTRY_POINTS);

    assert!(
        allowed.is_empty(),
        "src-tauri/clippy.toml must list these under disallowed-methods: {allowed:?}"
    );
}

/// Given the workspace's clippy configuration, when its disallowed types are read, then each of
/// rand's operating-system generators is among them, so `ThreadRng::default()` is caught too.
#[test]
fn every_entropy_generator_is_disallowed() {
    let allowed = not_banned(&clippy_config(), "disallowed-types", ENTROPY_GENERATORS);

    assert!(
        allowed.is_empty(),
        "src-tauri/clippy.toml must list these under disallowed-types: {allowed:?}"
    );
}

/// Given the reader of the ban, when it reads a configuration that names one path, then it finds
/// that path and no other — so the test above cannot pass by reading nothing.
#[test]
fn the_ban_reader_finds_what_a_configuration_names() {
    let config = r#"
disallowed-methods = [
    { path = "rand::rng", reason = "nothing replays the path it took" },
]
other-setting = ["not.a.path"]
"#;

    assert_eq!(
        disallowed_paths(config, "disallowed-methods"),
        vec!["rand::rng".to_string()]
    );
    assert!(disallowed_paths("", "disallowed-methods").is_empty());
}

/// Given a configuration whose list holds a ban that is commented out, when the ban is read,
/// then only the live entry counts: a `#` line bans nothing, so it must not satisfy the test.
#[test]
fn a_commented_out_ban_is_not_read_as_one() {
    let config = r#"
disallowed-methods = [
    { path = "rand::rng", reason = "nothing replays the path it took" },
    # { path = "rand::random", reason = "switched off" },
]
"#;

    assert_eq!(
        disallowed_paths(config, "disallowed-methods"),
        vec!["rand::rng".to_string()]
    );
}

/// Given a configuration with both lists, when each is read, then each gives only its own paths.
#[test]
fn the_ban_reader_tells_types_from_methods() {
    let config = r#"
disallowed-methods = [{ path = "rand::rng", reason = "a stream" }]
disallowed-types = [{ path = "rand::rngs::ThreadRng", reason = "a generator" }]
"#;

    assert_eq!(
        disallowed_paths(config, "disallowed-methods"),
        vec!["rand::rng".to_string()]
    );
    assert_eq!(
        disallowed_paths(config, "disallowed-types"),
        vec!["rand::rngs::ThreadRng".to_string()]
    );
}
