//! What `ofm-cli` prints and exits with, read from the real binary: stdout is the interface an
//! author sees, so it is tested where it is written (#1364).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ofm-cli-output-{}-{name}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

fn write(dir: &Path, rel: &str, body: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("dirs");
    std::fs::write(path, body).expect("written");
}

const BASE_MANIFEST: &str =
    r#"{"schema":"world","id":"base","name":"Base","version":"1.0.0","license":"CC0-1.0"}"#;
const PATCH_MANIFEST: &str = r#"{"schema":"world","id":"patchy","name":"Patchy","version":"1.0.0","license":"CC0-1.0","packageType":"patch"}"#;

/// A database package defining one club, "base-fc", and a second so a world could be built.
fn base_database(name: &str) -> PathBuf {
    let dir = scratch(name);
    write(&dir, "package.json", BASE_MANIFEST);
    write(
        &dir,
        "country.json",
        r#"{"schema":"country","id":"ENG","name":"England"}"#,
    );
    write(
        &dir,
        "teams/teams.json",
        r##"{"schema":"team","items":[{"id":"base-fc","name":"Base FC","city":"Base","country":"ENG","colors":{"primary":"#000000","secondary":"#ffffff"}}]}"##,
    );
    dir
}

/// A patch signing one player for `club`.
fn patch_signing_for(name: &str, club: &str) -> PathBuf {
    let dir = scratch(name);
    write(&dir, "package.json", PATCH_MANIFEST);
    write(
        &dir,
        "players/players.json",
        &format!(
            r#"{{"schema":"player","items":[{{"id":"p1","name":"P One","club":"{club}","nationality":"ENG","position":"Striker","overall":70}}]}}"#
        ),
    );
    dir
}

fn ofm_cli(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ofm-cli"))
        .args(args)
        // The words are what is read, not the colour codes round them.
        .env("NO_COLOR", "1")
        .env("CLICOLOR", "0")
        .output()
        .expect("the CLI runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

// The archive and the project must be cleaned up together, including on assertion failure.
struct PackWorkspace(PathBuf);

impl PackWorkspace {
    fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir().join(format!("ofm-pack-{}-{id}", std::process::id()));
            match std::fs::create_dir(&root) {
                Ok(()) => return Self(root),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create package directory: {e}"),
            }
        }
    }

    fn project(&self) -> PathBuf {
        let project = self.0.join("project");
        write(&project, "package.json", BASE_MANIFEST);
        project
    }
}

impl Drop for PackWorkspace {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).expect("clean up temporary package");
    }
}

/// Given two concurrent fixtures, when one is dropped, then only its own files disappear.
#[test]
fn temporary_packages_own_separate_directories() {
    let first = PackWorkspace::new();
    let other = PackWorkspace::new();
    let project = first.project();
    let retained = other.project();
    drop(first);
    assert!(!project.parent().unwrap().exists());
    assert!(retained.join("package.json").is_file());
}

fn pack_from(cwd: &Path, dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ofm-cli"))
        .current_dir(cwd)
        .arg("pack")
        .arg(dir)
        .output()
        .unwrap()
}

/// Given an existing sibling archive, when packing dot from inside the project,
/// then it is replaced, its full path is printed and it cannot include itself.
#[test]
fn packing_dot_writes_beside_the_project_without_including_itself() {
    let temp = PackWorkspace::new();
    let project = temp.project();
    let archive = project.with_file_name("base.ofm");
    std::fs::write(&archive, b"previous").unwrap();
    let result = pack_from(&project, Path::new("."));
    assert!(result.status.success(), "{result:?}");
    let printed = stdout(&result);
    assert!(!printed.contains(r"\\?\"));
    let (_, packed) = printed.split_once("Packed ").unwrap();
    let path = Path::new(packed.rsplit_once(" (").unwrap().0);
    assert!(path.is_absolute());
    assert_eq!(
        path.canonicalize().unwrap(),
        archive.canonicalize().unwrap()
    );
    assert!(!project.join("base.ofm").exists());
    let extracted = project.with_file_name("extracted");
    ofm_core::generator::extract_ofm_to_dir(&archive, &extracted).unwrap();
    assert!(extracted.join("package.json").is_file());
    assert_eq!(std::fs::read_dir(extracted).unwrap().count(), 1);
}

/// Given a manifestless project, when packing .. from a subdirectory,
/// then the real directory name supplies the sibling archive name.
#[test]
fn packing_the_parent_uses_the_project_directory_name_without_a_manifest() {
    let temp = PackWorkspace::new();
    let project = temp.0.join("league");
    write(
        &project,
        "clubs/country.json",
        r#"{"schema":"country","id":"ENG","name":"England"}"#,
    );
    let result = pack_from(&project.join("clubs"), Path::new(".."));
    assert!(result.status.success(), "{result:?}");
    assert!(project.with_file_name("league.ofm").is_file());
}

/// Given an absolute source, when packing from a descendant,
/// then the output goes beside the source.
#[test]
fn packing_an_absolute_path_from_below_writes_beside_the_project() {
    let temp = PackWorkspace::new();
    let project = temp.project();
    let child = project.join("assets");
    std::fs::create_dir(&child).unwrap();
    let result = pack_from(&child, &project);
    assert!(result.status.success(), "{result:?}");
    assert!(project.with_file_name("base.ofm").is_file());
}

/// Given a source alias elsewhere, when packing through the link from the project,
/// then the default follows the real source to its parent.
#[cfg(unix)]
#[test]
fn packing_a_symlink_uses_the_real_parent() {
    let temp = PackWorkspace::new();
    let project = temp.project();
    let alias = temp.0.join("links/link");
    std::fs::create_dir(temp.0.join("links")).unwrap();
    std::os::unix::fs::symlink(&project, &alias).unwrap();
    let result = pack_from(&project, &alias);
    assert!(result.status.success(), "{result:?}");
    assert!(project.with_file_name("base.ofm").is_file());
}

/// Given a separate working directory, when packing without an output,
/// then the archive still goes in the working directory.
#[test]
fn packing_from_outside_keeps_the_working_directory() {
    let temp = PackWorkspace::new();
    let project = temp.project();
    let cwd = temp.0.join("outside");
    std::fs::create_dir(&cwd).unwrap();
    let result = pack_from(&cwd, &project);
    assert!(result.status.success(), "{result:?}");
    assert!(cwd.join("base.ofm").is_file());
}

/// Given an unusable sibling destination, when packing dot, then the normal
/// write error reaches the author without a retry inside the project.
#[test]
fn a_failed_sibling_write_reports_the_export_error() {
    let temp = PackWorkspace::new();
    let project = temp.project();
    std::fs::create_dir(project.with_file_name("base.ofm")).unwrap();
    let result = pack_from(&project, Path::new("."));
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("be.error.worldSerializeFailed"));
    assert!(!project.join("base.ofm").exists());
}

/// Given an explicit path inside the project, when packing, then the refusal
/// keeps its key and explains how to choose a safe path.
#[test]
fn pack_explains_why_an_explicit_output_inside_the_project_is_refused() {
    let temp = PackWorkspace::new();
    let project = temp.project();
    let result = Command::new(env!("CARGO_BIN_EXE_ofm-cli"))
        .current_dir(&project)
        .args(["pack", ".", "--output", "base.ofm"])
        .output()
        .unwrap();
    assert!(!result.status.success());
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(error.contains("be.error.package.outputInsideSource"));
    assert!(error.contains("inside the package directory"));
    assert!(error.contains("--output") && error.contains("outside"));
    assert!(!project.join("base.ofm").exists());
    assert!(!project.with_file_name("base.ofm").exists());
}

fn pack(dir: &Path) -> Output {
    let archive = dir.with_extension("ofm");
    ofm_cli(&[
        "pack".as_ref(),
        dir.as_os_str(),
        "--output".as_ref(),
        archive.as_os_str(),
    ])
}

fn validate(path: &Path, bases: &[&Path]) -> Output {
    let mut args: Vec<&std::ffi::OsStr> = vec!["validate".as_ref(), path.as_os_str()];
    for base in bases {
        args.push("--base".as_ref());
        args.push(base.as_os_str());
    }
    ofm_cli(&args)
}

fn archive_of(dir: &Path) -> PathBuf {
    let archive = dir.with_extension("ofm");
    assert_eq!(pack(dir).status.code(), Some(0), "the package packs");
    archive
}

fn league(dir: &Path, id: &str, priority: u32, clubs: &[&str], target: Option<&str>) {
    use serde_json::json;
    let mut entry = json!({
        "schema":"competition", "id":id, "name":id, "type":"League", "scope":"Domestic",
        "countryId":"ENG", "priority":priority, "format":{"kind":"LeagueTable"},
        "participants":{"explicit":clubs}
    });
    if let Some(target) = target {
        entry["berths"] =
            json!([{"target":target,"rule":{"kind":"positionRange","from":1,"to":1}}]);
    }
    write(dir, &format!("{id}.json"), &entry.to_string());
}

fn league_base(name: &str) -> PathBuf {
    use serde_json::json;
    let dir = base_database(name);
    let clubs = ["p", "q", "a", "b", "c", "d"].map(|id| {
        json!({
            "id":id, "name":id, "city":"City", "country":"ENG",
            "colors":{"primary":"#000000","secondary":"#ffffff"}
        })
    });
    write(
        &dir,
        "clubs.json",
        &json!({"schema":"team","items":clubs}).to_string(),
    );
    dir
}

fn tied_feeder_patch(name: &str, closing: &[&str]) -> PathBuf {
    let dir = patch_signing_for(name, "base-fc");
    league(&dir, "opening", 0, &["p", "q"], None);
    league(&dir, "closing", 1, closing, None);
    league(&dir, "north", 2, &["a", "b"], Some("opening"));
    league(&dir, "south", 2, &["c", "d"], Some("closing"));
    dir
}

/// Given tied feeders to two halves listing the same base clubs in opposite orders,
/// when the patch is packed alone, then the declared lists establish a shared division.
#[test]
fn tied_feeders_to_two_halves_pack_without_the_base() {
    let patch = tied_feeder_patch("split-pack", &["q", "p"]);
    let result = pack(&patch);
    assert!(result.status.success(), "{}", stdout(&result));
    assert!(patch.with_extension("ofm").is_file());
}

/// Given tied feeders to a split division whose clubs come from the base,
/// when the patch is validated on that base, then the merge resolves every club.
#[test]
fn tied_feeders_to_two_halves_validate_on_the_base() {
    let base = league_base("split-base");
    let patch = tied_feeder_patch("split-validate", &["q", "p"]);
    let result = validate(&patch, &[&base]);
    assert!(result.status.success(), "{}", stdout(&result));
    assert!(!stdout(&result).contains("patchClubRefsUnverified"));
}

/// Given tied feeders to tables with different declared clubs,
/// when the patch is checked alone, then both feeders still need distinct priorities.
#[test]
fn unrelated_targets_do_not_excuse_a_tie_in_a_patch() {
    let patch = tied_feeder_patch("unrelated-patch", &["q", "r"]);
    let result = validate(&patch, &[]);
    assert!(!result.status.success());
    assert_eq!(stdout(&result).matches("duplicateTierPriority").count(), 2);
}

fn shared_club_database(name: &str) -> PathBuf {
    let dir = league_base(name);
    league(&dir, "top", 0, &["p", "q"], None);
    league(&dir, "other", 1, &["c", "d"], None);
    league(&dir, "north", 2, &["a", "b"], Some("top"));
    league(&dir, "south", 3, &["base-fc", "b"], Some("other"));
    dir
}

fn set_selector(dir: &Path, league: &str, selector: serde_json::Value) {
    let file = format!("{league}.json");
    let mut entry: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join(&file)).unwrap()).unwrap();
    entry["participants"] = serde_json::json!({"selector":selector});
    write(dir, &file, &entry.to_string());
}

fn select_two(dir: &Path, league: &str) {
    set_selector(
        dir,
        league,
        serde_json::json!({"kind":"topByReputation","country":"ENG","count":2}),
    );
}

fn patch_with_two_halves(name: &str) -> PathBuf {
    let patch = league_base(name);
    write(&patch, "package.json", PATCH_MANIFEST);
    league(&patch, "opening", 0, &["a", "b"], None);
    league(&patch, "closing", 1, &["b", "a"], None);
    league(&patch, "north", 2, &["p", "q"], Some("opening"));
    league(&patch, "south", 2, &["c", "d"], Some("closing"));
    patch
}

fn assert_both_feeder_errors(result: &Output) {
    let printed = stdout(result);
    assert!(!result.status.success(), "{printed}");
    let errors: Vec<_> = printed
        .lines()
        .filter(|line| line.contains("duplicateTierPriority"))
        .collect();
    assert_eq!(errors.len(), 2, "{printed}");
    for file in ["north.json", "south.json"] {
        assert!(errors.iter().any(|line| line.contains(file)), "{printed}");
    }
}

/// Given the opening table excludes the closing clubs, when checked without a base,
/// then the patch reports both tied feeders because the tables can never be halves.
#[test]
fn excluding_the_other_table_keeps_both_priority_errors_in_the_patch() {
    let patch = patch_with_two_halves("excluded-half");
    set_selector(
        &patch,
        "opening",
        serde_json::json!({
            "kind":"topByReputation","country":"ENG","count":2,"excludeCompetitions":["closing"]
        }),
    );
    assert_both_feeder_errors(&validate(&patch, &[]));
}

/// Given both tables select clubs and one excludes the other, when the patch
/// is checked, then the exclusion still rules out a shared division.
#[test]
fn an_exclusion_between_two_selectors_still_requires_distinct_priorities() {
    let patch = patch_with_two_halves("excluded-selector");
    select_two(&patch, "opening");
    set_selector(
        &patch,
        "closing",
        serde_json::json!({
            "kind":"topByReputation","country":"ENG","count":2,"excludeCompetitions":["opening"]
        }),
    );
    assert_both_feeder_errors(&validate(&patch, &[]));
}

/// Given the opening clubs come from a fixed list, when the patch is checked,
/// then extra clubs in a base cannot turn that table into the closing half.
#[test]
fn selecting_from_a_fixed_competition_cannot_hide_a_priority_conflict() {
    let patch = patch_with_two_halves("fixed-source");
    league(&patch, "qualifier", 3, &["base-fc", "a"], None);
    set_selector(
        &patch,
        "opening",
        serde_json::json!({
            "kind":"championsOf","sourceCompetition":"qualifier","count":2
        }),
    );
    assert_both_feeder_errors(&validate(&patch, &[]));
}

/// Given north takes its clubs from a ranked qualifier, when the base changes
/// that ranking, then the new qualifiers can feed the opening table.
#[test]
fn a_feeder_can_change_when_its_source_selects_from_the_base() {
    let patch = patch_with_two_halves("selected-source");
    league(&patch, "qualifier", 3, &["p", "q"], None);
    select_two(&patch, "qualifier");
    set_selector(
        &patch,
        "north",
        serde_json::json!({
            "kind":"championsOf","sourceCompetition":"qualifier","count":2
        }),
    );
    let base = stronger_clubs("new-qualifiers");
    let result = validate(&patch, &[&base]);
    assert!(result.status.success(), "{}", stdout(&result));
}

/// Given north initially selects the opening clubs, when stronger base clubs take
/// their places, then north and south can feed the same division at equal priority.
#[test]
fn a_base_can_turn_a_selected_feeders_internal_place_into_an_external_one() {
    let patch = patch_with_two_halves("selected-feeder");
    select_two(&patch, "north");
    let base = stronger_clubs("new-north");
    let result = validate(&patch, &[&base]);
    let printed = stdout(&result);
    assert!(result.status.success(), "{printed}");
}

/// Given north initially selects the opening clubs, when the base leaves those
/// rankings unchanged, then the merged check reports both tied leagues.
#[test]
fn a_base_that_leaves_the_place_internal_still_reports_both_priority_errors() {
    let patch = patch_with_two_halves("unchanged-feeder");
    select_two(&patch, "north");
    let base = scratch("unchanged-rankings");
    write(&base, "package.json", BASE_MANIFEST);
    assert_both_feeder_errors(&validate(&archive_of(&patch), &[&base]));
}

/// Given north selects the opening clubs, when the patch is the entire career world,
/// then its internal place cannot excuse either league's priority.
#[test]
fn starting_a_patch_alone_rechecks_the_selected_feeders_priority() {
    let patch = patch_with_two_halves("selected-feeder-alone");
    select_two(&patch, "north");
    let (world, errors) = ofm_core::generator::load_world_package_as_world(&patch);
    assert_eq!(world.meta.unwrap().package_type, "database");
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(
        errors
            .iter()
            .all(|error| error.code == "be.error.competitionDef.duplicateTierPriority"),
        "{errors:?}"
    );
}

fn selected_half_patch(name: &str, closing: &[&str]) -> PathBuf {
    let patch = tied_feeder_patch(name, closing);
    select_two(&patch, "opening");
    league(&patch, "north", 2, &["p", "q"], Some("opening"));
    patch
}

/// Given two tied feeders to three-club tables, when a third feeder targets a selector
/// capped at two clubs, then that selector cannot excuse the tie.
#[test]
fn a_selector_too_small_for_either_half_cannot_hide_a_priority_conflict() {
    let patch = tied_feeder_patch("separate-selector", &["p", "q", "r"]);
    league(&patch, "opening", 0, &["p", "q", "s"], None);
    league(&patch, "other", 3, &["x", "y"], None);
    select_two(&patch, "other");
    for (priority, conflicts) in [(4, 2), (2, 3)] {
        league(&patch, "east", priority, &["e", "f"], Some("other"));
        let result = validate(&patch, &[]);
        assert!(!result.status.success());
        assert_eq!(
            stdout(&result).matches("duplicateTierPriority").count(),
            conflicts
        );
    }
}

/// Given a feeder tied with an ordinary league, when a differently ranked feeder
/// names the other half, then both feeders leave the priority check on the base.
#[test]
fn feeders_on_different_levels_can_still_leave_an_ordinary_league_on_its_own() {
    let base = league_base("mixed-level-base");
    let patch = selected_half_patch("mixed-level-feeders", &["b", "a"]);
    league(&patch, "south", 3, &["c", "d"], Some("closing"));
    league(&patch, "ordinary", 2, &["base-fc", "a"], None);
    let result = validate(&patch, &[&base]);
    assert!(result.status.success(), "{}", stdout(&result));
    assert!(!stdout(&result).contains("patchClubRefsUnverified"));
}

/// Given the opening table selects its clubs from the base, when the patch is packed,
/// then the unknown membership does not turn the feeders' tie into an error.
#[test]
fn a_patch_can_pack_before_its_selector_knows_the_base_clubs() {
    let patch = selected_half_patch("selected-pack", &["b", "a"]);
    let result = pack(&patch);
    assert!(result.status.success(), "{}", stdout(&result));
}

/// Given the two highest ranked base clubs also play the closing table,
/// when the patch is checked on the base, then the tied feeders share a destination.
#[test]
fn a_selected_half_can_share_a_division_with_an_explicit_half_on_the_base() {
    let base = league_base("selected-base");
    let patch = selected_half_patch("selected-match", &["b", "a"]);
    let result = validate(&patch, &[&base]);
    assert!(result.status.success(), "{}", stdout(&result));
    assert!(!stdout(&result).contains("patchClubRefsUnverified"));
}

/// Given the selector picks a and b but the closing table names a and base-fc,
/// when the base supplies the clubs, then the two unrelated feeders still need an order.
#[test]
fn the_merged_selector_cannot_excuse_a_tie_between_unrelated_feeders() {
    let base = league_base("different-base");
    let patch = selected_half_patch("selected-different", &["base-fc", "a"]);
    let result = validate(&patch, &[&base]);
    let printed = stdout(&result);
    assert!(!result.status.success(), "{printed}");
    assert_eq!(
        printed.matches("duplicateTierPriority").count(),
        2,
        "{printed}"
    );
    assert!(!printed.contains("patchClubRefsUnverified"), "{printed}");
}

/// Given the two receiving halves are defined only in the base,
/// when the patch adds tied feeders, then both targets resolve before priorities are checked.
#[test]
fn a_patch_can_feed_two_halves_defined_by_its_base() {
    let base = league_base("halves-in-base");
    league(&base, "opening", 0, &["p", "q"], None);
    league(&base, "closing", 1, &["q", "p"], None);
    let patch = patch_signing_for("feed-base-halves", "base-fc");
    league(&patch, "north", 2, &["a", "b"], Some("opening"));
    league(&patch, "south", 2, &["c", "d"], Some("closing"));
    let result = validate(&patch, &[&base]);
    assert!(result.status.success(), "{}", stdout(&result));
    assert!(!stdout(&result).contains("patchClubRefsUnverified"));
}

/// Given a patch selector picks the shared club only without its base,
/// when the base supplies two stronger clubs, then the old warning disappears.
#[test]
fn the_merged_selector_decides_whether_a_club_is_shared() {
    let patch = shared_club_database("shared-selector");
    write(&patch, "package.json", PATCH_MANIFEST);
    select_two(&patch, "north");
    let alone = validate(&patch, &[]);
    assert!(alone.status.success(), "{}", stdout(&alone));
    assert!(stdout(&alone).contains("be.warning.package.sharedClub"));

    let base = stronger_clubs("stronger-clubs");
    let merged = validate(&patch, &[&base]);
    assert!(merged.status.success(), "{}", stdout(&merged));
    assert!(
        !stdout(&merged).contains("be.warning.package.sharedClub"),
        "{}",
        stdout(&merged)
    );
}

fn stronger_clubs(name: &str) -> PathBuf {
    let base = scratch(name);
    write(&base, "package.json", BASE_MANIFEST);
    let teams = ["first", "second"].map(|id| {
        serde_json::json!({
            "id":id,"name":id,"city":"City","country":"ENG","reputationRange":[990,1000],
            "colors":{"primary":"#000000","secondary":"#ffffff"}
        })
    });
    write(
        &base,
        "teams.json",
        &serde_json::json!({"schema":"team","items":teams}).to_string(),
    );
    base
}

fn write_clubs(dir: &Path, country: &str, clubs: usize) {
    let teams: Vec<_> = (0..clubs)
        .map(|number| {
            serde_json::json!({
                "id":format!("{country}-{number}"),"name":format!("{country} {number}"),
                "city":"City","country":country,
                "colors":{"primary":"#000000","secondary":"#ffffff"}
            })
        })
        .collect();
    write(
        dir,
        &format!("{country}.json"),
        &serde_json::json!({"schema":"team","items":teams}).to_string(),
    );
}

/// A patch with one league for every club of Europe, two legs, and so many clubs in two countries.
fn european_league_patch(name: &str, english: usize, french: usize) -> PathBuf {
    let patch = scratch(name);
    write(&patch, "package.json", PATCH_MANIFEST);
    write_clubs(&patch, "ENG", english);
    write_clubs(&patch, "FR", french);
    league(&patch, "european", 0, &[], None);
    set_selector(
        &patch,
        "european",
        serde_json::json!({"kind":"allInRegion","region":"europe"}),
    );
    patch
}

/// Given a patch whose league finds twenty-eight clubs, one too many for two legs, and a base that
/// puts two of them in another region, when the patch is checked on the base, then it passes.
#[test]
fn a_base_that_shortens_a_patch_league_makes_it_valid() {
    let patch = european_league_patch("long-league-alone", 26, 2);
    let base = scratch("moves-a-country");
    write(&base, "package.json", BASE_MANIFEST);
    write(
        &base,
        "country.json",
        r#"{"schema":"country","id":"FR","name":"France","confederation":"asia"}"#,
    );

    let result = validate(&patch, &[&base]);

    assert!(result.status.success(), "{}", stdout(&result));
}

/// Given a patch whose league fits by itself and a base with more clubs for it, when the patch is
/// checked on the base, then the league is refused for all the clubs it finds there.
#[test]
fn a_base_that_lengthens_a_patch_league_makes_it_invalid() {
    let patch = european_league_patch("short-league-alone", 20, 0);
    let base = scratch("adds-clubs");
    write(&base, "package.json", BASE_MANIFEST);
    write_clubs(&base, "FR", 8);

    let result = validate(&patch, &[&base]);

    let printed = stdout(&result);
    assert_eq!(result.status.code(), Some(1), "{printed}");
    assert!(printed.contains("tooManyLeagueLegs"), "{printed}");
    assert!(printed.contains("clubs=28"), "{printed}");
}

/// Given a patch whose cup sends three of each group on, with five clubs of its own, too few for
/// its two groups, when a base brings two more, then the patch is valid on it.
#[test]
fn a_base_can_fill_the_groups_of_a_patch_cup() {
    let patch = scratch("half-filled-groups");
    write(&patch, "package.json", PATCH_MANIFEST);
    write_clubs(&patch, "ENG", 5);
    write(
        &patch,
        "cup.json",
        r#"{"schema":"competition","id":"cup","name":"Cup","type":"Cup","scope":"Domestic","format":{"kind":"GroupAndKnockout","groupSize":4,"qualifiersPerGroup":3},"participants":{"selector":{"kind":"allInCountry","country":"ENG"}}}"#,
    );
    let base = stronger_clubs("fills-the-groups");

    let result = validate(&patch, &[&base]);

    assert!(result.status.success(), "{}", stdout(&result));
}

/// Given two leagues share a club but feed different divisions, when the author validates,
/// then the CLI prints both league ids and the club in a warning and exits successfully.
#[test]
fn validate_names_the_double_registration_and_accepts_the_package() {
    let dir = shared_club_database("shared-club");
    let result = validate(&dir, &[]);
    let printed = stdout(&result);
    assert!(result.status.success(), "{printed}");
    let warnings: Vec<_> = printed
        .lines()
        .filter(|line| line.contains("be.warning.package.sharedClub"))
        .collect();
    assert_eq!(warnings.len(), 1, "{printed}");
    for detail in ["south.json", "team=b", "competition=south", "other=north"] {
        assert!(warnings[0].contains(detail), "{printed}");
    }
}

/// Given the base already has a shared club, when a patch edits the other feeder,
/// then the warning still reaches the author even though its file comes from the base.
#[test]
fn a_patch_to_either_feeder_reports_the_shared_club() {
    let base = shared_club_database("shared-base");
    let patch = patch_signing_for("shared-north", "base-fc");
    league(&patch, "north", 2, &["b", "a"], Some("top"));
    let result = validate(&patch, &[&base]);
    let printed = stdout(&result);
    assert!(result.status.success(), "{printed}");
    assert_eq!(
        printed.matches("be.warning.package.sharedClub").count(),
        1,
        "{printed}"
    );
    assert!(printed.contains("team=b"), "{printed}");
}

fn return_warning(path: &Path, bases: &[&Path]) -> String {
    let result = validate(path, bases);
    let printed = stdout(&result);
    assert!(result.status.success(), "{printed}");
    assert!(!printed.contains("patchClubRefsUnverified"), "{printed}");
    let warnings: Vec<_> = printed
        .lines()
        .filter(|line| line.contains("blockedReturn"))
        .collect();
    assert_eq!(warnings.len(), 1, "{printed}");
    for detail in ["south.json", "team=q", "competition=south", "target=top"] {
        assert!(warnings[0].contains(detail), "{printed}");
    }
    warnings[0].to_owned()
}

/// Given a patch changes the target of a base feeder and the base has an unrelated risk,
/// when validated together, then only the affected return is reported, as in a full database.
#[test]
fn a_patched_target_warns_about_a_base_feeder() {
    let base = league_base("return-base");
    league(&base, "top", 0, &["p", "base-fc"], None);
    league(&base, "south", 1, &["a", "q"], Some("top"));
    league(&base, "other", 2, &["b", "c"], None);
    league(&base, "old", 3, &["c", "d"], Some("other"));
    let patch = patch_signing_for("return-target", "base-fc");
    league(&patch, "top", 0, &["p", "q"], None);

    let full = league_base("return-full");
    league(&full, "top", 0, &["p", "q"], None);
    league(&full, "south", 1, &["a", "q"], Some("top"));
    assert_eq!(return_warning(&patch, &[&base]), return_warning(&full, &[]));
}

/// Given the base provides the target and shared club, when a patch adds a feeder,
/// then its return warning appears alongside the patch's own authoring warning.
#[test]
fn a_patch_feeding_a_base_target_keeps_its_own_warnings() {
    let base = league_base("return-target-base");
    league(&base, "top", 0, &["p", "q"], None);
    let patch = patch_signing_for("return-feeder", "base-fc");
    league(&patch, "south", 1, &["a", "q"], Some("top"));
    write(
        &patch,
        "extra.json",
        r#"{"schema":"country","id":"QQ","name":"Extra"}"#,
    );
    let result = validate(&patch, &[&base]);
    let printed = stdout(&result);
    assert!(result.status.success(), "{printed}");
    assert!(printed.contains("countryWithoutRegion"), "{printed}");
    assert!(printed.contains("blockedReturn"), "{printed}");
    assert!(printed.contains("team=q"), "{printed}");
}

/// Given a base feeder's place is unreachable, when a patch adds a sibling that can send a winner,
/// then the new risk in the original feeder is reported even though both leagues predate the patch.
#[test]
fn a_new_sibling_can_activate_a_return_in_the_base() {
    let base = league_base("inactive-base");
    league(&base, "top", 0, &["p", "q"], None);
    let extra = patch_signing_for("inactive-feeder", "base-fc");
    write(
        &extra,
        "south.json",
        r#"{
        "schema":"competition","id":"south","name":"South","type":"League","scope":"Domestic",
        "countryId":"ENG","priority":1,"format":{"kind":"LeagueTable"},
        "participants":{"explicit":["a","q"]},
        "berths":[{"target":"top","rule":{"kind":"positionRange","from":3,"to":3}}]
    }"#,
    );
    let patch = patch_signing_for("active-north", "base-fc");
    league(&patch, "north", 2, &["b", "c"], Some("top"));
    return_warning(&patch, &[&base, &extra]);
}

/// Given a patch names a missing target, when its base lacks it too,
/// then the merged validation still rejects that berth.
#[test]
fn a_base_must_supply_a_missing_berth_target() {
    let base = league_base("missing-target-base");
    let patch = patch_signing_for("missing-target-patch", "base-fc");
    league(&patch, "south", 1, &["a", "q"], Some("missing"));
    let result = validate(&patch, &[&base]);
    let printed = stdout(&result);
    assert!(!result.status.success(), "{printed}");
    assert_eq!(printed.matches("berthUnknownTarget").count(), 1);
    assert!(printed.contains("target=missing"), "{printed}");
}

/// Given a patch package, and a database package
/// When each is packed
/// Then the patch's output carries the guidance (references are not checked by pack; use
///      `validate --base`) and the database package's does not.
#[test]
fn packing_a_patch_prints_the_guidance_and_a_database_does_not() {
    let patch = patch_signing_for("pack-patch", "base-fc");
    let database = base_database("pack-database");

    let patch_out = stdout(&pack(&patch));
    let database_out = stdout(&pack(&database));

    assert!(patch_out.contains("patch package"), "{patch_out}");
    assert!(patch_out.contains("--base"), "{patch_out}");
    assert!(!database_out.contains("patch package"), "{database_out}");
}

/// Given a patch naming a club only its base defines, validated with and without that base
/// When `validate` prints
/// Then alone it warns that the club references were not checked, and with the base that warning is
///      gone (they were), while the rest of the output stands.
#[test]
fn a_successful_base_check_does_not_say_the_clubs_were_not_checked() {
    let base = base_database("warn-base");
    let patch = patch_signing_for("warn-patch", "base-fc");

    let alone = validate(&patch, &[]);
    let on_base = validate(&patch, &[&base]);

    assert_eq!(alone.status.code(), Some(0), "{}", stdout(&alone));
    assert!(
        stdout(&alone).contains("patchClubRefsUnverified"),
        "{}",
        stdout(&alone)
    );
    assert_eq!(on_base.status.code(), Some(0), "{}", stdout(&on_base));
    assert!(
        !stdout(&on_base).contains("patchClubRefsUnverified"),
        "{}",
        stdout(&on_base)
    );
    assert!(stdout(&on_base).contains("Valid"), "{}", stdout(&on_base));
}

/// Given a patch archive naming a club its base archive defines
/// When `validate <archive> --base <base archive>` runs
/// Then it passes.
#[test]
fn validate_passes_a_patch_archive_on_its_base() {
    let base = archive_of(&base_database("archive-base-a"));
    let legit = archive_of(&patch_signing_for("archive-legit", "base-fc"));

    let output = validate(&legit, &[&base]);

    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
}

/// Given a patch archive naming a club nothing defines
/// When `validate <archive> --base <base archive>` runs
/// Then it fails: the flag is not ignored for an archive.
#[test]
fn validate_fails_a_ghost_club_patch_archive_on_its_base() {
    let base = archive_of(&base_database("archive-base-b"));
    let ghost = archive_of(&patch_signing_for("archive-ghost", "ghost-fc"));

    let output = validate(&ghost, &[&base]);

    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
}

/// Given a patch naming a club only its base could define, and a `--base` that cannot be read
/// When `validate` runs
/// Then it fails on the base AND still warns that the club references were not checked: the stack
///      check never ran, so "checked" would be false.
#[test]
fn an_unreadable_base_leaves_the_unchecked_warning_in_place() {
    let patch = patch_signing_for("unreadable-base-patch", "base-fc");
    let missing = std::env::temp_dir().join("ofm-cli-output-no-such-base.ofm");

    let output = validate(&patch, &[&missing]);

    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert!(
        stdout(&output).contains("patchClubRefsUnverified"),
        "{}",
        stdout(&output)
    );
}

const UNUSED_ASSET_LINE: &str =
    "assets/images/old.png be.warning.package.unusedAsset (asset=assets/images/old.png)";

/// Given a package directory with a file under `assets/` that nothing references
/// When `validate` runs on it
/// Then it reports the unused asset by key, path and parameter, and still exits 0: a warning
///      never fails validation (#1281)
#[test]
fn validate_reports_an_unused_asset_without_failing() {
    let temp = PackWorkspace::new();
    let dir = temp.project();
    write(&dir, "assets/images/old.png", "unused");

    let output = validate(&dir, &[]);

    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    let printed = stdout(&output);
    assert!(printed.contains(UNUSED_ASSET_LINE), "{printed}");
}

/// Given a package directory with a file under `assets/` that nothing references
/// When `pack` runs
/// Then it reports the unused asset, still exits 0, and the archive still ships the file:
///      the warning does not block or prune the pack (#1281)
#[test]
fn pack_reports_an_unused_asset_and_still_ships_it() {
    let temp = PackWorkspace::new();
    let dir = temp.project();
    write(&dir, "assets/images/old.png", "unused");

    let output = pack(&dir);

    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));
    let printed = stdout(&output);
    assert!(printed.contains(UNUSED_ASSET_LINE), "{printed}");
    let extracted = dir.with_file_name("extracted");
    ofm_core::generator::extract_ofm_to_dir(&dir.with_extension("ofm"), &extracted).unwrap();
    assert_eq!(
        std::fs::read_to_string(extracted.join("assets/images/old.png")).unwrap(),
        "unused"
    );
}

/// Given a club missing its city and a player outside both rating bands,
/// when validating the directory, then only the required field and potential
/// fail and the editor's advisory keys are still printed.
#[test]
fn every_editor_check_is_a_backend_check() {
    let temp = PackWorkspace::new();
    let project = temp.project();
    write(
        &project,
        "teams/other.json",
        r##"{"schema":"team","items":[
        {"id":"missing","name":"Missing","country":"ENG","colors":{"primary":"#000000","secondary":"#ffffff"}},
        {"id":"blank","name":"Blank","city":"","country":"ENG","colors":{"primary":"#abc","secondary":"#ffffff"}}
    ]}"##,
    );
    write(
        &project,
        "players.json",
        r#"{"schema":"player","id":"p","overall":0,"potential":100}"#,
    );
    let output = validate(&project, &[]);
    let printed = stdout(&output);
    assert_eq!(output.status.code(), Some(1), "{printed}");
    for code in [
        "be.error.package.invalidEntity",
        "be.error.package.potentialOutOfRange",
        "be.warning.package.ratingOutsideRange",
        "be.warning.package.blankTeamField",
        "be.warning.package.nonStandardTeamColor",
    ] {
        assert!(printed.contains(code), "{printed}");
    }
}

/// Given bulk outliers and one small file, when validating, then each large
/// file and field has its own count and the isolated problems still name the person.
#[test]
fn repeated_rating_warnings_are_counted_by_file_and_field() {
    use serde_json::json;
    let temp = PackWorkspace::new();
    let project = temp.project();
    for (file, size) in [("first", 1000), ("second", 11), ("third", 1)] {
        let items: Vec<_> = (0..size).map(|i| json!({
            "id": format!("{file}-{i}"), "attributes": {
                "coaching":0, "judgingAbility":255, "judgingPotential":50, "physiotherapy":50
            }
        })).collect();
        let data = json!({"schema":"staff", "items":items});
        write(&project, &format!("{file}.json"), &data.to_string());
    }
    let output = validate(&project, &[]);
    let printed = stdout(&output);
    assert!(output.status.success(), "{printed}");
    let occurrences = |text: &str| printed.matches(text).count();
    assert_eq!(occurrences("be.warning.package.ratingGroupOutsideRange"), 4);
    assert_eq!(occurrences("entities=1000"), 2);
    assert_eq!(occurrences("entities=11"), 2);
    assert_eq!(occurrences("id=third-0"), 2);
    assert_eq!(occurrences("field=attributes.coaching"), 3);
    assert_eq!(occurrences("field=attributes.judgingAbility"), 3);
}

/// Given playable values outside the editor's guidance, when validating a packed project,
/// then the archive still loads and reports the same advisory keys as the editor.
#[test]
fn validation_warns_about_unusual_values_without_blocking_the_archive() {
    let temp = PackWorkspace::new();
    let project = temp.project();
    write(
        &project,
        "teams/teams.json",
        r##"{"schema":"team","id":"base-fc","name":"FC","city":"","country":"ENG","colors":{"primary":"#abc","secondary":"#aB1234"}}"##,
    );
    write(
        &project,
        "players.json",
        r#"{"schema":"player","id":"p","overall":100}"#,
    );
    let archive = archive_of(&project);
    let result = validate(&archive, &[]);
    let printed = stdout(&result);
    assert!(result.status.success(), "{printed}");
    for key in [
        "blankTeamField",
        "nonStandardTeamColor",
        "ratingOutsideRange",
    ] {
        assert!(
            printed.contains(&format!("be.warning.package.{key}")),
            "{printed}"
        );
    }
}

/// Given a package whose club has a misspelt play style
/// When it is validated and packed
/// Then both succeed, and `validate` prints the file, the club, the value and the accepted ones.
#[test]
fn a_misspelt_play_style_is_a_warning_and_the_package_still_packs() {
    let package = base_database("unknown-value");
    write(
        &package,
        "teams/second.json",
        r##"{"schema":"team","id":"alpha-fc","name":"Alpha FC","city":"Alpha","country":"ENG","playStyle":"balanced","colors":{"primary":"#000000","secondary":"#ffffff"}}"##,
    );

    let validated = validate(&package, &[]);
    let packed = pack(&package);

    let printed = stdout(&validated);
    assert_eq!(validated.status.code(), Some(0), "{printed}");
    assert_eq!(packed.status.code(), Some(0), "{}", stdout(&packed));
    for expected in [
        "teams/second.json",
        "be.warning.package.unknownValue (",
        "id=alpha-fc",
        "value=balanced",
        "accepted=Balanced, Attacking, Defensive, Possession, Counter, HighPress",
    ] {
        assert!(printed.contains(expected), "{expected}: {printed}");
    }
    std::fs::remove_dir_all(package).ok();
}

/// Given a misplaced club field, when validated, then the warning explains where it belongs.
#[test]
fn a_misplaced_club_field_gets_a_move_hint() {
    let package = base_database("outside-items");
    write(
        &package,
        "clubs.json",
        r#"{"schema":"team","short_name":"ABC","items":[]}"#,
    );
    let output = validate(&package, &[]);
    let printed = stdout(&output);
    assert_eq!(output.status.code(), Some(0), "{printed}");
    assert!(
        printed.contains("fieldOutsideItems (field=short_name)"),
        "{printed}"
    );
    assert!(printed.contains("move it into that entry"), "{printed}");
    std::fs::remove_dir_all(package).ok();
}

/// Given a package whose club has a misspelt optional field
/// When it is validated and packed
/// Then both succeed, and `validate` prints the file, the field and the one that was meant.
#[test]
fn a_misspelt_field_is_a_warning_and_the_package_still_packs() {
    let package = base_database("unknown-field");
    write(
        &package,
        "teams/second.json",
        r##"{"schema":"team","id":"other-fc","name":"Other FC","city":"Other","country":"ENG","stadiumNmae":"Park","colors":{"primary":"#000000","secondary":"#ffffff"}}"##,
    );

    let validated = validate(&package, &[]);
    let packed = pack(&package);

    let printed = stdout(&validated);
    assert_eq!(validated.status.code(), Some(0), "{printed}");
    for expected in [
        "teams/second.json",
        "unknownFieldSuggestion",
        "field=stadiumNmae",
        "suggestion=stadiumName",
    ] {
        assert!(printed.contains(expected), "{expected}: {printed}");
    }
    assert_eq!(packed.status.code(), Some(0), "{}", stdout(&packed));
}
