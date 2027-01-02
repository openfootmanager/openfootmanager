use clap::{Parser, Subcommand, ValueEnum};
use colored::Colorize;
use comfy_table::{presets::UTF8_FULL, Table};
use ofm_core::finances::MIN_OPENING_RUNWAY_WEEKS;
use ofm_core::generator::scaffold::{
    current_package_year, NEW_PACKAGE_LICENSE, NEW_PACKAGE_MIN_VERSION, PACKAGE_TYPES,
};
use ofm_core::generator::{
    coaching_specialization_names, competition_format_names, competition_scope_names,
    competition_type_names, entity_template, export_directory_to_ofm, footedness_names,
    is_valid_package_id, kit_pattern_names, load_world_package, load_world_package_from_ofm,
    new_package_meta, play_style_names, position_names, read_package_manifest_from_ofm,
    scaffold_package, slugify, stack_check, staff_role_names, EntityKind as CoreEntityKind,
    SelectorKind, FALLBACK_LEAGUE_LEGS, MAX_OPENING_YEAR, MIN_OPENING_YEAR,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    name = "ofm-cli",
    version,
    about = "OpenFoot Manager — package authoring tool"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    #[command(about = format!(
        "Scaffold a package with license {NEW_PACKAGE_LICENSE}, minimum game version {NEW_PACKAGE_MIN_VERSION} and the current year as its base year"
    ))]
    New {
        name: String,
        /// Package id to use instead of deriving one from the display name
        #[arg(long)]
        id: Option<String>,
        /// Output directory (default: ./<name>)
        #[arg(long)]
        dir: Option<PathBuf>,
        #[arg(long, default_value = "")]
        author: String,
        #[arg(long, default_value = "1.0.0")]
        version: String,
        #[arg(long, default_value = "database", value_parser = PACKAGE_TYPES)]
        r#type: String,
    },
    /// Print an annotated schema template for an entity type
    Schema { entity: EntityKind },
    /// Add a scaffolded entity file to an existing package directory
    Add {
        entity: EntityKind,
        /// Display name: pre-fills the entity and generates the filename slug
        name: Option<String>,
        /// Package directory (default: current directory)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Append to this file in the entity subdirectory instead of creating a new file
        #[arg(long)]
        append_to: Option<String>,
        /// Output format for new files
        #[arg(long, default_value = "json", value_parser = ["json", "yaml"])]
        format: String,
    },
    /// Validate a package directory or .ofm archive
    Validate {
        path: PathBuf,
        /// A package this one is stacked on (a directory or a .ofm), checked with it as the game
        /// checks a stack; repeat for several. A patch's club references are checked only with one.
        #[arg(long = "base")]
        base: Vec<PathBuf>,
    },
    /// Pack a package directory into a .ofm archive
    Pack {
        dir: PathBuf,
        /// Output path outside the package. Defaults to <id>.ofm in the current
        /// directory, or beside the package when run from within it.
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Show metadata from a .ofm file
    Info { file: PathBuf },
}

/// Clap's view of the entity list. It exists only so `clap` can parse the
/// argument; every question about what an entity *is* goes to `ofm_core`.
#[derive(ValueEnum, Clone, Debug)]
enum EntityKind {
    World,
    Team,
    Player,
    Staff,
    Confederation,
    Country,
    Competition,
    Names,
}

impl From<&EntityKind> for CoreEntityKind {
    fn from(kind: &EntityKind) -> Self {
        match kind {
            EntityKind::World => CoreEntityKind::World,
            EntityKind::Team => CoreEntityKind::Team,
            EntityKind::Player => CoreEntityKind::Player,
            EntityKind::Staff => CoreEntityKind::Staff,
            EntityKind::Confederation => CoreEntityKind::Confederation,
            EntityKind::Country => CoreEntityKind::Country,
            EntityKind::Competition => CoreEntityKind::Competition,
            EntityKind::Names => CoreEntityKind::Names,
        }
    }
}

fn main() {
    let cli = Cli::parse();
    let exit_code = match cli.command {
        Commands::New {
            name,
            id,
            dir,
            author,
            version,
            r#type,
        } => cmd_new(
            &name,
            dir.as_deref(),
            &author,
            &version,
            &r#type,
            id.as_deref(),
            current_package_year(),
        ),
        Commands::Schema { entity } => cmd_schema(&entity),
        Commands::Add {
            entity,
            name,
            dir,
            append_to,
            format,
        } => cmd_add(
            &entity,
            name.as_deref(),
            dir.as_deref(),
            append_to.as_deref(),
            &format,
        ),
        Commands::Validate { path, base } => cmd_validate(&path, &base),
        Commands::Pack { dir, output } => cmd_pack(&dir, output.as_deref()),
        Commands::Info { file } => cmd_info(&file),
    };
    std::process::exit(exit_code);
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let content = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(path, content).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Schema constants — annotated JSONC reference (not loadable JSON)
// ---------------------------------------------------------------------------

const SCHEMA_WORLD: &str = r##"// World manifest — save as package.json at the root of your package directory.
// This is an annotated reference. Use 'ofm-cli new' to scaffold a real file.
{
  "schema": "world",           // required: always "world"
  "id": "my-package",          // required: stable slug used for file naming
  "name": "My Package",        // required: display name shown in-game
  "description": "",           // optional: short description
  "version": "1.0.0",          // required: semver string
  "author": "Your Name",       // optional: author or username
  "license": "@license@",      // required: SPDX identifier
  "packageType": "database",   // optional: @packageTypes@
                               //   (omitting it means "database"; "" is rejected)
  "gameMinVersion": "@minimum@", // optional: all three numbers; empty means no minimum
  "formatVersion": @format@,   // current format. Omit for 0. Newer formats fail validation.
  "baseYear": @year@,           // optional: new projects use the current year. It does not set the year
                               //   of a career, which the player picks. A world built without a career
                               //   uses it, no earlier than @firstYear@ and no later than @lastYear@
  "defaultFollowedRegions": [], // optional: region IDs the package suggests following
  "defaultFollowedCompetitions": [], // optional: competition IDs the package suggests following
  "logo": null,                // optional: relative path to a package logo image asset
  "fallbackLeague": null       // optional: overrides for the auto-generated league
                               // when a database package has teams but no
                               // competitions, e.g.
                               // { "name": "My League", "legs": 2,
                               //   "scope": "Domestic" }
                               // legs: @fallbackLegs@. scope: @scopes@
}"##;

const SCHEMA_TEAM: &str = r##"// Team entity — place inside teams/*.json in the "items" array.
// This is an annotated reference. Use 'ofm-cli add team "Club Name"' to scaffold a real file.
{
  "id": "my-club",            // required: stable slug
  "name": "My Club FC",       // required: full display name
  "shortName": "MCF",         // optional: 2-5 char abbreviation
  "city": "London",           // required
  "country": "ENG",           // required: country ID matching your countries/*.json
  "colors": {                 // required
    "primary": "#cc0000",     // required: hex color
    "secondary": "#ffffff"    // required: hex color
  },
  "playStyle": "Balanced",    // optional: @playStyles@
  "stadiumName": "My Arena",  // optional
  "reputationRange": [300, 900],      // optional: [min, max] 0-1000
  "financeRange": [500000, 10000000], // optional: [min, max] budget in euros. A club always
                              //   starts with enough to pay its wages for @cashWeeks@ weeks
  "kitPattern": "Solid",      // optional: @kitPatterns@
  "foundedYear": 1900,        // optional: year founded (randomly generated if omitted)
  "logo": null                // optional: relative path to logo image asset
}"##;

const SCHEMA_PLAYER: &str = r##"// Player entity — place inside players/*.json in the "items" array.
// This is an annotated reference. Use 'ofm-cli add player "First Last"' to scaffold a real file.
{
  "id": "player-slug",        // required: stable slug
  "name": "First Last",       // optional: what the player is called
  "firstName": "First",       // optional: taken from "name" when both are left out
  "lastName": "Last",         // optional
  "club": "club-id",          // optional: team ID in this package or a patch's base;
                              //   empty/omitted = free agent
  "nationality": "ENG",       // optional: country ID
  "position": "CentralMidfielder", // optional: @positions@ (defaults to "Goalkeeper")
  "footedness": "Right",      // optional: @feet@ (defaults to "Right")
  "dateOfBirth": "1995-01-01",// optional: ISO date (YYYY-MM-DD)
  "age": null,                // optional: integer (used if dateOfBirth absent)
  "youth": false,             // optional: true places the player in the club's youth/academy squad
  "photo": null,              // optional: relative path to a player photo asset
  "overall": 70,              // optional: 1-99 overall rating
  "potential": null,          // optional: 1-99 career ceiling. Omit and the engine rolls one
                              //   from the player's ability and age. Cannot be below current
                              //   ability, and a player who has reached it stops improving.
  "attributes": null,         // optional: replaces "overall", each 1-99:
                              //   { "pace": 60, "stamina": 60, "strength": 60, "passing": 60,
                              //     "shooting": 60, "tackling": 60, "dribbling": 60,
                              //     "defending": 60, "positioning": 60, "vision": 60,
                              //     "decisions": 60,
                              //     "agility": 50, "composure": 50, "aggression": 50,
                              //     "teamwork": 50, "leadership": 50, "handling": 50,
                              //     "reflexes": 50, "aerial": 50 }
                              //   the first eleven are required; the last eight are 50 when left out
  "contractStart": null,      // optional: ISO date (YYYY-MM-DD) the current contract began. Omit and
                              //   it is given when a career opens, from the club's season.
  "contractEnd": null,        // optional: ISO date the contract ends. Right for the period it was
                              //   written for and nowhere else; give this OR contractLength, not both
  "contractLength": null,     // optional: whole years, 1-5. Counted from contractStart if given,
                              //   otherwise from the year the career opens, so it works in any era
  "wage": null,               // optional: weekly wage (omit and it is sized from the value)
  "value": null,              // optional: market value, 0-9007199254740991 (omit and it is sized from ability and age).
                              //   The price a career opens with: it then moves in proportion as
                              //   the player's rating and age change
  "weakFoot": null,           // optional: 1-5. Only kept for a specific position, not for
                              //   Goalkeeper/Defender/Midfielder/Forward, which are re-inferred
  "alternatePositions": [],   // optional: other positions the player covers (same restriction)
  "condition": null,          // optional: 0-100 match sharpness (omit and it is rolled)
  "morale": null,             // optional: 0-100 (omit and it is rolled)
  "careerHistory": []         // optional: earlier clubs, each
                              //   { "season": 2019, "teamName": "Juventus", "teamId": null,
                              //     "appearances": 30, "goals": 10, "assists": 5 }
                              //   teamName is free text. teamId must match a club
                              //   in this package or a patch's base if supplied.
}"##;

const SCHEMA_STAFF: &str = r##"// Staff entity — place inside staff/*.json in the "items" array.
// This is an annotated reference. Use 'ofm-cli add staff "First Last"' to scaffold a real file.
{
  "id": "staff-slug",         // required: stable slug
  "firstName": "First",       // optional
  "lastName": "Last",         // optional
  "club": "club-id",          // optional: team ID; empty/omitted = unattached / free agent
  "nationality": "ENG",       // optional: country ID
  "role": "Coach",            // optional: @staffRoles@ (defaults to "Coach")
  "specialization": null,     // optional, for coaches: @specializations@
  "dateOfBirth": "1975-01-01",// optional: ISO date (YYYY-MM-DD)
  "age": null,                // optional: integer (used if dateOfBirth absent)
  "knownAs": null,            // optional: what they are called when it differs from their name
                              //            ("Cafu" for Marcos Evangelista); first/last stay real
  "attributes": null          // optional: { "coaching": 60, "judgingAbility": 60,
                              //             "judgingPotential": 60, "physiotherapy": 60 }
}"##;

const SCHEMA_CONFEDERATION: &str = r##"// Confederation entity — place inside confederations/*.json in the "items" array.
// This is an annotated reference. Use 'ofm-cli add confederation "Name"' to scaffold a real file.
{
  "id": "uefa",  // required: stable slug
  "name": "UEFA" // required: display name
}"##;

const SCHEMA_COUNTRY: &str = r##"// Country entity — place inside countries/*.json in the "items" array.
// This is an annotated reference. Use 'ofm-cli add country "Name"' to scaffold a real file.
{
  "id": "ENG",               // required: stable slug / country code
  "name": "England",         // required: display name
  "confederation": "europe"  // optional: a built-in region id (europe | south-america |
                             //   north-america | central-america | africa | asia | oceania)
                             //   or one your confederations/*.json defines. Not the FIFA
                             //   confederation codes — "uefa" resolves to nothing unless
                             //   you define it yourself. Empty leaves it to the world build.
}"##;

const SCHEMA_COMPETITION: &str = r##"// Competition entity — place inside competitions/*.json in the "items" array.
// This is an annotated reference. Use 'ofm-cli add competition "Name"' to scaffold a real file.
{
  "id": "eng-premier-league",  // required: stable slug
  "name": "Premier League",    // required: display name
  "type": "League",            // required: @competitionTypes@
  "scope": "Domestic",         // required: @scopes@
  "countryId": "ENG",          // optional: country ID. A domestic league without one has no promotion or
                               //   relegation by "priority", and a "calendar" division is refused
  "regionId": null,            // optional: region ID (Regional/Continental competitions)
  "requiredRegionIds": [],     // optional: regions to follow for this competition to be followed;
                               //   it is played either way
  "priority": 1,               // optional: within a country, a lower number means a higher division
  "format": {                  // required
    "kind": "LeagueTable",     // required: @formats@
    "legs": 2                  // optional: round-robin legs for LeagueTable/groups (default 2);
                               //   a LeagueTable must end within a year, at one round a week
                               //   ("windowEnd" below says when it plays more often)
    // GroupAndKnockout only:
    // "groupSize": 4,         // clubs per group
    // "qualifiersPerGroup": 2,// clubs advancing per group
    // "bestThirdQualifiers": 0// best clubs placed just below those that also advance:
                             //   third-placed with 2 qualifiers per group, runners-up with 1
  },
  // Participant selection - use "selector" for rule-based or "explicit" for fixed list:
  "participants": {            // required
    "selector": {
      "kind": "topByReputation", // required: @selectorKinds@
      // A field the kind does not use changes nothing, and validation warns about it.
      "country": "ENG",          // required for topByReputation / allInCountry
      "count": 20                // most clubs to take: required for topByReputation (2 or more),
                                 //   optional for championsOf
      // "region": "europe",     // required for allInRegion
      // "excludeCompetitions": ["eng-premier-league"], // leaves out clubs already in these:
      //   optional for topByReputation / allInCountry / allInRegion
      // "sourceCompetition": "eng-championship" // required for championsOf
    }
    // OR fixed list:
    // "explicit": ["club-a", "club-b", "club-c"]
  },
  "seasonStartMonth": 8,  // optional: 1-12 (default 8 = August)
  "seasonStartDay": 1,    // optional: 1-31 (default 1)
  "calendar": {          // optional: scaffold defaults to null; opt in via this reference shape
    "division": {        // optional: only Domestic LeagueTable with a countryId
      "familyId": "eng-league", // non-blank family, shared by paired phases/tiers
      "tier": 1,         // positive tier number
      "phase": "annual"  // "annual" (default) | "opening" | "closing"
    },
    "windowEnd": null    // optional: { "month": 6, "day": 30 }; required for opening/closing.
                         //   In AR and CO, an opening half of one leg from 1 February plays up to
                         //   every three days to end by then, and later if that is not enough
  },
  // Berths - qualification spots this competition awards into others:
  // rule.kind: "positionRange" (+ from, to) | "cupWinner" | "playoffWinner" (+ from, to);
  // optional fallbackTo: a competition id for a place a club cannot take.
  "berths": [
    // { "target": "ucl", "fallbackTo": "uel", "rule": { "kind": "positionRange", "from": 1, "to": 4 } }
  ],
  "nameKey": null,        // optional: i18n key; translated via t(nameKey, { year }) instead of "name"
  "logo": null            // optional: relative path to a badge image asset
}"##;

const SCHEMA_NAMES: &str = r##"// Names entity — place inside names/*.json in the "items" array.
// Each entry is a NamesDefinition providing locale-specific name pools.
// This is an annotated reference. Use 'ofm-cli add names' to scaffold a real file.
{
  "version": 1,                 // optional. Defaults to 0. Separate from the package format.
  "description": "Name pools",  // optional
  "pools": {                    // required
    // One entry per nationality, by the code players carry: Brazil is BR, not BRA. A later package replaces the whole pool for that country.
    "ENG": {
      "first_names": ["James", "Oliver", "Harry"],
      "last_names":  ["Smith", "Jones", "Williams"]
    },
    "BR": {
      "first_names": ["Lucas", "Gabriel", "Pedro"],
      "last_names":  ["Silva", "Santos", "Oliveira"]
    }
  }
}"##;

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

fn cmd_new(
    name: &str,
    dir: Option<&Path>,
    author: &str,
    version: &str,
    pkg_type: &str,
    id: Option<&str>,
    year: i32,
) -> i32 {
    let pkg_dir = dir
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(name));

    // The CLI refuses any existing directory; the editor refuses only a
    // non-empty one. That difference is a UI choice, so it stays here rather
    // than in the shared scaffolder.
    if pkg_dir.exists() {
        eprintln!(
            "{} Directory already exists: {}",
            "error:".red().bold(),
            pkg_dir.display()
        );
        return 1;
    }

    if name.trim().is_empty() {
        eprintln!("{} Supply a package display name.", "error:".red().bold());
        return 1;
    }
    let mut meta = new_package_meta(name, author, version, pkg_type, year);
    if let Some(id) = id {
        meta.id = id.trim().to_string();
    }
    if !is_valid_package_id(&meta.id) {
        eprintln!(
            "{} Invalid package id {:?}. Use a name with Latin letters (A-Z) or digits, or supply a valid id with --id.",
            "error:".red().bold(),
            meta.id
        );
        return 1;
    }
    if let Err(e) = scaffold_package(&pkg_dir, &meta) {
        eprintln!("{} Failed to create package: {}", "error:".red().bold(), e);
        // Scaffolding writes a directory at a time, so a failure part-way leaves
        // a partial tree — and the guard above then refuses every retry with
        // "directory already exists". Since this run created it, this run
        // removes it.
        std::fs::remove_dir_all(&pkg_dir).ok();
        return 1;
    }

    println!(
        "{} Created package directory: {}",
        "✓".green().bold(),
        pkg_dir.display()
    );
    println!("  Edit {} to fill in metadata.", "package.json".cyan());
    println!(
        "  Add entities with {}.",
        "ofm-cli add <entity> \"Name\"".cyan()
    );
    println!("  Validate with {}.", "ofm-cli validate .".cyan());
    0
}

fn entity_schema_text(entity: &EntityKind, year: i32) -> String {
    match entity {
        EntityKind::World => SCHEMA_WORLD,
        EntityKind::Team => SCHEMA_TEAM,
        EntityKind::Player => SCHEMA_PLAYER,
        EntityKind::Staff => SCHEMA_STAFF,
        EntityKind::Confederation => SCHEMA_CONFEDERATION,
        EntityKind::Country => SCHEMA_COUNTRY,
        EntityKind::Competition => SCHEMA_COMPETITION,
        EntityKind::Names => SCHEMA_NAMES,
    }
    .replace("@license@", NEW_PACKAGE_LICENSE)
    .replace("@minimum@", NEW_PACKAGE_MIN_VERSION)
    .replace(
        "@format@",
        &ofm_core::generator::package::SUPPORTED_PACKAGE_FORMAT_VERSION.to_string(),
    )
    .replace("@year@", &year.to_string())
    .replace("@firstYear@", &MIN_OPENING_YEAR.to_string())
    .replace("@lastYear@", &MAX_OPENING_YEAR.to_string())
    .replace("@cashWeeks@", &MIN_OPENING_RUNWAY_WEEKS.to_string())
    .replace("@packageTypes@", &quoted_choices(&PACKAGE_TYPES))
    .replace("@playStyles@", &quoted_choices(&play_style_names()))
    .replace("@kitPatterns@", &quoted_choices(&kit_pattern_names()))
    .replace("@feet@", &quoted_choices(&footedness_names()))
    .replace("@positions@", &quoted_choices(&position_names()))
    .replace("@staffRoles@", &quoted_choices(&staff_role_names()))
    .replace(
        "@specializations@",
        &quoted_choices(&coaching_specialization_names()),
    )
    .replace(
        "@competitionTypes@",
        &quoted_choices(&competition_type_names()),
    )
    .replace("@scopes@", &quoted_choices(&competition_scope_names()))
    .replace("@formats@", &quoted_choices(&competition_format_names()))
    .replace(
        "@selectorKinds@",
        &quoted_choices(&SelectorKind::ALL.map(|kind| kind.name())),
    )
    .replace(
        "@fallbackLegs@",
        &FALLBACK_LEAGUE_LEGS
            .map(|legs| legs.to_string())
            .join(" | "),
    )
}

/// The values as a file writes them, separated by `|`. A long list goes on in the comment of the
/// next line.
fn quoted_choices<T: std::fmt::Display>(values: &[T]) -> String {
    const LONGEST_LINE: usize = 80;
    let mut text = String::new();
    let mut line_length = 0;
    for value in values {
        let choice = format!("\"{value}\"");
        if line_length + choice.len() > LONGEST_LINE {
            text.push_str(" |\n                              //   ");
            line_length = 0;
        } else if !text.is_empty() {
            text.push_str(" | ");
        }
        line_length += choice.len() + " | ".len();
        text.push_str(&choice);
    }
    text
}

fn cmd_schema(entity: &EntityKind) -> i32 {
    println!("{}", entity_schema_text(entity, current_package_year()));
    0
}

fn cmd_add(
    entity: &EntityKind,
    name: Option<&str>,
    dir: Option<&Path>,
    append_to: Option<&str>,
    format: &str,
) -> i32 {
    if matches!(entity, EntityKind::World) {
        eprintln!(
            "{} Use 'ofm-cli new' to create a world manifest, not 'add'.",
            "error:".red().bold()
        );
        return 1;
    }

    let pkg_dir = dir.map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let kind = CoreEntityKind::from(entity);
    // `World` is rejected above, so every kind reaching here has a directory.
    let sub = kind
        .dir()
        .expect("non-world entities live in a subdirectory");
    let schema = kind.schema_name();
    let template = entity_template(kind, name);

    if let Some(target_file) = append_to {
        // --append-to names a file inside the entity subdirectory; reject path
        // separators / traversal so it can't escape into the wider filesystem.
        if target_file.is_empty()
            || target_file.contains('/')
            || target_file.contains('\\')
            || target_file.contains("..")
        {
            eprintln!(
                "{} --append-to must be a plain filename inside {}/",
                "error:".red().bold(),
                sub
            );
            return 1;
        }
        let target = pkg_dir.join(sub).join(target_file);
        if !target.exists() {
            eprintln!(
                "{} File not found: {}",
                "error:".red().bold(),
                target.display()
            );
            return 1;
        }
        let raw = match std::fs::read_to_string(&target) {
            Ok(s) => s,
            Err(e) => {
                eprintln!(
                    "{} Failed to read {}: {}",
                    "error:".red().bold(),
                    target.display(),
                    e
                );
                return 1;
            }
        };
        let ext = target
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("json");
        let mut value: Value = if ext == "yaml" || ext == "yml" {
            match serde_yaml::from_str(&raw) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("{} Failed to parse YAML: {}", "error:".red().bold(), e);
                    return 1;
                }
            }
        } else {
            match serde_json::from_str(&raw) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("{} Failed to parse JSON: {}", "error:".red().bold(), e);
                    return 1;
                }
            }
        };

        if value.get("items").is_none() {
            value["items"] = json!([]);
        }
        match value["items"].as_array_mut() {
            Some(arr) => arr.push(template),
            None => {
                eprintln!(
                    "{} 'items' is not an array in {}",
                    "error:".red().bold(),
                    target.display()
                );
                return 1;
            }
        }

        let result = if ext == "yaml" || ext == "yml" {
            serde_yaml::to_string(&value)
                .map_err(|e| e.to_string())
                .and_then(|s| std::fs::write(&target, s).map_err(|e| e.to_string()))
        } else {
            write_json(&target, &value)
        };
        if let Err(e) = result {
            eprintln!(
                "{} Failed to write {}: {}",
                "error:".red().bold(),
                target.display(),
                e
            );
            return 1;
        }
        println!(
            "{} Appended {} to {}",
            "✓".green().bold(),
            schema,
            target.display()
        );
    } else {
        let slug = name
            .map(slugify)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("new-{}", schema));
        let filename = if format == "yaml" {
            format!("{}.yaml", slug)
        } else {
            format!("{}.json", slug)
        };
        let entity_subdir = pkg_dir.join(sub);
        let target = entity_subdir.join(&filename);

        if target.exists() {
            eprintln!(
                "{} File already exists: {}\n  Use {} to append to it instead.",
                "error:".red().bold(),
                target.display(),
                format!("--append-to {}", filename).cyan()
            );
            return 1;
        }

        if !entity_subdir.exists() {
            if let Err(e) = std::fs::create_dir_all(&entity_subdir) {
                eprintln!(
                    "{} Failed to create directory: {}",
                    "error:".red().bold(),
                    e
                );
                return 1;
            }
        }

        let container = json!({ "schema": schema, "items": [template] });

        let result = if format == "yaml" {
            serde_yaml::to_string(&container)
                .map_err(|e| e.to_string())
                .and_then(|s| std::fs::write(&target, s).map_err(|e| e.to_string()))
        } else {
            write_json(&target, &container)
        };
        if let Err(e) = result {
            eprintln!(
                "{} Failed to write {}: {}",
                "error:".red().bold(),
                target.display(),
                e
            );
            return 1;
        }
        println!(
            "{} Created {} at {}",
            "✓".green().bold(),
            schema,
            target.display()
        );
    }
    0
}

/// What `pack` tells the author of a patch package: it is packed without the check against the base
/// that a database package gets from its own contents.
fn patch_pack_note(pkg: &ofm_core::generator::WorldPackage) -> Option<&'static str> {
    let is_patch = pkg
        .meta
        .as_ref()
        .is_some_and(|meta| meta.package_type == "patch");
    is_patch.then_some(
        "this is a patch package: pack does not check its references to clubs and other entities, \
         which resolve against the base database it is stacked on. Check them with \
         `ofm-cli validate <patch> --base <base>`.",
    )
}

fn cmd_validate(path: &Path, bases: &[PathBuf]) -> i32 {
    if !path.exists() {
        eprintln!(
            "{} Path not found: {}",
            "error:".red().bold(),
            path.display()
        );
        return 1;
    }
    println!("Validating {}...", path.display());

    // A directory and a `.ofm` are read and checked in one place, and both are checked on `bases`
    // when given. A patch alone has its club references left to the stack; given its base, they
    // are checked as the game checks a stack.
    let ofm_core::generator::StackCheck {
        package: pkg,
        errors,
        mut warnings,
        merged,
    } = stack_check(path, bases);
    // A merged stack has a separate asset folder for each package.
    if !merged && path.is_dir() {
        warnings.extend(ofm_core::generator::orphaned_asset_warnings(&pkg, path));
    }
    let code = if errors.is_empty() {
        println!(
            "{} Valid — {} teams, {} players, {} competitions, {} countries, {} confederations",
            "✓".green().bold(),
            pkg.teams.len(),
            pkg.players.len(),
            pkg.competitions.len(),
            pkg.countries.len(),
            pkg.confederations.len(),
        );
        0
    } else {
        println!("{} {} error(s):", "✗".red().bold(), errors.len());
        for err in &errors {
            println!("  {} {}", err.file.yellow(), issue_text(err).red());
        }
        1
    };
    print_warnings(&warnings);
    code
}

fn print_warnings(warnings: &[ofm_core::generator::PackageError]) {
    if !warnings.is_empty() {
        println!("{} {} warning(s):", "!".yellow().bold(), warnings.len());
        for warning in warnings {
            println!("  {} {}", warning.file.yellow(), issue_text(warning));
        }
    }
}

/// A package issue as the CLI prints it: its translation key and, in parentheses, its parameters.
fn issue_text(issue: &ofm_core::generator::PackageError) -> String {
    let params: Vec<String> = issue
        .params
        .iter()
        .map(|(k, v)| format!("{}={}", k, v))
        .collect();
    let mut text = if params.is_empty() {
        issue.code.clone()
    } else {
        format!("{} ({})", issue.code, params.join(", "))
    };
    text.push_str(issue_hint(&issue.code));
    text
}

fn issue_hint(code: &str) -> &'static str {
    match code {
        "be.warning.package.fieldOutsideItems" => {
            " — If the field belongs to an entry, move it into that entry in items."
        }
        "be.error.package.outputInsideSource" => {
            " — An archive inside the package directory would include itself. \
             Use --output to choose a path outside the package directory, on another drive if needed."
        }
        _ => "",
    }
}

/// Where `pack` writes when `--output` is not given.
///
/// The package id names the artifact, falling back to the directory name. An
/// **empty** id has to fall back too, not just an absent manifest: a
/// present-but-blank `id` produced `format!("{}.ofm", "")` — a file literally
/// named `.ofm`, hidden by default on Linux and macOS, so `pack` looked like it
/// had silently produced nothing.
///
/// Belt and braces: `validate_manifest` now rejects a blank id, so `cmd_pack`
/// refuses before reaching here. This stays because a package with *no*
/// manifest at all is still legal to pack, and the fallback is what names that
/// artifact. Removable only if packing ever requires a manifest outright.
///
/// The same goes for any id the installer would refuse, not only a blank one:
/// `"."` passed the old check and named the archive `..ofm` (#470).
fn default_pack_path(meta_id: Option<&str>, dir: &Path) -> PathBuf {
    let filename = |source: &Path| {
        let fallback = source
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("package");
        ofm_core::generator::scaffold::default_archive_name(meta_id.map(str::trim), fallback)
    };
    // Resolve both sides so dot, parent references and symlinks agree with the exporter.
    match (dir.canonicalize(), Path::new(".").canonicalize()) {
        (Ok(source), Ok(cwd)) if cwd.starts_with(&source) => {
            // Prefer the caller's ordinary working path. A junction may put the
            // corresponding ancestor somewhere else, so verify it before writing.
            let depth = cwd.components().count() - source.components().count();
            let ordinary = std::env::current_dir()
                .ok()
                .and_then(|path| path.ancestors().nth(depth).map(Path::to_path_buf))
                .filter(|path| {
                    !path.is_symlink() && path.canonicalize().is_ok_and(|p| p == source)
                });
            ordinary
                .as_deref()
                .unwrap_or(&source)
                .with_file_name(filename(&source))
        }
        _ => PathBuf::from(filename(dir)),
    }
}

fn windows_archive_path(path: &str) -> String {
    if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{share}");
    }
    path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
}

fn cmd_pack(dir: &Path, output: Option<&Path>) -> i32 {
    if !dir.exists() {
        eprintln!(
            "{} Directory not found: {}",
            "error:".red().bold(),
            dir.display()
        );
        return 1;
    }

    println!("Validating {}...", dir.display());
    let (pkg, errors) = load_world_package(dir);
    if let Some(note) = patch_pack_note(&pkg) {
        println!("{} {}", "note:".yellow().bold(), note);
    }
    if !errors.is_empty() {
        println!(
            "{} Validation failed — fix these errors before packing:",
            "✗".red().bold()
        );
        for err in &errors {
            let params: Vec<String> = err
                .params
                .iter()
                .map(|(k, v)| format!("{}={}", k, v))
                .collect();
            let param_str = if params.is_empty() {
                String::new()
            } else {
                format!(" ({})", params.join(", "))
            };
            println!("  {} {}{}", err.file.yellow(), err.code.red(), param_str);
        }
        return 1;
    }

    // Warnings do not stop the pack, but the author hears them here, where shipping is decided:
    // chiefly files under `assets/` that nothing references and pack would ship anyway (#1281).
    let mut warnings = ofm_core::generator::package_warnings(&pkg);
    warnings.extend(ofm_core::generator::orphaned_asset_warnings(&pkg, dir));
    print_warnings(&warnings);

    let out_path = output
        .map(PathBuf::from)
        .unwrap_or_else(|| default_pack_path(pkg.meta.as_ref().map(|m| m.id.as_str()), dir));

    let mut display = out_path.display().to_string();
    if cfg!(windows) {
        display = windows_archive_path(&display);
    }
    println!("Packing → {display}...");
    match export_directory_to_ofm(dir, &out_path) {
        Ok(()) => {
            let size = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
            println!(
                "{} Packed {} ({} KB)",
                "✓".green().bold(),
                display,
                size / 1024
            );
            0
        }
        Err(e) => {
            eprintln!(
                "{} Pack failed: {}{}",
                "error:".red().bold(),
                e,
                issue_hint(&e)
            );
            1
        }
    }
}

fn cmd_info(file: &Path) -> i32 {
    if !file.exists() {
        eprintln!(
            "{} File not found: {}",
            "error:".red().bold(),
            file.display()
        );
        return 1;
    }

    let meta = read_package_manifest_from_ofm(file);
    let (pkg, errors) = load_world_package_from_ofm(file);

    let mut table = Table::new();
    table.load_preset(UTF8_FULL);

    if let Some(m) = &meta {
        table.add_row(vec!["ID", &m.id]);
        table.add_row(vec!["Name", &m.name]);
        table.add_row(vec!["Version", &m.version]);
        table.add_row(vec!["Author", &m.author]);
        table.add_row(vec!["Type", &m.package_type]);
        table.add_row(vec!["License", &m.license]);
        if !m.game_min_version.is_empty() {
            table.add_row(vec!["Min game version", &m.game_min_version]);
        }
        if let Some(year) = m.base_year {
            table.add_row(vec!["Base year", &year.to_string()]);
        }
        table.add_row(vec!["Description", &m.description]);
    } else {
        table.add_row(vec!["Manifest", "not found"]);
    }

    table.add_row(vec!["Teams", &pkg.teams.len().to_string()]);
    table.add_row(vec!["Players", &pkg.players.len().to_string()]);
    table.add_row(vec!["Competitions", &pkg.competitions.len().to_string()]);
    table.add_row(vec!["Staff", &pkg.staff.len().to_string()]);
    table.add_row(vec!["Countries", &pkg.countries.len().to_string()]);
    table.add_row(vec![
        "Confederations",
        &pkg.confederations.len().to_string(),
    ]);
    table.add_row(vec!["Name Pools", &pkg.name_pool_count().to_string()]);

    if !errors.is_empty() {
        table.add_row(vec!["Errors", &errors.len().to_string()]);
    }

    println!("{}", table);

    if !errors.is_empty() {
        println!(
            "{} {} validation error(s)",
            "⚠".yellow().bold(),
            errors.len()
        );
        for err in &errors {
            println!("  {} {}", err.file.yellow(), err.code.red());
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use ofm_core::generator::{
        build_world_from_package_seeded, package_warnings, resolve_definitions, schema_field_paths,
        DefinitionSources,
    };
    use std::collections::BTreeSet;

    /// The #457 reproduction at the command boundary.
    ///
    /// The `default_pack_path` tests below cover the naming rule in isolation;
    /// this one runs `cmd_pack` itself, so it also proves the ordering that
    /// actually protects the user — validation refuses first, and no artifact
    /// (least of all a hidden `.ofm`) is written.
    #[test]
    fn pack_refuses_a_manifest_with_no_metadata_and_writes_nothing() {
        let dir = scratch_dir("pack-incomplete-manifest");
        std::fs::create_dir_all(dir.join("world")).expect("temp dir");
        std::fs::write(
            dir.join("world").join("world.json"),
            r#"{"schema":"world"}"#,
        )
        .expect("manifest written");
        let out = dir.with_extension("ofm");

        let code = cmd_pack(&dir, Some(&out));

        assert_eq!(code, 1, "packing an incomplete manifest must fail");
        assert!(!out.exists(), "no archive should be written");
        assert!(
            !dir.join(".ofm").exists(),
            "and certainly not a hidden dotfile"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// The other half: a package with no manifest at all is still legal to
    /// pack, and takes its name from the directory.
    #[test]
    fn pack_writes_an_archive_named_after_the_directory_when_there_is_no_manifest() {
        let dir = scratch_dir("pack-no-manifest");
        std::fs::create_dir_all(&dir).expect("temp dir");
        std::fs::write(
            dir.join("teams.json"),
            r##"{"schema":"team","items":[{"id":"a","name":"A","city":"C","country":"ENG","colors":{"primary":"#000000","secondary":"#ffffff"}}]}"##,
        )
        .expect("teams written");
        let out = dir.with_extension("ofm");

        let code = cmd_pack(&dir, Some(&out));

        assert_eq!(code, 0, "a manifest-less package still packs");
        assert!(out.exists(), "the archive should exist");
        std::fs::remove_file(out).unwrap();

        std::fs::remove_dir_all(&dir).ok();
    }

    /// Given a package with a file under `assets/` that nothing references
    /// When it is validated and packed
    /// Then both succeed and the archive still ships the file: unused assets are a warning,
    ///      never a refusal (#1281)
    #[test]
    fn pack_succeeds_and_ships_an_asset_nothing_uses() {
        let dir = scratch_dir("pack-unused-asset");
        std::fs::create_dir_all(dir.join("assets/images")).expect("temp dir");
        std::fs::write(
            dir.join("teams.json"),
            r##"{"schema":"team","items":[{"id":"a","name":"A","city":"C","country":"ENG","colors":{"primary":"#000000","secondary":"#ffffff"}}]}"##,
        )
        .expect("teams written");
        std::fs::write(dir.join("assets/images/fc-a.png"), b"unused logo").expect("asset written");
        let out = dir.with_extension("ofm");

        assert_eq!(
            cmd_validate(&dir, &[]),
            0,
            "validate passes with the warning"
        );
        assert_eq!(cmd_pack(&dir, Some(&out)), 0, "pack still succeeds");
        let archive = std::fs::read(&out).expect("archive written");
        let text = String::from_utf8_lossy(&archive);
        assert!(
            text.contains("assets/images/fc-a.png"),
            "the archive ships the unused asset it warned about"
        );

        std::fs::remove_file(out).unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }

    /// `count` English clubs, `club-0` onwards, in the package at `dir`.
    fn write_clubs(dir: &Path, count: usize) {
        let teams: Vec<_> = (0..count)
            .map(|i| {
                json!({
                    "id": format!("club-{i}"), "name": format!("Club {i}"), "city": "City",
                    "country": "ENG", "reputationRange": [500, 500],
                    "colors": {"primary": "#000000", "secondary": "#ffffff"}
                })
            })
            .collect();
        std::fs::write(
            dir.join("teams.json"),
            json!({"schema": "team", "items": teams}).to_string(),
        )
        .expect("teams written");
    }

    /// A real on-disk package, so these scenarios exercise pack's validation gate.
    fn group_cup_package(name: &str, entrants: usize, format: serde_json::Value) -> PathBuf {
        let dir = scratch_dir(name);
        std::fs::create_dir_all(&dir).expect("temp dir");
        write_clubs(&dir, entrants);
        std::fs::write(dir.join("cup.json"), json!({
            "schema": "competition", "id": "authored-cup", "name": "Authored Cup",
            "type": "Cup", "scope": "Domestic", "format": format,
            "participants": {"selector": {"kind": "topByReputation", "country": "ENG", "count": 100}}
        }).to_string()).expect("cup written");
        dir
    }

    /// Given impossible resolved group shapes, pack must report the core error
    /// before writing an archive, rather than failing only at game load.
    #[test]
    fn pack_rejects_invalid_resolved_group_qualification() {
        for (entrants, format) in [
            (
                7,
                json!({"kind":"GroupAndKnockout", "groupSize":3, "qualifiersPerGroup":3}),
            ),
            (
                3,
                json!({"kind":"GroupAndKnockout", "groupSize":2, "qualifiersPerGroup":1}),
            ),
        ] {
            let dir = group_cup_package(&format!("invalid-group-{entrants}"), entrants, format);
            let out = dir.with_extension("ofm");
            let code = cmd_pack(&dir, Some(&out));
            let (_, errors) = load_world_package(&dir);
            assert_eq!(code, 1, "pack must reject an impossible resolved field");
            assert!(!out.exists(), "invalid input must not produce an archive");
            let qualification: Vec<_> = errors
                .iter()
                .filter(|e| e.code == "be.error.competitionDef.invalidGroupQualification")
                .collect();
            assert_eq!(qualification.len(), 1, "specific error: {errors:?}");
            assert_eq!(qualification[0].file, "cup.json");
            assert!(qualification[0]
                .params
                .contains(&("competition".into(), "authored-cup".into())));
            std::fs::remove_dir_all(&dir).ok();
        }
    }

    fn patch_naming_an_unknown_club(name: &str) -> PathBuf {
        let dir = scratch_dir(name);
        std::fs::create_dir_all(dir.join("players")).expect("temp dir");
        std::fs::write(
            dir.join("package.json"),
            json!({"schema": "world", "id": "patchy", "name": "Patchy", "version": "1.0.0",
                "license": "CC0-1.0", "packageType": "patch"})
            .to_string(),
        )
        .expect("manifest written");
        std::fs::write(
            dir.join("players/players.json"),
            json!({"schema": "player", "items": [{"id": "p1", "name": "P One", "club": "ghost-fc",
                "nationality": "ENG", "position": "Striker", "overall": 70}]})
            .to_string(),
        )
        .expect("players written");
        dir
    }

    /// A database package defining one club, "base-fc", for a patch to be stacked on.
    fn base_database(name: &str) -> PathBuf {
        let dir = scratch_dir(name);
        std::fs::create_dir_all(dir.join("teams")).expect("temp dir");
        std::fs::write(
            dir.join("package.json"),
            json!({"schema": "world", "id": "base", "name": "Base", "version": "1.0.0",
                "license": "CC0-1.0"})
            .to_string(),
        )
        .expect("manifest written");
        std::fs::write(
            dir.join("country.json"),
            json!({"schema": "country", "id": "ENG", "name": "England"}).to_string(),
        )
        .expect("country written");
        std::fs::write(
            dir.join("teams/teams.json"),
            json!({"schema": "team", "items": [{"id": "base-fc", "name": "Base FC", "city": "Base",
                "country": "ENG", "colors": {"primary": "#000000", "secondary": "#ffffff"}}]})
            .to_string(),
        )
        .expect("teams written");
        dir
    }

    fn patch_naming(name: &str, club: &str) -> PathBuf {
        let dir = patch_naming_an_unknown_club(name);
        let players = std::fs::read_to_string(dir.join("players/players.json")).expect("read");
        std::fs::write(
            dir.join("players/players.json"),
            players.replace("ghost-fc", club),
        )
        .expect("players rewritten");
        dir
    }

    /// Given a patch package naming a club only its base defines, validated alone
    /// When `validate` runs
    /// Then it passes: a lone patch cannot be told from one stacked on the base that defines the
    ///      club, so refusing it would refuse packages the game accepts (#1364, #1271).
    #[test]
    fn validate_passes_a_lone_patch_naming_a_base_club() {
        let dir = patch_naming("patch-lone", "base-fc");

        let exit = cmd_validate(&dir, &[]);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(
            exit, 0,
            "a lone patch is not refused for its club references"
        );
    }

    /// Given a patch naming a club its base defines
    /// When `validate --base <the base>` runs
    /// Then it passes: the club resolves in the stack, as in the game's merge.
    #[test]
    fn validate_with_a_base_passes_a_patch_naming_the_bases_club() {
        let (base, legit) = (
            base_database("patch-base-a"),
            patch_naming("patch-legit", "base-fc"),
        );

        let exit = cmd_validate(&legit, std::slice::from_ref(&base));
        for dir in [&base, &legit] {
            std::fs::remove_dir_all(dir).ok();
        }

        assert_eq!(exit, 0, "a club the base defines resolves");
    }

    /// Given a patch naming a club nothing defines
    /// When `validate --base <the base>` runs
    /// Then it fails: the answer the game's stack merge gives.
    #[test]
    fn validate_with_a_base_fails_a_patch_naming_a_club_no_package_defines() {
        let (base, ghost) = (
            base_database("patch-base-b"),
            patch_naming("patch-ghost", "ghost-fc"),
        );

        let exit = cmd_validate(&ghost, std::slice::from_ref(&base));
        for dir in [&base, &ghost] {
            std::fs::remove_dir_all(dir).ok();
        }

        assert_eq!(exit, 1, "a club no package defines is refused");
    }

    /// Given a patch package and a database package
    /// When `pack` decides what to tell the author
    /// Then a patch gets a note that its references are resolved against the base when it is
    ///      installed, and a database package gets none.
    #[test]
    fn pack_notes_a_patch_package_only() {
        let (patch, _) = load_world_package(&patch_naming_an_unknown_club("patch-note"));
        let database = ofm_core::generator::WorldPackage::default();

        assert!(patch_pack_note(&patch).is_some());
        assert!(patch_pack_note(&database).is_none());
    }

    /// Given a package whose league lists one of its three clubs twice
    /// When `validate` runs
    /// Then it fails, naming the file, the competition and the repeated club,
    /// the same error the game and the package editor report
    #[test]
    fn validate_rejects_a_club_listed_twice_in_a_league() {
        // Reuses the group-cup package's three clubs, swapping its cup for the league.
        let dir = group_cup_package("repeated-club", 3, json!({"kind": "Knockout"}));
        std::fs::remove_file(dir.join("cup.json")).expect("cup removed");
        std::fs::write(
            dir.join("league.json"),
            json!({
                "schema": "competition", "id": "authored-league", "name": "Authored League",
                "type": "League", "scope": "Domestic", "format": {"kind": "LeagueTable"},
                "participants": {"explicit": ["club-0", "club-1", "club-0", "club-2"]}
            })
            .to_string(),
        )
        .expect("league written");

        let exit = cmd_validate(&dir, &[]);
        let (_, errors) = load_world_package(&dir);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(exit, 1, "a repeated club must fail validation");
        let repeats: Vec<_> = errors
            .iter()
            .filter(|e| e.code == "be.error.competitionDef.duplicateTeam")
            .collect();
        assert_eq!(repeats.len(), 1, "specific error: {errors:?}");
        assert_eq!(repeats[0].file, "league.json");
        let text = issue_text(repeats[0]);
        assert!(
            text.contains("competition=authored-league") && text.contains("team=club-0"),
            "{text}"
        );
    }

    /// Given seven clubs and a maximum of three, balanced groups of 3/2/2
    /// can supply two qualifiers each and one extra next-place finisher.
    #[test]
    fn pack_accepts_balanced_uneven_groups() {
        let dir = group_cup_package(
            "balanced-groups",
            7,
            json!({
                "kind":"GroupAndKnockout", "groupSize":3, "qualifiersPerGroup":2, "bestThirdQualifiers":1
            }),
        );
        let out = dir.with_extension("ofm");
        assert_eq!(cmd_pack(&dir, Some(&out)), 0);
        assert!(out.exists());
        let (package, errors) = load_world_package_from_ofm(&out);
        assert!(
            errors.is_empty(),
            "the packed archive must validate: {errors:?}"
        );
        assert_eq!(package.teams.len(), 7);
        std::fs::remove_file(out).unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Given one resolved club, pack preserves construction's optional-cup skip.
    #[test]
    fn pack_preserves_single_club_selector_skips() {
        let dir = group_cup_package(
            "single-club-selector",
            1,
            json!({
                "kind":"GroupAndKnockout", "groupSize":2
            }),
        );
        let out = dir.with_extension("ofm");
        assert_eq!(cmd_pack(&dir, Some(&out)), 0);
        assert!(out.exists());
        std::fs::remove_file(out).unwrap();
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Given a verbatim drive path, when displayed, then the author sees a normal drive letter.
    #[test]
    fn archive_output_uses_an_ordinary_windows_drive_path() {
        assert_eq!(
            windows_archive_path(r"\\?\C:\packs\cup.ofm"),
            r"C:\packs\cup.ofm"
        );
    }

    /// Given a verbatim share path, when displayed, then the network prefix is preserved.
    #[test]
    fn archive_output_preserves_unc_shares() {
        assert_eq!(
            windows_archive_path(r"\\?\UNC\host\packs\cup.ofm"),
            r"\\host\packs\cup.ofm"
        );
    }

    /// Given a package at a drive root, when the implicit output is inside it,
    /// then the hint offers another drive instead of repeating the same command.
    #[test]
    fn the_output_hint_works_even_without_an_explicit_output() {
        let hint = issue_hint("be.error.package.outputInsideSource");
        assert!(hint.contains("another drive"));
        assert!(!hint.contains("Omit --output"));
    }

    #[test]
    fn pack_names_the_archive_after_the_package_id() {
        assert_eq!(
            default_pack_path(Some("my-league"), Path::new("/tmp/src")),
            PathBuf::from("my-league.ofm")
        );
    }

    /// A blank id used to produce a file literally named `.ofm` — a dotfile,
    /// hidden by default, so `pack` read as having produced nothing at all.
    #[test]
    fn pack_never_writes_a_bare_dotfile_for_a_blank_id() {
        for blank in ["", "   "] {
            assert_eq!(
                default_pack_path(Some(blank), Path::new("/tmp/my-package")),
                PathBuf::from("my-package.ofm"),
                "a blank id must fall back to the directory name"
            );
        }
    }

    /// "." passed the id check and produced `..ofm`, the same hidden-file
    /// symptom as a blank id (#470). An id the installer would refuse must
    /// not name the artifact either.
    #[test]
    fn pack_never_names_the_archive_after_an_invalid_id() {
        for bad in [".", "..", ".hidden", "a/b", "league:2026", "COM¹"] {
            assert_eq!(
                default_pack_path(Some(bad), Path::new("/tmp/my-package")),
                PathBuf::from("my-package.ofm"),
                "{bad:?} must fall back to the directory name"
            );
        }
    }

    #[test]
    fn pack_falls_back_to_the_directory_when_there_is_no_manifest() {
        assert_eq!(
            default_pack_path(None, Path::new("/tmp/my-package")),
            PathBuf::from("my-package.ofm")
        );
    }

    // Every authorable entity in the World Editor must round-trip through the CLI
    // helpers. This guards against adding a UI entity (e.g. staff) without wiring
    // its directory, schema name, template, and annotated schema into the CLI.
    const ALL_ENTITIES: &[EntityKind] = &[
        EntityKind::World,
        EntityKind::Team,
        EntityKind::Player,
        EntityKind::Staff,
        EntityKind::Confederation,
        EntityKind::Country,
        EntityKind::Competition,
        EntityKind::Names,
    ];

    /// A package directory under the OS temp dir, named after the calling test.
    fn scratch_dir(name: &str) -> PathBuf {
        // Per-process and per-call: two test binaries running this suite at once must not
        // delete each other's fixtures.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("ofm-cli-{name}-{}-{nanos}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        dir
    }

    /// Given a fixed year, when new writes a project, then its manifest
    /// matches the shared defaults and the author's overrides.
    #[test]
    fn new_writes_the_shared_package_defaults() {
        let dir = scratch_dir("new-defaults");
        let expected = new_package_meta("League", "Sam", "1.2.3", "patch", 2037);
        assert_eq!(
            cmd_new("League", Some(&dir), "Sam", "1.2.3", "patch", None, 2037),
            0
        );
        let saved = load_world_package(&dir).0.meta.unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(saved, expected);
    }

    /// Given a creation year, when reading new's help and the annotated
    /// manifest, then both describe the defaults used for that year.
    #[test]
    fn new_help_and_world_reference_match_the_scaffold() {
        use clap::CommandFactory;
        let meta = new_package_meta("League", "", "1.0.0", "database", 2039);
        let text = entity_schema_text(&EntityKind::World, 2039);
        let example: Value = serde_json::from_str(&template_without_comments(&text)).unwrap();
        assert_eq!(example["license"], meta.license);
        assert_eq!(example["gameMinVersion"], meta.game_min_version);
        assert_eq!(example["formatVersion"], meta.format_version);
        assert_eq!(example["baseYear"], 2039);
        let mut command = Cli::command();
        let help = command
            .find_subcommand_mut("new")
            .unwrap()
            .render_help()
            .to_string();
        assert!(help.contains(&meta.license));
        assert!(help.contains(&meta.game_min_version));
        assert!(help
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .contains("current year"));
    }

    /// Given a name with no slug, when new receives an explicit id, then it
    /// checks that id and keeps the original display name in the manifest.
    #[test]
    fn new_accepts_a_valid_id_for_a_non_latin_name() {
        let dir = scratch_dir("new-explicit-id");
        let create =
            |id: &str| cmd_new("東京", Some(&dir), "", "1.0.0", "database", Some(id), 2037);
        assert_eq!(create("CON"), 1);
        assert!(!dir.exists());
        let parsed = Cli::try_parse_from(["ofm-cli", "new", "東京", "--id", " tokyo "]).unwrap();
        let Commands::New { id: Some(id), .. } = parsed.command else {
            panic!("new must accept --id");
        };
        assert_eq!(create(&id), 0);
        let meta = load_world_package(&dir).0.meta.unwrap();
        assert_eq!(meta.id, "tokyo");
        assert_eq!(meta.name, "東京");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Given a valid explicit id, when the display name is blank, then
    /// new refuses to write a manifest that would fail validation.
    #[test]
    fn an_explicit_id_still_requires_a_display_name() {
        let dir = scratch_dir("blank-display-name");
        assert_eq!(
            cmd_new(
                "  ",
                Some(&dir),
                "",
                "1.0.0",
                "database",
                Some("league"),
                2037
            ),
            1
        );
        assert!(!dir.exists());
    }

    /// Given a reserved, empty or overlong id, when new runs, then no project is written.
    #[test]
    fn new_refuses_an_uninstallable_package_id() {
        let dir = scratch_dir("invalid-new-id");
        for name in ["assets", "CON", "東京", &"x".repeat(252)] {
            assert_eq!(
                cmd_new(name, Some(&dir), "", "1.0.0", "database", None, 2037),
                1
            );
            assert!(!dir.exists());
        }
    }

    #[test]
    fn a_freshly_scaffolded_package_passes_the_cli_s_own_validation() {
        // The whole point of `new` + `add` is to hand a modder a package that
        // works. Every template was written by hand against the struct next to
        // it, and nothing ever ran the result back through the validator — so
        // three of them shipped placeholders the loader rejects: a player
        // `position` that is not a variant, a `confederation-id` that resolves
        // to nothing, and a `club-id` naming a team that cannot exist yet.
        let dir = scratch_dir("scaffold-validates");
        assert_eq!(
            cmd_new(
                "demo",
                Some(&dir),
                "Author",
                "1.0.0",
                "database",
                None,
                2037
            ),
            0
        );

        for entity in ALL_ENTITIES {
            // `world` is the manifest `new` already wrote; `add` rejects it.
            if matches!(entity, EntityKind::World) {
                continue;
            }
            let name = format!("Sample {}", CoreEntityKind::from(entity).schema_name());
            assert_eq!(
                cmd_add(entity, Some(&name), Some(&dir), None, "json"),
                0,
                "adding a {entity:?} failed"
            );
        }

        let (_package, errors) = load_world_package(&dir);
        std::fs::remove_dir_all(&dir).ok();

        let reported: Vec<String> = errors
            .iter()
            .map(|e| format!("{} {:?}", e.code, e.params))
            .collect();
        assert!(
            reported.is_empty(),
            "a package the CLI just scaffolded does not validate: {reported:#?}"
        );
    }

    /// Given a player made with `ofm-cli add player`
    /// When its position is looked up among the ones the schema lists
    /// Then it is one of them.
    #[test]
    fn a_scaffolded_player_has_a_position_the_schema_lists() {
        let template = entity_template(CoreEntityKind::from(&EntityKind::Player), Some("Sam Doe"));
        let scaffolded = template["position"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            position_names().contains(&scaffolded),
            "`ofm-cli add player` scaffolds position {scaffolded:?}, which the schema does not list"
        );
    }

    #[test]
    fn the_schema_reference_lists_every_built_in_confederation() {
        // The reference named six built-in ids and left out `central-america`,
        // which the catalog does define — so a modder writing it had no way to
        // know it would resolve, and one grouping the Americas by the list they
        // were given had to define a confederation the game already had.
        let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/modding/SCHEMA_REFERENCE.md");
        let text = std::fs::read_to_string(&docs)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", docs.display()));

        let mut missing: Vec<&str> = ofm_core::nations::all_nations()
            .map(|nation| nation.region_id)
            .filter(|region| !text.contains(&format!("`{region}`")))
            .collect();
        missing.sort_unstable();
        missing.dedup();
        assert!(
            missing.is_empty(),
            "SCHEMA_REFERENCE.md does not list the built-in confederation ids {missing:?}"
        );
    }

    /// Given a modder setting the order of domestic divisions
    /// When they read the priority field in the competition schema
    /// Then the help puts the division with the lower number first
    #[test]
    fn the_competition_schema_says_a_lower_number_means_a_higher_division() {
        let schema = entity_schema_text(&EntityKind::Competition, 2037);
        let priority = schema
            .lines()
            .find(|line| line.trim_start().starts_with(r#""priority":"#))
            .expect("the competition schema must document priority");
        assert!(
            priority.contains("a lower number means a higher division"),
            "{priority}"
        );
    }

    #[test]
    fn every_entity_has_a_nonempty_annotated_schema() {
        for entity in ALL_ENTITIES {
            assert!(
                !entity_schema_text(entity, 2037).trim().is_empty(),
                "{:?} is missing an annotated schema",
                entity
            );
        }
    }

    #[test]
    fn staff_entity_maps_to_staff_dir_and_schema() {
        let kind = CoreEntityKind::from(&EntityKind::Staff);
        assert_eq!(kind.dir(), Some("staff"));
        assert_eq!(kind.schema_name(), "staff");
    }

    #[test]
    fn staff_template_carries_role_and_split_name() {
        let tpl = entity_template(
            CoreEntityKind::from(&EntityKind::Staff),
            Some("Alex Ferguson"),
        );
        assert_eq!(tpl["id"], "alex-ferguson");
        assert_eq!(tpl["firstName"], "Alex");
        assert_eq!(tpl["lastName"], "Ferguson");
        assert_eq!(tpl["role"], "Coach");
    }

    #[test]
    fn player_template_exposes_footedness_and_youth() {
        let tpl = entity_template(CoreEntityKind::from(&EntityKind::Player), Some("Sam Doe"));
        assert_eq!(tpl["footedness"], "Right");
        assert_eq!(tpl["youth"], false);
    }

    /// Every path in `documented`, and what each is inside: a documented `colors.primary`
    /// documents `colors` too.
    fn with_parents(documented: impl IntoIterator<Item = String>) -> BTreeSet<String> {
        let mut paths = BTreeSet::new();
        for path in documented {
            for (dot, _) in path.match_indices('.') {
                paths.insert(path[..dot].to_string());
            }
            paths.insert(path);
        }
        paths
    }

    /// The fields an annotated block of `ofm-cli schema` shows, by path, those in its comments
    /// included: a quoted name before a colon is a field of the object whose braces it is in. The
    /// keys of `pools` are country codes, so each reads as `*`.
    fn fields_in_annotated_schema(text: &str) -> BTreeSet<String> {
        let mut paths = BTreeSet::new();
        let mut objects: Vec<Option<String>> = Vec::new();
        let mut field: Option<String> = None;
        let mut rest = text;
        while let Some(at) = rest.find(['"', '{', '}']) {
            let mark = rest.as_bytes()[at];
            rest = &rest[at + 1..];
            match mark {
                b'{' => objects.push(field.take()),
                b'}' => {
                    objects.pop();
                }
                _ => {
                    let Some(end) = rest.find('"') else { break };
                    let name = &rest[..end];
                    rest = &rest[end + 1..];
                    if !rest.trim_start().starts_with(':') {
                        continue;
                    }
                    let parent = objects.iter().flatten().next_back();
                    let path = match parent {
                        Some(parent) if parent == "pools" => "pools.*".to_string(),
                        Some(parent) => format!("{parent}.{name}"),
                        None => name.to_string(),
                    };
                    paths.insert(path.clone());
                    field = Some(path);
                }
            }
        }
        with_parents(paths)
    }

    /// What is in backticks in `text`.
    fn code_spans(text: &str) -> impl Iterator<Item = &str> {
        text.split('`').skip(1).step_by(2)
    }

    /// The fields a section of SCHEMA_REFERENCE.md lists, by path: the names in backticks in the
    /// first column of its tables. Under a heading that names a field, such as
    /// "### `fallbackLeague` overrides", they are fields of that one.
    fn fields_in_reference(section: &str) -> BTreeSet<String> {
        let mut parent: Option<&str> = None;
        let mut paths = Vec::new();
        for line in section.lines() {
            if line.starts_with("###") {
                parent = code_spans(line).next();
            } else if let Some(row) = line.strip_prefix('|') {
                let first_column = row.split('|').next().unwrap_or_default();
                paths.extend(code_spans(first_column).map(|name| {
                    let name = name.replace("<code>", "*");
                    parent.map_or(name.clone(), |parent| format!("{parent}.{name}"))
                }));
            }
        }
        with_parents(paths)
    }

    /// The fields of `kind` that are not in `documented`, each by its whole path: the world's own
    /// `name` does not document `fallbackLeague.name`.
    fn undocumented(kind: CoreEntityKind, documented: &BTreeSet<String>) -> Vec<String> {
        schema_field_paths(kind)
            .into_iter()
            .filter(|path| !documented.contains(path))
            .map(|path| format!("{}: {path}", kind.schema_name()))
            .collect()
    }

    /// The section of SCHEMA_REFERENCE.md about `kind`, from its heading to the next entity's.
    ///
    /// Resolved from CARGO_MANIFEST_DIR so the test does not depend on the working directory a
    /// runner happens to use.
    fn reference_section(kind: CoreEntityKind) -> String {
        let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/modding/SCHEMA_REFERENCE.md");
        let text = std::fs::read_to_string(&docs)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", docs.display()));
        let heading = format!("\n## `{}`", kind.schema_name());
        let start = text
            .find(&heading)
            .unwrap_or_else(|| panic!("no section {heading:?} in {}", docs.display()));
        let section = &text[start + heading.len()..];
        let end = section.find("\n## ").unwrap_or(section.len());
        section[..end].to_string()
    }

    fn documented_version_default(kind: CoreEntityKind, field: &str) -> u32 {
        let section = reference_section(kind);
        let prefix = format!("| `{field}` |");
        let row = section
            .lines()
            .find(|line| line.starts_with(&prefix))
            .unwrap();
        let default = row.split('|').nth(4).unwrap();
        let version = code_spans(default).next().unwrap();
        version.parse().unwrap()
    }

    /// Given a manifest without formatVersion, when it loads, then the world table gives its default.
    #[test]
    fn the_world_table_gives_the_default_package_format() {
        let world: ofm_core::generator::WorldMetaDef = serde_json::from_str("{}").unwrap();
        assert_eq!(
            documented_version_default(CoreEntityKind::World, "formatVersion"),
            world.format_version
        );
    }

    /// Given name pools without a version, when they load, then the names table gives their default.
    #[test]
    fn the_names_table_gives_the_default_pool_version() {
        let names: ofm_core::generator::NamesDefinition =
            serde_json::from_value(json!({"pools": {}})).unwrap();
        assert_eq!(
            documented_version_default(CoreEntityKind::Names, "version"),
            names.version
        );
    }

    /// Given each row of the reference's table of the most legs a league can have
    /// When a league of that many clubs is checked with those legs, and with one more
    /// Then the first is accepted and the second refused.
    #[test]
    fn the_reference_gives_the_most_legs_each_league_can_have() {
        let section = reference_section(CoreEntityKind::Competition);
        let (_, table) = section
            .split_once("| Clubs | Most `legs` |")
            .expect("the table of legs");
        let rows: Vec<(usize, u8)> = table
            .lines()
            .skip(2)
            .take_while(|line| line.starts_with('|'))
            .map(|line| {
                let mut cells = line.split('|').map(str::trim).skip(1);
                let clubs = cells.next().expect("clubs").parse().expect("a number");
                let legs = cells.next().expect("legs").parse().expect("a number");
                (clubs, legs)
            })
            .collect();
        assert!(rows.len() > 1, "{table}");

        for (clubs, legs) in rows {
            let errors_with = |legs: u8| {
                let format = json!({"kind": "LeagueTable", "legs": legs});
                let dir = group_cup_package(&format!("most-legs-{clubs}-{legs}"), clubs, format);
                let (_, errors) = load_world_package(&dir);
                std::fs::remove_dir_all(&dir).ok();
                errors
            };
            let allowed = errors_with(legs);
            assert!(
                allowed.is_empty(),
                "{clubs} clubs, {legs} legs: {allowed:?}"
            );
            let refused = errors_with(legs + 1);
            assert_eq!(refused.len(), 1, "{clubs} clubs, {legs} legs and one more");
            assert!(
                refused[0].code.ends_with(".tooManyLeagueLegs"),
                "{refused:?}"
            );
        }
    }

    /// Each field that takes a fixed list of values and has it in its own row of
    /// SCHEMA_REFERENCE.md, by path, with the list the game reads it by.
    fn listed_fields() -> Vec<(EntityKind, &'static str, Vec<String>)> {
        vec![
            (EntityKind::World, "packageType", texts(&PACKAGE_TYPES)),
            (EntityKind::Team, "playStyle", texts(&play_style_names())),
            (EntityKind::Team, "kitPattern", texts(&kit_pattern_names())),
            (EntityKind::Player, "footedness", texts(&footedness_names())),
            (EntityKind::Staff, "role", staff_role_names()),
            (
                EntityKind::Staff,
                "specialization",
                coaching_specialization_names(),
            ),
            (
                EntityKind::Competition,
                "format.kind",
                competition_format_names(),
            ),
        ]
    }

    /// Each field whose values have a table of their own in SCHEMA_REFERENCE.md, with the heading
    /// or the first column title the table comes after.
    fn fields_with_a_table() -> Vec<(EntityKind, &'static str, &'static str, Vec<String>)> {
        vec![
            (
                EntityKind::Player,
                "position",
                "### Position Values",
                position_names(),
            ),
            (
                EntityKind::Competition,
                "type",
                "### Competition Types",
                competition_type_names(),
            ),
            (
                EntityKind::Competition,
                "scope",
                "### Competition Scopes",
                competition_scope_names(),
            ),
            (
                EntityKind::Competition,
                "participants.selector.kind",
                "| Selector Kind |",
                texts(&SelectorKind::ALL.map(|kind| kind.name())),
            ),
        ]
    }

    fn texts<T: ToString>(values: &[T]) -> Vec<String> {
        values.iter().map(T::to_string).collect()
    }

    /// The comment beside a field of an annotated block, with the lines it goes on over.
    fn comment_beside(text: &str, path: &str) -> String {
        let mut lines = text.lines();
        let mut comment: Vec<&str> = Vec::new();
        for name in path.split('.') {
            let key = format!("\"{name}\":");
            let line = lines
                .by_ref()
                .find(|line| line.trim_start().starts_with(&key))
                .unwrap_or_else(|| panic!("{path} is not shown"));
            comment = line
                .split_once("//")
                .map(|(_, beside)| beside.trim())
                .into_iter()
                .collect();
        }
        comment.extend(
            lines
                .map_while(|line| line.trim_start().strip_prefix("//"))
                .map(str::trim),
        );
        comment.join(" ")
    }

    /// Given each field that takes a fixed list of values
    /// When `ofm-cli schema <entity>` prints the field
    /// Then its comment offers exactly the values the game accepts.
    #[test]
    fn the_annotated_schema_offers_exactly_the_values_the_game_accepts() {
        let in_tables = fields_with_a_table()
            .into_iter()
            .map(|(entity, path, _, accepted)| (entity, path, accepted));
        for (entity, path, accepted) in listed_fields().into_iter().chain(in_tables) {
            let comment = comment_beside(&entity_schema_text(&entity, 2037), path);
            let offered: Vec<&str> = comment
                .split(" | ")
                .filter_map(|value| value.split('"').nth(1))
                .collect();

            assert_eq!(offered, accepted, "{path}");
        }
    }

    /// Given each field that takes a fixed list of values, those of the fallback league included
    /// When an author looks it up in its table of SCHEMA_REFERENCE.md
    /// Then the sentence "One of: ..." lists exactly the values the game accepts.
    #[test]
    fn the_schema_reference_lists_exactly_the_values_the_game_accepts() {
        let fallback_league = [
            (
                EntityKind::World,
                "fallbackLeague.legs",
                texts(&FALLBACK_LEAGUE_LEGS),
            ),
            (
                EntityKind::World,
                "fallbackLeague.scope",
                competition_scope_names(),
            ),
        ];
        for (entity, path, accepted) in listed_fields().into_iter().chain(fallback_league) {
            let section = reference_section(CoreEntityKind::from(&entity));
            let name = path.rsplit('.').next().unwrap_or(path);
            let prefix = format!("| `{name}` |");
            let row = section
                .lines()
                .find(|line| line.starts_with(&prefix))
                .unwrap_or_else(|| panic!("{path} has no row"));
            let (_, after) = row
                .split_once("One of: ")
                .unwrap_or_else(|| panic!("{path} has no list of values"));
            let sentence = after.split('.').next().unwrap_or_default();
            let documented: Vec<&str> = code_spans(sentence)
                .map(|value| value.trim_matches('"'))
                .collect();

            assert_eq!(documented, accepted, "{path}");
        }
    }

    /// Given each field whose values have a table of their own in SCHEMA_REFERENCE.md
    /// When an author reads the table
    /// Then it has one row for each value the game accepts, and no other.
    #[test]
    fn the_schema_reference_has_a_row_for_each_value_the_game_accepts() {
        for (entity, path, before_table, mut accepted) in fields_with_a_table() {
            let section = reference_section(CoreEntityKind::from(&entity));
            let (_, after) = section
                .split_once(before_table)
                .unwrap_or_else(|| panic!("no table for {path}"));
            let mut documented: Vec<&str> = after
                .lines()
                .skip_while(|line| !line.starts_with("| `"))
                .take_while(|line| line.starts_with('|'))
                .filter_map(|row| code_spans(row).next())
                .map(|value| value.trim_matches('"'))
                .collect();

            documented.sort_unstable();
            accepted.sort_unstable();
            assert_eq!(documented, accepted, "{path}");
        }
    }

    /// Whether the table of `field` in a section of SCHEMA_REFERENCE.md says it is required. The
    /// competition section has a table for each instead of a column.
    fn documented_as_required(section: &str, field: &str) -> bool {
        let whole = format!("| `{field}` |");
        let nested = format!("| `{field}.");
        let (at, row) = section
            .lines()
            .enumerate()
            .find(|(_, line)| line.starts_with(&whole) || line.starts_with(&nested))
            .unwrap_or_else(|| panic!("{field} has no row"));
        match section
            .lines()
            .position(|line| line == "### Optional Fields")
        {
            Some(optional_fields) => at < optional_fields,
            None => row
                .split('|')
                .nth(3)
                .is_some_and(|cell| cell.trim() == "yes"),
        }
    }

    /// Given each entity as `ofm-cli schema` prints it, and the same without one of its fields
    /// When a package with it is loaded
    /// Then it is refused exactly for the fields the printed comment and SCHEMA_REFERENCE.md call
    ///      required.
    #[test]
    fn the_required_fields_are_those_a_package_is_refused_without() {
        let dir = scratch_dir("required-fields");
        std::fs::create_dir_all(&dir).expect("temp dir");
        write_clubs(&dir, 20);
        let refused = |entity: &serde_json::Value| {
            std::fs::write(dir.join("entity.json"), entity.to_string()).expect("entity written");
            !load_world_package(&dir).1.is_empty()
        };

        for kind in ALL_ENTITIES {
            let text = entity_schema_text(kind, 2037);
            let section = reference_section(CoreEntityKind::from(kind));
            let mut entity: serde_json::Value =
                serde_json::from_str(&template_without_comments(&text)).expect("valid JSON");
            entity["schema"] = json!(CoreEntityKind::from(kind).schema_name());
            if entity.get("club").is_some() {
                entity["club"] = json!("club-0");
            }
            if entity.get("calendar").is_some() {
                // Its division needs a country, which is no rule about the country itself.
                entity["calendar"] = Value::Null;
            }
            assert!(!refused(&entity), "{kind:?} does not load as printed");

            let fields: Vec<String> = entity
                .as_object()
                .expect("an object")
                .keys()
                .filter(|field| *field != "schema")
                .cloned()
                .collect();
            for field in fields {
                let mut without = entity.clone();
                without.as_object_mut().expect("an object").remove(&field);
                let required = refused(&without);

                assert_eq!(
                    comment_beside(&text, &field).starts_with("required"),
                    required,
                    "`ofm-cli schema`: {kind:?} {field}"
                );
                assert_eq!(
                    documented_as_required(&section, &field),
                    required,
                    "SCHEMA_REFERENCE.md: {kind:?} {field}"
                );
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Given the two full competition examples of SCHEMA_REFERENCE.md in a package of 20 clubs
    /// When the package is validated and its world is built
    /// Then there is no error, and both competitions are in the world.
    #[test]
    fn the_competition_examples_in_the_reference_are_built() {
        let dir = scratch_dir("reference-examples");
        std::fs::create_dir_all(&dir).expect("temp dir");
        write_clubs(&dir, 20);
        let section = reference_section(CoreEntityKind::Competition);
        let examples = section
            .split("```json")
            .skip(1)
            .filter_map(|block| block.split("```").next())
            .filter(|example| example.contains("\"schema\": \"competition\""));
        for (index, example) in examples.enumerate() {
            std::fs::write(dir.join(format!("competition-{index}.json")), example)
                .expect("example written");
        }

        let (package, errors) = load_world_package(&dir);
        assert!(errors.is_empty(), "{errors:?}");
        let world = build_world_from_package_seeded(
            595,
            &package,
            Some(2037),
            &DefinitionSources::embedded_only(),
        )
        .expect("the world builds");
        let built = resolve_definitions(
            world
                .competition_definitions
                .as_ref()
                .expect("competitions"),
            &world,
            2037,
            ofm_core::world::start_date_for_year(2037).expect("a start date"),
        );

        let ids: BTreeSet<&str> = built.iter().map(|league| league.id.as_str()).collect();
        assert_eq!(
            ids,
            BTreeSet::from(["continental-champions-cup", "eng-premier-league"])
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Given the years a world can be built in and the cash every club starts with
    /// When an author reads the rows of `baseYear` and `financeRange`
    /// Then they give those limits.
    #[test]
    fn the_reference_gives_the_limits_a_world_is_built_with() {
        for (kind, field, limits) in [
            (
                CoreEntityKind::World,
                "baseYear",
                vec![MIN_OPENING_YEAR.to_string(), MAX_OPENING_YEAR.to_string()],
            ),
            (
                CoreEntityKind::Team,
                "financeRange",
                vec![MIN_OPENING_RUNWAY_WEEKS.to_string()],
            ),
        ] {
            let section = reference_section(kind);
            let prefix = format!("| `{field}` |");
            let row = section
                .lines()
                .find(|line| line.starts_with(&prefix))
                .unwrap_or_else(|| panic!("{field} has no row"));
            for limit in limits {
                assert!(
                    code_spans(row).any(|code| code == limit),
                    "{field} does not give {limit}"
                );
            }
        }
    }

    /// Given the name pools `ofm-cli schema names` shows
    /// When their codes are looked up among the nationalities of the game
    /// Then each is one: a pool under another code is never used.
    #[test]
    fn the_annotated_name_pools_are_for_real_nationalities() {
        let names: serde_json::Value =
            serde_json::from_str(&template_without_comments(SCHEMA_NAMES)).expect("valid JSON");
        let codes: Vec<&String> = names["pools"].as_object().expect("pools").keys().collect();

        assert!(!codes.is_empty());
        for code in codes {
            assert!(
                ofm_core::nations::nation_by_code(code).is_some(),
                "{code} is no nationality"
            );
        }
    }

    /// Given each selector kind
    /// When an author looks up its fields in SCHEMA_REFERENCE.md
    /// Then its row names exactly the fields the game reads for it.
    #[test]
    fn the_schema_reference_gives_each_selector_kind_the_fields_it_reads() {
        let section = reference_section(CoreEntityKind::Competition);
        for kind in SelectorKind::ALL {
            let prefix = format!("| `\"{}\"` |", kind.name());
            let row = section
                .lines()
                .find(|line| line.starts_with(&prefix))
                .unwrap_or_else(|| panic!("no row for {kind:?}"));
            let fields = row.split('|').nth(3).expect("the column of fields");

            let documented: BTreeSet<&str> = code_spans(fields).collect();
            let read: BTreeSet<&str> = kind.fields().iter().map(|field| field.name()).collect();
            assert_eq!(documented, read, "{kind:?}");
        }
    }

    /// Given each field of a selector in `ofm-cli schema competition`
    /// When its comment names the kinds it is for
    /// Then they are exactly the kinds that read it.
    #[test]
    fn the_annotated_schema_gives_each_selector_field_the_kinds_that_read_it() {
        let (_, selector) = SCHEMA_COMPETITION
            .split_once("\"selector\": {")
            .expect("the selector");
        for field in SelectorKind::ALL.iter().flat_map(|kind| kind.fields()) {
            let (_, after) = selector
                .split_once(&format!("\"{}\": ", field.name()))
                .unwrap_or_else(|| panic!("{field:?} is not shown"));
            // The comment runs to the next line that shows a field.
            let comment = after.split("\": ").next().unwrap_or_default();

            for kind in SelectorKind::ALL {
                assert_eq!(
                    comment.contains(kind.name()),
                    kind.fields().contains(field),
                    "{field:?} {kind:?}"
                );
            }
        }
    }

    /// Given the world example, when an author copies it, then it uses the current package format.
    #[test]
    fn the_world_example_uses_the_current_package_format() {
        let section = reference_section(CoreEntityKind::World);
        let (_, block) = section.split_once("```json").unwrap();
        let (example, _) = block.split_once("```").unwrap();
        let world: ofm_core::generator::WorldMetaDef = serde_json::from_str(example).unwrap();
        assert_eq!(
            world.format_version,
            ofm_core::generator::package::SUPPORTED_PACKAGE_FORMAT_VERSION
        );
    }

    /// Given every field a package file may carry, nested ones included
    /// When `ofm-cli schema <entity>` prints its annotated block
    /// Then the block names each: it is written by hand because it says what a definition cannot
    ///      (what is required, which play styles exist), and by hand is how it falls behind
    #[test]
    fn the_annotated_schema_documents_every_field_of_the_definition() {
        let drift: Vec<String> = ALL_ENTITIES
            .iter()
            .flat_map(|entity| {
                undocumented(
                    CoreEntityKind::from(entity),
                    &fields_in_annotated_schema(&entity_schema_text(entity, 2037)),
                )
            })
            .collect();
        assert!(
            drift.is_empty(),
            "`ofm-cli schema` does not document {drift:?}"
        );
    }

    /// Given every field a package file may carry, nested ones included
    /// When a modder looks it up in its entity's section of SCHEMA_REFERENCE.md
    /// Then a table of that section lists it, under its whole path or under its parent's heading
    #[test]
    fn the_schema_reference_documents_every_field_of_the_definition() {
        let drift: Vec<String> = ALL_ENTITIES
            .iter()
            .flat_map(|entity| {
                let kind = CoreEntityKind::from(entity);
                undocumented(kind, &fields_in_reference(&reference_section(kind)))
            })
            .collect();
        assert!(
            drift.is_empty(),
            "SCHEMA_REFERENCE.md does not document {drift:?}"
        );
    }

    /// Given the annotated blocks without the name of a fallback league, and without the kind of a
    ///       berth's rule, while the world still has a `name` and a format still has a `kind`
    /// When they are checked against the definitions
    /// Then each missing field is reported, by its whole path
    #[test]
    fn a_name_found_elsewhere_in_the_annotated_schema_does_not_document_a_nested_field() {
        for (entity, shown, missing) in [
            (
                EntityKind::World,
                r#""name": "My League", "#,
                "world: fallbackLeague.name",
            ),
            (
                EntityKind::Competition,
                r#""kind": "positionRange", "#,
                "competition: berths.rule.kind",
            ),
        ] {
            let text = entity_schema_text(&entity, 2037);
            assert_eq!(text.matches(shown).count(), 1, "{shown}");

            let fields = fields_in_annotated_schema(&text.replace(shown, ""));

            assert_eq!(
                undocumented(CoreEntityKind::from(&entity), &fields),
                [missing]
            );
        }
    }

    /// Given SCHEMA_REFERENCE.md without the row for the name of a fallback league, and without the
    ///       one for the kind of a berth's rule, while other tables still list a `name` and a `kind`
    /// When it is checked against the definitions
    /// Then each missing field is reported, by its whole path
    #[test]
    fn a_name_listed_elsewhere_in_the_reference_does_not_document_a_nested_field() {
        for (kind, row, missing) in [
            (
                CoreEntityKind::World,
                "| `name` | string or null |",
                "world: fallbackLeague.name",
            ),
            (
                CoreEntityKind::Competition,
                "| `rule.kind` |",
                "competition: berths.rule.kind",
            ),
        ] {
            let section = reference_section(kind);
            assert_eq!(section.matches(row).count(), 1, "{row}");
            let kept: Vec<&str> = section
                .lines()
                .filter(|line| !line.starts_with(row))
                .collect();

            let fields = fields_in_reference(&kept.join("\n"));

            assert_eq!(undocumented(kind, &fields), [missing]);
        }
    }

    #[test]
    fn every_cli_entity_maps_to_a_distinct_core_kind() {
        // The clap enum exists only to parse an argument; everything downstream
        // asks `ofm_core`. If this mapping ever collided, `ofm-cli add country`
        // would happily scaffold a confederation and nothing else would notice.
        // Reuses ALL_ENTITIES rather than repeating it: two lists that must agree
        // is the exact shape of problem this PR exists to remove.
        let mapped: Vec<CoreEntityKind> = ALL_ENTITIES.iter().map(CoreEntityKind::from).collect();

        // Same length as the core list: neither side may gain a kind alone.
        assert_eq!(mapped.len(), CoreEntityKind::ALL.len());
        for kind in CoreEntityKind::ALL {
            assert!(
                mapped.contains(kind),
                "{} is a package entity the CLI cannot name",
                kind.schema_name()
            );
        }
    }

    /// Given a package whose own country is outside the catalog and in no confederation (#830)
    /// When `validate` runs
    /// Then it exits successfully, and the warning it prints names the file, the country and the code.
    #[test]
    fn validate_warns_about_a_country_with_no_region_and_still_succeeds() {
        let dir = scratch_dir("validate-warns");
        assert_eq!(
            cmd_new(
                "demo",
                Some(&dir),
                "Author",
                "1.0.0",
                "database",
                None,
                2037
            ),
            0
        );
        std::fs::create_dir_all(dir.join("countries")).unwrap();
        std::fs::write(
            dir.join("countries/qq.json"),
            r#"{"schema":"country","id":"QQ","name":"Qland"}"#,
        )
        .unwrap();

        let exit = cmd_validate(&dir, &[]);
        let (package, _errors) = load_world_package(&dir);
        let warnings = package_warnings(&package);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(exit, 0, "a warning does not fail validation");
        assert_eq!(warnings.len(), 1);
        let text = issue_text(&warnings[0]);
        assert!(text.contains("countryWithoutRegion"), "{text}");
        assert!(
            text.contains("name=Qland") && text.contains("code=QQ"),
            "{text}"
        );
        assert_eq!(warnings[0].file, "countries/qq.json");
    }

    /// Given a package whose countries are all in the catalog
    /// When `validate` runs
    /// Then there is no warning.
    #[test]
    fn validate_is_silent_for_a_package_with_known_countries() {
        let dir = scratch_dir("validate-silent");
        assert_eq!(
            cmd_new(
                "demo",
                Some(&dir),
                "Author",
                "1.0.0",
                "database",
                None,
                2037
            ),
            0
        );
        std::fs::create_dir_all(dir.join("countries")).unwrap();
        std::fs::write(
            dir.join("countries/eng.json"),
            r#"{"schema":"country","id":"ENG","name":"England"}"#,
        )
        .unwrap();

        let exit = cmd_validate(&dir, &[]);
        let (package, _errors) = load_world_package(&dir);
        let warnings = package_warnings(&package);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(exit, 0);
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// The text of a schema template with its `//` comments removed (outside strings), as JSON.
    fn template_without_comments(template: &str) -> String {
        template
            .lines()
            .map(|line| {
                let mut in_string = false;
                let mut previous = ' ';
                let mut end = line.len();
                for (index, c) in line.char_indices() {
                    if c == '"' && previous != '\\' {
                        in_string = !in_string;
                    }
                    if !in_string && c == '/' && previous == '/' {
                        end = index - 1;
                        break;
                    }
                    previous = c;
                }
                &line[..end]
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Given each `ofm-cli schema <entity>` reference (#552)
    /// When its comments are removed
    /// Then what is left is the entity's own struct, so the printed shape is the one that loads.
    #[test]
    fn every_schema_template_parses_into_its_own_definition() {
        use clap::ValueEnum;
        use ofm_core::generator::{
            CompetitionDefinition, ConfederationDef, CountryDef, NamesDefinition, PlayerDef,
            StaffDef, TeamDef, WorldMetaDef,
        };
        // An exhaustive `match`: a new `EntityKind` does not compile until it says how its
        // reference is checked, and `value_variants` visits every one.
        fn parses(entity: &EntityKind) -> Result<(), String> {
            let json = template_without_comments(&entity_schema_text(entity, 2037));
            match entity {
                EntityKind::World => serde_json::from_str::<WorldMetaDef>(&json).map(|_| ()),
                EntityKind::Team => serde_json::from_str::<TeamDef>(&json).map(|_| ()),
                EntityKind::Player => serde_json::from_str::<PlayerDef>(&json).map(|_| ()),
                EntityKind::Staff => serde_json::from_str::<StaffDef>(&json).map(|_| ()),
                EntityKind::Confederation => {
                    serde_json::from_str::<ConfederationDef>(&json).map(|_| ())
                }
                EntityKind::Country => serde_json::from_str::<CountryDef>(&json).map(|_| ()),
                EntityKind::Competition => {
                    serde_json::from_str::<CompetitionDefinition>(&json).map(|_| ())
                }
                EntityKind::Names => serde_json::from_str::<NamesDefinition>(&json).map(|_| ()),
            }
            .map_err(|e| e.to_string())
        }
        let broken: Vec<String> = EntityKind::value_variants()
            .iter()
            .filter_map(|entity| parses(entity).err().map(|e| format!("{entity:?}: {e}")))
            .collect();
        assert!(broken.is_empty(), "{broken:#?}");
    }

    /// Given the `fallbackLeague` example in `ofm-cli schema world`, which is commented out
    /// When its comment markers are removed and it is put in the manifest
    /// Then the manifest deserializes.
    #[test]
    fn the_fallback_league_example_in_the_world_reference_loads() {
        use ofm_core::generator::WorldMetaDef;
        let lines: Vec<&str> = SCHEMA_WORLD
            .lines()
            .skip_while(|line| !line.contains("\"fallbackLeague\""))
            .collect();
        let comment: String = lines
            .iter()
            .map(|line| {
                line.split_once("//")
                    .map_or("", |(_, comment)| comment.trim())
            })
            .take_while(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let open = comment.find('{').expect("the reference shows an example");
        let close = comment.rfind('}').expect("the example closes");
        let example: serde_json::Value =
            serde_json::from_str(&comment[open..=close]).expect("the example is JSON");

        let mut manifest: serde_json::Value = serde_json::from_str(&template_without_comments(
            &entity_schema_text(&EntityKind::World, 2037),
        ))
        .unwrap();
        manifest["fallbackLeague"] = example;
        let loaded = serde_json::from_value::<WorldMetaDef>(manifest);
        assert!(
            loaded.is_ok(),
            "the example does not load: {:?}",
            loaded.err()
        );
    }

    /// Given the berth example in `ofm-cli schema competition`, which is commented out
    /// When its comment marker is removed and it is put in the competition
    /// Then the competition deserializes: the example an author copies is one that loads.
    #[test]
    fn the_berth_example_in_the_competition_reference_loads() {
        use ofm_core::generator::CompetitionDefinition;
        let example: Vec<serde_json::Value> = SCHEMA_COMPETITION
            .lines()
            .skip_while(|line| !line.contains("\"berths\": ["))
            .skip(1)
            .take_while(|line| !line.trim_start().starts_with(']'))
            .filter_map(|line| line.trim_start().strip_prefix("//"))
            .map(|line| {
                let text = line.trim().trim_end_matches(',');
                serde_json::from_str(text)
                    .unwrap_or_else(|e| panic!("the berth example is not JSON: {e}: {text}"))
            })
            .collect();
        assert!(!example.is_empty(), "the reference shows a berth example");

        let mut competition: serde_json::Value = serde_json::from_str(&template_without_comments(
            &entity_schema_text(&EntityKind::Competition, 2037),
        ))
        .unwrap();
        competition["berths"] = serde_json::Value::Array(example);
        let loaded = serde_json::from_value::<CompetitionDefinition>(competition);
        assert!(
            loaded.is_ok(),
            "the berth example does not load: {:?}",
            loaded.err()
        );
    }

    /// Given every berth and competition example in `docs/modding/SCHEMA_REFERENCE.md`
    /// When it is parsed
    /// Then it loads, so the reference teaches only shapes that deserialize (#552).
    #[test]
    fn the_competition_examples_in_the_reference_load() {
        // Counted by hand when written; changing the reference means changing this on purpose.
        const EXAMPLES_IN_THE_REFERENCE: usize = 4;
        use ofm_core::generator::CompetitionDefinition;
        let reference = include_str!("../../../../docs/modding/SCHEMA_REFERENCE.md");
        let template: serde_json::Value = serde_json::from_str(&template_without_comments(
            &entity_schema_text(&EntityKind::Competition, 2037),
        ))
        .unwrap();

        let mut checked = 0;
        for block in reference.split("```json").skip(1) {
            let body = block.split("```").next().unwrap_or("").trim();
            if body.starts_with("\"berths\"") {
                let wrapped: serde_json::Value = serde_json::from_str(&format!("{{{body}}}"))
                    .unwrap_or_else(|e| panic!("berth example is not JSON: {e}\n{body}"));
                let mut competition = template.clone();
                competition["berths"] = wrapped["berths"].clone();
                let loaded = serde_json::from_value::<CompetitionDefinition>(competition);
                assert!(
                    loaded.is_ok(),
                    "berth example does not load: {:?}\n{body}",
                    loaded.err()
                );
                checked += 1;
            } else if body.contains("\"schema\": \"competition\"") {
                let loaded = serde_json::from_str::<CompetitionDefinition>(body);
                assert!(
                    loaded.is_ok(),
                    "competition example does not load: {:?}\n{body}",
                    loaded.err()
                );
                checked += 1;
            }
        }
        assert_eq!(
            checked, EXAMPLES_IN_THE_REFERENCE,
            "an example appeared or vanished"
        );
    }
}
