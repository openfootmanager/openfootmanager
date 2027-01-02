//! Creating packages: the project skeleton and the per-entity starter shapes.
//!
//! Reading a package was always shared — `load_world_package`, `validate_package`
//! and `export_directory_to_ofm` serve the CLI, the editor and the installer
//! alike. *Creating* one was not: `ofm-cli new` hand-wrote its manifest as a JSON
//! literal while the editor serialized [`WorldMetaDef`], so a field added to the
//! struct reached the editor for free and never reached the CLI. `fallbackLeague`
//! and `logo` were both missing from `ofm-cli new` output for exactly that
//! reason, and nothing failed — there was no test that could.
//!
//! Everything here is the one definition both front ends use. The parity tests at
//! the bottom are the mechanism, not a formality: they compare each template with
//! the definition's own field list ([`super::schema_field_paths`]), which does not
//! compile until a new field is added to it.

use std::path::Path;

use serde_json::{Value, json};

use super::package::WorldMetaDef;

/// The entity kinds a package can hold, and the only list of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityKind {
    World,
    Team,
    Player,
    Staff,
    Confederation,
    Country,
    Competition,
    Names,
}

impl EntityKind {
    /// Every kind, for callers that need to iterate (the CLI's `--help`, the
    /// scaffolder, and the parity tests, which must not be able to miss one).
    pub const ALL: &'static [EntityKind] = &[
        EntityKind::World,
        EntityKind::Team,
        EntityKind::Player,
        EntityKind::Staff,
        EntityKind::Confederation,
        EntityKind::Country,
        EntityKind::Competition,
        EntityKind::Names,
    ];

    /// Value of the file's `schema` field.
    pub fn schema_name(self) -> &'static str {
        match self {
            EntityKind::World => "world",
            EntityKind::Team => "team",
            EntityKind::Player => "player",
            EntityKind::Staff => "staff",
            EntityKind::Confederation => "confederation",
            EntityKind::Country => "country",
            EntityKind::Competition => "competition",
            EntityKind::Names => "names",
        }
    }

    /// Subdirectory this kind lives in. `None` for the manifest, which sits at
    /// the package root.
    pub fn dir(self) -> Option<&'static str> {
        match self {
            EntityKind::World => None,
            EntityKind::Team => Some("teams"),
            EntityKind::Player => Some("players"),
            EntityKind::Staff => Some("staff"),
            EntityKind::Confederation => Some("confederations"),
            EntityKind::Country => Some("countries"),
            EntityKind::Competition => Some("competitions"),
            EntityKind::Names => Some("names"),
        }
    }

    /// Default filename for this kind's collection file.
    pub fn file_name(self) -> &'static str {
        match self {
            EntityKind::World => "package.json",
            EntityKind::Team => "teams.json",
            EntityKind::Player => "players.json",
            EntityKind::Staff => "staff.json",
            EntityKind::Confederation => "confederations.json",
            EntityKind::Country => "countries.json",
            EntityKind::Competition => "competitions.json",
            EntityKind::Names => "names.json",
        }
    }
}

/// Turn a display name into an id: lowercase, alphanumerics kept, everything
/// else collapsed to a single hyphen.
///
/// Ids reach the filesystem (`<id>.ofm`, `assets/images/<id>.png`), so this is
/// deliberately narrow. It is *not* the same as validating an id someone typed —
/// that is [`super::package::is_valid_package_id`].
pub fn slugify(name: &str) -> String {
    let raw: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    raw.split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// An editor draft can still have an unusable id. The caller supplies the
/// fallback stem it would use for a project without a manifest.
pub fn default_archive_name(id: Option<&str>, fallback: &str) -> String {
    let stem = id
        .filter(|id| super::package::is_valid_package_id(id))
        .unwrap_or(fallback);
    format!("{stem}.ofm")
}

pub const PACKAGE_TYPES: [&str; 3] = ["database", "patch", "assets"];
pub const NEW_PACKAGE_LICENSE: &str = "CC0-1.0";
pub const NEW_PACKAGE_MIN_VERSION: &str = "0.3.0";

pub fn current_package_year() -> i32 {
    domain::date::Day::in_local_time(std::time::SystemTime::now()).year()
}

/// Metadata for a brand-new package.
///
/// The one place that decides what a package starts out as. The editor's New
/// Package form and `ofm-cli new` must agree on this, or two packages created
/// the same day differ by which tool made them.
pub fn new_package_meta(
    name: &str,
    author: &str,
    version: &str,
    package_type: &str,
    year: i32,
) -> WorldMetaDef {
    WorldMetaDef {
        id: slugify(name),
        name: name.to_string(),
        version: version.to_string(),
        author: author.to_string(),
        package_type: package_type.to_string(),
        license: NEW_PACKAGE_LICENSE.to_string(),
        game_min_version: NEW_PACKAGE_MIN_VERSION.to_string(),
        base_year: Some(year),
        format_version: super::package::SUPPORTED_PACKAGE_FORMAT_VERSION,
        ..WorldMetaDef::default()
    }
}

/// The manifest as it is written to disk: the metadata, plus the `schema` tag
/// that marks the file as the package manifest.
///
/// Serialized from [`WorldMetaDef`] rather than restated, so a new field appears
/// here the moment it exists on the struct.
pub fn manifest_json(meta: &WorldMetaDef) -> Result<Value, String> {
    let mut value = serde_json::to_value(meta).map_err(|e| e.to_string())?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| "package metadata did not serialize to an object".to_string())?;
    object.insert("schema".to_string(), json!(EntityKind::World.schema_name()));
    Ok(value)
}

/// A names definition as it is written to disk: the pools, plus the `schema` tag.
///
/// Shares [`manifest_json`]'s shape for the same reason — the editor's save path
/// and the scaffolder must not disagree about what a names file looks like.
pub fn names_json(names: &super::definitions::NamesDefinition) -> Result<Value, String> {
    let mut value = serde_json::to_value(names).map_err(|e| e.to_string())?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| "names definition did not serialize to an object".to_string())?;
    object.insert("schema".to_string(), json!(EntityKind::Names.schema_name()));
    Ok(value)
}

/// An empty collection file for `kind`, as written into a fresh project.
fn empty_collection(kind: EntityKind) -> Value {
    match kind {
        // Names is not a list of entities but a single keyed document, so its
        // empty shape is its own.
        EntityKind::Names => json!({
            "schema": "names",
            "version": 1,
            "description": "",
            "pools": {},
        }),
        EntityKind::World => json!({}),
        _ => json!({ "schema": kind.schema_name(), "items": [] }),
    }
}

/// A filled-in starter entity, for `ofm-cli add` and `ofm-cli schema`.
///
/// The values are illustrative on purpose — `"Man Utd"` teaches the shape in a
/// way `""` does not, which is why this is not derived from `Default`. What must
/// stay true is the *field set*: every field a definition serializes appears
/// here, enforced by the parity tests below.
pub fn entity_template(kind: EntityKind, name: Option<&str>) -> Value {
    let slug = name
        .map(slugify)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("my-{}", kind.schema_name()));
    let display = name.unwrap_or("My Entity");

    match kind {
        EntityKind::World => {
            let mut meta =
                new_package_meta(display, "", "1.0.0", "database", current_package_year());
            meta.id = slug;
            // An internal invariant: `WorldMetaDef` is a plain struct of plain
            // fields. Swallowing a failure here would emit a manifest with no
            // `schema` and no keys, which reads as a template rather than a bug.
            manifest_json(&meta).expect("package metadata serializes")
        }
        EntityKind::Team => {
            let short: String = display
                .split_whitespace()
                .filter_map(|w| w.chars().next())
                .take(3)
                .collect::<String>()
                .to_uppercase();
            json!({
                "id": slug,
                "name": display,
                "shortName": short,
                "city": "City",
                "country": "ENG",
                "colors": { "primary": "#cc0000", "secondary": "#ffffff" },
                "playStyle": "Balanced",
                "stadiumName": format!("{display} Arena"),
                "reputationRange": [300, 900],
                "financeRange": [500000, 10000000],
                "foundedYear": 1900,
                "kitPattern": "Solid",
                "logo": null,
            })
        }
        EntityKind::Player => {
            let mut parts = display.splitn(2, ' ');
            let first = parts.next().unwrap_or("First");
            let last = parts.next().unwrap_or("Last");
            json!({
                "id": slug,
                "name": display,
                "firstName": first,
                "lastName": last,
                // Empty, not a placeholder id: a scaffolded player has no team
                // to belong to yet, and validation reads empty as "unattached"
                // where `club-id` is a reference to a team that cannot exist.
                "club": "",
                "nationality": "ENG",
                // A `Position` variant, spelled the way the enum spells it. The
                // template said "CM", which is not a variant, so every player
                // `ofm-cli add player` created failed to deserialize at all.
                "position": "CentralMidfielder",
                "footedness": "Right",
                "dateOfBirth": "1995-01-01",
                "age": null,
                "youth": false,
                "overall": 70,
                // The career ceiling, independent of how ability above was
                // expressed. Null so the template shows the field while leaving
                // the engine's age-based roll in charge, which is what a
                // scaffolded player should default to.
                "potential": null,
                // Either `overall` or `attributes` may drive ability; an authored
                // attribute block wins. Null here so the template shows the field
                // without implying both must be filled in.
                "attributes": null,
                "photo": null,
                // Contract: give `contractEnd` or `contractLength`, not both. Null
                // leaves the engine's roll in charge, as for every field below.
                "contractStart": null,
                "contractEnd": null,
                "contractLength": null,
                "wage": null,
                "value": null,
                // Kept only for a specific `position`; a general group has both
                // re-inferred when a career opens.
                "weakFoot": null,
                "alternatePositions": [],
                "condition": null,
                "morale": null,
                "careerHistory": [],
            })
        }
        EntityKind::Staff => {
            let mut parts = display.splitn(2, ' ');
            let first = parts.next().unwrap_or("First");
            let last = parts.next().unwrap_or("Last");
            json!({
                "id": slug,
                "firstName": first,
                "lastName": last,
                // Empty for the same reason as the player template.
                "club": "",
                "nationality": "ENG",
                "role": "Coach",
                "specialization": null,
                "dateOfBirth": "1975-01-01",
                "age": null,
                // What they are called when it differs from their name.
                "knownAs": null,
                "attributes": null,
            })
        }
        EntityKind::Confederation => json!({
            "id": slug,
            "name": display,
        }),
        // `ofm-cli add country "Brazil"` has to produce the country the game
        // already knows, not a second one under a slug of the same name: the id
        // is what teams, players and flags resolve against, so `brazil` and `BR`
        // are two different countries and only one of them works.
        EntityKind::Country => match crate::nations::nation_by_name(display) {
            Some(nation) => json!({
                "id": nation.code,
                "name": nation.name,
                "confederation": nation.region_id,
            }),
            // A name the catalog does not carry is a custom country, which is
            // allowed. Its confederation is left empty rather than guessed:
            // validation reads empty as "not set" and lets the world build
            // default it, where the old `confederation-id` placeholder was an id
            // that resolved to nothing and failed validation outright.
            None => json!({
                "id": slug,
                "name": display,
                "confederation": "",
            }),
        },
        EntityKind::Competition => json!({
            "id": slug,
            "name": display,
            "type": "League",
            "scope": "Domestic",
            "countryId": "ENG",
            "regionId": null,
            "requiredRegionIds": [],
            "priority": 1,
            "format": { "kind": "LeagueTable", "legs": 2 },
            "participants": {
                "selector": {
                    "kind": "topByReputation",
                    "country": "ENG",
                    "count": 20
                }
            },
            "berths": [],
            "seasonStartMonth": 8,
            "seasonStartDay": 1,
            // The editor has no calendar control; grouping must remain opt-in
            // so changing format, scope or country needs no hidden-field repair.
            "calendar": null,
            "nameKey": null,
            "logo": null,
        }),
        // `NamePool` carries no `rename_all`, so its fields are snake_case while
        // every other entity is camelCase. The template said `firstNames` and
        // produced a file the loader could not deserialize at all — `ofm-cli add
        // names` failed validation on a package the same CLI had just created.
        EntityKind::Names => json!({
            "version": 1,
            "description": format!("{display} name pools"),
            "pools": {
                "ENG": {
                    "first_names": ["James", "Oliver", "Harry"],
                    "last_names": ["Smith", "Jones", "Williams"]
                }
            },
        }),
    }
}

/// Write `value` to `path` without leaving a half-written file behind.
///
/// Writes a `.tmp` sibling and renames over the target. The editor always did
/// this; the CLI did not, so an interrupted `ofm-cli new` could leave a truncated
/// manifest that then failed to parse. Sharing the scaffolder gives the CLI the
/// safer behaviour rather than giving the editor the weaker one.
pub(super) fn write_json_atomic(path: &Path, value: &Value) -> Result<(), String> {
    let content = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &content).map_err(|e| e.to_string())?;
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            // Leaving the sibling behind is not harmless: `export_directory_to_ofm`
            // archives every file under the package, so a stray `.json.tmp` would
            // ship inside the `.ofm`.
            std::fs::remove_file(&tmp).ok();
            Err(e.to_string())
        }
    }
}

/// Create the directory skeleton and empty collection files for a new package.
///
/// The caller decides whether overwriting an existing directory is allowed —
/// the CLI refuses any existing directory, the editor refuses a non-empty one —
/// because that is a UI decision, not a format one.
pub fn scaffold_package(dir: &Path, meta: &WorldMetaDef) -> Result<(), String> {
    for kind in EntityKind::ALL {
        if let Some(sub) = kind.dir() {
            std::fs::create_dir_all(dir.join(sub)).map_err(|e| e.to_string())?;
        }
    }

    write_json_atomic(
        &dir.join(EntityKind::World.file_name()),
        &manifest_json(meta)?,
    )?;

    for kind in EntityKind::ALL {
        let Some(sub) = kind.dir() else { continue };
        write_json_atomic(
            &dir.join(sub).join(kind.file_name()),
            &empty_collection(*kind),
        )?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::competition_def::CompetitionDefinition;
    use crate::generator::definitions::{NamesDefinition, TeamDef};
    use crate::generator::package::{ConfederationDef, CountryDef, PlayerDef, StaffDef};
    use crate::generator::schema_fields::{field_paths, populated_world, schema_field_paths};

    fn validate_edited_scaffold(raw: Value) {
        let definition: CompetitionDefinition = serde_json::from_value(raw).unwrap();
        let file = crate::generator::CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![definition],
        };
        let context = crate::generator::WorldValidationContext {
            country_codes: ["ENG"].into(),
            team_ids: Default::default(),
            region_ids: Default::default(),
        };
        let errors = crate::generator::validate_definitions(&file, &context);
        assert!(
            errors.is_empty(),
            "edited scaffold must validate: {errors:?}"
        );
    }

    /// Given a shared scaffold, when its format becomes Knockout, then validation passes.
    #[test]
    fn a_scaffolded_competition_can_change_to_knockout() {
        let mut raw = entity_template(EntityKind::Competition, Some("Sample Cup"));
        raw["format"]["kind"] = json!("Knockout");
        validate_edited_scaffold(raw);
    }

    /// Given a shared scaffold, when its scope becomes Continental, then validation passes.
    #[test]
    fn a_scaffolded_competition_can_change_to_continental() {
        let mut raw = entity_template(EntityKind::Competition, Some("Sample League"));
        raw["scope"] = json!("Continental");
        validate_edited_scaffold(raw);
    }

    /// Given a shared scaffold, when its country is cleared, then validation passes.
    #[test]
    fn a_scaffolded_competition_can_clear_its_country() {
        let mut raw = entity_template(EntityKind::Competition, Some("Sample League"));
        raw["countryId"] = Value::Null;
        validate_edited_scaffold(raw);
    }

    /// Top-level keys a value serializes to.
    fn keys(value: &Value) -> Vec<String> {
        value
            .as_object()
            .expect("expected a JSON object")
            .keys()
            .cloned()
            .collect()
    }

    /// Given each entity's template, as `ofm-cli add` writes it
    /// When it is compared with the entity's definition
    /// Then it offers every top-level field: a modder starting from it learns they all exist
    ///
    /// The manifest has its own test below: it is written from the metadata itself, which leaves an
    /// unset `fallbackLeague` out. Top level only: `format` and `participants` are variant-shaped (a knockout carries different
    /// keys from a league), so one template cannot show every nested field. `ofm-cli schema` and
    /// the reference do, and their tests check it.
    #[test]
    fn every_template_offers_every_top_level_field_of_its_definition() {
        for kind in EntityKind::ALL
            .iter()
            .filter(|kind| **kind != EntityKind::World)
        {
            let template = keys(&entity_template(*kind, Some("Sample Name")));
            let missing: Vec<String> = schema_field_paths(*kind)
                .into_iter()
                .filter(|path| !path.contains('.') && !template.contains(path))
                .collect();
            assert!(
                missing.is_empty(),
                "`ofm-cli` scaffolds {} without {missing:?}. Add them to `entity_template`.",
                kind.schema_name(),
            );
        }
    }

    /// Given each entity's template
    /// When every field it writes, nested ones included, is looked up in the definition
    /// Then all are there: one the template invents is one the loader ignores, so the scaffolded
    ///      file would load as if it were absent (`firstNames` for `first_names` once was)
    #[test]
    fn no_template_writes_a_field_its_definition_lacks() {
        for kind in EntityKind::ALL {
            let known = schema_field_paths(*kind);
            let invented: Vec<String> = field_paths(&entity_template(*kind, Some("Sample Name")))
                .into_iter()
                // The file's own discriminator, which only the manifest carries in the entity.
                .filter(|path| path != "schema" && !known.contains(path))
                .collect();
            assert!(
                invented.is_empty(),
                "the {} template writes {invented:?}, which the definition does not read",
                kind.schema_name(),
            );
        }
    }

    /// Naming every field correctly is not the same as filling them with values
    /// the definition can parse, and the key-parity check above cannot tell the
    /// difference. `ofm-cli add player` scaffolded `"position": "CM"`, which is
    /// not a `Position` variant — so the very next `ofm-cli validate` rejected a
    /// file the same CLI had just written, with an unknown-variant error naming a
    /// vocabulary that appears nowhere else in the format.
    #[test]
    fn every_template_deserializes_into_its_definition() {
        // Driven off `ALL` with an exhaustive match rather than a hand-listed set
        // of calls: a ninth `EntityKind` would silently escape a list, which is
        // the same way `position` escaped the key-parity check.
        //
        // Note what this can and cannot see. It catches a bad value in any field
        // backed by an enum — `Position`, `StaffRole`, `CoachingSpecialization`,
        // the competition type/scope/format. A field typed as `String` takes any
        // text: `the_templates_use_only_values_the_game_knows` covers those.
        for kind in EntityKind::ALL {
            let value = entity_template(*kind, Some("Sample Name"));
            let parsed = match kind {
                EntityKind::World => serde_json::from_value::<WorldMetaDef>(value).map(drop),
                EntityKind::Team => serde_json::from_value::<TeamDef>(value).map(drop),
                EntityKind::Player => serde_json::from_value::<PlayerDef>(value).map(drop),
                EntityKind::Staff => serde_json::from_value::<StaffDef>(value).map(drop),
                EntityKind::Confederation => {
                    serde_json::from_value::<ConfederationDef>(value).map(drop)
                }
                EntityKind::Country => serde_json::from_value::<CountryDef>(value).map(drop),
                EntityKind::Competition => {
                    serde_json::from_value::<CompetitionDefinition>(value).map(drop)
                }
                EntityKind::Names => serde_json::from_value::<NamesDefinition>(value).map(drop),
            };
            parsed.unwrap_or_else(|error| {
                panic!(
                    "the {} template does not deserialize into its definition: {error}",
                    kind.schema_name()
                )
            });
        }
    }

    /// Given the template of each entity with a text field that takes a fixed list of values
    /// When its value is looked up in that list
    /// Then the list has it: `add` never writes a file the checker warns about.
    #[test]
    fn the_templates_use_only_values_the_game_knows() {
        use crate::generator::{footedness_names, kit_pattern_names, play_style_names};
        for (kind, field, accepted) in [
            (EntityKind::Team, "playStyle", play_style_names()),
            (EntityKind::Team, "kitPattern", kit_pattern_names()),
            (EntityKind::Player, "footedness", footedness_names()),
            (EntityKind::World, "packageType", PACKAGE_TYPES.to_vec()),
        ] {
            let template = entity_template(kind, None);
            let value = template[field].as_str().unwrap_or_default();
            assert!(accepted.contains(&value), "{field}: {value:?}");
        }
    }

    #[test]
    fn a_country_named_after_a_real_nation_scaffolds_as_that_nation() {
        // `ofm-cli add country "Brazil"` used to write id `brazil`, which is not
        // the id anything else in the game uses: teams, players and flags all
        // resolve against the catalog code. The package looked fine, and the
        // country it defined was a different one from the country its clubs
        // pointed at.
        let template = entity_template(EntityKind::Country, Some("Brazil"));
        assert_eq!(template["id"], "BR");
        assert_eq!(template["name"], "Brazil");
        assert_eq!(template["confederation"], "south-america");

        // The name is matched the way a person types it, not exactly.
        assert_eq!(
            entity_template(EntityKind::Country, Some("brazil"))["id"],
            "BR"
        );
        assert_eq!(entity_template(EntityKind::Country, Some("BR"))["id"], "BR");
    }

    #[test]
    fn a_nation_whose_name_is_not_ascii_is_still_matched_case_insensitively() {
        // `eq_ignore_ascii_case` compares bytes, so `Ü` and `ü` are different
        // characters to it and `TÜRKIYE` would scaffold a *custom* country named
        // after one the catalog already has.
        assert_eq!(
            entity_template(EntityKind::Country, Some("TÜRKIYE"))["id"],
            "TR"
        );
        assert_eq!(
            entity_template(EntityKind::Country, Some("türkiye"))["id"],
            "TR"
        );
        assert_eq!(
            entity_template(EntityKind::Country, Some("CURAÇAO"))["id"],
            "CW"
        );
        assert_eq!(
            entity_template(EntityKind::Country, Some("SÃO TOMÉ AND PRÍNCIPE"))["id"],
            "ST"
        );
    }

    #[test]
    fn a_country_the_catalog_does_not_know_keeps_the_name_it_was_given() {
        // Custom countries are legitimate — a historical state, an invented one.
        // What they must not carry is a confederation placeholder:
        // `confederation-id` resolved to nothing, so every custom country the
        // CLI scaffolded failed validation. Empty means "unset", which is
        // allowed and left to the world build.
        let template = entity_template(EntityKind::Country, Some("Yugoslavia"));
        assert_eq!(template["id"], "yugoslavia");
        assert_eq!(template["name"], "Yugoslavia");
        assert_eq!(template["confederation"], "");
    }

    #[test]
    fn the_names_template_round_trips_into_a_definition() {
        // Whatever `ofm-cli add names` writes has to deserialize back into a
        // definition with its pools intact. The template said `firstNames`, which
        // cannot become `first_names`, so the file failed validation on a package
        // the same CLI had just created.
        let template = entity_template(EntityKind::Names, Some("Brazil"));
        let parsed: NamesDefinition =
            serde_json::from_value(template).expect("the names template deserializes");
        let pool = parsed.pools.get("ENG").expect("the template ships a pool");
        assert!(!pool.first_names.is_empty() && !pool.last_names.is_empty());
    }

    #[test]
    fn the_names_template_survives_the_shape_the_cli_writes_it_in() {
        // `ofm-cli add` wraps a template in `{"schema": …, "items": [ … ]}` for
        // every kind. Names is a single keyed document rather than a list, so
        // this is the one place that wrapping could turn out to be meaningless.
        let dir = std::env::temp_dir().join(format!("ofm-names-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("names")).expect("temp dir");
        std::fs::write(
            dir.join("package.json"),
            r#"{"schema":"world","id":"n","name":"N","version":"1.0.0","license":"CC0-1.0"}"#,
        )
        .expect("manifest written");
        let template = entity_template(EntityKind::Names, Some("Brazil"));
        std::fs::write(
            dir.join("names").join("brazil.json"),
            serde_json::to_string(&json!({"schema": "names", "items": [template]})).unwrap(),
        )
        .expect("names written");

        let (package, errors) = crate::generator::load_world_package(&dir);

        assert!(
            errors.is_empty(),
            "the CLI's own output must load: {errors:?}"
        );
        let names = package.names.expect("the pools have to reach the package");
        assert!(names.pools.contains_key("ENG"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_manifest_offers_every_field_the_metadata_serializes() {
        // The drift that started this: `fallbackLeague` and `logo` reached the
        // editor's manifest (serialized from the struct) and never reached the
        // CLI's (a hand-written literal).
        let meta = populated_world();
        let manifest = manifest_json(&meta).unwrap();
        let manifest_keys = keys(&manifest);
        let missing: Vec<String> = keys(&serde_json::to_value(&meta).unwrap())
            .into_iter()
            .filter(|k| !manifest_keys.contains(k))
            .collect();
        assert!(missing.is_empty(), "manifest omits {missing:?}");
        assert_eq!(manifest["schema"], json!("world"));
    }

    /// Given a creation year, when starting a package, then the manifest
    /// records that year and the agreed license and game requirement.
    #[test]
    fn new_packages_use_the_supplied_year_and_release_defaults() {
        let meta = new_package_meta("League", "", "1.0.0", "database", 2042);
        assert_eq!(meta.license, "CC0-1.0");
        assert_eq!(meta.game_min_version, "0.3.0");
        assert_eq!(meta.base_year, Some(2042));
    }

    #[test]
    fn a_scaffolded_package_loads_clean() {
        // The strongest statement available: whatever we write, our own loader
        // accepts without a single complaint. A skeleton that needs repairing
        // before it validates is not a usable starting point.
        let dir = std::env::temp_dir().join(format!("ofm-scaffold-{}", uuid::Uuid::new_v4()));
        let meta = new_package_meta("Sample Package", "Author", "1.0.0", "database", 2037);
        scaffold_package(&dir, &meta).expect("scaffolding succeeds");

        let (package, errors) = crate::generator::load_world_package(&dir);

        assert!(
            errors.is_empty(),
            "a fresh package must validate: {errors:?}"
        );
        assert_eq!(package.meta.expect("manifest loads").id, "sample-package");
        // The names stub has to be a real (empty) NamesDefinition, not merely a
        // file that parses. `ofm-cli new` used to write `{"schema":"names",
        // "items":[]}`, which loads with no error and is then silently dropped —
        // `names` came back `None`, so an author editing that file was editing
        // something the loader ignored.
        assert!(
            package.names.is_some(),
            "the scaffolded names file must load as a names definition, not be skipped"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn every_entity_kind_has_a_home_in_the_skeleton() {
        // Guards the enum against gaining a kind that scaffolding then ignores:
        // the file would never be created and the editor would show an empty tab
        // with no backing file.
        let dir = std::env::temp_dir().join(format!("ofm-scaffold-{}", uuid::Uuid::new_v4()));
        scaffold_package(&dir, &WorldMetaDef::default()).expect("scaffolding succeeds");

        for kind in EntityKind::ALL {
            let path = match kind.dir() {
                Some(sub) => dir.join(sub).join(kind.file_name()),
                None => dir.join(kind.file_name()),
            };
            assert!(path.exists(), "{} was not scaffolded", kind.schema_name());
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn slugify_matches_the_ids_the_loader_will_accept() {
        assert_eq!(
            slugify("Trendyol Süper Lig 25/26"),
            "trendyol-s-per-lig-25-26"
        );
        assert_eq!(slugify("  Man Utd  "), "man-utd");
        assert_eq!(slugify("já--foi"), "j-foi");
        // Whatever it produces has to be usable as a filename, because the id
        // becomes `<id>.ofm` under the packages directory. A name carrying a
        // slash or a traversal token must not survive into the slug — that is
        // the shape of failure behind #414.
        for name in ["Süper Lig 25/26", "A/B", "../evil", "a\\b", "Ünïcodé"] {
            let slug = slugify(name);
            assert!(
                !slug.contains('/')
                    && !slug.contains('\\')
                    && !slug.contains("..")
                    && !slug.contains('\0'),
                "slugify({name:?}) produced an unusable id: {slug:?}"
            );
        }
    }
}
