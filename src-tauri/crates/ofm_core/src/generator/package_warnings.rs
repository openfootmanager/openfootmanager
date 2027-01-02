//! Things a package author should hear about that do not stop the package loading.
//!
//! Errors (`validate_package`) say the package cannot be used. A warning says it can, but the
//! game will not do what the author probably meant. For example: a country the package
//! defines itself, outside the nation catalog, with no `confederation`. Nothing places it, so
//! `nations::region_for_code` quietly files it, and its clubs, under Europe.
//!
//! (A club or player naming a country that neither the catalog nor the package defines is
//! already an error, `unknownCountry`.)

mod authoring;
mod selector_fields;
mod unknown_values;

use std::collections::HashSet;

use super::package::{
    PackageError, RepeatedNamePool, WorldPackage, is_contained_asset_path, is_package_data_file,
};
use crate::nations::nation_by_code;

pub(super) const COUNTRY_WITHOUT_REGION: &str = "be.warning.package.countryWithoutRegion";
pub(super) const FREE_AGENT_FIELD_IGNORED: &str = "be.warning.package.freeAgentFieldIgnored";
pub(super) const REPEATED_NAME_POOL: &str = "be.warning.package.repeatedNamePool";
pub(super) const PATCH_CLUB_REFS_UNVERIFIED: &str = "be.warning.package.patchClubRefsUnverified";
// One code for either half missing, rather than one carrying which half as a parameter: the
// message is rendered with `t(code, params)`, so a parameter would put an English word into a
// translated sentence.
pub(super) const NAME_POOL_INCOMPLETE: &str = "be.warning.package.namePoolIncomplete";
pub(super) const UNUSED_ASSET: &str = "be.warning.package.unusedAsset";
pub(super) const ASSET_SCAN_INCOMPLETE: &str = "be.warning.package.assetScanIncomplete";

/// Problems that leave the package usable.
pub fn package_warnings(package: &WorldPackage) -> Vec<PackageError> {
    let (errors, mut warnings) = super::package::competition_findings(package);
    warnings.extend(patch_club_warnings(package, errors));
    with_package_advice(package, warnings)
}

fn with_package_advice(
    package: &WorldPackage,
    club_warnings: Vec<PackageError>,
) -> Vec<PackageError> {
    let mut warnings = country_warnings(package);
    warnings.extend(free_agent_warnings(package));
    warnings.extend(repeated_name_pool_warnings(package));
    warnings.extend(incomplete_name_pool_warnings(package));
    warnings.extend(club_warnings);
    warnings.extend(super::unknown_fields::unknown_field_warnings(package));
    warnings.extend(unknown_values::warnings(package));
    warnings.extend(selector_fields::warnings(package));
    warnings.extend(authoring::warnings(package));
    warnings
}

/// Files under the package's `assets/` that nothing in it references: a logo left behind when
/// its club, player or competition was deleted, or the old-way file a re-picked asset replaced
/// (#1281). Pack ships everything in the folder, so each is warned about by its path. A file
/// several entities point at is used, however old its name looks.
pub fn orphaned_asset_warnings(package: &WorldPackage, dir: &std::path::Path) -> Vec<PackageError> {
    let assets_dir = dir.join("assets");
    match std::fs::metadata(&assets_dir) {
        Ok(metadata) if metadata.is_dir() => {}
        // An absent or non-folder `assets` has nothing to scan and is not an error.
        Ok(_) => return Vec::new(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            // Confirm the entry itself is absent: a dangling link to a missing target is an
            // existing `assets` path the scan cannot inspect, so it is incomplete.
            match std::fs::symlink_metadata(&assets_dir) {
                Err(link_error) if link_error.kind() == std::io::ErrorKind::NotFound => {
                    return Vec::new();
                }
                _ => return vec![asset_scan_incomplete()],
            }
        }
        Err(_) => return vec![asset_scan_incomplete()],
    }

    let mut files: Vec<String> = Vec::new();
    let mut visited = std::collections::HashSet::new();
    let complete = collect_asset_files(&assets_dir, dir, &mut files, &mut visited);
    let mut warnings = unused_asset_warnings(package, files, |path| dir.join(path).exists());
    if !complete {
        // A folder that could not be listed may hold more unused files than were found: say the
        // scan itself is incomplete rather than presenting a partial list as the whole of it.
        warnings.insert(0, asset_scan_incomplete());
    }
    warnings
}

fn asset_references(package: &WorldPackage) -> HashSet<String> {
    let mut referenced = HashSet::new();
    let prefix = package.meta.as_ref().map(|meta| format!("{}/", meta.id));
    let mut reference = |path: &Option<String>| {
        let Some(value) = path.as_deref().map(str::trim) else {
            return;
        };
        // Check before stripping the prefix. The second slash in `pkg//assets/`
        // is a repeated separator, while a leading slash would be rejected.
        if !is_contained_asset_path(value) {
            return;
        }
        let relative = prefix
            .as_deref()
            .and_then(|prefix| value.strip_prefix(prefix))
            .unwrap_or(value);
        let normalized = relative
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .collect::<Vec<_>>()
            .join("/");
        if !normalized.is_empty() {
            referenced.insert(normalized);
        }
    };
    for team in &package.teams {
        reference(&team.logo);
    }
    for player in &package.players {
        reference(&player.photo);
    }
    for competition in &package.competitions {
        reference(&competition.logo);
    }
    if let Some(meta) = &package.meta {
        reference(&meta.logo);
    }
    referenced
}

fn unused_asset_warnings(
    package: &WorldPackage,
    mut files: Vec<String>,
    exists: impl Fn(&str) -> bool,
) -> Vec<PackageError> {
    files.sort();
    let referenced = asset_references(package);
    // Pack ships each name separately, even for links. Only try another case
    // when the disk accepts the reference but the scan found no exact spelling.
    let alternate_case: HashSet<_> = referenced
        .iter()
        .filter(|path| files.binary_search(path).is_err() && exists(path))
        .map(|path| path.to_lowercase())
        .collect();
    files
        .into_iter()
        .filter(|file| {
            !is_package_data_file(std::path::Path::new(file))
                && !referenced.contains(file)
                && !alternate_case.contains(&file.to_lowercase())
        })
        .map(|file| PackageError::new(UNUSED_ASSET, &file).with("asset", file))
        .collect()
}

/// The warning that the `assets/` scan could not inspect part of the tree.
fn asset_scan_incomplete() -> PackageError {
    PackageError::new(ASSET_SCAN_INCOMPLETE, "assets").with("asset", "assets")
}

/// Every regular file under `current`, as its path relative to the package root with forward
/// slashes. Symbolic links are followed the way pack's export follows them (a linked file or
/// folder ships under its link's path), while a directory already on the active recursion path is
/// skipped so a link cycle cannot loop the scan. Two sibling links to one folder are both scanned,
/// because pack ships both paths. Returns false when any part of the tree could not be listed or
/// inspected, so a partial scan is never mistaken for a complete one.
fn collect_asset_files(
    current: &std::path::Path,
    root: &std::path::Path,
    files: &mut Vec<String>,
    active: &mut std::collections::HashSet<std::path::PathBuf>,
) -> bool {
    let canonical = current
        .canonicalize()
        .unwrap_or_else(|_| current.to_path_buf());
    if !active.insert(canonical.clone()) {
        return true;
    }
    let complete = collect_asset_entries(current, root, files, active);
    active.remove(&canonical);
    complete
}

/// One directory's entries for [`collect_asset_files`], split out so the active-path marker is
/// removed on every return path.
fn collect_asset_entries(
    current: &std::path::Path,
    root: &std::path::Path,
    files: &mut Vec<String>,
    active: &mut std::collections::HashSet<std::path::PathBuf>,
) -> bool {
    let Ok(entries) = std::fs::read_dir(current) else {
        return false;
    };
    let mut complete = true;
    for entry in entries {
        let Ok(entry) = entry else {
            complete = false;
            continue;
        };
        let path = entry.path();
        // Fallible metadata, following links like pack's export: an entry that cannot be
        // inspected might be an unused asset, so the scan is incomplete rather than clean.
        let Ok(metadata) = std::fs::metadata(&path) else {
            complete = false;
            continue;
        };
        if metadata.is_dir() {
            complete &= collect_asset_files(&path, root, files, active);
        } else if metadata.is_file()
            && let Ok(relative) = path.strip_prefix(root)
        {
            files.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
    complete
}

/// A selector may pick different clubs on the base. Only the merged lists
/// can tell us about shared clubs and blocked returns.
pub(super) fn stack_checked_warnings(
    package: &WorldPackage,
    merged: &WorldPackage,
    prior: &[PackageError],
) -> Vec<PackageError> {
    let mut warnings = super::package::competition_findings(merged).1;
    warnings.retain(|warning| {
        let touched = warning.params.iter().any(|(key, id)| match key.as_str() {
            "competition" | "target" | "other" => {
                package.competitions.iter().any(|league| league.id == *id)
            }
            "team" => package.teams.iter().any(|team| team.id == *id),
            _ => false,
        });
        touched || !prior.contains(warning)
    });
    with_package_advice(package, warnings)
}

/// A patch naming clubs it does not define: in its players and staff, in the team ids of its
/// players' career histories and in its competitions' explicit participants. Alone it cannot tell
/// a club its base database defines from one nothing defines, so this is not an error (#1271); the
/// game checks it when the patch is stacked, and `ofm-cli validate --base` checks it the same way.
/// One warning for each source file, naming how many distinct clubs of that file went unchecked.
fn patch_club_warnings(
    package: &WorldPackage,
    competition_errors: Vec<PackageError>,
) -> Vec<PackageError> {
    use std::collections::{BTreeMap, BTreeSet};

    if !package.is_patch() {
        return Vec::new();
    }
    let defined: std::collections::HashSet<&str> =
        package.teams.iter().map(|team| team.id.as_str()).collect();
    let mut unchecked: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut note = |file: String, club: &str| {
        if !club.is_empty() && !defined.contains(club) {
            unchecked.entry(file).or_default().insert(club.to_string());
        }
    };
    for (index, player) in package.players.iter().enumerate() {
        let file = package.source_at("player", index);
        note(file.clone(), &player.club);
        for entry in &player.career_history {
            note(file.clone(), entry.team_id.as_deref().unwrap_or_default());
        }
    }
    for (index, staff) in package.staff.iter().enumerate() {
        note(package.source_at("staff", index), &staff.club);
    }
    // The competition rules already say which participants a package does not define: the very
    // findings a patch's validation defers.
    for finding in competition_errors
        .into_iter()
        .filter(|finding| finding.code == super::competition_def::UNKNOWN_TEAM)
    {
        let club = finding
            .params
            .iter()
            .find(|(key, _)| key == "team")
            .map(|(_, value)| value.as_str())
            .unwrap_or_default();
        note(finding.file.clone(), club);
    }
    unchecked
        .into_iter()
        .map(|(file, clubs)| {
            PackageError::new(PATCH_CLUB_REFS_UNVERIFIED, &file)
                .with("clubs", clubs.len().to_string())
        })
        .collect()
}

/// A name pool missing its first names or its surnames. Building a world uses a package's pool
/// only when it has both, and drops one that does not without a word, so the players of that
/// country get the built-in pool's names, or generic ones (#1200).
fn incomplete_name_pool_warnings(package: &WorldPackage) -> Vec<PackageError> {
    let Some(names) = &package.names else {
        return Vec::new();
    };
    let mut countries: Vec<&String> = names
        .pools
        .iter()
        .filter(|(_, pool)| !pool.is_usable())
        .map(|(country, _)| country)
        .collect();
    countries.sort();
    countries
        .into_iter()
        .map(|country| {
            PackageError::new(NAME_POOL_INCOMPLETE, package.name_pool_file(country))
                .with("country", country.clone())
        })
        .collect()
}

/// A country given a name pool by two files of one package: the later file replaces the earlier
/// pool. (Stacked packages overriding each other is the point of stacking and is not reported.)
fn repeated_name_pool_warnings(package: &WorldPackage) -> Vec<PackageError> {
    let mut repeats: Vec<&RepeatedNamePool> = package.repeated_name_pools.iter().collect();
    repeats.sort_by(|a, b| (&a.later_file, &a.country).cmp(&(&b.later_file, &b.country)));
    repeats
        .into_iter()
        .map(|repeat| {
            PackageError::new(REPEATED_NAME_POOL, &repeat.later_file)
                .with("country", repeat.country.clone())
                .with("first", repeat.first_file.clone())
        })
        .collect()
}

fn country_warnings(package: &WorldPackage) -> Vec<PackageError> {
    package
        .countries
        .iter()
        .enumerate()
        .filter(|(_, country)| {
            !country.id.trim().is_empty()
                && country.confederation.trim().is_empty()
                && nation_by_code(&country.id).is_none()
        })
        .map(|(index, country)| {
            PackageError::new(COUNTRY_WITHOUT_REGION, &package.source_at("country", index))
                .with("name", country.name.clone())
                .with("code", country.id.clone())
        })
        .collect()
}

/// A player with no club is a free agent: no contract, no wage, not in any squad. A field that
/// only a club can give is reported rather than quietly dropped.
fn free_agent_warnings(package: &WorldPackage) -> Vec<PackageError> {
    let mut warnings = Vec::new();
    for (index, player) in package.players.iter().enumerate() {
        if !player.club.is_empty() {
            continue;
        }
        let given = [
            ("wage", player.wage.is_some()),
            ("contractStart", player.contract_start.is_some()),
            ("contractEnd", player.contract_end.is_some()),
            ("contractLength", player.contract_length.is_some()),
            ("youth", player.youth),
        ];
        for (field, present) in given {
            if present {
                warnings.push(
                    PackageError::new(
                        FREE_AGENT_FIELD_IGNORED,
                        &package.source_at("player", index),
                    )
                    .with("id", player.id.clone())
                    .with("field", field),
                );
            }
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn return_warnings(edit: impl FnOnce(&mut serde_json::Value)) -> Vec<PackageError> {
        use serde_json::json;
        let dir = package_dir("returns");
        let teams = ["p", "q", "r", "a", "b", "c", "d", "f"].map(|id| {
            json!({
                "id": id, "name":id, "city":"City", "country":"ENG",
                "colors":{"primary":"#000000","secondary":"#ffffff"}
            })
        });
        write(
            &dir,
            "teams.json",
            &json!({"schema":"team","items":teams}).to_string(),
        );
        let mut leagues = json!({});
        for (priority, (id, clubs)) in [
            ("top", ["p", "q", "r"]),
            ("north", ["a", "b", "c"]),
            ("south", ["d", "r", "f"]),
        ]
        .into_iter()
        .enumerate()
        {
            leagues[id] = json!({
                "schema":"competition","id":id,"name":id,"type":"League","scope":"Domestic",
                "priority":priority,"countryId":"ENG","format":{"kind":"LeagueTable"},
                "participants":{"explicit":clubs}
            });
            if id != "top" {
                leagues[id]["berths"] = json!([{
                    "target":"top","rule":{"kind":"positionRange","from":1,"to":1}
                }]);
            }
        }
        edit(&mut leagues);
        for (id, league) in leagues.as_object().unwrap() {
            write(&dir, &format!("{id}.json"), &league.to_string());
        }
        let (package, errors) = load_world_package(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        package_warnings(&package)
            .into_iter()
            .filter(|warning| warning.code == "be.warning.package.blockedReturn")
            .collect()
    }

    /// Given one group shares a club with the target, when a package is checked,
    /// then it loads with a warning naming the file, the club and both tables.
    #[test]
    fn a_possible_duplicate_return_warns_the_author() {
        let warnings = return_warnings(|_| {});
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].file, "south.json");
        for (key, value) in [("team", "r"), ("competition", "south"), ("target", "top")] {
            assert!(warnings[0].params.contains(&(key.into(), value.into())));
        }
    }

    /// Given a sole feeder shares a club with its target, when a place goes down,
    /// then the risk of a duplicate return is still reported.
    #[test]
    fn one_feeder_can_also_block_a_return() {
        let warnings = return_warnings(|leagues| {
            leagues.as_object_mut().unwrap().remove("north").unwrap();
            leagues["south"]["berths"][0]["rule"] =
                serde_json::json!({"kind":"positionRange","from":3,"to":3});
        });
        assert_eq!(warnings.len(), 1);
    }

    /// Given a shared club in a feeder to a second half with no reachable place,
    /// when the first half can take a winner, then its return can still collide there.
    #[test]
    fn a_return_can_collide_across_the_two_receiving_halves() {
        let warnings = return_warnings(|leagues| {
            let mut closing = leagues["top"].clone();
            closing["id"] = serde_json::json!("closing");
            closing["participants"]["explicit"] = serde_json::json!(["r", "p", "q"]);
            leagues["closing"] = closing;
            leagues["south"]["berths"][0] = serde_json::json!({
                "target":"closing", "rule":{"kind":"positionRange","from":4,"to":4}
            });
        });
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0]
                .params
                .contains(&("target".into(), "closing".into()))
        );
        assert_eq!(warnings[0].file, "south.json");
    }

    /// Given another half and a real external feeder, when the package is checked,
    /// then the other half cannot cause a blocked return.
    #[test]
    fn the_other_half_is_not_a_return_destination() {
        let warnings = return_warnings(|leagues| {
            leagues["south"]["participants"]["explicit"] = serde_json::json!(["r", "q", "p"]);
        });
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// Given a place into another table of the same clubs, when nobody new can arrive,
    /// then there can be no blocked return.
    #[test]
    fn identical_tables_alone_have_no_return_to_block() {
        let warnings = return_warnings(|leagues| {
            leagues.as_object_mut().unwrap().remove("north").unwrap();
            leagues["south"]["participants"]["explicit"] = serde_json::json!(["r", "q", "p"]);
        });
        assert!(warnings.is_empty());
    }

    /// Given only a place below the last position, when no one can qualify,
    /// then a shared club cannot be sent back.
    #[test]
    fn an_empty_place_range_has_no_return_to_block() {
        let warnings = return_warnings(|leagues| {
            leagues.as_object_mut().unwrap().remove("north").unwrap();
            leagues["south"]["berths"][0]["rule"] =
                serde_json::json!({"kind":"positionRange","from":4,"to":4});
        });
        assert!(warnings.is_empty());
    }

    /// Given the receiving table is a cup, when a qualifier already plays in it,
    /// then qualification does not move a club back.
    #[test]
    fn a_table_cup_has_no_return_to_block() {
        let warnings = return_warnings(|leagues| {
            leagues["top"]["type"] = serde_json::json!("Cup");
        });
        assert!(warnings.is_empty());
    }

    /// Given a club shared only with a fallback, when the primary fields are disjoint,
    /// then the unused domestic fallback creates no risk.
    #[test]
    fn a_fallback_place_does_not_trigger_a_return_warning() {
        let warnings = return_warnings(|leagues| {
            leagues["south"]["berths"][0]["target"] = serde_json::json!("north");
            leagues["south"]["berths"][0]["fallbackTo"] = serde_json::json!("top");
        });
        assert!(warnings.is_empty());
    }

    /// Given a patch package whose player is at a club the patch does not define (its base would)
    /// When its warnings are listed
    /// Then there is one saying the club references were not checked, naming how many: the package
    ///      alone cannot tell a club its base defines from a ghost, so it is not an error (#1364).
    #[test]
    fn a_patch_naming_clubs_it_does_not_define_gets_an_unverified_warning() {
        let dir = std::env::temp_dir().join(format!("ofm-warn-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("players")).unwrap();
        std::fs::write(
            dir.join("package.json"),
            r#"{"schema":"world","id":"patchy","name":"Patchy","version":"1.0.0","license":"CC0-1.0","packageType":"patch"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("players/players.json"),
            r#"{"schema":"player","items":[{"id":"p1","name":"P One","club":"base-fc","nationality":"ENG","position":"Striker","overall":70},{"id":"p2","name":"P Two","club":"base-fc","nationality":"ENG","position":"Striker","overall":70}]}"#,
        )
        .unwrap();
        let (package, errors) = crate::generator::load_world_package(&dir);
        std::fs::remove_dir_all(&dir).ok();

        let warnings = package_warnings(&package);

        assert!(
            errors.is_empty(),
            "alone, the patch has no error: {errors:?}"
        );
        let unverified: Vec<_> = warnings
            .iter()
            .filter(|w| w.code == PATCH_CLUB_REFS_UNVERIFIED)
            .collect();
        assert_eq!(unverified.len(), 1, "{warnings:?}");
        assert!(unverified[0].params.contains(&("clubs".into(), "1".into())));
    }

    /// A patch package directory loaded alone, for the warning tests.
    fn loaded_patch(files: &[(&str, &str)]) -> WorldPackage {
        let dir = std::env::temp_dir().join(format!("ofm-warn-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("package.json"),
            r#"{"schema":"world","id":"patchy","name":"Patchy","version":"1.0.0","license":"CC0-1.0","packageType":"patch"}"#,
        )
        .unwrap();
        for (name, body) in files {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        }
        let (package, _) = crate::generator::load_world_package(&dir);
        std::fs::remove_dir_all(&dir).ok();
        package
    }

    fn unverified(package: &WorldPackage) -> Vec<PackageError> {
        package_warnings(package)
            .into_iter()
            .filter(|w| w.code == PATCH_CLUB_REFS_UNVERIFIED)
            .collect()
    }

    /// Given a patch whose only reference to a club it does not define is a team id in a player's
    ///       career history
    /// When its warnings are listed
    /// Then the unverified warning names that file: alone, the id may be its base's club.
    #[test]
    fn a_career_history_team_id_a_patch_does_not_define_is_unverified() {
        let package = loaded_patch(&[(
            "players/free-agents.json",
            r#"{"schema":"player","items":[{"id":"p1","name":"P One","nationality":"ENG","position":"Striker","overall":70,"careerHistory":[{"season":2020,"teamId":"base-fc","teamName":"Base FC","appearances":10,"goals":1,"assists":0}]}]}"#,
        )]);

        let warnings = unverified(&package);

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].file.contains("free-agents.json"),
            "{:?}",
            warnings[0]
        );
    }

    /// Given a patch whose only reference is a club in a competition's explicit participants
    /// When its warnings are listed
    /// Then the unverified warning names the competition's file.
    #[test]
    fn a_competition_participant_a_patch_does_not_define_is_unverified() {
        let package = loaded_patch(&[(
            "competitions/cup.json",
            r#"{"schema":"competition","id":"cup","name":"Cup","type":"Cup","scope":"Domestic","format":{"kind":"Knockout"},"participants":{"explicit":["base-fc","base-two"]}}"#,
        )]);

        let warnings = unverified(&package);

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].file.contains("cup.json"), "{:?}", warnings[0]);
        assert!(warnings[0].params.contains(&("clubs".into(), "2".into())));
    }

    /// Given a patch with unverified clubs in two files
    /// When its warnings are listed
    /// Then there is one warning for each file, so the author can find every one.
    #[test]
    fn unverified_clubs_are_reported_for_each_source_file() {
        let package = loaded_patch(&[
            (
                "players/a.json",
                r#"{"schema":"player","items":[{"id":"p1","name":"P One","club":"base-fc","nationality":"ENG","position":"Striker","overall":70}]}"#,
            ),
            (
                "players/b.json",
                r#"{"schema":"player","items":[{"id":"p2","name":"P Two","club":"base-two","nationality":"ENG","position":"Striker","overall":70}]}"#,
            ),
        ]);

        let mut files: Vec<String> = unverified(&package).into_iter().map(|w| w.file).collect();
        files.sort();

        assert_eq!(files.len(), 2, "{files:?}");
        assert!(files[0].contains("a.json") && files[1].contains("b.json"));
    }

    /// Given a database package whose players name only clubs it defines
    /// When its warnings are listed
    /// Then there is no unverified-references warning: only a patch defers its references.
    #[test]
    fn a_database_package_gets_no_unverified_warning() {
        let warnings = package_warnings(&WorldPackage::default());

        assert!(
            warnings
                .iter()
                .all(|w| w.code != PATCH_CLUB_REFS_UNVERIFIED)
        );
    }
    use crate::generator::load_world_package;
    use std::path::{Path, PathBuf};

    fn package_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ofm-warn-{tag}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(dir: &Path, rel: &str, contents: &str) {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    fn warnings_for(tag: &str, files: &[(&str, &str)]) -> Vec<PackageError> {
        let dir = package_dir(tag);
        for (rel, contents) in files {
            write(&dir, rel, contents);
        }
        let (package, _errors) = load_world_package(&dir);
        std::fs::remove_dir_all(&dir).ok();
        package_warnings(&package)
    }

    fn incomplete_pool_warnings(first: &[&str], last: &[&str]) -> Vec<PackageError> {
        let list = |names: &[&str]| {
            names
                .iter()
                .map(|name| format!("\"{name}\""))
                .collect::<Vec<_>>()
                .join(",")
        };
        let contents = format!(
            r#"{{"schema":"names","pools":{{"BR":{{"first_names":[{}],"last_names":[{}]}}}}}}"#,
            list(first),
            list(last)
        );
        warnings_for("pool", &[("names/pools.json", contents.as_str())])
            .into_iter()
            .filter(|warning| warning.code == NAME_POOL_INCOMPLETE)
            .collect()
    }

    /// Given a package whose names file gives Brazil surnames but no first names
    /// When its warnings are listed
    /// Then one names the country and the file: a pool is used only with both lists, so this one
    ///      would be dropped without a word when the world is built (#1200)
    #[test]
    fn a_name_pool_with_only_surnames_is_warned_about() {
        let warnings = incomplete_pool_warnings(&[], &["Silva", "Souza"]);

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].file, "names/pools.json");
        assert_eq!(
            warnings[0].params,
            vec![("country".to_string(), "BR".to_string())]
        );
    }

    /// Given a package whose names file gives Brazil first names but no surnames
    /// When its warnings are listed
    /// Then one names the country, as for the other half missing
    #[test]
    fn a_name_pool_with_only_first_names_is_warned_about() {
        let warnings = incomplete_pool_warnings(&["Joao", "Pedro"], &[]);

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(
            warnings[0].params,
            vec![("country".to_string(), "BR".to_string())]
        );
    }

    /// Given a package whose names file gives Brazil both first names and surnames
    /// When its warnings are listed
    /// Then none is about the pool
    #[test]
    fn a_complete_name_pool_is_not_warned_about() {
        assert!(incomplete_pool_warnings(&["Joao"], &["Silva"]).is_empty());
    }

    const COUNTRY_QQ: (&str, &str) = (
        "countries/qq.json",
        r#"{"schema":"country","id":"QQ","name":"Qland"}"#,
    );

    /// Given a package that defines a country outside the catalog and puts it in no confederation
    /// When its warnings are listed
    /// Then one names the country, the file and the code.
    #[test]
    fn a_country_with_no_region_is_warned_about() {
        let warnings = warnings_for("qq", &[COUNTRY_QQ]);

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].code, COUNTRY_WITHOUT_REGION);
        assert_eq!(warnings[0].file, "countries/qq.json");
        assert!(
            warnings[0]
                .params
                .contains(&("name".into(), "Qland".into()))
        );
        assert!(warnings[0].params.contains(&("code".into(), "QQ".into())));
    }

    /// Given the same country placed in a confederation the package defines
    /// When its warnings are listed
    /// Then there is none: the package placed it.
    #[test]
    fn a_country_placed_in_a_confederation_is_silent() {
        let warnings = warnings_for(
            "placed",
            &[
                (
                    "countries/qq.json",
                    r#"{"schema":"country","id":"QQ","name":"Qland","confederation":"qconf"}"#,
                ),
                (
                    "confederations/qconf.json",
                    r#"{"schema":"confederation","id":"qconf","name":"Q Confed"}"#,
                ),
            ],
        );

        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// Given a package whose countries are all in the catalog, placed or not
    /// When it is validated
    /// Then there is no warning.
    #[test]
    fn a_catalog_country_is_silent() {
        let warnings = warnings_for(
            "catalog",
            &[(
                "countries/eng.json",
                r#"{"schema":"country","id":"ENG","name":"England"}"#,
            )],
        );

        assert!(warnings.is_empty(), "{warnings:?}");
    }

    fn free_agent_json(extra: &str) -> String {
        format!(
            r#"{{"schema":"player","id":"agent-1","firstName":"Free","lastName":"Agent",
                "nationality":"ENG","position":"Striker","dateOfBirth":"1990-01-01",
                "overall":70{extra}}}"#
        )
    }

    /// Given a player with no club who is given one contract field
    /// When the package's warnings are listed
    /// Then one names the player, the file and the field: a free agent has no contract, so the
    ///      field would otherwise be dropped without a word.
    fn assert_clubless_field_is_warned(field: &str, extra: &str) {
        let json = free_agent_json(extra);
        let warnings = warnings_for("agent-field", &[("players/agent-1.json", &json)]);

        assert_eq!(warnings.len(), 1, "{field}: {warnings:?}");
        assert_eq!(warnings[0].code, FREE_AGENT_FIELD_IGNORED, "{field}");
        assert_eq!(warnings[0].file, "players/agent-1.json", "{field}");
        assert!(
            warnings[0]
                .params
                .contains(&("id".into(), "agent-1".into())),
            "{field}: {warnings:?}"
        );
        assert!(
            warnings[0].params.contains(&("field".into(), field.into())),
            "{field}: {warnings:?}"
        );
    }

    #[test]
    fn a_clubless_players_wage_is_warned_about() {
        assert_clubless_field_is_warned("wage", r#","wage":5000"#);
    }

    #[test]
    fn a_clubless_players_contract_start_is_warned_about() {
        assert_clubless_field_is_warned("contractStart", r#","contractStart":"2026-07-01""#);
    }

    #[test]
    fn a_clubless_players_contract_end_is_warned_about() {
        assert_clubless_field_is_warned("contractEnd", r#","contractEnd":"2028-06-30""#);
    }

    #[test]
    fn a_clubless_players_contract_length_is_warned_about() {
        assert_clubless_field_is_warned("contractLength", r#","contractLength":2"#);
    }

    #[test]
    fn a_clubless_players_youth_flag_is_warned_about() {
        assert_clubless_field_is_warned("youth", r#","youth":true"#);
    }

    /// Given a club-less player with no contract fields, and a clubbed player with all of them
    /// When the warnings are listed
    /// Then there are none: only a field that cannot apply is reported.
    #[test]
    fn a_bare_free_agent_and_a_clubbed_contract_are_silent() {
        let bare = free_agent_json("");
        let clubbed = r#"{"schema":"player","id":"p2","club":"club-x","firstName":"A","lastName":"B",
            "nationality":"ENG","position":"Striker","dateOfBirth":"1990-01-01","overall":70,
            "wage":5000,"contractStart":"2026-07-01","contractEnd":"2028-06-30","youth":true}"#;

        let warnings = warnings_for(
            "silent",
            &[("players/a.json", &bare), ("players/b.json", clubbed)],
        );

        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// Given a package that defines no country
    /// When it is validated
    /// Then there is no warning.
    #[test]
    fn a_package_without_countries_is_silent() {
        assert!(warnings_for("none", &[]).is_empty());
    }

    const ENG_POOL: &str = r#""ENG": { "first_names": ["Tom"], "last_names": ["Smith"] }"#;
    const BRA_POOL: &str = r#""BRA": { "first_names": ["Joao"], "last_names": ["Silva"] }"#;

    fn names_file(pools: &str) -> String {
        format!(r#"{{ "schema": "names", "pools": {{ {pools} }} }}"#)
    }

    /// Given two files of one package that each give the pool for England
    /// When the warnings are listed
    /// Then one names the country, the later file and the earlier one: the later replaces it.
    #[test]
    fn a_country_given_a_name_pool_twice_is_warned_about() {
        let (a, b) = (names_file(ENG_POOL), names_file(ENG_POOL));

        let warnings = warnings_for("pool-twice", &[("names/a.json", &a), ("names/b.json", &b)]);

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].code, REPEATED_NAME_POOL);
        assert_eq!(warnings[0].file, "names/b.json");
        assert!(
            warnings[0]
                .params
                .contains(&("country".into(), "ENG".into()))
        );
        assert!(
            warnings[0]
                .params
                .contains(&("first".into(), "names/a.json".into()))
        );
    }

    /// Given files that give different countries, and one file whose `pools` and `items` both name
    ///       England (the documented order inside a file)
    /// When the warnings are listed
    /// Then there is none: only a country given by two files is reported.
    #[test]
    fn different_countries_and_a_pools_items_overlap_in_one_file_are_silent() {
        let (a, b) = (names_file(ENG_POOL), names_file(BRA_POOL));
        let overlap = format!(
            r#"{{ "schema": "names", "pools": {{ {ENG_POOL} }}, "items": [ {{ "pools": {{ {ENG_POOL} }} }} ] }}"#
        );

        let apart = warnings_for("pool-apart", &[("names/a.json", &a), ("names/b.json", &b)]);
        let within = warnings_for("pool-within", &[("names/c.json", &overlap)]);

        assert!(
            apart.is_empty() && within.is_empty(),
            "{apart:?} {within:?}"
        );
    }

    fn orphan_warnings_for(tag: &str, files: &[(&str, &str)]) -> Vec<PackageError> {
        let dir = package_dir(tag);
        for (rel, contents) in files {
            write(&dir, rel, contents);
        }
        let (package, _errors) = load_world_package(&dir);
        let warnings = orphaned_asset_warnings(&package, &dir);
        std::fs::remove_dir_all(&dir).ok();
        warnings
    }

    const TEAM_WITH_LOGO: (&str, &str) = (
        "teams/a.json",
        r##"{"schema":"team","id":"fc-a","name":"A FC","city":"X","country":"ENG","colors":{"primary":"#000000","secondary":"#ffffff"},"logo":"assets/images/team/fc-a.png"}"##,
    );

    /// Given a club whose logo sits in its kind's folder, a player's photo, and the old-way
    ///       file a re-pick replaced beside them
    /// When the package's assets are checked
    /// Then only the replaced file is warned about, by its path: pack ships it although nothing
    ///      points at it (#1281)
    #[test]
    fn an_asset_nothing_references_is_warned_about() {
        let warnings = orphan_warnings_for(
            "orphan",
            &[
                TEAM_WITH_LOGO,
                (
                    "players/p1.json",
                    r#"{"schema":"player","id":"p1","name":"P One","club":"fc-a","nationality":"ENG","position":"Striker","overall":70,"photo":"assets/images/player/p1.png"}"#,
                ),
                ("assets/images/team/fc-a.png", "club logo"),
                ("assets/images/player/p1.png", "player photo"),
                ("assets/images/fc-a.png", "the replaced logo"),
            ],
        );

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].code, UNUSED_ASSET);
        assert_eq!(warnings[0].file, "assets/images/fc-a.png");
        assert!(
            warnings[0]
                .params
                .contains(&("asset".into(), "assets/images/fc-a.png".into()))
        );
    }

    /// Given one legacy-named file two entities still point at (a club and a competition)
    /// When the package's assets are checked
    /// Then it is used and not warned about, however old its name looks.
    #[test]
    fn an_asset_several_entities_reference_is_not_warned_about() {
        let warnings = orphan_warnings_for(
            "shared-asset",
            &[
                (
                    "teams/a.json",
                    r##"{"schema":"team","id":"fc-a","name":"A FC","city":"X","country":"ENG","colors":{"primary":"#000000","secondary":"#ffffff"},"logo":"assets/images/shared.png"}"##,
                ),
                (
                    "competitions/cup.json",
                    r#"{"schema":"competition","id":"cup","name":"Cup","type":"Cup","scope":"Domestic","format":{"kind":"Knockout"},"participants":{"explicit":["fc-a"]},"logo":"assets/images/shared.png"}"#,
                ),
                ("assets/images/shared.png", "shared badge"),
            ],
        );

        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// Given a package whose manifest names its logo
    /// When its assets are checked
    /// Then there is no warning: the manifest's own picture is used.
    #[test]
    fn a_manifest_logo_is_not_warned_about() {
        let warnings = orphan_warnings_for(
            "manifest-logo",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"pkg","name":"Pkg","version":"1.0.0","license":"CC0-1.0","logo":"assets/images/logo.png"}"#,
                ),
                ("assets/images/logo.png", "package logo"),
            ],
        );

        assert!(warnings.is_empty(), "{warnings:?}");
    }

    fn package_with_logo(logo: &str) -> WorldPackage {
        let mut package = WorldPackage::default();
        let meta = package.meta.get_or_insert_default();
        meta.id = "pkg".into();
        meta.logo = Some(logo.into());
        package
    }

    /// Given a disk that opens a logo in another case, when the reference is
    /// qualified, then only the other image is unused.
    #[test]
    fn an_asset_referenced_in_another_case_is_not_warned_about() {
        let package = package_with_logo("pkg//assets/./logo.png");
        let files = vec!["assets/Logo.png".into(), "assets/old.png".into()];

        let warnings = unused_asset_warnings(&package, files, |path| path == "assets/logo.png");

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].file, "assets/old.png");
    }

    /// Given two files differing only in case, when one is named exactly,
    /// then the other is still unused.
    #[test]
    fn an_exact_reference_uses_only_the_file_with_that_spelling() {
        let package = package_with_logo("assets/logo.png");
        let files = vec!["assets/logo.png".into(), "assets/Logo.png".into()];

        let warnings = unused_asset_warnings(&package, files, |_| true);

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].file, "assets/Logo.png");
    }

    /// Given a case-sensitive disk, when the spelling in the package does
    /// not exist, then the differently cased file is unused.
    #[test]
    fn a_missing_reference_does_not_use_a_file_in_another_case() {
        let package = package_with_logo("assets/logo.png");
        let files = vec!["assets/Logo.png".into()];

        let warnings = unused_asset_warnings(&package, files, |_| false);

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].file, "assets/Logo.png");
    }

    /// Given a logo under assets, when its only reference goes through a
    /// parent directory, then the game rejects the reference and the file is unused.
    #[test]
    fn a_parent_component_does_not_count_as_used() {
        let dir = package_dir("parent-component");
        write(&dir, "assets/logo.png", "logo");
        let package = package_with_logo("assets/../assets/logo.png");

        let warnings = orphaned_asset_warnings(&package, &dir);
        std::fs::remove_dir_all(&dir).unwrap();

        assert!(asset_references(&package).is_empty());
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].code, UNUSED_ASSET);
        assert_eq!(warnings[0].file, "assets/logo.png");
    }

    /// Given a package with no assets folder at all
    /// When its assets are checked
    /// Then there is no warning: there is nothing to ship.
    #[test]
    fn a_package_without_an_assets_folder_is_silent() {
        let warnings = orphan_warnings_for(
            "no-assets",
            &[(
                "package.json",
                r#"{"schema":"world","id":"pkg","name":"Pkg","version":"1.0.0","license":"CC0-1.0"}"#,
            )],
        );

        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// Given a club logo referenced through a `.` component (`assets/./images/...`)
    /// When the package's assets are checked
    /// Then the file it names on disk is used, not warned about as unused.
    #[test]
    fn a_reference_with_a_dot_component_still_counts_as_used() {
        let warnings = orphan_warnings_for(
            "dot-component",
            &[
                (
                    "teams/a.json",
                    r##"{"schema":"team","id":"fc-a","name":"A FC","city":"X","country":"ENG","colors":{"primary":"#000000","secondary":"#ffffff"},"logo":"assets/./images/team/fc-a.png"}"##,
                ),
                ("assets/images/team/fc-a.png", "club logo"),
            ],
        );

        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// Given a club logo referenced by a rooted path, which the game drops at load
    /// When the package's assets are checked
    /// Then the file is warned about as unused: normalising must never turn an invalid
    ///      reference into a valid one (#1281)
    #[test]
    fn a_rooted_reference_does_not_count_as_used() {
        let warnings = orphan_warnings_for(
            "rooted-ref",
            &[
                (
                    "teams/a.json",
                    r##"{"schema":"team","id":"fc-a","name":"A FC","city":"X","country":"ENG","colors":{"primary":"#000000","secondary":"#ffffff"},"logo":"/assets/images/team/fc-a.png"}"##,
                ),
                ("assets/images/team/fc-a.png", "club logo"),
            ],
        );

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].code, UNUSED_ASSET);
        assert_eq!(warnings[0].file, "assets/images/team/fc-a.png");
    }

    /// Given an assets folder that cannot be listed
    /// When it is walked
    /// Then the walk reports itself incomplete instead of an empty, successful scan.
    #[test]
    fn an_unlistable_assets_folder_reports_an_incomplete_scan() {
        let missing =
            std::env::temp_dir().join(format!("ofm-warn-missing-{}", uuid::Uuid::new_v4()));
        let mut files = Vec::new();

        let complete = collect_asset_files(
            &missing,
            &missing,
            &mut files,
            &mut std::collections::HashSet::new(),
        );

        assert!(!complete);
        assert!(files.is_empty(), "{files:?}");
    }

    /// Given package definitions kept under `assets/` (the loader discovers them recursively,
    /// wherever they sit)
    /// When the package's assets are checked
    /// Then the data files are not warned about as unused pictures, however they are named
    ///      (#1281)
    #[test]
    fn package_data_under_assets_is_not_warned_about() {
        let dir = package_dir("data-under-assets");
        write(
            &dir,
            "assets/package.json",
            r#"{"schema":"world","id":"pkg","name":"Package A","version":"1.0.0","license":"CC0-1.0"}"#,
        );
        write(&dir, "assets/teams.json", TEAM_WITH_LOGO.1);
        write(&dir, "assets/players.yaml", "schema: player\nitems: []");
        write(&dir, "assets/staff.YML", "schema: staff\nitems: []");
        write(&dir, "assets/translations.en.json", "{}");
        write(&dir, "assets/images/orphan.png", "unused");
        let (package, errors) = load_world_package(&dir);

        let warnings = orphaned_asset_warnings(&package, &dir);
        std::fs::remove_dir_all(&dir).unwrap();

        assert!(errors.is_empty(), "{errors:?}");
        assert!(package.meta.is_some());
        assert_eq!(package.teams.len(), 1);
        assert!(package.extra_translations.contains_key("en"));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].file, "assets/images/orphan.png");
    }

    /// Given a file named only `.json`, when the loader skips it because it
    /// has no extension, then the asset scan reports the unused file.
    #[test]
    fn a_dotfile_named_json_is_not_package_data() {
        let warnings = orphan_warnings_for("dotfile", &[("assets/.json", "unused")]);

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].code, UNUSED_ASSET);
        assert_eq!(warnings[0].file, "assets/.json");
    }

    /// Given a club logo referenced qualified with a repeated separator
    ///       (`pkg//assets/images/...`, the owning package's id prefixed by the runtime)
    /// When the package's assets are checked
    /// Then the file is used, not warned about: only a reference rooted in the original
    ///      value is invalid (#1281)
    #[test]
    fn a_qualified_reference_with_a_repeated_separator_still_counts_as_used() {
        let warnings = orphan_warnings_for(
            "qualified-separator",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"pkg","name":"Pkg","version":"1.0.0","license":"CC0-1.0"}"#,
                ),
                (
                    "teams/a.json",
                    r##"{"schema":"team","id":"fc-a","name":"A FC","city":"X","country":"ENG","colors":{"primary":"#000000","secondary":"#ffffff"},"logo":"pkg//assets/images/team/fc-a.png"}"##,
                ),
                ("assets/images/team/fc-a.png", "club logo"),
            ],
        );

        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// Given a link to a logo, when the package names only the target,
    /// then the link ships as a separate unused file.
    #[cfg(unix)]
    #[test]
    fn a_link_to_a_used_logo_is_unused() {
        let dir = package_dir("linked-logo");
        write(&dir, "assets/logo.png", "logo");
        std::os::unix::fs::symlink("logo.png", dir.join("assets/alias.png")).unwrap();
        let package = package_with_logo("assets/logo.png");

        let warnings = orphaned_asset_warnings(&package, &dir);
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].code, UNUSED_ASSET);
        assert_eq!(warnings[0].file, "assets/alias.png");
    }

    /// Given a link to a folder, when the package names the original logo,
    /// then the copy under the linked folder is unused.
    #[cfg(unix)]
    #[test]
    fn a_linked_folder_has_its_own_unused_copy_of_a_used_logo() {
        let dir = package_dir("linked-folder");
        write(&dir, "assets/images/logo.png", "logo");
        std::os::unix::fs::symlink("images", dir.join("assets/alias")).unwrap();
        let package = package_with_logo("assets/images/logo.png");

        let warnings = orphaned_asset_warnings(&package, &dir);
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].code, UNUSED_ASSET);
        assert_eq!(warnings[0].file, "assets/alias/logo.png");
    }

    /// Given unused files reached only through symbolic links (a linked file and a linked
    ///       folder), as pack's export follows them
    /// When the package's assets are checked
    /// Then both are warned about by their link paths, and the scan reports itself complete
    ///      (#1281)
    #[cfg(unix)]
    #[test]
    fn linked_assets_are_scanned_like_pack_ships_them() {
        let dir = package_dir("linked-assets");
        write(&dir, "assets/images/real.png", "real but unused");
        std::fs::create_dir_all(dir.join("art")).unwrap();
        std::fs::write(dir.join("art/linked.png"), b"linked").unwrap();
        std::os::unix::fs::symlink(
            dir.join("art/linked.png"),
            dir.join("assets/images/linked.png"),
        )
        .unwrap();
        std::os::unix::fs::symlink(dir.join("art"), dir.join("assets/linked-dir")).unwrap();
        let (package, _errors) = load_world_package(&dir);

        let warnings = orphaned_asset_warnings(&package, &dir);
        std::fs::remove_dir_all(&dir).ok();

        let warned: Vec<&str> = warnings.iter().map(|w| w.file.as_str()).collect();
        assert!(warned.contains(&"assets/images/linked.png"), "{warnings:?}");
        assert!(
            warned.contains(&"assets/linked-dir/linked.png"),
            "{warnings:?}"
        );
        assert!(
            warnings.iter().all(|w| w.code == UNUSED_ASSET),
            "a followed link is a complete scan: {warnings:?}"
        );
    }

    /// Given a folder under `assets/` and a sibling link to it, both shipped by pack
    /// When the package's assets are checked
    /// Then files nothing references are warned about under both packed paths, not skipped as
    ///      though the second link were a cycle (#1281)
    #[cfg(unix)]
    #[test]
    fn sibling_links_to_one_folder_warn_for_each_packed_path() {
        let dir = package_dir("alias-assets");
        write(&dir, "assets/real/inner.png", "unused");
        std::os::unix::fs::symlink(dir.join("assets/real"), dir.join("assets/alias")).unwrap();
        let (package, _errors) = load_world_package(&dir);

        let warnings = orphaned_asset_warnings(&package, &dir);
        std::fs::remove_dir_all(&dir).ok();

        let warned: Vec<&str> = warnings.iter().map(|w| w.file.as_str()).collect();
        assert!(warned.contains(&"assets/real/inner.png"), "{warnings:?}");
        assert!(warned.contains(&"assets/alias/inner.png"), "{warnings:?}");
        assert!(
            warnings.iter().all(|w| w.code == UNUSED_ASSET),
            "{warnings:?}"
        );
    }

    /// Given an entry under `assets/` whose metadata cannot be read (a dangling link)
    /// When the package's assets are checked
    /// Then the scan says it was incomplete instead of reporting a clean folder (#1281)
    #[cfg(unix)]
    #[test]
    fn a_dangling_asset_entry_reports_an_incomplete_scan() {
        let dir = package_dir("dangling-entry");
        write(&dir, "assets/images/real.png", "unused");
        std::os::unix::fs::symlink(
            dir.join("no-such-file"),
            dir.join("assets/images/dangling.png"),
        )
        .unwrap();
        let (package, _errors) = load_world_package(&dir);

        let warnings = orphaned_asset_warnings(&package, &dir);
        std::fs::remove_dir_all(&dir).ok();

        assert!(
            warnings.iter().any(|w| w.code == ASSET_SCAN_INCOMPLETE),
            "{warnings:?}"
        );
    }

    /// Given an `assets` entry that is a link to a missing target
    /// When the package's assets are checked
    /// Then the scan reports itself incomplete instead of treating the dangling link as absent
    ///      (#1281)
    #[cfg(unix)]
    #[test]
    fn a_dangling_assets_link_reports_an_incomplete_scan() {
        let dir = package_dir("dangling-assets");
        std::os::unix::fs::symlink(dir.join("no-such-dir"), dir.join("assets")).unwrap();
        let (package, _errors) = load_world_package(&dir);

        let warnings = orphaned_asset_warnings(&package, &dir);
        std::fs::remove_dir_all(&dir).ok();

        assert!(
            warnings.iter().any(|w| w.code == ASSET_SCAN_INCOMPLETE),
            "{warnings:?}"
        );
    }
}
