//! The game reaches the network only through the online gate (#583, slice B).
//!
//! `application::online::ensure_online` hands out the permit, and the one HTTP client
//! (`report::http::UreqTransport::gated`) asks for it, so code that skips the gate does not
//! compile. What the compiler cannot see is a second way out: another HTTP client crate, or `ureq`
//! used somewhere else. These tests keep both out of what ships. A new network feature (the
//! updater, say) goes through `ensure_online` and is added here on purpose.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// Crates that can open a connection on their own.
const NETWORK_CRATES: &[&str] = &[
    "ureq",
    "reqwest",
    "hyper",
    "hyper-util",
    "isahc",
    "attohttpc",
    "curl",
    "surf",
    "tauri-plugin-http",
    "tauri-plugin-updater",
    "tauri-plugin-websocket",
    "tungstenite",
    "tokio-tungstenite",
];

/// The network crates each shipped manifest may declare: only the app's. `ureq` is the gated
/// client. `tauri-plugin-updater` (#583) can reach the network only when called: the webview has
/// no permission to call it (`updater.rs` tests that), and only `src/updater.rs` names the crate
/// (`only_the_updater_module_uses_the_updater`). This build makes no check yet; the checks that
/// come next (slice D) live there and take an `OnlinePermit`.
const ALLOWED: &[(&str, &str)] = &[
    ("Cargo.toml", "ureq"),
    ("Cargo.toml", "tauri-plugin-updater"),
];

/// The manifests of what ships: the app and the crates it links. `mcp-e2e` (a test client),
/// `sim-bench`, `season-harness` and `ofm-cli` do not ship in the game.
const SHIPPED_MANIFESTS: &[&str] = &[
    "Cargo.toml",
    "crates/domain/Cargo.toml",
    "crates/engine/Cargo.toml",
    "crates/ofm_core/Cargo.toml",
    "crates/db/Cargo.toml",
    "crates/mcp-results/Cargo.toml",
];

fn manifest_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The crate names a manifest on disk declares under any non-dev dependency table: normal ones,
/// target-specific ones included. Read through `cargo metadata`, not a line match, for the reasons
/// `tests/architecture.rs` gives: a dotted `[dependencies.hyper]` table and a rename such as
/// `http_client = { package = "reqwest" }` both evade one. Cargo reports the real crate name.
fn shipped_dependencies_at(manifest: &Path) -> Vec<String> {
    // `CARGO`, the toolchain running these tests, rather than whichever `cargo` is first on PATH.
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| String::from("cargo"));
    let output = Command::new(cargo)
        .args([
            "metadata",
            "--no-deps",
            "--format-version",
            "1",
            "--manifest-path",
        ])
        .arg(manifest)
        .output()
        .expect("could not run `cargo metadata`");
    assert!(
        output.status.success(),
        "`cargo metadata` failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: Value =
        serde_json::from_slice(&output.stdout).expect("`cargo metadata` emitted invalid JSON");

    // A member's manifest reports the whole workspace; keep the package this manifest describes.
    let wanted = manifest.canonicalize().expect("manifest path resolves");
    let package = metadata["packages"]
        .as_array()
        .expect("`cargo metadata` output has a packages array")
        .iter()
        .find(|package| {
            package["manifest_path"]
                .as_str()
                .and_then(|path| Path::new(path).canonicalize().ok())
                .is_some_and(|path| path == wanted)
        })
        .expect("the manifest's own package is in the metadata");

    package["dependencies"]
        .as_array()
        .expect("package has a dependencies array")
        .iter()
        // null kind = a normal dependency; "dev" and "build" do not ship in the game.
        .filter(|dependency| dependency["kind"].is_null())
        .filter_map(|dependency| dependency["name"].as_str().map(String::from))
        .collect()
}

/// A source file's path below the app's folder, spelled the same on every platform.
fn source_name(path: &Path, root: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
        // Backslashes on Windows; the check compares with forward slashes.
        .replace('\\', "/")
}

fn rust_files_under(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a source folder lists") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            rust_files_under(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
}

/// Given every manifest of what ships in the game
/// When their dependencies are read
/// Then the only crate that can open a connection is the app's `ureq`, the client the gate guards.
#[test]
fn only_the_gated_client_can_reach_the_network() {
    for manifest in SHIPPED_MANIFESTS {
        for dependency in shipped_dependencies_at(&manifest_dir().join(manifest)) {
            if NETWORK_CRATES.contains(&dependency.as_str()) {
                assert!(
                    ALLOWED.contains(&(manifest, dependency.as_str())),
                    "{manifest} declares {dependency}, which can reach the network without the \
                     online gate. Route it through application::online::ensure_online and add it \
                     to ALLOWED on purpose."
                );
            }
        }
    }
}

/// Given the app's sources
/// When they are searched for the HTTP client
/// Then only `report/http.rs` uses it, behind `UreqTransport::gated(&OnlinePermit, ..)`.
#[test]
fn only_the_gated_module_uses_the_http_client() {
    let mut files = Vec::new();
    rust_files_under(&manifest_dir().join("src"), &mut files);
    let users: Vec<String> = files
        .iter()
        .filter(|path| {
            std::fs::read_to_string(path)
                .expect("a source file reads")
                .contains("ureq::")
        })
        .map(|path| source_name(path, manifest_dir()))
        .collect();

    assert_eq!(users, vec!["src/report/http.rs".to_owned()]);
}

/// Given the app's sources
/// When they are searched for the updater plugin
/// Then only `updater.rs` names it, so a check for updates cannot start anywhere the online gate
///      is not asked first.
#[test]
fn only_the_updater_module_uses_the_updater() {
    let mut files = Vec::new();
    rust_files_under(&manifest_dir().join("src"), &mut files);
    let users: Vec<String> = files
        .iter()
        .filter(|path| {
            let source = std::fs::read_to_string(path).expect("a source file reads");
            source.contains("tauri_plugin_updater") || source.contains("UpdaterExt")
        })
        .map(|path| source_name(path, manifest_dir()))
        .collect();

    assert_eq!(users, vec!["src/updater.rs".to_owned()]);
}

/// A throwaway crate holding `manifest`, so the reader is tested on a real manifest file.
fn fixture_crate(name: &str, manifest: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ofm-online-gate-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).expect("fixture folder");
    std::fs::write(dir.join("src/lib.rs"), "").expect("fixture lib");
    let path = dir.join("Cargo.toml");
    std::fs::write(&path, manifest).expect("fixture manifest");
    path
}

fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names
}

const FIXTURE_PACKAGE: &str = r#"[package]
name = "fixture"
version = "0.0.0"
edition = "2021"

[workspace]
"#;

/// Given a manifest that slips a network crate into a target-specific table
/// When the reader reads it
/// Then it finds it, and does not count dev- or build-dependencies.
#[test]
fn the_manifest_reader_finds_a_target_specific_dependency() {
    let manifest = fixture_crate(
        "target",
        &format!(
            r#"{FIXTURE_PACKAGE}
[dependencies]
serde = "1"

[target.'cfg(windows)'.dependencies]
reqwest = {{ version = "0.13" }}

[dev-dependencies]
hyper = "1"

[build-dependencies]
curl = "0.4"
"#
        ),
    );

    assert_eq!(
        sorted(shipped_dependencies_at(&manifest)),
        vec!["reqwest", "serde"]
    );
}

/// Given a manifest that declares a network crate as a dotted table, `[dependencies.hyper]`
/// When the reader reads it
/// Then it finds `hyper`, which a line match on `dependencies]` misses.
#[test]
fn the_manifest_reader_finds_a_dotted_dependency_table() {
    let manifest = fixture_crate(
        "dotted",
        &format!(
            r#"{FIXTURE_PACKAGE}
[dependencies]
serde = "1"

[dependencies.hyper]
version = "1"
"#
        ),
    );

    assert_eq!(
        sorted(shipped_dependencies_at(&manifest)),
        vec!["hyper", "serde"]
    );
}

/// Given a manifest that renames a network crate, `http_client = { package = "reqwest" }`
/// When the reader reads it
/// Then it reports the crate, `reqwest`, not the alias the code imports it under.
#[test]
fn the_manifest_reader_sees_through_a_rename() {
    let manifest = fixture_crate(
        "rename",
        &format!(
            r#"{FIXTURE_PACKAGE}
[dependencies]
http_client = {{ package = "reqwest", version = "0.13" }}
"#
        ),
    );

    assert_eq!(shipped_dependencies_at(&manifest), vec!["reqwest"]);
}

/// Given a source file found on Windows, whose path is spelled with backslashes
/// When it is named for the check above
/// Then it reads `src/report/http.rs`, as on every other platform.
#[test]
fn a_source_path_is_named_with_forward_slashes() {
    let root = Path::new("app");
    let found = root.join("src\\report\\http.rs");

    assert_eq!(source_name(&found, root), "src/report/http.rs");
}
