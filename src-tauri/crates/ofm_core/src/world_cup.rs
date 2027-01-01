//! The World Cup: a quadrennial national-team tournament played in the summer
//! break (the real-world calendar: 2022, 2026, 2030, …). The field is filled
//! from the strongest national pools in the world; nations without enough
//! players get squads synthesised as free agents, so any world can stage it.

mod daily_policy;
mod playoffs;
mod publication;
pub(crate) use daily_policy::after_matches as apply_world_cup_match_policies;
pub use daily_policy::world_cup_champion;
#[cfg(test)]
use playoffs::playoff_winners_of;
pub(crate) use playoffs::stage_world_cup_playoff_if_ready;
use playoffs::{
    announce_inter_confed_playoff, decided_playoff_winners, resolve_inter_confed_playoff,
};

use std::cell::LazyCell;
use std::collections::{BTreeMap, HashMap};

use domain::date::{Day, Moment};
use domain::league::{
    CompetitionFormat, CompetitionScope, CompetitionType, FixtureCompetition, FixtureStatus,
    GroupState, League, StandingEntry, sort_standings,
};
use domain::national_team::NationalTeam;
use domain::news::{NewsArticle, NewsCategory};
use domain::player::Player;
#[cfg(test)]
use domain::world_history::WorldCupHostRecord;
use rand::seq::SliceRandom;
use rand::{Rng, RngExt};

use crate::game::Game;
use crate::group_stage::GroupStageConfig;
use crate::nations;
use crate::schedule::round_robin_matchdays;
use crate::seed::WorldCupStream;

/// A World Cup format preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldCupFormat {
    pub field: usize,
    pub qualifiers_per_group: u32,
    pub best_third_qualifiers: u32,
}

/// The 2026 format: 48 teams in 12 groups; top two per group plus the eight
/// best third-placed teams reach a round of 32.
pub const FORMAT_48: WorldCupFormat = WorldCupFormat {
    field: 48,
    qualifiers_per_group: 2,
    best_third_qualifiers: 8,
};

/// The 1998–2022 format: 32 teams in 8 groups; top two reach a round of 16.
pub const FORMAT_32: WorldCupFormat = WorldCupFormat {
    field: 32,
    qualifiers_per_group: 2,
    best_third_qualifiers: 0,
};

/// A compact format for small worlds: 16 teams in 4 groups; top two reach the
/// quarterfinals.
pub const FORMAT_16: WorldCupFormat = WorldCupFormat {
    field: 16,
    qualifiers_per_group: 2,
    best_third_qualifiers: 0,
};

/// Squads synthesised or topped up reach this size.
pub(crate) const TOPPED_UP_POOL: usize = 18;
/// Days between group matchdays — the tournament must fit the summer break.
const GROUP_MATCHDAY_GAP_DAYS: i64 = 2;
/// Days between knockout rounds, kept tight so the finals fit a real ~5-week
/// World Cup window.
const KNOCKOUT_GAP_DAYS: u32 = 3;
pub(crate) const FINALS_MATCHES_PER_DAY: u32 = 4;

/// World Cups take place in the summers of 2022, 2026, 2030, …
pub fn is_world_cup_summer(year: i32) -> bool {
    year.rem_euclid(4) == 2
}

/// Whether a competition is a World Cup (a national-team tournament).
pub fn is_world_cup_competition(competition: &League) -> bool {
    competition.kind == CompetitionType::InternationalNation
        && competition.scope == CompetitionScope::International
}

pub(crate) fn is_world_cup_finals(cup: &League) -> bool {
    is_world_cup_competition(cup) && !is_world_cup_qualifying(cup) && !is_world_cup_playoff(cup)
}

/// Whether `cup` is World Cup finals with a match still to come on `today` or later.
pub(crate) fn finals_are_still_to_play(cup: &League, today: &str) -> bool {
    is_world_cup_finals(cup)
        && cup.fixtures.iter().any(|fixture| {
            fixture.status == FixtureStatus::Scheduled && fixture.date.as_str() >= today
        })
}

/// The finals' planned last day, including knockout rounds not yet drawn. Actual round dates
/// take precedence as they appear, so postponements update the reservation.
pub(crate) fn finals_period(cup: &League) -> Option<(Day, Day)> {
    if !is_world_cup_finals(cup) {
        return None;
    }
    let dates: Vec<_> = cup
        .fixtures
        .iter()
        .filter_map(|f| Day::parse_lenient(&f.date))
        .collect();
    let first = *dates.iter().min()?;
    let mut last = *dates.iter().max()?;
    let mut entrants = match cup.knockout_rounds.last() {
        Some(round) => round.fixture_ids.len() + round.bye_team_ids.len(),
        None => crate::group_stage::knockout_qualifiers(cup).len(),
    };
    while entrants >= 2 {
        let (byes, ties, days) =
            crate::schedule::knockout_round_shape(entrants, cup.rules.knockout_matches_per_day)?;
        if ties == 0 || days == 0 {
            break;
        }
        let offset = i64::from(cup.rules.knockout_round_gap_days) + i64::try_from(days - 1).ok()?;
        last = last.checked_add_days(offset)?;
        entrants = byes + ties;
    }
    Some((first, last))
}

/// The nation a player counts for: the one he plays for, or his nationality where none is known.
pub(crate) fn nation_of(player: &Player) -> &str {
    if player.football_nation.is_empty() {
        &player.nationality
    } else {
        &player.football_nation
    }
}

/// Every nation's players, found in one pass, each nation's in the order of `players`.
type NationalPools<'a> = BTreeMap<&'a str, Vec<&'a Player>>;

fn national_pools(players: &[Player]) -> NationalPools<'_> {
    let mut pools = NationalPools::new();
    for player in players {
        pools.entry(nation_of(player)).or_default().push(player);
    }
    pools
}

/// The strength of nation `code`, which has no players when `pools` does not list it.
fn strength_in(pools: &NationalPools, code: &str) -> f64 {
    let pool = pools.get(code).map(Vec::as_slice).unwrap_or_default();
    crate::national_team::nation_strength(pool)
}

/// `codes` by `score`, highest first, ties by code. Each nation is scored once, not at every
/// comparison: a score can mean picking and rating an eleven.
fn strongest_first(codes: &[String], score: impl Fn(&str) -> f64) -> Vec<String> {
    let mut scored: Vec<(f64, &String)> = codes.iter().map(|code| (score(code), code)).collect();
    scored.sort_by(|(left_score, left), (right_score, right)| {
        right_score
            .total_cmp(left_score)
            .then_with(|| left.cmp(right))
    });
    scored.into_iter().map(|(_, code)| code.clone()).collect()
}

/// Pick the World Cup field, balanced across confederations like a real
/// tournament: each region gets a berth share (largest-remainder, via
/// [`berths_by_region`]) and contributes its strongest nations. A
/// confederation-balanced field keeps the FIFA draw's per-group caps
/// satisfiable and the bracket realistic.
fn select_field(game: &Game, format: &WorldCupFormat) -> Vec<String> {
    let pools = national_pools(&game.players);

    // Candidate nations by region (catalog guarantees coverage in empty worlds).
    let mut candidate_codes: Vec<String> = pools.keys().map(|code| (*code).to_string()).collect();
    for nation in nations::NATION_CATALOG {
        candidate_codes.push(nation.code.to_string());
    }
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut by_region: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for code in candidate_codes {
        if !seen.insert(code.clone()) {
            continue;
        }
        by_region
            .entry(region_of_code(game, &code))
            .or_default()
            .push(code);
    }
    for codes in by_region.values_mut() {
        *codes = strongest_first(codes, |code| strength_in(&pools, code));
    }

    let counts: BTreeMap<String, usize> = by_region
        .iter()
        .map(|(region, codes)| (region.clone(), codes.len()))
        .collect();
    let berths = berths_by_region(format.field, &counts);

    let mut field: Vec<String> = Vec::new();
    for (region, codes) in &by_region {
        let take = berths.get(region).copied().unwrap_or(0);
        field.extend(codes.iter().take(take).cloned());
    }
    field.truncate(format.field);
    field
}

fn national_team_id(code: &str) -> String {
    format!("nt-{}", code.to_lowercase())
}

/// Real-world World Cup hosts (and the known near-future editions), so a
/// generated world honours actual history for these years and never reuses a
/// recent real host when awarding new ones.
const REAL_WORLD_HOSTS: &[(u32, &str)] = &[
    (1930, "UY"),
    (1934, "IT"),
    (1938, "FR"),
    (1950, "BR"),
    (1954, "CH"),
    (1958, "SE"),
    (1962, "CL"),
    (1966, "ENG"),
    (1970, "MX"),
    (1974, "DE"),
    (1978, "AR"),
    (1982, "ES"),
    (1986, "MX"),
    (1990, "IT"),
    (1994, "US"),
    (1998, "FR"),
    (2002, "JP"),
    (2006, "DE"),
    (2010, "ZA"),
    (2014, "BR"),
    (2018, "RU"),
    (2022, "QA"),
    (2026, "US"),
    (2030, "ES"),
    (2034, "SA"),
];

/// The host nation code for a World Cup `year`: a host the game awarded, else
/// the real-world host where known.
pub(crate) fn host_for_year(game: &Game, year: i32) -> Option<String> {
    let year = year as u32;
    game.world_history
        .world_cup_host(year)
        .map(str::to_string)
        .or_else(|| {
            REAL_WORLD_HOSTS
                .iter()
                .find(|(host_year, _)| *host_year == year)
                .map(|(_, code)| code.to_string())
        })
}

/// Initial ranking points for a nation with the given strength: a neutral base
/// lifted by it, so a fresh world's pots reflect strength before any results
/// have moved the ranking.
fn seed_points_for(strength: f64) -> f64 {
    1000.0 + strength * 10.0
}

/// Seed world-ranking points (from strength) for any field nation that has not
/// been ranked yet. Existing ranking points are left untouched so accumulated
/// results are preserved across tournaments.
fn seed_world_ranking(game: &mut Game, field: &[String]) {
    let pools = national_pools(&game.players);
    for code in field {
        game.world_history
            .seed_ranking(code, seed_points_for(strength_in(&pools, code)));
    }
}

/// Order nation `codes` by world ranking, strongest first, falling back to
/// strength for any nation not yet ranked.
pub(crate) fn ranked_field(game: &Game, codes: &[String]) -> Vec<String> {
    // Built only for an unranked nation. By the draw the whole field has been ranked, so nobody is
    // rated again there.
    let pools = LazyCell::new(|| national_pools(&game.players));
    strongest_first(codes, |code| {
        game.world_history
            .ranking_points(code)
            .unwrap_or_else(|| seed_points_for(strength_in(&pools, code)))
    })
}

/// Confederation cap for one World Cup group: at most one team per confederation
/// except UEFA (`europe`), where up to two may share a group.
fn confederation_cap(region: &str) -> usize {
    if region == "europe" { 2 } else { 1 }
}

/// Whether `code` may be added to `group` without breaching the confederation
/// cap. Regions come from a precomputed map so the draw honours the same
/// (possibly world-overridden) confederation classification as qualifying.
fn group_admits(group: &[String], code: &str, regions: &HashMap<String, String>) -> bool {
    let region = regions.get(code).map(String::as_str).unwrap_or_default();
    let cap = confederation_cap(region);
    group
        .iter()
        .filter(|other| regions.get(*other).map(String::as_str) == Some(region))
        .count()
        < cap
}

/// Place each team of one pot into a distinct group (one per group) without
/// breaching the confederation cap, by backtracking. Returns whether it found a
/// full assignment.
///
/// A team is only placed when the groups after it can still each take one of the teams left,
/// so the search never backs out of a dead end it could have seen coming. That used to be
/// unbounded: a pot the caps cannot place was searched through every order the earlier groups
/// allow, up to g! for g groups (12! is about 4.8 × 10⁸ for a 48-team field), per shuffle.
/// The check only prunes branches with no complete placement, so the
/// placement found is the one the full search found, and a seed draws the same groups.
fn place_pot(
    pot: &[String],
    used: &mut [bool],
    group_index: usize,
    groups: &mut [Vec<String>],
    regions: &HashMap<String, String>,
) -> bool {
    if group_index == groups.len() {
        return true;
    }
    for (i, code) in pot.iter().enumerate() {
        if used[i] || !group_admits(&groups[group_index], code, regions) {
            continue;
        }
        used[i] = true;
        if can_fill_groups_from(pot, used, group_index + 1, groups, regions) {
            groups[group_index].push(code.clone());
            if place_pot(pot, used, group_index + 1, groups, regions) {
                return true;
            }
            groups[group_index].pop();
        }
        used[i] = false;
    }
    false
}

/// Whether the pot's unused teams can fill every group from `first_group` on, one team each,
/// within the cap: a perfect matching between those groups and those teams. Each group takes
/// exactly one team from a pot, so whether a team fits a group depends only on what the group
/// already holds, and Kuhn's augmenting paths decide it in polynomial time.
fn can_fill_groups_from(
    pot: &[String],
    used: &[bool],
    first_group: usize,
    groups: &[Vec<String>],
    regions: &HashMap<String, String>,
) -> bool {
    let open = &groups[first_group..];
    match_pot(pot, used, open, regions).iter().flatten().count() == open.len()
}

/// Each team gets the index of its group, or None if it is already used or unmatched.
fn match_pot(
    pot: &[String],
    used: &[bool],
    groups: &[Vec<String>],
    regions: &HashMap<String, String>,
) -> Vec<Option<usize>> {
    let fits: Vec<Vec<usize>> = groups
        .iter()
        .map(|group| {
            (0..pot.len())
                .filter(|&team| !used[team] && group_admits(group, &pot[team], regions))
                .collect()
        })
        .collect();
    let mut team_taken_by = vec![None; pot.len()];
    for group in 0..groups.len() {
        let mut visited = vec![false; pot.len()];
        claim_a_team(group, &fits, &mut team_taken_by, &mut visited);
    }
    team_taken_by
}

/// Kuhn's augmenting step: give `group` a team that fits it, moving the team's current group
/// to another fitting team if it has one.
fn claim_a_team(
    group: usize,
    fits: &[Vec<usize>],
    team_taken_by: &mut [Option<usize>],
    visited: &mut [bool],
) -> bool {
    for &team in &fits[group] {
        if visited[team] {
            continue;
        }
        visited[team] = true;
        let reassigned = match team_taken_by[team] {
            None => true,
            Some(holder) => claim_a_team(holder, fits, team_taken_by, visited),
        };
        if reassigned {
            team_taken_by[team] = Some(group);
            return true;
        }
    }
    false
}

/// A successful short draw used the first eligible group still missing a team
/// from this pot. Keep that order unless a later team needs an earlier slot.
fn short_pot_targets(
    pot: &[String],
    groups: &[Vec<String>],
    regions: &HashMap<String, String>,
) -> Option<Vec<usize>> {
    let mut targets = Vec::with_capacity(pot.len());
    for code in pot {
        let group = (0..groups.len())
            .find(|g| !targets.contains(g) && group_admits(&groups[*g], code, regions))?;
        targets.push(group);
    }
    Some(targets)
}

/// Preserve the order of successful draws. Only the last attempt can relax the limits.
fn try_draw_pot(
    pot: &[String],
    groups: &mut [Vec<String>],
    regions: &HashMap<String, String>,
    last_draw: bool,
) -> bool {
    let mut used = vec![false; pot.len()];
    if pot.len() == groups.len() {
        let placed = place_pot(pot, &mut used, 0, groups, regions);
        if placed || !last_draw {
            return placed;
        }
    } else if let Some(targets) = short_pot_targets(pot, groups, regions) {
        for (code, group) in pot.iter().zip(targets) {
            groups[group].push(code.clone());
        }
        return true;
    }

    // A maximum matching leaves the fewest teams over the limit. Each unmatched
    // team still has a distinct place because no pot exceeds the group count.
    let targets = match_pot(pot, &used, groups, regions);
    if !last_draw && targets.contains(&None) {
        return false;
    }
    let mut open = (0..groups.len()).filter(|group| !targets.contains(&Some(*group)));
    for (code, &target) in pot.iter().zip(&targets) {
        if let Some(group) = target.or_else(|| open.next()) {
            groups[group].push(code.clone());
        }
    }
    true
}

/// Draw one nation per pot into each group, with the host seeded in pot one.
/// Only the last pot can be short. Keep the confederation limits whenever possible.
fn draw_world_cup_groups(
    game: &Game,
    field_codes: &[String],
    host_code: Option<&str>,
    rng: &mut impl Rng,
) -> Vec<Vec<String>> {
    const GROUP_SIZE: usize = domain::league::DEFAULT_GROUP_SIZE as usize;
    let mut ranked = ranked_field(game, field_codes);
    // The host is seeded into Pot 1 regardless of its ranking.
    if let Some(host) = host_code
        && let Some(position) = ranked.iter().position(|code| code == host)
    {
        let host = ranked.remove(position);
        ranked.insert(0, host);
    }
    // Confederation per nation, resolved once via the world's region map (which
    // honours league-defined overrides), shared by every cap check below.
    let regions: HashMap<String, String> = ranked
        .iter()
        .map(|code| (code.clone(), region_of_code(game, code)))
        .collect();
    // Round up so every team lands in a group: a field that is not a multiple of
    // four yields a few groups of three rather than silently dropping teams.
    let group_count = crate::group_stage::group_count(ranked.len(), GROUP_SIZE);
    // A failed search rules out every order of this pot. Only a fresh draw of
    // the earlier pots can change which groups are open to its teams.
    const MAX_DRAWS: usize = 64;
    let mut groups = vec![Vec::new(); group_count];
    'draw: for attempt in 1..=MAX_DRAWS {
        for entrants in ranked.chunks(group_count) {
            let mut pot = entrants.to_vec();
            pot.shuffle(rng);
            if !try_draw_pot(&pot, &mut groups, &regions, attempt == MAX_DRAWS) {
                groups.iter_mut().for_each(Vec::clear);
                continue 'draw;
            }
        }
        break;
    }
    groups
}

/// Top up thin national pools with generated free agents and (re)build the
/// national-team squads for every nation in the field.
fn prepare_national_squads(game: &mut Game, field: &[String]) {
    let today = game.clock.today();
    let current_year = today.year() as u32;
    let pool_sizes: Vec<usize> = {
        let pools = national_pools(&game.players);
        let size_of = |code: &String| pools.get(code.as_str()).map_or(0, Vec::len);
        field.iter().map(size_of).collect()
    };
    let mut rng = game.rng_today("national-pool");
    for (code, have) in field.iter().zip(pool_sizes) {
        for slot in have..TOPPED_UP_POOL {
            let mut agent =
                crate::generator::generate_national_team_player(code, slot, current_year, &mut rng);
            agent.note_without_a_club(&today.to_iso());
            game.players.push(agent);
        }
    }

    let pools = national_pools(&game.players);
    for code in field {
        let pool = pools
            .get(code.as_str())
            .map(Vec::as_slice)
            .unwrap_or_default();
        let squad_player_ids: Vec<String> = crate::national_team::called_up(pool)
            .into_iter()
            .map(|player| player.id.clone())
            .collect();

        let nation_name_key = Some(format!("nations.{}", code.to_lowercase()));
        if let Some(team) = game
            .national_teams
            .iter_mut()
            .find(|team| &team.football_nation == code)
        {
            team.squad_player_ids = squad_player_ids;
            if team.name_key.is_none() {
                team.name_key = nation_name_key;
            }
        } else {
            let mut team = NationalTeam::new(
                national_team_id(code),
                nations::nation_display_name(code),
                code.clone(),
                nations::nation_by_code(code).map(|nation| nation.region_id.to_string()),
            );
            team.squad_player_ids = squad_player_ids;
            team.name_key = nation_name_key;
            game.national_teams.push(team);
        }
    }
}

/// Schedule a World Cup for the summer beginning at `kickoff` when the year is
/// a World Cup year and none is already running. Returns whether one was
/// scheduled.
pub fn schedule_world_cup_if_due(game: &mut Game, kickoff: Moment) -> bool {
    if !is_world_cup_summer(kickoff.day().year()) {
        return false;
    }
    if game.competitions.iter().any(is_world_cup_competition) {
        return false;
    }
    schedule_world_cup(game, kickoff, &FORMAT_48);
    true
}

/// Schedule a World Cup with an explicit format (48 by default; 32 and 16
/// reproduce the older tournaments). The field is chosen by ranking.
pub fn schedule_world_cup(game: &mut Game, kickoff: Moment, format: &WorldCupFormat) {
    schedule_world_cup_with_field(game, kickoff, format, None);
}

/// Schedule a World Cup, optionally with a pre-determined field (e.g. from
/// qualifying). When `predetermined_field` is `None` the field is chosen by
/// ranking the strongest nations.
pub fn schedule_world_cup_with_field(
    game: &mut Game,
    kickoff: Moment,
    format: &WorldCupFormat,
    predetermined_field: Option<Vec<String>>,
) {
    let published = crate::national_team::published_tournament_fixtures(game);
    let year = kickoff.day().year();
    schedule_world_cup_with_history(game, year, kickoff, format, predetermined_field, &published);
}

/// `year` names the edition and picks its host. It is the year of `kickoff`, except for finals drawn
/// in the last days of December.
pub(crate) fn schedule_world_cup_with_history(
    game: &mut Game,
    year: i32,
    kickoff: Moment,
    format: &WorldCupFormat,
    predetermined_field: Option<Vec<String>>,
    published: &std::collections::BTreeSet<(String, String)>,
) {
    let host_code = host_for_year(game, year);
    let mut field = predetermined_field.unwrap_or_else(|| select_field(game, format));
    if field.len() < 4 {
        return;
    }
    // The host auto-qualifies: ensure it is in the field, displacing the
    // genuinely weakest entrant (by ranking) if the field is already full so the
    // size stays constant.
    if let Some(host) = host_code.as_deref()
        && !field.iter().any(|code| code == host)
    {
        if field.len() >= format.field
            && let Some(weakest) = ranked_field(game, &field).pop()
            && let Some(position) = field.iter().position(|code| code == &weakest)
        {
            field.remove(position);
        }
        field.push(host.to_string());
    }
    prepare_national_squads(game, &field);
    seed_world_ranking(game, &field);

    // FIFA draw: pots seeded by world ranking (host into Pot 1), one team per
    // confederation per group except UEFA (≤2). Deterministic per cup year.
    let mut draw_rng = game.world_cup_rng(WorldCupStream::Draw, year);
    let group_ids: Vec<Vec<String>> =
        draw_world_cup_groups(game, &field, host_code.as_deref(), &mut draw_rng)
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|code| national_team_id_for(game, code))
                    .collect()
            })
            .collect();

    let mut cup = crate::group_stage::generate_group_knockout_cup_with_groups(
        &format!("World Cup {year}"),
        year as u32,
        &group_ids,
        kickoff,
        CompetitionType::InternationalNation,
        CompetitionScope::International,
        &GroupStageConfig {
            group_size: domain::league::DEFAULT_GROUP_SIZE,
            legs: 1,
            matchday_gap_days: GROUP_MATCHDAY_GAP_DAYS,
            qualifiers_per_group: format.qualifiers_per_group,
            best_third_qualifiers: format.best_third_qualifiers,
            knockout_round_gap_days: KNOCKOUT_GAP_DAYS,
            max_concurrent_matches_per_day: Some(FINALS_MATCHES_PER_DAY as usize),
            knockout_matches_per_day: FINALS_MATCHES_PER_DAY,
        },
    );
    // Sort after every club competition in browsing lists.
    cup.priority = 10_000;
    cup.name_key = Some("tournaments.competitions.worldCup".to_string());
    publication::publish_with_history(game, cup, published);

    publication::announce_finals(game, year, field.len(), kickoff.day());
}

// ---------------------------------------------------------------------------
// Qualifying
// ---------------------------------------------------------------------------

const QUALIFYING_COMPETITION_PREFIX: &str = "world-cup-qualifying-";
const PLAYOFF_COMPETITION_PREFIX: &str = "world-cup-playoff-";
/// Maximum nations per qualifying group in a compressed single-season campaign;
/// a single round robin of this size fits the five international windows.
const QUALIFYING_GROUP_SIZE: usize = 6;
/// Maximum nations per group in a full two-season campaign, where groups play
/// home-and-away legs.
const FULL_CAMPAIGN_GROUP_SIZE: usize = 5;
/// Matchdays one international window hosts in a full campaign — real FIFA
/// windows fit two matches each.
const MATCHDAYS_PER_WINDOW: usize = 2;
/// Confederations that play one all-play-all league (CONMEBOL's real format,
/// and the natural shape for tiny OFC) in a full campaign, provided the double
/// round robin fits the campaign's matchday slots.
const SINGLE_LEAGUE_CONFEDERATIONS: &[&str] = &["conmebol", "ofc"];

/// Whether a competition is a World Cup qualifying campaign.
pub fn is_world_cup_qualifying(competition: &League) -> bool {
    competition.id.starts_with(QUALIFYING_COMPETITION_PREFIX)
}

/// Whether a competition is the inter-confederation playoff for the final
/// World Cup berths.
pub fn is_world_cup_playoff(competition: &League) -> bool {
    competition.id.starts_with(PLAYOFF_COMPETITION_PREFIX)
}

/// A season "leads into" a World Cup when the following summer is a cup summer.
pub fn season_leads_into_world_cup(season_start: Day) -> bool {
    is_world_cup_summer(season_start.year() + 1)
}

/// A season "starts" World Cup qualifying when the cup is two summers away:
/// the full campaign spans this season and the next, home and away.
pub fn season_starts_world_cup_qualifying(season_start: Day) -> bool {
    is_world_cup_summer(season_start.year() + 2)
}

fn national_team_id_for(game: &Game, code: &str) -> String {
    game.national_teams
        .iter()
        .find(|team| team.football_nation == code)
        .map(|team| team.id.clone())
        .unwrap_or_else(|| national_team_id(code))
}

pub(crate) fn nation_code_of_national_team(team_id: &str) -> String {
    team_id
        .strip_prefix("nt-")
        .map(|code| code.to_uppercase())
        .unwrap_or_else(|| team_id.to_string())
}

fn region_of_code(game: &Game, code: &str) -> String {
    game.region_for_country(code)
}

/// The FIFA confederation of a nation code: its (override-aware) region folded
/// into the six real confederations. World Cup qualifying and berth quotas
/// group by confederation, so the catalog's split Americas qualify as CONCACAF.
fn confederation_of_code(game: &Game, code: &str) -> String {
    nations::confederation_of_region(&region_of_code(game, code)).to_string()
}

/// Candidate nations grouped by confederation: every world nation with players
/// plus the catalog nations, deduped. The catalog's split Americas qualify
/// together as CONCACAF, so each confederation's campaign is a single pool.
fn qualifying_candidates_by_confederation(game: &Game) -> BTreeMap<String, Vec<String>> {
    let pools = national_pools(&game.players);
    let mut codes: Vec<String> = pools.keys().map(|code| (*code).to_string()).collect();
    for nation in nations::NATION_CATALOG {
        codes.push(nation.code.to_string());
    }

    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut by_confederation: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for code in codes {
        if !seen.insert(code.clone()) {
            continue;
        }
        by_confederation
            .entry(confederation_of_code(game, &code))
            .or_default()
            .push(code);
    }
    by_confederation
}

/// Allocate `field_size` World Cup berths across regions, proportional to how
/// many nations each region has (largest-remainder method), at least one berth
/// per region with a nation, capped at each region's nation count.
pub fn berths_by_region(
    field_size: usize,
    nations_by_region: &BTreeMap<String, usize>,
) -> BTreeMap<String, usize> {
    let regions: Vec<(String, usize)> = nations_by_region
        .iter()
        .filter(|(_, count)| **count > 0)
        .map(|(region, count)| (region.clone(), *count))
        .collect();
    let total: usize = regions.iter().map(|(_, count)| count).sum();
    if total == 0 || field_size == 0 {
        return BTreeMap::new();
    }

    let mut berths: BTreeMap<String, usize> = BTreeMap::new();

    // More regions than berths: one berth each to the largest regions.
    if field_size <= regions.len() {
        let mut sorted = regions;
        sorted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        for (region, _) in sorted.into_iter().take(field_size) {
            berths.insert(region, 1);
        }
        return berths;
    }

    let mut allocated = 0usize;
    let mut remainders: Vec<(String, f64)> = Vec::new();
    for (region, count) in &regions {
        let exact = field_size as f64 * *count as f64 / total as f64;
        let base = (exact.floor() as usize).max(1).min(*count);
        berths.insert(region.clone(), base);
        allocated += base;
        remainders.push((region.clone(), exact - exact.floor()));
    }
    remainders.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    while allocated > field_size {
        if let Some((region, _)) = remainders
            .iter()
            .rev()
            .find(|(r, _)| berths.get(r).copied().unwrap_or(0) > 1)
        {
            *berths.get_mut(region).unwrap() -= 1;
            allocated -= 1;
        } else {
            break;
        }
    }
    let mut index = 0usize;
    let guard = remainders.len() * (field_size + 1);
    while allocated < field_size && index < guard {
        let (region, _) = &remainders[index % remainders.len()];
        let cap = *nations_by_region.get(region).unwrap_or(&0);
        if berths.get(region).copied().unwrap_or(0) < cap {
            *berths.entry(region.clone()).or_insert(0) += 1;
            allocated += 1;
        }
        index += 1;
    }
    berths
}

/// Real FIFA 2026 direct World Cup berths per confederation (46 of 48; the
/// final two are decided by the inter-confederation playoff).
const WORLD_CUP_DIRECT_BERTHS: &[(&str, usize)] = &[
    ("uefa", 16),
    ("caf", 9),
    ("afc", 8),
    ("conmebol", 6),
    ("concacaf", 6),
    ("ofc", 1),
];

/// Slots filled by the inter-confederation playoff (the 47th and 48th teams).
const INTER_CONFED_PLAYOFF_SPOTS: usize = 2;

/// Direct (non-playoff) World Cup berths per confederation, starting from the
/// real FIFA quota and adapting to the world's actual entrant counts: a
/// confederation can never earn more direct berths than it has entrants, and any
/// resulting shortfall is redistributed to confederations that still have spare
/// entrants, largest-quota first. The directs sum to the quota total (46) when
/// enough nations exist. The host (handled by the caller) occupies one of its
/// confederation's slots — it does not change the per-confederation counts.
fn direct_berths(entrants_by_confed: &BTreeMap<String, usize>) -> BTreeMap<String, usize> {
    let target: usize = WORLD_CUP_DIRECT_BERTHS.iter().map(|(_, n)| n).sum();
    let entrants_of = |confed: &str| entrants_by_confed.get(confed).copied().unwrap_or(0);

    let mut berths: BTreeMap<String, usize> = BTreeMap::new();
    for (confed, quota) in WORLD_CUP_DIRECT_BERTHS {
        berths.insert(confed.to_string(), (*quota).min(entrants_of(confed)));
    }
    let mut allocated: usize = berths.values().sum();

    // Redistribute the shortfall (from confederations short of entrants) to those
    // with spare capacity, in quota order so the biggest confederations absorb it.
    while allocated < target {
        let mut progressed = false;
        for (confed, _) in WORLD_CUP_DIRECT_BERTHS {
            if allocated >= target {
                break;
            }
            let current = berths.get(*confed).copied().unwrap_or(0);
            if current < entrants_of(confed) {
                berths.insert(confed.to_string(), current + 1);
                allocated += 1;
                progressed = true;
            }
        }
        if !progressed {
            break; // not enough entrants anywhere to reach the quota total
        }
    }
    berths
}

/// Matchday slots a full campaign offers across `window_count` windows:
/// [`MATCHDAYS_PER_WINDOW`] per window, minus the final window, which belongs
/// to the inter-confederation playoff. The scheduling and rollover-continue
/// paths must agree on this layout, so both derive it here.
fn full_campaign_slots(window_count: usize) -> usize {
    window_count.saturating_sub(1) * MATCHDAYS_PER_WINDOW
}

/// The campaign slot a group's `matchday` occupies. Slots run across the
/// campaign's windows ([`MATCHDAYS_PER_WINDOW`] per window in a full campaign,
/// one in a compressed season); each group's schedule is back-loaded so every
/// campaign finishes together on the last slot — short campaigns (a two-leg
/// OFC tie, a six-matchday group) start later, long ones (CONMEBOL's
/// eighteen-round league) span the whole run, mirroring the real staggered
/// starts.
fn campaign_slot(matchday: u32, group_matchdays: usize, campaign_slots: usize) -> usize {
    let index = (matchday as usize).saturating_sub(1);
    (campaign_slots.saturating_sub(group_matchdays) + index).min(campaign_slots.saturating_sub(1))
}

/// Date every `(slot, fixture)` entry: slot `s` opens on day
/// `(s % matchdays_per_window) * block` of window `s / matchdays_per_window`,
/// and a slot's matches fan out across its `block`-day share of the window span
/// so no single calendar day is swamped. Deterministic: entries are ordered by
/// `(slot, fixture id)` before day assignment.
fn date_fixtures_into_slots(
    entries: &mut [(usize, domain::league::Fixture)],
    window_dates: &[String],
    matchdays_per_window: usize,
) {
    use std::collections::BTreeMap;
    if window_dates.is_empty() {
        return;
    }
    let per_window = matchdays_per_window.max(1);
    let span = crate::national_team::INTERNATIONAL_WINDOW_SPAN_DAYS;
    let block = (span / per_window as i64).max(1);

    let mut per_slot: BTreeMap<usize, i64> = BTreeMap::new();
    for (slot, _) in entries.iter() {
        *per_slot.entry(*slot).or_default() += 1;
    }

    entries.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.id.cmp(&b.1.id)));

    let mut seen: BTreeMap<usize, i64> = BTreeMap::new();
    for (slot, fixture) in entries.iter_mut() {
        let window = (*slot / per_window).min(window_dates.len() - 1);
        let Some(base) = Day::parse_lenient(&window_dates[window]) else {
            continue;
        };
        let sub = (*slot % per_window) as i64;
        let count = per_slot.get(slot).copied().unwrap_or(1);
        let per_day = ((count + block - 1) / block).max(1);
        let index = seen.entry(*slot).or_default();
        let offset = sub * block + (*index / per_day).min(block - 1);
        *index += 1;
        fixture.date = base.add_days(offset).to_iso();
    }
}

/// The international windows of the season starting in `start_year`'s August —
/// window dates are fixed calendar days, so a campaign scheduled two seasons
/// ahead can date its second half exactly (and the intermediate rollover
/// re-anchors it anyway).
fn season_window_dates(start_year: i32) -> Vec<String> {
    let start = crate::schedule::fixture_start_or_now(&format!("{start_year}-08-01"));
    crate::national_team::international_window_dates(start.day())
}

/// Schedule World Cup qualifying for `wc_year` across the season's
/// international windows. When the cup is two summers away (a **full
/// campaign**), confederations play their real formats home and away —
/// CONMEBOL one all-play-all league, the rest groups of up to
/// [`FULL_CAMPAIGN_GROUP_SIZE`] — across both seasons' windows, two matchdays
/// per window, with the final window kept free for the inter-confederation
/// playoff. When only one season remains (a fresh save starting late), the
/// campaign is **compressed**: single-leg groups of up to
/// [`QUALIFYING_GROUP_SIZE`], one matchday per window, as before. National
/// squads are prepared for every candidate nation.
pub fn schedule_world_cup_qualifying(game: &mut Game, wc_year: i32, window_dates: &[String]) {
    let published = crate::national_team::published_tournament_fixtures(game);
    schedule_world_cup_qualifying_with_history(game, wc_year, window_dates, &published);
}

pub(crate) fn schedule_world_cup_qualifying_with_history(
    game: &mut Game,
    wc_year: i32,
    window_dates: &[String],
    published: &std::collections::BTreeSet<(String, String)>,
) {
    if window_dates.is_empty() {
        return;
    }
    let candidates = qualifying_candidates_by_confederation(game);
    let all_codes: Vec<String> = candidates.values().flatten().cloned().collect();
    if all_codes.len() < 4 {
        return;
    }
    prepare_national_squads(game, &all_codes);

    let publication::QualifyingWindows {
        full_campaign,
        dates: campaign_windows,
        matches_per_window: matchdays_per_window,
        slots: campaign_slots,
        group_size,
        legs,
    } = publication::qualifying_windows(wc_year, window_dates);

    let mut competition = publication::qualifying_competition(wc_year);
    let competition_id = competition.id.clone();

    let base_date = crate::schedule::fixture_start_or_now(&window_dates[0]);

    let mut participant_ids: Vec<String> = Vec::new();
    let mut dated_fixtures: Vec<(usize, domain::league::Fixture)> = Vec::new();
    for (confederation, codes) in &candidates {
        // A single-league confederation plays one all-play-all table when its
        // double round robin fits the campaign; everyone else plays groups.
        let single_league = full_campaign
            && SINGLE_LEAGUE_CONFEDERATIONS.contains(&confederation.as_str())
            && round_robin_matchdays(codes.len(), legs as usize) <= campaign_slots;
        let group_count = if single_league {
            1
        } else {
            crate::group_stage::group_count(codes.len(), group_size)
        };
        let mut groups: Vec<Vec<String>> = vec![Vec::new(); group_count];
        for (index, code) in codes.iter().enumerate() {
            groups[index % group_count].push(code.clone());
        }

        for (group_index, group_codes) in groups.iter().enumerate() {
            if group_codes.len() < 2 {
                continue;
            }
            let team_ids: Vec<String> = group_codes
                .iter()
                .map(|code| national_team_id_for(game, code))
                .collect();
            participant_ids.extend(team_ids.iter().cloned());

            let group_matchdays = round_robin_matchdays(team_ids.len(), legs as usize);
            let fixtures = crate::schedule::build_round_robin_fixtures_with(
                &competition_id,
                &team_ids,
                base_date.day(),
                FixtureCompetition::InternationalNation,
                legs,
                3,
            );
            dated_fixtures.extend(fixtures.into_iter().map(|fixture| {
                let slot = campaign_slot(fixture.matchday, group_matchdays, campaign_slots);
                (slot, fixture)
            }));
            competition.groups.push(GroupState {
                id: format!("{competition_id}-{confederation}-{group_index}"),
                name: format!("{confederation} {}", group_index + 1),
                team_ids: team_ids.clone(),
                standings: team_ids
                    .iter()
                    .map(|id| StandingEntry::new(id.clone()))
                    .collect(),
            });
        }
    }

    if competition.groups.is_empty() {
        return;
    }
    // Slots share windows; spread each slot's matches across its share of the
    // window's multi-day block so no single calendar day is swamped.
    date_fixtures_into_slots(&mut dated_fixtures, &campaign_windows, matchdays_per_window);
    competition.fixtures = dated_fixtures
        .into_iter()
        .map(|(_, fixture)| fixture)
        .collect();
    competition.participant_ids = participant_ids;
    publication::publish_with_history(game, competition, published);
    publication::announce_qualifying(game, wc_year, all_codes.len(), &window_dates[0]);
}

/// Carry an in-progress two-season qualifying campaign across the intermediate
/// rollover: settle any first-season fixtures the rollover outran (the club
/// season can end in mid-May, before the June window plays), re-date every
/// still-scheduled fixture onto the new season's actual international windows
/// (the second half of the campaign's slot layout), and refresh national
/// squads after a summer of transfers and retirements. Fixtures already
/// played keep their dates and results untouched.
pub fn continue_world_cup_qualifying(game: &mut Game, window_dates: &[String]) {
    let published = crate::national_team::published_tournament_fixtures(game);
    continue_world_cup_qualifying_with_history(game, window_dates, &published);
}

pub(crate) fn continue_world_cup_qualifying_with_history(
    game: &mut Game,
    window_dates: &[String],
    published: &std::collections::BTreeSet<(String, String)>,
) {
    if window_dates.is_empty() {
        return;
    }
    let qualifying_indices: Vec<usize> = game
        .competitions
        .iter()
        .enumerate()
        .filter(|(_, competition)| is_world_cup_qualifying(competition))
        .map(|(index, _)| index)
        .collect();
    if qualifying_indices.is_empty() {
        return;
    }

    // Fixtures dated before the new season's first window belong to the
    // finished half of the campaign; play them out now — as the cup-summer
    // rollover does — instead of dragging them into the new season and
    // double-booking nations on its opening window.
    let mut stranded: Vec<String> = game
        .competitions
        .iter()
        .filter(|competition| is_world_cup_qualifying(competition))
        .flat_map(|competition| competition.fixtures.iter())
        .filter(|fixture| {
            fixture.status == FixtureStatus::Scheduled
                && fixture.date.as_str() < window_dates[0].as_str()
        })
        .map(|fixture| fixture.date.clone())
        .collect();
    stranded.sort();
    stranded.dedup();
    for date in stranded {
        process_world_cup_fixtures_due_with_history(game, &date, Some(published));
    }

    // Squads next: the campaign's second half should field current players.
    let codes: Vec<String> = qualifying_indices
        .iter()
        .flat_map(|index| game.competitions[*index].participant_ids.iter())
        .map(|team_id| nation_code_of_national_team(team_id))
        .collect();
    prepare_national_squads(game, &codes);

    // The campaign was laid out over both seasons' windows (minus the playoff
    // window); the second season's slots start after the first season's share.
    let first_season_slots = window_dates.len() * MATCHDAYS_PER_WINDOW;
    let campaign_slots = full_campaign_slots(window_dates.len() * 2);

    for competition_index in qualifying_indices {
        let competition = &mut game.competitions[competition_index];

        // A surviving campaign is always the full home-and-away span (a
        // compressed one finishes within its own season), so each group's
        // schedule length is the double round robin of its size — the same
        // derivation the scheduler used. Keyed by team; groups are disjoint.
        let mut matchdays_by_team: HashMap<String, usize> = HashMap::new();
        for group in &competition.groups {
            let group_matchdays = round_robin_matchdays(group.team_ids.len(), 2);
            for team_id in &group.team_ids {
                matchdays_by_team.insert(team_id.clone(), group_matchdays);
            }
        }

        let fixtures = std::mem::take(&mut competition.fixtures);
        let (played, scheduled): (Vec<_>, Vec<_>) = fixtures
            .into_iter()
            .partition(|fixture| fixture.status != FixtureStatus::Scheduled);

        let mut dated: Vec<(usize, domain::league::Fixture)> = scheduled
            .into_iter()
            .map(|fixture| {
                let group_matchdays = matchdays_by_team
                    .get(&fixture.home_team_id)
                    .copied()
                    .unwrap_or(campaign_slots);
                let slot = campaign_slot(fixture.matchday, group_matchdays, campaign_slots);
                // A fixture stranded in the finished first season (a window the
                // save never simulated) squeezes into the new season's opening
                // slot so it still gets played.
                (slot.saturating_sub(first_season_slots), fixture)
            })
            .collect();
        date_fixtures_into_slots(&mut dated, window_dates, MATCHDAYS_PER_WINDOW);

        competition.fixtures = played;
        competition
            .fixtures
            .extend(dated.into_iter().map(|(_, fixture)| fixture));
    }
}

/// Inter-confederation playoff entrants per confederation: the best teams beyond
/// each confederation's direct quota. CONCACAF (the host confederation) sends
/// two, the other non-UEFA confederations one each — six teams contesting the
/// final two berths, as in the real 2026 format.
const PLAYOFF_ENTRANTS_BY_CONFED: &[(&str, usize)] = &[
    ("caf", 1),
    ("afc", 1),
    ("conmebol", 1),
    ("ofc", 1),
    ("concacaf", 2),
];

/// Group place takes priority over points, so even the strongest runner-up
/// comes after every group winner.
fn rank_confederation_finishers(groups: Vec<Vec<StandingEntry>>) -> Vec<String> {
    let max_rank = groups.iter().map(|group| group.len()).max().unwrap_or(0);
    let mut by_rank = vec![Vec::new(); max_rank];
    for group in groups {
        for (at_rank, entry) in by_rank.iter_mut().zip(group) {
            at_rank.push(entry);
        }
    }
    by_rank
        .into_iter()
        .flat_map(sort_standings)
        .map(|entry| nation_code_of_national_team(&entry.team_id))
        .collect()
}

/// Fast-forward every World Cup qualifying and playoff fixture still scheduled
/// when the cup-summer rollover arrives. Club seasons can finish in mid-May,
/// before the campaign's June dates play out, and the finals field must be
/// derived from a *finished* campaign — so the outstanding international dates
/// are settled here, through the ordinary fixture processor (results, group
/// tables, the playoff bracket, rankings, and news all land as if those days
/// had been played), rather than dropped with the retired competitions.
///
/// Runs to a fixpoint because settling can itself add fixtures: completing the
/// groups stages the playoff, and completing its preliminaries seeds the
/// finals.
pub fn settle_outstanding_qualifying(game: &mut Game) {
    // Each pass drains one generation of fixtures — the groups, then the
    // playoff preliminaries its completion stages, then the finals — so four
    // passes always reach quiescence; the bound is just a hard stop.
    for _ in 0..4 {
        let mut dates: Vec<String> = game
            .competitions
            .iter()
            .filter(|competition| {
                is_world_cup_qualifying(competition) || is_world_cup_playoff(competition)
            })
            .flat_map(|competition| competition.fixtures.iter())
            .filter(|fixture| fixture.status == FixtureStatus::Scheduled)
            .map(|fixture| fixture.date.clone())
            .collect();
        if dates.is_empty() {
            return;
        }
        dates.sort();
        dates.dedup();
        for date in dates {
            process_world_cup_fixtures_due(game, &date);
        }
    }
}

/// Sorted final standings of every qualifying group, keyed by confederation.
type GroupsByConfederation = BTreeMap<String, Vec<Vec<StandingEntry>>>;

/// Every qualifying group's sorted standings grouped by confederation, plus
/// per-confederation entrant counts and the campaign's cup year. `None` when
/// no qualifying campaign exists.
fn qualifying_groups_by_confederation(
    game: &Game,
) -> Option<(u32, GroupsByConfederation, BTreeMap<String, usize>)> {
    let competition = game
        .competitions
        .iter()
        .find(|competition| is_world_cup_qualifying(competition))?;
    let mut groups_by_confed: BTreeMap<String, Vec<Vec<StandingEntry>>> = BTreeMap::new();
    let mut entrants_by_confed: BTreeMap<String, usize> = BTreeMap::new();
    for group in &competition.groups {
        let confederation = group
            .team_ids
            .first()
            .map(|id| confederation_of_code(game, &nation_code_of_national_team(id)))
            .unwrap_or_else(|| "uefa".to_string());
        let sorted = crate::group_stage::sorted_group_standings(group);
        *entrants_by_confed.entry(confederation.clone()).or_insert(0) += sorted.len();
        groups_by_confed
            .entry(confederation)
            .or_default()
            .push(sorted);
    }
    Some((competition.season, groups_by_confed, entrants_by_confed))
}

/// A completed qualifying campaign split by the real quotas: the direct
/// qualifiers (host slot reserved inside its confederation), the
/// inter-confederation playoff entrants, and the below-the-cut reserves kept
/// strongest-first per confederation as a backfill pool.
struct QualifyingOutcome {
    direct_field: Vec<String>,
    playoff_entrants: Vec<String>,
    reserves: Vec<String>,
}

fn split_qualifying_outcome(
    game: &Game,
    groups_by_confed: GroupsByConfederation,
    entrants_by_confed: &BTreeMap<String, usize>,
    host_code: Option<&str>,
) -> QualifyingOutcome {
    let directs = direct_berths(entrants_by_confed);
    let host = host_code.map(str::to_string);
    let host_confed = host
        .as_deref()
        .map(|code| confederation_of_code(game, code));

    let mut direct_field: Vec<String> = Vec::new();
    let mut playoff_entrants: Vec<String> = Vec::new();
    let mut reserves: Vec<String> = Vec::new();
    for (confederation, groups) in groups_by_confed {
        let direct_quota = directs.get(&confederation).copied().unwrap_or(0);
        let playoff_count = PLAYOFF_ENTRANTS_BY_CONFED
            .iter()
            .find(|(confed, _)| *confed == confederation.as_str())
            .map(|(_, count)| *count)
            .unwrap_or(0);
        let reserve_host = host_confed.as_deref() == Some(confederation.as_str());

        // Reserve the host inside its confederation's quota; it fills one slot.
        let mut directs_taken: Vec<String> = Vec::new();
        if reserve_host && let Some(host_code) = &host {
            directs_taken.push(host_code.clone());
        }
        let mut playoff_taken = 0usize;
        for code in rank_confederation_finishers(groups) {
            if reserve_host && host.as_deref() == Some(code.as_str()) {
                continue; // the host already holds a slot
            }
            if directs_taken.len() < direct_quota {
                directs_taken.push(code);
            } else if playoff_taken < playoff_count {
                playoff_entrants.push(code.clone());
                playoff_taken += 1;
                reserves.push(code);
            } else {
                reserves.push(code);
            }
        }
        direct_field.extend(directs_taken);
    }
    QualifyingOutcome {
        direct_field,
        playoff_entrants,
        reserves,
    }
}

/// The qualified field (nation codes) from a completed qualifying campaign.
///
/// For the 48-team finals this applies the real FIFA confederation quotas
/// (UEFA 16, CAF 9, AFC 8, CONMEBOL 6, CONCACAF 6, OFC 1), reserves a slot for
/// the host within its confederation, and decides the last two berths through
/// an inter-confederation playoff. Smaller formats keep the simple
/// size-proportional split. Returns `None` when there is no qualifying campaign.
pub fn qualified_field_from_game(
    game: &mut Game,
    field_size: usize,
    host_code: Option<&str>,
) -> Option<Vec<String>> {
    // Collect every group's sorted standings, grouped by confederation, into
    // owned data so the immutable borrow ends before the playoff.
    let (year, groups_by_confed, entrants_by_confed) = qualifying_groups_by_confederation(game)?;

    // Smaller formats (small worlds, tests) keep the proportional split — real
    // FIFA quotas and the playoff only make sense for the 48-team finals.
    if field_size != FORMAT_48.field {
        let berths = berths_by_region(field_size, &entrants_by_confed);
        let mut field: Vec<String> = Vec::new();
        for (confederation, groups) in groups_by_confed {
            let want = berths.get(&confederation).copied().unwrap_or(0);
            field.extend(rank_confederation_finishers(groups).into_iter().take(want));
        }
        return Some(field);
    }

    let outcome = split_qualifying_outcome(game, groups_by_confed, &entrants_by_confed, host_code);
    let mut field = outcome.direct_field;
    let reserves = outcome.reserves;

    // Last two berths via the inter-confederation playoff: read the visible
    // knockout when a full campaign staged one; a compressed campaign (no time
    // for a scheduled bracket) resolves it synthetically here instead.
    let playoff_winners = match decided_playoff_winners(game, year) {
        Some(winners) => winners,
        None => {
            let mut rng = game.world_cup_rng(WorldCupStream::Settle, year as i32);
            let winners = resolve_inter_confed_playoff(game, &outcome.playoff_entrants, &mut rng);
            announce_inter_confed_playoff(game, year, &winners);
            winners
        }
    };
    field.extend(playoff_winners);

    // Safety net: a lopsided world (e.g. one confederation holding nearly every
    // entrant) can starve the non-UEFA playoff pool of two winners, leaving the
    // field short. Backfill from the strongest remaining qualifiers so the field
    // still reaches its target when entrants allow. With the real catalog the
    // pool always yields two winners, so this never fires there; B2's distinct
    // per-confederation formats keep the pools full too, leaving it a B1 net.
    if field.len() < field_size {
        let chosen: std::collections::HashSet<String> = field.iter().cloned().collect();
        let leftovers: Vec<String> = reserves
            .into_iter()
            .filter(|code| !chosen.contains(code))
            .collect();
        for code in ranked_field(game, &leftovers) {
            if field.len() >= field_size {
                break;
            }
            field.push(code);
        }
    }

    Some(field)
}

/// Play only World Cup fixtures. Qualifying catch-up uses this scoped adapter; the daily
/// world and load repair use the shared processor for every national tournament instead.
pub fn process_world_cup_fixtures_due(game: &mut Game, today: &str) -> usize {
    process_world_cup_fixtures_due_with_history(game, today, None)
}

fn process_world_cup_fixtures_due_with_history(
    game: &mut Game,
    today: &str,
    published: Option<&std::collections::BTreeSet<(String, String)>>,
) -> usize {
    crate::national_tournament::process_selected_fixtures_due(
        game,
        today,
        is_world_cup_competition,
        published,
    )
}

/// The inter-confederation playoff has two parallel finals, rather than a single champion.
pub(crate) fn advance_special_round(competition: &mut League) -> bool {
    if !is_world_cup_competition(competition) || !is_world_cup_playoff(competition) {
        return false;
    }
    playoffs::advance_world_cup_playoff(competition);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use crate::test_support::{natural_eleven, rated_player};
    use domain::manager::Manager;
    use domain::player::Position;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    /// Given an unpadded window opening, when a qualifier is placed, then it gets a padded date.
    #[test]
    fn qualifiers_accept_unpadded_windows() {
        let mut entries = [(0, domain::league::Fixture::default())];
        date_fixtures_into_slots(&mut entries, &["2024-2-29".into()], 1);
        assert_eq!(entries[0].1.date, "2024-02-29");
    }

    /// Given an impossible opening, when a qualifier is placed, then it keeps its original date.
    #[test]
    fn qualifiers_skip_impossible_windows() {
        let mut entries = [(
            0,
            domain::league::Fixture {
                date: "2025-03-03".into(),
                ..Default::default()
            },
        )];
        date_fixtures_into_slots(&mut entries, &["2025-02-29".into()], 1);
        assert_eq!(entries[0].1.date, "2025-03-03");
    }

    fn kickoff(year: i32) -> Moment {
        Day::from_ymd(year, 6, 10).unwrap().midnight()
    }

    fn empty_game() -> Game {
        let clock = GameClock::new(Day::from_ymd(2026, 6, 1).unwrap().noon().into());
        let manager = Manager::new(
            "mgr".to_string(),
            "Alex".to_string(),
            "Boss".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        Game::new(clock, manager, vec![], vec![], vec![], vec![])
    }

    /// `players` as internationals of nation `code`, at no club.
    fn of_nation(code: &str, mut players: Vec<Player>) -> Vec<Player> {
        for player in &mut players {
            player.football_nation = code.to_string();
            player.team_id = None;
        }
        players
    }

    /// The European nations the World Cup field takes on strength, strongest first.
    fn european_entrants(game: &Game) -> Vec<String> {
        select_field(game, &FORMAT_48)
            .into_iter()
            .filter(|code| nations::region_for_code(code) == "europe")
            .collect()
    }

    /// Given a world whose only player is a San Marino striker rated 1
    /// When the World Cup field is picked and two unranked nations are put in order
    /// Then San Marino goes first in Europe and ahead of Andorra: a nation with nobody is never
    ///      placed ahead of one with a player
    #[test]
    fn a_nation_with_one_weak_player_goes_ahead_of_every_nation_with_none() {
        let mut game = empty_game();
        game.players = of_nation(
            "SM",
            vec![rated_player("lone", "none", Position::Forward, 1)],
        );

        assert_eq!(european_entrants(&game)[0], "SM");
        assert_eq!(
            ranked_field(&game, &["AD".to_string(), "SM".to_string()]),
            ["SM", "AD"]
        );
    }

    /// Andorra with eleven strikers rated 88, and San Marino with a natural eleven rated 80.
    fn strikers_of_andorra_and_a_balanced_san_marino() -> Game {
        let mut game = empty_game();
        game.players = of_nation("SM", natural_eleven("sm", "none", 80));
        game.players.extend(of_nation(
            "AD",
            (0..11)
                .map(|n| rated_player(&format!("ad{n}"), "none", Position::Forward, 88))
                .collect(),
        ));
        game
    }

    /// Given Andorra with eleven strikers rated 88 and San Marino with a natural eleven rated 80
    /// When the World Cup field is picked and the two are put in order
    /// Then San Marino goes first: a nation is rated on the side it would field, each player in the
    ///      slot he would play, not on its highest overalls
    #[test]
    fn a_balanced_nation_goes_ahead_of_one_with_higher_overalls_out_of_position() {
        let game = strikers_of_andorra_and_a_balanced_san_marino();

        assert_eq!(european_entrants(&game)[..2], ["SM", "AD"]);
        assert_eq!(
            ranked_field(&game, &["AD".to_string(), "SM".to_string()]),
            ["SM", "AD"]
        );
    }

    /// Given the same two nations, neither of them ranked yet
    /// When the World Cup field is seeded
    /// Then San Marino starts with more ranking points
    #[test]
    fn a_balanced_nation_is_seeded_ahead_of_one_with_higher_overalls_out_of_position() {
        let mut game = strikers_of_andorra_and_a_balanced_san_marino();

        seed_world_ranking(&mut game, &["AD".to_string(), "SM".to_string()]);

        let points = |code: &str| game.world_history.ranking_points(code);
        assert!(points("SM") > points("AD"));
    }

    fn first_knockout_start(cup: &League) -> Moment {
        let last_group = cup.fixtures.iter().map(|f| f.date.as_str()).max().unwrap();
        Day::parse_lenient(last_group)
            .unwrap()
            .midnight()
            .add_days(i64::from(cup.rules.knockout_round_gap_days))
    }

    /// Given a World Cup group stage, when its first knockout round is drawn at the normal gap,
    /// then the projected final day is unchanged for each supported finals format.
    #[test]
    fn finals_reservation_is_stable_when_the_bracket_is_drawn() {
        for format in [&FORMAT_16, &FORMAT_32, &FORMAT_48] {
            let mut game = empty_game();
            schedule_world_cup(&mut game, kickoff(2030), format);
            let cup = game
                .competitions
                .iter_mut()
                .find(|c| is_world_cup_competition(c))
                .unwrap();
            let before = finals_period(cup).expect("the finals have dates");
            let participants = crate::group_stage::knockout_qualifiers(cup);
            assert!(participants.len() >= 2);
            let next = first_knockout_start(cup);
            crate::schedule::seed_knockout_round(
                cup,
                &participants,
                next,
                FixtureCompetition::InternationalNation,
            );
            assert_eq!(
                finals_period(cup),
                Some(before),
                "field size {}",
                format.field
            );
        }
    }

    /// Given a drawn first knockout round, when its latest tie is postponed, then the projected
    /// final and the shared blackout both extend by the same delay.
    #[test]
    fn a_postponed_knockout_tie_extends_the_finals_blackout() {
        let mut game = empty_game();
        schedule_world_cup(&mut game, kickoff(2030), &FORMAT_48);
        let cup = game
            .competitions
            .iter_mut()
            .find(|c| is_world_cup_competition(c))
            .unwrap();
        let entrants = crate::group_stage::knockout_qualifiers(cup);
        let first_round = first_knockout_start(cup);
        crate::schedule::seed_knockout_round(
            cup,
            &entrants,
            first_round,
            FixtureCompetition::InternationalNation,
        );
        let initial = finals_period(cup).unwrap();
        let last_id = cup
            .knockout_rounds
            .last()
            .unwrap()
            .fixture_ids
            .iter()
            .max_by_key(|id| {
                cup.fixtures
                    .iter()
                    .find(|f| &f.id == *id)
                    .unwrap()
                    .date
                    .clone()
            })
            .unwrap()
            .clone();
        let fixture = cup.fixtures.iter_mut().find(|f| f.id == last_id).unwrap();
        let old_date = Day::parse_lenient(&fixture.date).unwrap();
        fixture.date = old_date.add_days(5).to_iso();
        let revised = finals_period(cup).unwrap();
        assert_eq!(revised.0, initial.0);
        assert_eq!(revised.1, initial.1.add_days(5));
        let blackout =
            crate::national_team::international_blackout_around(&game, kickoff(2030).day());
        for offset in 1..=5 {
            assert!(blackout.contains(&initial.1.add_days(offset)));
        }
    }

    /// Every World Cup competition in the live game must already hold exactly what the
    /// load-time backfill would give it, so a live game and its reload cannot disagree.
    fn assert_calendars_match_the_backfill(game: &Game) {
        let world_cup: Vec<&League> = game
            .competitions
            .iter()
            .filter(|c| is_world_cup_competition(c))
            .collect();
        assert!(
            !world_cup.is_empty(),
            "the route created no World Cup competition"
        );
        for competition in world_cup {
            let mut stripped = competition.clone();
            stripped.calendar = None;
            crate::calendar_identity::ensure_competition_calendar(&mut stripped);
            assert!(
                competition.calendar.is_some(),
                "{} has no calendar",
                competition.id
            );
            assert_eq!(
                serde_json::to_value(&competition.calendar).unwrap(),
                serde_json::to_value(&stripped.calendar).unwrap(),
                "{} differs from the backfill",
                competition.id
            );
        }
    }

    /// Given a career where the finals were just staged, when the live game is inspected,
    /// then the finals carry the calendar the backfill would assign.
    #[test]
    fn newly_staged_world_cup_finals_have_their_calendar() {
        let mut game = empty_game();
        schedule_world_cup(&mut game, kickoff(2030), &FORMAT_48);
        assert_calendars_match_the_backfill(&game);
    }

    /// Given a career where World Cup qualifying was just scheduled, when the live game is
    /// inspected, then every qualifying competition carries the calendar the backfill would assign.
    #[test]
    fn newly_scheduled_world_cup_qualifying_has_its_calendar() {
        let mut game = empty_game();
        let windows =
            crate::national_team::international_window_dates(Day::from_ymd(2025, 8, 1).unwrap());
        schedule_world_cup_qualifying(&mut game, 2026, &windows);
        assert_calendars_match_the_backfill(&game);
    }

    /// Given qualifying played far enough to stage the inter-confederation playoff, when the
    /// live game is inspected, then the playoff carries a calendar too.
    #[test]
    fn newly_staged_world_cup_playoff_has_its_calendar() {
        let mut game = empty_game();
        schedule_world_cup_qualifying(&mut game, 2026, &season_windows(2024));
        // Settlement can postpone individual qualifiers: follow their actual dates, as a live
        // campaign does, instead of retaining a list captured before any match was played.
        for _ in 0..400 {
            let next = game
                .competitions
                .iter()
                .filter(|c| is_world_cup_qualifying(c))
                .flat_map(|c| &c.fixtures)
                .filter(|f| f.status == FixtureStatus::Scheduled)
                .map(|f| f.date.clone())
                .min();
            let Some(date) = next else {
                break;
            };
            process_world_cup_fixtures_due(&mut game, &date);
        }
        assert!(
            game.competitions.iter().any(is_world_cup_playoff),
            "the playoff route was not exercised"
        );
        assert_calendars_match_the_backfill(&game);
    }

    /// The results of every fixture in the world-cup competitions, by fixture id.
    fn results_by_fixture(game: &Game) -> std::collections::BTreeMap<String, String> {
        game.competitions
            .iter()
            .filter(|competition| is_world_cup_competition(competition))
            .flat_map(|competition| competition.fixtures.iter())
            .filter_map(|fixture| {
                fixture.result.as_ref().map(|result| {
                    (
                        fixture.id.clone(),
                        serde_json::to_string(result).expect("a result serializes"),
                    )
                })
            })
            .collect()
    }

    /// Given a day with several World Cup qualifiers due,
    /// When the day's fixtures are processed in two different orders,
    /// Then every fixture has the same result either way: a match draws from its own stream.
    #[test]
    fn a_world_cup_days_results_do_not_depend_on_the_order_it_is_processed_in() {
        let mut game = empty_game();
        schedule_world_cup_qualifying(&mut game, 2026, &season_windows(2024));
        let busiest_day = {
            let mut per_day = std::collections::BTreeMap::<String, usize>::new();
            for competition in game
                .competitions
                .iter()
                .filter(|c| is_world_cup_competition(c))
            {
                for fixture in &competition.fixtures {
                    *per_day.entry(fixture.date.clone()).or_default() += 1;
                }
            }
            per_day
                .into_iter()
                .max_by_key(|(_, count)| *count)
                .map(|(date, _)| date)
                .expect("the campaign has fixtures")
        };

        let mut forward = game.clone();
        process_world_cup_fixtures_due(&mut forward, &busiest_day);
        let mut reversed = game.clone();
        for competition in reversed
            .competitions
            .iter_mut()
            .filter(|competition| is_world_cup_competition(competition))
        {
            competition.fixtures.reverse();
        }
        process_world_cup_fixtures_due(&mut reversed, &busiest_day);

        let forward_results = results_by_fixture(&forward);
        assert!(
            forward_results.len() >= 4,
            "the day needs several fixtures to tell the orders apart, got {}",
            forward_results.len()
        );
        assert_eq!(forward_results, results_by_fixture(&reversed));
    }

    #[test]
    fn berths_sum_to_the_field_and_respect_caps() {
        let mut counts = std::collections::BTreeMap::new();
        counts.insert("europe".to_string(), 26usize);
        counts.insert("asia".to_string(), 10usize);
        counts.insert("oceania".to_string(), 2usize);

        let berths = berths_by_region(16, &counts);

        assert_eq!(berths.values().sum::<usize>(), 16);
        assert!(
            (1..=2).contains(&berths["oceania"]),
            "small region keeps a berth but is capped"
        );
        assert!(
            berths["europe"] > berths["asia"],
            "berths scale with region size"
        );
    }

    #[test]
    fn qualifying_feeds_a_world_cup_field() {
        let mut game = empty_game();
        let windows =
            crate::national_team::international_window_dates(Day::from_ymd(2025, 8, 1).unwrap());

        schedule_world_cup_qualifying(&mut game, 2026, &windows);

        // Matches spread across each window's multi-day block.
        let window_block = crate::national_team::international_window_span_dates(&windows);
        {
            let qualifying = game
                .competitions
                .iter()
                .find(|c| is_world_cup_qualifying(c))
                .expect("qualifying is scheduled");
            assert!(!qualifying.groups.is_empty());
            assert!(qualifying.fixtures.iter().all(|f| {
                window_block.contains(&f.date)
                    && f.competition == FixtureCompetition::InternationalNation
            }));
        }
        assert!(
            game.news
                .iter()
                .any(|a| a.id == "world_cup_qualifying_2026"),
            "the qualifying campaign makes the news"
        );

        // Play every qualifying matchday across the spread window blocks.
        for date in &window_block {
            process_world_cup_fixtures_due(&mut game, date);
        }
        // Group tables recorded results.
        let played = game
            .competitions
            .iter()
            .find(|c| is_world_cup_qualifying(c))
            .unwrap()
            .groups
            .iter()
            .any(|g| g.standings.iter().any(|s| s.played > 0));
        assert!(
            played,
            "qualifying group tables update as matches are played"
        );

        let field = qualified_field_from_game(&mut game, FORMAT_16.field, None).expect("a field");
        assert_eq!(field.len(), FORMAT_16.field);
        let distinct: std::collections::HashSet<&String> = field.iter().collect();
        assert_eq!(
            distinct.len(),
            field.len(),
            "qualified nations are distinct"
        );
    }

    #[test]
    fn direct_berths_match_fifa_quotas_and_redistribute_shortfalls() {
        let full: BTreeMap<String, usize> = [
            ("uefa", 26),
            ("caf", 10),
            ("afc", 10),
            ("conmebol", 10),
            ("concacaf", 9),
            ("ofc", 2),
        ]
        .iter()
        .map(|(confed, count)| (confed.to_string(), *count))
        .collect();

        let berths = direct_berths(&full);
        assert_eq!(berths["uefa"], 16);
        assert_eq!(berths["caf"], 9);
        assert_eq!(berths["afc"], 8);
        assert_eq!(berths["conmebol"], 6);
        assert_eq!(berths["concacaf"], 6);
        assert_eq!(berths["ofc"], 1);
        assert_eq!(berths.values().sum::<usize>(), 46);

        // A confederation short of entrants gives its slack to the others.
        let mut short = full.clone();
        short.insert("ofc".to_string(), 0);
        let berths = direct_berths(&short);
        assert_eq!(berths.get("ofc").copied().unwrap_or(0), 0);
        assert_eq!(
            berths.values().sum::<usize>(),
            46,
            "the OFC slot is redistributed"
        );
        assert!(
            berths["uefa"] >= 16,
            "slack goes to the biggest quota first"
        );
    }

    fn finisher(code: &str, points: u32, goals_for: u32, goals_against: u32) -> StandingEntry {
        StandingEntry {
            points,
            goals_for,
            goals_against,
            ..StandingEntry::new(national_team_id(code))
        }
    }

    /// Given group winners and a runner-up with more points than some winners,
    /// when the confederation ranks them, then group place comes first and each place
    /// is ordered by points, goal difference and goals scored.
    #[test]
    fn qualifying_ranks_each_group_place_by_points_then_goal_difference_then_goals_scored() {
        let groups = vec![
            vec![finisher("AT", 6, 4, 1), finisher("BE", 4, 3, 3)],
            vec![finisher("IT", 6, 6, 3)],
            vec![finisher("FR", 6, 5, 1)],
            vec![finisher("ES", 7, 3, 1), finisher("PT", 7, 2, 0)],
        ];

        assert_eq!(
            rank_confederation_finishers(groups),
            ["ES", "FR", "IT", "AT", "PT", "BE"]
        );
    }

    /// Given winners level on all three criteria, when qualifying compares them,
    /// then the confederation keeps their groups' original order.
    #[test]
    fn qualifying_keeps_group_order_for_exact_ties() {
        let groups = vec![
            vec![finisher("PT", 7, 3, 1)],
            vec![finisher("AT", 7, 3, 1)],
            vec![finisher("IT", 7, 3, 1)],
        ];

        assert_eq!(rank_confederation_finishers(groups), ["PT", "AT", "IT"]);
    }

    #[test]
    fn inter_confederation_playoff_returns_two_distinct_qualifiers() {
        let mut game = empty_game();
        let entrants: Vec<String> = ["BR", "AR", "NG", "EG", "JP", "KR"]
            .iter()
            .map(|c| c.to_string())
            .collect();
        prepare_national_squads(&mut game, &entrants);

        let mut rng = StdRng::seed_from_u64(3);
        let winners = resolve_inter_confed_playoff(&mut game, &entrants, &mut rng);

        assert_eq!(winners.len(), 2, "two teams come through the playoff");
        let distinct: std::collections::HashSet<&String> = winners.iter().collect();
        assert_eq!(distinct.len(), 2, "the two qualifiers are distinct");
        assert!(winners.iter().all(|w| entrants.contains(w)));
    }

    #[test]
    fn a_starved_playoff_pool_still_backfills_a_full_field() {
        // A degenerate world where every entrant maps to one confederation:
        // made-up codes default to europe/UEFA, so the non-UEFA playoff pool is
        // empty and the playoff yields no winners. The 46 directs must still be
        // topped up to the full 48 from the strongest spare qualifiers.
        let mut game = empty_game();
        let codes: Vec<String> = (0..50).map(|i| format!("ZZ{i}")).collect();
        let competition_id = format!("{QUALIFYING_COMPETITION_PREFIX}2026");
        let mut competition = League::new(
            competition_id.clone(),
            "WC Qualifying 2026".to_string(),
            2026,
            &[],
        );
        competition.kind = CompetitionType::InternationalNation;
        competition.scope = CompetitionScope::International;
        for (group_index, chunk) in codes.chunks(QUALIFYING_GROUP_SIZE).enumerate() {
            let team_ids: Vec<String> = chunk.iter().map(|code| national_team_id(code)).collect();
            competition.groups.push(GroupState {
                id: format!("{competition_id}-uefa-{group_index}"),
                name: format!("uefa {}", group_index + 1),
                standings: team_ids
                    .iter()
                    .map(|id| StandingEntry::new(id.clone()))
                    .collect(),
                team_ids,
            });
        }
        game.competitions.push(competition);

        let field = qualified_field_from_game(&mut game, FORMAT_48.field, None)
            .expect("a field is derived even from a one-confederation world");
        assert_eq!(
            field.len(),
            FORMAT_48.field,
            "the starved playoff pool is backfilled to 48"
        );
        let distinct: std::collections::HashSet<&String> = field.iter().collect();
        assert_eq!(
            distinct.len(),
            field.len(),
            "the backfilled field stays distinct"
        );
    }

    #[test]
    fn qualifying_field_uses_real_confederation_quotas_and_a_playoff() {
        let mut game = empty_game();
        let windows =
            crate::national_team::international_window_dates(Day::from_ymd(2025, 8, 1).unwrap());
        schedule_world_cup_qualifying(&mut game, 2026, &windows);

        let window_block = crate::national_team::international_window_span_dates(&windows);
        for date in &window_block {
            process_world_cup_fixtures_due(&mut game, date);
        }

        let host = "US";
        let field =
            qualified_field_from_game(&mut game, FORMAT_48.field, Some(host)).expect("a field");
        assert_eq!(field.len(), FORMAT_48.field, "48 nations qualify");
        let distinct: std::collections::HashSet<&String> = field.iter().collect();
        assert_eq!(
            distinct.len(),
            field.len(),
            "qualified nations are distinct"
        );
        assert!(field.iter().any(|code| code == host), "the host qualifies");

        // Per-confederation counts follow the real FIFA quotas; the two playoff
        // winners add one each to two non-UEFA confederations.
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for code in &field {
            let confed = nations::confederation_of_region(nations::region_for_code(code));
            *counts.entry(confed.to_string()).or_insert(0) += 1;
        }
        assert_eq!(
            counts.get("uefa").copied().unwrap_or(0),
            16,
            "UEFA gets its 16 directs"
        );
        assert!((9..=10).contains(&counts.get("caf").copied().unwrap_or(0)));
        assert!((8..=9).contains(&counts.get("afc").copied().unwrap_or(0)));
        assert!((6..=7).contains(&counts.get("conmebol").copied().unwrap_or(0)));
        assert!((6..=8).contains(&counts.get("concacaf").copied().unwrap_or(0)));
        assert!((1..=2).contains(&counts.get("ofc").copied().unwrap_or(0)));
        assert_eq!(counts.values().sum::<usize>(), 48);
        assert!(
            game.news.iter().any(|a| a.id == "world_cup_playoff_2026"),
            "the inter-confederation playoff makes the news"
        );

        // The real-quota field (16 UEFA teams) must still draw into valid finals
        // groups: the draw's confederation cap (≤1 per region, europe ≤2) holds.
        schedule_world_cup_with_field(&mut game, kickoff(2026), &FORMAT_48, Some(field));
        let finals = game
            .competitions
            .iter()
            .find(|c| is_world_cup_competition(c) && !is_world_cup_qualifying(c))
            .expect("the finals are staged from the qualified field");
        for group in &finals.groups {
            let mut per_region: BTreeMap<String, usize> = BTreeMap::new();
            for team_id in &group.team_ids {
                let region = nations::region_for_code(&nation_code_of_national_team(team_id));
                *per_region.entry(region.to_string()).or_insert(0) += 1;
            }
            for (region, count) in per_region {
                let cap = if region == "europe" { 2 } else { 1 };
                assert!(
                    count <= cap,
                    "group respects the {region} cap ({count} > {cap})"
                );
            }
        }
    }

    /// Max number of fixtures that fall on any single calendar date.
    fn max_fixtures_per_day(competition: &League) -> usize {
        let mut per_day: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for fixture in &competition.fixtures {
            *per_day.entry(fixture.date.as_str()).or_default() += 1;
        }
        per_day.values().copied().max().unwrap_or(0)
    }

    #[test]
    fn world_cup_finals_never_overload_a_calendar_day() {
        // FORMAT_48 finals: groups + knockouts must never overload a calendar day.
        let mut game = empty_game();
        schedule_world_cup(&mut game, kickoff(2026), &FORMAT_48);
        for _ in 0..400 {
            let next = game
                .competitions
                .iter()
                .filter(|c| is_world_cup_competition(c))
                .flat_map(|c| c.fixtures.iter())
                .filter(|f| f.status == FixtureStatus::Scheduled)
                .map(|f| f.date.clone())
                .min();
            let Some(date) = next else { break };
            process_world_cup_fixtures_due(&mut game, &date);
        }
        let finals = game
            .competitions
            .iter()
            .find(|c| is_world_cup_competition(c))
            .unwrap();
        assert!(
            max_fixtures_per_day(finals) <= 4,
            "finals should never exceed 4 matches on one day, saw {}",
            max_fixtures_per_day(finals)
        );

        // The whole tournament should fit a real World Cup window (~5-6 weeks).
        let dates: Vec<Day> = finals
            .fixtures
            .iter()
            .filter_map(|f| Day::parse_lenient(&f.date))
            .collect();
        let span_days = dates
            .iter()
            .max()
            .unwrap()
            .days_since(*dates.iter().min().unwrap());
        assert!(
            span_days <= 42,
            "finals should fit a real World Cup window, spanned {span_days} days"
        );
    }

    #[test]
    fn qualifying_spreads_matches_across_window_blocks() {
        // Every region's groups play the same matchday in a window; without
        // spreading, a full catalog world piles ~28 matches onto one date.
        let mut game = empty_game();
        let windows =
            crate::national_team::international_window_dates(Day::from_ymd(2025, 8, 1).unwrap());
        schedule_world_cup_qualifying(&mut game, 2026, &windows);
        let qualifying = game
            .competitions
            .iter()
            .find(|c| is_world_cup_qualifying(c))
            .unwrap();

        // No date holds an unrealistic pile of matches any more.
        assert!(
            max_fixtures_per_day(qualifying) <= 8,
            "qualifying should be spread under 8 matches/day, saw {}",
            max_fixtures_per_day(qualifying)
        );

        // Every match still falls inside a reserved international-window block.
        let block: std::collections::HashSet<String> =
            crate::national_team::international_window_span_dates(&windows)
                .into_iter()
                .collect();
        assert!(
            qualifying.fixtures.iter().all(|f| block.contains(&f.date)),
            "qualifying matches must stay inside the window span blocks"
        );
    }

    /// The groups drawn from one fixed field, so that what is compared is the draw and not
    /// the field: an empty world synthesises its national teams at random.
    fn groups_drawn_for(seed: u64, legacy: bool) -> Vec<Vec<String>> {
        let field: Vec<String> = [
            "ar", "au", "at", "be", "bo", "br", "ca", "cl", "cn", "co", "cr", "hr", "cz", "dk",
            "ec", "eg", "eng", "fr", "de", "gh", "gr", "ir", "it", "jp", "kr", "mx", "ma", "nl",
            "nz", "ng", "no", "pa", "py", "pe", "pl", "pt", "qa", "ro", "sa", "sn", "rs", "es",
            "se", "ch", "tn", "tr", "us", "uy",
        ]
        .iter()
        .map(|code| code.to_uppercase())
        .collect();
        let mut game = empty_game();
        game.seed = seed;
        game.legacy_world_cup_draw = legacy;
        let mut rng = game.world_cup_rng(WorldCupStream::Draw, 2026);
        draw_world_cup_groups(&game, &field, None, &mut rng)
    }

    fn ranked_nations(codes: &str) -> Vec<String> {
        codes.split_whitespace().map(str::to_owned).collect()
    }

    fn draw_in_rank_order(field: &[String], seed: u64) -> (Vec<Vec<String>>, u32) {
        let mut game = empty_game();
        game.seed = seed;
        for (rank, code) in field.iter().enumerate() {
            game.world_history.seed_ranking(code, 2000.0 - rank as f64);
        }
        let mut rng = game.world_cup_rng(WorldCupStream::Draw, 2026);
        let groups = draw_world_cup_groups(&game, field, None, &mut rng);
        (groups, rng.random())
    }

    fn field_with_nine_european_teams_in_pot_three() -> Vec<String> {
        ranked_nations(
            "FR ENG ES DE IT PT JP KR IR SA QA AE
             NL BE HR CH DK AT MA SN EG NG CM GH
             UA TR PL RS RU SE NO CZ GR BR AR UY
             HU UZ CN IQ TH CI DZ TN ZA CO CL PE",
        )
    }

    fn assert_pot_membership(field: &[String], groups: &[Vec<String>]) {
        for (index, pot) in field.chunks(groups.len()).enumerate() {
            let mut drawn: Vec<_> = groups.iter().filter_map(|group| group.get(index)).collect();
            let mut expected: Vec<_> = pot.iter().collect();
            drawn.sort();
            expected.sort();
            assert_eq!(drawn, expected, "pot {}", index + 1);
        }
    }

    fn groups_over_the_limit(groups: &[Vec<String>]) -> usize {
        groups
            .iter()
            .filter(|group| {
                let mut counts = HashMap::new();
                group.iter().any(|code| {
                    let region = nations::region_for_code(code);
                    let count = counts.entry(region).or_insert(0);
                    *count += 1;
                    *count > if region == "europe" { 2 } else { 1 }
                })
            })
            .count()
    }

    /// Given nine European teams in pot three and a first draw with fewer than nine places
    /// for them (seed 5), when the field is drawn, then every group gets one team per pot
    /// and the new draw keeps the limits.
    #[test]
    fn a_blocked_pot_gets_a_fresh_draw_that_keeps_the_limits() {
        let field = field_with_nine_european_teams_in_pot_three();
        for seed in 0..16 {
            let (groups, _) = draw_in_rank_order(&field, seed);
            assert_eq!(groups.len(), 12);
            assert!(
                groups.iter().all(|group| group.len() == 4),
                "seed {seed}: {groups:?}"
            );
            assert_pot_membership(&field, &groups);
            assert_eq!(groups_over_the_limit(&groups), 0, "seed {seed}");
        }
    }

    /// Given 25 European teams for 24 places, when all 48 teams are drawn, then the draw
    /// finishes within five seconds and only one group of four exceeds the limit.
    #[test]
    fn an_impossible_draw_finishes_quickly_with_only_one_group_over_the_limit() {
        let field = ranked_nations(
            "FR ENG ES DE IT PT NL BE HR CH DK AT
             UA TR PL RS RU SE NO CZ GR HU RO JP
             MA SN EG NG CM GH BR AR UY CO CL PE
             SCO WAL KR IR SA QA AE UZ CI DZ TN ZA",
        );
        let (sender, receiver) = std::sync::mpsc::channel();
        let entrants = field.clone();
        std::thread::spawn(move || {
            sender.send(draw_in_rank_order(&entrants, 1).0).unwrap();
        });
        let groups = receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the 48-team draw was still running after five seconds");

        assert_eq!(groups.len(), 12);
        assert!(groups.iter().all(|group| group.len() == 4));
        assert_pot_membership(&field, &groups);
        assert_eq!(groups_over_the_limit(&groups), 1);
    }

    /// Given a short pot where Italy can take the only group open to Saudi Arabia,
    /// when the field is drawn, then the two go to separate groups of four
    /// and the other two groups keep three teams.
    #[test]
    fn a_short_pot_leaves_groups_of_three_or_four_within_the_limits() {
        let field = ranked_nations("FR ENG ES DE JP KR IR MA BR AR UY CO SA IT");
        let (groups, _) = draw_in_rank_order(&field, 11);
        let mut sizes: Vec<_> = groups.iter().map(Vec::len).collect();
        sizes.sort_unstable();
        assert_eq!(sizes, [3, 3, 4, 4]);
        assert_pot_membership(&field, &groups);
        assert_eq!(groups_over_the_limit(&groups), 0);
    }

    /// Given two European teams in a short last pot, which about one draw in five leaves with a
    /// single group open to them, when the field is drawn, then it is drawn afresh until both fit.
    #[test]
    fn a_blocked_short_pot_gets_a_fresh_draw_that_keeps_the_limits() {
        let field = ranked_nations("FR ENG JP BR ES DE MA US IT PT SN UY NL BE");
        for seed in 0..32 {
            let (groups, _) = draw_in_rank_order(&field, seed);
            assert_pot_membership(&field, &groups);
            assert_eq!(groups_over_the_limit(&groups), 0, "seed {seed}: {groups:?}");
        }
    }

    /// Given a seed that already placed all four pots, when the same field is drawn,
    /// then both the groups and the next number from the draw stay the same.
    #[test]
    fn a_successful_draw_keeps_its_groups_and_the_next_random_number() {
        let field = field_with_nine_european_teams_in_pot_three();
        let (groups, next) = draw_in_rank_order(&field, 0);
        let expected = [
            "IT BE AR CN",
            "IR DK CZ ZA",
            "JP CM UA PE",
            "DE MA NO TH",
            "ENG NG RS CL",
            "FR NL BR TN",
            "KR SN SE HU",
            "ES CH UY UZ",
            "QA EG RU CO",
            "PT GH PL IQ",
            "SA AT TR CI",
            "AE HR GR DZ",
        ];
        assert_eq!(groups, expected.map(ranked_nations).to_vec());
        assert_eq!(next, 1_572_227_636);
    }

    /// Given a short last pot that already fitted the limits, when the same field is drawn,
    /// then both the groups and the next number from the draw stay the same.
    #[test]
    fn a_successful_short_pot_keeps_its_groups_and_the_next_random_number() {
        let field = ranked_nations("FR ENG ES DE JP KR IR MA BR AR UY CO IT PT");
        let (groups, next) = draw_in_rank_order(&field, 0);
        let expected = ["ENG KR AR PT", "FR IR BR IT", "ES JP UY", "DE MA CO"];
        assert_eq!(groups, expected.map(ranked_nations).to_vec());
        assert_eq!(next, 1_572_227_636);
    }

    fn world_cup_staged_by(seed: u64) -> (Vec<Vec<String>>, Vec<String>) {
        let mut game = empty_game();
        game.seed = seed;
        schedule_world_cup(&mut game, kickoff(2026), &FORMAT_48);
        let groups = game
            .competitions
            .iter()
            .find(|c| is_world_cup_competition(c))
            .unwrap()
            .groups
            .iter()
            .map(|group| group.team_ids.clone())
            .collect();
        let mut pool: Vec<String> = game
            .players
            .iter()
            .map(|player| serde_json::to_value(player).unwrap().to_string())
            .collect();
        pool.sort();
        (groups, pool)
    }

    /// Given a world with no national players, so every squad has to be made up,
    /// When a World Cup is staged twice from the same seed, and once from another,
    /// Then the same players are made, ids and all, and the same groups drawn.
    #[test]
    fn the_players_a_world_cup_has_to_make_up_replay_from_the_same_seed() {
        let staged = world_cup_staged_by(7);

        assert!(!staged.1.is_empty(), "the squads were made up");
        assert!(staged == world_cup_staged_by(7));
        assert!(staged != world_cup_staged_by(8));
    }

    /// Given new games, and the same cup year,
    /// When the finals are drawn, twice in one game and once in another,
    /// Then one game draws the same groups both times, and another game draws other ones.
    #[test]
    fn a_new_games_world_cup_draw_follows_its_seed() {
        assert_eq!(groups_drawn_for(7, false), groups_drawn_for(7, false));
        assert_ne!(groups_drawn_for(7, false), groups_drawn_for(8, false));
    }

    /// Given a career from before World Cups were seeded from the game,
    /// When the finals are drawn, whatever the game's seed,
    /// Then the groups are the ones the cup year alone gives — the draw it was promised — and
    ///      not the ones a new game would draw.
    #[test]
    fn a_career_from_before_seeding_keeps_the_groups_it_was_promised() {
        assert_eq!(groups_drawn_for(7, true), groups_drawn_for(99, true));
        assert_ne!(groups_drawn_for(7, true), groups_drawn_for(7, false));
    }

    #[test]
    fn draw_keeps_at_most_one_confederation_per_group_except_uefa() {
        let mut game = empty_game();
        schedule_world_cup(&mut game, kickoff(2026), &FORMAT_48);
        let cup = game
            .competitions
            .iter()
            .find(|c| is_world_cup_competition(c))
            .unwrap();
        assert_eq!(cup.groups.len(), 12);
        for group in &cup.groups {
            let mut by_region: std::collections::HashMap<String, usize> =
                std::collections::HashMap::new();
            for team_id in &group.team_ids {
                let region =
                    nations::region_for_code(&nation_code_of_national_team(team_id)).to_string();
                *by_region.entry(region).or_default() += 1;
            }
            for (region, count) in by_region {
                let cap = if region == "europe" { 2 } else { 1 };
                assert!(
                    count <= cap,
                    "group {} holds {count} teams from {region}",
                    group.name
                );
            }
        }
    }

    #[test]
    fn world_cup_awards_a_future_host_with_news() {
        let mut game = empty_game();
        // 2038 is a cup year; its successor 2042 has no real-world host, so the
        // game awards one when the 2038 final is decided.
        schedule_world_cup(&mut game, kickoff(2038), &FORMAT_16);
        for _ in 0..200 {
            let next = game
                .competitions
                .iter()
                .filter(|c| is_world_cup_competition(c))
                .flat_map(|c| c.fixtures.iter())
                .filter(|f| f.status == FixtureStatus::Scheduled)
                .map(|f| f.date.clone())
                .min();
            let Some(date) = next else { break };
            process_world_cup_fixtures_due(&mut game, &date);
        }
        assert!(
            game.world_history.world_cup_host(2042).is_some(),
            "a host should be awarded for the 2042 edition"
        );
        assert!(game.news.iter().any(|a| a.id == "world_cup_host_2042"));
        assert!(game.news.iter().any(|a| a.id == "world_cup_host_bid_2042"));
    }

    #[test]
    fn draw_places_every_team_when_the_field_is_not_a_multiple_of_four() {
        let mut game = empty_game();
        // A degenerate 18-nation field (host ES already present, so no
        // displacement) for the 48-slot format: the draw must not drop the two
        // teams beyond the nearest multiple of four.
        let field: Vec<String> = [
            "ES", "FR", "DE", "IT", "NL", "PT", "BE", "BR", "AR", "UY", "US", "MX", "JP", "KR",
            "SA", "AU", "NG", "EG",
        ]
        .iter()
        .map(|code| code.to_string())
        .collect();
        let field_size = field.len();

        schedule_world_cup_with_field(&mut game, kickoff(2030), &FORMAT_48, Some(field));

        let cup = game
            .competitions
            .iter()
            .find(|c| is_world_cup_competition(c))
            .expect("a World Cup must be scheduled");
        assert_eq!(
            cup.participant_ids.len(),
            field_size,
            "every nation in a non-multiple-of-four field reaches the tournament"
        );
        let placed: usize = cup.groups.iter().map(|group| group.team_ids.len()).sum();
        assert_eq!(placed, field_size, "every nation is drawn into a group");
    }

    #[test]
    fn world_cup_summers_follow_the_real_calendar() {
        assert!(is_world_cup_summer(2022));
        assert!(is_world_cup_summer(2026));
        assert!(is_world_cup_summer(2030));
        assert!(!is_world_cup_summer(2024));
        assert!(!is_world_cup_summer(2025));
    }

    #[test]
    fn schedules_a_full_field_by_synthesising_missing_nations() {
        let mut game = empty_game();
        let players_before = game.players.len();

        schedule_world_cup(&mut game, kickoff(2026), &FORMAT_16);

        let cup = game
            .competitions
            .iter()
            .find(|c| is_world_cup_competition(c))
            .expect("a World Cup must be scheduled");
        assert_eq!(cup.participant_ids.len(), 16);
        assert_eq!(cup.groups.len(), 4);
        assert_eq!(cup.name, "World Cup 2026");
        // An empty world needed everything generated: 16 squads of free agents.
        assert_eq!(game.players.len(), players_before + 16 * 18);
        assert!(game.players.iter().all(|p| p.team_id.is_none()));
        // Every participant has a real national squad.
        for participant in &cup.participant_ids {
            let team = game
                .national_teams
                .iter()
                .find(|t| &t.id == participant)
                .expect("participant national team exists");
            assert!(team.squad_player_ids.len() >= 11);
        }
        // The whole world reads about the kickoff.
        let kickoff_news = game
            .news
            .iter()
            .find(|article| article.id == "world_cup_kickoff_2026")
            .expect("the tournament makes front-page news");
        assert_eq!(
            kickoff_news.headline_key.as_deref(),
            Some("be.news.worldCupKickoff.headline")
        );
        assert_eq!(
            kickoff_news.i18n_params.get("nations"),
            Some(&"16".to_string())
        );
    }

    #[test]
    fn the_host_auto_qualifies_into_the_field() {
        let mut game = empty_game();
        // Award an obscure, weak nation the 2030 hosting rights — one that would
        // never reach the finals on strength alone.
        game.world_history
            .record_world_cup_host(WorldCupHostRecord {
                year: 2030,
                nation_code: "AND".to_string(),
                nation_name: "Andorra".to_string(),
            });

        schedule_world_cup(&mut game, kickoff(2030), &FORMAT_16);

        let cup = game
            .competitions
            .iter()
            .find(|c| is_world_cup_competition(c))
            .expect("a World Cup must be scheduled");
        let host_qualified = cup.participant_ids.iter().any(|id| {
            game.national_teams
                .iter()
                .any(|team| &team.id == id && team.football_nation == "AND")
        });
        assert!(
            host_qualified,
            "the host auto-qualifies into the finals field"
        );
        assert_eq!(cup.participant_ids.len(), 16, "the field size is preserved");
    }

    #[test]
    fn host_injection_displaces_the_weakest_entrant_not_the_last() {
        let mut game = empty_game();
        // A full 16-nation field with explicit rankings. The weakest nation
        // ("N07") sits in the MIDDLE and a strong nation ("N15") sits LAST, so a
        // naive "drop the last entry" would keep N07 and eject N15 — the inverse
        // of what should happen.
        let field: Vec<String> = (0..16).map(|i| format!("N{i:02}")).collect();
        for (index, code) in field.iter().enumerate() {
            let points = if code == "N07" {
                100.0
            } else {
                2000.0 - index as f64
            };
            game.world_history.set_ranking_points(code, points);
        }
        // The host is a 17th nation absent from the already-full field.
        game.world_history
            .record_world_cup_host(WorldCupHostRecord {
                year: 2030,
                nation_code: "HOST".to_string(),
                nation_name: "Host".to_string(),
            });

        schedule_world_cup_with_field(&mut game, kickoff(2030), &FORMAT_16, Some(field));

        let cup = game
            .competitions
            .iter()
            .find(|c| is_world_cup_competition(c))
            .expect("a World Cup must be scheduled");
        let participant_codes: std::collections::HashSet<String> = cup
            .participant_ids
            .iter()
            .filter_map(|id| {
                game.national_teams
                    .iter()
                    .find(|team| &team.id == id)
                    .map(|team| team.football_nation.clone())
            })
            .collect();

        assert_eq!(cup.participant_ids.len(), 16, "the field size is preserved");
        assert!(participant_codes.contains("HOST"), "the host is admitted");
        assert!(
            !participant_codes.contains("N07"),
            "the weakest entrant is the one displaced"
        );
        assert!(
            participant_codes.contains("N15"),
            "a strong nation that merely happens to be last is kept"
        );
    }

    #[test]
    fn region_classification_honours_world_defined_overrides() {
        let mut game = empty_game();
        // The catalog places Brazil in South America.
        assert_ne!(nations::region_for_code("BR"), "europe");

        // A world that assigns Brazil's league to the European region overrides
        // its confederation. select_field and the group draw both classify
        // nations through region_of_code, so the override must win — otherwise
        // the FIFA per-group caps and berth split are computed against the wrong
        // confederation than qualifying used.
        let mut league = League::new(
            "br-league".to_string(),
            "Brazil League".to_string(),
            2030,
            &[],
        );
        league.country_id = Some("BR".to_string());
        league.region_id = Some("europe".to_string());
        game.competitions.push(league);

        assert_eq!(
            region_of_code(&game, "BR"),
            "europe",
            "the draw classifies nations by the world's region map, not the catalog default"
        );
        // The draw and select_field both resolve confederations through
        // region_of_code (not nations::region_for_code), so this override flows
        // into the per-group caps and berth split. A deterministic end-to-end
        // draw assertion isn't possible — the caps are symmetric and the
        // randomised fallback masks an infeasible draw — so this pins the shared
        // classifier the draw depends on; cap *enforcement* is covered by
        // draw_keeps_at_most_one_confederation_per_group_except_uefa.
    }

    #[test]
    fn is_due_respects_the_calendar_and_never_doubles_up() {
        let mut game = empty_game();

        assert!(!schedule_world_cup_if_due(&mut game, kickoff(2025)));
        assert!(game.competitions.is_empty());

        assert!(schedule_world_cup_if_due(&mut game, kickoff(2026)));
        assert_eq!(
            game.competitions
                .iter()
                .filter(|c| is_world_cup_competition(c))
                .count(),
            1
        );

        assert!(
            !schedule_world_cup_if_due(&mut game, kickoff(2026)),
            "a running World Cup must not be scheduled twice"
        );
    }

    #[test]
    fn the_tournament_plays_to_a_champion_with_carry_back() {
        let mut game = empty_game();
        schedule_world_cup(&mut game, kickoff(2026), &FORMAT_16);

        // Play every date in order until no fixtures remain scheduled.
        for _ in 0..200 {
            let next_date = game
                .competitions
                .iter()
                .filter(|c| is_world_cup_competition(c))
                .flat_map(|c| c.fixtures.iter())
                .filter(|f| f.status == FixtureStatus::Scheduled)
                .map(|f| f.date.clone())
                .min();
            let Some(date) = next_date else {
                break;
            };
            assert!(process_world_cup_fixtures_due(&mut game, &date) > 0);
        }

        let cup = game
            .competitions
            .iter()
            .find(|c| is_world_cup_competition(c))
            .unwrap();
        assert!(cup.knockout_rounds.iter().all(|round| round.completed));
        assert_eq!(cup.knockout_rounds.last().unwrap().fixture_ids.len(), 1);

        let champion = world_cup_champion(cup).expect("the final decides a champion");
        assert!(champion.starts_with("nt-"));
        let message = game
            .messages
            .iter()
            .find(|m| m.id == "world_cup_champion_2026")
            .expect("the champion is announced");
        assert_eq!(
            message.subject_key.as_deref(),
            Some("be.msg.worldCupChampion.subject")
        );
        assert!(message.i18n_params.contains_key("nation"));

        // Carry-back reached the squads: tournament players show fatigue.
        assert!(game.players.iter().any(|p| p.condition < 100));

        // The triumph is front-page news and enters the hall of fame.
        let news = game
            .news
            .iter()
            .find(|article| article.id == "world_cup_champion_news_2026")
            .expect("the champion makes front-page news");
        assert_eq!(
            news.headline_key.as_deref(),
            Some("be.news.worldCupChampion.headline")
        );
        let record = game
            .world_history
            .world_cup_champions
            .first()
            .expect("the champion is recorded for the hall of fame");
        assert_eq!(record.year, 2026);
        assert!(!record.nation_name.is_empty());
    }

    /// Play `game`'s World Cup through to its champion. Returns the date of the
    /// final, so a caller can carry on simulating the days after it.
    fn play_to_the_final(game: &mut Game) -> String {
        let mut last = String::new();
        for _ in 0..200 {
            let next_date = game
                .competitions
                .iter()
                .filter(|c| is_world_cup_competition(c))
                .flat_map(|c| c.fixtures.iter())
                .filter(|f| f.status == FixtureStatus::Scheduled)
                .map(|f| f.date.clone())
                .min();
            let Some(date) = next_date else {
                break;
            };
            process_world_cup_fixtures_due(game, &date);
            last = date;
        }
        last
    }

    /// The day after `date`.
    fn day_after(date: &str) -> String {
        Day::parse_lenient(date).unwrap().add_days(1).to_iso()
    }

    #[test]
    fn the_champion_is_announced_exactly_once() {
        let mut game = empty_game();
        schedule_world_cup(&mut game, kickoff(2026), &FORMAT_16);
        let final_day = play_to_the_final(&mut game);

        // Counted, not found: `.find()` passes just as happily on a duplicate.
        assert_eq!(
            game.messages
                .iter()
                .filter(|m| m.id == "world_cup_champion_2026")
                .count(),
            1
        );
        assert_eq!(game.world_history.world_cup_champions.len(), 1);

        // The tournament stays in `competitions` until the next rollover, so the
        // days after the final keep re-entering the announcement path.
        let mut day = day_after(&final_day);
        for _ in 0..30 {
            process_world_cup_fixtures_due(&mut game, &day);
            day = day_after(&day);
        }
        assert_eq!(
            game.messages
                .iter()
                .filter(|m| m.id == "world_cup_champion_2026")
                .count(),
            1
        );
    }

    #[test]
    fn clearing_the_inbox_does_not_re_announce_the_champion() {
        // The reported bug (#520): the guard used to be "is this message still in
        // the inbox", so deleting it invited the announcement straight back.
        let mut game = empty_game();
        schedule_world_cup(&mut game, kickoff(2026), &FORMAT_16);
        let final_day = play_to_the_final(&mut game);
        assert!(
            game.messages
                .iter()
                .any(|m| m.id == "world_cup_champion_2026")
        );

        game.messages.clear();

        let mut day = day_after(&final_day);
        for _ in 0..30 {
            process_world_cup_fixtures_due(&mut game, &day);
            day = day_after(&day);
        }
        assert!(
            game.messages.is_empty(),
            "a deleted announcement must stay deleted, got {:?}",
            game.messages.iter().map(|m| &m.id).collect::<Vec<_>>()
        );
        assert_eq!(game.world_history.world_cup_champions.len(), 1);
    }

    /// The international windows of the season starting in `year`'s August.
    fn season_windows(year: i32) -> Vec<String> {
        season_window_dates(year)
    }

    #[test]
    fn a_full_campaign_plays_real_formats_across_two_seasons() {
        let mut game = empty_game();
        // Scheduled two summers before the 2026 cup: the full campaign.
        schedule_world_cup_qualifying(&mut game, 2026, &season_windows(2024));
        let qualifying = game
            .competitions
            .iter()
            .find(|c| is_world_cup_qualifying(c))
            .expect("qualifying is scheduled");

        // CONMEBOL plays one all-play-all league; every other confederation
        // plays groups of at most five.
        let conmebol: Vec<_> = qualifying
            .groups
            .iter()
            .filter(|group| group.name.starts_with("conmebol"))
            .collect();
        assert_eq!(conmebol.len(), 1, "CONMEBOL is a single league");
        assert_eq!(conmebol[0].team_ids.len(), 10);
        for group in &qualifying.groups {
            if !group.name.starts_with("conmebol") {
                assert!(
                    group.team_ids.len() <= FULL_CAMPAIGN_GROUP_SIZE,
                    "{} exceeds the full-campaign group size",
                    group.name
                );
            }
        }

        // Home and away: every ordered pair in a group meets exactly once.
        for group in &qualifying.groups {
            for home in &group.team_ids {
                for away in &group.team_ids {
                    if home == away {
                        continue;
                    }
                    let meetings = qualifying
                        .fixtures
                        .iter()
                        .filter(|f| &f.home_team_id == home && &f.away_team_id == away)
                        .count();
                    assert_eq!(meetings, 1, "{home} hosts {away} exactly once");
                }
            }
        }

        // The campaign spans both seasons' windows and leaves the final (June
        // of the cup year) window free for the inter-confederation playoff.
        let season_two = season_windows(2025);
        let mut campaign_days: std::collections::HashSet<String> =
            crate::national_team::international_window_span_dates(&season_windows(2024))
                .into_iter()
                .collect();
        campaign_days.extend(crate::national_team::international_window_span_dates(
            &season_two[..season_two.len() - 1],
        ));
        assert!(
            qualifying
                .fixtures
                .iter()
                .all(|f| campaign_days.contains(&f.date)),
            "every match sits on a campaign window, none on the playoff window"
        );
        assert!(
            qualifying
                .fixtures
                .iter()
                .any(|f| f.date.starts_with("2024")),
            "the campaign opens in the first season"
        );
        assert!(
            qualifying
                .fixtures
                .iter()
                .any(|f| f.date.starts_with("2026-03")),
            "the campaign runs to the second season's March window"
        );
    }

    #[test]
    fn continuing_a_campaign_redates_only_the_unplayed_fixtures() {
        let mut game = empty_game();
        schedule_world_cup_qualifying(&mut game, 2026, &season_windows(2024));

        // Play the first season only up to the club season's end in May: the
        // rollover outruns the June window, leaving its fixtures scheduled.
        for date in crate::national_team::international_window_span_dates(&season_windows(2024))
            .into_iter()
            .filter(|date| date.as_str() < "2025-06-01")
        {
            process_world_cup_fixtures_due(&mut game, &date);
        }
        let (played_before, scheduled_before): (Vec<(String, String)>, usize) = {
            let qualifying = game
                .competitions
                .iter()
                .find(|c| is_world_cup_qualifying(c))
                .unwrap();
            let played = qualifying
                .fixtures
                .iter()
                .filter(|f| f.status == FixtureStatus::Completed)
                .map(|f| (f.id.clone(), f.date.clone()))
                .collect();
            let scheduled = qualifying
                .fixtures
                .iter()
                .filter(|f| f.status == FixtureStatus::Scheduled)
                .count();
            (played, scheduled)
        };
        assert!(!played_before.is_empty(), "the first season plays matches");
        assert!(scheduled_before > 0, "the second season's share remains");
        let stranded_before = {
            let qualifying = game
                .competitions
                .iter()
                .find(|c| is_world_cup_qualifying(c))
                .unwrap();
            qualifying
                .fixtures
                .iter()
                .filter(|f| f.status == FixtureStatus::Scheduled && f.date.starts_with("2025-06"))
                .count()
        };
        assert!(
            stranded_before > 0,
            "the June window is outrun by the rollover"
        );

        let season_two = season_windows(2025);
        continue_world_cup_qualifying(&mut game, &season_two);

        let qualifying = game
            .competitions
            .iter()
            .find(|c| is_world_cup_qualifying(c))
            .unwrap();
        // Played fixtures keep their dates and results.
        for (fixture_id, date) in &played_before {
            let fixture = qualifying
                .fixtures
                .iter()
                .find(|f| &f.id == fixture_id)
                .expect("played fixtures survive the rollover");
            assert_eq!(&fixture.date, date, "a played fixture keeps its date");
            assert_eq!(fixture.status, FixtureStatus::Completed);
        }
        // The outrun June fixtures were settled, not dragged into the new
        // season; every remaining fixture sits on the new season's windows,
        // clear of the playoff's June window.
        let second_days: std::collections::HashSet<String> =
            crate::national_team::international_window_span_dates(
                &season_two[..season_two.len() - 1],
            )
            .into_iter()
            .collect();
        let remaining: Vec<_> = qualifying
            .fixtures
            .iter()
            .filter(|f| f.status == FixtureStatus::Scheduled)
            .collect();
        assert_eq!(
            remaining.len(),
            scheduled_before - stranded_before,
            "the finished season's stranded fixtures are settled, the rest kept"
        );
        assert!(
            remaining.iter().all(|f| second_days.contains(&f.date)),
            "unplayed fixtures land on the continuing season's windows"
        );
    }

    #[test]
    fn a_finished_campaign_stages_a_visible_playoff_that_decides_the_berths() {
        let mut game = empty_game();
        schedule_world_cup_qualifying(&mut game, 2026, &season_windows(2024));

        // Play the whole campaign: both seasons' windows up to March.
        let season_two = season_windows(2025);
        for date in crate::national_team::international_window_span_dates(&season_windows(2024)) {
            process_world_cup_fixtures_due(&mut game, &date);
        }
        for date in crate::national_team::international_window_span_dates(
            &season_two[..season_two.len() - 1],
        ) {
            process_world_cup_fixtures_due(&mut game, &date);
        }

        // Groups done by March: the June playoff is staged and in the news.
        {
            let playoff = game
                .competitions
                .iter()
                .find(|c| is_world_cup_playoff(c))
                .expect("a finished campaign stages the visible playoff");
            assert_eq!(playoff.season, 2026);
            assert_eq!(playoff.knockout_rounds.len(), 1);
            assert_eq!(
                playoff.knockout_rounds[0].name, "Semifinal",
                "six teams, and still not a round of 6"
            );
            assert_eq!(
                playoff.knockout_rounds[0].fixture_ids.len(),
                2,
                "four teams contest the preliminaries"
            );
            assert_eq!(
                playoff.knockout_rounds[0].bye_team_ids.len(),
                2,
                "the two seeds bye straight to the finals"
            );
            assert!(
                playoff
                    .fixtures
                    .iter()
                    .all(|f| f.date.starts_with("2026-06")),
                "the playoff owns the June window"
            );
            assert!(
                game.news
                    .iter()
                    .any(|a| a.id == "world_cup_playoff_draw_2026")
            );
        }

        // June: preliminaries, then two parallel finals; two berths decided.
        for date in crate::national_team::international_window_span_dates(
            &season_two[season_two.len() - 1..],
        ) {
            process_world_cup_fixtures_due(&mut game, &date);
        }
        let winners = {
            let playoff = game
                .competitions
                .iter()
                .find(|c| is_world_cup_playoff(c))
                .unwrap();
            assert_eq!(playoff.knockout_rounds.len(), 2, "the finals are seeded");
            assert_eq!(
                playoff.knockout_rounds[1].name, "Final",
                "four teams in two finals, not a semifinal"
            );
            assert!(playoff.knockout_rounds.iter().all(|round| round.completed));
            playoff_winners_of(playoff).expect("the finals decide two qualifiers")
        };
        assert_eq!(winners.len(), INTER_CONFED_PLAYOFF_SPOTS);
        assert!(
            game.news.iter().any(|a| a.id == "world_cup_playoff_2026"),
            "the qualifiers make the news the moment the finals are played"
        );

        // The rollover field takes the played winners, not a synthetic redraw.
        let host = host_for_year(&game, 2026);
        let field = qualified_field_from_game(&mut game, FORMAT_48.field, host.as_deref())
            .expect("a field");
        assert_eq!(field.len(), FORMAT_48.field);
        let distinct: std::collections::HashSet<&String> = field.iter().collect();
        assert_eq!(
            distinct.len(),
            field.len(),
            "qualified nations are distinct"
        );
        for winner in &winners {
            assert!(
                field.contains(winner),
                "playoff winner {winner} takes a berth in the field"
            );
        }
    }

    #[test]
    fn a_may_rollover_settles_the_june_playoff_instead_of_dropping_it() {
        let mut game = empty_game();
        schedule_world_cup_qualifying(&mut game, 2026, &season_windows(2024));

        // Play the campaign through the March window only — the club season
        // ends in mid-May, before the playoff's June dates.
        let season_two = season_windows(2025);
        for date in crate::national_team::international_window_span_dates(&season_windows(2024)) {
            process_world_cup_fixtures_due(&mut game, &date);
        }
        for date in crate::national_team::international_window_span_dates(
            &season_two[..season_two.len() - 1],
        ) {
            process_world_cup_fixtures_due(&mut game, &date);
        }
        {
            let playoff = game
                .competitions
                .iter()
                .find(|c| is_world_cup_playoff(c))
                .expect("the playoff is staged for June");
            assert!(
                playoff
                    .fixtures
                    .iter()
                    .all(|f| f.status == FixtureStatus::Scheduled),
                "the playoff has not been played yet"
            );
        }

        // The rollover arrives in May: the outstanding bracket is played out.
        settle_outstanding_qualifying(&mut game);
        let winners = {
            let playoff = game
                .competitions
                .iter()
                .find(|c| is_world_cup_playoff(c))
                .unwrap();
            assert!(
                playoff.knockout_rounds.len() == 2
                    && playoff.knockout_rounds.iter().all(|round| round.completed),
                "settling plays the preliminaries and both finals"
            );
            playoff_winners_of(playoff).expect("the settled bracket decides two qualifiers")
        };

        // The field reads those played winners.
        let host = host_for_year(&game, 2026);
        let field = qualified_field_from_game(&mut game, FORMAT_48.field, host.as_deref())
            .expect("a field");
        assert_eq!(field.len(), FORMAT_48.field);
        for winner in &winners {
            assert!(
                field.contains(winner),
                "settled winner {winner} is in the field"
            );
        }
    }

    fn codes(prefix: &str, count: usize) -> Vec<String> {
        (0..count).map(|n| format!("{prefix}{n}")).collect()
    }

    fn regions_of(teams: &[(&[String], &str)]) -> HashMap<String, String> {
        teams
            .iter()
            .flat_map(|(codes, region)| codes.iter().map(|code| (code.clone(), region.to_string())))
            .collect()
    }

    /// Given thirteen empty groups but the last, which already holds an Asian side, and a pot of
    ///       thirteen Asian sides, which the one-per-confederation cap cannot place
    /// When the pot is placed
    /// Then the search gives up within moments, rather than trying every one of the 13! orders
    ///      the first twelve groups allow before finding the last one full every time
    #[test]
    fn a_pot_the_confederation_caps_cannot_place_is_given_up_on_quickly() {
        let pot = codes("AS", 13);
        let seeded = vec!["ASX".to_string()];
        let regions = regions_of(&[(&pot, "asia"), (&seeded, "asia")]);
        let mut groups: Vec<Vec<String>> = vec![Vec::new(); 13];
        groups[12].push("ASX".to_string());
        let (sender, receiver) = std::sync::mpsc::channel();

        std::thread::spawn(move || {
            let mut used = vec![false; pot.len()];
            let placed = place_pot(&pot, &mut used, 0, &mut groups, &regions);
            let _ = sender.send(placed);
        });

        let placed = receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the search for an impossible pot was still running after five seconds");
        assert!(!placed);
    }

    /// Given twelve groups, all but the first already holding an Asian side, and a pot of eleven
    ///       African sides and one Asian side, the Asian side last
    /// When the pot is placed
    /// Then it is placed with one team in every group, the Asian side in the first group: the
    ///      only placement there is, behind 11 × 10! orders that start with an African side there
    #[test]
    fn a_pot_whose_only_placement_comes_last_in_search_order_is_still_placed() {
        let africa = codes("AF", 11);
        let asia = codes("AS", 12);
        let regions = regions_of(&[(&africa, "africa"), (&asia, "asia")]);
        let mut pot = africa.clone();
        pot.push(asia[0].clone());
        let mut groups: Vec<Vec<String>> = (0..12)
            .map(|group| {
                if group == 0 {
                    Vec::new()
                } else {
                    vec![asia[group].clone()]
                }
            })
            .collect();
        let mut used = vec![false; pot.len()];

        let placed = place_pot(&pot, &mut used, 0, &mut groups, &regions);

        assert!(placed);
        assert_eq!(groups[0], vec![asia[0].clone()]);
        assert!(groups[1..].iter().all(|group| group.len() == 2));
    }

    /// Given three groups, the third already holding an African side, and a pot of a European, an
    ///       Asian and an African side, in that order
    /// When the pot is placed
    /// Then the European goes first, as the full search would put him: Europe to the first group,
    ///      Africa to the second, Asia to the third. Placing the European first leaves the African
    ///      only the second group and the Asian the third, so a feasibility check that cannot move
    ///      an already-matched team (or forgets which it has tried) wrongly prunes that branch,
    ///      and the draw stops being the one a seed always drew
    #[test]
    fn the_feasibility_check_keeps_every_branch_the_full_search_would_take() {
        let europe = codes("EU", 1);
        let asia = codes("AS", 1);
        let africa = codes("AF", 2);
        let regions = regions_of(&[(&europe, "europe"), (&asia, "asia"), (&africa, "africa")]);
        let pot = vec![europe[0].clone(), asia[0].clone(), africa[0].clone()];
        let mut groups = vec![Vec::new(), Vec::new(), vec![africa[1].clone()]];
        let mut used = vec![false; pot.len()];

        let placed = place_pot(&pot, &mut used, 0, &mut groups, &regions);

        assert!(placed);
        assert_eq!(
            groups,
            vec![
                vec![europe[0].clone()],
                vec![africa[0].clone()],
                vec![africa[1].clone(), asia[0].clone()],
            ]
        );
    }

    /// Given three groups, the second and third already holding an Asian side, and a pot of two
    ///       African sides and one Asian one, in that order
    /// When the pot is placed
    /// Then it is placed, by backtracking out of the first choices: the Asian side goes to the
    ///      first group, the only one that can take it, and every group keeps to the cap
    #[test]
    fn a_pot_that_needs_backtracking_is_still_placed_within_the_caps() {
        let africa = codes("AF", 2);
        let asia = codes("AS", 3);
        let regions = regions_of(&[(&africa, "africa"), (&asia, "asia")]);
        let pot = vec![africa[0].clone(), africa[1].clone(), asia[0].clone()];
        let mut groups = vec![Vec::new(), vec![asia[1].clone()], vec![asia[2].clone()]];
        let mut used = vec![false; pot.len()];

        let placed = place_pot(&pot, &mut used, 0, &mut groups, &regions);

        assert!(placed);
        assert_eq!(groups[0], vec![asia[0].clone()]);
        assert!(
            groups
                .iter()
                .all(|group| group.iter().filter(|code| regions[*code] == "asia").count() <= 1)
        );
    }
    /// Given continental progression and qualifying completion in one processor call, When
    /// a new playoff displaces that freshly drawn final, Then its date was never shown as postponed.
    #[test]
    fn a_playoff_draw_keeps_a_fresh_continental_final_unmarked() {
        let mut game = empty_game();
        schedule_world_cup_qualifying(&mut game, 2026, &season_windows(2024));
        let mut last_day = None;
        for _ in 0..400 {
            let dates: std::collections::BTreeSet<_> = game
                .competitions
                .iter()
                .filter(|c| is_world_cup_qualifying(c))
                .flat_map(|c| &c.fixtures)
                .filter(|f| f.status == FixtureStatus::Scheduled)
                .map(|f| f.date.clone())
                .collect();
            if dates.len() == 1 {
                last_day = dates.into_iter().next();
                break;
            }
            let date = dates
                .into_iter()
                .next()
                .expect("qualifying still has matches");
            process_world_cup_fixtures_due(&mut game, &date);
        }
        let day = last_day.expect("one final qualifying date");
        let date = |s: &str| Day::parse_lenient(s).unwrap();
        let mut oracle = game.clone();
        process_world_cup_fixtures_due(&mut oracle, &day);
        let playoff = oracle
            .competitions
            .iter()
            .find(|c| is_world_cup_playoff(c))
            .expect("the campaign stages its playoff");
        let prelim = playoff.fixtures.first().unwrap();
        let entrant = prelim.home_team_id.clone();
        let busy: std::collections::BTreeSet<_> = game
            .competitions
            .iter()
            .flat_map(|c| &c.fixtures)
            .filter(|f| date(&f.date).days_since(date(&day)).abs() < 3)
            .flat_map(|f| [&f.home_team_id, &f.away_team_id])
            .cloned()
            .collect();
        let others: Vec<_> = game
            .national_teams
            .iter()
            .filter(|n| !busy.contains(&n.id) && !playoff.participant_ids.contains(&n.id))
            .take(3)
            .map(|n| n.id.clone())
            .collect();
        assert_eq!(others.len(), 3);
        let entrants = vec![
            entrant.clone(),
            others[0].clone(),
            others[1].clone(),
            others[2].clone(),
        ];
        let start = Day::parse_lenient(&day).unwrap().midnight();
        let mut continental = crate::schedule::generate_knockout_cup(
            "Delayed continental cup",
            2026,
            &entrants,
            start,
            CompetitionType::InternationalNation,
            CompetitionScope::Continental,
        );
        continental.priority = 10_000;
        let final_day = season_window_dates(2025).pop().unwrap();

        continental.rules.knockout_round_gap_days = date(&final_day).days_since(date(&day)) as u32;
        for fixture in &mut continental.fixtures {
            if fixture.home_team_id == entrant || fixture.away_team_id == entrant {
                fixture.date = "2023-01-01".into();
                fixture.status = FixtureStatus::Completed;
                fixture.result = Some(domain::league::MatchResult {
                    home_goals: u8::from(fixture.home_team_id == entrant),
                    away_goals: u8::from(fixture.away_team_id == entrant),
                    ..Default::default()
                });
            } else {
                fixture.date = day.clone();
            }
        }
        let cup_id = continental.id.clone();
        game.competitions.push(continental);
        assert!(crate::national_tournament::process_fixtures_due(&mut game, &day) > 1);
        assert!(game.competitions.iter().any(is_world_cup_playoff));
        let cup = game.competitions.iter().find(|c| c.id == cup_id).unwrap();
        assert_eq!(cup.knockout_rounds.len(), 2);
        let final_id = &cup.knockout_rounds[1].fixture_ids[0];
        let final_tie = cup.fixtures.iter().find(|f| &f.id == final_id).unwrap();
        assert!(
            final_tie.date > final_day,
            "the higher-priority playoff must actually displace the final"
        );
        assert!(
            final_tie.postponement.is_none(),
            "the final was drawn during this call, never shown on its original date"
        );
    }
}
