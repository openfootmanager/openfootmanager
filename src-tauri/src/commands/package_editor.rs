use ofm_core::generator::{
    export_directory_to_ofm, extract_ofm_to_dir, load_world_package, CompetitionDefinition,
    ConfederationDef, CountryDef, NamesDefinition, PlayerDef, StaffDef, TeamDef, WorldMetaDef,
    WorldPackage,
};
use std::path::Path;
use tauri::Manager as _;

// ---------------------------------------------------------------------------
// Return types
// ---------------------------------------------------------------------------

#[derive(serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PackageIssue {
    pub code: String,
    pub file: String,
    pub params: std::collections::HashMap<String, String>,
}

/// What validating a project reports: its issues and warnings, and nothing else. The entities stay on
/// disk; sending them back (10.5 MB on a large package) only to read an issue list was most of Validate's
/// cost.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageDiagnostics {
    pub issues: Vec<PackageIssue>,
    /// Problems that leave the package usable: shown to the author, never blocking.
    pub warnings: Vec<PackageIssue>,
}

#[derive(serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PackageProjectData {
    pub meta: WorldMetaDef,
    pub confederations: Vec<ConfederationDef>,
    pub countries: Vec<CountryDef>,
    pub teams: Vec<TeamDef>,
    pub players: Vec<PlayerDef>,
    pub staff: Vec<StaffDef>,
    pub names: Option<NamesDefinition>,
    pub competitions: Vec<CompetitionDefinition>,
    pub issues: Vec<PackageIssue>,
    /// Problems that leave the package usable: shown to the author, never blocking.
    pub warnings: Vec<PackageIssue>,
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

fn scaffold_project_dir(pkg_dir: &Path, meta: &WorldMetaDef) -> Result<(), String> {
    super::world::validate_package_id(&meta.id)?;
    // The skeleton lives in `ofm_core` so `ofm-cli new` and this produce the
    // same package. When they were separate the CLI's manifest silently missed
    // fields the editor wrote (`fallbackLeague`, `logo`), and its `names.json`
    // used an `items` array that loads without error and is then dropped — the
    // file looked fine and did nothing.
    ofm_core::generator::scaffold_package(pkg_dir, meta)
}

fn dir_is_nonempty(path: &Path) -> bool {
    std::fs::read_dir(path)
        .map(|mut d| d.next().is_some())
        .unwrap_or(false)
}

/// Create a new package project directory with an empty scaffold.
#[tauri::command]
pub fn create_package_project(dir: String, meta: WorldMetaDef) -> Result<(), String> {
    let pkg_dir = Path::new(&dir);
    if pkg_dir.exists() && dir_is_nonempty(pkg_dir) {
        return Err("be.error.package.projectAlreadyExists".to_string());
    }
    scaffold_project_dir(pkg_dir, &meta)
}

/// Create a new world project under the app-managed `world-editor/<slug>/` directory.
/// Returns the absolute path to the created project directory.
#[tauri::command]
pub fn create_world_project(
    app_handle: tauri::AppHandle,
    slug: String,
    meta: WorldMetaDef,
) -> Result<String, String> {
    let base_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    create_world_project_internal(
        &base_dir,
        &slug,
        meta,
        ofm_core::generator::scaffold::current_package_year(),
    )
}

fn create_world_project_internal(
    base_dir: &Path,
    slug: &str,
    input: WorldMetaDef,
    year: i32,
) -> Result<String, String> {
    let project_dir = super::package_names::world_project_dir(base_dir, slug)?;
    if project_dir.exists() && dir_is_nonempty(&project_dir) {
        return Err("be.error.package.projectAlreadyExists".to_string());
    }
    let meta = WorldMetaDef {
        id: input.id,
        description: input.description,
        default_followed_competitions: input.default_followed_competitions,
        ..ofm_core::generator::new_package_meta(
            &input.name,
            &input.author,
            "1.0.0",
            "database",
            year,
        )
    };
    scaffold_project_dir(&project_dir, &meta)?;
    project_dir
        .to_str()
        .map(|s| s.to_string())
        .ok_or_else(|| "be.error.invalidPath".to_string())
}

/// Load a project directory the way every editor entry point does: the package, its issues and its
/// warnings, or a translation key if the directory is not a project the editor can open. One
/// pipeline, so opening and validating can never disagree about what is wrong with a package.
fn load_project(dir: &str) -> Result<(WorldPackage, Vec<PackageIssue>, Vec<PackageIssue>), String> {
    let path = Path::new(dir);

    // Anything that is not a directory cannot be walked for entity files, and
    // walking it fails *silently* — the loader simply finds nothing. Naming the
    // problem here is the difference between "that is not a package folder" and
    // an editor that opens with every field blank.
    if !path.is_dir() {
        return Err("be.error.package.notAProjectDirectory".to_string());
    }

    let (pkg, errors) = load_world_package(path);

    // A package that resolved to nothing must not open as a blank project.
    // Every field would read empty, Save would write that emptiness back over
    // the source, and Build would produce an empty archive — so an unreadable
    // package silently becomes a destroyed one. Refuse, and say why: the first
    // load error is the actual reason (an unsupported format version, an
    // unknown schema), which is far more useful than "nothing here".
    //
    // Manifest-metadata problems are excluded: a blank `version` or `license`
    // says nothing about whether the entity files parsed, and the Metadata
    // section is exactly where the author fixes one. Refusing on those would
    // lock them out of the screen that repairs them — and would make a newly
    // scaffolded, legitimately empty project impossible to open.
    let mut warnings = ofm_core::generator::package_warnings(&pkg);
    let blocking = errors
        .iter()
        .find(|error| !ofm_core::generator::is_manifest_metadata_error(error));
    if let Some(mut error) = blocking
        .filter(|_| ofm_core::generator::is_unreadable(&pkg))
        .cloned()
    {
        // A refused project has no issue panel. Keep the hint alongside its parse error.
        if let Some(hint) = spelling_hint(&error, warnings) {
            error.params.push(("file".into(), hint.file));
            error.params.extend(hint.params);
        }
        // Carries the error's params too, in the `key?param=value` form
        // `resolveBackendError` understands, so the message can name the
        // offending version or schema rather than leaving blanks.
        return Err(crate::commands::game::first_package_error_message(&[error]));
    }

    // Nothing resolved *and* nothing went wrong: the directory is simply not a
    // package. The guard above cannot catch this — it needs an error to report,
    // and finding no files to read is not an error. A newly scaffolded project
    // is legitimately empty but always has its manifest, which is what tells the
    // two apart.
    if pkg.meta.is_none() && ofm_core::generator::is_unreadable(&pkg) {
        return Err("be.error.package.notAProjectDirectory".to_string());
    }

    let as_issues = |list: Vec<ofm_core::generator::PackageError>| -> Vec<PackageIssue> {
        list.into_iter()
            .map(|e| PackageIssue {
                code: e.code,
                file: e.file,
                params: e.params.into_iter().collect(),
            })
            .collect()
    };
    warnings.extend(ofm_core::generator::orphaned_asset_warnings(&pkg, path));
    let warnings = as_issues(warnings);
    let issues = as_issues(errors);
    Ok((pkg, issues, warnings))
}

fn spelling_hint(
    error: &ofm_core::generator::PackageError,
    warnings: Vec<ofm_core::generator::PackageError>,
) -> Option<ofm_core::generator::PackageError> {
    if error.code != "be.error.package.invalidEntity" {
        return None;
    }
    // A missing field is quoted in the diagnostic. Prefer it over an unrelated optional typo,
    // but keep a same-file suggestion even if the diagnostic format changes.
    let (_, detail) = error.params.iter().find(|(key, _)| key == "detail")?;
    warnings
        .into_iter()
        .filter(|w| w.file == error.file && w.code == "be.warning.package.unknownFieldSuggestion")
        .min_by_key(|w| {
            !w.params.iter().any(|(key, value)| {
                let leaf = value.rsplit('.').next().unwrap_or(value);
                key == "suggestion" && detail.contains(&format!("`{leaf}`"))
            })
        })
}

/// Load an existing package directory for editing.
#[tauri::command]
pub fn read_package_project(dir: String) -> Result<PackageProjectData, String> {
    let (pkg, issues, warnings) = load_project(&dir)?;
    Ok(PackageProjectData {
        meta: pkg.meta.unwrap_or_default(),
        confederations: pkg.confederations,
        countries: pkg.countries,
        teams: pkg.teams,
        players: pkg.players,
        staff: pkg.staff,
        names: pkg.names,
        competitions: pkg.competitions,
        issues,
        warnings,
    })
}

/// Validate a project directory and return only what is wrong with it. Same loading and the same
/// refusals as [`read_package_project`], without the entities.
#[tauri::command]
pub fn validate_package_project(dir: String) -> Result<PackageDiagnostics, String> {
    let (_pkg, issues, warnings) = load_project(&dir)?;
    Ok(PackageDiagnostics { issues, warnings })
}

/// Persist in-memory edits, writing each entity back to the file it was read from
/// (`ofm_core::generator::save_package_files` has the rule).
///
/// Each file is written atomically — a `.tmp` sibling renamed over the target — so
/// no single file can be left half-written. The *set* of files is **not**
/// transactional: a failure partway through leaves the earlier files updated and
/// the later ones stale. Recovering from that means saving again from the
/// still-intact in-memory project.
/// What the editor sends to save. A collection left out is untouched on disk; one sent empty
/// is written empty. `null` reads as left out, so a client can only empty a collection by
/// sending `[]`.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavePackageRequest {
    pub dir: String,
    #[serde(default)]
    pub meta: Option<WorldMetaDef>,
    #[serde(default)]
    pub confederations: Option<Vec<ConfederationDef>>,
    #[serde(default)]
    pub countries: Option<Vec<CountryDef>>,
    #[serde(default)]
    pub teams: Option<Vec<TeamDef>>,
    #[serde(default)]
    pub players: Option<Vec<PlayerDef>>,
    #[serde(default)]
    pub staff: Option<Vec<StaffDef>>,
    #[serde(default)]
    pub names: Option<NamesDefinition>,
    #[serde(default)]
    pub competitions: Option<Vec<CompetitionDefinition>>,
}

/// The collections a save wrote. The editor marks a collection clean only if it is listed here.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavePackageReceipt {
    pub saved: Vec<String>,
    pub files_written: usize,
}

#[tauri::command]
pub fn save_package_project(request: SavePackageRequest) -> Result<SavePackageReceipt, String> {
    let outcome = ofm_core::generator::save_package_files(
        Path::new(&request.dir),
        &ofm_core::generator::EditedPackage {
            meta: request.meta,
            confederations: request.confederations,
            countries: request.countries,
            teams: request.teams,
            players: request.players,
            staff: request.staff,
            names: request.names,
            competitions: request.competitions,
        },
    )?;
    Ok(SavePackageReceipt {
        saved: outcome.saved.into_iter().map(str::to_string).collect(),
        files_written: outcome.files_written,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::league::{CompetitionFormat, CompetitionScope, CompetitionType};
    use domain::player::{PlayerAttributes, Position};
    use domain::staff::{StaffAttributes, StaffRole};
    use ofm_core::generator::{
        ConfederationDef, CountryDef, FormatDef, NamePool, NamesDefinition, ParticipantSpec,
        PlayerCareerEntryDef, PlayerDef, SelectorKind, SelectorSpec, StaffDef, TeamColorsDef,
        TeamDef, WorldMetaDef,
    };
    use std::collections::HashMap;

    fn temp_project(tag: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
        // No uuid dependency in this crate; the caller-supplied tag plus process id and a
        // timestamp keep concurrent test processes from sharing a directory.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "ofm-editor-open-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::remove_dir_all(&dir).ok();
        for (name, body) in files {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        }
        dir
    }

    /// A `.ofm` archive built from `files`, plus the project and legacy paths
    /// `extract_ofm_for_editing` would derive for it.
    fn archive_for(
        tag: &str,
        files: &[(&str, &str)],
    ) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
        let source = temp_project(&format!("{tag}-src"), files);
        let root = std::env::temp_dir().join(format!("ofm-editor-open-{tag}-edit"));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).unwrap();
        let archive = root.join("pkg.ofm");
        export_directory_to_ofm(&source, &archive).unwrap();
        std::fs::remove_dir_all(&source).ok();
        let project = root.join("world-editor").join(project_name_for(&archive));
        let legacy = root.join("world-editor-temp").join("pkg");
        (archive, project, legacy)
    }

    /// Given one unreadable country with both optional and required fields misspelt,
    /// when opening or validating, then the refusal keeps the hint for the missing name.
    #[test]
    fn a_refused_project_keeps_the_required_field_hint() {
        let dir = temp_project(
            "required-field-hint",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"typo","name":"Typo","version":"1.0.0","license":"CC0-1.0","nmae":"Other"}"#,
                ),
                (
                    "z.json",
                    r#"{"schema":"country","id":"ENG","confedration":"europe","nmae":"England"}"#,
                ),
            ],
        );
        let path = dir.to_string_lossy().to_string();
        let opened = read_package_project(path.clone())
            .map(|_| ())
            .expect_err("refused");
        let validated = validate_package_project(path)
            .map(|_| ())
            .expect_err("refused");
        std::fs::remove_dir_all(dir).ok();
        assert_eq!(opened, validated);
        assert!(
            opened.starts_with("be.error.package.invalidEntity?"),
            "{opened}"
        );
        for param in [
            "schema=country",
            "detail=missing",
            "file=z.json",
            "field=nmae",
            "suggestion=name",
            "entities=1",
        ] {
            assert!(opened.contains(param), "{opened}");
        }
    }

    /// Given a project whose club has a misspelt optional field
    /// When it is opened and when it is validated
    /// Then it opens with no issue, and both warn about the field and name the one that was meant.
    #[test]
    fn opening_and_validating_a_project_report_an_unknown_field_as_a_warning() {
        let dir = temp_project(
            "warns-unknown-field",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"typo","name":"Typo","version":"1.0.0","license":"CC0-1.0"}"#,
                ),
                (
                    "teams/a.json",
                    r##"{"schema":"team","id":"a","name":"A FC","city":"X","country":"ENG","stadiumNmae":"Park","colors":{"primary":"#000000","secondary":"#ffffff"}}"##,
                ),
            ],
        );

        let opened = read_package_project(dir.to_string_lossy().to_string()).unwrap();
        let validated = validate_package_project(dir.to_string_lossy().to_string()).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(opened.teams.len(), 1, "the package still opens");
        assert!(opened.issues.is_empty() && validated.issues.is_empty());
        for warnings in [&opened.warnings, &validated.warnings] {
            assert_eq!(warnings.len(), 1);
            let warning = &warnings[0];
            let param = |name: &str| warning.params.get(name).map(String::as_str);
            assert_eq!(warning.code, "be.warning.package.unknownFieldSuggestion");
            assert_eq!(warning.file, "teams/a.json");
            assert_eq!(param("field"), Some("stadiumNmae"));
            assert_eq!(param("suggestion"), Some("stadiumName"));
        }
    }

    /// Given a package with a country outside the catalog and in no confederation (#830)
    /// When it is opened in the editor
    /// Then it opens, and a warning names the file, the country and its code.
    #[test]
    fn opening_a_project_reports_a_country_with_no_region_as_a_warning() {
        let dir = temp_project(
            "warns-no-region",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"qland","name":"Qland","version":"1.0.0","license":"CC0-1.0"}"#,
                ),
                (
                    "countries/qq.json",
                    r#"{"schema":"country","id":"QQ","name":"Qland"}"#,
                ),
            ],
        );

        let project = read_package_project(dir.to_string_lossy().to_string()).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(project.countries.len(), 1, "the package still opens");
        assert_eq!(project.warnings.len(), 1);
        let warning = &project.warnings[0];
        assert_eq!(warning.code, "be.warning.package.countryWithoutRegion");
        assert_eq!(warning.file, "countries/qq.json");
        assert_eq!(warning.params.get("code").map(String::as_str), Some("QQ"));
        assert_eq!(
            warning.params.get("name").map(String::as_str),
            Some("Qland")
        );
        assert!(
            project.issues.iter().all(|i| i.code != warning.code),
            "a warning is not an error"
        );
    }

    /// Given a project whose club logo is used and whose old logo file nothing points at
    /// When it is opened and when it is validated
    /// Then both report the unused asset by code, path and parameter: the editor's warnings come
    ///      from the same directory scan pack uses (#1281)
    #[test]
    fn opening_and_validating_a_project_report_an_unused_asset() {
        let dir = temp_project(
            "unused-asset",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"qland","name":"Qland","version":"1.0.0","license":"CC0-1.0"}"#,
                ),
                (
                    "teams/a.json",
                    r#"{"schema":"team","id":"fc-a","name":"A FC","city":"X","country":"ENG","colors":{"primary":"red","secondary":"white"},"logo":"assets/images/team/fc-a.png"}"#,
                ),
                ("assets/images/team/fc-a.png", "club logo"),
                ("assets/images/fc-a.png", "the replaced logo"),
            ],
        );

        let project = read_package_project(dir.to_string_lossy().to_string()).unwrap();
        let diagnostics = validate_package_project(dir.to_string_lossy().to_string()).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        let opened = project
            .warnings
            .iter()
            .find(|warning| warning.code == "be.warning.package.unusedAsset")
            .expect("opening reports the unused asset");
        assert_eq!(opened.file, "assets/images/fc-a.png");
        assert_eq!(
            opened.params.get("asset").map(String::as_str),
            Some("assets/images/fc-a.png")
        );
        let validated = diagnostics
            .warnings
            .iter()
            .find(|warning| warning.code == "be.warning.package.unusedAsset")
            .expect("validating reports it too");
        assert_eq!(validated.file, opened.file);
        assert_eq!(validated.params, opened.params);
    }

    #[test]
    fn an_archive_opens_as_a_project_named_after_the_package() {
        // Not after the file: "Open package file" takes any `.ofm` from anywhere
        // on disk, and two of them called `pkg.ofm` are two different packages
        // that must not be handed the same project.
        let (_archive, project, _) = archive_for(
            "named-by-id",
            &[(
                "package.json",
                r#"{"schema":"world","id":"brazil-1962","name":"Brazil 1962"}"#,
            )],
        );

        assert_eq!(project.file_name().unwrap(), "brazil-1962");

        std::fs::remove_dir_all(project.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn an_archive_with_an_unusable_id_falls_back_to_its_filename() {
        // An authored id may contain a separator — one with a slash in it
        // validates in the editor and the CLI today — and joining that onto a
        // path would put the project somewhere else entirely. Fall back rather
        // than refuse to open.
        let (archive, project, _) = archive_for(
            "unusable-id",
            &[(
                "package.json",
                r#"{"schema":"world","id":"../escape","name":"Escape"}"#,
            )],
        );

        assert_eq!(project.file_name().unwrap(), "pkg");
        assert!(project_name_for(&archive) == "pkg");

        std::fs::remove_dir_all(project.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn reopening_an_installed_package_keeps_the_edits_made_to_it() {
        // The project is the author's once it exists — it goes into recent
        // projects and is saved into like any other. Re-extracting over it threw
        // away every edit since, and only for the author who came back through
        // the installed list instead of through recents: the same package,
        // opened two ways, with different contents.
        let (archive, project, legacy) = archive_for(
            "keeps-edits",
            &[(
                "package.json",
                r#"{"schema":"world","id":"keep","name":"Keep"}"#,
            )],
        );

        open_project_for_archive(
            &archive,
            &project,
            &legacy,
            project.file_name().unwrap().to_str().unwrap(),
        )
        .unwrap();
        let edited = project.join("countries/added-by-the-author.json");
        std::fs::create_dir_all(edited.parent().unwrap()).unwrap();
        std::fs::write(&edited, r#"{"schema":"country","id":"ES","name":"Spain"}"#).unwrap();

        open_project_for_archive(
            &archive,
            &project,
            &legacy,
            project.file_name().unwrap().to_str().unwrap(),
        )
        .unwrap();

        assert!(
            edited.exists(),
            "reopening the same archive must not discard what was authored in it"
        );
        std::fs::remove_dir_all(project.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn a_package_replaced_on_disk_does_not_replace_the_project() {
        // The whole point of the project being durable. A package updated or
        // reinstalled underneath does not refresh what the author is working on:
        // serving a stale copy is recoverable and visible in the manifest,
        // replacing an afternoon's editing is neither.
        let (archive, project, legacy) = archive_for(
            "replaced",
            &[(
                "package.json",
                r#"{"schema":"world","id":"same","name":"One"}"#,
            )],
        );
        open_project_for_archive(
            &archive,
            &project,
            &legacy,
            project.file_name().unwrap().to_str().unwrap(),
        )
        .unwrap();
        let authored = project.join("countries/mine.json");
        std::fs::create_dir_all(authored.parent().unwrap()).unwrap();
        std::fs::write(
            &authored,
            r#"{"schema":"country","id":"ES","name":"Spain"}"#,
        )
        .unwrap();

        // Same id, new contents — as an update or a reinstall would leave it.
        let replacement = temp_project(
            "replaced-v2",
            &[(
                "package.json",
                r#"{"schema":"world","id":"same","name":"Two"}"#,
            )],
        );
        std::fs::remove_file(&archive).unwrap();
        export_directory_to_ofm(&replacement, &archive).unwrap();

        open_project_for_archive(
            &archive,
            &project,
            &legacy,
            project.file_name().unwrap().to_str().unwrap(),
        )
        .unwrap();

        assert!(authored.exists(), "the author's work stays");
        let manifest = std::fs::read_to_string(project.join("package.json")).unwrap();
        assert!(
            manifest.contains("One"),
            "the project keeps the version it was opened from: {manifest}"
        );

        std::fs::remove_dir_all(project.parent().unwrap().parent().unwrap()).ok();
        std::fs::remove_dir_all(&replacement).ok();
    }

    #[test]
    fn an_extract_left_by_the_old_temporary_layout_is_adopted() {
        // Editing used to happen in `world-editor-temp/<stem>`. Whatever an
        // author had there is real work, and once nothing points at that folder
        // any more they have no way to find it.
        let (archive, project, legacy) = archive_for(
            "adopts-legacy",
            &[(
                "package.json",
                r#"{"schema":"world","id":"legacy","name":"Legacy"}"#,
            )],
        );
        std::fs::create_dir_all(legacy.join("countries")).unwrap();
        std::fs::write(
            legacy.join("package.json"),
            r#"{"schema":"world","id":"legacy","name":"Legacy"}"#,
        )
        .unwrap();
        std::fs::write(
            legacy.join("countries/from-the-old-place.json"),
            r#"{"schema":"country","id":"ES","name":"Spain"}"#,
        )
        .unwrap();

        open_project_for_archive(
            &archive,
            &project,
            &legacy,
            project.file_name().unwrap().to_str().unwrap(),
        )
        .unwrap();

        assert!(
            project.join("countries/from-the-old-place.json").exists(),
            "work from the old temporary layout must come across"
        );
        assert!(!legacy.exists(), "and must not be left in two places");

        std::fs::remove_dir_all(project.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn an_archive_whose_name_is_all_dots_stays_inside_the_projects_root() {
        // `file_stem()` returns ".." for "...ofm" and "." for "..ofm", and either
        // joined onto the projects root walks out of it — into the app-data
        // directory itself, which is then what the archive extracts over.
        for name in ["...ofm", "..ofm", ".ofm"] {
            let derived = project_name_for(Path::new(name));
            assert!(
                is_safe_project_name(&derived),
                "{name} produced the project name {derived:?}"
            );
            assert_eq!(
                Path::new("/app/world-editor")
                    .join(&derived)
                    .parent()
                    .unwrap(),
                Path::new("/app/world-editor"),
                "{name} escaped the projects root"
            );
        }
    }

    #[test]
    fn a_legacy_extract_of_a_different_package_is_left_alone() {
        // The old layout was keyed on the filename. Two archives called
        // `pkg.ofm` are two different packages, so adopting on the name alone
        // would move one package's edits into the other one's project — the
        // worse half of the bug this replaced.
        let (archive, project, legacy) = archive_for(
            "legacy-mismatch",
            &[(
                "package.json",
                r#"{"schema":"world","id":"mine","name":"Mine"}"#,
            )],
        );
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(
            legacy.join("package.json"),
            r#"{"schema":"world","id":"somebody-else","name":"Somebody Else"}"#,
        )
        .unwrap();
        let theirs = legacy.join("countries/theirs.json");
        std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
        std::fs::write(&theirs, r#"{"schema":"country","id":"ES","name":"Spain"}"#).unwrap();

        open_project_for_archive(&archive, &project, &legacy, "mine").unwrap();

        assert!(
            theirs.exists(),
            "another package's work must stay where it is"
        );
        assert!(
            !project.join("countries/theirs.json").exists(),
            "and must not be adopted into this package's project"
        );
        let manifest = std::fs::read_to_string(project.join("package.json")).unwrap();
        assert!(
            manifest.contains("mine"),
            "the archive was extracted: {manifest}"
        );

        std::fs::remove_dir_all(project.parent().unwrap().parent().unwrap()).ok();
    }

    #[test]
    fn a_freshly_scaffolded_empty_project_still_opens() {
        // `ofm-cli new` and the editor's own "new project" both produce a
        // manifest plus empty `items` lists. That is legitimately empty, not
        // unreadable — refusing it would break creating a package from scratch.
        let dir = temp_project(
            "fresh-scaffold",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"fresh","name":"Fresh"}"#,
                ),
                ("teams/teams.json", r#"{"schema":"team","items":[]}"#),
                ("players/players.json", r#"{"schema":"player","items":[]}"#),
            ],
        );

        let Ok(data) = read_package_project(dir.to_string_lossy().to_string()) else {
            panic!("a newly scaffolded project must open");
        };

        assert_eq!(data.meta.id, "fresh");
        assert!(data.teams.is_empty());
        // The manifest here omits `version` and `license`, which are required —
        // so the project opens *with* those issues rather than being refused.
        // Refusing would lock the author out of the Metadata section, which is
        // the only place to fix them.
        // Assert the issues are *present*, not merely that nothing else is:
        // `Iterator::all` is true for an empty list, so an `all`-only check
        // would keep passing if validation stopped reporting them entirely.
        let missing_fields: Vec<&str> = data
            .issues
            .iter()
            .filter(|issue| issue.code == "be.error.package.missingMetadata")
            .filter_map(|issue| issue.params.get("field").map(String::as_str))
            .collect();
        assert!(
            missing_fields.contains(&"version") && missing_fields.contains(&"license"),
            "both gaps should be reported, got {missing_fields:?}"
        );
        assert!(
            data.issues
                .iter()
                .all(|issue| issue.code == "be.error.package.missingMetadata"),
            "and nothing else: {:?}",
            data.issues.iter().map(|i| &i.code).collect::<Vec<_>>()
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// An id the installer cannot use is repaired on the same screen as a
    /// missing one, so it must not block opening either.
    #[test]
    fn a_project_with_an_unusable_id_still_opens_for_repair() {
        let dir = temp_project(
            "bad-id",
            &[(
                "package.json",
                r#"{"schema":"world","id":"a/b","name":"Slashed","version":"1.0.0","license":"CC0-1.0"}"#,
            )],
        );

        let data = read_package_project(dir.to_string_lossy().to_string())
            .expect("an unusable id must not lock the author out of the Metadata screen");

        assert!(
            data.issues
                .iter()
                .any(|issue| issue.code == "be.error.package.invalidPackageId"),
            "the id problem should still be reported: {:?}",
            data.issues.iter().map(|i| &i.code).collect::<Vec<_>>()
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Given a package and a competition that share the id `premier-league`
    /// When a logo is picked for each, from two different images
    /// Then each is copied to a file of its own, and both keep their own bytes: an id is unique
    ///      only within its kind, so the file is named for the kind too (#1201)
    #[test]
    fn same_id_assets_of_two_kinds_do_not_overwrite_each_other() {
        let dir = temp_project(
            "asset-kinds",
            &[
                ("src/package.png", "package bytes"),
                ("src/cup.png", "cup bytes"),
            ],
        );
        let path = dir.to_string_lossy().to_string();
        let source = |name: &str| dir.join("src").join(name).to_string_lossy().to_string();

        let package = copy_package_asset(
            path.clone(),
            "package".to_string(),
            "premier-league".to_string(),
            source("package.png"),
        )
        .expect("the package logo is copied");
        let cup = copy_package_asset(
            path.clone(),
            "competition".to_string(),
            "premier-league".to_string(),
            source("cup.png"),
        )
        .expect("the competition logo is copied");
        let read = |rel: &str| std::fs::read_to_string(dir.join(rel)).expect("readable");
        let (package_bytes, cup_bytes) = (read(&package), read(&cup));
        std::fs::remove_dir_all(&dir).ok();

        assert_ne!(package, cup);
        assert_eq!(package_bytes, "package bytes");
        assert_eq!(cup_bytes, "cup bytes");
    }

    /// Given a package whose team `team-fc-a` has its logo, named the old way by id alone, at
    ///      `assets/images/team-fc-a.png`
    /// When a logo is picked for another team, `fc-a`
    /// Then the old logo keeps its bytes: the new file goes in the kind's own folder, where no file
    ///      named the old way can be
    #[test]
    fn a_new_asset_does_not_overwrite_one_named_the_old_way() {
        let dir = temp_project(
            "asset-legacy",
            &[
                ("assets/images/team-fc-a.png", "old logo"),
                ("src/new.png", "new logo"),
            ],
        );
        let copied = copy_package_asset(
            dir.to_string_lossy().to_string(),
            "team".to_string(),
            "fc-a".to_string(),
            dir.join("src")
                .join("new.png")
                .to_string_lossy()
                .to_string(),
        )
        .expect("the logo is copied");
        let old = std::fs::read_to_string(dir.join("assets/images/team-fc-a.png")).expect("there");
        let new = std::fs::read_to_string(dir.join(&copied)).expect("there");
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(copied, "assets/images/team/fc-a.png");
        assert_eq!(old, "old logo");
        assert_eq!(new, "new logo");
    }

    /// Given a team whose logo is already in the package's assets folder
    /// When the author picks that same file again
    /// Then the file keeps its bytes: copying a file onto itself would truncate it
    #[test]
    fn re_picking_the_asset_already_in_place_keeps_its_bytes() {
        let dir = temp_project("asset-self", &[("logo.png", "logo bytes")]);
        let path = dir.to_string_lossy().to_string();
        let first = copy_package_asset(
            path.clone(),
            "team".to_string(),
            "fc-a".to_string(),
            dir.join("logo.png").to_string_lossy().to_string(),
        )
        .expect("the logo is copied");

        let again = copy_package_asset(
            path.clone(),
            "team".to_string(),
            "fc-a".to_string(),
            dir.join(&first).to_string_lossy().to_string(),
        )
        .expect("re-picking succeeds");
        let bytes = std::fs::read_to_string(dir.join(&again)).expect("readable");
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(again, first);
        assert_eq!(bytes, "logo bytes");
    }

    /// Given an entity id with a drive prefix, such as `C:evil`
    /// When an asset is copied for it
    /// Then the copy is refused: on Windows a drive prefix makes `Path::join` replace the folder it
    ///      joins to, so the file would land outside the package
    #[test]
    fn an_asset_for_an_id_with_a_drive_prefix_is_refused() {
        let dir = temp_project("asset-drive", &[("logo.png", "logo bytes")]);
        let result = copy_package_asset(
            dir.to_string_lossy().to_string(),
            "team".to_string(),
            "C:evil".to_string(),
            dir.join("logo.png").to_string_lossy().to_string(),
        );
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(result, Err("be.error.invalidPath".to_string()));
    }

    /// Given a picker that names no known kind of entity
    /// When it asks to copy an asset
    /// Then the copy is refused, as an unusable id is, rather than writing an unnamespaced file
    #[test]
    fn an_asset_for_an_unknown_kind_is_refused() {
        let dir = temp_project("asset-kind-unknown", &[("logo.png", "logo bytes")]);
        let result = copy_package_asset(
            dir.to_string_lossy().to_string(),
            "stadium".to_string(),
            "fc-a".to_string(),
            dir.join("logo.png").to_string_lossy().to_string(),
        );
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(result, Err("be.error.invalidPath".to_string()));
    }

    /// Given a hand-made project with a manifest and one teams file, and no folder for any other kind
    /// When the editor opens it and saves it unchanged
    /// Then the save succeeds and the club is still there once: a save must not need the folders a
    ///      scaffold would have made
    #[test]
    fn a_project_without_every_kinds_folder_can_be_saved() {
        let dir = temp_project(
            "no-folders",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"bare","name":"Bare","version":"1.0.0","license":"CC0-1.0"}"#,
                ),
                (
                    "teams/teams.json",
                    r##"{"schema":"team","items":[{"id":"fc-a","name":"FC A","city":"C","country":"ENG","colors":{"primary":"#000000","secondary":"#ffffff"}}]}"##,
                ),
            ],
        );
        let path = dir.to_string_lossy().to_string();
        let opened = read_package_project(path.clone()).expect("the project opens");

        let saved = save_package_project(SavePackageRequest {
            dir: path.clone(),
            meta: Some(opened.meta),
            confederations: Some(opened.confederations),
            countries: Some(opened.countries),
            teams: Some(opened.teams),
            players: Some(opened.players),
            staff: Some(opened.staff),
            names: Some(opened.names.unwrap_or(NamesDefinition {
                version: 1,
                description: String::new(),
                pools: HashMap::new(),
            })),
            competitions: Some(opened.competitions),
        });
        let reopened = read_package_project(path);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(
            saved.map(|receipt| receipt.saved.len()),
            Ok(8),
            "all eight collections are acknowledged"
        );
        let teams: Vec<String> = reopened
            .expect("the saved project opens")
            .teams
            .into_iter()
            .map(|team| team.id)
            .collect();
        assert_eq!(teams, vec!["fc-a".to_string()]);
    }

    /// Given a project whose clubs are split over two files, as `ofm-cli add` writes them
    /// When the editor opens it, renames one club, saves, and opens it again
    /// Then each club is there once, with no duplicate-id issue, and the rename is the club's
    ///      name: a save must not leave the files it read beside the ones it wrote
    #[test]
    fn saving_a_project_split_over_several_files_keeps_each_club_once() {
        let team = |id: &str, name: &str| {
            format!(
                r##"{{"schema":"team","items":[{{"id":"{id}","name":"{name}","city":"C","country":"ENG","colors":{{"primary":"#000000","secondary":"#ffffff"}}}}]}}"##
            )
        };
        // A project as `ofm-cli new` scaffolds it, with two clubs in files of their own as
        // `ofm-cli add` writes them.
        let dir = temp_project("split-teams", &[]);
        let path = dir.to_string_lossy().to_string();
        create_package_project(path.clone(), test_meta()).expect("the project is scaffolded");
        std::fs::write(dir.join("teams").join("fc-a.json"), team("fc-a", "FC A")).expect("written");
        std::fs::write(dir.join("teams").join("fc-b.json"), team("fc-b", "FC B")).expect("written");
        let opened = read_package_project(path.clone()).expect("the split project opens");
        assert_eq!(opened.teams.len(), 2, "both clubs load before any save");
        let mut teams = opened.teams.clone();
        teams
            .iter_mut()
            .filter(|team| team.id == "fc-a")
            .for_each(|team| team.name = "FC A Renamed".to_string());

        save_package_project(SavePackageRequest {
            dir: path.clone(),
            meta: Some(opened.meta.clone()),
            confederations: Some(opened.confederations.clone()),
            countries: Some(opened.countries.clone()),
            teams: Some(teams),
            players: Some(opened.players.clone()),
            staff: Some(opened.staff.clone()),
            names: Some(opened.names.clone().unwrap_or(NamesDefinition {
                version: 1,
                description: String::new(),
                pools: HashMap::new(),
            })),
            competitions: Some(opened.competitions.clone()),
        })
        .expect("the save succeeds");
        let reopened = read_package_project(path).expect("the saved project opens");
        std::fs::remove_dir_all(&dir).ok();

        let names: Vec<(&str, &str)> = reopened
            .teams
            .iter()
            .map(|team| (team.id.as_str(), team.name.as_str()))
            .collect();
        assert_eq!(names, vec![("fc-a", "FC A Renamed"), ("fc-b", "FC B")]);
        assert!(
            reopened
                .issues
                .iter()
                .all(|issue| issue.code != "be.error.package.duplicateId"),
            "no club is declared twice: {:?}",
            reopened.issues.iter().map(|i| &i.code).collect::<Vec<_>>()
        );
    }

    /// A project with a duplicate club id (an issue) and a name pool missing its surnames (a warning).
    fn project_with_an_issue_and_a_warning(tag: &str) -> std::path::PathBuf {
        let team = |name: &str| {
            format!(
                r##"{{"id":"fc-a","name":"{name}","city":"C","country":"ENG","colors":{{"primary":"#000000","secondary":"#ffffff"}}}}"##
            )
        };
        temp_project(
            tag,
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"diag","name":"Diag","version":"1.0.0","license":"CC0-1.0"}"#,
                ),
                (
                    "teams/teams.json",
                    &format!(
                        r#"{{"schema":"team","items":[{},{}]}}"#,
                        team("One"),
                        team("Two")
                    ),
                ),
                (
                    "countries/qq.json",
                    r#"{"schema":"country","id":"QQ","name":"Qland"}"#,
                ),
            ],
        )
    }

    /// Given a project with an issue and a warning
    /// When the editor validates it, rather than opens it
    /// Then it gets the same issues and warnings opening reports, from the same pipeline
    #[test]
    fn validating_a_project_reports_what_opening_it_reports() {
        let dir = project_with_an_issue_and_a_warning("diag-parity");
        let path = dir.to_string_lossy().to_string();

        let opened = read_package_project(path.clone()).expect("opens");
        let validated = validate_package_project(path).expect("validates");
        std::fs::remove_dir_all(&dir).ok();

        let as_json = |issues: &[PackageIssue]| serde_json::to_value(issues).expect("serializes");
        assert!(!validated.issues.is_empty() && !validated.warnings.is_empty());
        assert_eq!(as_json(&validated.issues), as_json(&opened.issues));
        assert_eq!(as_json(&validated.warnings), as_json(&opened.warnings));
    }

    /// Given a package with a parse error, a duplicate id and a semantic error (a player at a club that
    ///       does not exist)
    /// When the editor validates it, the CLI's `validate` pipeline (the one validation entry, then
    ///      package warnings) runs on the same directory, and the game validates it for import
    /// Then all three report the same findings, code for code: the editor's Validate cannot pass what
    ///      the CLI fails, or the reverse, and neither can pass what the game refuses
    #[test]
    fn editor_validate_and_cli_validate_report_the_same_findings() {
        let team = |id: &str| {
            format!(
                r##"{{"id":"{id}","name":"T","city":"C","country":"ENG","colors":{{"primary":"#000000","secondary":"#ffffff"}}}}"##
            )
        };
        let dir = temp_project(
            "diag-cli-parity",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"parity","name":"Parity","version":"1.0.0","license":"CC0-1.0"}"#,
                ),
                (
                    "teams/teams.json",
                    &format!(
                        r#"{{"schema":"team","items":[{},{},{{"id":"fc-bad","name":5}}]}}"#,
                        team("fc-a"),
                        team("fc-a")
                    ),
                ),
                (
                    "countries/qq.json",
                    r#"{"schema":"country","id":"QQ","name":"Qland"}"#,
                ),
                (
                    "players/players.json",
                    r#"{"schema":"player","items":[{"id":"p1","name":"P One","club":"ghost-fc","nationality":"ENG","position":"Striker","overall":70}]}"#,
                ),
            ],
        );

        let validated = validate_package_project(dir.to_string_lossy().to_string()).expect("ok");
        let (pkg, errors) = load_world_package(&dir);
        let cli_warnings = ofm_core::generator::package_warnings(&pkg);
        let [editor_keys, cli_keys, game_keys] = editor_cli_and_game_findings(&dir);
        std::fs::remove_dir_all(&dir).ok();
        // The game's validation of the same package says the same, finding for finding.
        assert_eq!(editor_keys, game_keys);
        assert_eq!(cli_keys, game_keys);

        let key = |code: &str, file: &str, params: &[(String, String)]| {
            let mut params = params.to_vec();
            params.sort();
            format!("{code}|{file}|{params:?}")
        };
        let mut editor: Vec<String> = validated
            .issues
            .iter()
            .map(|i| {
                let mut p: Vec<(String, String)> = i
                    .params
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                p.sort();
                key(&i.code, &i.file, &p)
            })
            .collect();
        let mut cli: Vec<String> = errors
            .iter()
            .map(|e| key(&e.code, &e.file, &e.params))
            .collect();
        editor.sort();
        cli.sort();
        assert_eq!(editor, cli);
        assert!(
            validated
                .issues
                .iter()
                .any(|i| i.code.ends_with("duplicateId")),
            "the duplicate id must be among the findings: {:?}",
            validated.issues.iter().map(|i| &i.code).collect::<Vec<_>>()
        );
        assert!(
            validated.issues.len() >= 3,
            "parse error, duplicate id and unknown club are three findings: {:?}",
            validated.issues.iter().map(|i| &i.code).collect::<Vec<_>>()
        );
        let warning_key = |code: &str, file: &str| format!("{code}|{file}");
        let mut editor_warnings: Vec<String> = validated
            .warnings
            .iter()
            .map(|w| warning_key(&w.code, &w.file))
            .collect();
        let mut cli_warning_keys: Vec<String> = cli_warnings
            .iter()
            .map(|w| warning_key(&w.code, &w.file))
            .collect();
        editor_warnings.sort();
        cli_warning_keys.sort();
        assert!(!cli_warning_keys.is_empty(), "the fixture must warn");
        assert_eq!(editor_warnings, cli_warning_keys);
    }

    /// The findings of one reporter as comparable keys: code, file and sorted params.
    fn finding_keys<'a>(
        findings: impl Iterator<Item = (&'a str, &'a str, Vec<(String, String)>)>,
    ) -> Vec<String> {
        let mut keys: Vec<String> = findings
            .map(|(code, file, mut params)| {
                params.sort();
                format!("{code}|{file}|{params:?}")
            })
            .collect();
        keys.sort();
        keys
    }

    /// Given clubs, players and staff outside the editor's suggested ranges,
    /// when validating the project, then every advisory is a backend warning
    /// on the source field and none prevents loading the package.
    #[test]
    fn the_editor_reports_each_advisory_on_its_source_field() {
        let workspace = tempfile::tempdir().unwrap();
        let dir = workspace.path();
        for (name, body) in [
            (
                "clubs.json",
                r##"{"schema":"team","id":"fc","name":" ","city":"","country":"","colors":{"primary":"#abc","secondary":"#ABCDEG"},"reputationRange":[0,1000]}"##,
            ),
            (
                "players.json",
                r#"{"schema":"player","items":[{"id":"p","overall":100},{"id":"q","attributes":{"pace":0,"stamina":1,"strength":99,"passing":50,"shooting":50,"tackling":50,"dribbling":50,"defending":50,"positioning":50,"vision":50,"decisions":50}}]}"#,
            ),
            (
                "staff.json",
                r#"{"schema":"staff","id":"s","attributes":{"coaching":1,"judgingAbility":255,"judgingPotential":99,"physiotherapy":50}}"#,
            ),
        ] {
            std::fs::write(dir.join(name), body).unwrap();
        }
        let validated = validate_package_project(dir.to_string_lossy().into_owned()).unwrap();
        let (pkg, errors) = load_world_package(dir);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(validated.issues.is_empty());
        let warnings = ofm_core::generator::package_warnings(&pkg);
        assert_eq!(validated.warnings.len(), warnings.len());
        assert_eq!(warnings.len(), 8, "{warnings:?}");
        for (file, field, code) in [
            ("clubs.json", "name", "blankTeamField"),
            ("clubs.json", "city", "blankTeamField"),
            ("clubs.json", "country", "blankTeamField"),
            ("clubs.json", "colors.primary", "nonStandardTeamColor"),
            ("clubs.json", "colors.secondary", "nonStandardTeamColor"),
            ("players.json", "overall", "ratingOutsideRange"),
            ("players.json", "attributes.pace", "ratingOutsideRange"),
            (
                "staff.json",
                "attributes.judgingAbility",
                "ratingOutsideRange",
            ),
        ] {
            let key = format!("be.warning.package.{code}");
            assert!(
                validated.warnings.iter().any(|w| w.code == key
                    && w.file == file
                    && w.params.get("field").map(String::as_str) == Some(field)),
                "{file}: {field}"
            );
            assert!(warnings.iter().any(|w| w.code == key
                && w.file == file
                && w.params.contains(&("field".into(), field.into()))));
        }
        workspace.close().unwrap();
    }

    /// Given a package breaking existing hard limits, when validating it,
    /// then the editor, command line and game still agree on the error keys.
    #[test]
    fn invalid_wire_values_and_team_ranges_still_fail_validation() {
        let workspace = tempfile::tempdir().unwrap();
        let dir = workspace.path();
        for (name, body) in [
            (
                "clubs.json",
                r##"{"schema":"team","items":[{"id":"fc","name":"FC","city":"City","country":"ENG","colors":{"primary":"#abcdef","secondary":"#000000"},"reputationRange":[1001,1]},{"id":"missing","name":"No city"}]}"##,
            ),
            (
                "players.json",
                r#"{"schema":"player","items":[{"id":"p","potential":0},{"id":"q","overall":256},{"id":"r","age":4294967296},{"id":"s","value":9007199254740992}]}"#,
            ),
        ] {
            std::fs::write(dir.join(name), body).unwrap();
        }
        let [editor, cli, game] = editor_cli_and_game_findings(dir);
        assert_eq!(editor, cli);
        assert_eq!(editor, game);
        for key in [
            "outOfRange",
            "reversedRange",
            "potentialOutOfRange",
            "playerFieldOutOfRange",
        ] {
            assert!(
                editor
                    .iter()
                    .any(|finding| finding.starts_with(&format!("be.error.package.{key}|"))),
                "{editor:?}"
            );
        }
        assert_eq!(
            editor
                .iter()
                .filter(|finding| finding.starts_with("be.error.package.invalidEntity|"))
                .count(),
            3,
            "{editor:?}"
        );
        workspace.close().unwrap();
    }

    /// The same package, asked of its three entry points: the package editor's Validate, the one
    /// loader `ofm-cli validate` calls (`load_world_package`), and the game's validation on import
    /// and career start.
    fn editor_cli_and_game_findings(dir: &std::path::Path) -> [Vec<String>; 3] {
        let path = dir.to_string_lossy().to_string();
        let editor = validate_package_project(path.clone()).expect("the editor validates");
        let (_, cli) = load_world_package(dir);
        let game = crate::commands::game::validate_world_package(path).expect("the game validates");
        [
            finding_keys(editor.issues.iter().map(|i| {
                (
                    i.code.as_str(),
                    i.file.as_str(),
                    i.params
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect(),
                )
            })),
            finding_keys(
                cli.iter()
                    .map(|e| (e.code.as_str(), e.file.as_str(), e.params.clone())),
            ),
            finding_keys(game.iter().map(|i| {
                (
                    i.code.as_str(),
                    i.file.as_str(),
                    i.params
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect(),
                )
            })),
        ]
    }

    fn shared_club_project(south_target: &str) -> tempfile::TempDir {
        let workspace = tempfile::tempdir().unwrap();
        let dir = workspace.path();
        let teams = ["p", "q", "x", "a", "b", "c", "d"].map(|id| {
            serde_json::json!({
                "id":id, "name":id, "city":"City", "country":"ENG",
                "colors":{"primary":"#000000","secondary":"#ffffff"}
            })
        });
        std::fs::write(
            dir.join("teams.json"),
            serde_json::json!({
                "schema":"team","items":teams
            })
            .to_string(),
        )
        .unwrap();
        let mut leagues = vec![
            ("top", ["p", "q"], None),
            ("north", ["x", "a"], Some("top")),
            ("south", ["b", "x"], Some(south_target)),
        ];
        if south_target != "top" {
            leagues.push((south_target, ["c", "d"], None));
        }
        for (id, clubs, target) in leagues {
            let priority = u32::from(id == "south" && south_target != "top");
            let mut league = serde_json::json!({
                "schema":"competition","id":id,"name":id,"type":"League","scope":"Domestic",
                "priority":priority,
                "countryId":"ENG","format":{"kind":"LeagueTable"},"participants":{"explicit":clubs}
            });
            if let Some(target) = target {
                league["berths"] = serde_json::json!([{
                    "target":target,"rule":{"kind":"positionRange","from":1,"to":1}
                }]);
            }
            std::fs::write(dir.join(format!("{id}.json")), league.to_string()).unwrap();
        }
        workspace
    }

    /// Given two feeder lists sharing one club, when the editor, CLI and career load the package,
    /// then all three locate the conflict and name the club and both feeders.
    #[test]
    fn every_package_reader_names_the_club_and_both_overlapping_feeders() {
        let workspace = shared_club_project("top");
        let dir = workspace.path();
        let [editor, cli, game] = editor_cli_and_game_findings(dir);
        assert_eq!(editor, cli);
        assert_eq!(editor, game);
        assert_eq!(editor.len(), 1, "{editor:?}");
        assert!(
            editor[0].starts_with("be.error.competitionDef.overlappingFeeders|south.json|"),
            "{editor:?}"
        );
        for value in ["north", "south", "x"] {
            assert!(editor[0].contains(&format!("\"{value}\"")), "{editor:?}");
        }
    }

    /// Given a shared club with two destinations, when the editor checks the package,
    /// then it names the club and both feeders and the game still accepts the package.
    #[test]
    fn the_editor_warns_about_a_double_registration_without_blocking_the_career() {
        let workspace = shared_club_project("other");
        let dir = workspace.path();
        let path = dir.to_string_lossy().into_owned();
        let editor = validate_package_project(path.clone()).unwrap();
        assert!(editor.issues.is_empty());
        assert!(crate::commands::game::validate_world_package(path)
            .unwrap()
            .is_empty());
        let warnings: Vec<_> = editor
            .warnings
            .iter()
            .filter(|issue| issue.code == "be.warning.package.sharedClub")
            .collect();
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].file, "south.json");
        assert_eq!(warnings[0].params["team"], "x");
        assert_eq!(warnings[0].params["competition"], "south");
        assert_eq!(warnings[0].params["other"], "north");
    }

    /// Given a patch package naming a club only its base can define, opened and validated alone
    /// When the editor lists what is wrong with it
    /// Then there is no issue (the CLI passes it alone too), and a warning says its club references
    ///      were not checked: the stack, not the package, decides them (#1364).
    #[test]
    fn a_lone_patch_naming_a_club_gets_a_warning_and_no_issue() {
        let dir = temp_project(
            "diag-lone-patch",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"patchy","name":"Patchy","version":"1.0.0","license":"CC0-1.0","packageType":"patch"}"#,
                ),
                (
                    "players/players.json",
                    r#"{"schema":"player","items":[{"id":"p1","name":"P One","club":"base-fc","nationality":"ENG","position":"Striker","overall":70}]}"#,
                ),
            ],
        );

        let validated = validate_package_project(dir.to_string_lossy().to_string()).expect("ok");
        std::fs::remove_dir_all(&dir).ok();

        let codes = |issues: &[PackageIssue]| -> Vec<String> {
            issues.iter().map(|issue| issue.code.clone()).collect()
        };
        assert!(
            validated.issues.is_empty(),
            "{:?}",
            codes(&validated.issues)
        );
        assert!(
            validated
                .warnings
                .iter()
                .any(|w| w.code == "be.warning.package.patchClubRefsUnverified"),
            "{:?}",
            codes(&validated.warnings)
        );
    }

    /// Given a project with thousands of entities' worth of data
    /// When the editor validates it
    /// Then the response carries diagnostics only: no entity collection crosses the IPC boundary
    ///      (the open response was 10.5 MB on a large package, only to read its issue list)
    #[test]
    fn validating_a_project_returns_no_entities() {
        let dir = project_with_an_issue_and_a_warning("diag-shape");
        let validated = validate_package_project(dir.to_string_lossy().to_string()).expect("ok");
        std::fs::remove_dir_all(&dir).ok();

        let value = serde_json::to_value(&validated).expect("serializes");
        let mut keys: Vec<&str> = value
            .as_object()
            .expect("an object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, vec!["issues", "warnings"]);
    }

    /// Given a path that is not a package project, and one that resolves to nothing readable
    /// When the editor validates each
    /// Then it is refused with the same key opening it gives, so Validate never reports "valid" for
    ///      something Open would refuse
    #[test]
    fn validating_refuses_what_opening_refuses() {
        let missing = std::env::temp_dir().join("ofm-editor-open-diag-missing");
        std::fs::remove_dir_all(&missing).ok();
        let unreadable = temp_project(
            "diag-unreadable",
            &[(
                "package.json",
                r#"{"schema":"world","id":"u","name":"U","version":"1.0.0","license":"CC0-1.0","formatVersion":99}"#,
            )],
        );
        for dir in [&missing, &unreadable] {
            let path = dir.to_string_lossy().to_string();
            assert_eq!(
                validate_package_project(path.clone()).err(),
                read_package_project(path).err()
            );
        }
        assert!(read_package_project(unreadable.to_string_lossy().to_string()).is_err());
        std::fs::remove_dir_all(&unreadable).ok();
    }

    /// Given a project whose league lists one of its clubs twice
    /// When the package editor opens it
    /// Then it opens, and its issue list names the competition and the repeated
    /// club, so the author can fix the list where it is written
    #[test]
    fn a_project_listing_a_club_twice_opens_with_the_repeat_reported() {
        let dir = temp_project(
            "repeated-club",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"rep","name":"Rep","version":"1.0.0","license":"CC0-1.0"}"#,
                ),
                (
                    "teams.json",
                    r##"{"schema":"team","items":[
                        {"id":"a","name":"A","city":"C","country":"ENG","colors":{"primary":"#000000","secondary":"#ffffff"}},
                        {"id":"b","name":"B","city":"C","country":"ENG","colors":{"primary":"#000000","secondary":"#ffffff"}}]}"##,
                ),
                (
                    "league.json",
                    r#"{"schema":"competition","id":"rep-league","name":"Rep League","type":"League","scope":"Domestic",
                        "format":{"kind":"LeagueTable"},"participants":{"explicit":["a","b","a"]}}"#,
                ),
            ],
        );

        let data = read_package_project(dir.to_string_lossy().to_string())
            .expect("a repeated club is an issue to fix, not a reason to refuse the project");
        std::fs::remove_dir_all(&dir).ok();

        let repeats: Vec<_> = data
            .issues
            .iter()
            .filter(|issue| issue.code == "be.error.competitionDef.duplicateTeam")
            .collect();
        assert_eq!(
            repeats.len(),
            1,
            "{:?}",
            data.issues.iter().map(|i| &i.code).collect::<Vec<_>>()
        );
        assert_eq!(repeats[0].file, "league.json");
        assert_eq!(repeats[0].params.get("team").map(String::as_str), Some("a"));
        assert_eq!(
            repeats[0].params.get("competition").map(String::as_str),
            Some("rep-league")
        );
    }

    /// A package whose content is unreadable must still be refused — the guard
    /// narrowed to ignore metadata, not to stop protecting the source.
    #[test]
    fn an_unreadable_package_is_still_refused() {
        let dir = temp_project(
            "unreadable",
            &[(
                "package.json",
                r#"{"schema":"world","id":"u","name":"U","version":"1.0.0","license":"CC0-1.0","formatVersion":99}"#,
            )],
        );

        let result = read_package_project(dir.to_string_lossy().to_string());

        assert!(
            result.is_err(),
            "a package written against a newer format must not open as a blank project"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_package_with_entities_in_subdirectories_opens_with_all_of_them() {
        // The other half of the reported bug: refusing what is not a package is
        // only useful if the real one still opens. Shaped like the package that
        // was reported — a manifest at the root, entities spread across
        // subdirectories, some files holding several entities.
        let dir = temp_project(
            "real-shape",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"brazil-1962","name":"Brazil 1962","version":"1.0.0","license":"CC0-1.0"}"#,
                ),
                (
                    "teams/teams.json",
                    r##"{"schema":"team","items":[
                        {"id":"santos","name":"Santos","city":"Santos","country":"BR",
                         "colors":{"primary":"#ffffff","secondary":"#000000"}},
                        {"id":"palmeiras","name":"Palmeiras","city":"Sao Paulo","country":"BR",
                         "colors":{"primary":"#00aa00","secondary":"#ffffff"}}
                    ]}"##,
                ),
                (
                    "players/santos.json",
                    r#"{"schema":"player","items":[
                        {"id":"pele","name":"Pele","firstName":"Edson","lastName":"Nascimento",
                         "club":"santos","nationality":"BR","position":"Striker","overall":99}
                    ]}"#,
                ),
            ],
        );

        let data = read_package_project(dir.to_string_lossy().to_string())
            .expect("a package with real content must open");

        assert_eq!(data.meta.id, "brazil-1962");
        assert_eq!(data.teams.len(), 2);
        assert_eq!(data.players.len(), 1);
        assert!(
            data.issues.is_empty(),
            "unexpected issues: {}",
            data.issues.len()
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn pointing_the_editor_at_an_ofm_archive_is_refused() {
        // Reported from real use: "Open in Editor" on an installed package
        // showed an empty editor, for a package that loads fine in the game.
        // An installed package is a `.ofm` *file*, and this command takes a
        // directory — walking a file finds no entity files, which produced an
        // empty package and, because nothing failed, *no errors*. So the
        // "must not open as a blank project" guard never fired.
        let dir = temp_project("ofm-archive", &[]);
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("brazil-1962.ofm");
        std::fs::write(&archive, b"PK\x03\x04 not really a zip").unwrap();

        let result = read_package_project(archive.to_string_lossy().to_string());

        assert!(
            result.is_err(),
            "an archive is not a package directory and must not open as a blank project"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn opening_a_directory_that_is_not_there_is_refused() {
        // A recent-projects entry outlives the directory it points at. Reading
        // one that has been moved or deleted resolves to nothing at all, which
        // is the same blank-project failure by another route.
        let dir = std::env::temp_dir().join("ofm-editor-open-vanished");
        std::fs::remove_dir_all(&dir).ok();

        let result = read_package_project(dir.to_string_lossy().to_string());

        assert!(
            result.is_err(),
            "a missing directory must not open as a blank project"
        );
    }

    #[test]
    fn a_folder_with_no_package_in_it_is_refused() {
        // Picking the wrong folder is easy to do and, before this, indistinguishable
        // from opening a real package that happened to be empty.
        let dir = temp_project("not-a-package", &[("notes.txt", "just some files")]);

        let result = read_package_project(dir.to_string_lossy().to_string());

        assert!(
            result.is_err(),
            "a folder with no manifest and no entities is not a package"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn opening_a_package_from_a_newer_format_reports_the_version() {
        // The user-visible symptom was an editor with nothing in it. Opening
        // must fail with the actual reason instead, because a blank project
        // that Save writes back is how an unreadable package becomes a
        // destroyed one.
        let dir = temp_project(
            "future-format",
            &[(
                "package.json",
                r#"{"schema":"world","id":"future","name":"Future","formatVersion":99}"#,
            )],
        );

        let result = read_package_project(dir.to_string_lossy().to_string());

        assert_eq!(
            result.err().as_deref(),
            Some("be.error.package.unsupportedFormatVersion?version=99&supported=1"),
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn opening_a_package_of_entirely_unknown_schemas_is_refused() {
        let dir = temp_project(
            "unknown-schema",
            &[(
                "stuff.json",
                r#"{"schema":"quantum-club","id":"x","name":"X"}"#,
            )],
        );

        let result = read_package_project(dir.to_string_lossy().to_string());

        assert_eq!(
            result.err().as_deref(),
            Some("be.error.package.unknownSchema?schema=quantum-club"),
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_partly_broken_package_still_opens_for_repair() {
        // Repairing a broken package is exactly what the editor is for, so a
        // package that yields *some* content must keep opening, issues and all.
        let dir = temp_project(
            "partly-broken",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"partly","name":"Partly"}"#,
                ),
                (
                    "teams.json",
                    r##"{"schema":"team","items":[{"id":"zed-fc","name":"Zed FC","city":"Zedtown",
                    "country":"ZZ","colors":{"primary":"#000","secondary":"#fff"}}]}"##,
                ),
                ("broken.json", r#"{"schema":"nonsense","id":"n"}"#),
            ],
        );

        let Ok(data) = read_package_project(dir.to_string_lossy().to_string()) else {
            panic!("a package with usable content must still open");
        };

        assert_eq!(data.teams.len(), 1, "the readable club should survive");
        assert!(
            !data.issues.is_empty(),
            "the unreadable file should still be reported as an issue",
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Given a new world with a manual id and sample selection, when created
    /// in a fixed year, then its manifest combines them with the shared defaults.
    #[test]
    fn the_editor_writes_the_shared_package_defaults() {
        let root = tempfile::tempdir().unwrap();
        let input: WorldMetaDef = serde_json::from_value(serde_json::json!({
            "id": "tokyo", "name": "東京", "author": "Sam", "description": "Season",
            "defaultFollowedCompetitions": ["cup"]
        }))
        .unwrap();
        let dir = create_world_project_internal(root.path(), "tokyo", input, 2037).unwrap();
        let mut expected =
            ofm_core::generator::new_package_meta("東京", "Sam", "1.0.0", "database", 2037);
        expected.id = "tokyo".into();
        expected.description = "Season".into();
        expected.default_followed_competitions = vec!["cup".into()];
        let manifest = std::fs::read(Path::new(&dir).join("package.json")).unwrap();
        assert_eq!(
            serde_json::from_slice::<WorldMetaDef>(&manifest).unwrap(),
            expected
        );
    }

    fn test_meta() -> WorldMetaDef {
        WorldMetaDef {
            id: "round-trip-test".to_string(),
            name: "Round Trip".to_string(),
            ..Default::default()
        }
    }

    /// Given an unsafe package id, when creating in a chosen folder, then nothing is written.
    #[test]
    fn the_editor_refuses_an_uninstallable_package_id() {
        let dir = temp_project("invalid-new-id", &[]);
        let mut meta = test_meta();
        meta.id = "assets".into();
        let error = create_package_project(dir.to_string_lossy().into_owned(), meta).unwrap_err();
        assert_eq!(error, "be.error.package.invalidPackageId?id=assets");
        assert!(!dir.exists());
    }

    #[test]
    fn creating_a_project_here_matches_what_the_cli_scaffolds() {
        // The editor's New Package and `ofm-cli new` must produce the same
        // package. They agree today because both delegate to
        // `scaffold_package` — this asserts that `create_package_project` still
        // *does* delegate, rather than growing a second skeleton of its own,
        // which is exactly how the manifest drifted before (`fallbackLeague` and
        // `logo` reached the editor's output and never reached the CLI's).
        //
        // Comparing the command against the shared function is the only crossing
        // available from this crate: `cmd_new` lives in the CLI binary. Calling
        // `scaffold_package` twice and diffing would compare a function with
        // itself and could never fail.
        let meta =
            ofm_core::generator::new_package_meta("Parity", "Author", "1.0.0", "database", 2037);

        let via_command = std::env::temp_dir().join("ofm-editor-parity-command");
        std::fs::remove_dir_all(&via_command).ok();
        create_package_project(via_command.to_string_lossy().to_string(), meta.clone())
            .expect("the editor creates a project");

        let via_core = std::env::temp_dir().join("ofm-editor-parity-core");
        std::fs::remove_dir_all(&via_core).ok();
        ofm_core::generator::scaffold_package(&via_core, &meta)
            .expect("the shared scaffolder runs");

        let listing = |root: &std::path::Path| {
            let mut found: Vec<(String, String)> = Vec::new();
            let mut stack = vec![root.to_path_buf()];
            while let Some(dir) = stack.pop() {
                for entry in std::fs::read_dir(&dir).expect("readable").flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        stack.push(path);
                    } else {
                        let rel = path
                            .strip_prefix(root)
                            .expect("under root")
                            .to_string_lossy()
                            .replace('\\', "/");
                        found.push((rel, std::fs::read_to_string(&path).expect("readable")));
                    }
                }
            }
            found.sort();
            found
        };

        assert_eq!(listing(&via_command), listing(&via_core));
        std::fs::remove_dir_all(&via_command).ok();
        std::fs::remove_dir_all(&via_core).ok();
    }

    #[test]
    fn package_editor_round_trip_all_entities() {
        let dir = std::env::temp_dir().join(format!(
            "ofm-rt-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));

        create_package_project(dir.to_str().unwrap().to_string(), test_meta()).unwrap();

        let confederations = vec![ConfederationDef {
            id: "europe".to_string(),
            name: "Europe".to_string(),
        }];
        let countries = vec![CountryDef {
            id: "ENG".to_string(),
            name: "England".to_string(),
            confederation: "europe".to_string(),
        }];
        let teams = vec![TeamDef {
            id: "man-utd".to_string(),
            name: "Manchester United".to_string(),
            short_name: "MUN".to_string(),
            city: "Manchester".to_string(),
            country: "ENG".to_string(),
            colors: TeamColorsDef {
                primary: "#da291c".to_string(),
                secondary: "#ffe500".to_string(),
            },
            play_style: "Balanced".to_string(),
            stadium_name: "Old Trafford".to_string(),
            reputation_range: Some([700, 900]),
            finance_range: None,
            logo: None,
            kit_pattern: None,
            founded_year: None,
        }];

        // Player WITH explicit attributes — exercises camelCase serde mapping and Position round-trip
        let players = vec![PlayerDef {
            id: "rooney".to_string(),
            name: "Wayne Rooney".to_string(),
            first_name: "Wayne".to_string(),
            last_name: "Rooney".to_string(),
            club: "man-utd".to_string(),
            nationality: "ENG".to_string(),
            position: Position::Striker,
            date_of_birth: Some("1985-10-24".to_string()),
            age: None,
            overall: None,
            potential: Some(93),
            attributes: Some(PlayerAttributes {
                pace: 75,
                stamina: 80,
                strength: 72,
                agility: 68,
                passing: 78,
                shooting: 88,
                tackling: 55,
                dribbling: 80,
                defending: 45,
                positioning: 85,
                vision: 78,
                decisions: 82,
                composure: 80,
                aggression: 72,
                teamwork: 75,
                leadership: 70,
                handling: 15,
                reflexes: 15,
                aerial: 65,
            }),
            photo: None,
            footedness: None,
            youth: false,
            // A start and a length, which are valid together. An end date beside a
            // length is refused, so this stays one or the other.
            contract_start: Some("2020-07-01".to_string()),
            contract_end: None,
            contract_length: Some(4),
            wage: Some(250_000),
            value: Some(60_000_000),
            weak_foot: Some(4),
            alternate_positions: vec![Position::AttackingMidfielder],
            condition: Some(92),
            morale: Some(80),
            career_history: vec![
                // A club the package does not define: name only.
                PlayerCareerEntryDef {
                    season: 2002,
                    team_id: None,
                    team_name: "Everton".to_string(),
                    appearances: 77,
                    goals: 17,
                    assists: 6,
                },
                PlayerCareerEntryDef {
                    season: 2004,
                    team_id: Some("man-utd".to_string()),
                    team_name: "Manchester United".to_string(),
                    appearances: 29,
                    goals: 11,
                    assists: 7,
                },
            ],
        }];

        let mut pools = HashMap::new();
        pools.insert(
            "ENG".to_string(),
            NamePool {
                first_names: vec!["James".to_string(), "John".to_string()],
                last_names: vec!["Smith".to_string(), "Jones".to_string()],
            },
        );
        let names = NamesDefinition {
            version: 1,
            description: "Test names".to_string(),
            pools,
        };

        // Competition WITH selector — exercises type PascalCase and SelectorKind camelCase serde
        let competitions = vec![CompetitionDefinition {
            id: "premier-league".to_string(),
            name: "Premier League".to_string(),
            r#type: CompetitionType::League,
            scope: CompetitionScope::Domestic,
            region_id: None,
            country_id: Some("ENG".to_string()),
            required_region_ids: vec![],
            priority: 1,
            format: FormatDef {
                kind: CompetitionFormat::LeagueTable,
                legs: None,
                group_size: None,
                qualifiers_per_group: None,
                best_third_qualifiers: None,
            },
            participants: ParticipantSpec {
                explicit: None,
                selector: Some(SelectorSpec {
                    kind: SelectorKind::AllInCountry,
                    country: Some("ENG".to_string()),
                    region: None,
                    count: None,
                    exclude_competitions: vec![],
                    source_competition: None,
                }),
            },
            berths: vec![],
            season_start_month: None,
            season_start_day: None,
            name_key: None,
            logo: None,
            calendar: None,
        }];

        let staff = vec![StaffDef {
            id: "fergie".to_string(),
            first_name: "Alex".to_string(),
            last_name: "Ferguson".to_string(),
            club: "man-utd".to_string(),
            nationality: "ENG".to_string(),
            role: StaffRole::AssistantManager,
            attributes: Some(StaffAttributes {
                coaching: 90,
                judging_ability: 85,
                judging_potential: 80,
                physiotherapy: 30,
            }),
            specialization: None,
            date_of_birth: Some("1941-12-31".to_string()),
            age: None,
            known_as: None,
        }];

        save_package_project(SavePackageRequest {
            dir: dir.to_str().unwrap().to_string(),
            meta: Some(test_meta()),
            confederations: Some(confederations),
            countries: Some(countries),
            teams: Some(teams),
            players: Some(players),
            staff: Some(staff),
            names: Some(names),
            competitions: Some(competitions),
        })
        .unwrap();

        let loaded = read_package_project(dir.to_str().unwrap().to_string()).unwrap();

        assert_eq!(loaded.confederations.len(), 1);
        assert_eq!(loaded.confederations[0].id, "europe");
        assert_eq!(loaded.confederations[0].name, "Europe");

        assert_eq!(loaded.countries.len(), 1);
        assert_eq!(loaded.countries[0].id, "ENG");
        assert_eq!(loaded.countries[0].confederation, "europe");

        assert_eq!(loaded.teams.len(), 1);
        assert_eq!(loaded.teams[0].id, "man-utd");
        assert_eq!(loaded.teams[0].colors.primary, "#da291c");

        // Exercises camelCase mapping: firstName/lastName/dateOfBirth/position
        assert_eq!(loaded.players.len(), 1);
        let p = &loaded.players[0];
        assert_eq!(p.id, "rooney");
        assert_eq!(p.first_name, "Wayne");
        assert_eq!(p.last_name, "Rooney");
        assert_eq!(p.position, Position::Striker);
        assert_eq!(p.date_of_birth.as_deref(), Some("1985-10-24"));
        let attrs = p
            .attributes
            .as_ref()
            .expect("attributes must survive round-trip");
        assert_eq!(attrs.shooting, 88);
        assert_eq!(attrs.pace, 75);
        // An authored ceiling has to come back out of the project the editor wrote.
        assert_eq!(p.potential, Some(93), "potential must survive round-trip");

        // The contract, status and career fields the editor can now author.
        assert_eq!(p.contract_start.as_deref(), Some("2020-07-01"));
        assert_eq!(p.contract_end, None);
        assert_eq!(p.contract_length, Some(4));
        assert_eq!(p.wage, Some(250_000));
        assert_eq!(p.value, Some(60_000_000));
        assert_eq!(p.weak_foot, Some(4));
        assert_eq!(p.alternate_positions, vec![Position::AttackingMidfielder]);
        assert_eq!(p.condition, Some(92));
        assert_eq!(p.morale, Some(80));
        assert_eq!(p.career_history.len(), 2);
        assert_eq!(p.career_history[0].team_id, None);
        assert_eq!(p.career_history[0].team_name, "Everton");
        assert_eq!(p.career_history[1].team_id.as_deref(), Some("man-utd"));
        assert_eq!(p.career_history[1].goals, 11);

        let names_rt = loaded.names.expect("names must survive round-trip");
        let eng = names_rt
            .pools
            .get("ENG")
            .expect("ENG pool must survive round-trip");
        assert_eq!(eng.first_names, ["James", "John"]);
        assert_eq!(eng.last_names, ["Smith", "Jones"]);

        // Staff round-trip
        assert_eq!(loaded.staff.len(), 1);
        let s = &loaded.staff[0];
        assert_eq!(s.id, "fergie");
        assert_eq!(s.first_name, "Alex");
        assert_eq!(s.role, StaffRole::AssistantManager);
        assert_eq!(s.club, "man-utd");
        let s_attrs = s
            .attributes
            .as_ref()
            .expect("staff attributes must survive round-trip");
        assert_eq!(s_attrs.coaching, 90);

        // Exercises competition type PascalCase and selector kind camelCase
        assert_eq!(loaded.competitions.len(), 1);
        let c = &loaded.competitions[0];
        assert_eq!(c.id, "premier-league");
        assert_eq!(c.r#type, CompetitionType::League);
        assert_eq!(c.scope, CompetitionScope::Domestic);
        let sel = c
            .participants
            .selector
            .as_ref()
            .expect("selector must survive round-trip");
        assert_eq!(sel.kind, SelectorKind::AllInCountry);
        assert_eq!(sel.country.as_deref(), Some("ENG"));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn read_file_as_data_url_confines_reads_to_base_dir() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("ofm-asset-{unique}"));
        std::fs::create_dir_all(base.join("assets/images")).unwrap();
        let logo = base.join("assets/images/team.png");
        std::fs::write(&logo, b"\x89PNG\r\n").unwrap();

        // A logo inside the project dir resolves to a data URL.
        let ok = read_file_as_data_url(
            logo.to_str().unwrap().to_string(),
            base.to_str().unwrap().to_string(),
        );
        assert!(ok.unwrap().starts_with("data:image/png;base64,"));

        // A real, readable file that sits *outside* the base dir is rejected by
        // the containment check (it is not a missing-file error).
        let secret = std::env::temp_dir().join(format!("ofm-secret-{unique}.png"));
        std::fs::write(&secret, b"\x89PNG\r\n").unwrap();
        let denied = read_file_as_data_url(
            secret.to_str().unwrap().to_string(),
            base.to_str().unwrap().to_string(),
        );
        assert_eq!(denied, Err("be.error.invalidPath".to_string()));

        // A relative traversal that escapes the base is likewise rejected.
        let traversal = format!(
            "{}/assets/images/../../../{}",
            base.display(),
            secret.file_name().unwrap().to_str().unwrap()
        );
        let denied2 = read_file_as_data_url(traversal, base.to_str().unwrap().to_string());
        assert_eq!(denied2, Err("be.error.invalidPath".to_string()));

        std::fs::remove_dir_all(&base).ok();
        std::fs::remove_file(&secret).ok();
    }

    /// Given a save request as the frontend sends it, with some collections left out
    /// When it is deserialized
    /// Then a left-out collection is `None` and an empty list is `Some(empty)`: the two are not
    ///      the same request, and `null` reads as left out
    #[test]
    fn a_save_request_tells_an_omitted_collection_from_an_empty_one() {
        let request: SavePackageRequest =
            serde_json::from_str(r#"{"dir":"/p","teams":[],"players":null,"competitions":[]}"#)
                .expect("deserializes");

        assert_eq!(request.teams.as_ref().map(Vec::len), Some(0));
        assert!(request.players.is_none(), "null reads as left out");
        assert!(request.staff.is_none(), "an absent key is left out");
        assert!(request.meta.is_none() && request.names.is_none());
        assert_eq!(request.competitions.as_ref().map(Vec::len), Some(0));
    }

    /// Given a project whose manifest says what to follow under the names it had before the rename
    /// When the editor opens it and saves the details it was given, both as JSON, as the app does
    /// Then what to follow is still in the manifest, under the current names
    #[test]
    fn opening_and_saving_an_old_project_keeps_what_it_follows() {
        let dir = temp_project(
            "old-followed-names",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"old","name":"Old","version":"1.0.0","license":"CC0-1.0",
                        "defaultActiveRegions":["asia"],"defaultActiveCompetitions":["jpn-1"]}"#,
                ),
                // Without an entity the editor would refuse to open it, as it would any empty project
                // with an error: the competition is not in it.
                (
                    "countries/jpn.json",
                    r#"{"schema":"country","id":"JPN","name":"Japan","confederation":"asia"}"#,
                ),
            ],
        );
        let path = dir.to_string_lossy().to_string();

        let opened = serde_json::to_value(read_package_project(path.clone()).expect("opens"))
            .expect("reaches the editor");
        let request = serde_json::json!({ "dir": path, "meta": opened["meta"] });
        save_package_project(serde_json::from_value(request).expect("is understood"))
            .expect("saves");
        let text = std::fs::read_to_string(dir.join("package.json")).expect("the manifest");
        std::fs::remove_dir_all(&dir).ok();

        let manifest: serde_json::Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(
            manifest["defaultFollowedRegions"],
            serde_json::json!(["asia"])
        );
        assert_eq!(
            manifest["defaultFollowedCompetitions"],
            serde_json::json!(["jpn-1"])
        );
        assert!(!text.contains("defaultActive"), "{text}");
    }

    /// Given an open project with clubs and players on disk
    /// When the editor saves a request holding only the clubs
    /// Then the receipt names the clubs alone and the players' file is byte for byte as before
    #[test]
    fn saving_only_the_clubs_acknowledges_only_the_clubs() {
        let dir = temp_project(
            "save-only-teams",
            &[
                (
                    "package.json",
                    r#"{"schema":"world","id":"only","name":"Only","version":"1.0.0","license":"CC0-1.0"}"#,
                ),
                (
                    "teams/teams.json",
                    r##"{"schema":"team","items":[{"id":"fc-a","name":"FC A","city":"C","country":"ENG","colors":{"primary":"#000000","secondary":"#ffffff"}}]}"##,
                ),
            ],
        );
        let path = dir.to_string_lossy().to_string();
        std::fs::create_dir_all(dir.join("players")).expect("dir");
        let players = r#"{"schema":"player","items":[]}"#;
        std::fs::write(dir.join("players/p.json"), players).expect("written");
        let opened = read_package_project(path.clone()).expect("opens");

        let receipt = save_package_project(SavePackageRequest {
            dir: path,
            meta: None,
            confederations: None,
            countries: None,
            teams: Some(opened.teams),
            players: None,
            staff: None,
            names: None,
            competitions: None,
        })
        .expect("saves");
        let after = std::fs::read_to_string(dir.join("players/p.json")).expect("readable");
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(receipt.saved, vec!["teams".to_string()]);
        assert_eq!(after, players);
    }
}

/// The project directory an archive is edited in, named after the package it
/// declares rather than after the file.
///
/// The manifest id, because the filename is not an identity: "Open package
/// file" takes any `.ofm` from anywhere on disk, and two of them called
/// `pkg.ofm` are two different packages that must not share a project. Only
/// installed archives are already named `<id>.ofm`, and only because
/// `install_package` renames them.
fn project_name_for(ofm: &Path) -> String {
    let declared = ofm_core::generator::read_package_manifest_from_ofm(ofm).map(|meta| meta.id);
    let stem = ofm
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();

    // In order of how well it identifies the package, and every candidate has to
    // clear `is_safe_project_name` — neither an authored id nor a filename is
    // under our control, and both end up as a path segment.
    for candidate in [declared.unwrap_or_default(), stem, slugify(ofm)] {
        if is_safe_project_name(&candidate) {
            return candidate;
        }
    }
    "package".to_string()
}

/// Whether `name` can be joined onto the projects root as a single directory.
///
/// Stricter than [`sanitize_entity_id`], which lets `.` through: `file_stem`
/// returns `..` for `...ofm` and `.` for `..ofm`, and joining either walks *out*
/// of the projects root — into the app-data directory itself, which is then what
/// the archive extracts over.
fn is_safe_project_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
}

/// A last-resort name from the archive's filename, with everything that could
/// mean something to a path replaced. Deterministic, so the same archive keeps
/// finding the same project.
fn slugify(ofm: &Path) -> String {
    ofm.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

/// Whether the package in `dir` is the one `name` stands for.
///
/// Read from the manifest rather than from the folder name, because the folder
/// name is exactly what cannot be trusted here.
fn declares(dir: &Path, name: &str) -> bool {
    let (pkg, _) = load_world_package(dir);
    pkg.meta.map(|meta| meta.id == name).unwrap_or(false)
}

/// Open the editing project for `ofm`, extracting the archive the first time.
///
/// The project is durable and it is the author's: once it exists, opening the
/// same archive again opens what they have, never the archive. Re-extracting
/// would discard every edit made since, and this directory is a project in
/// every sense that matters — it is added to recent projects and saved into
/// like any other, so nothing about it announces that it is disposable.
///
/// The cost is deliberate: a package updated or reinstalled underneath does not
/// refresh the project. Serving a stale copy is recoverable and visible in the
/// manifest; replacing an afternoon's editing is neither.
fn open_project_for_archive(
    ofm: &Path,
    project_dir: &Path,
    legacy_dir: &Path,
    project_name: &str,
) -> Result<(), String> {
    if project_dir.is_dir() && dir_is_nonempty(project_dir) {
        return Ok(());
    }

    // Adopt an extract left by the version of this that edited archives in
    // `world-editor-temp/`. It may hold work, and the author has no way to find
    // it once nothing points there any more.
    //
    // Only when it is the same package, though. That layout was keyed on the
    // *filename*, and two archives called `pkg.ofm` are two different packages —
    // adopting on the name alone would move one package's edits into the other
    // package's project, which is the worse half of the bug this replaced.
    if legacy_dir.is_dir() && dir_is_nonempty(legacy_dir) && declares(legacy_dir, project_name) {
        if let Some(parent) = project_dir.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        if std::fs::rename(legacy_dir, project_dir).is_ok() {
            return Ok(());
        }
    }

    // extract_ofm_to_dir removes the destination on any entry error, so a
    // rejected archive never leaves a partial tree behind.
    extract_ofm_to_dir(ofm, project_dir)
}

/// Open an installed or picked `.ofm` archive as an editable project, returning
/// the project directory. Extracts on first open and keeps the author's work on
/// every open after that.
#[tauri::command]
pub fn extract_ofm_for_editing(
    app_handle: tauri::AppHandle,
    ofm_path: String,
) -> Result<String, String> {
    let ofm = Path::new(&ofm_path);
    let name = project_name_for(ofm);

    let base_dir = app_handle
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?;
    // Alongside projects made with "New package", because that is what it is
    // now — not under `world-editor-temp`, which said the opposite.
    let project_dir = base_dir.join("world-editor").join(&name);
    // The old layout keyed on the filename, so that is where to look — but the
    // same stem that was unsafe as a project name is unsafe here too.
    let legacy_stem = ofm.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let legacy_dir =
        base_dir
            .join("world-editor-temp")
            .join(if is_safe_project_name(legacy_stem) {
                legacy_stem
            } else {
                &name
            });

    open_project_for_archive(ofm, &project_dir, &legacy_dir, &name)?;

    project_dir
        .to_str()
        .map(|s: &str| s.to_string())
        .ok_or_else(|| "be.error.invalidPath".to_string())
}

/// Validate then export a package directory to a .ofm archive.
#[tauri::command]
pub fn build_ofm(dir: String, output: String) -> Result<(), String> {
    let dir_path = Path::new(&dir);
    let out_path = Path::new(&output);

    let (_pkg, errors) = load_world_package(dir_path);
    if !errors.is_empty() {
        let summary = errors
            .iter()
            .map(|e| format!("{}: {}", e.file, e.code))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(format!(
            "be.error.package.validationFailed?errors={}",
            summary
        ));
    }

    export_directory_to_ofm(dir_path, out_path)
}

fn sanitize_entity_id(id: &str) -> Result<(), String> {
    // `:` too: on Windows a drive prefix (`C:evil`) makes `Path::join` replace the folder it joins to.
    if id.is_empty() || id.contains(['/', '\\', ':']) || id.contains("..") {
        return Err("be.error.invalidPath".to_string());
    }
    Ok(())
}

/// The entity kinds an asset is picked for, as named in an asset's file name.
const ASSET_KINDS: [&str; 4] = ["package", "team", "player", "competition"];

/// Copy a local image file into `<dir>/assets/images/<entity_kind>/<entity_id>.<ext>`
/// and return the relative path from the package root (e.g.
/// `assets/images/team/man-utd.png`).
///
/// The destination is named for the entity, so two entities picking files with
/// the same source name cannot overwrite each other. It sits in a folder for the
/// kind because an id is unique only within its kind: a package and its
/// competition, or a club and a player, may share one, and named by id alone their
/// images overwrote each other (#1201). A folder rather than a `<kind>-` prefix:
/// files named the old way, by id alone, sit directly in `assets/images/`, and a
/// prefixed name could be one of them (a team `team-fc-a`'s old logo is the new
/// name for a team `fc-a`). No old file is in a kind's folder, since an id cannot
/// contain `/`, so they all stay where the entities that point at them expect them.
#[tauri::command]
pub fn copy_package_asset(
    dir: String,
    entity_kind: String,
    entity_id: String,
    src_path: String,
) -> Result<String, String> {
    if !ASSET_KINDS.contains(&entity_kind.as_str()) {
        return Err("be.error.invalidPath".to_string());
    }
    sanitize_entity_id(&entity_id)?;

    let pkg_dir = Path::new(&dir);
    let src = Path::new(&src_path);

    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_lowercase();

    let assets_dir = pkg_dir.join("assets").join("images").join(&entity_kind);
    std::fs::create_dir_all(&assets_dir).map_err(|e| e.to_string())?;

    let dest_name = format!("{entity_id}.{ext}");
    let dest = assets_dir.join(&dest_name);
    // Re-picking the file already in place: copying a file onto itself truncates it.
    let same_file = matches!(
        (src.canonicalize(), dest.canonicalize()),
        (Ok(from), Ok(to)) if from == to
    );
    if !same_file {
        std::fs::copy(src, &dest).map_err(|e| e.to_string())?;
    }

    Ok(format!("assets/images/{entity_kind}/{dest_name}"))
}

/// Read a local file and return it as a data URL (`data:<mime>;base64,<data>`).
/// Used by the package editor to display local images without the asset protocol.
/// `base_dir` is required and the resolved path must be within it, preventing
/// a malicious package from using a crafted logo path to read arbitrary files.
#[tauri::command]
pub fn read_file_as_data_url(path: String, base_dir: String) -> Result<String, String> {
    use base64::Engine as _;

    let file_path = Path::new(&path);
    let abs_base = Path::new(&base_dir)
        .canonicalize()
        .map_err(|_| "be.error.invalidPath".to_string())?;
    let abs_path = file_path
        .canonicalize()
        .map_err(|_| "be.error.invalidPath".to_string())?;

    if !abs_path.starts_with(&abs_base) {
        return Err("be.error.invalidPath".to_string());
    }

    let bytes = std::fs::read(&abs_path).map_err(|e| e.to_string())?;

    let ext = abs_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        _ => "application/octet-stream",
    };

    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok(format!("data:{};base64,{}", mime, encoded))
}
