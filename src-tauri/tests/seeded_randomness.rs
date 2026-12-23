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
//! rand's entropy entry points, so a new `rand::rng()` cannot land quietly. These tests keep that
//! ban in place, since deleting a line of configuration fails nothing else.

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
];

fn clippy_config() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("clippy.toml");
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The paths `disallowed-methods` names, read from each `path = "…"` entry.
fn disallowed_paths(config: &str) -> Vec<String> {
    let Some((_, list)) = config.split_once("disallowed-methods") else {
        return Vec::new();
    };
    let list = list.split_once(']').map_or(list, |(entries, _)| entries);
    // Split on the key and its opening quote, not the bare word: a reason may say "path".
    list.split("path = \"")
        .skip(1)
        .filter_map(|entry| entry.split('"').next())
        .map(str::to_string)
        .collect()
}

/// Given the workspace's clippy configuration, when its disallowed methods are read, then every
/// one of rand's entropy entry points is among them.
#[test]
fn every_entropy_entry_point_is_disallowed() {
    let disallowed = disallowed_paths(&clippy_config());

    let allowed: Vec<_> = ENTROPY_ENTRY_POINTS
        .iter()
        .filter(|path| !disallowed.iter().any(|banned| banned == *path))
        .collect();

    assert!(
        allowed.is_empty(),
        "src-tauri/clippy.toml must list these under disallowed-methods: {allowed:?}"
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

    assert_eq!(disallowed_paths(config), vec!["rand::rng".to_string()]);
    assert!(disallowed_paths("").is_empty());
}
