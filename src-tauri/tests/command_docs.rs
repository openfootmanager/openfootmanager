//! The command tables in `docs/ARCHITECTURE.md` name exactly the commands the app registers (#596).
//!
//! The tables are written by hand, so nothing else notices when a command is added, renamed or
//! removed: they documented 94 of 190 commands, and one (`choose_team`) that no longer existed.
//! A row's parameters and description are still prose; what this holds true is the set of names.

use std::collections::BTreeSet;
use std::path::Path;

/// The commands `src-tauri/src/lib.rs` hands to `tauri::generate_handler!`, by their own names.
fn registered_commands() -> BTreeSet<String> {
    let lib = read("src/lib.rs");
    let (_, after) = lib
        .split_once("tauri::generate_handler![")
        .expect("lib.rs registers its commands with tauri::generate_handler!");
    let (list, _) = after
        .split_once(']')
        .expect("the generate_handler! list ends");
    list.split(',')
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(|path| path.rsplit("::").next().unwrap_or(path).to_string())
        .collect()
}

/// The commands the tables under each `### … Commands` heading of ARCHITECTURE.md name: a row's
/// first cell, when it is one backticked name.
fn documented_commands() -> Vec<String> {
    let architecture = read("../docs/ARCHITECTURE.md");
    let mut in_commands = false;
    let mut names = Vec::new();
    for line in architecture.lines() {
        if line.starts_with('#') {
            in_commands = line.starts_with("### ") && line.contains("Commands");
            continue;
        }
        if !in_commands {
            continue;
        }
        let Some(first_cell) = line.strip_prefix("| `") else {
            continue;
        };
        if let Some((name, rest)) = first_cell.split_once('`') {
            if rest.trim_start().starts_with('|') {
                names.push(name.to_string());
            }
        }
    }
    names
}

fn read(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Given the commands the app registers, when the architecture document's command tables are
/// read, then every registered command has a row.
#[test]
fn every_registered_command_is_documented() {
    let documented: BTreeSet<String> = documented_commands().into_iter().collect();

    let undocumented: Vec<_> = registered_commands()
        .into_iter()
        .filter(|name| !documented.contains(name))
        .collect();

    assert!(
        undocumented.is_empty(),
        "registered but missing from the command tables in docs/ARCHITECTURE.md: {undocumented:?}"
    );
}

/// Given the architecture document's command tables, when each row's command is looked up among
/// those the app registers, then every row names a command that exists.
#[test]
fn every_documented_command_is_registered() {
    let registered = registered_commands();

    let unknown: Vec<_> = documented_commands()
        .into_iter()
        .filter(|name| !registered.contains(name))
        .collect();

    assert!(
        unknown.is_empty(),
        "documented in docs/ARCHITECTURE.md but not registered in lib.rs: {unknown:?}"
    );
}

/// Given the architecture document's command tables, when their rows are counted by command, then
/// no command has two rows that could say different things.
#[test]
fn no_command_is_documented_twice() {
    let mut seen = BTreeSet::new();

    let twice: Vec<_> = documented_commands()
        .into_iter()
        .filter(|name| !seen.insert(name.clone()))
        .collect();

    assert!(twice.is_empty(), "documented more than once: {twice:?}");
}
