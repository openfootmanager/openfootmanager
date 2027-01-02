//! The TypeScript types in `src/store/generated/` are generated from the Rust types the backend
//! serialises to the frontend, so a field can no longer reach the wire without reaching the
//! screen's types (#959 had to add 32 of them by hand). These tests keep the checked-in files
//! equal to what the Rust types generate today.
//!
//! When a test here fails because a wire type changed, regenerate the files and commit them:
//!
//! ```text
//! OFM_UPDATE_TS_TYPES=1 cargo test --manifest-path src-tauri/Cargo.toml --test wire_types
//! ```
//!
//! The files are written by `ts-rs`, never by `#[ts(export)]`: that attribute writes into the
//! source tree on every `cargo test`, which would hide drift instead of failing on it.

use std::any::TypeId;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use ts_rs::{Config, TypeVisitor, TS};

const GENERATED_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/store/generated");
const REGENERATE_VAR: &str = "OFM_UPDATE_TS_TYPES";

/// The types a Tauri command hands the frontend whole. Everything they reach is generated with
/// them; a type is added here only when a command returns it and nothing listed already reaches it.
fn visit_wire_roots(visitor: &mut impl TypeVisitor) {
    visitor.visit::<openfootmanager_lib::WorldsLibrary>();
    // `reallocate_board_envelopes` returns it; nothing in `Game` reaches it.
    visitor.visit::<openfootmanager_lib::EnvelopeReallocationCommandResponse>();
    // `apply_for_job` returns it; nothing in `Game` reaches it.
    visitor.visit::<openfootmanager_lib::JobApplicationResponse>();
    // `get_free_agent_opening_offer` returns it; nothing in `Game` reaches it.
    visitor.visit::<openfootmanager_lib::FreeAgentOpeningOfferCommandResponse>();
    // `get_youth_prospect_values` returns it by prospect; nothing in `Game` reaches it.
    visitor.visit::<ofm_core::player_knowledge::VisibleValue>();
    // The commands that advance time return these; nothing in `Game` reaches them.
    visitor.visit::<openfootmanager_lib::AdvanceTimeWithModeResponse>();
    visitor.visit::<openfootmanager_lib::OneDayResponse>();
    visitor.visit::<openfootmanager_lib::SkipResponse>();
    visitor.visit::<ofm_core::game::Game>();
    visitor.visit::<ofm_core::slices::squad::SquadPlayer>();
    visitor.visit::<ofm_core::slices::team_selection::TeamSelectionRatings>();
    // `select_team` and `load_game` send it over their channel; nothing in `Game` reaches it.
    visitor.visit::<ofm_core::turn::missed_days::Progress>();
    // `get_potential_opinion` returns it; nothing in `Game` reaches it.
    visitor.visit::<ofm_core::potential_opinion::PotentialOpinion>();
    // `get_player_career` returns it; nothing in `Game` reaches it.
    visitor.visit::<ofm_core::player_career::PlayerCareer>();
    // `get_position_ratings` returns it; nothing in `Game` reaches it.
    visitor.visit::<ofm_core::position_ratings::PositionRatings>();
    // `get_familiarity` returns it; nothing in `Game` reaches it.
    visitor.visit::<ofm_core::familiarity_projection::FamiliarityProjection>();
    // `get_tactics_lineup` returns it; nothing in `Game` reaches it.
    visitor.visit::<ofm_core::tactics_lineup::TacticsLineup>();
    // `get_unread_mail` returns it; nothing in `Game` reaches it.
    visitor.visit::<ofm_core::slices::inbox::UnreadMail>();
    // `auto_select_set_pieces` returns it; nothing in `Game` reaches it.
    visitor.visit::<ofm_core::live_match_manager::AutoSetPieces>();
    // `get_manager_standing` returns it; nothing in `Game` reaches it.
    visitor.visit::<ofm_core::manager_standing::ManagerStanding>();
    // `get_board_expectation` returns it; nothing in `Game` reaches it.
    visitor.visit::<ofm_core::board_view::BoardExpectationView>();
    // `get_job_board_preview` and `get_career_start_board_preview` return it; nothing in `Game`
    // reaches it.
    visitor.visit::<ofm_core::board_preview::BoardPreview>();
    // `get_managers_page` returns the first and takes the second; nothing in `Game` reaches them.
    visitor.visit::<ofm_core::slices::managers::ManagersPage>();
    visitor.visit::<ofm_core::slices::managers::ManagersStatus>();
    // `get_match_report` returns it; nothing in `Game` reaches it.
    visitor.visit::<ofm_core::slices::schedule::NamedMatchReport>();
    // `get_final_table` returns it; nothing in `Game` reaches it.
    visitor.visit::<ofm_core::slices::final_table::FinalTableView>();
    // `get_custom_tactic_differences` returns it; nothing in `Game` reaches it.
    visitor.visit::<ofm_core::custom_tactics::TacticDifferences>();
    // `get_saves` returns a list of it; nothing in `Game` reaches it.
    visitor.visit::<openfootmanager_lib::SaveEntryView>();
    // `channel_save_copy_offer` and `channel_save_copy_plan` return it, and
    // `answer_channel_save_copy_offer` the report (#583).
    visitor.visit::<openfootmanager_lib::ChannelSaveCopyOffer>();
    visitor.visit::<db::save_copy::SaveCopyPlan>();
    visitor.visit::<db::save_copy::SaveCopyReport>();
    // `careers_played_on_there` and `delete_career_played_on_there` return these (#583, E2-2).
    visitor.visit::<openfootmanager_lib::CareersPlayedOnThere>();
    visitor.visit::<openfootmanager_lib::DeleteHereOutcome>();
    // `clear_all_saves` includes the open career, failed names and unread count.
    visitor.visit::<openfootmanager_lib::ClearSavesReport>();
    // `check_for_update` returns it (#583, slice D).
    visitor.visit::<openfootmanager_lib::UpdateOffer>();
    // `crash_notice` returns it (#569).
    visitor.visit::<openfootmanager_lib::CrashNotice>();
    // `get_morale_bands` and `get_live_player_status` return display data outside `Game`.
    visitor.visit::<ofm_core::morale::MoraleStatus>();
    visitor.visit::<ofm_core::live_player_status::LiveClubStatus>();
    // `channel_switch_plan` returns it (#583, slice E1).
    visitor.visit::<openfootmanager_lib::ChannelSwitchPlan>();
    // `switch_channel` returns it (#583, slice E1).
    visitor.visit::<openfootmanager_lib::SwitchOutcome>();
    // `read_package_project` returns it, and the saves take its entities back: the package format.
    visitor.visit::<openfootmanager_lib::PackageProjectData>();
}

/// `u64` would otherwise be `bigint`, but `JSON.parse` hands the screen a `number`.
fn config(out_dir: &Path) -> Config {
    Config::new().with_large_int("number").with_out_dir(out_dir)
}

struct Exporter<'a> {
    config: &'a Config,
    failure: Option<String>,
}

impl TypeVisitor for Exporter<'_> {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        if self.failure.is_some() {
            return;
        }
        if let Err(error) = T::export_all(self.config) {
            self.failure = Some(format!("{}: {error}", std::any::type_name::<T>()));
        }
    }
}

/// Given the package wire roots, when exported, then the editor receives
/// runtime choices alongside the types erased at compilation.
#[test]
fn package_choices_are_exported_with_the_wire_types() {
    let dir = scratch_dir();
    export_wire_types(dir.path()).unwrap();
    let choices = std::fs::read_to_string(dir.path().join("PackageRules.ts")).unwrap();
    for value in [
        "HighPress",
        "Striker",
        "LeagueTable",
        "InternationalNation",
        "Domestic",
        "topByReputation",
        "AssistantManager",
        "GoalKeeping",
        "assets",
    ] {
        assert!(choices.contains(&format!("\"{value}\"")), "{value}");
    }
    assert!(choices.contains("export const TEAM_COLOR = /^#[0123456789abcdefABCDEF]{6}$/;"));
}

fn export_wire_types(out_dir: &Path) -> Result<(), String> {
    let config = config(out_dir);
    let mut exporter = Exporter {
        config: &config,
        failure: None,
    };
    visit_wire_roots(&mut exporter);
    exporter.failure.map_or(Ok(()), Err)?;
    export_package_rules(out_dir)?;
    export_game_rules(out_dir)
}

/// The game's rules a screen needs at hand: the limits it checks before it asks, so a field or an
/// option never allows what the backend then refuses; the priorities that stop an advance; what
/// each trait asks of a player, which its badge's tooltip explains; the days each schedule trains
/// on; and the kicks each side has before sudden death.
fn export_game_rules(dir: &Path) -> Result<(), String> {
    use engine::REGULATION_SHOOTOUT_KICKS;
    use ofm_core::contracts::MAX_CONTRACT_YEARS;
    use ofm_core::player_rating::{
        WONDERKID_MAX_AGE, WONDERKID_MIN_GROWTH_ROOM, WONDERKID_POTENTIAL_TIER,
    };
    use ofm_core::scouting::MAX_ASSIGNMENTS_PER_SCOUT;
    use ofm_core::training::MAX_TRAINING_GROUPS;
    use ofm_core::transfers::{MAX_LOAN_DAYS, MIN_LOAN_DAYS};
    use openfootmanager_lib::MANAGER_NAME_MAX_LENGTH;
    let attention = attention_priorities(dir)?;
    let training_days = training_days(dir)?;
    let trait_requirements = trait_requirements()?;
    let wonderkid_tier =
        serde_json::to_string(&WONDERKID_POTENTIAL_TIER).map_err(|e| e.to_string())?;
    let output = format!(
        "// Generated from the game's rules.\n\
         export const MIN_LOAN_DAYS = {MIN_LOAN_DAYS};\n\
         export const MAX_LOAN_DAYS = {MAX_LOAN_DAYS};\n\
         export const MAX_CONTRACT_YEARS = {MAX_CONTRACT_YEARS};\n\
         export const ATTENTION_PRIORITIES = {attention:?} as const;\n\
         export const WONDERKID_MAX_AGE = {WONDERKID_MAX_AGE};\n\
         export const WONDERKID_POTENTIAL_TIER = {wonderkid_tier};\n\
         export const WONDERKID_MIN_GROWTH_ROOM = {WONDERKID_MIN_GROWTH_ROOM};\n\
         export const TRAINING_DAYS = {training_days};\n\
         export const REGULATION_SHOOTOUT_KICKS = {REGULATION_SHOOTOUT_KICKS};\n\
         export const MANAGER_NAME_MAX_LENGTH = {MANAGER_NAME_MAX_LENGTH};\n\
         export const MAX_TRAINING_GROUPS = {MAX_TRAINING_GROUPS};\n\
         export const MAX_ASSIGNMENTS_PER_SCOUT = {MAX_ASSIGNMENTS_PER_SCOUT};\n\
         export const TRAIT_REQUIREMENTS = {trait_requirements} as const;\n"
    );
    std::fs::write(dir.join("GameRules.ts"), output).map_err(|e| e.to_string())
}

/// The names an exported enum is written by, read from its file, so any case conversion or rename
/// is in them.
fn exported_names(dir: &Path, ty: &str) -> Result<Vec<String>, String> {
    let file = std::fs::read_to_string(dir.join(format!("{ty}.ts"))).map_err(|e| e.to_string())?;
    let union = file
        .split_once(&format!("export type {ty} = "))
        .and_then(|(_, body)| body.trim().strip_suffix(';'))
        .ok_or_else(|| format!("Missing {ty} declaration"))?;
    union
        .split('|')
        .map(|v| serde_json::from_str::<String>(v.trim()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("{ty}: {e}"))
}

/// The message priorities the backend stops an advance for, by the names the screens know them by.
fn attention_priorities(dir: &Path) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for name in exported_names(dir, "MessagePriority")? {
        let priority: domain::message::MessagePriority =
            serde_json::from_value(name.clone().into()).map_err(|e| e.to_string())?;
        if priority.needs_attention() {
            names.push(name);
        }
    }
    Ok(names)
}

/// The weekdays each training schedule trains on, Monday at zero, as an object by schedule.
fn training_days(dir: &Path) -> Result<String, String> {
    let mut entries = Vec::new();
    for name in exported_names(dir, "TrainingSchedule")? {
        let schedule: domain::team::TrainingSchedule =
            serde_json::from_value(name.clone().into()).map_err(|e| e.to_string())?;
        entries.push(format!("{name}: {:?}", schedule.training_days()));
    }
    Ok(format!("{{ {} }}", entries.join(", ")))
}

/// What each trait earned from attributes asks, as an object by trait, one to a line.
fn trait_requirements() -> Result<String, String> {
    let mut lines = String::new();
    for (earned, requirements) in domain::player::TRAIT_REQUIREMENTS {
        let requirements = serde_json::to_string(requirements).map_err(|e| e.to_string())?;
        lines.push_str(&format!("  {earned:?}: {requirements},\n"));
    }
    Ok(format!("{{\n{lines}}}"))
}

fn export_package_rules(dir: &Path) -> Result<(), String> {
    use ofm_core::generator::package::{
        MAX_AUTHORED_VALUE, MAX_REPUTATION, RATING_MAX, RATING_MIN, TEAM_COLOR_DIGITS,
        TEAM_COLOR_HEX,
    };
    use ofm_core::generator::scaffold::PACKAGE_TYPES;
    use ofm_core::generator::{SelectorKind, FALLBACK_LEAGUE_LEGS};
    let mut output = String::from("// Generated from the package wire types.\n");
    for (name, ty) in [
        ("PLAY_STYLES", "PlayStyle"),
        ("POSITIONS", "Position"),
        ("COMPETITION_TYPES", "CompetitionType"),
        ("COMPETITION_SCOPES", "CompetitionScope"),
        ("COMPETITION_FORMATS", "CompetitionFormat"),
        ("SELECTOR_KINDS", "SelectorKind"),
        ("STAFF_ROLES", "StaffRole"),
        ("COACHING_SPECIALIZATIONS", "CoachingSpecialization"),
        ("KIT_PATTERNS", "KitPattern"),
        ("FOOT_OPTIONS", "Footedness"),
    ] {
        let values = exported_names(dir, ty)?;
        output.push_str(&format!("export const {name} = {values:?} as const;\n"));
    }
    output.push_str(&format!(
        "export const PACKAGE_TYPES = {PACKAGE_TYPES:?} as const;\n"
    ));
    output.push_str("export const SELECTOR_KIND_FIELDS = {\n");
    for kind in SelectorKind::ALL {
        let fields: Vec<_> = kind.fields().iter().map(|field| field.name()).collect();
        output.push_str(&format!("  {}: {fields:?},\n", kind.name()));
    }
    output.push_str("} as const;\n");
    output.push_str(&format!(
        "export const FALLBACK_LEAGUE_LEGS = {FALLBACK_LEAGUE_LEGS:?} as const;\n"
    ));
    output.push_str(&format!(
        "export const WIRE_MAX = {{ u8: {}, u32: {}, safe: {MAX_AUTHORED_VALUE} }} as const;\n\
         export const RATING_MIN = {RATING_MIN};\nexport const RATING_MAX = {RATING_MAX};\n\
         export const REPUTATION_MIN = {};\nexport const REPUTATION_MAX = {MAX_REPUTATION};\n",
        u8::MAX,
        u32::MAX,
        u32::MIN
    ));
    output.push_str(&format!(
        "export const TEAM_COLOR = /^#[{TEAM_COLOR_HEX}]{{{TEAM_COLOR_DIGITS}}}$/;\n"
    ));
    std::fs::write(dir.join("PackageRules.ts"), output).map_err(|e| e.to_string())
}

/// Walks the same graph `export_all` does, recording for each file the declarations that would be
/// written to it and the Rust types behind each.
struct FileClaims {
    config: Config,
    seen: HashSet<TypeId>,
    rust_types_by_declaration_by_file: BTreeMap<PathBuf, BTreeMap<String, BTreeSet<&'static str>>>,
}

impl FileClaims {
    fn new() -> Self {
        Self {
            config: config(Path::new(".")),
            seen: HashSet::new(),
            rust_types_by_declaration_by_file: BTreeMap::new(),
        }
    }
}

impl TypeVisitor for FileClaims {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        let Some(file) = T::output_path() else {
            return;
        };
        if !self.seen.insert(TypeId::of::<T>()) {
            return;
        }
        self.rust_types_by_declaration_by_file
            .entry(file)
            .or_default()
            .entry(T::decl(&self.config))
            .or_default()
            .insert(std::any::type_name::<T>());
        T::visit_dependencies(self);
    }
}

/// Files that two different declarations would be written to. `ts-rs` writes the first and
/// silently drops the rest, so the screen would read one type under the other's name. Two Rust
/// types with one declaration are not a clash: `ts-rs` itself declares `serde_json::Value` as its
/// own `TsJsonValue`.
fn contested_files(claims: &FileClaims) -> Vec<String> {
    claims
        .rust_types_by_declaration_by_file
        .iter()
        .filter(|(_, declarations)| declarations.len() > 1)
        .map(|(file, declarations)| {
            let rust_types: Vec<_> = declarations.values().flatten().copied().collect();
            format!("{} <- {}", file.display(), rust_types.join(", "))
        })
        .collect()
}

fn relative_files(root: &Path) -> BTreeSet<PathBuf> {
    fn walk(root: &Path, dir: &Path, files: &mut BTreeSet<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, files);
            } else if let Ok(relative) = path.strip_prefix(root) {
                files.insert(relative.to_path_buf());
            }
        }
    }
    let mut files = BTreeSet::new();
    walk(root, root, &mut files);
    files
}

/// How the checked-in files differ from freshly generated ones, one line per file.
fn differences(checked_in: &Path, generated: &Path) -> Vec<String> {
    let checked_in_files = relative_files(checked_in);
    let generated_files = relative_files(generated);
    let mut found = Vec::new();
    for file in generated_files.difference(&checked_in_files) {
        found.push(format!("missing: {}", file.display()));
    }
    for file in checked_in_files.difference(&generated_files) {
        found.push(format!("no Rust type generates it: {}", file.display()));
    }
    for file in checked_in_files.intersection(&generated_files) {
        if std::fs::read(checked_in.join(file)).ok() != std::fs::read(generated.join(file)).ok() {
            found.push(format!("out of date: {}", file.display()));
        }
    }
    found
}

/// Never a fixed path: `ts-rs` remembers every file it has written in this process and merges
/// later exports into it, so two tests sharing a directory would see each other's types.
fn scratch_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("ofm-wire-types-")
        .tempdir()
        .expect("could not create a scratch directory")
}

/// Exports into a folder beside `target` and swaps it in whole: a file whose Rust type left the
/// wire does not survive, and an export that fails leaves the checked-in files as they were.
fn regenerate(target: &Path, export: impl Fn(&Path) -> Result<(), String>) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or("the generated types have no parent folder")?;
    let staging = tempfile::Builder::new()
        .prefix(".wire-types-")
        .tempdir_in(parent)
        .map_err(|error| error.to_string())?;
    export(staging.path())?;
    if target.exists() {
        std::fs::remove_dir_all(target).map_err(|error| error.to_string())?;
    }
    std::fs::rename(staging.keep(), target).map_err(|error| error.to_string())
}

/// Given the Rust wire types as they stand, when they are generated afresh, then the result is
/// byte-for-byte the files checked in: none missing, none left over, none out of date.
#[test]
fn the_checked_in_typescript_matches_the_rust_wire_types() {
    if std::env::var_os(REGENERATE_VAR).is_some() {
        regenerate(Path::new(GENERATED_DIR), export_wire_types)
            .expect("could not write the generated types");
    }
    let fresh = scratch_dir();
    export_wire_types(fresh.path()).expect("the wire types could not be generated");

    let found = differences(Path::new(GENERATED_DIR), fresh.path());

    assert!(
        found.is_empty(),
        "src/store/generated no longer matches the Rust wire types:\n  {}\n\nRegenerate with\n  \
         {REGENERATE_VAR}=1 cargo test --manifest-path src-tauri/Cargo.toml --test wire_types\n\
         and commit the result.",
        found.join("\n  ")
    );
}

/// Given every type the wire roots reach, when each is assigned its file, then no file is wanted
/// by two different declarations.
#[test]
fn no_two_wire_types_share_a_typescript_name() {
    let mut claims = FileClaims::new();
    visit_wire_roots(&mut claims);

    let contested = contested_files(&claims);

    assert!(
        contested.is_empty(),
        "two Rust types generate different TypeScript under one name; give one a \
         `#[ts(rename = \"...\")]`:\n  {}",
        contested.join("\n  ")
    );
}

#[expect(
    dead_code,
    reason = "these types exist only for the TypeScript they generate; owner=#589"
)]
mod clashing {
    pub mod calendar {
        #[derive(ts_rs::TS)]
        pub enum Phase {
            Opening,
        }

        #[derive(ts_rs::TS)]
        pub enum Side {
            Home,
        }
    }

    pub mod season {
        #[derive(ts_rs::TS)]
        pub enum Phase {
            Preseason,
        }

        #[derive(ts_rs::TS)]
        pub enum Side {
            Home,
        }
    }

    #[derive(ts_rs::TS)]
    pub struct DifferentPhases {
        pub calendar: calendar::Phase,
        pub season: season::Phase,
    }

    #[derive(ts_rs::TS)]
    pub struct SameSides {
        pub calendar: calendar::Side,
        pub season: season::Side,
    }
}

/// Given two Rust types with one name and different variants, reached from one root, when files
/// are assigned, then the shared file is reported with both Rust types named.
#[test]
fn two_rust_types_with_one_name_are_reported() {
    let mut claims = FileClaims::new();
    claims.visit::<clashing::DifferentPhases>();

    let contested = contested_files(&claims);

    assert_eq!(contested.len(), 1, "{contested:?}");
    assert!(contested[0].contains("calendar::Phase"), "{}", contested[0]);
    assert!(contested[0].contains("season::Phase"), "{}", contested[0]);
}

/// Given two Rust types with one name that declare the same TypeScript, when files are assigned,
/// then nothing is reported: whichever is written, the screen reads the same type.
#[test]
fn two_rust_types_with_one_declaration_are_not_reported() {
    let mut claims = FileClaims::new();
    claims.visit::<clashing::SameSides>();

    assert_eq!(contested_files(&claims), Vec::<String>::new());
}

fn write(dir: &Path, file: &str, contents: &str) {
    std::fs::write(dir.join(file), contents).expect("could not write a fixture file");
}

/// Given a checked-in file whose Rust type has since gained a field, when compared, then that
/// file is reported out of date.
#[test]
fn a_file_older_than_its_rust_type_is_reported() {
    let checked_in = scratch_dir();
    let generated = scratch_dir();
    write(
        checked_in.path(),
        "Team.ts",
        "export type Team = { id: string, };\n",
    );
    write(
        generated.path(),
        "Team.ts",
        "export type Team = { id: string, name: string, };\n",
    );

    assert_eq!(
        differences(checked_in.path(), generated.path()),
        ["out of date: Team.ts"]
    );
}

/// Given a Rust type that nothing has generated a file for, when compared, then the file is
/// reported missing.
#[test]
fn a_rust_type_without_a_file_is_reported() {
    let checked_in = scratch_dir();
    let generated = scratch_dir();
    write(
        generated.path(),
        "Injury.ts",
        "export type Injury = { days: number, };\n",
    );

    assert_eq!(
        differences(checked_in.path(), generated.path()),
        ["missing: Injury.ts"]
    );
}

/// Given a checked-in file whose Rust type left the wire, when compared, then the file is
/// reported as generated by nothing.
#[test]
fn a_file_without_a_rust_type_is_reported() {
    let checked_in = scratch_dir();
    let generated = scratch_dir();
    write(
        checked_in.path(),
        "LegacyLeague.ts",
        "export type LegacyLeague = {};\n",
    );

    assert_eq!(
        differences(checked_in.path(), generated.path()),
        ["no Rust type generates it: LegacyLeague.ts"]
    );
}

/// Given a directory holding a stale and an orphaned file, when it is regenerated, then it
/// matches a fresh export exactly.
#[test]
fn regenerating_replaces_stale_and_orphaned_files() {
    let target = scratch_dir();
    write(target.path(), "Game.ts", "export type Game = {};\n");
    write(
        target.path(),
        "LegacyLeague.ts",
        "export type LegacyLeague = {};\n",
    );
    let fresh = scratch_dir();
    export_wire_types(fresh.path()).expect("the wire types could not be generated");

    regenerate(target.path(), export_wire_types).expect("could not regenerate");

    assert_eq!(
        differences(target.path(), fresh.path()),
        Vec::<String>::new()
    );
}

/// Given checked-in files, when an export fails partway through regenerating them, then the
/// checked-in files are left exactly as they were, not deleted or half-written.
#[test]
fn a_failed_regeneration_leaves_the_checked_in_files_alone() {
    let store = scratch_dir();
    let target = store.path().join("generated");
    std::fs::create_dir(&target).expect("could not create the target");
    write(&target, "Game.ts", "export type Game = {};\n");
    let before = scratch_dir();
    write(before.path(), "Game.ts", "export type Game = {};\n");

    let result = regenerate(&target, |out_dir| {
        std::fs::create_dir_all(out_dir).map_err(|error| error.to_string())?;
        write(out_dir, "Half.ts", "export type Half");
        Err("disk full".to_string())
    });

    assert_eq!(result, Err("disk full".to_string()));
    assert_eq!(differences(&target, before.path()), Vec::<String>::new());
}
