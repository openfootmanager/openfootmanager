//! The command tables in `docs/ARCHITECTURE.md` name exactly the commands the app registers (#596).
//!
//! The tables are written by hand, so nothing else notices when a command is added, renamed or
//! removed: they documented 94 of 190 commands, and one (`choose_team`) that no longer existed.
//! A row's parameters and description are still prose; what this holds true is the set of names,
//! and that each table is one GitHub renders as a table.

use std::collections::BTreeSet;
use std::path::Path;

/// The commands a `tauri::generate_handler!` list in `lib_source` registers, by their own names.
/// An entry may carry an attribute (`#[cfg(feature = "mcp")]`) or a comment; neither is a command,
/// and an attribute's `]` does not close the list.
fn registered_in(lib_source: &str) -> Vec<String> {
    let Some((_, after)) = lib_source.split_once("tauri::generate_handler![") else {
        return Vec::new();
    };
    let mut entries = String::new();
    // Brackets opened inside the list, by an attribute; the list ends at a `]` with none open.
    let mut open_brackets = 0_usize;
    'list: for line in after.lines() {
        let code = line.split_once("//").map_or(line, |(code, _)| code);
        for character in code.chars() {
            match character {
                '[' => open_brackets += 1,
                ']' if open_brackets == 0 => break 'list,
                ']' => open_brackets -= 1,
                '#' => {}
                _ if open_brackets == 0 => entries.push(character),
                _ => {}
            }
        }
        entries.push('\n');
    }
    entries
        .split(',')
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(|path| path.rsplit("::").next().unwrap_or(path).to_string())
        .collect()
}

/// The lines under each `### … Commands` heading of `architecture`, with the heading they sit under.
fn command_section_lines(architecture: &str) -> Vec<(&str, &str)> {
    let mut heading = None;
    let mut lines = Vec::new();
    for line in architecture.lines() {
        if line.starts_with('#') {
            heading = (line.starts_with("### ") && line.contains("Commands")).then_some(line);
            continue;
        }
        if let Some(heading) = heading {
            lines.push((heading, line));
        }
    }
    lines
}

/// The commands the command tables of `architecture` name: a row's first cell, when it is one
/// backticked name.
fn documented_in(architecture: &str) -> Vec<String> {
    command_section_lines(architecture)
        .into_iter()
        .filter_map(|(_, line)| line.strip_prefix("| `"))
        .filter_map(|first_cell| {
            let (name, rest) = first_cell.split_once('`')?;
            rest.trim_start().starts_with('|').then(|| name.to_string())
        })
        .collect()
}

/// Whether `line` is a Markdown table's delimiter row, such as `|---|:--:|`.
fn is_delimiter_row(line: &str) -> bool {
    let cells: Vec<&str> = line.trim().trim_matches('|').split('|').collect();
    line.trim_start().starts_with('|')
        && cells.iter().all(|cell| {
            let cell = cell.trim();
            !cell.is_empty() && cell.contains('-') && cell.chars().all(|c| c == '-' || c == ':')
        })
}

/// The headings of command sections whose table does not have its delimiter row straight under
/// its header row. Without it GitHub renders the rows as one paragraph of text.
fn tables_without_a_delimiter_under_the_header(architecture: &str) -> Vec<String> {
    let lines = command_section_lines(architecture);
    let mut broken = Vec::new();
    for (index, (heading, line)) in lines.iter().enumerate() {
        let starts_a_table = line.starts_with('|')
            && (index == 0
                || !lines[index - 1].1.starts_with('|')
                || lines[index - 1].0 != *heading);
        if !starts_a_table {
            continue;
        }
        let next = lines
            .get(index + 1)
            .filter(|(next_heading, _)| next_heading == heading);
        if !next.is_some_and(|(_, next)| is_delimiter_row(next)) {
            broken.push(heading.to_string());
        }
    }
    broken
}

fn read(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn registered_commands() -> BTreeSet<String> {
    let registered: BTreeSet<String> = registered_in(&read("src/lib.rs")).into_iter().collect();
    assert!(
        !registered.is_empty(),
        "no command read from lib.rs's tauri::generate_handler! list"
    );
    registered
}

fn documented_commands() -> Vec<String> {
    let documented = documented_in(&read("../docs/ARCHITECTURE.md"));
    assert!(
        !documented.is_empty(),
        "no command read from the command tables in docs/ARCHITECTURE.md"
    );
    documented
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

/// Given the architecture document, when each command section's table is read, then its delimiter
/// row sits straight under its header row, so GitHub renders it as a table.
#[test]
fn every_command_table_renders_as_a_table() {
    let broken = tables_without_a_delimiter_under_the_header(&read("../docs/ARCHITECTURE.md"));

    assert!(
        broken.is_empty(),
        "these sections' tables need their |---| row straight under the header: {broken:?}"
    );
}

/// Given a handler list with a `#[cfg(...)]` on one entry and a comment on another, when it is
/// read, then every command is found: an attribute's `]` does not end the list early.
#[test]
fn the_handler_reader_reads_past_attributes_and_comments() {
    let lib = r#"
        .invoke_handler(tauri::generate_handler![
            first_command,
            #[cfg(any(feature = "mcp", debug_assertions))]
            commands::mcp::second_command,
            // a comment, with a comma
            third_command
        ])
    "#;

    assert_eq!(
        registered_in(lib),
        vec!["first_command", "second_command", "third_command"]
    );
}

/// Given text with no handler list, when it is read, then no command is found, so the tests above
/// refuse it rather than passing on two empty lists.
#[test]
fn the_handler_reader_finds_nothing_without_a_list() {
    assert!(registered_in("fn main() {}").is_empty());
}

/// Given a document with command rows in and out of command sections, when it is read, then only
/// rows under a `### … Commands` heading count, and a row whose first cell is more than a name
/// is no command.
#[test]
fn the_document_reader_reads_only_command_tables() {
    let architecture = "\
## Overview
| `not_a_command` | outside any command section |
### Match Commands
| Command | Parameters |
|---------|------------|
| `play_match` | fixture_id |
| `two` words | not one name |
### Other Notes
| `also_not` | x |
";

    assert_eq!(documented_in(architecture), vec!["play_match"]);
}

/// Given command tables with the delimiter row in place and out of place, when they are checked,
/// then only the table whose rows sit above the delimiter is named.
#[test]
fn a_table_with_rows_above_its_delimiter_is_named() {
    let architecture = "\
### Match Commands
| Command | Parameters |
|---------|------------|
| `play_match` | fixture_id |
### Team Commands
| Command | Parameters |
| `pick_team` | ids |
|---------|------------|
| `drop_player` | id |
";

    assert_eq!(
        tables_without_a_delimiter_under_the_header(architecture),
        vec!["### Team Commands"]
    );
}
