use domain::date::Moment;
use log::{info, warn};
use std::sync::Arc;
use tauri::Manager as TauriManager;
use tauri::State;

use ofm_core::state::StateManager;

const EXPORTED_WORLD_NAME_KEY: &str = "be.msg.world.exportedName";
const EXPORTED_WORLD_DESCRIPTION_KEY: &str = "be.msg.world.exportedDescription";
const RANDOM_WORLD_NAME_KEY: &str = "be.msg.world.randomName";
const RANDOM_WORLD_DESCRIPTION_KEY: &str = "be.msg.world.randomDescription";
const TEAM_COUNT_PARAM: &str = "teamCount";

fn backend_text_with_param(key: &str, param_name: &str, param_value: impl ToString) -> String {
    let mut text = String::from(key);
    text.push('?');
    text.push_str(param_name);
    text.push('=');
    text.push_str(&param_value.to_string());
    text
}

pub fn export_world_database_internal(
    state: &StateManager,
    export_path: &std::path::Path,
) -> Result<String, String> {
    let game = state
        .get_game(|g| g.clone())
        .ok_or("be.error.noActiveGameSession".to_string())?;
    let stats = state
        .get_stats_state(|stats| stats.clone())
        .unwrap_or_default();
    let mut managers = game.managers.clone();
    if let Some(existing) = managers
        .iter_mut()
        .find(|manager| manager.id == game.manager_id)
    {
        *existing = game.manager.clone();
    } else {
        managers.push(game.manager.clone());
    }

    let snapshot_time = game.clock.now();
    let world = ofm_core::generator::WorldData {
        name: EXPORTED_WORLD_NAME_KEY.to_string(),
        description: backend_text_with_param(
            EXPORTED_WORLD_DESCRIPTION_KEY,
            TEAM_COUNT_PARAM,
            game.teams.len(),
        ),
        teams: ofm_core::transfers::teams_for_world_snapshot(&game),
        players: game.players.clone(),
        staff: game.staff.clone(),
        managers,
        retired_managers: game.retired_managers.clone(),
        retired_players: game.retired_players.clone(),
        competitions: game.competitions.clone(),
        competition_definitions: None,
        national_teams: game.national_teams.clone(),
        regions: Vec::new(),
        default_followed_regions: game.followed_region_ids.clone(),
        default_followed_competitions: game.followed_competition_ids.clone(),
        league: game.league.clone(),
        news: game.news.clone(),
        stats,
        world_history: game.world_history.clone(),
        metadata: ofm_core::generator::WorldDataMetadata {
            format_version: 2,
            world_id: format!(
                "world-export-{}-{}",
                game.manager.id,
                snapshot_time.unix_seconds()
            ),
            kind: ofm_core::generator::WorldDataKind::HistoricalSnapshot,
            base_year: Some(game.clock.start_date.day().year()),
            snapshot_date: Some(snapshot_time.to_rfc3339_offset()),
        },
        extra_translations: game.extra_translations.clone(),
        build_notices: Vec::new(),
        anonymous_club_ids: std::collections::HashSet::new(),
        generation_seed: None,
    };

    ofm_core::generator::export_world_package(&world, export_path)
        .map_err(|_| "be.error.worldWriteFileFailed".to_string())
}

fn write_database_json_to_dir(db_dir: &std::path::Path, json: &str) -> Result<String, String> {
    std::fs::create_dir_all(db_dir).map_err(|_| "be.error.worldWriteDatabaseFailed".to_string())?;

    let world = ofm_core::generator::load_world_from_json(json)?;
    let normalized_json = ofm_core::generator::export_world_to_json(&world)?;

    let filename = format!(
        "imported_{}.json",
        Moment::from(std::time::SystemTime::now()).file_stamp_seconds()
    );
    let path = db_dir.join(filename);
    std::fs::write(&path, normalized_json)
        .map_err(|_| "be.error.worldWriteDatabaseFailed".to_string())?;
    Ok(path.to_string_lossy().to_string())
}

/// List available world databases (built-in random + any user JSON files).
#[tauri::command]
pub fn list_world_databases(
    app_handle: tauri::AppHandle,
) -> Result<Vec<ofm_core::generator::WorldDatabaseInfo>, String> {
    info!("[cmd] list_world_databases");
    use ofm_core::generator::WorldDatabaseInfo;

    // Always include the built-in random option. Counts mirror the standard
    // generation config used by generate_world_data(None): 440 clubs with
    // 22-man squads (= 9,680 players). Keep in sync if that config changes.
    let mut databases = vec![WorldDatabaseInfo {
        id: "random".to_string(),
        name: RANDOM_WORLD_NAME_KEY.to_string(),
        description: backend_text_with_param(RANDOM_WORLD_DESCRIPTION_KEY, TEAM_COUNT_PARAM, 440),
        team_count: 440,
        player_count: 9_680,
        history_mode: "generated".to_string(),
        base_year: None,
        snapshot_date: None,
        source: "builtin".to_string(),
        path: String::new(),
    }];

    // Scan bundled databases directory (next to the executable / in resources)
    if let Ok(resource_dir) = app_handle.path().resource_dir() {
        let bundled_dir = resource_dir.join("databases");
        let mut bundled = ofm_core::generator::scan_world_databases(&bundled_dir);
        for db in &mut bundled {
            db.source = "builtin".to_string();
        }
        databases.extend(bundled);
    }

    // Scan user databases directory in app data
    if let Ok(app_data_dir) = app_handle.path().app_data_dir() {
        let user_dir = app_data_dir.join("databases");
        let user_dbs = ofm_core::generator::scan_world_databases(&user_dir);
        databases.extend(user_dbs);
    }

    Ok(databases)
}

/// Export the current world data to a JSON file so it can be shared/reused.
#[tauri::command]
pub fn export_world_database(
    state: State<'_, Arc<StateManager>>,
    export_path: String,
) -> Result<String, String> {
    info!("[cmd] export_world_database: path={}", export_path);
    export_world_database_internal(&state, std::path::Path::new(&export_path))
}

/// Write imported world database JSON to the user's databases directory.
/// Returns the full path so the frontend can pass it to start_new_game.
#[tauri::command]
pub fn write_temp_database(app_handle: tauri::AppHandle, json: String) -> Result<String, String> {
    info!("[cmd] write_temp_database: json_len={}", json.len());
    let app_data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    let db_dir = app_data_dir.join("databases");
    write_database_json_to_dir(&db_dir, &json)
}

/// Where a package's extracted artwork lives.
///
/// Kept beside the installed archives rather than inside `packages/` so a
/// directory listing of installed `.ofm` files stays a list of files. Allowed by
/// the asset protocol scope in `tauri.conf.json`, which is what lets the webview
/// load these files at all.
pub fn package_assets_dir(app_handle: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let app_data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    Ok(app_data_dir.join("package-assets"))
}

pub(crate) fn packages_dir(app_handle: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let app_data_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    Ok(app_data_dir.join("packages"))
}

fn package_info_from_path(
    path: &std::path::Path,
    include_logo: bool,
) -> Option<ofm_core::generator::PackageInfo> {
    let meta = ofm_core::generator::read_package_manifest_from_ofm(path)?;
    let id = if meta.id.is_empty() {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string()
    } else {
        meta.id.clone()
    };

    let (package, errors) = if include_logo {
        ofm_core::generator::load_world_package_from_ofm(path)
    } else {
        ofm_core::generator::package::load_world_package_definitions_from_ofm(path)
    };
    if !errors.is_empty() {
        return None;
    }
    let logo_data_url = if include_logo {
        meta.logo
            .as_deref()
            .and_then(|logo| ofm_core::generator::read_logo_from_ofm(path, logo))
    } else {
        None
    };
    Some(ofm_core::generator::PackageInfo {
        id,
        name: meta.name,
        version: meta.version,
        author: meta.author,
        description: meta.description,
        license: meta.license,
        game_min_version: meta.game_min_version,
        package_type: meta.package_type,
        team_count: package.teams.len(),
        player_count: package.players.len(),
        competition_count: package.competitions.len(),
        name_pool_count: package.name_pool_count(),
        country_count: package.countries.len(),
        confederation_count: package.confederations.len(),
        installed_path: path.to_string_lossy().to_string(),
        logo_data_url,
    })
}

/// Refuse a package that requires a newer game than this one, or whose requirement cannot be read.
/// An empty one means any version.
///
/// A nightly meets a plain release requirement as the release it was built from: its app version
/// `0.3.0-nightly.412` exists so the updater ranks runs (#583), and semver puts it below `0.3.0`,
/// which would make a nightly refuse the packages its own World Editor makes. A requirement that
/// names a pre-release (`0.3.0-nightly.500`) is compared with the full version, run and all.
fn check_game_min_version(
    game_min_version: &str,
    game_version: &semver::Version,
) -> Result<(), String> {
    let Some(required) = ofm_core::generator::required_game_version(game_min_version)
        .map_err(|error| super::game::first_package_error_message(&[error]))?
    else {
        return Ok(());
    };
    let compared = if required.pre.is_empty() {
        semver::Version::new(game_version.major, game_version.minor, game_version.patch)
    } else {
        game_version.clone()
    };
    if compared >= required {
        Ok(())
    } else {
        Err("be.error.package.versionTooOld".to_string())
    }
}

/// Install a `.ofm` package file into the user's packages directory.
#[tauri::command]
pub fn install_package(
    app_handle: tauri::AppHandle,
    path: String,
) -> Result<ofm_core::generator::PackageInfo, String> {
    info!("[cmd] install_package: path={}", path);
    install_package_internal(
        std::path::Path::new(&path),
        &packages_dir(&app_handle)?,
        package_assets_dir(&app_handle).ok().as_deref(),
        &app_handle.package_info().version,
    )
}

fn stage_archive(
    src: &std::path::Path,
    packages_dir: &std::path::Path,
) -> Result<tempfile::NamedTempFile, String> {
    use ofm_core::generator::MAX_ARCHIVE_BYTES;
    use std::io::Read;

    let failed = |_| "be.error.package.installFailed".to_string();
    std::fs::create_dir_all(packages_dir).map_err(failed)?;
    let source = std::fs::File::open(src).map_err(|_| "be.error.package.readFailed".to_string())?;
    // A non-.ofm suffix keeps incomplete downloads out of the library. Staging
    // beside the destination allows one atomic rename, even on a reinstall.
    let mut staged = tempfile::Builder::new()
        .suffix(".tmp")
        .tempfile_in(packages_dir)
        .map_err(failed)?;
    let bytes =
        std::io::copy(&mut source.take(MAX_ARCHIVE_BYTES + 1), &mut staged).map_err(failed)?;
    if bytes > MAX_ARCHIVE_BYTES {
        return Err("be.error.package.archiveTooLarge".to_string());
    }
    staged.as_file().sync_all().map_err(failed)?;
    Ok(staged)
}

fn install_package_internal(
    src: &std::path::Path,
    packages_dir: &std::path::Path,
    assets_root: Option<&std::path::Path>,
    game_version: &semver::Version,
) -> Result<ofm_core::generator::PackageInfo, String> {
    // Validation also accepts project directories. Only archives can be installed.
    if !src.is_file() {
        return Err("be.error.package.noManifest".to_string());
    }
    if src
        .metadata()
        .is_ok_and(|m| m.len() > ofm_core::generator::MAX_ARCHIVE_BYTES)
    {
        return Err("be.error.package.archiveTooLarge".to_string());
    }

    let staged = stage_archive(src, packages_dir)?;
    // Only a new install gets the CLI's full checks. Installed archives can predate
    // the manifest requirements and must remain visible and playable.
    let (mut package, errors) =
        ofm_core::generator::check_world_package_on_bases(staged.path(), &[]);
    if let Some(meta) = &package.meta {
        check_game_min_version(&meta.game_min_version, game_version)?;
    }
    if !errors.is_empty() {
        return Err(super::game::first_package_error_message(&errors));
    }
    let meta = package
        .meta
        .take()
        .ok_or_else(|| "be.error.package.noManifest".to_string())?;
    let id = meta.id;

    let dest = packages_dir.join(format!("{id}.ofm"));
    staged
        .persist(&dest)
        .map_err(|_| "be.error.package.installFailed".to_string())?;

    // Land the artwork now, so "extracted assets exist" tracks "package is
    // installed" and nothing else. World creation extracts too, but a save
    // stores already-qualified paths and reloads without ever going through
    // that path — so a package uninstalled and reinstalled after the save was
    // made would otherwise leave every club in it on a generated crest forever.
    // Best effort, exactly as at world load: the world still plays without art.
    if let Some(assets_root) = assets_root {
        extract_assets_for_package(&dest, assets_root, &id);
    }

    let logo_data_url = meta
        .logo
        .as_deref()
        .and_then(|logo| ofm_core::generator::read_logo_from_ofm(&dest, logo));
    Ok(ofm_core::generator::PackageInfo {
        id,
        name: meta.name,
        version: meta.version,
        author: meta.author,
        description: meta.description,
        license: meta.license,
        game_min_version: meta.game_min_version,
        package_type: meta.package_type,
        team_count: package.teams.len(),
        player_count: package.players.len(),
        competition_count: package.competitions.len(),
        name_pool_count: package.name_pool_count(),
        country_count: package.countries.len(),
        confederation_count: package.confederations.len(),
        installed_path: dest.to_string_lossy().to_string(),
        logo_data_url,
    })
}

/// List all installed `.ofm` packages in the user's packages directory.
#[tauri::command]
pub fn list_installed_packages(
    app_handle: tauri::AppHandle,
) -> Result<Vec<ofm_core::generator::PackageInfo>, String> {
    info!("[cmd] list_installed_packages");
    let packages_dir = packages_dir(&app_handle)?;
    Ok(list_installed_packages_in(&packages_dir, true))
}

pub(crate) fn list_installed_packages_in(
    packages_dir: &std::path::Path,
    include_logo: bool,
) -> Vec<ofm_core::generator::PackageInfo> {
    if !packages_dir.exists() {
        return Vec::new();
    }
    let mut result = Vec::new();
    let Ok(entries) = std::fs::read_dir(packages_dir) else {
        return result;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("ofm") {
            if let Some(info) = package_info_from_path(&path, include_logo) {
                result.push(info);
            }
        }
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    result
}

/// Reject any package id that contains path separators or traversal tokens.
///
/// The rule itself lives in `ofm_core` so the editor and the CLI refuse the same
/// ids while the author can still change them; this wrapper only turns it into
/// the message the stack loader shows. That message names the id, because the
/// previous generic "invalid package" gave a modder nothing to act on (#414).
pub(crate) fn validate_package_id(id: &str) -> Result<(), String> {
    if ofm_core::generator::is_valid_package_id(id) {
        return Ok(());
    }
    Err(invalid_package_id_error(id))
}

fn invalid_package_id_error(id: &str) -> String {
    format!(
        "be.error.package.invalidPackageId?id={}",
        encode_param_value(id)
    )
}

/// Percent-encode the characters that would otherwise be read as query-string
/// structure by `parseBackendMessage` (`src/utils/backendI18n.ts`), which splits
/// on `?` and hands the rest to `URLSearchParams`.
///
/// Only these five matter: `%` first so its own escapes are not re-encoded, then
/// the separators, then `+` — which `URLSearchParams` decodes to a space. A
/// package id is author-controlled text, so it can contain any of them.
fn encode_param_value(value: &str) -> String {
    value
        .replace('%', "%25")
        .replace('&', "%26")
        .replace('=', "%3D")
        .replace('?', "%3F")
        .replace('+', "%2B")
}

/// Remove an installed package by id.
#[tauri::command]
pub fn uninstall_package(app_handle: tauri::AppHandle, id: String) -> Result<(), String> {
    info!("[cmd] uninstall_package: id={}", id);
    let packages_dir = packages_dir(&app_handle)?;
    let assets_root = package_assets_dir(&app_handle).ok();
    uninstall_package_from_dirs(&packages_dir, assets_root.as_deref(), &id)
}

fn uninstall_package_from_dirs(
    packages_dir: &std::path::Path,
    assets_root: Option<&std::path::Path>,
    id: &str,
) -> Result<(), String> {
    // Installation rejects unsafe ids now, but older builds could install one.
    // Match the literal archive filename in the directory listing rather than
    // joining the id into a path: `"."` must still find `..ofm`, while an id
    // containing path separators can never select a file outside this folder.
    let archive_name = format!("{id}.ofm");
    if single_child_path(packages_dir, &archive_name).is_none() {
        return Err(invalid_package_id_error(id));
    }
    match std::fs::read_dir(packages_dir) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry.map_err(|_| "be.error.package.installFailed".to_string())?;
                if entry.file_name() == std::ffi::OsStr::new(&archive_name) {
                    std::fs::remove_file(entry.path())
                        .map_err(|_| "be.error.package.installFailed".to_string())?;
                    break;
                }
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err("be.error.package.installFailed".to_string()),
    }
    // The archive is not the only thing on disk: its artwork was extracted
    // alongside it at world load. Leaving that behind would accumulate an
    // orphaned directory per package the user ever installed.
    // A legacy-invalid id may alias another directory on Windows (trailing
    // dots/spaces), or the shared root itself (`.`). Leave its old artwork
    // alone rather than risk deleting another package's assets.
    if ofm_core::generator::is_valid_package_id(id) {
        if let Some(assets_root) = assets_root {
            remove_package_assets(assets_root, id);
        }
    }
    Ok(())
}

/// Unpack a package's artwork into `<assets_root>/<id>/`. Best effort: a
/// package with no artwork produces no directory, and a failure here must not
/// block the install — the world plays, its clubs just keep generated crests.
fn extract_assets_for_package(ofm_path: &std::path::Path, assets_root: &std::path::Path, id: &str) {
    let Some(package_assets) = single_child_path(assets_root, id) else {
        warn!("[assets] refusing to extract assets for package id {id:?}");
        return;
    };
    // Replace, don't merge. Installing over an existing version is the normal
    // upgrade path, and a version that renamed or dropped a badge would
    // otherwise leave the old file in place — where a save's already-qualified
    // path still points at it, rendering artwork the package no longer ships.
    // If extraction then fails the club falls back to a generated crest, which
    // is the honest outcome; stale artwork is not.
    remove_package_assets(assets_root, id);
    match ofm_core::generator::extract_package_assets(ofm_path, &package_assets) {
        Ok(skipped) if !skipped.is_empty() => {
            warn!("[assets] {id}: {} asset entries skipped", skipped.len());
        }
        Err(err) => warn!("[assets] {id}: extraction failed: {err}"),
        _ => {}
    }
}

/// `<root>/<name>`, but only when `name` is exactly one ordinary path
/// component — so the result is strictly inside the root. Used for both
/// archive filenames and extracted asset directories.
///
/// Installation validates asset ids first. Uninstall also uses this guard on
/// archive filenames so old ids like `.` can be removed without accepting
/// traversal. For assets, `assets_root.join(".")` is the root itself, and a
/// recursive delete of it wiped every installed package's artwork (#470).
fn single_child_path(root: &std::path::Path, name: &str) -> Option<std::path::PathBuf> {
    use std::path::Component;
    let mut components = std::path::Path::new(name).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(component)), None) if component == name => {
            Some(root.join(component))
        }
        _ => None,
    }
}

/// Delete a package's extracted artwork. Best effort: a package with no assets
/// has no directory, and a failure here must not block the uninstall itself.
fn remove_package_assets(assets_root: &std::path::Path, id: &str) {
    let Some(dir) = single_child_path(assets_root, id) else {
        warn!("[assets] refusing to remove assets for package id {id:?}");
        return;
    };
    if dir.exists() {
        if let Err(err) = std::fs::remove_dir_all(&dir) {
            warn!("[assets] could not remove {}: {err}", dir.display());
        }
    }
}

/// Serialisable conflict info returned to the frontend.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ConflictInfo {
    pub severity: String,
    pub code: String,
    pub entity_kind: String,
    pub entity_id: String,
    pub packages: Vec<String>,
}

impl From<ofm_core::generator::StackConflict> for ConflictInfo {
    fn from(c: ofm_core::generator::StackConflict) -> Self {
        Self {
            severity: match c.severity {
                ofm_core::generator::ConflictSeverity::Warning => "warning".to_string(),
                ofm_core::generator::ConflictSeverity::Error => "error".to_string(),
            },
            code: c.code,
            entity_kind: c.entity_kind,
            entity_id: c.entity_id,
            packages: c.packages,
        }
    }
}

/// Validate a stack of installed packages by id and return any conflicts.
/// Called live from WorldSelect as the user adds/removes packages.
#[tauri::command]
pub fn check_package_stack(
    app_handle: tauri::AppHandle,
    package_ids: Vec<String>,
) -> Result<Vec<ConflictInfo>, String> {
    let packages_dir = packages_dir(&app_handle)?;
    let mut loaded = Vec::with_capacity(package_ids.len());
    for id in &package_ids {
        validate_package_id(id)?;
        let path = packages_dir.join(format!("{id}.ofm"));
        let (pkg, errors) = ofm_core::generator::load_world_package_from_ofm(&path);
        if !errors.is_empty() {
            return Err("be.error.package.invalid".to_string());
        }
        loaded.push(pkg);
    }
    let refs: Vec<&ofm_core::generator::WorldPackage> = loaded.iter().collect();
    let conflicts = ofm_core::generator::validate_package_stack(&refs)
        .into_iter()
        .map(ConflictInfo::from)
        .collect();
    Ok(conflicts)
}

/// A selectable football nation, mirrored from the backend's combined nation
/// catalog (`all_nations()` — World Cup pool + wider FIFA membership).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct NationInfo {
    pub code: String,
    pub name: String,
    pub region: String,
}

/// Every nation the game recognises (World Cup pool + wider FIFA membership).
/// This is the single source of truth for which nationalities are selectable in
/// the world editor / manager creation, so the frontend never offers a nation
/// the importer would reject (see #270). Codes match the frontend's ISO +
/// football-identity handling.
#[tauri::command]
pub fn get_nations() -> Vec<NationInfo> {
    ofm_core::nations::all_nations()
        .map(|nation| NationInfo {
            code: nation.code.to_string(),
            name: nation.name.to_string(),
            region: nation.region_id.to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        check_game_min_version, export_world_database_internal, validate_package_id,
        write_database_json_to_dir, EXPORTED_WORLD_NAME_KEY,
    };
    use domain::date::Day;
    use domain::league::League;
    use domain::manager::Manager;
    use domain::news::{NewsArticle, NewsCategory};
    use domain::player::{Player, PlayerAttributes, Position};
    use domain::stats::StatsState;
    use domain::team::Team;
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;
    use ofm_core::generator::{load_world_from_path, WorldData, WorldDataKind, WorldManifestV2};
    use ofm_core::state::StateManager;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempCommandDir {
        path: PathBuf,
    }

    impl TempCommandDir {
        fn new() -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock should be after unix epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("ofm-world-command-tests-{}", unique));
            fs::create_dir_all(&path).expect("temporary command dir should be created");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempCommandDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn sample_attrs() -> PlayerAttributes {
        PlayerAttributes {
            pace: 65,
            stamina: 65,
            strength: 65,
            agility: 65,
            passing: 65,
            shooting: 65,
            tackling: 65,
            dribbling: 65,
            defending: 65,
            positioning: 65,
            vision: 65,
            decisions: 65,
            composure: 65,
            aggression: 50,
            teamwork: 65,
            leadership: 50,
            handling: 20,
            reflexes: 20,
            aerial: 60,
        }
    }

    fn make_game() -> Game {
        let clock = GameClock::new(Day::from_ymd(2026, 7, 1).unwrap().midnight());
        let mut manager = Manager::new(
            "mgr-1".to_string(),
            "Ada".to_string(),
            "Lovelace".to_string(),
            "1980-01-01".to_string(),
            "British".to_string(),
        );
        manager.hire("team-1".to_string());

        let mut team = Team::new(
            "team-1".to_string(),
            "London FC".to_string(),
            "LFC".to_string(),
            "GB".to_string(),
            "London".to_string(),
            "London Arena".to_string(),
            50_000,
        );
        team.football_nation.clear();

        let mut player = Player::new(
            "player-1".to_string(),
            "J. Doe".to_string(),
            "John Doe".to_string(),
            "2000-01-01".to_string(),
            "GB".to_string(),
            Position::Midfielder,
            sample_attrs(),
        );
        player.team_id = Some("team-1".to_string());
        player.football_nation.clear();
        player.birth_country = None;

        Game::new(clock, manager, vec![team], vec![player], vec![], vec![])
    }

    /// Given a career that crossed New Year, when exported, then the opening year and snapshot time stay distinct.
    #[test]
    fn a_world_export_keeps_the_opening_year_and_the_exact_snapshot_time() {
        let dir = TempCommandDir::new();
        let path = dir.path().join("world.json");
        let state = StateManager::new();
        let mut game = make_game();
        let at = domain::date::Moment::parse_rfc3339("2027-01-01T00:00:00.125Z").unwrap();
        game.clock.current_date = at;
        state.set_game(game);

        export_world_database_internal(&state, &path).unwrap();
        let world = load_world_from_path(&path).unwrap();
        assert_eq!(world.metadata.world_id, "world-export-mgr-1-1798761600");
        assert_eq!(world.metadata.base_year, Some(2026));
        assert_eq!(
            world.metadata.snapshot_date.as_deref(),
            Some("2027-01-01T00:00:00.125+00:00")
        );
    }

    #[test]
    fn export_world_database_internal_writes_canonicalized_world_json() {
        let temp_dir = TempCommandDir::new();
        let export_path = temp_dir.path().join("world-export.json");
        let state = StateManager::new();
        let mut game = make_game();
        game.teams[0].football_nation.clear();
        game.players[0].football_nation.clear();
        game.players[0].birth_country = None;
        game.league = Some(League::new(
            "league-1".to_string(),
            "Open League".to_string(),
            2026,
            &[game.teams[0].id.clone()],
        ));
        game.news.push(NewsArticle::new(
            "news-1".to_string(),
            "Season underway".to_string(),
            "The campaign has begun.".to_string(),
            "World Feed".to_string(),
            "2026-07-01".to_string(),
            NewsCategory::SeasonPreview,
        ));
        game.world_history
            .upsert_rivalry("team-1", "team-2", 70, Some(2025));
        state.set_game(game);
        state.set_stats_state(StatsState::default());

        let written_path = export_world_database_internal(&state, &export_path).unwrap();
        let json = fs::read_to_string(&written_path).unwrap();
        let manifest: WorldManifestV2 = serde_json::from_str(&json).unwrap();
        let world = load_world_from_path(Path::new(&written_path)).unwrap();
        let raw_json: serde_json::Value = serde_json::from_str(&json).unwrap();

        assert_eq!(manifest.name, EXPORTED_WORLD_NAME_KEY);
        assert_eq!(
            world.description,
            "be.msg.world.exportedDescription?teamCount=1"
        );
        assert_eq!(world.teams[0].football_nation, "ENG");
        assert_eq!(world.players[0].football_nation, "ENG");
        assert_eq!(world.managers.len(), 1);
        assert_eq!(world.managers[0].football_nation, "ENG");
        assert_eq!(
            world.league.as_ref().map(|league| league.season),
            Some(2026)
        );
        assert_eq!(world.news.len(), 1);
        assert_eq!(world.world_history.rivalries.len(), 1);
        assert_eq!(world.metadata.kind, WorldDataKind::HistoricalSnapshot);
        assert_eq!(manifest.format_version, 2);
        assert!(!manifest.world_id.is_empty());
        assert!(raw_json.get("shards").is_some());
        assert!(raw_json.get("compatibility").is_some());
    }

    /// Given a purchase, a sale and an agreed fee, when the world is exported
    /// without the journal, then its opening limit reflects only settled fees
    /// and the career keeps its own limit.
    #[test]
    fn a_world_snapshot_preserves_unspent_transfer_room() {
        use ofm_core::finances::{post, CashKind};

        let dir = TempCommandDir::new();
        let state = StateManager::new();
        let mut game = make_game();
        game.teams[0].transfer_budget = 500_000;
        let today = game.clock.today();
        post(
            &mut game,
            "team-1",
            -300_000,
            CashKind::TransferFeeOut,
            today,
        )
        .unwrap();
        post(&mut game, "team-1", 100_000, CashKind::TransferFeeIn, today).unwrap();
        let mut seller = game.teams[0].clone();
        seller.id = "team-2".into();
        game.teams.push(seller);
        game.players[0].team_id = Some("team-2".into());
        game.players[0].transfer_offers.push(
            serde_json::from_value(serde_json::json!({
                "id": "agreed", "from_team_id": "team-1", "fee": 80_000, "wage_offered": 500,
                "date": "2026-07-01", "status": "PendingRegistration"
            }))
            .unwrap(),
        );
        state.set_game(game);

        let path = export_world_database_internal(&state, &dir.path().join("world.json")).unwrap();
        let world = load_world_from_path(Path::new(&path)).unwrap();

        assert_eq!(world.teams[0].transfer_budget, 300_000);
        assert_eq!(world.players[0].transfer_offers[0].fee, 80_000);
        assert_eq!(
            state.get_game(|live| live.teams[0].transfer_budget),
            Some(500_000)
        );
    }

    /// Given a career on 2 July 2032, a day after an update, with a player whose author priced him at
    ///       9,000,000 when he was worth 1,000,000, and who is valued at 5,000,000 by now
    /// When it is exported to a world file, and goes on in the world loaded from that file
    /// Then his value and what his price is measured from are the same, and the next update still
    ///      moves his price in proportion to that
    #[test]
    fn an_authors_price_outlives_an_export_and_the_career_that_goes_on() {
        use crate::commands::game::testkit::make_bootstrap_test_game;
        use domain::player::AuthoredValue;
        use ofm_core::generator::ReputationBasis;
        use ofm_core::world::build::{build_game_from_imported_world, PastHistory};

        let dir = TempCommandDir::new();
        let state = StateManager::new();
        let mut game = make_bootstrap_test_game();
        game.clock.advance_days(1);
        game.manager.hire("team1".to_string());
        game.teams[0].manager_id = Some(game.manager.id.clone());
        let id = game.players[0].id.clone();
        let anchor = AuthoredValue {
            value: 9_000_000,
            worth_at_start: 1_000_000,
        };
        game.players[0].market_value = 5_000_000;
        game.players[0].authored_value = Some(anchor);
        let (clock, manager) = (game.clock.clone(), game.manager.clone());
        state.set_game(game);

        let path = export_world_database_internal(&state, &dir.path().join("world.json")).unwrap();
        let world = load_world_from_path(Path::new(&path)).unwrap();
        let history = PastHistory {
            start_year: 2032,
            depth_years: 0,
        };
        let (mut resumed, stats) =
            build_game_from_imported_world(clock, manager, history, world, ReputationBasis::Stored);
        ofm_core::career::resume_career(&mut resumed, stats);

        let index = resumed.players.iter().position(|p| p.id == id).unwrap();
        assert_eq!(resumed.players[index].market_value, 5_000_000);
        assert_eq!(resumed.players[index].authored_value, Some(anchor));

        ofm_core::contracts::refresh_market_values(&mut resumed);

        // Born on 1 January 1990, so 42.
        let player = &resumed.players[index];
        let worth = ofm_core::contracts::player_worth(u32::from(player.ovr), 42);
        assert!(worth > 0 && worth != 1_000_000);
        assert_eq!(player.market_value, 9 * worth);
    }

    /// Given a game whose managers and retired players have been archived
    /// When the world is exported and loaded back
    /// Then both archives are in the exported world, not silently dropped.
    #[test]
    fn export_world_database_internal_keeps_the_archives() {
        let temp_dir = TempCommandDir::new();
        let export_path = temp_dir.path().join("world-export.json");
        let state = StateManager::new();
        let mut game = make_game();
        let mut retired_manager = domain::manager::Manager::new(
            "retired-boss".to_string(),
            "Old".to_string(),
            "Boss".to_string(),
            "1950-01-01".to_string(),
            "England".to_string(),
        );
        retired_manager.reputation = 640;
        game.retired_managers.push(retired_manager);
        let mut veteran = game.players[0].clone();
        veteran.id = "retired-veteran".to_string();
        game.retired_players
            .push(domain::retired_player::RetiredPlayer::from_player(
                &veteran,
                "2030-06-30",
                2030,
            ));
        state.set_game(game);
        state.set_stats_state(StatsState::default());

        let written_path = export_world_database_internal(&state, &export_path).unwrap();
        let world = load_world_from_path(Path::new(&written_path)).unwrap();

        assert_eq!(world.retired_managers.len(), 1);
        assert_eq!(world.retired_managers[0].reputation, 640);
        assert_eq!(world.retired_players.len(), 1);
        assert_eq!(world.retired_players[0].id, "retired-veteran");
    }

    #[test]
    fn export_world_database_internal_requires_active_game() {
        let temp_dir = TempCommandDir::new();
        let export_path = temp_dir.path().join("world-export.json");
        let state = StateManager::new();

        let result = export_world_database_internal(&state, &export_path);

        assert_eq!(result.unwrap_err(), "be.error.noActiveGameSession");
    }

    #[test]
    fn export_world_database_internal_returns_write_file_key_on_write_failure() {
        let temp_dir = TempCommandDir::new();
        let state = StateManager::new();
        state.set_game(make_game());

        let result = export_world_database_internal(&state, temp_dir.path());

        assert_eq!(result.unwrap_err(), "be.error.worldWriteFileFailed");
    }

    #[test]
    fn write_database_json_to_dir_normalizes_imported_world_json() {
        let temp_dir = TempCommandDir::new();
        let json = r##"
        {
          "name": "Legacy Import",
          "description": "Old GB import",
          "teams": [
            {
              "id": "team-1",
              "name": "London FC",
              "short_name": "LFC",
              "country": "GB",
              "city": "London",
              "stadium_name": "London Arena",
              "stadium_capacity": 50000,
              "finance": 1000000,
              "manager_id": null,
              "reputation": 500,
              "wage_budget": 100000,
              "transfer_budget": 250000,
              "season_income": 0,
              "season_expenses": 0,
              "formation": "4-4-2",
              "play_style": "Balanced",
              "training_focus": "Physical",
              "training_intensity": "Medium",
              "training_schedule": "Balanced",
              "founded_year": 1900,
              "colors": { "primary": "#ffffff", "secondary": "#000000" },
              "starting_xi_ids": [],
              "match_roles": { "captain": null, "vice_captain": null, "penalty_taker": null, "free_kick_taker": null, "corner_taker": null },
              "form": [],
              "history": []
            }
          ],
          "players": [
            {
              "id": "player-1",
              "match_name": "J. Doe",
              "full_name": "John Doe",
              "date_of_birth": "2000-01-01",
              "nationality": "GB",
              "position": "Midfielder",
              "natural_position": "Midfielder",
              "alternate_positions": [],
              "footedness": "Right",
              "weak_foot": 2,
              "attributes": {
                "pace": 70, "stamina": 70, "strength": 70, "agility": 70,
                "passing": 70, "shooting": 70, "tackling": 70, "dribbling": 70,
                "defending": 70, "positioning": 70, "vision": 70, "decisions": 70,
                "composure": 70, "aggression": 70, "teamwork": 70, "leadership": 70,
                "handling": 20, "reflexes": 20, "aerial": 60
              },
              "condition": 100,
              "morale": 100,
              "fitness": 75,
              "injury": null,
              "team_id": "team-1",
              "traits": [],
              "contract_end": null,
              "wage": 0,
              "market_value": 0,
              "stats": { "appearances": 0, "goals": 0, "assists": 0, "clean_sheets": 0, "yellow_cards": 0, "red_cards": 0, "avg_rating": 0.0, "minutes_played": 0 },
              "career": [],
              "training_focus": null,
              "transfer_listed": false,
              "loan_listed": false,
              "transfer_offers": [],
              "morale_core": { "manager_trust": 50, "unresolved_issue": null, "recent_treatment": null, "pending_promise": null, "talk_cooldown_until": null, "renewal_state": null }
            }
          ],
          "staff": []
        }
        "##;

        let written_path = write_database_json_to_dir(temp_dir.path(), json).unwrap();
        let stored_json = fs::read_to_string(&written_path).unwrap();
        let world: WorldData = serde_json::from_str(&stored_json).unwrap();

        assert_eq!(world.teams[0].football_nation, "ENG");
        assert_eq!(world.players[0].football_nation, "ENG");
    }

    #[test]
    fn write_database_json_to_dir_rejects_invalid_json() {
        let temp_dir = TempCommandDir::new();
        let result = write_database_json_to_dir(temp_dir.path(), "not valid json");

        assert_eq!(result.unwrap_err(), "be.error.worldParseFailed");
        let written_files = fs::read_dir(temp_dir.path()).unwrap().count();
        assert_eq!(written_files, 0);
    }

    /// Given pasted JSON that parses but is not a world (an unrelated object)
    /// When it is imported
    /// Then the import is refused with the parse key and nothing is written.
    #[test]
    fn write_database_json_to_dir_rejects_json_that_is_not_a_world() {
        let temp_dir = TempCommandDir::new();
        let result = write_database_json_to_dir(temp_dir.path(), r#"{"foo": 1}"#);

        assert_eq!(result.unwrap_err(), "be.error.worldParseFailed");
        assert_eq!(fs::read_dir(temp_dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn write_database_json_to_dir_returns_write_database_key_when_dir_cannot_be_created() {
        let temp_dir = TempCommandDir::new();
        let blocked_path = temp_dir.path().join("blocked-path");
        fs::write(&blocked_path, "occupied").expect("blocked path file should be created");

        let result = write_database_json_to_dir(&blocked_path, "{}");

        assert_eq!(result.unwrap_err(), "be.error.worldWriteDatabaseFailed");
    }

    #[test]
    fn removing_package_assets_deletes_only_that_package() {
        // Uninstalling has to take the extracted artwork with it, or every
        // package a user ever installed leaves a directory behind.
        let temp_dir = TempCommandDir::new();
        let root = temp_dir.path().join("package-assets");
        for id in ["going", "staying"] {
            let dir = root.join(id).join("assets/images");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("badge.png"), b"PNG").unwrap();
        }

        super::remove_package_assets(&root, "going");

        assert!(
            !root.join("going").exists(),
            "the package's assets should be gone"
        );
        assert!(
            root.join("staying/assets/images/badge.png").exists(),
            "another package's assets must be untouched",
        );
    }

    fn install_candidate(root: &Path, kind: &str, minimum: &str) -> PathBuf {
        let source = root.join("source");
        fs::create_dir_all(&source).unwrap();
        let manifest = serde_json::json!({
            "schema": "world", "id": "league", "name": "League", "version": "1.0.0",
            "license": "CC0-1.0", "formatVersion": 1, "packageType": kind,
            "gameMinVersion": minimum
        });
        fs::write(source.join("package.json"), manifest.to_string()).unwrap();
        let archive = root.join("candidate.ofm");
        ofm_core::generator::export_directory_to_ofm(&source, &archive).unwrap();
        archive
    }

    /// Given an archive with a newer schema and game requirement, when installed
    /// on an older game, then the author sees the version requirement first.
    #[test]
    fn install_reports_a_newer_game_before_unknown_content() {
        let temp = TempCommandDir::new();
        let root = temp.path();
        fs::create_dir(root.join("source")).unwrap();
        fs::write(
            root.join("source/future.json"),
            r#"{"schema":"future","id":"one"}"#,
        )
        .unwrap();
        let archive = install_candidate(root, "database", "2.0.0");
        let install = |version| {
            super::install_package_internal(&archive, &root.join("packages"), None, &game(version))
                .unwrap_err()
        };
        assert!(install("2.0.0").starts_with("be.error.package.unknownSchema"));
        assert_eq!(install("1.0.0"), "be.error.package.versionTooOld");
    }

    /// Given one package whose game version cannot be read
    /// When the installer, the command line check and the World Editor each look at it
    /// Then all three give the same refusal, and the editor still opens the package to correct it.
    #[test]
    fn an_unreadable_game_version_is_refused_alike_by_every_tool() {
        let temp = TempCommandDir::new();
        let root = temp.path();
        let archive = install_candidate(root, "database", "three");

        let refusal =
            super::install_package_internal(&archive, &root.join("packages"), None, &game("1.0.0"))
                .unwrap_err();
        let cli = ofm_core::generator::stack_check(&archive, &[]);
        let editor = crate::commands::package_editor::validate_package_project(
            root.join("source").to_string_lossy().into_owned(),
        )
        .expect("the editor opens the package");

        assert_eq!(
            refusal,
            "be.error.package.unreadableGameVersion?value=three"
        );
        assert_eq!(
            crate::commands::game::first_package_error_message(&cli.errors),
            refusal
        );
        assert_eq!(cli.errors.len(), 1);
        let editor: Vec<_> = editor
            .issues
            .iter()
            .map(|issue| format!("{}?value={}", issue.code, issue.params["value"]))
            .collect();
        assert_eq!(editor, [refusal]);
    }

    /// Given a selected archive already at its install path, when reinstalled,
    /// then its bytes survive and the library contains just that archive.
    #[test]
    fn reinstalling_the_installed_file_preserves_its_bytes() {
        let temp = TempCommandDir::new();
        let packages = temp.path().join("packages");
        fs::create_dir(&packages).unwrap();
        let archive = install_candidate(temp.path(), "database", "");
        let original = fs::read(&archive).unwrap();
        let installed = packages.join("league.ofm");
        fs::rename(archive, &installed).unwrap();
        super::install_package_internal(&installed, &packages, None, &game("1.0.0")).unwrap();
        assert_eq!(fs::read(installed).unwrap(), original);
        assert_eq!(fs::read_dir(&packages).unwrap().count(), 1);
    }

    /// Given an archive being installed, when its source changes, then the
    /// private copy stays intact and invisible until publication.
    #[test]
    fn a_staged_archive_is_independent_and_unlisted() {
        let temp = TempCommandDir::new();
        let packages = temp.path().join("packages");
        let archive = install_candidate(temp.path(), "database", "");
        let original = fs::read(&archive).unwrap();
        let staged = super::stage_archive(&archive, &packages).unwrap();
        fs::write(archive, b"changed").unwrap();
        assert_eq!(fs::read(staged.path()).unwrap(), original);
        assert!(super::list_installed_packages_in(&packages, false).is_empty());
    }

    /// Given a working installation, when a damaged replacement cannot be
    /// read, then the original archive is the only file left.
    #[test]
    fn a_failed_install_leaves_only_the_previous_archive() {
        let temp = TempCommandDir::new();
        let packages = temp.path().join("packages");
        let archive = install_candidate(temp.path(), "database", "");
        let install = || super::install_package_internal(&archive, &packages, None, &game("1.0.0"));
        install().unwrap();
        let original = fs::read(&archive).unwrap();
        fs::write(&archive, b"incomplete zip").unwrap();
        assert!(install().is_err());
        assert_eq!(fs::read(packages.join("league.ofm")).unwrap(), original);
        assert_eq!(fs::read_dir(&packages).unwrap().count(), 1);
    }

    /// Given a patch naming a club from its base, when installed alone,
    /// then its player is accepted before the stack is selected.
    #[test]
    fn a_patch_can_be_installed_before_its_base() {
        let temp = TempCommandDir::new();
        let root = temp.path();
        fs::create_dir(root.join("source")).unwrap();
        fs::write(
            root.join("source/player.json"),
            serde_json::json!({
                "schema": "player", "id": "p1", "name": "P One", "club": "base-fc",
                "nationality": "ENG", "position": "Striker", "overall": 70
            })
            .to_string(),
        )
        .unwrap();
        let archive = install_candidate(root, "patch", "");
        let info =
            super::install_package_internal(&archive, &root.join("packages"), None, &game("1.0.0"))
                .unwrap();
        assert_eq!(info.package_type, "patch");
        assert_eq!(info.player_count, 1);
        assert!(root.join("packages/league.ofm").is_file());
    }

    /// Given an artwork-only package, when installed, then the badge
    /// reaches the artwork directory without any teams in the archive.
    #[test]
    fn artwork_installs_without_a_database() {
        let temp = TempCommandDir::new();
        let root = temp.path();
        let images = root.join("source/assets/images");
        fs::create_dir_all(&images).unwrap();
        fs::write(images.join("badge.png"), b"badge").unwrap();
        let archive = install_candidate(root, "assets", "");
        let art = root.join("art");
        let info = super::install_package_internal(
            &archive,
            &root.join("packages"),
            Some(&art),
            &game("1.0.0"),
        )
        .unwrap();
        assert_eq!(info.package_type, "assets");
        assert_eq!(info.team_count, 0);
        assert_eq!(
            fs::read(art.join("league/assets/images/badge.png")).unwrap(),
            b"badge"
        );
    }

    /// Given a working installation, when a replacement fails manifest or format
    /// validation, then install returns the CLI finding and preserves the old files.
    #[test]
    fn install_validates_as_fully_as_validate() {
        use ofm_core::generator::{export_directory_to_ofm, stack_check};
        use serde_json::json;

        let temp = TempCommandDir::new();
        let source = temp.path().join("source");
        let archive = temp.path().join("candidate.ofm");
        let packages = temp.path().join("packages");
        let assets = temp.path().join("art");
        let badge = source.join("assets/images/badge.png");
        fs::create_dir_all(badge.parent().unwrap()).unwrap();
        fs::write(&badge, b"old").unwrap();
        let manifest = json!({
            "schema": "world", "id": "league", "name": "League", "version": "1.0.0",
            "license": "CC0-1.0", "formatVersion": 1
        });
        let install = |meta: &serde_json::Value| {
            fs::write(source.join("package.json"), meta.to_string()).unwrap();
            export_directory_to_ofm(&source, &archive).unwrap();
            super::install_package_internal(&archive, &packages, Some(&assets), &game("1.0.0"))
        };
        assert_eq!(install(&manifest).unwrap().id, "league");
        let installed = packages.join("league.ofm");
        let original = fs::read(&installed).unwrap();
        fs::write(&badge, b"new").unwrap();
        for (field, value, key) in [
            ("license", json!(""), "be.error.package.missingMetadata"),
            ("id", json!(""), "be.error.package.missingId"),
            ("id", json!("CON"), "be.error.package.invalidPackageId"),
            (
                "formatVersion",
                json!(999),
                "be.error.package.unsupportedFormatVersion",
            ),
        ] {
            let mut broken = manifest.clone();
            broken[field] = value;
            let refusal = install(&broken).unwrap_err();
            let cli = stack_check(&archive, &[]);
            assert_eq!(cli.errors[0].code, key);
            assert_eq!(
                refusal,
                crate::commands::game::first_package_error_message(&cli.errors)
            );
            assert_eq!(fs::read(&installed).unwrap(), original);
            assert_eq!(fs::read_dir(&packages).unwrap().count(), 1);
            assert_eq!(
                fs::read(assets.join("league/assets/images/badge.png")).unwrap(),
                b"old"
            );
        }
    }

    #[test]
    fn installing_a_package_lands_its_artwork_for_an_existing_save() {
        // A save stores already-qualified asset paths and reloads without going
        // through world creation, so extraction cannot only happen there: a
        // package reinstalled after the save was made would never get its
        // artwork back. Installing is what puts it on disk.
        let temp_dir = TempCommandDir::new();
        let assets_root = temp_dir.path().join("package-assets");
        let archive = temp_dir.path().join("badge-pkg.ofm");
        write_ofm_with_badge(&archive);

        super::extract_assets_for_package(&archive, &assets_root, "badge-pkg");

        assert_eq!(
            fs::read(assets_root.join("badge-pkg/assets/images/santos.png")).unwrap(),
            b"PNGBYTES",
            "the badge should be readable at the path a save's qualified path resolves to",
        );
    }

    #[test]
    fn reinstalling_a_package_does_not_keep_artwork_it_dropped() {
        // Installing over an existing version is the normal upgrade path. If the
        // new archive renamed or removed a badge, a merge would leave the old
        // file behind — and a save whose qualified path still points at it would
        // render artwork the package no longer ships.
        let temp_dir = TempCommandDir::new();
        let assets_root = temp_dir.path().join("package-assets");
        let stale = assets_root.join("badge-pkg/assets/images/old-badge.png");
        fs::create_dir_all(stale.parent().unwrap()).unwrap();
        fs::write(&stale, b"OLDPNG").unwrap();

        let archive = temp_dir.path().join("badge-pkg.ofm");
        write_ofm_with_badge(&archive);
        super::extract_assets_for_package(&archive, &assets_root, "badge-pkg");

        assert!(
            !stale.exists(),
            "artwork the reinstalled package no longer ships must not survive",
        );
        assert!(
            assets_root
                .join("badge-pkg/assets/images/santos.png")
                .exists(),
            "the reinstalled package's own artwork must still land",
        );
    }

    /// A minimal `.ofm` carrying one image under the asset tree. Built through
    /// the exporter rather than the zip crate directly, so the app crate does
    /// not take a dependency just to author a fixture.
    fn write_ofm_with_badge(path: &Path) {
        let source = path.with_extension("src");
        let images = source.join("assets/images");
        fs::create_dir_all(&images).expect("fixture tree should be created");
        fs::write(images.join("santos.png"), b"PNGBYTES").expect("badge should be written");
        ofm_core::generator::export_directory_to_ofm(&source, path).expect("archive should build");
    }

    #[test]
    fn removing_assets_for_a_non_component_id_touches_no_other_package() {
        // Issue #470: `root.join(".")` is the root itself, and remove_dir_all
        // emptied it before failing on the final rmdir — every installed
        // package's artwork gone, the error swallowed as a warning. The
        // validator refuses these ids now; this guard means a future gap in it
        // still cannot reach a recursive delete.
        let temp_dir = TempCommandDir::new();
        let root = temp_dir.path().join("package-assets");
        for id in ["pkg-a", "pkg-b"] {
            let dir = root.join(id).join("assets/images");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("badge.png"), b"PNG").unwrap();
        }

        for id in [".", "", "..", "./", "pkg-a/.."] {
            super::remove_package_assets(&root, id);
        }

        for id in ["pkg-a", "pkg-b"] {
            assert!(
                root.join(id).join("assets/images/badge.png").exists(),
                "{id}'s assets must survive",
            );
        }
    }

    #[test]
    fn uninstalling_a_legacy_dot_package_preserves_other_archives_and_assets() {
        let temp_dir = TempCommandDir::new();
        let packages_dir = temp_dir.path().join("packages");
        fs::create_dir_all(&packages_dir).unwrap();
        let legacy_archive = packages_dir.join("..ofm");
        fs::write(&legacy_archive, b"legacy archive").unwrap();
        let other_archive = packages_dir.join("other.ofm");
        fs::write(&other_archive, b"other archive").unwrap();

        let assets_root = temp_dir.path().join("package-assets");
        let other_badge = assets_root.join("other/assets/images/badge.png");
        fs::create_dir_all(other_badge.parent().unwrap()).unwrap();
        fs::write(&other_badge, b"PNG").unwrap();

        super::uninstall_package_from_dirs(&packages_dir, Some(&assets_root), ".").unwrap();

        assert!(
            !legacy_archive.exists(),
            "the legacy archive must be removed"
        );
        assert!(other_archive.exists(), "another archive must survive");
        assert!(
            other_badge.exists(),
            "another package's artwork must survive"
        );
    }

    #[test]
    fn uninstalling_a_valid_package_removes_its_archive_and_assets() {
        let temp_dir = TempCommandDir::new();
        let packages_dir = temp_dir.path().join("packages");
        fs::create_dir_all(&packages_dir).unwrap();
        let archive = packages_dir.join("going.ofm");
        fs::write(&archive, b"archive").unwrap();

        let assets_root = temp_dir.path().join("package-assets");
        let badge = assets_root.join("going/assets/images/badge.png");
        fs::create_dir_all(badge.parent().unwrap()).unwrap();
        fs::write(&badge, b"PNG").unwrap();

        super::uninstall_package_from_dirs(&packages_dir, Some(&assets_root), "going").unwrap();

        assert!(!archive.exists());
        assert!(!badge.exists());
    }

    #[test]
    fn uninstalling_legacy_ids_with_trailing_dot_or_space_keeps_other_assets() {
        let temp_dir = TempCommandDir::new();
        let packages_dir = temp_dir.path().join("packages");
        fs::create_dir_all(&packages_dir).unwrap();
        let assets_root = temp_dir.path().join("package-assets");
        let other_badge = assets_root.join("legacy/assets/images/badge.png");
        fs::create_dir_all(other_badge.parent().unwrap()).unwrap();
        fs::write(&other_badge, b"PNG").unwrap();

        for id in ["legacy.", "legacy "] {
            let archive = packages_dir.join(format!("{id}.ofm"));
            fs::write(&archive, b"legacy archive").unwrap();
            super::uninstall_package_from_dirs(&packages_dir, Some(&assets_root), id).unwrap();
            assert!(!archive.exists(), "{id:?} archive must be removed");
            assert!(other_badge.exists(), "{id:?} must not remove another badge");
        }
    }

    #[cfg(unix)]
    #[test]
    fn uninstalling_a_legacy_control_character_id_removes_its_archive() {
        let temp_dir = TempCommandDir::new();
        let packages_dir = temp_dir.path().join("packages");
        fs::create_dir_all(&packages_dir).unwrap();
        let archive = packages_dir.join("bad\tid.ofm");
        fs::write(&archive, b"legacy archive").unwrap();

        super::uninstall_package_from_dirs(&packages_dir, None, "bad\tid").unwrap();

        assert!(!archive.exists());
    }

    #[test]
    fn uninstalling_cannot_resolve_an_archive_outside_the_packages_dir() {
        let temp_dir = TempCommandDir::new();
        let packages_dir = temp_dir.path().join("packages");
        fs::create_dir_all(&packages_dir).unwrap();
        let outside_archive = temp_dir.path().join("outside.ofm");
        fs::write(&outside_archive, b"another archive").unwrap();

        let result = super::uninstall_package_from_dirs(&packages_dir, None, "../outside");

        assert!(result.is_err(), "path-like ids must still be rejected");
        assert!(
            outside_archive.exists(),
            "an archive outside packages must survive"
        );
    }

    #[test]
    fn removing_package_assets_tolerates_a_package_with_none() {
        let temp_dir = TempCommandDir::new();
        let root = temp_dir.path().join("package-assets");
        std::fs::create_dir_all(&root).unwrap();

        super::remove_package_assets(&root, "never-had-assets");
    }

    #[test]
    fn validate_package_id_rejects_traversal_tokens() {
        // Legitimate ids pass.
        assert!(validate_package_id("eng-premier-league").is_ok());
        assert!(validate_package_id("brasileirao_2026").is_ok());
        // Anything that could escape packages_dir as a path component is rejected.
        for bad in [
            "",
            "..",
            "../evil",
            "../../etc/passwd",
            "a/b",
            "a\\b",
            "with\0null",
            // "." joins onto the assets root itself (#470).
            ".",
            // Qualified asset paths are `<package_id>/assets/...`, so a package
            // called "assets" produces `assets/assets/images/x.png`, which the
            // frontend classifier reads as an app-bundled path and serves from
            // the wrong root — every club in it silently loses its badge.
            "assets",
        ] {
            assert!(
                validate_package_id(bad).is_err(),
                "expected {bad:?} to be rejected"
            );
        }
    }

    #[test]
    fn a_rejected_package_id_is_named_in_the_error() {
        // The reporter in #414 shipped `trendyol-super-lig-25/26` and got only
        // "invalid package": nothing pointed at the id, let alone the slash. The
        // id has to survive into the message for the error to be actionable.
        let err = validate_package_id("trendyol-super-lig-25/26").unwrap_err();
        assert_eq!(
            err,
            "be.error.package.invalidPackageId?id=trendyol-super-lig-25/26"
        );
    }

    #[test]
    fn an_id_carrying_query_syntax_survives_the_frontend_parser() {
        // parseBackendMessage splits on the first `?` and hands the rest to
        // URLSearchParams, so an unescaped `&` or `=` in the id would truncate or
        // corrupt the value the dialog shows. `+` matters too: URLSearchParams
        // decodes it to a space, silently renaming the id in the message.
        let err = validate_package_id("a&b=c+d?e%f/g").unwrap_err();
        let (key, query) = err.split_once('?').expect("the message carries params");
        assert_eq!(key, "be.error.package.invalidPackageId");
        // Percent-decoding this by the URLSearchParams rules gives back the id
        // exactly. `/` is left alone deliberately — it is legal in a query value
        // and is the very character the reporter's id tripped on, so escaping it
        // would only make the message harder to read.
        assert_eq!(query, "id=a%26b%3Dc%2Bd%3Fe%25f/g");
    }

    fn game(version: &str) -> semver::Version {
        semver::Version::parse(version).expect("a test version parses")
    }

    /// Given a nightly built from 0.3.0, whose app version is `0.3.0-nightly.412` (#583)
    /// When the player installs a package made for 0.3.0, as the World Editor makes them
    /// Then it installs: the nightly is that release's game, and semver's ranking of a pre-release
    ///      below its release is for the updater, not for packages.
    #[test]
    fn a_nightly_installs_a_package_made_for_its_own_release() {
        assert_eq!(
            check_game_min_version("0.3.0", &game("0.3.0-nightly.412")),
            Ok(())
        );
    }

    /// Given a nightly built from 0.3.0
    /// When the package requires 0.3.1
    /// Then it is refused, as on the stable release.
    #[test]
    fn a_nightly_refuses_a_package_for_a_later_release() {
        assert_eq!(
            check_game_min_version("0.3.1", &game("0.3.0-nightly.412")),
            Err("be.error.package.versionTooOld".to_string())
        );
    }

    /// Given a nightly built from 0.3.0, run 412
    /// When the package requires a nightly by its run: a later one, or an earlier one
    /// Then the later run is refused and the earlier one installs: a requirement that names a
    ///      pre-release is compared with the build's full version.
    #[test]
    fn a_nightly_compares_a_nightly_requirement_by_run() {
        let nightly = game("0.3.0-nightly.412");

        assert_eq!(
            check_game_min_version("0.3.0-nightly.500", &nightly),
            Err("be.error.package.versionTooOld".to_string())
        );
        assert_eq!(
            check_game_min_version("0.3.0-nightly.400", &nightly),
            Ok(())
        );
    }

    /// Given the stable release 0.3.0
    /// When the package requires a 0.3.0 nightly
    /// Then it installs: the release has everything its nightlies had.
    #[test]
    fn a_stable_release_installs_a_package_made_for_its_nightly() {
        assert_eq!(
            check_game_min_version("0.3.0-nightly.500", &game("0.3.0")),
            Ok(())
        );
    }

    /// Given a stable release
    /// When the package requires the same release, an older one, a newer one, or nothing
    /// Then only the newer one is refused.
    #[test]
    fn a_stable_release_installs_packages_up_to_its_own_version() {
        let stable = game("0.3.0");
        let too_old = Err("be.error.package.versionTooOld".to_string());

        assert_eq!(check_game_min_version("0.3.0", &stable), Ok(()));
        assert_eq!(check_game_min_version("0.2.0", &stable), Ok(()));
        assert_eq!(check_game_min_version("0.4.0", &stable), too_old);
        assert_eq!(check_game_min_version("", &stable), Ok(()));
    }
}

#[cfg(test)]
mod date_tests {
    use super::write_database_json_to_dir;

    /// Given an imported database, when written to a private directory, then its
    /// file name contains the wall date and time through seconds.
    #[test]
    fn an_imported_world_name_separates_the_date_from_the_time_with_an_underscore() {
        let dir = tempfile::tempdir().unwrap();
        let written =
            write_database_json_to_dir(dir.path(), r#"{"name":"Season","teams":[]}"#).unwrap();
        let name = std::path::Path::new(&written)
            .file_name()
            .unwrap()
            .to_str()
            .unwrap();
        assert_eq!(
            name.replace(|c: char| c.is_ascii_digit(), "0"),
            "imported_00000000_000000.json"
        );
    }
}
