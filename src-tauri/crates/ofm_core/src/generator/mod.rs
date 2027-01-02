mod authored_player;
pub mod clubs;
pub mod competition_def;
pub mod definitions;
mod division_spread;
pub mod file_format;
mod game_version;
mod generation;
mod listed_values;
pub mod package;
mod package_save;
mod package_stack;
mod package_warnings;
pub mod scaffold;
mod schema_fields;
mod staff_bell;
mod staff_market;
mod staff_wages;
mod unknown_fields;
pub mod world_io;
mod youth;

pub use clubs::WorldGenConfig;
pub use competition_def::*;
pub use definitions::*;
pub use file_format::{load_definition_file, parse_definition_str};
pub use game_version::required_game_version;
pub use generation::ability::ReputationScale;
pub(crate) use generation::names::tell_apart_from_team_mates;
pub use listed_values::{
    coaching_specialization_names, competition_format_names, competition_scope_names,
    competition_type_names, footedness_names, kit_pattern_names, play_style_names, position_names,
    staff_role_names,
};
pub use package::{
    ConfederationDef, ConflictSeverity, CountryDef, MAX_ARCHIVE_BYTES, PackageError, PackageInfo,
    PackageLock, PlayerCareerEntryDef, PlayerDef, RESERVED_PACKAGE_ID, StackConflict, StaffDef,
    WorldMetaDef, WorldPackage, authored_reputations, extract_package_assets, hash_package_file,
    is_manifest_metadata_error, is_unreadable, is_valid_package_id, load_world_package,
    load_world_package_as_world, load_world_package_files, load_world_package_from_ofm,
    merge_world_packages, qualify_package_asset_paths, read_logo_from_ofm,
    read_package_manifest_from_ofm, validate_manifest, validate_package, validate_package_stack,
    validate_references,
};
pub use package_save::{EditedPackage, append_package_entity, save_package_files};
pub use package_stack::{StackCheck, check_world_package_on_bases, stack_check};
pub use package_warnings::{orphaned_asset_warnings, package_warnings};
pub use scaffold::{
    EntityKind, entity_template, manifest_json, names_json, new_package_meta, scaffold_package,
    slugify,
};
pub use schema_fields::schema_field_paths;
pub use staff_wages::backfill_zero_staff_wages;
pub(crate) use staff_wages::{UNATTACHED_STAFF_REPUTATION, generated_staff_weekly_wage};
pub use world_io::*;
pub(crate) use youth::generate_youth_intake_recruit;
pub use youth::{generate_youth_academy_recruit, generate_youth_academy_recruit_with_nationality};

use domain::date::{Day, Moment};
use domain::league::{CompetitionFormat, CompetitionScope};
use domain::player::{Player, Position};
use domain::staff::{Staff, StaffRole};
use domain::team::Team;
use domain::team::TeamColors;
use log::info;
use rand::RngExt;
use std::collections::HashSet;
use std::time::SystemTime;
#[cfg(test)]
use uuid::Uuid;

use crate::finances::MIN_OPENING_RUNWAY_WEEKS;
use crate::stable_hash::stable_hash;
use crate::stadium_capacity;
use division_spread::{DivisionPlace, DivisionSpread};
use generation::ability::{ClubStandards, PlayerRoll};
#[cfg(test)]
use generation::names::pick_name_from_def;
use generation::names::pick_nationality_from_def;
use generation::slots::{
    MIN_PLAYERS_PER_GROUP, SQUAD_SLOTS, senior_slot, senior_slot_for, youth_slots_for_target,
};
use generation::staff::{generate_random_staff_from_def, generate_random_unemployed_manager};
use generation::{generate_player_from_def, generate_random_player_from_def};
use listed_values::{read_kit_pattern, read_play_style};

const MAX_OPENING_EXPIRING_CONTRACTS: usize = 2;
const DEFAULT_TEAM_REPUTATION_RANGE: [u32; 2] = [300, 900];
#[cfg(test)]
thread_local! {
    // Count actual builder entries on this test thread, including validation.
    static PACKAGE_WORLD_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
const OPENING_YOUTH_ACADEMY_SIZE: usize = 3;
use crate::roster::YOUTH_ACADEMY_MAX_AGE as OPENING_YOUTH_MAX_AGE;
/// Days between the monthly turnovers of the staff market (a tenth of each role's pool leaves).
const AVAILABLE_STAFF_MARKET_TURNOVER_DAYS: i64 = 30;

/// Players a generated club opens with: its squad slots and an academy keeper.
const GENERATED_CLUB_PLAYERS: usize = SQUAD_SLOTS + 1;

/// Unattached players a generated world opens with, per club, by position
/// group. Real football always has players between clubs; a club short of
/// players signs from them rather than having one made for it (see
/// `squad_floor`). Keepers included, because no club's academy produces a
/// senior keeper quickly and every club needs a second one.
const OPENING_FREE_AGENTS_PER_CLUB: [(Position, usize); 4] = [
    (Position::Goalkeeper, 1),
    (Position::Defender, 1),
    (Position::Midfielder, 1),
    (Position::Forward, 1),
];

fn target_wage_usage_percent(reputation: u32) -> i64 {
    if reputation >= 750 {
        95
    } else if reputation >= 550 {
        94
    } else {
        93
    }
}

pub(crate) fn normalized_wage_budget(weekly_wage_bill: i64, reputation: u32) -> i64 {
    let weekly_wage_bill = weekly_wage_bill.max(0);
    let usage_target = target_wage_usage_percent(reputation);
    ((weekly_wage_bill * 100) + usage_target - 1) / usage_target
}

/// Keep a newly generated squad from opening with a wave of contracts that all
/// run out the first summer.
///
/// "The first summer" is the one after `opening_year`, derived rather than written
/// down. This compared against a literal `2027-06-30`, which is right for exactly
/// one opening year: for a 1962 or a 2031 world nothing matched, so the cap did
/// nothing and however many short deals generation rolled were kept.
///
/// `authored_ids` are exempt: neither moved nor counted. The cap is there to tame a
/// *generated* squad, and a package author who writes four contracts ending the
/// first summer has said so. Only a player whose contract the author wrote belongs
/// here; one written with no contract fields is given one by generation and is capped. It has to be told who they are, because
/// `build_package_club` runs this again after swapping authored players in.
fn normalize_opening_contracts(
    players: &mut [Player],
    opening_year: i32,
    authored_ids: &HashSet<String>,
) {
    let Some(start) = Day::from_ymd(opening_year, 1, 1) else {
        return;
    };
    let Some((first_summer, second_summer)) = crate::contracts::contract_end_after(start, 1)
        .zip(crate::contracts::contract_end_after(start, 2))
    else {
        return;
    };
    let first_summer = crate::contracts::iso(first_summer);
    let second_summer = crate::contracts::iso(second_summer);

    let mut expiring_indices: Vec<usize> = players
        .iter()
        .enumerate()
        .filter(|(_, player)| !authored_ids.contains(&player.id))
        .filter(|(_, player)| player.contract_end() == Some(first_summer.as_str()))
        .map(|(index, _)| index)
        .collect();

    expiring_indices.sort_by_key(|index| players[*index].date_of_birth.clone());

    for index in expiring_indices
        .into_iter()
        .skip(MAX_OPENING_EXPIRING_CONTRACTS)
    {
        players[index].stage_contract_end(Some(second_summer.clone()));
    }
}

/// Earliest year a world may open in.
///
/// `baseYear` is author-supplied with no lower bound, and birth years are
/// derived by subtracting an age from the opening year, so an absurdly small
/// value underflows. Mirrors the career floor in `commands/game.rs`.
pub const MIN_OPENING_YEAR: u32 = 1900;

/// Latest year a world may open in.
///
/// `baseYear` is an unbounded `i32` in the manifest, and the year is formatted
/// straight into contract and birth dates. A wild value does not crash, but it
/// produces dates no parser accepts, which then degrade silently into
/// unparseable ages — better to pin the era into a range dates can represent.
///
/// Removable once either half of that stops being true: `baseYear` validated at
/// manifest load, so an out-of-range era is refused with a message instead of
/// silently clamped here; or dates carried as a real year type rather than a
/// four-character prefix, so the formatting has no range to fall out of.
pub const MAX_OPENING_YEAR: u32 = 2999;

/// The year a world opens in when nothing declares one.
///
/// Correct only for **contemporary** worlds. A historical world should never
/// reach this — it carries its era from the career start year, or failing that
/// from the package manifest's `baseYear`. Generation used to hard code a
/// literal year in place of this, which silently aged every historical
/// package's squads by decades and drifted out of date on its own.
///
/// The result is always within `MIN_OPENING_YEAR..=MAX_OPENING_YEAR`. It is read
/// from the system clock, which is not something this code controls — a machine
/// set to 1970 or to 5000 would otherwise hand a fully procedural world an era
/// the date formatting cannot represent, and `generate_world_with_rng` takes
/// this value with no clamp of its own.
pub fn default_opening_year() -> u32 {
    // Clamp in signed space first: casting a negative year to u32 would wrap it
    // into the far future rather than falling back to the floor.
    Moment::from(SystemTime::now())
        .day()
        .year()
        .clamp(MIN_OPENING_YEAR as i32, MAX_OPENING_YEAR as i32) as u32
}

/// Age on 1 July of `opening_year`, by month and day (not day-of-year, which is off by one
/// for birthdays after 28 February across a leap boundary). `None` for an unparseable date.
pub(crate) fn opening_player_age(date_of_birth: &str, opening_year: i32) -> Option<i32> {
    domain::age::age_on(domain::age::season_midpoint(opening_year), date_of_birth)
}

fn is_opening_youth_candidate(player: &Player, opening_year: i32) -> bool {
    use domain::player::Position;

    player.position != Position::Goalkeeper
        && opening_player_age(&player.date_of_birth, opening_year)
            .is_some_and(|age| age <= OPENING_YOUTH_MAX_AGE)
}

fn sort_opening_youth_indices(players: &[Player], indices: &mut [usize]) {
    indices.sort_by(|left, right| {
        players[*right]
            .date_of_birth
            .cmp(&players[*left].date_of_birth)
            .then_with(|| players[*left].ovr.cmp(&players[*right].ovr))
    });
}

fn apply_opening_youth_assignments(players: &mut [Player], candidate_indices: Vec<usize>) -> usize {
    use domain::player::SquadRole;

    let mut assigned = 0;

    for index in candidate_indices
        .into_iter()
        .take(OPENING_YOUTH_ACADEMY_SIZE)
    {
        if players[index].squad_role != SquadRole::Youth {
            players[index].squad_role = SquadRole::Youth;
            assigned += 1;
        }
    }

    assigned
}

fn seed_opening_youth_academy(players: &mut [Player], opening_year: i32) {
    let mut eligible_indices: Vec<usize> = players
        .iter()
        .enumerate()
        .filter(|(_, player)| is_opening_youth_candidate(player, opening_year))
        .map(|(index, _)| index)
        .collect();

    sort_opening_youth_indices(players, &mut eligible_indices);
    apply_opening_youth_assignments(players, eligible_indices);
}

pub fn repair_opening_youth_academies(game: &mut crate::game::Game) -> bool {
    use domain::player::SquadRole;

    if game
        .players
        .iter()
        .any(|player| player.squad_role == SquadRole::Youth)
    {
        return false;
    }

    if game.clock.now() > game.clock.start_date.add_days(30) {
        return false;
    }

    let team_ids: Vec<String> = game.teams.iter().map(|team| team.id.clone()).collect();
    let mut repaired = false;

    let opening_year = game.clock.start_date.day().year();

    for team_id in team_ids {
        let mut candidate_indices: Vec<usize> = game
            .players
            .iter()
            .enumerate()
            .filter(|(_, player)| player.team_id.as_deref() == Some(team_id.as_str()))
            .filter(|(_, player)| is_opening_youth_candidate(player, opening_year))
            .map(|(index, _)| index)
            .collect();

        sort_opening_youth_indices(&game.players, &mut candidate_indices);
        repaired |= apply_opening_youth_assignments(&mut game.players, candidate_indices) > 0;
    }

    repaired
}

/// Generate a senior free-agent player for a national squad. `squad_slot`
/// follows the standard squad layout (GK 0-1, DEF 2-8, MID 9-15, FWD 16-21)
/// and drives the position; the player belongs to no club and holds no
/// contract, so clubs may sign them afterwards.
pub fn generate_national_team_player(
    nationality: &str,
    squad_slot: usize,
    opening_year: u32,
    rng: &mut impl rand::Rng,
) -> Player {
    let names_def = default_names_definition();
    let nationality = generation::names::canonicalize_generated_nationality(nationality);
    // Avoid the youth-reserved slots so the player generates at a senior age.
    let slot = senior_slot(squad_slot % SQUAD_SLOTS);
    let player = generate_random_player_from_def(
        "national-pool",
        slot,
        &nationality,
        opening_year,
        PlayerRoll::for_national_pool(),
        names_def,
        rng,
    );
    let mut agent = as_free_agent(player);
    // Specific from the start, like every other player made after the world is built.
    crate::player_identity::upgrade_player_identity(&mut agent, None);
    agent
}

/// A generated player belonging to nobody: no club, no contract, no wage, not
/// on any list.
fn as_free_agent(mut player: Player) -> Player {
    player.team_id = None;
    // The academy squad belongs to a club; a player generated for one (an authored `youth` flag)
    // is a senior free agent once he has none.
    player.squad_role = domain::player::SquadRole::Senior;
    // Both dates, not just the end: this player is generated from a club
    // template and then unattached, so leaving a start behind would describe an
    // agreement with no employer and no expiry.
    player.stage_contract_start(None);
    player.stage_contract_end(None);
    player.stage_wage(0);
    player.transfer_listed = false;
    player.loan_listed = false;
    player
}

/// A club's opening academy, contracts and squad roles. Not its money, which is stamped once, when
/// both its players and its staff are final: a cash floor is only ever raised, so one taken from
/// players or staff who are then replaced would stay with the club.
fn normalize_generated_team(
    team: &mut Team,
    players: &mut [Player],
    opening_year: i32,
    authored_ids: &HashSet<String>,
) {
    seed_opening_youth_academy(players, opening_year);
    normalize_opening_contracts(players, opening_year, authored_ids);
    // Last, and here rather than in `build_club`: the package path calls this
    // again after swapping generated players for authored ones, and a role
    // belongs to the squad that finished rather than the one that was built.
    crate::ai_roles::assign_squad_roles(team, players.iter());
}

fn restamp_opening_wage_envelopes(team: &mut Team, players: &[Player], staff: &[Staff]) {
    let player_wages: i64 = players.iter().map(|player| i64::from(player.wage())).sum();
    let staff_wages: i64 = staff.iter().map(|member| i64::from(member.wage)).sum();
    let weekly_wage_bill = player_wages + staff_wages;
    team.wage_budget = normalized_wage_budget(weekly_wage_bill, team.reputation);
    floor_opening_cash(team, weekly_wage_bill);
}

fn floor_opening_cash(team: &mut Team, weekly_wage_bill: i64) {
    team.finance = team.finance.max(
        weekly_wage_bill
            .max(0)
            .saturating_mul(MIN_OPENING_RUNWAY_WEEKS),
    );
}

/// The country a club's *people* should be drawn from.
///
/// `country` is where the club is; `football_nation` is the identity it plays
/// under, and the two differ (a Welsh club in the English pyramid). Anyone
/// generated for the club follows the football identity when it is set.
///
/// Named without `staff` because players use it too — the youth intake drew
/// straight from `team.country` and quietly disagreed with every other path.
pub(crate) fn team_local_nationality(team: &Team) -> &str {
    if team.football_nation.is_empty() {
        team.country.as_str()
    } else {
        team.football_nation.as_str()
    }
}

fn create_staff_generator_context() -> (&'static definitions::NamesDefinition, Vec<String>) {
    let names_def = default_names_definition();
    (
        names_def,
        generation::names::nationality_distribution().clone(),
    )
}

fn generate_missing_team_staff(
    world: &mut WorldData,
    opening_year: u32,
    rng: &mut impl rand::Rng,
) -> bool {
    let (names_def, country_codes) = create_staff_generator_context();
    let mut generated_staff = Vec::new();
    for team in &world.teams {
        for role in &StaffRole::ALL {
            let has_role = world.staff.iter().any(|staff_member| {
                staff_member.team_id.as_deref() == Some(team.id.as_str())
                    && &staff_member.role == role
            });
            if has_role {
                continue;
            }

            let nationality =
                pick_nationality_from_def(team_local_nationality(team), &country_codes, rng);
            generated_staff.push(generate_random_staff_from_def(
                &team.id,
                role.clone(),
                &nationality,
                opening_year,
                names_def,
                rng,
                team.reputation,
            ));
        }
    }

    let changed = !generated_staff.is_empty();
    world.staff.extend(generated_staff);
    changed
}

/// A manager for a club that has none, invented rather than taken from its staff.
///
/// Clubs used to get their manager by copying the identity of their assistant
/// manager, which left one person holding two jobs and — where that assistant
/// was hand-authored — put a package author's work in a role they never wrote.
/// A club without a manager now gets a new person, and its staff are left alone.
///
/// The context is cached because this is called one club at a time, unlike the
/// bulk staff generators below which build it once and loop.
///
/// `manager_id` is what the caller is about to give the manager, and seeds them.
/// It is per-appointment rather than per-club, so a club that goes through two
/// managers gets two different people rather than the same person twice.
pub(crate) fn generated_manager_for(
    team: &Team,
    manager_id: &str,
    opening_year: u32,
) -> domain::manager::Manager {
    static CONTEXT: std::sync::OnceLock<(&'static definitions::NamesDefinition, Vec<String>)> =
        std::sync::OnceLock::new();
    let (names_def, country_codes) = CONTEXT.get_or_init(create_staff_generator_context);

    // A private, seeded RNG rather than `rand::rng()`. Two reasons, and the
    // second is the one that bites: drawing from the thread RNG here would shift
    // the stream for everything that follows on the same thread — including the
    // matches `give_the_world_a_past` plays — so seeding a manager
    // would silently change the world's history. Keying on the appointment also
    // makes the same world produce the same managers twice running.
    use rand::SeedableRng;
    let mut rng = rand::rngs::StdRng::seed_from_u64(stable_hash(manager_id.as_bytes(), 0));

    let nationality =
        pick_nationality_from_def(team_local_nationality(team), country_codes, &mut rng);
    generate_random_unemployed_manager(&nationality, names_def, opening_year, &mut rng)
}

/// How many unemployed managers the market is kept at: two per club, so the player always has
/// candidates to consider.
fn market_floor(team_count: usize) -> usize {
    team_count * 2
}

fn available_staff_count(staff: &[Staff]) -> usize {
    staff
        .iter()
        .filter(|staff_member| staff_member.team_id.is_none())
        .count()
}

/// Fills an imported world's staff market up to its size (`staff_market::market_size_per_role`):
/// the unattached staff the package authored count towards it. Returns whether anyone was added.
pub fn replenish_available_staff_market(
    staff: &mut Vec<Staff>,
    teams: &[Team],
    opening_year: u32,
    rng: &mut impl rand::Rng,
) -> bool {
    staff_market::top_up_market(staff, teams, opening_year, rng) > 0
}

pub fn normalize_imported_world_for_career_start(world: &mut WorldData, opening_year: u32) {
    // An imported world has no game yet, so the staff it is given are keyed by what the world is:
    // importing the same world twice gives it the same backroom.
    let mut rng = crate::seed::rng_from_key(&format!(
        "import-staff/{}/{}/{}",
        world.name,
        world.teams.len(),
        opening_year
    ));
    generate_missing_team_staff(world, opening_year, &mut rng);
    let _ =
        replenish_available_staff_market(&mut world.staff, &world.teams, opening_year, &mut rng);
    let _ = staff_wages::price_zero_staff_wages_on(&mut world.staff, &world.teams);
    floor_imported_world_opening_cash(world);
}

fn floor_imported_world_opening_cash(world: &mut WorldData) {
    let bills: Vec<(String, i64)> = world
        .teams
        .iter()
        .map(|team| {
            let player_wages: i64 = world
                .players
                .iter()
                .filter(|player| player.team_id.as_deref() == Some(team.id.as_str()))
                .map(|player| i64::from(player.wage()))
                .sum();
            let staff_wages: i64 = world
                .staff
                .iter()
                .filter(|member| member.team_id.as_deref() == Some(team.id.as_str()))
                .map(|member| i64::from(member.wage))
                .sum();
            (team.id.clone(), player_wages + staff_wages)
        })
        .collect();
    for (team_id, weekly_wage_bill) in bills {
        if let Some(team) = world.teams.iter_mut().find(|team| team.id == team_id) {
            floor_opening_cash(team, weekly_wage_bill);
        }
    }
}

/// The daily upkeep of the staff market: every thirty days a turnover (a tenth of each role's pool
/// leaves) and every role topped up to the world's size; between, only a role hired down below
/// half its size is filled. Never wipes the pool, so a candidate the player has been looking at is
/// still there tomorrow. Returns whether the market changed.
pub fn process_available_staff_market(game: &mut crate::game::Game) -> bool {
    let today = game.clock.today().to_iso();
    let current_year = game.clock.today().year() as u32;
    let available_count = available_staff_count(&game.staff);
    // The number of employed people is part of the stream's name, so a market bought out and
    // refilled on one day is a stream of its own each time (and ids are checked besides).
    let employed_count = game.staff.len() - available_count;
    let mut rng = game.rng_today(&format!("staff-market/{employed_count}"));
    let target = staff_market::market_size_per_role(game.teams.len());

    let last_turnover = game
        .available_staff_market_last_activity_date
        .as_deref()
        .and_then(Day::parse_lenient);
    let turnover_due = last_turnover.is_some_and(|last| {
        game.clock.today().days_since(last) >= AVAILABLE_STAFF_MARKET_TURNOVER_DAYS
    });

    let mut changed = false;
    if turnover_due {
        // The month's turnover, and the month's arrivals: every role back to the world's size.
        changed |= staff_market::turn_over_market(&mut game.staff, target, &mut rng) > 0;
        changed |=
            staff_market::top_up_market(&mut game.staff, &game.teams, current_year, &mut rng) > 0;
    } else {
        // Between turnovers only a role the clubs have hired down below half its size is filled
        // (an old save's twelve, or a bought-out role), not the day after each hire.
        changed |= staff_market::top_up_depleted_roles(
            &mut game.staff,
            &game.teams,
            current_year,
            &mut rng,
        ) > 0;
    }
    // No readable date (a new game, a save from before it was kept, or a corrupted one): the
    // clock starts today.
    if turnover_due || last_turnover.is_none() {
        game.available_staff_market_last_activity_date = Some(today);
        changed = true;
    }
    changed
}

/// Ensure the unemployed manager pool meets a floor of `team_count * 2`.
///
/// Called at the end of every season after retiree conversion so there are always
/// enough candidates for the player to consider hiring.  The function only adds
/// entries — it never removes any. The staff market (scouts included) is the standing market's
/// (`process_available_staff_market`).
pub fn replenish_manager_market(game: &mut crate::game::Game) {
    // The market is topped up while a career runs, so new faces are aged against
    // the running clock rather than the year the world opened in.
    let market_year = game.clock.today().year() as u32;
    let mut rng = game.rng_today("manager-scout-market");
    let floor = market_floor(game.teams.len());

    let user_manager_id = if game.manager_id.is_empty() {
        game.manager.id.clone()
    } else {
        game.manager_id.clone()
    };

    let unemployed_mgr_count = game
        .managers
        .iter()
        .filter(|m| m.id != user_manager_id && m.team_id.is_none())
        .count();

    if unemployed_mgr_count < floor {
        let needed = floor - unemployed_mgr_count;
        let (names_def, country_codes) = create_staff_generator_context();
        for _ in 0..needed {
            let nationality = if country_codes.is_empty() {
                "ENG".to_string()
            } else {
                let idx = rng.random_range(0..country_codes.len());
                country_codes[idx].clone()
            };
            let mgr = generation::staff::generate_random_unemployed_manager(
                &nationality,
                names_def,
                market_year,
                &mut rng,
            );
            game.managers.push(mgr);
        }
    }
}

// ---------------------------------------------------------------------------
// World generation
// ---------------------------------------------------------------------------

/// Generate a random world (raw tuple — used by `generate_world_data`).
/// Generates the full standard world — every generation nation with a real
/// league pyramid — from the definition files `sources` resolves. Entropy-seeded,
/// so each call (e.g. each "New Game") produces a different world.
pub fn generate_world(
    sources: &definitions::DefinitionSources,
) -> (Vec<domain::team::Team>, Vec<Player>, Vec<Staff>) {
    // The config is built *from* the sources rather than before them: it now
    // carries the nations list, so resolving it first is what lets a player's
    // `default_nations` override actually reach generation.
    generate_world_with(&clubs::WorldGenConfig::standard_from(sources), sources)
}

/// Build a club (without players) from a definition. Uses the definition's
/// stable `id` when set (world packages); otherwise one drawn from `rng`.
#[cfg(test)]
fn build_team(tdef: &TeamDef, rng: &mut impl rand::Rng) -> domain::team::Team {
    build_team_with_identity(tdef, None, rng)
}

/// [`build_team`] with the identity a package's id-less club is given: a stable
/// id and its authored (mid-range) reputation, so the world and the validation
/// projection rank it the same way (#1312).
fn build_team_with_identity(
    tdef: &TeamDef,
    anonymous: Option<&AnonymousClub>,
    rng: &mut impl rand::Rng,
) -> domain::team::Team {
    let team_id = if tdef.id.is_empty() {
        anonymous
            .map(|club| club.id.clone())
            .unwrap_or_else(|| generation::seeded_id(rng))
    } else {
        tdef.id.clone()
    };
    let short_name = if tdef.short_name.is_empty() {
        tdef.name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .collect::<String>()
            .to_uppercase()
            .chars()
            .take(3)
            .collect()
    } else {
        tdef.short_name.clone()
    };
    let stadium = if tdef.stadium_name.is_empty() {
        format!("{} Arena", tdef.city)
    } else {
        tdef.stadium_name.clone()
    };

    let rep_range = tdef
        .reputation_range
        .unwrap_or(DEFAULT_TEAM_REPUTATION_RANGE);
    let fin_range = tdef.finance_range.unwrap_or([500_000, 10_000_000]);

    // The draw this field has always taken, kept at its place in the stream so that everything
    // drawn after it is what it always was; it is the club's position in the spread of grounds
    // of one reputation, and the ground itself is set once the reputation is known.
    let ground_draw =
        rng.random_range(stadium_capacity::CAPACITY_MIN..stadium_capacity::CAPACITY_MAX);
    let mut team = domain::team::Team::new(
        team_id,
        tdef.name.clone(),
        short_name,
        tdef.country.clone(),
        tdef.city.clone(),
        stadium,
        0,
    );
    // Inclusive *and* ordered, because `rand` panics on any empty range and that
    // panic is uniquely expensive here: `build_team` runs inside `start_new_game`,
    // an async Tauri command, so unwinding leaves the IPC call unanswered and the
    // player watches a spinner forever with no error (#441).
    //
    // Inclusive fixes `[640, 640]`, a club pinned to one value, and makes the
    // authored upper bound reachable. Ordering the bounds is what makes the panic
    // unreachable rather than merely unlikely: package validation does reject
    // `min > max`, but `build_team` also serves the procedural generator and
    // `default_teams` definition files, which nothing validates. Two comparisons
    // are a cheap price for a failure mode with no diagnostic.
    let (fin_lo, fin_hi) = (
        fin_range[0].min(fin_range[1]),
        fin_range[0].max(fin_range[1]),
    );
    let (rep_lo, rep_hi) = (
        rep_range[0].min(rep_range[1]),
        rep_range[0].max(rep_range[1]),
    );
    team.finance = rng.random_range(fin_lo..=fin_hi);
    team.reputation =
        anonymous.map_or_else(|| rng.random_range(rep_lo..=rep_hi), |club| club.reputation);
    team.stadium_capacity = stadium_capacity::capacity_for(
        team.reputation,
        stadium_capacity::position_of_draw(ground_draw),
    );
    team.wage_budget = (team.finance as f64 * 0.06) as i64;
    team.transfer_budget = (team.finance as f64 * 0.15) as i64;
    team.founded_year = tdef.founded_year.unwrap_or(rng.random_range(1880..1960));
    team.colors = TeamColors {
        primary: tdef.colors.primary.clone(),
        secondary: tdef.colors.secondary.clone(),
    };
    team.play_style = read_play_style(&tdef.play_style);
    // A club's tactics are its style expressed in the nine dials the engine
    // actually reads. Set here rather than left at the neutral default, which is
    // where every club in every save had been sitting: see `ai_tactics`.
    team.tactics_phase = crate::ai_tactics::blueprint_for(&team.play_style);
    team.media.logo = tdef.logo.clone();
    if let Some(pattern) = &tdef.kit_pattern {
        team.kit_pattern = read_kit_pattern(pattern);
    }
    team
}

/// The spread of club reputations in a world made of `defs`: each club draws its reputation from
/// its definition's range (the default range when it names none), so the world's centre and spread
/// are known before any club is built.
fn reputation_scale_of(defs: &[TeamDef]) -> ReputationScale {
    ReputationScale::of_ranges(defs.iter().map(reputation_range_of))
}

/// The spread of the division each of `defs` plays in, by its place in `places`.
fn division_spreads_of(defs: &[TeamDef], places: &[Option<DivisionPlace>]) -> Vec<DivisionSpread> {
    let ranges: Vec<[u32; 2]> = defs.iter().map(reputation_range_of).collect();
    division_spread::division_spreads(places, &ranges)
}

/// The range a club made from `def` draws its reputation from.
pub(super) fn reputation_range_of(def: &TeamDef) -> [u32; 2] {
    def.reputation_range
        .unwrap_or(DEFAULT_TEAM_REPUTATION_RANGE)
}

/// Where each of a package's clubs plays, by the leagues the package declares.
fn division_places_of_package(package: &package::WorldPackage) -> Vec<Option<DivisionPlace>> {
    division_spread::places_in_competitions(
        &CompetitionDefinitionFile {
            format_version: SUPPORTED_DEFINITION_FORMAT_VERSION,
            competitions: package.competitions.clone(),
        },
        &competition_field_of_package(package),
    )
}

/// The identity an id-less package club is given: a stable placeholder id and the midpoint of its
/// reputation range. `None` for a club whose author supplied an id.
struct AnonymousClub {
    id: String,
    reputation: u32,
}

/// One package club as the builder needs it: the author's definition, the players authored for it,
/// and the placeholder identity an id-less club is given.
struct PackageClubInput<'a> {
    def: &'a TeamDef,
    authored: &'a [&'a package::PlayerDef],
    anonymous: Option<AnonymousClub>,
}

/// Build a club with a full generated squad (22 players) and staff, normalised
/// to a sensible opening wage budget. Shared by the random world and world
/// packages.
fn build_club(
    tdef: &TeamDef,
    standards: &ClubStandards<'_>,
    country_codes: &[String],
    opening_year: u32,
    names_def: &NamesDefinition,
    rng: &mut impl rand::Rng,
) -> (domain::team::Team, Vec<Player>, Vec<Staff>) {
    let input = PackageClubInput {
        def: tdef,
        authored: &[],
        anonymous: None,
    };
    let (mut team, players, staff) = build_club_with_identity(
        &input,
        standards,
        country_codes,
        opening_year,
        names_def,
        rng,
    );
    restamp_opening_wage_envelopes(&mut team, &players, &staff);
    (team, players, staff)
}

/// The club with a full generated squad. The players authored for it are not in it yet, but nobody
/// generated has the surname of one of them.
fn build_club_with_identity(
    input: &PackageClubInput<'_>,
    standards: &ClubStandards<'_>,
    country_codes: &[String],
    opening_year: u32,
    names_def: &NamesDefinition,
    rng: &mut impl rand::Rng,
) -> (domain::team::Team, Vec<Player>, Vec<Staff>) {
    let mut team = build_team_with_identity(input.def, input.anonymous.as_ref(), rng);
    let roll = PlayerRoll::for_club(team.reputation, standards);
    let (mut players, staff) = draw_squad_and_staff(
        &team,
        country_codes,
        opening_year,
        names_def,
        roll,
        generation::names::authored_surnames(input.authored),
        rng,
    );
    let slot = senior_slot_for(&Position::Goalkeeper);
    if let Some(keeper) = players.get_mut(slot) {
        generation::put_keeper_in_his_prime(keeper, slot, opening_year, roll, names_def);
    }
    normalize_generated_team(
        &mut team,
        &mut players,
        opening_year as i32,
        &HashSet::new(),
    );
    (team, players, staff)
}

fn draw_squad_and_staff(
    team: &Team,
    country_codes: &[String],
    opening_year: u32,
    names_def: &NamesDefinition,
    roll: PlayerRoll,
    mut surnames: HashSet<String>,
    rng: &mut impl rand::Rng,
) -> (Vec<Player>, Vec<Staff>) {
    let mut team_players = Vec::with_capacity(GENERATED_CLUB_PLAYERS);
    for slot in 0..SQUAD_SLOTS {
        let nationality = pick_nationality_from_def(&team.country, country_codes, rng);
        let mut player = generate_random_player_from_def(
            &team.id,
            slot,
            &nationality,
            opening_year,
            roll,
            names_def,
            rng,
        );
        generation::names::tell_apart(&mut player, &mut surnames, names_def, rng);
        if rng.random_range(0..100) < 12 {
            player.transfer_listed = true;
        } else if rng.random_range(0..100) < 8 {
            player.loan_listed = true;
        }
        team_players.push(player);
    }

    let mut team_staff = Vec::with_capacity(4);
    for role in StaffRole::ALL {
        let nationality = pick_nationality_from_def(&team.country, country_codes, rng);
        team_staff.push(generate_random_staff_from_def(
            &team.id,
            role,
            &nationality,
            opening_year,
            names_def,
            rng,
            team.reputation,
        ));
    }

    // An academy keeper on top of the two senior ones. The opening academy
    // never takes a keeper from the senior squad — that would leave the club
    // below the squad floor — so without this one a club's academy could never
    // replace a keeper. Added before the club's money is stamped, so its
    // wage budget is set with him in the squad.
    let nationality = pick_nationality_from_def(&team.country, country_codes, rng);
    let youth_keeper_slot = youth_slots_for_target(Some(Position::Goalkeeper))[0];
    let mut academy_keeper = generate_random_player_from_def(
        &team.id,
        youth_keeper_slot,
        &nationality,
        opening_year,
        roll,
        names_def,
        rng,
    );
    generation::names::tell_apart(&mut academy_keeper, &mut surnames, names_def, rng);
    academy_keeper.squad_role = domain::player::SquadRole::Youth;
    academy_keeper.jersey_number = crate::roster::jersey_among(
        team_players
            .iter()
            .filter_map(|player| player.jersey_number),
        None,
    );
    team_players.push(academy_keeper);

    (team_players, team_staff)
}

/// The free agents a generated world opens with: [`OPENING_FREE_AGENTS_PER_CLUB`]
/// for each of `club_count` clubs, senior-aged, drawn from `rng` so a seeded
/// world opens with the same pool.
fn generate_opening_free_agents(
    club_count: usize,
    country_codes: &[String],
    opening_year: u32,
    names_def: &NamesDefinition,
    rng: &mut impl rand::Rng,
) -> Vec<Player> {
    let mut free_agents = Vec::new();
    for (group, per_club) in OPENING_FREE_AGENTS_PER_CLUB {
        for _ in 0..club_count * per_club {
            let nationality = &country_codes[rng.random_range(0..country_codes.len())];
            let player = generate_random_player_from_def(
                "",
                senior_slot_for(&group),
                nationality,
                opening_year,
                PlayerRoll::for_unattached(),
                names_def,
                rng,
            );
            let mut agent = as_free_agent(player);
            agent.jersey_number = None;
            free_agents.push(agent);
        }
    }
    free_agents
}

/// Drop generated backfill players — the ones no authored player displaced —
/// until the squad is down to `target`, so a club that already defines a full
/// squad opens with exactly the players its author wrote instead of being padded
/// out to the generated squad size (#349).
///
/// Never drops an authored player, and never takes a position group below its
/// [`MIN_PLAYERS_PER_GROUP`] floor: an author who writes 28 outfield players and
/// no goalkeeper still gets goalkeepers rather than an unplayable club. When
/// every remaining backfill player is holding up a floor the squad simply stays
/// above `target`.
///
/// Removal order is the group furthest above its floor first, and within a group
/// the least valuable backfill first — seniors before youth-aged prospects, so a
/// squad that still needs backfill keeps the players
/// [`seed_opening_youth_academy`] draws its opening academy from.
///
/// Note the deliberate consequence for a club whose authored squad is already
/// full and entirely senior: no backfill survives, so
/// [`seed_opening_youth_academy`] finds no youth-aged players and the club opens
/// without an academy. That is the authored squad winning, which is what #349
/// asks for — packages seed an academy by authoring `youth: true` players (the
/// world editor's Youth section) rather than by having one generated for them.
fn trim_backfill_players(
    players: &mut Vec<Player>,
    placed: &[bool],
    authored_count: usize,
    opening_year: i32,
) {
    let target = authored_count.max(SQUAD_SLOTS);
    if players.len() <= target {
        return;
    }

    let removable: Vec<usize> = (0..players.len())
        .filter(|index| !placed.get(*index).copied().unwrap_or(false))
        .collect();

    let mut doomed = vec![false; players.len()];
    let mut to_drop = players.len() - target;

    while to_drop > 0 {
        // Recount survivors each pass so the floors are honoured as we go.
        let mut counts = [0usize; MIN_PLAYERS_PER_GROUP.len()];
        for (index, player) in players.iter().enumerate() {
            if !doomed[index] {
                counts[crate::squad_floor::group_index(&player.position)] += 1;
            }
        }

        let pick = removable
            .iter()
            .copied()
            .filter(|index| !doomed[*index])
            .filter_map(|index| {
                let group = players[index].position.to_group_position();
                let surviving = counts[crate::squad_floor::group_index(&group)];
                let surplus = surviving.checked_sub(crate::squad_floor::group_floor(&group))?;
                (surplus > 0).then_some((index, surplus))
            })
            .max_by_key(|(index, surplus)| {
                (
                    *surplus,
                    !is_opening_youth_candidate(&players[*index], opening_year),
                    std::cmp::Reverse(players[*index].ovr),
                )
            });

        let Some((index, _)) = pick else {
            // Every remaining backfill player is propping up a group floor.
            break;
        };

        doomed[index] = true;
        to_drop -= 1;
    }

    let mut survives = doomed.into_iter().map(|dropped| !dropped);
    players.retain(|_| survives.next().unwrap_or(true));
}

/// Build a club for a world package: start from a generated squad, then swap
/// each hand-authored player in over a generated one of the same position (so
/// squad balance is kept), appending if the position is already full. Generated
/// players left over are then trimmed back by [`trim_backfill_players`] — the
/// generated squad is a backfill, not a floor to pad the authored squad on top of.
fn build_package_club(
    input: &PackageClubInput<'_>,
    standards: &ClubStandards<'_>,
    country_codes: &[String],
    opening_year: u32,
    names_def: &NamesDefinition,
    rng: &mut impl rand::Rng,
) -> (domain::team::Team, Vec<Player>, Vec<Staff>) {
    let authored = input.authored;
    let (mut team, mut players, staff) = build_club_with_identity(
        input,
        standards,
        country_codes,
        opening_year,
        names_def,
        rng,
    );
    if authored.is_empty() {
        return (team, players, staff);
    }

    let mut placed = vec![false; players.len()];
    let mut authored_ids = HashSet::new();
    let mut authored_shirt_ids = HashSet::new();
    for def in authored {
        let mut authored_player =
            generate_player_from_def(def, &team.id, opening_year, names_def, rng);
        generation::names::tell_unnamed_apart(
            &mut authored_player,
            def,
            &players,
            authored,
            names_def,
            rng,
        );
        if authored_player::authors_a_contract(def) {
            authored_ids.insert(authored_player.id.clone());
        }
        authored_shirt_ids.insert(authored_player.id.clone());
        let group = authored_player.position.to_group_position();
        let slot = players
            .iter()
            .enumerate()
            .find(|(index, player)| !placed[*index] && player.position.to_group_position() == group)
            .map(|(index, _)| index);
        match slot {
            Some(index) => {
                // The authored player takes the slot and the shirt the generated player there
                // wore, so a club's authored squad keeps the numbers its backfill had (#1450).
                let shirt = players[index].jersey_number.or_else(|| {
                    crate::roster::jersey_among(
                        players.iter().filter_map(|player| player.jersey_number),
                        None,
                    )
                });
                players[index] = authored_player;
                players[index].jersey_number = shirt;
                placed[index] = true;
            }
            None => {
                // Numbered after trimming: the backfill players still hold numbers that the
                // trim releases, and numbering now could leave an appended player with none
                // (#1450).
                players.push(authored_player);
                placed.push(true);
            }
        }
    }

    trim_backfill_players(&mut players, &placed, authored.len(), opening_year as i32);

    // Every authored player still without a shirt takes the lowest number the final squad
    // leaves free, so a squad at the 99-number limit is numbered only once the trim has
    // released what the backfill no longer needs.
    let mut numbered: HashSet<u8> = players
        .iter()
        .filter_map(|player| player.jersey_number)
        .collect();
    for player in &mut players {
        if player.jersey_number.is_none()
            && authored_shirt_ids.contains(&player.id)
            && let Some(number) = crate::roster::jersey_among(numbered.iter().copied(), None)
        {
            player.jersey_number = Some(number);
            numbered.insert(number);
        }
    }

    // The authored players are named so the contract cap, which runs again here on the final
    // squad, leaves their deals alone.
    normalize_generated_team(&mut team, &mut players, opening_year as i32, &authored_ids);
    (team, players, staff)
}

/// Human-readable name for the built-in confederations, falling back to the id.
pub(super) fn builtin_region_name(id: &str) -> String {
    match id {
        "europe" => "Europe",
        "south-america" => "South America",
        "north-america" => "North America",
        "central-america" => "Central America",
        "africa" => "Africa",
        "asia" => "Asia",
        "oceania" => "Oceania",
        other => other,
    }
    .to_string()
}

/// Build the region list for a package: one region per confederation, with each
/// club's country assigned to its confederation (package-defined first,
/// otherwise the built-in catalog).
fn regions_from_package<'a>(
    package: &'a package::WorldPackage,
    club_nations: impl Iterator<Item = &'a str>,
) -> Vec<WorldRegionDefinition> {
    use std::collections::{BTreeMap, BTreeSet, HashMap};

    let mut region_names: BTreeMap<String, String> = BTreeMap::new();
    let mut region_countries: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for confederation in &package.confederations {
        region_names.insert(confederation.id.clone(), confederation.name.clone());
        region_countries
            .entry(confederation.id.clone())
            .or_default();
    }

    let country_region: HashMap<&str, &str> = package
        .countries
        .iter()
        .filter(|country| !country.confederation.is_empty())
        .map(|country| (country.id.as_str(), country.confederation.as_str()))
        .collect();

    // Declared countries remain part of the world even when they have no club.
    // Carry them in the existing region catalog so export/load retains them.
    for code in package
        .countries
        .iter()
        .map(|country| country.id.as_str())
        .chain(club_nations)
    {
        let region = country_region
            .get(code)
            .copied()
            .unwrap_or_else(|| crate::nations::region_for_code(code));
        region_names
            .entry(region.to_string())
            .or_insert_with(|| builtin_region_name(region));
        region_countries
            .entry(region.to_string())
            .or_default()
            .insert(code.to_string());
    }

    region_countries
        .into_iter()
        .map(|(id, codes)| WorldRegionDefinition {
            name: region_names.get(&id).cloned().unwrap_or_else(|| id.clone()),
            id,
            country_codes: codes.into_iter().collect(),
        })
        .collect()
}

/// What competition selectors would see in the world [`build_world_data_from_package`] makes of
/// `package`, without making it: one club per authored team, in the football nation the builder
/// gives it, ranked by the middle of its reputation range (the authored basis a package is validated
/// and resolved on), and the same regions. Meaningful for a package that declares competitions: with
/// none, the builder pads and invents clubs that this does not.
///
/// A club with no id is an anonymous entrant: the builder gives it the same stable placeholder this
/// projection does (and its mid-range reputation), so ranked selectors land on the same club in
/// either path. The connected field marks the placeholder anonymous, so an explicit participant
/// list still cannot name it; the id is a build decision, not an author's (#1312).
pub(super) fn competition_field_of_package(package: &package::WorldPackage) -> CompetitionField {
    let authored_ids: HashSet<&str> = package.teams.iter().map(|team| team.id.as_str()).collect();
    let nations: Vec<String> = package
        .teams
        .iter()
        .map(|team| club_nation(&team.country))
        .collect();
    let clubs = package
        .teams
        .iter()
        .enumerate()
        .map(|(index, team)| {
            let [min, max] = reputation_range_of(team);
            let anonymous = team.id.is_empty();
            let id = if anonymous {
                anonymous_club_id(&authored_ids, index)
            } else {
                team.id.clone()
            };
            competition_def::FieldClub {
                id,
                nation: nations[index].clone(),
                reputation: min.midpoint(max),
                anonymous,
            }
        })
        .collect();
    let regions = regions_from_package(package, nations.iter().map(String::as_str));
    CompetitionField::new(clubs, regions)
}

/// The stable id a club declared without one is given, by its position in the package. The
/// builder and the validation projection both use this id, so an id-less club ranks the same in
/// either (#1312). The suffix keeps it from colliding with an authored id.
pub(super) fn anonymous_club_id(authored_ids: &HashSet<&str>, index: usize) -> String {
    let mut id = format!("club-without-id-{index}");
    while authored_ids.contains(id.as_str()) {
        id.push('_');
    }
    id
}

/// The football nation the builder gives a club declared in `country`: `Team::new` normalises the
/// country through `domain::identity`, and the competition resolver reads that, falling back to the
/// country as written when it normalises to nothing. One decision, the domain's, not a second one.
fn club_nation(country: &str) -> String {
    let nation = domain::identity::normalize_football_nation_code(country);
    if nation.is_empty() {
        country.to_string()
    } else {
        nation
    }
}

/// Generate procedural filler club definitions for a given country code. Used
/// to pad thin packages that have only one authored team. Matches the country's
/// `NationGen` from the standard set when available; falls back to generic names.
fn filler_club_defs(
    country: &str,
    count: usize,
    sources: &definitions::DefinitionSources,
    rng: &mut impl rand::Rng,
) -> Vec<definitions::TeamDef> {
    // From `sources`, not the embedded default: a player who redefined a
    // nation's cities should see those cities in the clubs that pad a thin
    // package from that country too, not only in a fully generated world.
    let standard = clubs::WorldGenConfig::standard_from(sources);
    let known = standard.nations.iter().any(|n| n.code == country);
    let nation = standard
        .nations
        .iter()
        .find(|n| n.code == country)
        .map(|n| clubs::NationGen {
            tiers: 1,
            ..n.clone()
        }) // force single-division
        .unwrap_or_else(|| clubs::NationGen {
            code: "??".to_string(),
            style: clubs::NamingStyle::Generic,
            tiers: 1,
            strength: 3,
            cities: standard.generic_cities.clone(),
        });
    let config = clubs::WorldGenConfig {
        clubs_per_division: count,
        nations: vec![nation],
        color_palette: standard.color_palette.clone(),
        generic_cities: standard.generic_cities.clone(),
        opening_year: None,
    };
    let mut defs = clubs::generate_club_defs(&config, rng);
    // When the authored team's country isn't a generation nation, the generator
    // uses code "??" as a placeholder. Patch all generated defs to carry the
    // real country so filler clubs don't appear foreign in region lookups.
    if !known {
        for def in &mut defs {
            def.country = country.to_string();
        }
    }
    defs
}

/// How many times each pair may meet in that league: once or twice. Any other number is ignored.
pub const FALLBACK_LEAGUE_LEGS: [u8; 2] = [1, 2];

/// Synthesise the fallback league played over `team_ids` when a database package
/// declares teams but no competitions. Author overrides (`cfg`) tune the name,
/// legs, and scope; each falls back to the built-in default when unset.
fn build_fallback_competition(
    cfg: Option<&package::FallbackLeagueConfig>,
    team_ids: Vec<String>,
) -> CompetitionDefinition {
    let custom_name = cfg.and_then(|c| c.name.clone()).filter(|n| !n.is_empty());
    let legs = cfg
        .and_then(|c| c.legs)
        .filter(|legs| FALLBACK_LEAGUE_LEGS.contains(legs))
        .unwrap_or(2);
    let scope = cfg
        .and_then(|c| c.scope.clone())
        .unwrap_or(CompetitionScope::Domestic);

    CompetitionDefinition {
        id: "ofm-fallback-league".to_string(),
        // A custom name is used verbatim; otherwise keep the localized default
        // name (driven by name_key, with `name` as the raw fallback).
        name: custom_name
            .clone()
            .unwrap_or_else(|| "Default League".to_string()),
        r#type: domain::league::CompetitionType::League,
        scope,
        priority: 10,
        format: FormatDef {
            kind: CompetitionFormat::LeagueTable,
            legs: Some(legs),
            group_size: None,
            qualifiers_per_group: None,
            best_third_qualifiers: None,
        },
        participants: ParticipantSpec {
            explicit: Some(team_ids),
            selector: None,
        },
        region_id: None,
        country_id: None,
        required_region_ids: Vec::new(),
        berths: Vec::new(),
        season_start_month: None,
        season_start_day: None,
        // Clear name_key when a custom name is set so the author's name isn't
        // overridden by the localized default.
        name_key: if custom_name.is_some() {
            None
        } else {
            Some("be.competition.fallbackLeagueName".to_string())
        },
        logo: None,
        calendar: None,
    }
}

/// Build a runnable [`WorldData`] from a validated world package: clubs with
/// generated squads, regions from the package's confederations/countries, and
/// the package's competitions as embedded definitions (resolved at game start).
/// Call only after [`package::load_world_package`] reports no errors.
/// Build world data from a package. `opening_year` is the year the career will
/// actually start in and always wins, because the clock is what the player
/// experiences; a package that declares `baseYear` supplies it when the caller
/// has no opinion (inspection, tooling), and failing both, the real calendar
/// year. Ages, contracts and market values are all measured from it, so this is
/// what keeps a 1962 database from generating players born in the 1990s.
pub fn build_world_data_from_package(
    package: &package::WorldPackage,
    opening_year: Option<u32>,
    sources: &definitions::DefinitionSources,
) -> WorldData {
    // A package world is saved whole once built, so its generation is never replayed and the seed
    // is not kept; `build_world_from_package_seeded` is the variant that keeps one.
    build_world_data_from_package_with_rng(
        package,
        opening_year,
        sources,
        &mut crate::seed::rng_from_u64(crate::seed::fresh_seed()),
    )
}

/// [`build_world_data_from_package`] drawing every die from `rng`, so a seeded one gives the same
/// world twice.
pub fn build_world_data_from_package_with_rng(
    package: &package::WorldPackage,
    opening_year: Option<u32>,
    sources: &definitions::DefinitionSources,
    rng: &mut impl rand::Rng,
) -> WorldData {
    #[cfg(test)]
    PACKAGE_WORLD_BUILDS.with(|count| count.set(count.get() + 1));
    let opening_year = opening_year
        .or_else(|| {
            package
                .meta
                .as_ref()
                .and_then(|meta| meta.base_year)
                // Clamp while the value is still signed. Casting first would
                // discard a negative `baseYear` entirely and fall through to the
                // contemporary default, so `baseYear: -50` opened a modern world
                // while `baseYear: 5` correctly clamped to the floor — the same
                // authoring mistake landing in two different eras.
                .map(|year| year.clamp(MIN_OPENING_YEAR as i32, MAX_OPENING_YEAR as i32) as u32)
        })
        .unwrap_or_else(default_opening_year)
        .clamp(MIN_OPENING_YEAR, MAX_OPENING_YEAR);
    let names_def = {
        // From `sources`, so a package's own pools layer on top of whatever the
        // player resolved rather than on top of the embedded copy — the same
        // definitions the rest of generation is using.
        let mut merged = definitions::names_definition(sources);
        if let Some(pkg_names) = &package.names {
            for (key, pool) in &pkg_names.pools {
                if pool.is_usable() {
                    merged.pools.insert(key.clone(), pool.clone());
                }
            }
        }
        merged
    };
    // The catalog distribution plus whatever countries this package declares.
    // A package exists to describe a world the catalog does not contain, so its
    // own countries have to be drawable — otherwise a club in one of them is
    // squadded entirely from elsewhere, and the country it declared is a label
    // no player ever carries.
    let country_codes = generation::names::nationality_distribution_including(
        package.countries.iter().map(|country| country.id.as_str()),
    );

    // Group hand-authored players and staff by the club they belong to.
    let mut authored_by_club: std::collections::HashMap<&str, Vec<&package::PlayerDef>> =
        std::collections::HashMap::new();
    for player in &package.players {
        if !player.club.is_empty() {
            authored_by_club
                .entry(player.club.as_str())
                .or_default()
                .push(player);
        }
    }
    let mut authored_staff_by_club: std::collections::HashMap<&str, Vec<&package::StaffDef>> =
        std::collections::HashMap::new();
    for s in &package.staff {
        authored_staff_by_club
            .entry(s.club.as_str())
            .or_default()
            .push(s);
    }
    const NO_AUTHORED: &[&package::PlayerDef] = &[];
    const NO_AUTHORED_STAFF: &[&package::StaffDef] = &[];

    let mut teams = Vec::new();
    let mut players = Vec::new();
    let mut staff = Vec::new();
    let mut anonymous_club_ids = HashSet::new();
    let authored_ids: HashSet<&str> = package.teams.iter().map(|team| team.id.as_str()).collect();
    let reputations = reputation_scale_of(&package.teams);
    let divisions = division_spreads_of(&package.teams, &division_places_of_package(package));
    for (index, tdef) in package.teams.iter().enumerate() {
        let anonymous = if tdef.id.is_empty() {
            let [min, max] = reputation_range_of(tdef);
            Some(AnonymousClub {
                id: anonymous_club_id(&authored_ids, index),
                reputation: min.midpoint(max),
            })
        } else {
            None
        };
        if let Some(club) = &anonymous {
            anonymous_club_ids.insert(club.id.clone());
        }
        let authored = authored_by_club
            .get(tdef.id.as_str())
            .map(Vec::as_slice)
            .unwrap_or(NO_AUTHORED);
        let authored_staff = authored_staff_by_club
            .get(tdef.id.as_str())
            .map(Vec::as_slice)
            .unwrap_or(NO_AUTHORED_STAFF);
        let (mut team, team_players, mut team_staff) = build_package_club(
            &PackageClubInput {
                def: tdef,
                authored,
                anonymous,
            },
            &ClubStandards {
                reputations: &reputations,
                division: divisions[index],
            },
            &country_codes,
            opening_year,
            &names_def,
            &mut *rng,
        );
        // Replace auto-generated staff with authored versions, consuming each slot
        // at most once so multiple authored staff of the same role all survive.
        let mut replaced_staff_slots = vec![false; team_staff.len()];
        for sdef in authored_staff {
            let authored_member = generation::staff::generate_staff_from_authored_def(
                sdef,
                Some(&team.id),
                opening_year,
                &names_def,
                &mut *rng,
                team.reputation,
            );
            // Only the original auto-generated slots are replacement candidates;
            // already-placed authored staff (appended below) are never overwritten.
            let slot = team_staff
                .iter()
                .take(replaced_staff_slots.len())
                .enumerate()
                .find(|(idx, s)| !replaced_staff_slots[*idx] && s.role == authored_member.role)
                .map(|(idx, _)| idx);
            if let Some(pos) = slot {
                team_staff[pos] = authored_member;
                replaced_staff_slots[pos] = true;
            } else {
                team_staff.push(authored_member);
            }
        }
        restamp_opening_wage_envelopes(&mut team, &team_players, &team_staff);
        teams.push(team);
        players.extend(team_players);
        staff.extend(team_staff);
    }
    // An authored player with no club is a free agent: the package format says so ("empty /
    // omitted = unattached"), and they used to be dropped without a word. Generated against a
    // placeholder club and then unattached, like every other free agent.
    for pdef in package.players.iter().filter(|p| p.club.is_empty()) {
        let agent = generation::generate_player_from_def(pdef, "", opening_year, &names_def, rng);
        players.push(as_free_agent(agent));
    }
    // Unattached authored staff (no club) go directly into the staff list.
    for sdef in package.staff.iter().filter(|s| s.club.is_empty()) {
        staff.push(generation::staff::generate_staff_from_authored_def(
            sdef,
            None,
            opening_year,
            &names_def,
            &mut *rng,
            UNATTACHED_STAFF_REPUTATION,
        ));
    }

    let mut build_notices: Vec<String> = Vec::new();

    // Thin-package fill: exactly 1 authored team + no competitions → generate
    // THIN_PACKAGE_MIN_TEAMS-1 procedural opponents so the auto-fallback league
    // below can form a playable season. Gated on no competitions so a 1-team
    // package that defines its own competition doesn't get unexpected fillers.
    const THIN_PACKAGE_MIN_TEAMS: usize = 8; // double round-robin → 14 matchdays
    if package.competitions.is_empty() && teams.len() == 1 {
        build_notices.push("be.error.notice.fallbackTeamsFilled".to_string());
        let country = teams[0].country.clone();
        for def in &filler_club_defs(&country, THIN_PACKAGE_MIN_TEAMS - 1, sources, &mut *rng) {
            let (team, team_players, team_staff) = build_club(
                def,
                &ClubStandards::undivided(&reputations),
                &country_codes,
                opening_year,
                &names_def,
                &mut *rng,
            );
            teams.push(team);
            players.extend(team_players);
            staff.extend(team_staff);
        }
    }

    let regions = regions_from_package(package, teams.iter().map(team_local_nationality));

    // A generated fallback lists its entrants by id. An id-less club's placeholder is not an
    // authored id, and the anonymous set keeps it unnameable, so leaving it in would make the
    // exported definition fail its own embedded validation on reload. Valid packages have ids;
    // an invalid package's anonymous clubs simply sit outside the fallback (#1312).
    let fallback_entrants: Vec<String> = teams
        .iter()
        .filter(|team| !anonymous_club_ids.contains(&team.id))
        .map(|team| team.id.clone())
        .collect();

    let competition_definitions = if !package.competitions.is_empty() {
        Some(CompetitionDefinitionFile {
            format_version: SUPPORTED_DEFINITION_FORMAT_VERSION,
            competitions: package.competitions.clone(),
        })
    } else if fallback_entrants.len() >= 2 {
        // Auto-fallback: synthesise a single-division league over all authored teams.
        // A `package_type: "database"` package without any competition defs is
        // probably a work-in-progress; generate a playable default so the game
        // can still start. The notice key is collected on WorldData.build_notices
        // for the frontend to surface; it is not persisted to the save.
        build_notices.push("be.error.notice.fallbackLeagueGenerated".to_string());
        let cfg = package
            .meta
            .as_ref()
            .and_then(|m| m.fallback_league.as_ref());
        let fallback = build_fallback_competition(cfg, fallback_entrants);
        Some(CompetitionDefinitionFile {
            format_version: SUPPORTED_DEFINITION_FORMAT_VERSION,
            competitions: vec![fallback],
        })
    } else {
        None
    };

    let meta = package.meta.clone().unwrap_or_default();
    let mut world = WorldData {
        name: if meta.name.is_empty() {
            "Imported World".to_string()
        } else {
            meta.name.clone()
        },
        description: meta.description.clone(),
        teams,
        players,
        staff,
        competition_definitions,
        regions,
        default_followed_regions: meta.default_followed_regions.clone(),
        default_followed_competitions: meta.default_followed_competitions.clone(),
        extra_translations: package.extra_translations.clone(),
        build_notices,
        anonymous_club_ids,
        ..WorldData::default()
    };
    if let Some(base_year) = meta.base_year {
        world.metadata.base_year = Some(base_year);
    }
    world
}

/// Generate a world from an explicit generation config (entropy-seeded). The
/// shipped game uses [`WorldGenConfig::standard`]; tests use a smaller config
/// for speed.
pub fn generate_world_with(
    config: &clubs::WorldGenConfig,
    sources: &definitions::DefinitionSources,
) -> (Vec<domain::team::Team>, Vec<Player>, Vec<Staff>) {
    generate_world_with_rng(
        crate::seed::rng_from_u64(crate::seed::fresh_seed()),
        config,
        sources,
    )
}

/// Generate a world deterministically from `seed`. The same seed always
/// produces an identical world. Intended for reproducible tests/scenarios.
pub fn generate_world_seeded(
    seed: u64,
    sources: &definitions::DefinitionSources,
) -> (Vec<domain::team::Team>, Vec<Player>, Vec<Staff>) {
    generate_world_seeded_in(seed, None, sources)
}

/// [`generate_world_seeded`] for a named opening year. With `None` the world opens in the real
/// calendar year, so ages and contract dates move every 1 January; a test that pins what a seed
/// generates names the year.
pub fn generate_world_seeded_in(
    seed: u64,
    opening_year: Option<u32>,
    sources: &definitions::DefinitionSources,
) -> (Vec<domain::team::Team>, Vec<Player>, Vec<Staff>) {
    use rand::SeedableRng;
    let mut config = clubs::WorldGenConfig::standard_from(sources);
    config.opening_year = opening_year.or(config.opening_year);
    generate_world_with_rng(rand::rngs::StdRng::seed_from_u64(seed), &config, sources)
}

/// Core world generation from an explicit rng and config.
fn generate_world_with_rng(
    mut rng: impl rand::Rng,
    config: &clubs::WorldGenConfig,
    sources: &definitions::DefinitionSources,
) -> (Vec<domain::team::Team>, Vec<Player>, Vec<Staff>) {
    // A procedurally generated world is contemporary, so unless the config names
    // a year it opens in the real calendar year rather than one baked in at
    // build time.
    let opening_year = config
        .opening_year
        .map_or_else(default_opening_year, |year| {
            year.clamp(MIN_OPENING_YEAR, MAX_OPENING_YEAR)
        });
    let mut teams_out = Vec::new();
    let mut players = Vec::new();
    let mut staff = Vec::new();

    // Name pools: a player's override if there is one, else the shipped file.
    let names_def = definitions::names_definition(sources);

    // Clubs are always generated from `config`, which is itself built from the
    // nations definition. A curated club list is hand-authored content and
    // belongs in a `.ofm` package: as a definition file it *replaced*
    // procedural generation outright, so shipping one would silently cut a
    // ~440-club world down to whatever the file happened to hold.
    let team_defs: Vec<TeamDef> = clubs::generate_club_defs(config, &mut rng);

    let country_codes = generation::names::nationality_distribution();

    let reputations = reputation_scale_of(&team_defs);
    let divisions = division_spreads_of(&team_defs, &clubs::division_places(&team_defs));
    for (tdef, division) in team_defs.iter().zip(divisions) {
        let (team, team_players, team_staff) = build_club(
            tdef,
            &ClubStandards {
                reputations: &reputations,
                division,
            },
            country_codes,
            opening_year,
            &names_def,
            &mut rng,
        );
        players.extend(team_players);
        staff.extend(team_staff);
        teams_out.push(team);
    }

    players.extend(generate_opening_free_agents(
        team_defs.len(),
        country_codes,
        opening_year,
        &names_def,
        &mut rng,
    ));

    // The staff market a world opens with: its size per role, as every later top-up (the standing
    // market's).
    staff_market::top_up_market_with_names(
        &mut staff,
        &teams_out,
        opening_year,
        &mut rng,
        &names_def,
        country_codes,
    );

    info!(
        "[generator] world generated: {} teams, {} players, {} staff",
        teams_out.len(),
        players.len(),
        staff.len()
    );
    (teams_out, players, staff)
}

#[cfg(test)]
mod tests {
    use super::*;
    mod divisions;
    mod identity;
    use crate::clock::GameClock;
    use crate::game::Game;

    /// Opening year for tests that need *an* era, not a specific one.
    const TEST_OPENING_YEAR: u32 = 2026;

    /// The season the motivating historical world models.
    const HISTORICAL_OPENING_YEAR: u32 = 1962;

    use domain::manager::Manager;
    use domain::player::{Position, SquadRole};
    use domain::staff::{Staff, StaffAttributes, StaffRole};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    /// Given one seed and two configs that name different opening years,
    /// When a world is generated from each,
    /// Then every contract end moves by exactly the years between them —
    ///      so the named year, not the wall clock, dates the world, and a world
    ///      built for a clock in 2033 is not one whose contracts all expired.
    #[test]
    fn a_world_generated_for_a_named_year_is_dated_for_that_year() {
        let sources = definitions::DefinitionSources::embedded_only();
        let contract_ends = |year: u32| {
            let mut config = clubs::WorldGenConfig::compact();
            config.opening_year = Some(year);
            let (_, players, _) =
                generate_world_with_rng(rand::rngs::StdRng::seed_from_u64(1), &config, &sources);
            players
                .iter()
                .filter_map(|player| player.contract_end().map(str::to_owned))
                .collect::<Vec<_>>()
        };

        let in_2033 = contract_ends(2033);
        let in_2040 = contract_ends(2040);

        assert!(!in_2033.is_empty());
        let shifted: Vec<String> = in_2033
            .iter()
            .map(|end| format!("{}{}", end[..4].parse::<u32>().unwrap() + 7, &end[4..]))
            .collect();
        assert_eq!(shifted, in_2040);
    }

    // -- authored squad backfill trimming (#349) ----------------------------

    fn test_team_def() -> TeamDef {
        serde_json::from_value(serde_json::json!({
            "id": "fc-test",
            "name": "FC Test",
            "shortName": "TST",
            "city": "Testville",
            "country": "ENG",
            "colors": { "primary": "#ff0000", "secondary": "#ffffff" }
        }))
        .expect("team def should deserialize")
    }

    /// Given clubs whose style and kit are written as the game's own, and one written otherwise
    /// When they are built
    /// Then the game's own are used, and the other club is balanced in a plain shirt.
    #[test]
    fn a_style_or_kit_the_game_does_not_know_builds_the_default_club() {
        use domain::team::{KitPattern, PlayStyle};
        for (style, kit, expected) in [
            (
                "HighPress",
                "Hoops",
                (PlayStyle::HighPress, KitPattern::Hoops),
            ),
            (
                "Pressing",
                "hoops",
                (PlayStyle::Balanced, KitPattern::Solid),
            ),
        ] {
            let mut tdef = test_team_def();
            tdef.play_style = style.to_string();
            tdef.kit_pattern = Some(kit.to_string());

            let team = build_team(&tdef, &mut StdRng::seed_from_u64(7));

            assert_eq!((team.play_style, team.kit_pattern), expected);
        }
    }

    /// A club whose reputation is pinned to a single value — one rating typed into
    /// both the min and max boxes in the world editor, or a bulk import mapping a
    /// single club rating onto both bounds — must still build. `[640, 640]` reached
    /// `rng.random_range(640..640)`, an empty range, which `rand` asserts on; the
    /// panic unwound inside an async Tauri command, so no IPC response was ever
    /// sent and world creation hung forever rather than reporting an error (#441).
    #[test]
    fn a_club_pinned_to_one_value_still_builds() {
        let mut rng = StdRng::seed_from_u64(7);
        let mut tdef = test_team_def();
        tdef.reputation_range = Some([640, 640]);
        tdef.finance_range = Some([1_000_000, 1_000_000]);

        let team = build_team(&tdef, &mut rng);

        assert_eq!(team.reputation, 640);
        assert_eq!(team.finance, 1_000_000);
    }

    /// `..=` alone does not close the panic class — `rand` treats `900..=300` as
    /// empty and asserts on it exactly as it did on `640..640`. Package validation
    /// rejects a reversed range, but `build_team` also serves the procedural
    /// generator and `default_teams` definition files, which nothing validates, so
    /// the ordering has to happen here rather than be assumed of the caller.
    #[test]
    fn a_club_with_reversed_bounds_builds_instead_of_panicking() {
        let mut rng = StdRng::seed_from_u64(13);
        let mut tdef = test_team_def();
        tdef.reputation_range = Some([900, 300]);
        tdef.finance_range = Some([9_000_000, 1_000_000]);

        let team = build_team(&tdef, &mut rng);

        assert!((300..=900).contains(&team.reputation));
        assert!((1_000_000..=9_000_000).contains(&team.finance));
    }

    /// The upper bound must be reachable, not just non-panicking: a two-value range
    /// has to be able to produce both values, or every such club silently pins to
    /// the minimum.
    #[test]
    fn team_ranges_can_reach_their_upper_bound() {
        let mut rng = StdRng::seed_from_u64(11);
        let mut tdef = test_team_def();
        // Two-value ranges, so "drew the top" cannot be confused with "drew
        // somewhere in the middle". Both fields changed, so both are asserted.
        tdef.reputation_range = Some([500, 501]);
        tdef.finance_range = Some([1_000_000, 1_000_001]);

        let (saw_top_reputation, saw_top_finance) =
            (0..64).fold((false, false), |(reputation, finance), _| {
                let team = build_team(&tdef, &mut rng);
                (
                    reputation || team.reputation == 501,
                    finance || team.finance == 1_000_001,
                )
            });

        assert!(
            saw_top_reputation,
            "501 should be reachable from the reputation range [500, 501]"
        );
        assert!(
            saw_top_finance,
            "1000001 should be reachable from the finance range [1000000, 1000001]"
        );
    }

    /// A senior authored player at `position`, tagged so tests can tell authored
    /// players apart from generated backfill via `match_name`.
    fn authored_player(index: usize, position: Position) -> package::PlayerDef {
        let mut def: package::PlayerDef =
            serde_json::from_str("{}").expect("PlayerDef should default");
        def.id = format!("authored-{index}");
        def.first_name = "Test".to_string();
        def.last_name = format!("Authored{index}");
        def.club = "fc-test".to_string();
        def.nationality = "ENG".to_string();
        def.position = position;
        def.date_of_birth = Some("1998-01-01".to_string());
        def.overall = Some(70);
        def
    }

    /// An authored squad with the given per-group counts, all senior.
    fn authored_squad(gk: usize, def: usize, mid: usize, fwd: usize) -> Vec<package::PlayerDef> {
        let groups = [
            (Position::Goalkeeper, gk),
            (Position::Defender, def),
            (Position::Midfielder, mid),
            (Position::Forward, fwd),
        ];
        let mut squad = Vec::new();
        for (position, count) in groups {
            for _ in 0..count {
                squad.push(authored_player(squad.len(), position.clone()));
            }
        }
        squad
    }

    fn build_test_package_club(authored: &[package::PlayerDef]) -> Vec<Player> {
        build_test_package_club_in_year(authored, TEST_OPENING_YEAR)
    }

    fn opening_club(rng: &mut StdRng) -> (Vec<Player>, Vec<Staff>) {
        let def = test_team_def();
        let (_, players, staff) = build_club(
            &def,
            &ClubStandards::undivided(&reputation_scale_of(std::slice::from_ref(&def))),
            generation::names::nationality_distribution(),
            TEST_OPENING_YEAR,
            default_names_definition(),
            rng,
        );
        (players, staff)
    }

    fn ordinary_club(rng: &mut StdRng) -> (Vec<Player>, Vec<Staff>) {
        let def = test_team_def();
        let scale = reputation_scale_of(std::slice::from_ref(&def));
        let mut team = build_team(&def, rng);
        let (mut players, staff) = draw_squad_and_staff(
            &team,
            generation::names::nationality_distribution(),
            TEST_OPENING_YEAR,
            default_names_definition(),
            PlayerRoll::for_club(team.reputation, &ClubStandards::undivided(&scale)),
            HashSet::new(),
            rng,
        );
        normalize_generated_team(
            &mut team,
            &mut players,
            TEST_OPENING_YEAR as i32,
            &HashSet::new(),
        );
        (players, staff)
    }

    fn age_in_opening_year(player: &Player) -> u32 {
        TEST_OPENING_YEAR - player.date_of_birth[..4].parse::<u32>().unwrap()
    }

    /// Given clubs of different strengths, When their squads are drawn,
    /// Then their first keepers turn 26 to 30 that year and their reserves turn 17 to 21.
    #[test]
    fn a_club_opens_with_a_keeper_in_his_prime_and_a_young_reserve() {
        for seed in 0..40 {
            let (players, _) = opening_club(&mut StdRng::seed_from_u64(seed));
            for (keeper, ages) in [(&players[0], 26..=30), (&players[1], 17..=21)] {
                assert_eq!(keeper.position, Position::Goalkeeper);
                assert_eq!(keeper.squad_role, SquadRole::Senior);
                let age = age_in_opening_year(keeper);
                assert!(ages.contains(&age), "seed {seed}, age {age}");
            }
        }
    }

    /// Given many clubs, When both senior keepers are rated,
    /// Then the first keeper is better on average.
    #[test]
    fn the_first_keeper_is_better_than_his_reserve_on_average() {
        let (mut first, mut reserve) = (0, 0);
        for seed in 0..100 {
            let (players, _) = opening_club(&mut StdRng::seed_from_u64(seed));
            first += u32::from(players[0].ovr);
            reserve += u32::from(players[1].ovr);
        }
        assert!(first > reserve, "{first} against {reserve}");
    }

    /// Given the same clubs and seeds, When the first keeper is drawn in his prime,
    /// Then he rates higher on average than a keeper drawn like any other senior.
    #[test]
    fn the_first_keeper_improves_on_an_ordinary_senior_draw() {
        let (mut first, mut ordinary) = (0, 0);
        for seed in 0..100 {
            let (players, _) = opening_club(&mut StdRng::seed_from_u64(seed));
            let (drawn, _) = ordinary_club(&mut StdRng::seed_from_u64(seed));
            first += u32::from(players[0].ovr);
            ordinary += u32::from(drawn[0].ovr);
        }
        assert!(first > ordinary, "{first} against {ordinary}");
    }

    /// Given a club's ordinary draws, When the first keeper is put in his prime,
    /// Then his identity, everyone else's draws, the staff and the next world draw stay the same.
    #[test]
    fn the_first_keeper_changes_no_other_draw_in_the_world() {
        use rand::Rng;

        for seed in 0..20 {
            let mut rng = StdRng::seed_from_u64(seed);
            let mut baseline = StdRng::seed_from_u64(seed);
            let (drawn, staff) = ordinary_club(&mut baseline);
            let (players, actual_staff) = opening_club(&mut rng);

            assert_eq!(rng.next_u64(), baseline.next_u64(), "seed {seed}");
            assert_eq!(
                serde_json::to_value(actual_staff).unwrap(),
                serde_json::to_value(staff).unwrap()
            );
            let (keeper, original) = (&players[0], &drawn[0]);
            assert_eq!(keeper.id, original.id);
            assert_eq!(keeper.footedness, original.footedness);
            assert_eq!(keeper.match_name, original.match_name);
            assert_eq!(keeper.full_name, original.full_name);
            assert_eq!(keeper.nationality, original.nationality);
            assert_eq!(keeper.jersey_number, original.jersey_number);
            assert_eq!(keeper.condition, original.condition);
            assert_eq!(keeper.morale, original.morale);
            assert_eq!(keeper.transfer_listed, original.transfer_listed);
            assert_eq!(keeper.loan_listed, original.loan_listed);
            assert_eq!(
                serde_json::to_value(&players[1..]).unwrap(),
                serde_json::to_value(&drawn[1..]).unwrap(),
                "seed {seed}"
            );
        }
    }

    /// Given seeded clubs, When the first keeper gets his final age and attributes,
    /// Then every keeper still has the foot picked by his permanent id.
    #[test]
    fn generated_keepers_use_their_permanent_ids_for_their_feet() {
        let mut saw_left = false;
        for seed in 0..20 {
            let (players, _) = opening_club(&mut StdRng::seed_from_u64(seed));
            for keeper in players
                .iter()
                .filter(|p| p.position == Position::Goalkeeper)
            {
                let mut legacy = keeper.clone();
                legacy.weak_foot = 0;
                legacy.footedness = domain::player::Footedness::Right;
                crate::player_identity::upgrade_player_identity(&mut legacy, None);
                saw_left |= legacy.footedness == domain::player::Footedness::Left;
                assert_eq!(keeper.footedness, legacy.footedness, "seed {seed}");
            }
        }
        assert!(saw_left);
    }

    /// Given a package club without players, When its squad is filled,
    /// Then its first keeper is the same as a generated club's on the same seed.
    #[test]
    fn a_package_club_without_players_gets_the_same_first_keeper() {
        let players = build_test_package_club(&[]);
        let (generated, _) = opening_club(&mut StdRng::seed_from_u64(42));

        assert!((26..=30).contains(&age_in_opening_year(&players[0])));
        assert_eq!(
            serde_json::to_value(&players[0]).unwrap(),
            serde_json::to_value(&generated[0]).unwrap()
        );
    }

    /// Given a package with one young goalkeeper, When the rest of the squad is filled and trimmed,
    /// Then he keeps the first shirt and his own ability, with the same young reserve behind him.
    #[test]
    fn an_authored_keeper_takes_the_first_shirt_without_being_replaced_or_improved() {
        let mut authored = authored_player_born(0, Position::Goalkeeper, 2006);
        authored.overall = Some(45);
        authored.potential = Some(81);
        let players = build_test_package_club(std::slice::from_ref(&authored));
        let mut rng = StdRng::seed_from_u64(42);
        let (generated, _) = opening_club(&mut rng);
        let mut expected = generate_player_from_def(
            &authored,
            &authored.club,
            TEST_OPENING_YEAR,
            default_names_definition(),
            &mut rng,
        );
        expected.jersey_number = Some(1);

        assert_eq!(players.len(), SQUAD_SLOTS);
        assert_eq!(
            serde_json::to_value(&players[0]).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
        assert_eq!(
            serde_json::to_value(&players[1]).unwrap(),
            serde_json::to_value(&generated[1]).unwrap()
        );
    }

    /// An authored player born in `birth_year`, for era-sensitive assertions.
    fn authored_player_born(
        index: usize,
        position: Position,
        birth_year: i32,
    ) -> package::PlayerDef {
        let mut def = authored_player(index, position);
        def.date_of_birth = Some(format!("{birth_year}-10-23"));
        def
    }

    #[test]
    fn authored_player_ages_against_the_world_opening_year() {
        // Pelé was 21 in 1962. Generation used to measure every authored player
        // against a hardcoded modern year, which made him 86 and crushed his
        // value and wage into the "past it" bracket.
        let authored = vec![authored_player_born(0, Position::Forward, 1940)];

        let players = build_test_package_club_in_year(&authored, HISTORICAL_OPENING_YEAR);
        let star = players
            .iter()
            .find(|player| player.match_name == "Authored0")
            .expect("authored player should be in the squad");

        let age = opening_player_age(&star.date_of_birth, HISTORICAL_OPENING_YEAR as i32)
            .expect("authored dob should parse");
        assert_eq!(age, 21, "a 1940-born player is 21 in 1962");

        let contract_end_year: i32 = star
            .contract_end()
            .expect("authored player should get a contract")[0..4]
            .parse()
            .expect("contract end should start with a year");
        assert!(
            (HISTORICAL_OPENING_YEAR as i32..HISTORICAL_OPENING_YEAR as i32 + 10)
                .contains(&contract_end_year),
            "contract should expire in the world's era, got {contract_end_year}"
        );
    }

    #[test]
    fn generated_squad_filler_is_born_in_the_world_era() {
        // Authored squads are topped up to SQUAD_SLOTS. Those fillers used to be
        // born in the 1990s-2000s regardless of era, so a 1962 club fielded
        // players who would not be born for another thirty years.
        let authored = vec![authored_player_born(0, Position::Forward, 1940)];

        let players = build_test_package_club_in_year(&authored, HISTORICAL_OPENING_YEAR);
        let filler: Vec<&Player> = players
            .iter()
            .filter(|player| player.match_name != "Authored0")
            .collect();

        assert!(!filler.is_empty(), "squad should be topped up with filler");
        for player in filler {
            let birth_year: i32 = player.date_of_birth[0..4]
                .parse()
                .expect("generated dob should start with a year");
            assert!(
                birth_year < HISTORICAL_OPENING_YEAR as i32,
                "{} was born in {birth_year}, after a {HISTORICAL_OPENING_YEAR} world opened",
                player.full_name
            );
        }
    }

    #[test]
    fn youth_eligibility_is_measured_from_the_world_opening_year() {
        // An 18-year-old in 1962 was born in 1944. Measured against a hardcoded
        // modern year they read as 82, so no authored historical player could
        // ever qualify for the opening academy.
        let authored = vec![authored_player_born(0, Position::Forward, 1944)];
        let players = build_test_package_club_in_year(&authored, HISTORICAL_OPENING_YEAR);
        let prospect = players
            .iter()
            .find(|player| player.match_name == "Authored0")
            .expect("authored player should be in the squad");

        assert!(
            is_opening_youth_candidate(prospect, HISTORICAL_OPENING_YEAR as i32),
            "a 1944-born player is 18 in 1962 and belongs in the academy",
        );
        assert!(
            !is_opening_youth_candidate(prospect, TEST_OPENING_YEAR as i32),
            "the same player is far too old to be a prospect in a modern world",
        );
    }

    fn build_test_package_club_in_year(
        authored: &[package::PlayerDef],
        opening_year: u32,
    ) -> Vec<Player> {
        let tdef = test_team_def();
        let names_def = default_names_definition();
        let country_codes = generation::names::nationality_distribution();
        let mut rng = StdRng::seed_from_u64(42);
        let refs: Vec<&package::PlayerDef> = authored.iter().collect();
        let (_team, players, _staff) = build_package_club(
            &PackageClubInput {
                def: &tdef,
                authored: &refs,
                anonymous: None,
            },
            &ClubStandards::undivided(&reputation_scale_of(std::slice::from_ref(&tdef))),
            country_codes,
            opening_year,
            names_def,
            &mut rng,
        );
        players
    }

    /// Given two forwards their author left without a name, and a pool where one surname in ten is
    ///       Rossi,
    /// when their club's squad is filled, ten times over,
    /// then no two players of the club share a surname.
    #[test]
    fn players_an_author_left_unnamed_are_told_apart_too() {
        let mut last_names = vec!["Rossi".to_string(); 20];
        last_names.extend((0..180).map(|index| format!("Bianchi{index}")));
        let pool = definitions::NamePool {
            first_names: vec!["Marco".to_string()],
            last_names,
        };
        let names = NamesDefinition {
            version: 1,
            description: String::new(),
            pools: [("IT".to_string(), pool)].into(),
        };
        let unnamed = [0, 1].map(|index| {
            let mut def = authored_player(index, Position::Forward);
            def.first_name.clear();
            def.last_name.clear();
            def
        });
        let tdef = test_team_def();

        for seed in 0..10 {
            let (_, players, _) = build_package_club(
                &PackageClubInput {
                    def: &tdef,
                    authored: &unnamed.each_ref(),
                    anonymous: None,
                },
                &ClubStandards::undivided(&reputation_scale_of(std::slice::from_ref(&tdef))),
                generation::names::nationality_distribution(),
                TEST_OPENING_YEAR,
                &names,
                &mut StdRng::seed_from_u64(seed),
            );

            let mut seen = HashSet::new();
            let twice: Vec<_> = players
                .iter()
                .filter(|player| !seen.insert(&player.match_name))
                .map(|player| &player.match_name)
                .collect();
            assert!(twice.is_empty(), "seed {seed}: {twice:?}");
        }
    }

    /// Given an author's goalkeeper called ROSSI, and a pool where one surname in four is Rossi,
    /// when his club's squad is filled, ten times over,
    /// then he keeps his name and nobody generated has it, whatever its capitals.
    #[test]
    fn a_generated_player_steps_aside_for_an_authored_surname() {
        let mut last_names = vec!["Rossi".to_string(); 20];
        last_names.extend((0..60).map(|index| format!("Bianchi{index}")));
        let pool = definitions::NamePool {
            first_names: vec!["Marco".to_string()],
            last_names,
        };
        let names = NamesDefinition {
            version: 1,
            description: String::new(),
            pools: [("IT".to_string(), pool)].into(),
        };
        let mut keeper = authored_player(0, Position::Goalkeeper);
        keeper.last_name = "ROSSI".to_string();
        let tdef = test_team_def();

        for seed in 0..10 {
            let (_, players, _) = build_package_club(
                &PackageClubInput {
                    def: &tdef,
                    authored: &[&keeper],
                    anonymous: None,
                },
                &ClubStandards::undivided(&reputation_scale_of(std::slice::from_ref(&tdef))),
                generation::names::nationality_distribution(),
                TEST_OPENING_YEAR,
                &names,
                &mut StdRng::seed_from_u64(seed),
            );

            let rossis: Vec<_> = players
                .iter()
                .filter(|player| player.match_name.to_lowercase() == "rossi")
                .map(|player| &*player.full_name)
                .collect();
            assert_eq!(rossis, ["Test ROSSI"], "seed {seed}");
        }
    }

    /// The package club of `authored`, of reputation 700, in a division of standing `division`.
    fn package_club_in(authored: &[package::PlayerDef], division: DivisionSpread) -> Vec<Player> {
        let mut tdef = test_team_def();
        tdef.reputation_range = Some([700, 700]);
        let refs: Vec<&package::PlayerDef> = authored.iter().collect();
        let (_team, players, _staff) = build_package_club(
            &PackageClubInput {
                def: &tdef,
                authored: &refs,
                anonymous: None,
            },
            &ClubStandards {
                reputations: &ReputationScale::new(500.0, 150.0),
                division,
            },
            generation::names::nationality_distribution(),
            TEST_OPENING_YEAR,
            default_names_definition(),
            &mut StdRng::seed_from_u64(42),
        );
        players
    }

    /// Given a package club with three authored forwards, one of them written into its academy, the
    ///       strongest club of the lower of its nation's two divisions,
    /// When it is built with its division stretched to its nation's spread and without,
    /// Then its generated players differ and every authored one is exactly the same, his place in
    ///      the senior squad or the academy included: a package's authored players are never
    ///      re-rated by the division their club is in.
    #[test]
    fn a_stretched_division_leaves_authored_players_alone() {
        let mut authored: Vec<package::PlayerDef> = (0..3)
            .map(|index| authored_player(index, Position::Forward))
            .collect();
        authored[2].youth = true;
        let places: Vec<Option<DivisionPlace>> = (0..4)
            .map(|club| {
                Some(DivisionPlace {
                    pyramid: "ENG".to_string(),
                    level: club / 2,
                    table: club as usize / 2,
                })
            })
            .collect();
        let ranges = [[900, 900], [800, 800], [700, 700], [600, 600]];
        let stretched = division_spread::division_spreads(&places, &ranges)[2];

        let split = |division| {
            let (written, drawn): (Vec<Player>, Vec<Player>) = package_club_in(&authored, division)
                .into_iter()
                .partition(|player| player.id.starts_with("authored-"));
            assert_eq!(
                written
                    .iter()
                    .map(|player| player.squad_role)
                    .collect::<Vec<_>>(),
                [SquadRole::Senior, SquadRole::Senior, SquadRole::Youth]
            );
            (
                serde_json::to_value(written).expect("players serialize"),
                drawn.iter().map(|player| player.ovr).collect::<Vec<_>>(),
            )
        };
        let (written_before, drawn_before) = split(DivisionSpread::UNCHANGED);
        let (written_after, drawn_after) = split(stretched);

        assert_eq!(written_before.as_array().map(Vec::len), Some(3));
        assert_eq!(written_after, written_before);
        assert_ne!(drawn_after, drawn_before);
    }

    fn count_group(players: &[Player], group: Position) -> usize {
        players
            .iter()
            .filter(|player| player.position.to_group_position() == group)
            .count()
    }

    fn count_authored(players: &[Player]) -> usize {
        players
            .iter()
            .filter(|player| player.match_name.starts_with("Authored"))
            .count()
    }

    #[test]
    fn authored_full_squad_is_not_padded_with_generated_players() {
        // #349: a package defining a complete 28-man squad opened with 32 players
        // because generated players the authored squad never displaced survived.
        // The generated squad is a backfill, so those leftovers are trimmed.
        let authored = authored_squad(2, 4, 11, 11);
        let players = build_test_package_club(&authored);

        assert_eq!(players.len(), 28, "authored squad should not be padded");
        assert_eq!(count_authored(&players), 28, "every authored player kept");
    }

    /// Given a package with seven authored strikers, one more than the generated squad's forward
    /// slots
    /// When the club is built
    /// Then the appended striker wears the lowest number the final squad leaves free, and every
    /// player's number is unique.
    #[test]
    fn an_appended_authored_player_takes_the_lowest_free_shirt() {
        let authored = authored_squad(0, 0, 0, 7);
        let players = build_test_package_club(&authored);

        let appended = players
            .iter()
            .find(|player| player.match_name == "Authored6")
            .expect("the seventh striker is the one appended to the squad");
        let number = appended
            .jersey_number
            .expect("the appended striker wears a shirt number");
        let others: std::collections::HashSet<u8> = players
            .iter()
            .filter(|player| player.id != appended.id)
            .filter_map(|player| player.jersey_number)
            .collect();
        let lowest_free = (1u8..=99).find(|candidate| !others.contains(candidate));
        assert_eq!(
            Some(number),
            lowest_free,
            "the appended striker takes the lowest free number"
        );
        let all: std::collections::HashSet<u8> = players
            .iter()
            .filter_map(|player| player.jersey_number)
            .collect();
        assert_eq!(
            all.len(),
            players.len(),
            "every player wears a unique number"
        );
    }

    /// Given 99 authored players, one per shirt number, and a generated academy keeper that
    /// trimming removes
    /// When the club is built
    /// Then all 99 players wear a number exactly once, including those appended at the limit.
    #[test]
    fn a_squad_at_the_shirt_limit_numbers_every_player() {
        let authored = authored_squad(2, 33, 32, 32);
        assert_eq!(
            authored.len(),
            99,
            "the fixture is one player per shirt number"
        );

        let players = build_test_package_club(&authored);

        assert_eq!(players.len(), 99, "the trimmed squad is the authored 99");
        let numbers: std::collections::HashSet<u8> = players
            .iter()
            .filter_map(|player| player.jersey_number)
            .collect();
        assert_eq!(numbers.len(), 99, "all 99 numbers are worn exactly once");
        assert!(
            players.iter().all(|player| player.jersey_number.is_some()),
            "no authored player is left without a shirt at the limit"
        );
    }

    /// Given a generated club whose six forwards wear particular shirts, one number (21) left free
    /// When a package authors six strikers who replace them all
    /// Then each inherits its slot's exact number: the last keeps 24 rather than the lowest free
    ///      21, so the test distinguishes inheritance from lowest-free allocation.
    #[test]
    fn an_authored_replacement_inherits_the_generated_slot_shirt() {
        let tdef = test_team_def();
        let names_def = default_names_definition();
        let country_codes = generation::names::nationality_distribution();
        let reputations = reputation_scale_of(std::slice::from_ref(&tdef));
        let mut generated_rng = StdRng::seed_from_u64(42);
        let (_team, generated, _staff) = build_club(
            &tdef,
            &ClubStandards::undivided(&reputations),
            country_codes,
            TEST_OPENING_YEAR,
            names_def,
            &mut generated_rng,
        );
        let generated_forwards: Vec<u8> = generated
            .iter()
            .filter(|player| player.position.to_group_position() == Position::Forward)
            .filter_map(|player| player.jersey_number)
            .collect();
        assert_eq!(
            generated_forwards.len(),
            6,
            "the generated squad has six forward slots"
        );
        assert!(
            generated_forwards.last() == Some(&24),
            "the fixture needs the last forward on 24, got {generated_forwards:?}"
        );
        assert!(
            !generated_forwards.contains(&21),
            "21 must stay free, or lowest-free allocation would equal inheritance"
        );

        let authored: Vec<_> = (0..6)
            .map(|index| authored_player_born(index, Position::Forward, 2000))
            .collect();
        let players = build_test_package_club(&authored);
        let shirt_of = |name: String| {
            players
                .iter()
                .find(|player| player.match_name == name)
                .unwrap_or_else(|| panic!("{name} is in the squad"))
                .jersey_number
        };

        for (index, expected) in generated_forwards.iter().enumerate() {
            assert_eq!(
                shirt_of(format!("Authored{index}")),
                Some(*expected),
                "Authored{index} inherits its slot's shirt"
            );
        }
    }

    #[test]
    fn authored_overall_round_trips_to_the_same_position_weighted_rating() {
        // A package author who writes `overall: 86` must get a player the game
        // rates ~86 in their position. `attributes_for_overall` shapes the
        // spread and `ovr_from_attributes` scores it; the two have to agree, or
        // every authored squad drifts off the rating its author intended.
        use rand::SeedableRng;

        let positions = [
            Position::Goalkeeper,
            Position::CenterBack,
            Position::RightBack,
            Position::DefensiveMidfielder,
            Position::CentralMidfielder,
            Position::AttackingMidfielder,
            Position::RightWinger,
            Position::Striker,
        ];

        for position in &positions {
            for target in [55u8, 70, 86] {
                let runs = 200u64;
                let mut sum = 0f64;
                for seed in 0..runs {
                    let mut rng = StdRng::seed_from_u64(seed);
                    let attrs =
                        generation::attributes::attributes_for_overall(target, position, &mut rng);
                    sum += crate::player_rating::ovr_from_attributes(&attrs, position);
                }
                let mean = sum / runs as f64;
                let drift = (mean - target as f64).abs();
                assert!(
                    drift <= 3.0,
                    "{position:?} authored at {target} averages {mean:.1} (drift {drift:.1})",
                );
            }
        }
    }

    #[test]
    fn specialist_keeper_is_valued_on_keeping_not_on_outfield_attributes() {
        // Market value and wage used to be sized from a flat average of eleven
        // outfield attributes that excluded handling, reflexes and aerial
        // entirely. An elite keeper therefore priced like a journeyman: in the
        // 1962 world that surfaced this, an 86-rated Gilmar was valued below
        // every outfielder in the squad, including a 78-rated full-back.
        let mut keeper = authored_player(0, Position::Goalkeeper);
        keeper.date_of_birth = Some("1994-01-01".to_string());
        keeper.overall = None;
        keeper.attributes = Some(domain::player::PlayerAttributes {
            pace: 58,
            stamina: 70,
            strength: 74,
            agility: 84,
            passing: 58,
            shooting: 20,
            tackling: 30,
            dribbling: 30,
            defending: 55,
            positioning: 88,
            vision: 68,
            decisions: 84,
            composure: 88,
            aggression: 45,
            teamwork: 78,
            leadership: 84,
            handling: 87,
            reflexes: 90,
            aerial: 83,
        });

        // A striker of comparable standing, same age.
        let mut striker = authored_player(1, Position::Striker);
        striker.date_of_birth = Some("1994-01-01".to_string());
        striker.overall = Some(86);

        let players = build_test_package_club(&[keeper, striker]);
        let keeper = players
            .iter()
            .find(|p| p.match_name == "Authored0")
            .expect("keeper should be in the squad");
        let striker = players
            .iter()
            .find(|p| p.match_name == "Authored1")
            .expect("striker should be in the squad");

        assert!(
            keeper.ovr >= 80,
            "the keeper should rate as elite, got {}",
            keeper.ovr,
        );
        assert!(
            keeper.market_value * 2 >= striker.market_value,
            "an elite keeper ({} ovr, {}) must not be valued a fraction of a \
             comparable striker ({} ovr, {})",
            keeper.ovr,
            keeper.market_value,
            striker.ovr,
            striker.market_value,
        );
    }

    #[test]
    fn small_authored_squad_is_still_topped_up() {
        // The flip side: a package that only names a handful of players still
        // gets a full, playable squad generated around them.
        let authored = authored_squad(1, 2, 1, 1);
        let players = build_test_package_club(&authored);

        assert_eq!(players.len(), SQUAD_SLOTS);
        assert_eq!(count_authored(&players), 5);
    }

    #[test]
    fn trim_never_leaves_an_authored_squad_without_goalkeepers() {
        // 28 authored outfield players and no keeper: trimming to the authored
        // count would open an unplayable club, so the goalkeeper floor wins and
        // the squad stays above target.
        let authored = authored_squad(0, 8, 10, 10);
        let players = build_test_package_club(&authored);

        assert_eq!(count_authored(&players), 28, "every authored player kept");
        assert_eq!(
            count_group(&players, Position::Goalkeeper),
            crate::squad_floor::group_floor(&Position::Goalkeeper),
            "generated keepers backfill the missing group"
        );
        assert_eq!(players.len(), 30);
    }

    #[test]
    fn trim_keeps_the_opening_youth_academy_intact() {
        // Trimming prefers dropping senior backfill over youth-aged prospects, so
        // a club whose authored squad is all seniors still opens with an academy.
        let authored = authored_squad(10, 0, 0, 0);
        let players = build_test_package_club(&authored);

        assert_eq!(players.len(), SQUAD_SLOTS);
        assert_eq!(
            players
                .iter()
                .filter(|player| player.squad_role == SquadRole::Youth)
                .count(),
            OPENING_YOUTH_ACADEMY_SIZE,
            "youth-aged backfill should survive the trim"
        );
    }

    #[test]
    fn fallback_competition_uses_defaults_when_unconfigured() {
        let comp = build_fallback_competition(None, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(comp.name, "Default League");
        assert_eq!(
            comp.name_key.as_deref(),
            Some("be.competition.fallbackLeagueName")
        );
        assert_eq!(comp.format.legs, Some(2));
        assert_eq!(comp.scope, CompetitionScope::Domestic);
        assert_eq!(
            comp.participants.explicit,
            Some(vec!["a".to_string(), "b".to_string()])
        );
    }

    #[test]
    fn fallback_competition_honors_author_overrides() {
        let cfg = package::FallbackLeagueConfig {
            name: Some("Premier Division".to_string()),
            legs: Some(1),
            scope: Some(CompetitionScope::Continental),
        };
        let comp = build_fallback_competition(Some(&cfg), vec!["a".to_string()]);
        assert_eq!(comp.name, "Premier Division");
        // A custom name clears the localized default key so it isn't overridden.
        assert_eq!(comp.name_key, None);
        assert_eq!(comp.format.legs, Some(1));
        assert_eq!(comp.scope, CompetitionScope::Continental);
    }

    #[test]
    fn fallback_competition_ignores_out_of_range_legs() {
        let cfg = package::FallbackLeagueConfig {
            name: None,
            legs: Some(7),
            scope: None,
        };
        let comp = build_fallback_competition(Some(&cfg), vec!["a".to_string()]);
        assert_eq!(comp.format.legs, Some(2)); // 7 is meaningless → default 2
    }

    #[test]
    fn fallback_competition_validates_for_every_allowed_scope() {
        let team_ids: std::collections::HashSet<&str> = ["a", "b"].into_iter().collect();
        let mut country_codes: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut region_ids: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for nation in crate::nations::NATION_CATALOG {
            country_codes.insert(nation.code);
            region_ids.insert(nation.region_id);
        }
        let ctx = WorldValidationContext {
            team_ids,
            country_codes,
            region_ids,
        };

        for scope in [
            CompetitionScope::Domestic,
            CompetitionScope::Regional,
            CompetitionScope::Continental,
            CompetitionScope::International,
        ] {
            let cfg = package::FallbackLeagueConfig {
                name: None,
                legs: None,
                scope: Some(scope.clone()),
            };
            let comp =
                build_fallback_competition(Some(&cfg), vec!["a".to_string(), "b".to_string()]);
            let file = CompetitionDefinitionFile {
                format_version: SUPPORTED_DEFINITION_FORMAT_VERSION,
                competitions: vec![comp],
            };
            let errors = validate_definitions(&file, &ctx);
            assert!(
                errors.is_empty(),
                "scope {scope:?} produced errors: {errors:?}"
            );
        }
    }

    /// The cap on squad members opening on an expiring contract compared against a
    /// literal `2027-06-30`, so it did nothing for any era but 2026: a 1962 world and
    /// a 2031 world both opened with however many short contracts generation rolled.
    ///
    /// Built from a real club and then overwritten with a controlled squad, because
    /// generation rolls contract lengths at random and a test that merely hoped for
    /// more than two short deals would pass or fail by seed. 2026 is included as the
    /// control: it held before and must hold after.
    #[test]
    fn opening_contract_cap_follows_the_opening_year() {
        for opening_year in [HISTORICAL_OPENING_YEAR, TEST_OPENING_YEAR, 2031] {
            let tdef = test_team_def();
            let names_def = default_names_definition();
            let country_codes = generation::names::nationality_distribution();
            let mut rng = StdRng::seed_from_u64(7);
            let (mut team, mut players, _) = build_club(
                &tdef,
                &ClubStandards::undivided(&reputation_scale_of(std::slice::from_ref(&tdef))),
                country_codes,
                opening_year,
                names_def,
                &mut rng,
            );

            let expiring_next_summer = format!("{}-06-30", opening_year + 1);
            for player in players.iter_mut().take(6) {
                player.stage_contract_end(Some(expiring_next_summer.clone()));
            }

            normalize_generated_team(
                &mut team,
                &mut players,
                opening_year as i32,
                &HashSet::new(),
            );

            let still_expiring = players
                .iter()
                .filter(|player| player.contract_end() == Some(expiring_next_summer.as_str()))
                .count();
            assert!(
                still_expiring <= MAX_OPENING_EXPIRING_CONTRACTS,
                "a {opening_year} world opened with {still_expiring} players on contracts \
                 ending {expiring_next_summer}; the cap is {MAX_OPENING_EXPIRING_CONTRACTS}"
            );
        }
    }

    /// The cap exists so a generated squad does not open with a wave of renewals. An
    /// author who writes four contracts ending the first summer has said so, and the
    /// cap, which runs again after authored players are swapped in, must not move them.
    #[test]
    fn authored_contracts_are_not_moved_by_the_opening_cap() {
        for opening_year in [HISTORICAL_OPENING_YEAR, TEST_OPENING_YEAR] {
            let first_summer = format!("{}-06-30", opening_year + 1);
            let authored: Vec<package::PlayerDef> = (0..4)
                .map(|index| {
                    serde_json::from_value(serde_json::json!({
                        "id": format!("authored-{index}"),
                        "firstName": "Authored",
                        "lastName": format!("Authored{index}"),
                        "club": "fc-test",
                        "nationality": "ENG",
                        "position": "Striker",
                        "dateOfBirth": "1990-05-01",
                        "overall": 70,
                        "contractEnd": first_summer,
                    }))
                    .expect("the fixture deserializes")
                })
                .collect();

            let players = build_test_package_club_in_year(&authored, opening_year);

            let kept = players
                .iter()
                .filter(|player| player.match_name.starts_with("Authored"))
                .filter(|player| player.contract_end() == Some(first_summer.as_str()))
                .count();
            assert_eq!(
                kept,
                4,
                "a {opening_year} package lost {} of four authored contracts ending \
                 {first_summer} to the opening cap",
                4 - kept
            );
        }
    }

    /// An author who wrote no contract has not said anything about it, so those
    /// players are as subject to the cap as generated ones. Exempting every authored
    /// player would let a package of real people, with no contract fields, open a
    /// club with most of its squad expiring in the first summer.
    #[test]
    fn authored_players_who_wrote_no_contract_are_still_capped() {
        for opening_year in [HISTORICAL_OPENING_YEAR, TEST_OPENING_YEAR] {
            let first_summer = format!("{}-06-30", opening_year + 1);
            let authored: Vec<package::PlayerDef> = (0..40)
                .map(|index| {
                    serde_json::from_value(serde_json::json!({
                        "id": format!("authored-{index}"),
                        "firstName": "Authored",
                        "lastName": format!("Authored{index}"),
                        "club": "fc-test",
                        "nationality": "ENG",
                        "position": "Striker",
                        "dateOfBirth": "1990-05-01",
                        "overall": 70,
                    }))
                    .expect("the fixture deserializes")
                })
                .collect();

            let players = build_test_package_club_in_year(&authored, opening_year);

            let expiring = players
                .iter()
                .filter(|player| player.contract_end() == Some(first_summer.as_str()))
                .count();
            assert!(
                expiring <= MAX_OPENING_EXPIRING_CONTRACTS,
                "a {opening_year} club opened with {expiring} contracts ending {first_summer}; \
                 the cap is {MAX_OPENING_EXPIRING_CONTRACTS}"
            );
        }
    }

    #[test]
    fn generate_national_team_player_is_a_senior_free_agent() {
        let mut rng = crate::seed::rng_from_u64(597);
        let player = generate_national_team_player("JP", 5, TEST_OPENING_YEAR, &mut rng);

        assert_eq!(player.nationality, "JP");
        assert_eq!(
            player.team_id, None,
            "national-pool players belong to no club"
        );
        assert_eq!(player.contract_end(), None);
        assert_eq!(
            player.contract_start(),
            None,
            "an unattached player must not carry half an agreement: this one is built \
             from a club template, so the start has to be cleared with the end"
        );
        assert_eq!(player.position, Position::Defender, "slot 5 is a defender");
        assert!(player.ovr > 0, "derived ratings must be computed");
        assert_eq!(player.squad_role, SquadRole::Senior);
    }

    /// #452's headline: a generated world could only ever contain ~16
    /// nationalities — 14 of them European — because the draw was over the 17
    /// name-pool keys rather than over the nations that exist.
    #[test]
    fn a_generated_world_is_not_limited_to_the_name_pool_nationalities() {
        let sources = definitions::DefinitionSources::embedded_only();
        let (_teams, players, staff) = generate_world_with_rng(
            crate::seed::rng_from_u64(597),
            &WorldGenConfig::standard_from(&sources),
            &sources,
        );

        let nationalities: std::collections::HashSet<&str> = players
            .iter()
            .map(|player| player.nationality.as_str())
            .chain(staff.iter().map(|member| member.nationality.as_str()))
            .collect();

        assert!(
            nationalities.len() > 40,
            "a world should field far more than the 16 name-pool nationalities, got {}: {:?}",
            nationalities.len(),
            nationalities
        );

        // The old pool was 14 European nations plus BR and AR, so "some
        // non-European nationality exists" is the assertion that actually
        // distinguishes the fix from the bug.
        let beyond_the_old_pool = nationalities.iter().any(|code| {
            !matches!(*code, "BR" | "AR")
                && crate::nations::region_for_code(code) != "europe"
                && crate::nations::nation_by_code(code).is_some()
        });
        assert!(
            beyond_the_old_pool,
            "no nationality outside the old Europe+BR/AR pool: {nationalities:?}"
        );
    }

    #[test]
    fn test_generate_world_team_count() {
        let config = WorldGenConfig::compact();
        let expected = config.total_clubs();
        let (teams, players, staff) = generate_world_with_rng(
            crate::seed::rng_from_u64(597),
            &config,
            &definitions::DefinitionSources::embedded_only(),
        );
        let free_agents: usize = OPENING_FREE_AGENTS_PER_CLUB.iter().map(|(_, n)| n).sum();
        assert_eq!(teams.len(), expected);
        assert_eq!(
            players.len(),
            expected * (GENERATED_CLUB_PLAYERS + free_agents)
        );
        // Four staff at every club, and the market's size for each role (a quarter of the clubs).
        assert_eq!(
            staff.len(),
            expected * 4 + staff_market::market_size_per_role(expected) * StaffRole::ALL.len()
        );
    }

    /// Given a name-definition override with a single well-formed pool whose only name is
    ///       "Sentinel Namesake"
    /// When a world is generated from it
    /// Then every person on the opening staff market carries that name: the market is dealt from
    ///      the world's own definitions, not the embedded ones.
    #[test]
    fn the_opening_staff_market_is_dealt_from_the_worlds_own_name_definitions() {
        let dir = std::env::temp_dir().join(format!("ofm-staff-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("default_names.json"),
            r##"{"pools":{"ENG":{"first_names":["Sentinel"],"last_names":["Namesake"]}}}"##,
        )
        .unwrap();

        let (_, _, staff) = generate_world_with_rng(
            crate::seed::rng_from_u64(597),
            &WorldGenConfig::compact(),
            &definitions::DefinitionSources::searching([dir.clone()]),
        );
        std::fs::remove_dir_all(&dir).ok();

        let market: Vec<&Staff> = staff
            .iter()
            .filter(|member| member.team_id.is_none())
            .collect();
        assert!(!market.is_empty());
        assert!(
            market
                .iter()
                .all(|member| member.first_name == "Sentinel" && member.last_name == "Namesake"),
            "a market member was drawn from other names"
        );
    }

    #[test]
    fn standard_world_fills_every_nation_and_spans_confederations() {
        let config = WorldGenConfig::standard();
        let (teams, _, _) = generate_world_with_rng(
            crate::seed::rng_from_u64(597),
            &config,
            &definitions::DefinitionSources::embedded_only(),
        );
        assert_eq!(teams.len(), config.total_clubs());

        // Every configured nation fields at least a full division.
        for nation in &config.nations {
            let count = teams
                .iter()
                .filter(|team| team.football_nation == nation.code)
                .count();
            assert!(
                count >= config.clubs_per_division,
                "{} only generated {} clubs",
                nation.code,
                count
            );
        }
    }

    #[test]
    fn test_generate_world_all_players_assigned() {
        let (teams, players, _) = generate_world_with_rng(
            crate::seed::rng_from_u64(597),
            &WorldGenConfig::compact(),
            &definitions::DefinitionSources::embedded_only(),
        );
        let team_ids: Vec<&str> = teams.iter().map(|t| t.id.as_str()).collect();
        let mut free_agents = 0;
        for p in &players {
            match p.team_id.as_deref() {
                Some(team_id) => assert!(team_ids.contains(&team_id), "Player has unknown team"),
                None => free_agents += 1,
            }
        }
        let per_club: usize = OPENING_FREE_AGENTS_PER_CLUB.iter().map(|(_, n)| n).sum();
        assert_eq!(
            free_agents,
            teams.len() * per_club,
            "only the opening pool is unattached"
        );
    }

    #[test]
    fn test_generate_world_positions_per_team() {
        let (teams, players, _) = generate_world_with_rng(
            crate::seed::rng_from_u64(597),
            &WorldGenConfig::compact(),
            &definitions::DefinitionSources::embedded_only(),
        );
        for team in &teams {
            let team_players: Vec<_> = players
                .iter()
                .filter(|p| p.team_id.as_deref() == Some(&team.id))
                .collect();
            assert_eq!(team_players.len(), GENERATED_CLUB_PLAYERS);
            let gk = team_players
                .iter()
                .filter(|p| p.position == Position::Goalkeeper)
                .count();
            assert!(gk >= 2, "Team {} has only {} GK", team.name, gk);
        }
    }

    #[test]
    fn test_generate_world_normalizes_opening_financials() {
        for seed in 0..8 {
            let (teams, players, staff) = generate_world_with_rng(
                crate::seed::rng_from_u64(seed),
                &WorldGenConfig::compact(),
                &definitions::DefinitionSources::embedded_only(),
            );
            for team in &teams {
                let player_wages: i64 = players
                    .iter()
                    .filter(|player| player.team_id.as_deref() == Some(team.id.as_str()))
                    .map(|player| player.wage() as i64)
                    .sum();
                let staff_wages: i64 = staff
                    .iter()
                    .filter(|member| member.team_id.as_deref() == Some(team.id.as_str()))
                    .map(|member| i64::from(member.wage))
                    .sum();
                assert!(
                    staff
                        .iter()
                        .filter(|member| member.team_id.as_deref() == Some(team.id.as_str()))
                        .all(|member| member.wage != 0),
                    "{} opened with unpaid club staff",
                    team.name
                );
                let weekly_wages = player_wages + staff_wages;
                let usage_percent = (weekly_wages * 100) / std::cmp::max(1, team.wage_budget);

                assert!(
                    weekly_wages <= team.wage_budget,
                    "{} started over budget: wages={} budget={}",
                    team.name,
                    weekly_wages,
                    team.wage_budget
                );
                assert!(
                    (90..=96).contains(&usage_percent),
                    "{} opened outside target wage band: {}%",
                    team.name,
                    usage_percent
                );
                assert!(
                    team.finance >= weekly_wages * MIN_OPENING_RUNWAY_WEEKS,
                    "{} opened without the minimum wage runway",
                    team.name
                );
            }
        }
    }

    #[test]
    fn test_generate_world_seeds_opening_youth_academies() {
        let (teams, players, _) = generate_world_with_rng(
            crate::seed::rng_from_u64(597),
            &WorldGenConfig::compact(),
            &definitions::DefinitionSources::embedded_only(),
        );

        for team in &teams {
            let youth_players: Vec<_> = players
                .iter()
                .filter(|player| player.team_id.as_deref() == Some(team.id.as_str()))
                .filter(|player| player.squad_role == SquadRole::Youth)
                .collect();

            assert_eq!(
                youth_players.len(),
                OPENING_YOUTH_ACADEMY_SIZE + 1,
                "{} should open with {} youth academy players and an academy keeper",
                team.name,
                OPENING_YOUTH_ACADEMY_SIZE
            );
            assert!(
                youth_players.iter().all(|player| {
                    opening_player_age(&player.date_of_birth, TEST_OPENING_YEAR as i32)
                        .is_some_and(|age| age <= OPENING_YOUTH_MAX_AGE)
                }),
                "{} has an overage opening youth player",
                team.name
            );
            // The academy keeper is added on top of the two senior keepers; the
            // opening academy itself never takes a keeper from the senior squad.
            assert_eq!(
                youth_players
                    .iter()
                    .filter(|player| player.position == Position::Goalkeeper)
                    .count(),
                1,
                "{} should open with exactly one academy keeper",
                team.name
            );
        }
    }

    #[test]
    fn test_generate_world_limits_immediate_contract_pressure() {
        for seed in 0..8 {
            let (teams, players, _) = generate_world_with_rng(
                crate::seed::rng_from_u64(seed),
                &WorldGenConfig::compact(),
                &definitions::DefinitionSources::embedded_only(),
            );
            // The summer after the year this world opened in, worked out here rather
            // than read from a constant: `generate_world_with` opens in the real
            // calendar year, so a literal date passes today and from 1 January 2027
            // matches nothing, asserting about no one.
            let first_summer = format!("{}-06-30", default_opening_year() + 1);
            for team in &teams {
                let expiring_contracts = players
                    .iter()
                    .filter(|player| player.team_id.as_deref() == Some(team.id.as_str()))
                    .filter(|player| player.contract_end() == Some(first_summer.as_str()))
                    .count();

                assert!(
                    expiring_contracts <= MAX_OPENING_EXPIRING_CONTRACTS,
                    "{} started with {} immediate renewal cases",
                    team.name,
                    expiring_contracts
                );
            }
        }
    }

    #[test]
    fn test_pick_name_from_def() {
        let mut rng = crate::seed::rng_from_u64(597);
        let names_def = default_names_definition();
        // Known nationality (ISO alpha-2)
        let (first, last) = pick_name_from_def("ES", names_def, &mut rng);
        assert!(!first.is_empty());
        assert!(!last.is_empty());
        // Football identity falls back to GB pool if a dedicated pool does not exist yet.
        let (eng_first, eng_last) = pick_name_from_def("ENG", names_def, &mut rng);
        assert!(!eng_first.is_empty());
        assert!(!eng_last.is_empty());
        // Unknown code falls back to any pool
        let (first2, last2) = pick_name_from_def("ZZ", names_def, &mut rng);
        assert!(!first2.is_empty());
        assert!(!last2.is_empty());
    }

    /// The region preference has to be shown working on a nationality whose region is *not*
    /// `europe`: `region_for_code` answers `europe` for anything it does not recognise, so a
    /// European test case cannot tell a successful lookup apart from everything falling to the
    /// default.
    #[test]
    fn the_name_fallback_resolves_a_non_default_region() {
        let pool = |first: &str| definitions::NamePool {
            first_names: vec![first.to_string()],
            last_names: vec!["Silva".to_string()],
        };
        let names_def = definitions::NamesDefinition {
            version: 1,
            description: String::new(),
            pools: [("AR", "Ezequiel"), ("BR", "Joao"), ("SE", "Erik")]
                .map(|(code, first)| (code.to_string(), pool(first)))
                .into(),
        };
        let mut rng = StdRng::seed_from_u64(17);

        for _ in 0..64 {
            let (first, _) = pick_name_from_def("UY", &names_def, &mut rng);
            assert!(
                ["Ezequiel", "Joao"].contains(&&*first),
                "Uruguay should borrow from South America, drew {first}"
            );
        }
    }

    /// A pool whose key is not a catalogued nation cannot be region-matched, and
    /// must not be treated as European just because the lookup defaults there —
    /// otherwise a package keyed `BRA`/`JPN` hands a Pole a Japanese name while
    /// a Brazilian matches none of them.
    #[test]
    fn uncatalogued_pool_keys_are_not_filed_as_european() {
        let pools = std::collections::HashMap::from([
            (
                "JPN".to_string(),
                definitions::NamePool {
                    first_names: vec!["Kenji".to_string()],
                    last_names: vec!["Sato".to_string()],
                },
            ),
            (
                "SE".to_string(),
                definitions::NamePool {
                    first_names: vec!["Erik".to_string()],
                    last_names: vec!["Svensson".to_string()],
                },
            ),
        ]);
        let names_def = definitions::NamesDefinition {
            version: 1,
            description: String::new(),
            pools,
        };
        let mut rng = StdRng::seed_from_u64(23);

        for _ in 0..32 {
            let (first, _) = pick_name_from_def("PL", &names_def, &mut rng);
            assert_eq!(
                first, "Erik",
                "only the catalogued European pool should match a European nationality"
            );
        }
    }

    /// A nationality with no pool should borrow from its own part of the world.
    /// `BR` sorts before `SE`, so the old lexicographic fallback handed a Polish
    /// player a Brazilian name.
    #[test]
    fn the_name_fallback_prefers_a_pool_from_the_same_region() {
        let pools = std::collections::HashMap::from([
            (
                "SE".to_string(),
                definitions::NamePool {
                    first_names: vec!["Erik".to_string()],
                    last_names: vec!["Svensson".to_string()],
                },
            ),
            (
                "BR".to_string(),
                definitions::NamePool {
                    first_names: vec!["Joao".to_string()],
                    last_names: vec!["Silva".to_string()],
                },
            ),
        ]);
        let names_def = definitions::NamesDefinition {
            version: 1,
            description: String::new(),
            pools,
        };
        let mut rng = StdRng::seed_from_u64(1);

        for _ in 0..32 {
            let (first, _) = pick_name_from_def("PL", &names_def, &mut rng);
            assert_eq!(
                first, "Erik",
                "a European nationality should borrow from the European pool"
            );
        }
    }

    /// With nothing in its own region to borrow from, any pool will do — but the
    /// choice must still vary rather than pinning to one key, and it must never
    /// panic on a pool set that cannot satisfy the region preference.
    #[test]
    fn the_name_fallback_still_works_when_no_regional_pool_exists() {
        let pools = std::collections::HashMap::from([(
            "SE".to_string(),
            definitions::NamePool {
                first_names: vec!["Erik".to_string()],
                last_names: vec!["Svensson".to_string()],
            },
        )]);
        let names_def = definitions::NamesDefinition {
            version: 1,
            description: String::new(),
            pools,
        };
        let mut rng = StdRng::seed_from_u64(2);

        let (first, last) = pick_name_from_def("JP", &names_def, &mut rng);

        assert_eq!(first, "Erik");
        assert_eq!(last, "Svensson");
    }

    #[test]
    fn test_pick_nationality_weighted() {
        let mut rng = crate::seed::rng_from_u64(597);
        let codes: Vec<String> = default_names_definition().pools.keys().cloned().collect();
        let mut eng_count = 0;
        for _ in 0..100 {
            let nat = pick_nationality_from_def("England", &codes, &mut rng);
            if nat == "ENG" {
                eng_count += 1;
            }
        }
        assert!(
            eng_count > 30,
            "ENG players should be weighted: got {}/100",
            eng_count
        );
    }

    #[test]
    fn test_pick_nationality_defaults_generated_gb_to_eng() {
        let mut rng = crate::seed::rng_from_u64(597);
        let codes = vec!["GB".to_string()];

        for _ in 0..100 {
            let nat = pick_nationality_from_def("Spain", &codes, &mut rng);
            assert!(nat == "ES" || nat == "ENG", "unexpected nationality: {nat}");
            assert_ne!(nat, "GB");
        }
    }

    /// A club's location and its football identity can differ — a Welsh club in
    /// the English pyramid. Every other generated person follows the football
    /// identity; the youth intake read `team.country` directly and quietly
    /// disagreed.
    #[test]
    fn a_youth_recruit_follows_the_clubs_football_nation_not_its_location() {
        let mut rng = crate::seed::rng_from_u64(597);
        let mut team = domain::team::Team::new(
            "team-1".to_string(),
            "Wrexham".to_string(),
            "WRX".to_string(),
            "England".to_string(),
            "Wrexham".to_string(),
            "Ground".to_string(),
            20000,
        );
        team.football_nation = "WAL".to_string();

        let drawn: Vec<String> = (0..200)
            .map(|_| {
                generate_youth_academy_recruit_with_nationality(
                    &team,
                    &ReputationScale::new(500.0, 150.0),
                    None,
                    None,
                    TEST_OPENING_YEAR,
                    &mut rng,
                )
                .nationality
            })
            .collect();

        let welsh = drawn.iter().filter(|code| *code == "WAL").count();
        let english = drawn.iter().filter(|code| *code == "ENG").count();
        // The local weight is 60%, so the football identity should dominate the
        // location outright rather than merely edge it.
        assert!(
            welsh > english,
            "the Welsh identity should drive the local draw: WAL {welsh}, ENG {english}"
        );
    }

    #[test]
    fn test_youth_recruit_override_defaults_gb_to_eng() {
        let mut rng = crate::seed::rng_from_u64(597);
        let team = domain::team::Team::new(
            "team-1".to_string(),
            "London FC".to_string(),
            "LON".to_string(),
            "England".to_string(),
            "London".to_string(),
            "Ground".to_string(),
            20000,
        );

        let player = generate_youth_academy_recruit_with_nationality(
            &team,
            &ReputationScale::new(500.0, 150.0),
            None,
            Some("GB"),
            TEST_OPENING_YEAR,
            &mut rng,
        );

        assert_eq!(player.nationality, "ENG");
        assert_eq!(player.football_nation, "ENG");
    }

    /// Given a youngster a youth scout finds, or a club takes in at its intake (#225)
    /// When he is generated, in every outfield position group
    /// Then he carries a specific natural position (LB, CM, ...) from the start, not the generic
    ///      group that only a save and a reload used to refine.
    #[test]
    fn a_youth_recruit_has_a_specific_natural_position_when_he_arrives() {
        let mut rng = crate::seed::rng_from_u64(597);
        let team = domain::team::Team::new(
            "team-1".to_string(),
            "London FC".to_string(),
            "LON".to_string(),
            "England".to_string(),
            "London".to_string(),
            "Ground".to_string(),
            20000,
        );
        // The goalkeeper is already as specific as that position gets.
        for group in [
            domain::player::Position::Defender,
            domain::player::Position::Midfielder,
            domain::player::Position::Forward,
        ] {
            for _ in 0..20 {
                let scouted = generate_youth_academy_recruit(
                    &team,
                    &ReputationScale::new(500.0, 150.0),
                    Some(&group),
                    TEST_OPENING_YEAR,
                    &mut rng,
                );
                let intake = generate_youth_intake_recruit(
                    &team,
                    &ReputationScale::new(500.0, 150.0),
                    &group,
                    16,
                    TEST_OPENING_YEAR,
                    &mut rng,
                );
                for player in [scouted, intake] {
                    assert!(
                        !player.natural_position.is_legacy_bucket(),
                        "a {group:?} recruit arrived as the generic {:?}",
                        player.natural_position
                    );
                }
            }
        }
    }

    /// Given national-team players generated mid-game (#225)
    /// When they are made for an outfield slot
    /// Then they carry a specific natural position, not the generic group.
    #[test]
    fn a_national_team_player_has_a_specific_natural_position() {
        let mut rng = crate::seed::rng_from_u64(597);
        // Outfield slots of the standard layout: DEF 2-8, MID 9-15, FWD 16-21.
        for slot in 2..SQUAD_SLOTS {
            let player = generate_national_team_player("ENG", slot, TEST_OPENING_YEAR, &mut rng);
            assert!(
                !player.natural_position.is_legacy_bucket(),
                "slot {slot} arrived as the generic {:?}",
                player.natural_position
            );
        }
    }

    #[test]
    fn test_youth_recruit_targets_goalkeeper() {
        let mut rng = crate::seed::rng_from_u64(597);
        let team = domain::team::Team::new(
            "team-1".to_string(),
            "London FC".to_string(),
            "LON".to_string(),
            "England".to_string(),
            "London".to_string(),
            "Ground".to_string(),
            20000,
        );

        for _ in 0..16 {
            let player = generate_youth_academy_recruit_with_nationality(
                &team,
                &ReputationScale::new(500.0, 150.0),
                Some(&Position::Goalkeeper),
                None,
                TEST_OPENING_YEAR,
                &mut rng,
            );
            assert_eq!(
                player.position,
                Position::Goalkeeper,
                "targeted youth recruit must be a goalkeeper",
            );
            assert!(
                opening_player_age(&player.date_of_birth, TEST_OPENING_YEAR as i32)
                    .is_some_and(|age| age <= OPENING_YOUTH_MAX_AGE),
                "targeted youth recruit must be youth-aged",
            );
        }
    }

    #[test]
    fn test_national_team_player_remaps_youth_goalkeeper_slot() {
        let mut rng = crate::seed::rng_from_u64(597);
        // Slot 1 is youth-reserved; the national-team generator must remap it to a
        // senior goalkeeper slot. The remapped slot keeps the goalkeeper group while
        // drawing from the senior age range, so over many draws the ages must reach
        // past the youth cap (the youth-reserved slot would cap every player at it).
        let mut saw_senior_age = false;
        for _ in 0..64 {
            let player = generate_national_team_player("GB", 1, TEST_OPENING_YEAR, &mut rng);
            assert_eq!(
                player.position,
                Position::Goalkeeper,
                "national-team slot 1 must produce a goalkeeper",
            );
            if opening_player_age(&player.date_of_birth, TEST_OPENING_YEAR as i32)
                .is_some_and(|age| age > OPENING_YOUTH_MAX_AGE)
            {
                saw_senior_age = true;
            }
        }
        assert!(
            saw_senior_age,
            "national-team goalkeeper must draw from the senior age range",
        );
    }

    #[test]
    fn test_all_nationalities_use_short_uppercase_codes() {
        let (_, players, staff) = generate_world_with_rng(
            crate::seed::rng_from_u64(597),
            &WorldGenConfig::compact(),
            &definitions::DefinitionSources::embedded_only(),
        );
        for p in &players {
            assert!(
                p.nationality.len() == 2 || p.nationality.len() == 3,
                "Player {} has invalid nationality code: {}",
                p.full_name,
                p.nationality
            );
            assert!(
                p.nationality.chars().all(|c| c.is_ascii_uppercase()),
                "Player {} nationality not uppercase: {}",
                p.full_name,
                p.nationality
            );
        }
        for s in &staff {
            assert!(
                s.nationality.len() == 2 || s.nationality.len() == 3,
                "Staff {} has invalid nationality code: {}",
                s.first_name,
                s.nationality
            );
        }
    }

    /// Tier 1 of the definition search path: a file the player dropped in their
    /// own data directory beats the shipped one.
    ///
    /// This replaces `generate_world_loads_a_yaml_teams_file`, which pinned the
    /// same mechanism for a curated *teams* file. That override is retired — it
    /// replaced procedural generation outright, so a shipped one would have cut
    /// a ~440-club world down to its own contents — and the capability now sits
    /// where it belongs, on the nations that drive generation.
    #[test]
    fn a_player_supplied_nations_file_overrides_the_shipped_one() {
        let dir = std::env::temp_dir().join(format!("ofm-world-yaml-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("default_nations.yaml"),
            "clubsPerDivision: 4\ncolorPalette:\n  - primary: \"#ff0000\"\n    secondary: \"#ffffff\"\ngenericCities: [Testville]\nnations:\n  - code: TR\n    style: Generic\n    tiers: 1\n    strength: 3\n    cities: [Istanbul, Ankara, Izmir, Bursa]\n",
        )
        .unwrap();

        let sources = definitions::DefinitionSources::searching([dir.clone()]);
        let (teams, players, _) = generate_world_with_rng(
            crate::seed::rng_from_u64(597),
            &WorldGenConfig::standard_from(&sources),
            &sources,
        );

        assert_eq!(teams.len(), 4, "the override should drive generation");
        assert!(
            teams.iter().all(|team| team.country == "TR"),
            "every club should come from the overridden nation: {:?}",
            teams.iter().map(|t| &t.country).collect::<Vec<_>>()
        );
        let per_club: usize = OPENING_FREE_AGENTS_PER_CLUB.iter().map(|(_, n)| n).sum();
        assert_eq!(players.len(), 4 * (GENERATED_CLUB_PLAYERS + per_club));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_world_data_wrapper() {
        // The wrapper itself is under test, so it draws its own seed; the world keeps it, and a
        // failure names it so the world can be generated again (#597).
        let world = generate_world_data(&definitions::DefinitionSources::embedded_only());
        let seed = world.generation_seed;
        assert_eq!(
            world.teams.len(),
            WorldGenConfig::standard().total_clubs(),
            "seed {seed:?}"
        );
        assert!(!world.name.is_empty(), "seed {seed:?}");
        assert!(!world.description.is_empty(), "seed {seed:?}");
    }

    /// A definition must survive serialize → deserialize *field for field*.
    ///
    /// This used to compare only `pools.len()` / `teams.len()`, which is why
    /// nobody noticed that the shipped `default_teams.json` was written in
    /// snake_case while `TeamDef` serializes camelCase — it parsed through
    /// `#[serde(alias)]`, but re-serializing produced a different file than the
    /// one checked in. A length check cannot see that; this can.
    #[test]
    fn a_definition_survives_a_serde_round_trip_field_for_field() {
        let names_def = default_names_definition();
        let json = serde_json::to_string(&names_def).unwrap();
        let parsed: NamesDefinition = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed.pools.len(), names_def.pools.len());
        for (code, pool) in &names_def.pools {
            let round_tripped = parsed
                .pools
                .get(code)
                .expect("pool survives the round trip");
            assert_eq!(
                &round_tripped.first_names, &pool.first_names,
                "{code} first names"
            );
            assert_eq!(
                &round_tripped.last_names, &pool.last_names,
                "{code} last names"
            );
        }

        let nations_def =
            definitions::nations_definition(&definitions::DefinitionSources::embedded_only());
        let json = serde_json::to_string(&nations_def).unwrap();
        let parsed: definitions::NationsDefinition = serde_json::from_str(&json).unwrap();

        assert_eq!(parsed.nations.len(), nations_def.nations.len());
        // The scalars beside the nation list, so this covers the whole struct
        // rather than one field of it — a `skip_serializing_if` or an
        // asymmetric impl that dropped the palette would otherwise pass.
        //
        // Deliberately *not* the guard against losing `rename_all`: this
        // round-trip serialises and deserialises with the same struct, so both
        // sides rename together and it stays green either way (verified by
        // removing the attribute). What catches that is
        // `the_embedded_definitions_parse_and_carry_the_shipped_data`, which
        // parses the real camelCase file and fails on an empty palette.
        assert_eq!(parsed.clubs_per_division, nations_def.clubs_per_division);
        assert_eq!(parsed.color_palette, nations_def.color_palette);
        assert_eq!(parsed.generic_cities, nations_def.generic_cities);
        for (before, after) in nations_def.nations.iter().zip(&parsed.nations) {
            assert_eq!(before.code, after.code);
            assert_eq!(before.cities, after.cities, "{} cities", before.code);
            assert_eq!(before.style, after.style, "{} style", before.code);
            assert_eq!(before.tiers, after.tiers, "{} tiers", before.code);
            assert_eq!(before.strength, after.strength, "{} strength", before.code);
        }
    }

    #[test]
    fn test_default_names_include_british_home_nation_pools() {
        let names_def = default_names_definition();

        for code in ["ENG", "SCO", "WAL", "NIR", "IE", "GB"] {
            let pool = names_def
                .pools
                .get(code)
                .unwrap_or_else(|| panic!("missing pool {code}"));
            assert!(
                !pool.first_names.is_empty(),
                "pool {code} should have first names"
            );
            assert!(
                !pool.last_names.is_empty(),
                "pool {code} should have last names"
            );
        }
    }

    fn make_import_team(id: &str, name: &str) -> Team {
        let mut team = Team::new(
            id.to_string(),
            name.to_string(),
            name[..3].to_string(),
            "England".to_string(),
            "London".to_string(),
            format!("{name} Ground"),
            25_000,
        );
        team.football_nation = "ENG".to_string();
        team
    }

    fn make_import_player(
        team_id: &str,
        id: &str,
        position: Position,
        date_of_birth: &str,
    ) -> Player {
        let mut player = Player::new(
            id.to_string(),
            format!("{id} M"),
            format!("{id} Player"),
            date_of_birth.to_string(),
            "ENG".to_string(),
            position,
            domain::player::PlayerAttributes {
                pace: 62,
                stamina: 62,
                strength: 62,
                agility: 62,
                passing: 62,
                shooting: 62,
                tackling: 62,
                dribbling: 62,
                defending: 62,
                positioning: 62,
                vision: 62,
                decisions: 62,
                composure: 62,
                aggression: 50,
                teamwork: 62,
                leadership: 50,
                handling: 20,
                reflexes: 20,
                aerial: 62,
            },
        );
        player.team_id = Some(team_id.to_string());
        player.ovr = 62;
        player.potential = 68;
        player
    }

    fn make_import_staff(id: &str, team_id: Option<&str>, role: StaffRole) -> Staff {
        let mut staff = Staff::new(
            id.to_string(),
            "Pat".to_string(),
            "Staff".to_string(),
            "1980-01-01".to_string(),
            role,
            StaffAttributes {
                coaching: 60,
                judging_ability: 60,
                judging_potential: 60,
                physiotherapy: 60,
            },
        );
        staff.nationality = "ENG".to_string();
        staff.team_id = team_id.map(str::to_string);
        staff
    }

    fn make_roster_baseline_world_without_staff() -> WorldData {
        let teams = vec![
            make_import_team("team-1", "Alpha FC"),
            make_import_team("team-2", "Beta FC"),
        ];
        let mut players = Vec::new();
        for team in &teams {
            players.push(make_import_player(
                &team.id,
                &format!("{}-gk", team.id),
                Position::Goalkeeper,
                "1998-01-01",
            ));
            players.push(make_import_player(
                &team.id,
                &format!("{}-d1", team.id),
                Position::Defender,
                "2008-01-01",
            ));
            players.push(make_import_player(
                &team.id,
                &format!("{}-m1", team.id),
                Position::Midfielder,
                "2007-01-01",
            ));
            players.push(make_import_player(
                &team.id,
                &format!("{}-f1", team.id),
                Position::Forward,
                "2006-01-01",
            ));
            for index in 0..8 {
                players.push(make_import_player(
                    &team.id,
                    &format!("{}-senior-{index}", team.id),
                    Position::Defender,
                    "1997-01-01",
                ));
            }
        }

        WorldData {
            name: "Imported Baseline".to_string(),
            description: "Missing staff import".to_string(),
            teams,
            players,
            staff: vec![],
            managers: vec![],
            league: None,
            news: vec![],
            stats: domain::stats::StatsState::default(),
            world_history: domain::world_history::WorldHistoryArchive::default(),
            metadata: WorldDataMetadata::default(),
            ..Default::default()
        }
    }

    fn make_staff_market_game(available_staff: Vec<Staff>) -> Game {
        let clock = GameClock::new(Day::from_ymd(2026, 8, 1).unwrap().noon());
        let manager = Manager::new(
            "mgr-user".to_string(),
            "Alex".to_string(),
            "Boss".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        Game::new(
            clock,
            manager,
            vec![make_import_team("team-1", "Alpha FC")],
            vec![],
            available_staff,
            vec![],
        )
    }

    #[test]
    fn normalize_imported_world_backfills_missing_team_staff_and_available_pool() {
        let mut world = make_roster_baseline_world_without_staff();

        normalize_imported_world_for_career_start(&mut world, TEST_OPENING_YEAR);

        for team in &world.teams {
            for role in [
                StaffRole::AssistantManager,
                StaffRole::Coach,
                StaffRole::Scout,
                StaffRole::Physio,
            ] {
                let count = world
                    .staff
                    .iter()
                    .filter(|staff_member| {
                        staff_member.team_id.as_deref() == Some(team.id.as_str())
                            && staff_member.role == role
                    })
                    .count();
                assert_eq!(count, 1, "{} should have exactly one {:?}", team.name, role);
            }
        }
        assert!(
            world
                .staff
                .iter()
                .all(|staff_member| staff_member.wage != 0)
        );
        assert_eq!(
            world
                .staff
                .iter()
                .filter(|staff_member| staff_member.team_id.is_none())
                .count(),
            12
        );
    }

    #[test]
    fn normalize_imported_world_floors_cash_to_sixteen_weeks_of_wages() {
        let mut world = make_roster_baseline_world_without_staff();
        world.teams[0].finance = 1_000;
        world.players[0].team_id = Some("team-1".to_string());
        world.players[0].stage_wage(5_000);
        for player in world.players.iter_mut().skip(1) {
            if player.team_id.as_deref() == Some("team-1") {
                player.stage_wage(0);
            }
        }

        normalize_imported_world_for_career_start(&mut world, TEST_OPENING_YEAR);

        let staff_wages: i64 = world
            .staff
            .iter()
            .filter(|member| member.team_id.as_deref() == Some("team-1"))
            .map(|member| i64::from(member.wage))
            .sum();
        assert!(
            staff_wages > 0,
            "imported clubs receive paid staff before the runway floor"
        );
        assert_eq!(
            world.teams[0].finance,
            (5_000 + staff_wages) * crate::finances::MIN_OPENING_RUNWAY_WEEKS
        );
    }

    #[test]
    fn normalize_imported_world_preserves_existing_staff_and_available_pool() {
        let mut world = make_roster_baseline_world_without_staff();
        world.staff = vec![
            make_import_staff(
                "assistant-existing",
                Some("team-1"),
                StaffRole::AssistantManager,
            ),
            make_import_staff("free-existing", None, StaffRole::Scout),
        ];

        normalize_imported_world_for_career_start(&mut world, TEST_OPENING_YEAR);

        assert!(
            world
                .staff
                .iter()
                .any(|staff_member| staff_member.id == "assistant-existing")
        );
        assert!(
            world
                .staff
                .iter()
                .any(|staff_member| staff_member.id == "free-existing")
        );
        // The authored free scout counts towards the market's size: the world is topped up around
        // him to three of each role.
        assert_eq!(
            world
                .staff
                .iter()
                .filter(|staff_member| staff_member.team_id.is_none())
                .count(),
            12
        );
        assert_eq!(
            world
                .staff
                .iter()
                .filter(|staff_member| staff_member.team_id.is_none()
                    && staff_member.role == StaffRole::Scout)
                .count(),
            3
        );
    }

    /// Given a market of one coach, twenty-nine days since the last monthly turnover
    /// When the daily upkeep runs
    /// Then nobody leaves (the coach is still there), and every role is filled to the size of
    ///      three (the coach's role, at one, is below half of three rounded up, two), and the
    ///      turnover date stays.
    #[test]
    fn process_available_staff_market_does_not_turn_over_before_thirty_days() {
        let initial_staff = vec![make_import_staff("free-1", None, StaffRole::Coach)];
        let mut game = make_staff_market_game(initial_staff);
        game.available_staff_market_last_activity_date = Some("2026-07-03".to_string());

        let changed = process_available_staff_market(&mut game);

        assert!(changed, "the depleted roles were filled");
        assert!(game.staff.iter().any(|member| member.id == "free-1"));
        assert_eq!(available_staff_count(&game.staff), 12);
        assert_eq!(
            game.available_staff_market_last_activity_date.as_deref(),
            Some("2026-07-03")
        );
    }

    /// Given a market of one coach, thirty days since the last monthly turnover
    /// When the daily upkeep runs
    /// Then the market is not wiped: the coach stays (a pool below its size loses nobody), it grows
    ///      to its size with priced entrants, and the turnover date is today.
    #[test]
    fn process_available_staff_market_never_wipes_after_thirty_days() {
        let initial_staff = vec![make_import_staff("free-1", None, StaffRole::Coach)];
        let mut game = make_staff_market_game(initial_staff);
        game.available_staff_market_last_activity_date = Some("2026-07-02".to_string());

        let changed = process_available_staff_market(&mut game);

        assert!(changed);
        assert_eq!(available_staff_count(&game.staff), 12);
        assert!(game.staff.iter().any(|member| member.id == "free-1"));
        assert_eq!(
            game.available_staff_market_last_activity_date.as_deref(),
            Some("2026-08-01")
        );
        assert!(
            game.staff
                .iter()
                .filter(|member| member.team_id.is_none() && member.id != "free-1")
                .all(|member| member.wage != 0)
        );
    }

    #[test]
    fn process_available_staff_market_replenishes_when_empty() {
        let mut game = make_staff_market_game(vec![]);

        let changed = process_available_staff_market(&mut game);

        assert!(changed);
        assert_eq!(
            game.staff
                .iter()
                .filter(|staff_member| staff_member.team_id.is_none())
                .count(),
            12
        );
        assert_eq!(
            game.available_staff_market_last_activity_date.as_deref(),
            Some("2026-08-01")
        );
        assert!(
            game.staff
                .iter()
                .filter(|staff_member| staff_member.team_id.is_none())
                .all(|staff_member| staff_member.wage != 0)
        );
    }

    /// Given an employed staff member still on wage 0 after the unit lock
    /// When zeros are priced (the save loader calls this)
    /// Then the closed formula fills the wage, unattached zeros are priced too,
    /// and the wage cap covers the new bill.
    #[test]
    fn backfill_zero_staff_wages_fills_zeros_when_any_employed_member_is_unpaid() {
        let mut employed = make_import_staff("coach", Some("team-1"), StaffRole::Coach);
        employed.attributes.coaching = 70;
        let mut unattached = make_import_staff("free", None, StaffRole::Scout);
        unattached.attributes.judging_ability = 80;
        unattached.attributes.judging_potential = 80;
        let mut game = make_staff_market_game(vec![employed, unattached]);
        game.teams[0].reputation = 500;
        game.teams[0].wage_budget = 1_000;

        assert!(backfill_zero_staff_wages(&mut game));
        let coach = game.staff.iter().find(|staff| staff.id == "coach").unwrap();
        let free = game.staff.iter().find(|staff| staff.id == "free").unwrap();
        assert_eq!(coach.wage, 3_600);
        assert_eq!(free.wage, 3_600);
        assert_eq!(game.teams[0].wage_budget, 3_600);
    }

    /// Given employed staff already have wages and an unattached candidate is still unpaid
    /// When the save is loaded
    /// Then the candidate is priced and no club's wage cap is lifted.
    #[test]
    fn backfill_zero_staff_wages_prices_unattached_zeros_when_employed_staff_are_already_paid() {
        let mut employed = make_import_staff("coach", Some("team-1"), StaffRole::Coach);
        employed.wage = 3_600;
        let mut unattached = make_import_staff("free", None, StaffRole::Scout);
        unattached.attributes.judging_ability = 80;
        unattached.attributes.judging_potential = 80;
        let mut game = make_staff_market_game(vec![employed, unattached]);
        game.teams[0].wage_budget = 1_000;

        assert!(backfill_zero_staff_wages(&mut game));
        assert_eq!(
            game.staff
                .iter()
                .find(|staff| staff.id == "free")
                .unwrap()
                .wage,
            3_600
        );
        assert_eq!(
            game.staff
                .iter()
                .find(|staff| staff.id == "coach")
                .unwrap()
                .wage,
            3_600
        );
        assert_eq!(game.teams[0].wage_budget, 1_000);
    }

    /// Given one club with unpaid staff and another already over its wage cap
    /// When save-load prices the unpaid zeros
    /// Then only the unpaid club's cap is lifted to the new bill.
    #[test]
    fn backfill_zero_staff_wages_lifts_the_cap_only_for_clubs_that_had_unpaid_staff() {
        let mut unpaid = make_import_staff("coach-a", Some("team-1"), StaffRole::Coach);
        unpaid.attributes.coaching = 70;
        let mut paid = make_import_staff("coach-b", Some("team-2"), StaffRole::Coach);
        paid.wage = 5_000;
        let mut game = make_staff_market_game(vec![unpaid, paid]);
        game.teams.push(make_import_team("team-2", "Beta FC"));
        game.teams[0].reputation = 500;
        game.teams[0].wage_budget = 1_000;
        game.teams[1].wage_budget = 2_000;

        assert!(backfill_zero_staff_wages(&mut game));

        let alpha = game
            .teams
            .iter()
            .find(|team| team.id == "team-1")
            .expect("alpha club");
        let beta = game
            .teams
            .iter()
            .find(|team| team.id == "team-2")
            .expect("beta club");
        assert_eq!(alpha.wage_budget, 3_600);
        assert_eq!(beta.wage_budget, 2_000);
    }

    /// Given an imported world whose employed staff already have wages and whose unattached
    /// staff are still on wage 0
    /// When the world is normalized for career start
    /// Then unattached zeros are priced, and the wage cap is not lifted.
    #[test]
    fn normalize_imported_world_prices_unattached_zero_wages_when_employed_staff_are_already_paid()
    {
        let mut world = make_roster_baseline_world_without_staff();
        let mut employed = make_import_staff("coach", Some("team-1"), StaffRole::Coach);
        employed.wage = 3_600;
        let mut unattached = make_import_staff("free", None, StaffRole::Scout);
        unattached.attributes.judging_ability = 80;
        unattached.attributes.judging_potential = 80;
        world.staff = vec![employed, unattached];
        world.teams[0].wage_budget = 1_000;

        normalize_imported_world_for_career_start(&mut world, TEST_OPENING_YEAR);

        let free = world
            .staff
            .iter()
            .find(|staff| staff.id == "free")
            .expect("unattached staff kept");
        // Scout: 1000 + max(80, 80)×20 + unattached reputation 500×2
        assert_eq!(free.wage, 3_600);
        assert_eq!(world.teams[0].wage_budget, 1_000);
    }

    /// Three clubs (so the market's size is three per role) and the unemployed scouts it holds.
    fn market_of_three_clubs_with_scouts(scouts: usize) -> Game {
        let free_scouts = (0..scouts)
            .map(|index| make_import_staff(&format!("scout-{index}"), None, StaffRole::Scout))
            .collect();
        let mut game = make_staff_market_game(free_scouts);
        game.teams.push(make_import_team("team-2", "Beta FC"));
        game.teams.push(make_import_team("team-3", "Gamma FC"));
        // Thirty days since the market last turned over: due now.
        game.available_staff_market_last_activity_date = Some("2026-07-02".to_string());
        game
    }

    fn unemployed_scouts(game: &Game) -> usize {
        game.staff
            .iter()
            .filter(|staff_member| {
                staff_member.team_id.is_none() && matches!(staff_member.role, StaffRole::Scout)
            })
            .count()
    }

    /// Given a saved turnover date nobody can read (a corrupted save)
    /// When the daily upkeep runs, and thirty days later
    /// Then the clock restarts at the first day, and a turnover runs on the thirtieth: a bad date
    ///      does not switch the turnover off for good.
    #[test]
    fn a_malformed_turnover_date_restarts_the_clock_and_the_turnover_runs() {
        let mut staff = Vec::new();
        for role in [
            StaffRole::AssistantManager,
            StaffRole::Coach,
            StaffRole::Scout,
            StaffRole::Physio,
        ] {
            for n in 0..3 {
                staff.push(make_import_staff(
                    &format!("{role:?}-{n}"),
                    None,
                    role.clone(),
                ));
            }
        }
        let before: HashSet<String> = staff.iter().map(|member| member.id.clone()).collect();
        let mut game = make_staff_market_game(staff);
        game.available_staff_market_last_activity_date = Some("not a date".to_string());

        process_available_staff_market(&mut game);

        assert_eq!(
            game.available_staff_market_last_activity_date.as_deref(),
            Some("2026-08-01")
        );
        game.clock.advance_days(30);
        process_available_staff_market(&mut game);
        let kept = game
            .staff
            .iter()
            .filter(|member| before.contains(&member.id))
            .count();
        assert_eq!(kept, 8, "a tenth left at the thirtieth day");
    }

    /// Given a market at its size (three per role, in a world of one club), thirty days since its
    ///       last turnover
    /// When the daily upkeep runs
    /// Then one person per role has left and one has arrived: eight of the twelve people stay and
    ///      four are new, and the market is back to twelve.
    #[test]
    fn a_months_turnover_replaces_a_tenth_of_each_roles_pool() {
        let mut staff = Vec::new();
        for role in [
            StaffRole::AssistantManager,
            StaffRole::Coach,
            StaffRole::Scout,
            StaffRole::Physio,
        ] {
            for n in 0..3 {
                staff.push(make_import_staff(
                    &format!("{role:?}-{n}"),
                    None,
                    role.clone(),
                ));
            }
        }
        let before: HashSet<String> = staff.iter().map(|member| member.id.clone()).collect();
        let mut game = make_staff_market_game(staff);
        game.available_staff_market_last_activity_date = Some("2026-07-02".to_string());

        assert!(process_available_staff_market(&mut game));

        assert_eq!(available_staff_count(&game.staff), 12);
        let kept = game
            .staff
            .iter()
            .filter(|member| before.contains(&member.id))
            .count();
        assert_eq!(
            kept, 8,
            "one per role left and one new person per role came"
        );
    }

    /// Given three clubs (so three scouts is the market's size) and a market with no scouts
    /// When the season ends and the manager market is topped up
    /// Then no scouts are added there: the scouts are the standing market's, kept at their size by
    ///      the daily upkeep (the old two-per-club season-end floor is gone).
    #[test]
    fn the_season_end_adds_no_scouts() {
        let mut game = market_of_three_clubs_with_scouts(0);

        replenish_manager_market(&mut game);

        assert_eq!(unemployed_scouts(&game), 0);
    }

    /// Given a market that held five scouts (above the size of three), a monthly turnover due
    /// When the daily upkeep runs
    /// Then it holds exactly three scouts: the excess and a tenth leave, and nobody is dealt to
    ///      bring it past its size.
    #[test]
    fn a_turnover_brings_an_oversized_scout_pool_down_to_its_size() {
        let mut game = market_of_three_clubs_with_scouts(5);

        assert!(process_available_staff_market(&mut game));

        assert_eq!(unemployed_scouts(&game), 3);
    }

    /// Given a market hired down to one scout, a monthly turnover due
    /// When the daily upkeep runs
    /// Then the scout is still there and the pool is back to three: a pool below its size grows
    ///      before anyone leaves it.
    #[test]
    fn a_hired_down_scout_pool_grows_back_without_losing_anyone() {
        let mut game = market_of_three_clubs_with_scouts(1);

        assert!(process_available_staff_market(&mut game));

        assert!(game.staff.iter().any(|member| member.id == "scout-0"));
        assert_eq!(unemployed_scouts(&game), 3);
    }

    /// Given an empty market, when it replenishes, then new staff have their load-time identity.
    #[test]
    fn created_staff_have_football_identity_in_market() {
        let mut game = make_staff_market_game(vec![]);
        assert!(process_available_staff_market(&mut game));
        assert!(!game.staff.is_empty());
        let mut upgraded = game.clone();
        crate::football_identity::upgrade_game_football_identities(&mut upgraded);
        for (live, loaded) in game.staff.iter().zip(&upgraded.staff) {
            assert!(!live.football_nation.is_empty());
            assert_eq!(live.football_nation, loaded.football_nation);
            assert_eq!(live.birth_country, loaded.birth_country);
        }
    }

    /// Everything that identifies the people a market brought in.
    fn market_staff(game: &Game) -> Vec<String> {
        let mut rows: Vec<String> = game
            .staff
            .iter()
            .filter(|staff_member| staff_member.team_id.is_none())
            .map(|staff_member| serde_json::to_value(staff_member).unwrap().to_string())
            .collect();
        rows.sort();
        rows
    }

    fn market_after_a_rotation(seed: u64) -> Vec<String> {
        let mut game =
            make_staff_market_game(vec![make_import_staff("free-1", None, StaffRole::Coach)]);
        game.seed = seed;
        game.available_staff_market_last_activity_date = Some("2026-07-02".to_string());
        process_available_staff_market(&mut game);
        market_staff(&game)
    }

    /// Given a full staff market due to rotate and one already employed staff member,
    /// When the market rotates, is bought out and refills on that same day,
    /// Then every hired person keeps a distinct id and the new candidates have new ids.
    #[test]
    fn a_rotated_market_bought_out_and_refilled_on_one_day_deals_new_ids() {
        let mut staff = vec![make_import_staff(
            "employed",
            Some("team-1"),
            StaffRole::Coach,
        )];
        staff.extend(
            (0..12)
                .map(|index| make_import_staff(&format!("free-{index}"), None, StaffRole::Coach)),
        );
        let mut game = make_staff_market_game(staff);
        game.seed = 7;
        game.available_staff_market_last_activity_date = Some("2026-07-02".to_string());
        let before_rotation = game.staff.len();

        assert!(process_available_staff_market(&mut game));
        assert_eq!(game.staff.len(), before_rotation);
        let club = game.teams[0].id.clone();
        for staff_member in game
            .staff
            .iter_mut()
            .filter(|staff| staff.team_id.is_none())
        {
            staff_member.team_id = Some(club.clone());
        }

        assert!(process_available_staff_market(&mut game));

        assert_eq!(available_staff_count(&game.staff), 12);
        let ids: std::collections::BTreeSet<&String> =
            game.staff.iter().map(|staff| &staff.id).collect();
        assert_eq!(ids.len(), game.staff.len(), "two people share an id");
    }

    /// Given a market that is bought out on the day it was generated,
    /// When it is regenerated the same day,
    /// Then the new batch shares no id with the people just hired from the first — the day's
    ///      stream is the same, so without a guard it would deal the same ids twice.
    #[test]
    fn a_market_emptied_and_refilled_on_one_day_deals_new_ids() {
        let mut game = make_staff_market_game(vec![]);
        game.seed = 7;
        process_available_staff_market(&mut game);
        let first_batch: std::collections::BTreeSet<String> = game
            .staff
            .iter()
            .filter(|staff_member| staff_member.team_id.is_none())
            .map(|staff_member| staff_member.id.clone())
            .collect();
        assert!(!first_batch.is_empty());
        let club = game.teams[0].id.clone();
        for staff_member in game
            .staff
            .iter_mut()
            .filter(|s| first_batch.contains(&s.id))
        {
            staff_member.team_id = Some(club.clone());
        }

        process_available_staff_market(&mut game);

        let ids: Vec<&String> = game
            .staff
            .iter()
            .map(|staff_member| &staff_member.id)
            .collect();
        let distinct: std::collections::BTreeSet<&&String> = ids.iter().collect();
        assert_eq!(distinct.len(), ids.len(), "two people share an id");
    }

    /// Given a market bought out and refilled again and again on one day,
    /// When it is refilled twenty times,
    /// Then no two people ever share an id — however many batches the day has dealt.
    #[test]
    fn a_market_refilled_twenty_times_in_one_day_never_repeats_an_id() {
        let mut game = make_staff_market_game(vec![]);
        game.seed = 7;
        let club = game.teams[0].id.clone();
        for _ in 0..20 {
            process_available_staff_market(&mut game);
            for staff_member in game.staff.iter_mut().filter(|s| s.team_id.is_none()) {
                staff_member.team_id = Some(club.clone());
            }
        }

        let ids: Vec<&String> = game.staff.iter().map(|s| &s.id).collect();
        let distinct: std::collections::BTreeSet<&&String> = ids.iter().collect();
        assert_eq!(distinct.len(), ids.len(), "two people share an id");
    }

    /// Given a save whose staff market is due to rotate,
    /// When the day is played twice from the same seed, and once from another,
    /// Then the same people are on offer, ids and all, the first two times and not the third.
    #[test]
    fn the_staff_market_rotates_the_same_way_from_the_same_seed() {
        assert_eq!(market_after_a_rotation(7), market_after_a_rotation(7));
        assert_ne!(market_after_a_rotation(7), market_after_a_rotation(8));
    }

    fn unemployed_pool_after_a_season_end(seed: u64) -> (Vec<String>, Vec<String>) {
        let mut game = make_staff_market_game(vec![]);
        game.seed = seed;
        replenish_manager_market(&mut game);
        let managers = game
            .managers
            .iter()
            .map(|manager| serde_json::to_value(manager).unwrap().to_string())
            .collect();
        (managers, market_staff(&game))
    }

    /// Given a world short of unemployed managers,
    /// When the season ends, twice from the same seed, and once from another,
    /// Then the same candidates are brought in, and other ones from another seed.
    #[test]
    fn the_manager_market_is_topped_up_the_same_way_from_the_same_seed() {
        assert_eq!(
            unemployed_pool_after_a_season_end(7),
            unemployed_pool_after_a_season_end(7)
        );
        assert_ne!(
            unemployed_pool_after_a_season_end(7),
            unemployed_pool_after_a_season_end(8)
        );
    }
}
