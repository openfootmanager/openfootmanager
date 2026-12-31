mod career_history;
mod club_league;
mod league_awards;
mod player_statistics;
mod season_letter;
mod season_preview;
use crate::game::Game;
use crate::promotion::Direction;
use crate::season_awards::final_season_awards;
use chrono::{DateTime, Datelike, Duration, Utc};
pub(crate) use club_league::club_league_tables;
pub use club_league::{club_league_table, club_league_table_in, followed_club, user_division};
use domain::league::{
    CompetitionFormat, CompetitionScope, CompetitionType, FixtureStatus, League, StandingEntry,
};
use domain::manager::Manager;
use domain::message::*;
use domain::staff::{Staff, StaffAttributes, StaffRole};
use domain::team::{FinancialTransaction, FinancialTransactionKind, TeamSeasonRecord};
use season_letter::{season_review_body, users_season_verdict};
pub use season_preview::{division_phase, division_tier};
use std::collections::HashSet;

mod berths;
pub(crate) mod season_calendar;
pub(crate) use berths::table_zones;
pub use berths::{
    berth_qualified_entrants, competition_has_incoming_berths, continental_qualified_entrants,
    resolve_continental_fields,
};

/// The league fixtures a season of `team_count` clubs over `legs` legs holds: every club meets
/// every other once per leg. Odd-sized leagues reach the same total via byes.
pub fn expected_fixture_count(team_count: usize, legs: u8) -> Option<usize> {
    (team_count >= 2).then(|| team_count * (team_count - 1) / 2 * usize::from(legs))
}

pub fn has_full_schedule(league: &League) -> bool {
    let legs = crate::schedule::league_table_legs(league);
    match expected_fixture_count(league.standings.len(), legs) {
        Some(expected_fixture_count) => {
            league
                .fixtures
                .iter()
                .filter(|fixture| fixture.counts_for_league_standings())
                .count()
                == expected_fixture_count
        }
        None => false,
    }
}

/// Returns true if at least one competitive fixture has been completed or any
/// standing entry records a played match. Used as a guard to prevent premature
/// end-of-season processing for a season that has not yet kicked off.
pub fn season_has_started(league: &League) -> bool {
    league
        .fixtures
        .iter()
        .any(|f| f.counts_for_league_standings() && f.status == FixtureStatus::Completed)
        || league.standings.iter().any(|e| e.played > 0)
}

/// True when a league's season has started and no more scheduled fixtures
/// remain. Unlike `is_league_complete` this does not require a full schedule to
/// be present — which makes it suitable for prize money / history distribution
/// where we only want to skip leagues that are actively in-progress.
pub(crate) fn is_league_season_ended(league: &League) -> bool {
    season_has_started(league)
        && !league
            .fixtures
            .iter()
            .any(|f| f.counts_for_league_standings() && f.status == FixtureStatus::Scheduled)
}

pub fn is_league_complete(league: &League) -> bool {
    season_has_started(league)
        && has_full_schedule(league)
        && league
            .fixtures
            .iter()
            .filter(|fixture| fixture.counts_for_league_standings())
            .all(|fixture| fixture.status == FixtureStatus::Completed)
}

/// Whether the rollover regenerates this competition. League tables that are mid-season (started
/// but not finished) return false so their fixtures are not wiped during a hemisphere-foreign
/// rollover. A cup is regenerated once its edition is finished, or when it has no fixtures yet
/// (freshly-seeded cups must receive new participants each season). A cup with a tie still to
/// play, a final the calendar postponed past the league's last round, say, is kept: the sweep
/// plays or moves it, and it is never dropped unplayed.
pub fn is_regenerated_at_rollover(competition: &League) -> bool {
    match competition.rules.format {
        CompetitionFormat::LeagueTable => is_league_season_ended(competition),
        CompetitionFormat::Knockout | CompetitionFormat::GroupAndKnockout => {
            is_cup_edition_finished(competition)
        }
    }
}

/// The competitions a rollover now would leave running, with everything still counted for them.
pub(crate) fn competitions_still_in_play(game: &Game) -> std::collections::HashSet<String> {
    game.competitions_in_play()
        .iter()
        .filter(|competition| !is_regenerated_at_rollover(competition))
        .map(|competition| competition.id.clone())
        .collect()
}

/// A cup with nothing in it is a fresh one; otherwise it is finished once every tie is played.
/// The round bookkeeping is not asked: a round closes, and the next one is drawn, in the same step
/// that records its last result.
pub(crate) fn is_cup_edition_finished(cup: &League) -> bool {
    cup.fixtures
        .iter()
        .all(|fixture| fixture.status == FixtureStatus::Completed)
}

/// The user's own league tables: every league-table competition his club plays in (two for a
/// split season, the Apertura and the Clausura).
fn user_league_tables(game: &Game) -> Vec<&League> {
    let user_id = game.manager.team_id.as_deref().unwrap_or_default();
    game.competitions
        .iter()
        .filter(|c| {
            c.rules.format == CompetitionFormat::LeagueTable
                && c.participant_ids.iter().any(|id| id == user_id)
        })
        .collect()
}

/// The league tables whose fixtures decide whether the user's season is over, as
/// [`is_season_complete`] reads them: his own league tables; every league table for a manager with
/// none (out of work, or international-only); the legacy single league when the game holds no
/// competitions. A status that counts what is left of the season counts these, so it never
/// disagrees with the rule that lets the season roll over.
pub fn season_tables(game: &Game) -> Vec<&League> {
    if game.competitions.is_empty() {
        return game.league.iter().collect();
    }
    let user_leagues = user_league_tables(game);
    if !user_leagues.is_empty() {
        return user_leagues;
    }
    game.competitions
        .iter()
        .filter(|c| c.rules.format == CompetitionFormat::LeagueTable)
        .collect()
}

/// Check if the season is complete for the purposes of allowing rollover.
/// Only the user's own league(s) gate the button; foreign leagues on different
/// hemispheres may still be in progress and are skipped during regeneration.
pub fn is_season_complete(game: &Game) -> bool {
    // Only the user's own league(s) gate the season-complete button. Other
    // leagues (different hemisphere, foreign divisions) may still be in
    // progress without blocking the rollover.
    if !game.competitions.is_empty() {
        let user_leagues = user_league_tables(game);
        if !user_leagues.is_empty() {
            if !user_leagues.iter().copied().all(is_league_complete) {
                return false;
            }
            // The rest of the user's own pyramid has to be finished too, or the
            // rollover fires while a division below is still playing and the
            // ladder skips the whole country. Brazil is the shipped case: its
            // first division starts in January and its second in March, so at
            // the first division's last matchday the second still had eight
            // rounds to go. Promotion happened every *other* season, and the
            // second division skipped a calendar year each time.
            //
            // Waiting costs nothing on the calendar — the first division's next
            // season still starts on its own date in January. Only tiers that
            // have actually kicked off can block, so a division whose fixtures
            // were never generated cannot strand a career.
            let user_countries: std::collections::BTreeSet<&str> = user_leagues
                .iter()
                .filter_map(|league| league.country_id.as_deref())
                .collect();
            let today = game.clock.current_date.format("%Y-%m-%d").to_string();
            let countrymen_still_playing = game.competitions.iter().any(|competition| {
                crate::world::ladder::is_ladder_table(competition)
                    && competition
                        .country_id
                        .as_deref()
                        .is_some_and(|country| user_countries.contains(country))
                    && season_has_started(competition)
                    && !is_league_season_ended(competition)
                    && has_a_fixture_still_to_come(competition, &today)
            });
            return !countrymen_still_playing;
        }
        // Fallback when user has no known league (e.g. international-only):
        // all league tables must complete before rollover is available.
        let all_leagues: Vec<&League> = game
            .competitions
            .iter()
            .filter(|c| c.rules.format == CompetitionFormat::LeagueTable)
            .collect();
        return !all_leagues.is_empty() && all_leagues.into_iter().all(is_league_season_ended);
    }
    // Legacy single-league path.
    let leagues: Vec<&League> = game.league.iter().collect();
    !leagues.is_empty() && leagues.into_iter().all(is_league_complete)
}

const PRIZE_MONEY_BY_POSITION: [i64; 10] = [
    5_000_000, 3_000_000, 1_500_000, 750_000, 400_000, 300_000, 250_000, 200_000, 175_000, 150_000,
];

const SEASON_PAYOUT_LEDGER_DESCRIPTION_KEY: &str = "be.msg.seasonPayout.ledgerDescription";

fn backend_text_with_params(key: &str, params: [(&str, String); 2]) -> String {
    let mut text = String::from(key);

    for (index, (param_name, param_value)) in params.into_iter().enumerate() {
        text.push(if index == 0 { '?' } else { '&' });
        text.push_str(param_name);
        text.push('=');
        text.push_str(&param_value);
    }

    text
}

// The finishing place goes as a bare number: the frontend writes it as an ordinal in the player's
// language (`ordinal` in `resolveParamValues`), never an English suffix from here.
fn prize_money_ledger_description(season: u32, position: u32) -> String {
    backend_text_with_params(
        SEASON_PAYOUT_LEDGER_DESCRIPTION_KEY,
        [
            ("season", season.to_string()),
            ("position", position.to_string()),
        ],
    )
}

fn prize_money_for_position(position: u32) -> i64 {
    if position == 0 {
        return 0;
    }

    PRIZE_MONEY_BY_POSITION
        .get(position.saturating_sub(1) as usize)
        .copied()
        .unwrap_or(150_000)
}

/// Prize money for a finishing position, halved for each tier below the top
/// flight (tier 0 = top division).
fn division_prize_money(position: u32, tier: u32) -> i64 {
    prize_money_for_position(position) >> tier
}

/// True when `competition` still has a match the day loop can reach.
///
/// A fixture is played on the day it is dated, and the loop never looks back,
/// so one the clock has already passed is unreachable and its competition will
/// never report its season ended. Such a tier is stale rather than playing, and
/// waiting on it would mean the season could never complete at all: the
/// rollover would refuse forever and the end-of-season screen would never
/// appear — the very failure the country-wide wait exists to prevent.
fn has_a_fixture_still_to_come(competition: &League, today: &str) -> bool {
    competition.fixtures.iter().any(|fixture| {
        fixture.counts_for_league_standings()
            && fixture.status == FixtureStatus::Scheduled
            && fixture.date.as_str() >= today
    })
}

/// The clubs a competition registers.
fn division_roster(league: &League) -> std::collections::BTreeSet<&str> {
    league.participant_ids.iter().map(String::as_str).collect()
}

fn domestic_division(league: &League) -> Option<(Option<&str>, std::collections::BTreeSet<&str>)> {
    (!league.participant_ids.is_empty() && crate::world::ladder::is_ladder_table(league))
        .then(|| (league.country_id.as_deref(), division_roster(league)))
}

/// All tables of repeated domestic divisions, including the first half seen.
pub(crate) fn split_table_ids(competitions: &[League]) -> std::collections::HashSet<&str> {
    let mut first = std::collections::HashMap::new();
    let mut split = std::collections::HashSet::new();
    for league in competitions {
        let Some(key) = domestic_division(league) else {
            continue;
        };
        let id = league.id.as_str();
        if let Some(other) = first.insert(key, id) {
            split.extend([other, id]);
        }
    }
    split
}

/// The date a competition last played, or `None` if it never has.
///
/// This is what decides which of a country's repeated tables counts: the half
/// the year ended on. One definition, because the payout and the user's own
/// summary must pick the same one — a club crowned champion from the opening
/// table and paid for second from the closing one is telling the player two
/// different stories about the same season.
fn division_finished_on(league: &League) -> Option<&str> {
    league
        .fixtures
        .iter()
        .filter(|fixture| fixture.status == FixtureStatus::Completed)
        .map(|fixture| fixture.date.as_str())
        .max()
}

/// Reduce a country's tables to one per division.
///
/// A split-season country plays the same clubs through an Apertura and a
/// Clausura, which are two competitions over one division. Counted separately
/// they were ranked as though the second were a tier below the first, so an
/// Argentine club banked a top-flight prize for one half and a second-division
/// prize for the other — 7,500,000 for a single year — and its career history
/// gained two entries every season.
///
/// The half that finishes last is the one kept: it is the table the club ends
/// its year on. `group` is already ordered by rank, and that order is preserved.
fn collapse_repeated_divisions(group: &mut Vec<&League>) {
    let roster = division_roster;
    let finished_on = division_finished_on;

    let mut kept: Vec<&League> = Vec::with_capacity(group.len());
    for league in group.iter().copied() {
        match kept
            .iter()
            .position(|other| !roster(other).is_empty() && roster(other) == roster(league))
        {
            Some(index) if finished_on(league) > finished_on(kept[index]) => kept[index] = league,
            Some(_) => {}
            None => kept.push(league),
        }
    }
    *group = kept;
}

/// A division whose season has just been played out: its final table, how far
/// down its own pyramid it sits, and the season it belongs to.
struct FinishedDivision {
    competition_id: String,
    standings: Vec<StandingEntry>,
    tier: u32,
    season: u32,
}

/// Final standings for every league-table competition that has finished,
/// falling back to the legacy single league.
///
/// Tier is the division's rank among *all* the leagues sharing a country,
/// not just the finished ones. Ranking the finished ones alone made a second
/// division the top flight whenever the first was still playing, and prize
/// money is halved per tier — so its champion banked a top-flight 5,000,000
/// instead of 2,500,000.
///
/// Each division also carries its own season. The caller used to stamp every
/// record with the *user's* season, which mislabels a foreign league running on
/// another calendar: its 2034 results were recorded as 2035.
fn division_standings_with_tiers(game: &Game) -> Vec<FinishedDivision> {
    if game.competitions.is_empty() {
        return game
            .league
            .iter()
            .map(|league| FinishedDivision {
                competition_id: league.id.clone(),
                standings: league.sorted_standings(),
                tier: 0,
                season: league.season,
            })
            .collect();
    }

    let mut divisions: Vec<FinishedDivision> = ladder_rungs(game)
        .into_iter()
        .filter(|(_, league)| is_league_season_ended(league)) // ranked, but nothing to pay out or record yet
        .map(|(tier, league)| FinishedDivision {
            competition_id: league.id.clone(),
            standings: league.sorted_standings(),
            tier,
            season: league.season,
        })
        .collect();
    let standalone = standalone_leagues(game);
    for league in standalone {
        if !is_league_season_ended(league) {
            continue;
        }
        divisions.push(FinishedDivision {
            competition_id: league.id.clone(),
            standings: league.sorted_standings(),
            tier: 0,
            season: league.season,
        });
    }
    divisions
}

/// The leagues that belong to no country, each its own top flight.
fn standalone_leagues(game: &Game) -> Vec<&League> {
    game.competitions
        .iter()
        .filter(|competition| crate::world::ladder::is_ladder_table(competition))
        .filter(|league| league.country_id.is_none())
        .collect()
}

/// The tier of every competition on a country's league ladder, top flight 0: the rungs
/// `ladder_rungs` keeps, and also the older half of a repeated division (an Apertura the Clausura
/// replaced), which sits on the same rung as the table that replaced it and still has season
/// records that name it.
pub(crate) fn ladder_tiers(game: &Game) -> std::collections::HashMap<&str, u32> {
    let rungs = ladder_rungs(game);
    let mut tiers: std::collections::HashMap<&str, u32> = rungs
        .iter()
        .map(|(tier, league)| (league.id.as_str(), *tier))
        .collect();
    for competition in game
        .competitions
        .iter()
        .filter(|competition| crate::world::ladder::is_ladder_table(competition))
    {
        if tiers.contains_key(competition.id.as_str()) {
            continue;
        }
        let roster = division_roster(competition);
        if roster.is_empty() {
            continue;
        }
        if let Some((tier, _)) = rungs.iter().find(|(_, kept)| {
            kept.country_id == competition.country_id && division_roster(kept) == roster
        }) {
            tiers.insert(competition.id.as_str(), *tier);
        }
    }
    tiers
}

/// Every rung of every country's league ladder as (tier, competition), top flight 0, whether or not
/// its season has been played. One ranking, shared by the payout and by what counts as a title.
///
/// A cup or a regional side competition is not a rung (see `is_ladder_table`), and a table repeated
/// over the same clubs (an Apertura and its Clausura) is one rung, the half the year ended on.
pub(crate) fn ladder_rungs(game: &Game) -> Vec<(u32, &League)> {
    let by_country = crate::world::ladder::domestic_tables_by_country(game);
    let mut rungs: Vec<(u32, &League)> = Vec::new();
    for mut group in by_country.into_values() {
        collapse_repeated_divisions(&mut group);
        rungs.extend(
            group
                .into_iter()
                .enumerate()
                .map(|(tier, league)| (tier as u32, league)),
        );
    }
    rungs
}

/// Roll every competition over to the next season: apply promotion/relegation
/// to domestic pyramids, regenerate fixtures and standings in place (preserving
/// each competition's identity), and keep the legacy `league` slot in sync.
///
/// `rollover_anchor` is the global trigger point (current date + 28 days). Each
/// competition advances its own edition and keeps its configured opener when
/// it is still ahead. An overdue opener is postponed to this anchor rather than
/// skipping the edition or generating unplayable past fixtures.
fn regenerate_competitions_for_new_season(
    game: &mut Game,
    _next_season: u32,
    rollover_anchor: DateTime<Utc>,
) {
    // Fall back to the legacy single league when no competition list exists yet.
    if game.competitions.is_empty()
        && let Some(league) = game.league.clone()
    {
        game.competitions.push(league);
    }
    if game.competitions.is_empty() {
        return;
    }
    let first_new_edition = game.edition_archive.len();
    crate::edition_archive::archive_finished_editions(
        &mut game.edition_archive,
        &game.competitions,
    );
    crate::manager_records::credit_managers_of_newly_archived_leagues(game, first_new_edition);

    // Read the World Cup field from this cycle's qualifying before competitions
    // are retired below.
    let earliest_kickoff = game.clock.current_date + Duration::days(2);
    let world_cup_due = crate::world_cup::is_world_cup_summer(earliest_kickoff.year());
    // A club season can finish in spring; the finals still begin in the summer break.
    let kickoff = if world_cup_due {
        crate::world::start_date_for_year(earliest_kickoff.year())
            .map_or(earliest_kickoff, |summer| earliest_kickoff.max(summer))
    } else {
        earliest_kickoff
    };
    let qualified_field = if world_cup_due {
        // The club season can finish before the campaign's June dates play
        // out; settle whatever remains (the last matchday, the playoff) so the
        // field is derived from a finished campaign, not a truncated one.
        // Seeded per year so a reloaded save settles to the same field.
        crate::world_cup::settle_outstanding_qualifying(game);
        let host = crate::world_cup::host_for_year(game, kickoff.year());
        crate::world_cup::qualified_field_from_game(
            game,
            crate::world_cup::FORMAT_48.field,
            host.as_deref(),
        )
    } else {
        None
    };

    // World Cups and their qualifying are one-shot competitions: retire last
    // cycle's editions instead of regenerating them, and stage new ones when the
    // calendar says so. A full qualifying campaign spans two seasons, so an
    // in-progress campaign (its cup still ahead) survives the intermediate
    // rollover and is re-anchored below.
    let kickoff_year = kickoff.year().max(0) as u32;
    game.competitions.retain(|competition| {
        if !crate::world_cup::is_world_cup_competition(competition) {
            return true;
        }
        (crate::world_cup::is_world_cup_qualifying(competition)
            || crate::world_cup::is_world_cup_playoff(competition))
            && competition.season > kickoff_year
    });
    let remaining_ids: std::collections::HashSet<String> = game
        .competitions
        .iter()
        .map(|competition| competition.id.clone())
        .collect();
    game.active_competition_ids
        .retain(|competition_id| remaining_ids.contains(competition_id));

    // Continental qualification reflects the season just completed: capture each
    // continental field from final domestic standings and cup winners before
    // regeneration resets those standings.
    let berth_fields = resolve_continental_fields(game);
    let continental_entrants: std::collections::HashMap<String, Vec<String>> = game
        .competitions
        .iter()
        .filter(|competition| {
            competition.scope == CompetitionScope::Continental
                && competition.kind == CompetitionType::ContinentalClub
        })
        .map(|competition| {
            // Data-defined berths win when present (resolved together so the
            // cascade and cross-target exclusivity hold); otherwise fall back to
            // the inferred top-of-each-first-division + cup-winners field.
            let entrants = berth_fields
                .get(&competition.id)
                .cloned()
                .unwrap_or_else(|| continental_qualified_entrants(game, competition));
            (competition.id.clone(), entrants)
        })
        .collect();

    berths::move_clubs(&mut game.competitions);

    // Re-seed continental competitions with this season's qualified entrants
    // before regeneration resets their brackets. Done as a separate pass so
    // cups that haven't started yet (no fixtures) still get new participants
    // even when the completeness guard below would otherwise skip them.
    //
    // A competition that is mid-season is the one case that must be left
    // alone: it keeps its own fixtures and standings, so handing it next
    // season's field leaves a table scoring clubs that are no longer in it and
    // fixtures between clubs it no longer lists.
    for competition in game.competitions.iter_mut() {
        if let Some(entrants) = continental_entrants.get(&competition.id)
            && entrants.len() >= 2
            && (competition.fixtures.is_empty() || is_regenerated_at_rollover(competition))
        {
            competition.participant_ids = entrants.clone();
        }
    }

    // The competitions the player has already seen the dates of: a league kept through the
    // rollover because its season has not ended. The calendar step records a move of theirs.
    let retained: std::collections::HashSet<String> = game
        .competitions
        .iter()
        .filter(|competition| !is_regenerated_at_rollover(competition))
        .map(|competition| competition.id.clone())
        .collect();
    for competition in game.competitions.iter_mut() {
        // A surviving mid-campaign qualifying competition must not be rebuilt
        // as a plain league — its groups and played results carry over; the
        // international-calendar pass below re-anchors its remaining fixtures.
        if crate::world_cup::is_world_cup_competition(competition) {
            continue;
        }
        if !is_regenerated_at_rollover(competition) {
            // TODO(hemisphere-stall): Mid-season foreign leagues are correctly
            // skipped here to prevent their fixtures from being wiped. However,
            // they will also miss regeneration when *they* finish, because
            // rollover is driven by the user's league rather than by each
            // competition finishing independently. Fix requires a per-competition
            // completion hook separate from the global rollover trigger.
            continue;
        }

        let season_calendar::NextEdition {
            season: comp_next_season,
            start: comp_next_start,
        } = season_calendar::next_edition(competition, &game.clock, rollover_anchor);

        match competition.rules.format {
            CompetitionFormat::LeagueTable => {
                crate::schedule::regenerate_league_for_season(
                    competition,
                    comp_next_season,
                    comp_next_start,
                );
            }
            CompetitionFormat::GroupAndKnockout => {
                crate::group_stage::regenerate_for_season(
                    competition,
                    comp_next_season,
                    comp_next_start,
                );
            }
            CompetitionFormat::Knockout => {
                crate::schedule::regenerate_knockout_for_season(
                    competition,
                    comp_next_season,
                    comp_next_start,
                );
            }
        }
    }

    manage_international_calendar(
        game,
        rollover_anchor,
        kickoff,
        world_cup_due,
        qualified_field,
        &retained,
    );
    refresh_user_competition_scope(game);
    game.sync_legacy_league();
}

/// Has the career follow every competition the user's club now plays in: after the ladder has moved
/// it between divisions, and when the user takes a job at another club. Otherwise the club's own
/// matches would make no news, and the schedule screen would leave them out.
///
/// A competition is followed only when its regions are too (`Game::competition_in_active_scope`), so
/// each of the club's competitions brings the regions it needs, as `resolve_simulation_scope` has it
/// at the career's start (#1569). An empty list follows everything and is left empty.
pub fn refresh_user_competition_scope(game: &mut Game) {
    let Some(team_id) = game.manager.team_id.clone() else {
        return;
    };
    let clubs_competitions: Vec<&domain::league::League> = game
        .competitions
        .iter()
        .filter(|competition| Game::club_takes_part_in(competition, &team_id))
        .collect();
    let joined: Vec<String> = clubs_competitions
        .iter()
        .map(|competition| competition.id.clone())
        .filter(|id| !game.active_competition_ids.contains(id))
        .collect();
    let mut regions: Vec<String> = clubs_competitions
        .iter()
        .flat_map(|competition| crate::world::competition_required_region_ids(competition))
        .filter(|region| !game.active_region_ids.contains(region))
        .collect();
    regions.sort();
    regions.dedup();
    if !game.active_competition_ids.is_empty() {
        game.active_competition_ids.extend(joined);
    }
    if !game.active_region_ids.is_empty() {
        game.active_region_ids.extend(regions);
    }
}

/// Decide what the upcoming season's international calendar looks like:
/// - a World Cup summer stages the tournament in the break (no club friendlies);
/// - the season before a World Cup hosts qualifying in the windows;
/// - any other season hosts national-team friendlies in the windows.
fn manage_international_calendar(
    game: &mut Game,
    next_start: DateTime<Utc>,
    kickoff: DateTime<Utc>,
    world_cup_due: bool,
    qualified_field: Option<Vec<String>>,
    retained: &std::collections::HashSet<String>,
) {
    let mut published = crate::national_team::published_tournament_fixtures(game);
    published.retain(|(competition_id, _)| retained.contains(competition_id));
    if world_cup_due {
        if !game
            .competitions
            .iter()
            .any(crate::world_cup::is_world_cup_competition)
        {
            crate::world_cup::schedule_world_cup_with_history(
                game,
                kickoff,
                &crate::world_cup::FORMAT_48,
                qualified_field,
                &published,
            );
        }
        let blackout = crate::national_team::settle_retained_calendar(game, &published);
        crate::world::foundations::settle_club_calendar(game, &blackout, retained);
        return;
    }

    let window_dates = crate::national_team::international_window_dates(next_start);
    if window_dates.is_empty() {
        return;
    }
    let leads_into_world_cup = crate::world_cup::season_leads_into_world_cup(next_start);
    let starts_qualifying = crate::world_cup::season_starts_world_cup_qualifying(next_start);
    let qualifying_in_progress = game
        .competitions
        .iter()
        .any(crate::world_cup::is_world_cup_qualifying);
    if leads_into_world_cup {
        // The windows host the qualifying campaign instead of friendlies: the
        // second half of a two-season campaign continues on this season's
        // windows; a world without one (a save that started late) squeezes a
        // compressed campaign into the single remaining season.
        if qualifying_in_progress {
            crate::world_cup::continue_world_cup_qualifying_with_history(
                game,
                &window_dates,
                &published,
            );
        } else {
            crate::world_cup::schedule_world_cup_qualifying_with_history(
                game,
                next_start.year() + 1,
                &window_dates,
                &published,
            );
        }
    } else if starts_qualifying {
        // Two summers out: the full home-and-away campaign gets under way.
        // The in-progress guard mirrors the branch above — under the four-year
        // cadence a campaign can't still be running here, but scheduling must
        // never double up if that invariant ever bends.
        if !qualifying_in_progress {
            crate::world_cup::schedule_world_cup_qualifying_with_history(
                game,
                next_start.year() + 2,
                &window_dates,
                &published,
            );
        }
    } else if qualifying_in_progress {
        // Unreachable under the four-year cadence, but if a campaign ever
        // survives into a neutral season, keep it anchored to this season's
        // windows rather than stacking friendlies on top of stale fixtures.
        crate::world_cup::continue_world_cup_qualifying_with_history(
            game,
            &window_dates,
            &published,
        );
    } else {
        // Keyed by the year the windows belong to, so a replay draws the same fixtures.
        let mut friendlies_rng =
            game.rng_for("national-team-friendlies", &next_start.year().to_string());
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        let future_windows: Vec<_> = window_dates
            .into_iter()
            .filter(|date| date >= &today)
            .collect();
        crate::national_team::schedule_national_team_friendlies(
            &mut game.national_teams,
            &future_windows,
            &mut friendlies_rng,
        );
    }
    let blackout = crate::national_team::settle_retained_calendar(game, &published);
    crate::world::foundations::place_club_calendar(game, &blackout, retained);
}

/// The division the season's rollover finishes on: the user's, else a world league, or the legacy
/// mirror. A manager with no followed league still needs the world season to roll over; the mirror
/// alone may point at a cup in a modern world.
pub(crate) fn rollover_division(game: &Game) -> Option<&League> {
    user_division(game)
        .or_else(|| {
            game.competitions
                .iter()
                .find(|competition| competition.rules.format == CompetitionFormat::LeagueTable)
        })
        .or(game.league.as_ref())
}

fn renew_and_notify(
    game: &mut Game,
    next_season: u32,
    rollover_anchor: DateTime<Utc>,
    last_fixture_date: &str,
) {
    let user_division_before =
        rollover_division(game).map(|division| (division.id.clone(), division.priority));
    regenerate_competitions_for_new_season(game, next_season, rollover_anchor);
    notify_user_division_change(game, user_division_before, last_fixture_date);
}

/// Send a board message when the user's club starts the new season in a
/// different division of its pyramid (promoted when the new division ranks
/// higher, relegated when it ranks lower).
fn notify_user_division_change(
    game: &mut Game,
    division_before: Option<(String, u32)>,
    date: &str,
) {
    // A manager out of work follows his last club's league, but its promotion is not his to hear
    // about from the board.
    if game.manager.team_id.is_none() {
        return;
    }
    let Some((old_division_id, old_priority)) = division_before else {
        return;
    };
    let Some(new_division) = user_division(game) else {
        return;
    };
    if new_division.id == old_division_id {
        return;
    }

    let direction = match game.competition_by_id(&old_division_id) {
        // Compare the two tables in the renewed season. Other clubs moving
        // would make last year's field differ even for a club that stayed up.
        Some(old) => {
            if let Some(division) = domestic_division(old)
                && Some(division) == domestic_division(new_division)
            {
                return;
            }
            Direction::between(
                old,
                new_division,
                &crate::world::ladder::division_order(&game.competitions),
            )
        }
        None if new_division.priority < old_priority => Direction::Up,
        None => Direction::Down,
    };
    let kind = match direction {
        Direction::Up => "promotion",
        Direction::Down => "relegation",
    };
    let division_name = new_division.name.clone();
    // A generated division's stored name is an English template; its key, country and edition let
    // the frontend name it in the player's language (a hand-made division has no key).
    let division_key = new_division.name_key.clone();
    let division_country = new_division.country_id.clone();
    let division_tier = division_tier(new_division);
    let division_phase = division_phase(new_division);
    // The renewed edition's own label: a delayed edition renews to the calendar year, which is not
    // always last season plus one.
    let renewed_season = new_division.season;
    let msg_id = format!("{kind}_{renewed_season}");
    if crate::inbox::already_emitted(game, &msg_id) {
        return;
    }

    let mut params = std::collections::HashMap::new();
    params.insert("division".to_string(), division_name);
    params.insert("season".to_string(), renewed_season.to_string());
    if let Some(key) = division_key {
        params.insert("divisionKey".to_string(), key);
        params.insert("divisionSeason".to_string(), renewed_season.to_string());
        if let Some(tier) = division_tier {
            params.insert("divisionTier".to_string(), tier.to_string());
        }
        if let Some(country) = division_country {
            params.insert("divisionCountry".to_string(), country);
        }
        if let Some(phase) = division_phase {
            params.insert("divisionPhase".to_string(), phase.to_string());
        }
    }

    let message = InboxMessage::new(
        msg_id,
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::BoardDirective)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_i18n(
        &format!("be.msg.{kind}.subject"),
        &format!("be.msg.{kind}.body"),
        params,
    )
    .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman");
    crate::inbox::emit(game, message);
}

/// Development runs once at each rollover, after the career snapshots. Retirement
/// waits for the playing league to finish, for at most one rollover. Staff age out
/// here too. Several players can leave one club at once, so every AI club
/// rebuilds immediately. Youth intake comes last so a club cannot promote
/// a fifteen-year-old on the day he joins based on his rating alone.
pub fn apply_season_end_squad_turnover(game: &mut Game, date: chrono::NaiveDate, season: u32) {
    crate::aging::apply_seasonal_aging(game, date, season);
    crate::staff_retirement::apply_staff_retirement(game, date);
    crate::ai_staff_hiring::hire_for_every_ai_club(game);
    game.last_season_rollover_on = Some(date.format("%Y-%m-%d").to_string());
    crate::ai_contracts::plan_every_ai_squad(game);
    crate::youth_intake::apply_youth_intake(game, date, season);
    // After every EOS journal post: later settlements, including on this calendar
    // day, belong to the new season. Date-only comparison cannot split the day.
    game.last_season_rollover_journal_len =
        Some(u32::try_from(game.cash_journal.len()).unwrap_or(u32::MAX));
}

/// For a save from before the rollover day was kept: take it from the latest finished edition of a
/// league table the manager's club played in, so a report from an earlier season in that save still
/// reads as out of date. True when it filled the day in. A new career has no such edition and stays
/// without one.
pub fn backfill_last_season_rollover(game: &mut Game) -> bool {
    if game.last_season_rollover_on.is_some() {
        return false;
    }
    let Some(manager_club) = game.manager.team_id.as_deref() else {
        return false;
    };
    let is_league_table = |competition_id: &str| {
        game.competitions.iter().any(|competition| {
            competition.id == competition_id
                && competition.rules.format == CompetitionFormat::LeagueTable
        })
    };
    let last_league_season_end = game
        .edition_archive
        .iter()
        .filter(|edition| edition.participant_ids.iter().any(|id| id == manager_club))
        .filter(|edition| is_league_table(&edition.competition_id))
        .map(|edition| edition.completed_on.as_str())
        .max()
        .map(str::to_string);
    game.last_season_rollover_on = last_league_season_end;
    game.last_season_rollover_on.is_some()
}

/// Record the season, settle the squads and renew completed competitions.
pub fn process_end_of_season(game: &mut Game) -> EndOfSeasonSummary {
    // Before any competition is regenerated: a home fixture played since the last Monday is paid
    // now, while it is still in the calendar, and the Monday after the rollover pays nothing twice.
    crate::finances::gate::settle_gate_income(game, game.clock.current_date.date_naive());

    // The summary, board review, and manager career must reflect the division
    // the user's club actually contests — not whichever competition happens to
    // be first in the list.
    let user_team_id = game.manager.team_id.clone().unwrap_or_default();
    // Whether the screens have a league of his to show; the rollover below runs either way.
    let shows_a_league = user_division(game).is_some();
    let league = match rollover_division(game) {
        Some(l) => l,
        None => return EndOfSeasonSummary::default(),
    };

    let season = league.season;
    let league_name = league.name.clone();
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    // Messages should be dated on the last match day, not on the clock date
    // (which may already be one day ahead due to process_day advancing the clock).
    let last_fixture_date = league
        .fixtures
        .iter()
        .filter(|f| f.counts_for_league_standings() && f.status == FixtureStatus::Completed)
        .map(|f| f.date.as_str())
        .max()
        .unwrap_or(today.as_str())
        .to_string();

    // 1. Compute final standings
    let final_standings = league.sorted_standings();

    // 2. Compute the user's division's awards before resetting stats
    let awards = final_season_awards(game, league);

    // 3. Build summary
    let user_position = final_standings
        .iter()
        .position(|s| s.team_id == user_team_id)
        .map(|i| i + 1)
        .unwrap_or(0) as u32;
    let user_standing = final_standings
        .iter()
        .find(|s| s.team_id == user_team_id)
        .cloned();

    let champion_id = final_standings
        .first()
        .map(|s| s.team_id.clone())
        .unwrap_or_default();
    let champion_name = game
        .teams
        .iter()
        .find(|t| t.id == champion_id)
        .map(|t| t.name.clone())
        .unwrap_or_default();

    let summary = EndOfSeasonSummary {
        season,
        league_name: league_name.clone(),
        competition_id: league.id.clone(),
        champion_id: champion_id.clone(),
        champion_name,
        user_position,
        user_points: user_standing.as_ref().map(|s| s.points).unwrap_or(0),
        user_won: user_standing.as_ref().map(|s| s.won).unwrap_or(0),
        user_drawn: user_standing.as_ref().map(|s| s.drawn).unwrap_or(0),
        user_lost: user_standing.as_ref().map(|s| s.lost).unwrap_or(0),
        user_goals_for: user_standing.as_ref().map(|s| s.goals_for).unwrap_or(0),
        user_goals_against: user_standing.as_ref().map(|s| s.goals_against).unwrap_or(0),
        golden_boot_player: awards
            .golden_boot
            .first()
            .map(|e| e.player_name.clone())
            .unwrap_or_default(),
        golden_boot_goals: awards
            .golden_boot
            .first()
            .map(|e| e.value as u32)
            .unwrap_or(0),
        poty_player: awards
            .player_of_year
            .first()
            .map(|e| e.player_name.clone())
            .unwrap_or_default(),
        poty_rating: awards
            .player_of_year
            .first()
            .map(|e| e.value)
            .unwrap_or(0.0),
        total_teams: final_standings.len() as u32,
        season_awards: awards,
    };
    let awards_article =
        crate::news::season_awards_article(&summary.season_awards, league, &last_fixture_date);

    // 3b. Keep every finished league's award winners while their stats are still there.
    league_awards::record_finished_leagues(game);

    // 4. Record team season history, pay prize money, and update reputation for
    //    every league division — not just the user's competition — so the whole
    //    pyramid crowns champions and keeps records.
    let divisions = division_standings_with_tiers(game);
    let user_division_tier = divisions
        .iter()
        .find(|division| {
            division
                .standings
                .iter()
                .any(|entry| entry.team_id == user_team_id)
        })
        .map(|division| division.tier)
        .unwrap_or(0);
    let mut user_prize_posted = false;
    let mut renewed_envelope_clubs = HashSet::new();
    for division in divisions {
        let (division_standings, tier, season, competition_id) = (
            division.standings,
            division.tier,
            division.season,
            division.competition_id,
        );
        for (idx, standing) in division_standings.iter().enumerate() {
            let position = (idx + 1) as u32;
            let prize_money = division_prize_money(position, tier);
            let team_id = standing.team_id.clone();
            let prize_posted = if prize_money > 0 {
                let date = chrono::NaiveDate::parse_from_str(&last_fixture_date, "%Y-%m-%d")
                    .unwrap_or_else(|_| game.clock.current_date.date_naive());
                match crate::finances::post(
                    game,
                    &team_id,
                    prize_money,
                    crate::finances::CashKind::PrizeMoney,
                    date,
                ) {
                    Ok(_) => true,
                    Err(err) => {
                        log::error!("end-of-season prize post failed for {team_id}: {err}");
                        false
                    }
                }
            } else {
                false
            };
            if prize_posted && team_id == user_team_id {
                user_prize_posted = true;
            }
            if let Some(team) = game.teams.iter_mut().find(|t| t.id == team_id) {
                team.history.push(TeamSeasonRecord {
                    season,
                    league_position: position,
                    played: standing.played,
                    won: standing.won,
                    drawn: standing.drawn,
                    lost: standing.lost,
                    goals_for: standing.goals_for,
                    goals_against: standing.goals_against,
                    competition_id: competition_id.clone(),
                });
                team.form.clear();

                if prize_posted {
                    team.financial_ledger.push(FinancialTransaction {
                        date: last_fixture_date.clone(),
                        description: prize_money_ledger_description(season, position),
                        amount: prize_money,
                        kind: FinancialTransactionKind::PrizeMoney,
                    });
                }

                // Match generator::build_team_with_identity's 15% of cash, floored
                // at zero for indebted clubs. Renewal discards unused room and
                // the rollover cursor excludes fees from the season just ended.
                team.transfer_budget = ((team.finance as f64 * 0.15) as i64).max(0);
                renewed_envelope_clubs.insert(team.id.clone());
            }
        }

        crate::reputation::update_team_reputation(game, &division_standings);
    }

    // 5. Record player career entries and reset stats
    career_history::record_season_career_entries(game, season);

    crate::transfers::fold_settled_spend_into_unrenewed_limits(game, &renewed_envelope_clubs);
    apply_season_end_squad_turnover(game, game.clock.current_date.date_naive(), season);
    // After the turnover, so the squad each club's budget is set from is the one it starts the next
    // season with.
    crate::ai_wage_budget::restamp_ai_wage_budgets(game);
    // The player's club answers to the same income, and is told.
    crate::wage_budget_income::trim_users_wage_budget(game);

    player_statistics::reset_for_new_season(game);

    // 5b. Convert retired players to unemployed manager/scout candidates, then
    //     ensure the unemployed pools meet the season-end floor.
    convert_retired_players_to_candidates(game, season);
    crate::manager_retirement::retire_unemployed_managers(game);
    crate::generator::replenish_manager_market(game);

    // 6. Credit the user's manager with his division's season. Every other club's manager is
    //    credited from the archived editions at the rollover (step 7).
    if let Some(standing) = &user_standing {
        let team_name = game
            .teams
            .iter()
            .find(|t| t.id == user_team_id)
            .map(|t| t.name.clone())
            .unwrap_or_default();
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        let board_stint =
            crate::board_state::open_stint_id(&game.board, &game.manager.id, &user_team_id);
        crate::manager_records::credit_league_season(
            &mut game.manager,
            &crate::manager_records::LeagueSeason {
                team_id: &user_team_id,
                team_name: &team_name,
                won: standing.won,
                drawn: standing.drawn,
                lost: standing.lost,
                position: user_position,
                on: &today,
                board_stint,
            },
        );
    }

    // 6b. Evaluate board objectives and adjust satisfaction
    let obj_delta = crate::board_objectives::evaluate_objectives(game);
    let before = game.manager.satisfaction;
    let new_sat = (before as i16 + obj_delta as i16).clamp(0, 100) as u8;
    game.manager.satisfaction = new_sat;
    // A legacy season's objectives judge the season's results, as the review does a mandate's.
    if let Some(stint_id) =
        crate::board_state::open_stint_id(&game.board, &game.manager.id, &user_team_id)
    {
        crate::board_state::record_pressure(
            game,
            stint_id,
            domain::board::PressureCause::Review,
            i32::from(new_sat) - i32::from(before),
            new_sat,
        );
    }
    // The user's manager is also listed in `game.managers`, where the managers list and a live
    // match's AI profile read him; bring that copy up to the season just credited now, not at the
    // next day's sync.
    game.sync_user_manager_record();
    // Clear objectives for next season (will be regenerated on first process_day)
    game.board_objectives.clear();

    // 6c. Clear old news articles from the previous season. A press conference about a match that
    //     stays in the game (a cup with a tie still to play) is kept: its article is what stops a
    //     second one.
    let mut news = std::mem::take(&mut game.news);
    news.retain(|article| crate::news::press_conference::is_about_a_kept_match(game, article));
    game.news = news;

    // 6d. Publish the season awards ceremony article (skipped when no marquee winners)
    // The ceremony is of the user's league, so a manager who follows none has none to read.
    if shows_a_league {
        game.news.extend(awards_article);
    }

    // 6e. Close the board's forecasts with the real tables, and drop the stints too old to keep.
    //     Before step 7, which regenerates the competitions and with them their standings.
    crate::board_expectations::close_completed_editions(game);
    crate::board_state::prune_stints(game, season);
    // A new season opens a new finance envelope on every stint still running.
    crate::finances::open_new_season_envelopes(game);

    // 7. Roll every competition over to the next season, applying domestic
    //    promotion/relegation, and keep the legacy `league` slot in sync.
    //    Each competition computes its own next-season start from its stored
    //    season_start_month; `rollover_anchor` is just the global trigger point.
    let next_season = season + 1;
    let rollover_anchor = game.clock.current_date + Duration::days(28);
    renew_and_notify(game, next_season, rollover_anchor, &last_fixture_date);
    // After the competitions move on, so the warning is keyed to the season a load reads (#1555).
    crate::squad_floor::warn_users_club_after_the_rollover(game);

    // The preview is of the user's division as the new season has it, after promotion and
    // relegation (#1179).
    if shows_a_league {
        season_preview::publish(game);
    }

    // 8. Send end-of-season messages
    let user_team_name = game
        .teams
        .iter()
        .find(|t| t.id == user_team_id)
        .map(|t| t.name.clone())
        .unwrap_or_default();

    // Each check reads the live ledger rather than a snapshot: the three emits
    // below are interleaved with the checks, so a snapshot would go stale.
    let payout_msg_id = format!("season_payout_{}", season);
    let user_prize_money = division_prize_money(user_position, user_division_tier);
    // The board writes to a manager it employs: with no club there is no finish to review or prize
    // to pay (the review would read "0th" for a club called nothing).
    let employed = game.manager.team_id.is_some();
    if employed && user_prize_posted && !crate::inbox::already_emitted(game, &payout_msg_id) {
        let payout_message = InboxMessage::new(
            payout_msg_id,
            String::new(),
            String::new(),
            String::new(),
            last_fixture_date.clone(),
        )
        .with_category(MessageCategory::Finance)
        .with_priority(MessagePriority::High)
        .with_sender_role("")
        .with_i18n("be.msg.seasonPayout.subject", "be.msg.seasonPayout.body", {
            let mut params = std::collections::HashMap::new();
            params.insert("season".to_string(), season.to_string());
            params.insert("amount".to_string(), user_prize_money.to_string());
            params.insert("position".to_string(), user_position.to_string());
            params
        })
        .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman");
        crate::inbox::emit(game, payout_message);
    }

    let msg_id = format!("season_end_{}", season);
    if employed && !crate::inbox::already_emitted(game, &msg_id) {
        let body_key = season_review_body(
            users_season_verdict(game, &user_team_id, season),
            user_position,
            summary.total_teams,
        );
        let mut i18n_params = std::collections::HashMap::new();
        i18n_params.insert("team".to_string(), user_team_name.clone());
        i18n_params.insert("position".to_string(), user_position.to_string());
        i18n_params.insert("points".to_string(), summary.user_points.to_string());
        i18n_params.insert("season".to_string(), season.to_string());

        let msg = InboxMessage::new(
            msg_id,
            String::new(),
            String::new(),
            String::new(),
            last_fixture_date.clone(),
        )
        .with_category(MessageCategory::BoardDirective)
        .with_priority(MessagePriority::High)
        .with_sender_role("")
        .with_i18n("be.msg.seasonReview.subject", body_key, i18n_params)
        .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman");
        crate::inbox::emit(game, msg);
    }

    let sched_msg_id = format!("new_season_{}", next_season);
    if shows_a_league && !crate::inbox::already_emitted(game, &sched_msg_id) {
        let mut sched_params = std::collections::HashMap::new();
        sched_params.insert("season".to_string(), next_season.to_string());
        let sched_msg = InboxMessage::new(
            sched_msg_id,
            String::new(),
            String::new(),
            String::new(),
            last_fixture_date,
        )
        .with_category(MessageCategory::LeagueInfo)
        .with_priority(MessagePriority::Normal)
        .with_sender_role("")
        .with_i18n(
            "be.msg.newSeasonSchedule.subject",
            "be.msg.newSeasonSchedule.body",
            sched_params,
        )
        .with_sender_i18n("be.sender.leagueOffice", "be.role.competitionSecretary");
        crate::inbox::emit(game, sched_msg);
    }

    crate::season_context::refresh_game_context(game);

    // A manager with no league of his own is shown no summary of the one the rollover finished on.
    if shows_a_league {
        summary
    } else {
        EndOfSeasonSummary {
            season,
            ..EndOfSeasonSummary::default()
        }
    }
}

/// Roll a finished season over: the one sequence behind the player's "advance
/// to next season" button and behind the season harness.
///
/// Refuses, touching nothing, unless [`is_season_complete`]. Then the rollover
/// proper, then the firing check. The order matters:
/// [`process_end_of_season`] re-evaluates the board's objectives and can drop
/// the manager's satisfaction, so a sacking it causes has to be decided here
/// rather than left for the next day's turn.
///
/// Whether the manager lost the job is readable from `game.manager.team_id`
/// afterwards; the summary describes the season that just ended either way.
pub fn advance_to_next_season(game: &mut Game) -> Result<EndOfSeasonSummary, String> {
    if !is_season_complete(game) {
        return Err("be.error.seasonNotComplete".to_string());
    }

    let summary = process_end_of_season(game);
    crate::firing::check_manager_firing(game);
    // After the season's sackings, so a board is judged on the season it saw (#1514).
    crate::board_judgement::drift_toward_neutral(game);
    crate::inbox_archive::archive_old_mail(game);
    Ok(summary)
}

// ---------------------------------------------------------------------------
// Retiree conversion
// ---------------------------------------------------------------------------

/// The start of the id of a scout made from a retired player (the player's id follows), so a
/// measurement that counts them reads the same convention the end of season writes.
pub const RETIRED_PLAYER_SCOUT_ID_PREFIX: &str = "staff_retired_scout_";

/// For every player archived this season with at least one career entry:
/// * Creates an unemployed manager candidate with deterministic ID `mgr_retired_{player_id}`.
/// * Creates an unattached scout with deterministic ID `staff_retired_scout_{player_id}`
///   ([`RETIRED_PLAYER_SCOUT_ID_PREFIX`]).
///
/// Both checks are idempotent — if the ID already exists the entry is not duplicated.
fn convert_retired_players_to_candidates(game: &mut Game, season: u32) {
    // Snapshot eligible players (avoid holding borrows across mutations).
    struct RetiredSnapshot {
        player_id: String,
        first_name: String,
        last_name: String,
        date_of_birth: String,
        nationality: String,
        ovr: u8,
        seasons_played: u32,
        vision: u8,
        decisions: u8,
        positioning: u8,
        teamwork: u8,
        leadership: u8,
    }

    let retirees: Vec<RetiredSnapshot> = game
        .retired_players
        .iter()
        .filter(|p| p.retired_season == season && !p.career.is_empty())
        .map(|p| {
            let mut name_parts = p.full_name.splitn(2, ' ');
            let first_name = name_parts.next().unwrap_or(&p.full_name).to_string();
            let last_name = name_parts.next().unwrap_or("").to_string();
            RetiredSnapshot {
                player_id: p.id.clone(),
                first_name,
                last_name,
                date_of_birth: p.date_of_birth.clone(),
                nationality: p.nationality.clone(),
                ovr: p.ovr,
                seasons_played: crate::manager_reputation::seasons_played(&p.career),
                vision: p.attributes.vision,
                decisions: p.attributes.decisions,
                positioning: p.attributes.positioning,
                teamwork: p.attributes.teamwork,
                leadership: p.attributes.leadership,
            }
        })
        .collect();

    if retirees.is_empty() {
        return;
    }

    // The archive counts: a retired manager must not be converted afresh every season.
    let existing_mgr_ids: std::collections::HashSet<String> = game
        .managers
        .iter()
        .chain(&game.retired_managers)
        .map(|m| m.id.clone())
        .collect();
    let existing_staff_ids: std::collections::HashSet<String> =
        game.staff.iter().map(|s| s.id.clone()).collect();

    let mut new_managers: Vec<Manager> = Vec::new();
    let mut new_scouts: Vec<Staff> = Vec::new();

    for r in &retirees {
        // Manager candidate
        let mgr_id = format!("mgr_retired_{}", r.player_id);
        if !existing_mgr_ids.contains(&mgr_id) {
            let reputation =
                crate::manager_reputation::retired_player_reputation(r.ovr, r.seasons_played);

            let mut mgr = Manager::new(
                mgr_id,
                r.first_name.clone(),
                r.last_name.clone(),
                r.date_of_birth.clone(),
                r.nationality.clone(),
            );
            mgr.reputation = reputation;
            mgr.satisfaction = 50;
            mgr.fan_approval = 50;
            // team_id stays None (unemployed)
            new_managers.push(mgr);
        }

        // Scout candidate
        let scout_id = format!("{RETIRED_PLAYER_SCOUT_ID_PREFIX}{}", r.player_id);
        if !existing_staff_ids.contains(&scout_id) {
            let judging_ability = ((r.vision as u16 + r.decisions as u16) / 2).min(100) as u8;
            let judging_potential = ((r.positioning as u16 + r.teamwork as u16) / 2).min(100) as u8;
            let coaching = (r.leadership / 2).max(10);

            let mut scout = Staff::new(
                scout_id,
                r.first_name.clone(),
                r.last_name.clone(),
                r.date_of_birth.clone(),
                StaffRole::Scout,
                StaffAttributes {
                    coaching,
                    judging_ability,
                    judging_potential,
                    physiotherapy: 10,
                },
            );
            scout.nationality = r.nationality.clone();
            crate::football_identity::initialize_unattached_staff_identity(&mut scout);
            scout.wage = crate::generator::generated_staff_weekly_wage(
                &StaffRole::Scout,
                crate::generator::UNATTACHED_STAFF_REPUTATION,
                &scout.attributes,
            );
            // team_id stays None (unattached market candidate)
            new_scouts.push(scout);
        }
    }

    game.managers.extend(new_managers);
    game.staff.extend(new_scouts);
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct EndOfSeasonSummary {
    pub season: u32,
    pub league_name: String,
    #[serde(default)]
    pub competition_id: String,
    pub champion_id: String,
    pub champion_name: String,
    pub user_position: u32,
    pub user_points: u32,
    pub user_won: u32,
    pub user_drawn: u32,
    pub user_lost: u32,
    pub user_goals_for: u32,
    pub user_goals_against: u32,
    pub golden_boot_player: String,
    pub golden_boot_goals: u32,
    pub poty_player: String,
    pub poty_rating: f64,
    pub total_teams: u32,
    pub season_awards: crate::season_awards::SeasonAwards,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use chrono::TimeZone;
    use domain::league::FixtureCompetition;

    fn at(year: i32, month: u32, day: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, 12, 0, 0).unwrap()
    }

    fn final_weekend() -> Game {
        use crate::test_support::{club_in_442, game_with_user_at_user, rated_player};
        use domain::player::Position;

        let mut league = crate::schedule::generate_league(
            "League",
            2026,
            &["away".into(), "user".into()],
            at(2027, 5, 22),
        );
        league.name_key = Some("league".into());
        for fixture in &mut league.fixtures {
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(domain::league::MatchResult {
                home_goals: u8::from(fixture.home_team_id == "user"),
                away_goals: u8::from(fixture.away_team_id == "user"),
                report: Some(Default::default()),
                ..Default::default()
            });
        }
        for standing in &mut league.standings {
            let won = standing.team_id == "user";
            for _ in 0..2 {
                standing.record_result(u8::from(won), u8::from(!won));
            }
        }

        let mut scorer = rated_player("veteran", "user", Position::Striker, 70);
        scorer.date_of_birth = "1987-01-01".into();
        scorer.stats.appearances = 2;
        scorer.stats.goals = 2;
        scorer
            .league_stats_by_competition
            .insert(league.id.clone(), scorer.stats.clone());
        let mut game =
            game_with_user_at_user(vec![club_in_442("away"), club_in_442("user")], vec![scorer]);
        game.seed = 1377;
        game.clock.current_date = at(2027, 5, 30);
        game.last_season_rollover_on = Some("2026-06-01".into());
        game.competitions.push(league);
        game.sync_legacy_league();
        game
    }

    /// Given the champions hosted the last game, when the season rolls over,
    /// then the journal records their gate before both prizes in finishing order.
    #[test]
    fn the_last_gate_precedes_the_prizes_in_the_closing_journal() {
        use domain::finance::CashKind::{Matchday, PrizeMoney};

        let mut game = final_weekend();
        process_end_of_season(&mut game);

        let closing = game.last_season_rollover_journal_len.unwrap() as usize;
        let posts: Vec<_> = game.cash_journal[..closing]
            .iter()
            .filter(|post| matches!(post.kind, Matchday | PrizeMoney))
            .map(|post| (post.kind, post.club_id.as_str(), post.date.as_str()))
            .collect();
        assert_eq!(
            posts,
            [
                (Matchday, "user", "2027-05-30"),
                (PrizeMoney, "user", "2027-05-29"),
                (PrizeMoney, "away", "2027-05-29"),
            ]
        );
    }

    /// Given a scorer with no earlier career entries, when he retires at rollover,
    /// then his final season goes into the archive and qualifies him to scout.
    #[test]
    fn a_retiring_scorers_last_season_qualifies_him_to_scout() {
        let mut game = final_weekend();
        process_end_of_season(&mut game);

        let retired = game
            .retired_players
            .iter()
            .find(|p| p.id == "veteran")
            .unwrap();
        assert_eq!(retired.career.len(), 1);
        let row = &retired.career[0];
        assert_eq!(row.season_began_on.as_deref(), Some("2026-06-01"));
        assert_eq!((row.season, row.goals, row.ovr), (2026, 2, Some(70)));
        assert!(
            game.staff
                .iter()
                .any(|s| s.id == "staff_retired_scout_veteran")
        );
    }

    /// Given last year's preview and a retiring top scorer, when the season rolls over,
    /// then the awards replace the old news and precede the renewed league's preview.
    #[test]
    fn the_awards_precede_the_new_editions_preview() {
        let mut game = final_weekend();
        season_preview::publish(&mut game);
        process_end_of_season(&mut game);

        let articles: Vec<_> = game
            .news
            .iter()
            .map(|article| article.id.as_str())
            .collect();
        assert_eq!(articles, ["season_awards_2026", "season_preview"]);
        assert_eq!(game.news[0].date, "2027-05-29");
        assert_eq!(game.news[1].i18n_params["competitionSeason"], "2027");
    }

    /// Given champions short of players, when the season rolls over,
    /// then the warning comes before the payout, review and next schedule.
    #[test]
    fn the_squad_warning_precedes_the_payout_review_and_schedule() {
        let mut game = final_weekend();
        process_end_of_season(&mut game);

        let messages: Vec<_> = game
            .messages
            .iter()
            .map(|message| message.id.as_str())
            .collect();
        assert!(
            messages
                .iter()
                .any(|id| id.starts_with("squad_below_floor_user_"))
        );
        assert!(messages.ends_with(&["season_payout_2026", "season_end_2026", "new_season_2027"]));
    }

    /// Given the screens show a complete season, when the season rolls over,
    /// then they show the break before the new fixtures.
    #[test]
    fn the_season_context_uses_the_renewed_calendar() {
        use domain::season::SeasonPhase;

        let mut game = final_weekend();
        crate::season_context::refresh_game_context(&mut game);
        assert_eq!(game.season_context.phase, SeasonPhase::PostSeason);
        process_end_of_season(&mut game);

        assert_eq!(game.season_context.phase, SeasonPhase::Preseason);
        assert!(
            game.season_context
                .days_until_season_start
                .is_some_and(|days| days >= 28)
        );
    }

    fn calendar_game(now: DateTime<Utc>) -> Game {
        let manager = Manager::new(
            "mgr".into(),
            "A".into(),
            "B".into(),
            "1980-01-01".into(),
            "ENG".into(),
        );
        Game::new(GameClock::new(now), manager, vec![], vec![], vec![], vec![])
    }

    fn add_division(game: &mut Game, id: &str, region: &str, start: DateTime<Utc>) {
        let teams: Vec<String> = (0..8).map(|i| format!("{id}-{i}")).collect();
        let mut division = crate::schedule::generate_league(id, start.year() as u32, &teams, start);
        division.id = id.into();
        division.region_id = Some(region.into());
        division.scope = CompetitionScope::Domestic;
        division.season_start_month = start.month() as u8;
        division.season_start_day = start.day() as u8;
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        for fixture in &mut division.fixtures {
            fixture.competition_id = id.into();
            if fixture.date < today {
                fixture.status = FixtureStatus::Completed;
                fixture.result = Some(domain::league::MatchResult {
                    home_goals: 1,
                    away_goals: 0,
                    ..Default::default()
                });
            }
        }
        game.competitions.push(division);
    }

    fn initialize_rollover_calendar(game: &mut Game) {
        let now = game.clock.current_date;
        let retained = game
            .competitions
            .iter()
            .filter(|competition| !is_regenerated_at_rollover(competition))
            .map(|competition| competition.id.clone())
            .collect();
        manage_international_calendar(
            game,
            now + Duration::days(28),
            now + Duration::days(2),
            false,
            None,
            &retained,
        );
    }

    fn assert_no_past_scheduled_fixtures(game: &Game) {
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        assert!(
            game.competitions
                .iter()
                .flat_map(|c| &c.fixtures)
                .all(|f| { f.status != FixtureStatus::Scheduled || f.date >= today }),
            "no Scheduled fixture may predate the clock"
        );
    }

    fn retained_division_receives_no_friendlies(
        id: &str,
        now: DateTime<Utc>,
        start: DateTime<Utc>,
    ) {
        let mut game = calendar_game(now);
        add_division(&mut game, id, "south-america", start);
        assert!(season_has_started(&game.competitions[0]));
        assert!(
            game.competitions[0]
                .fixtures
                .iter()
                .any(|f| f.status == FixtureStatus::Scheduled)
        );
        let count = game.competitions[0].fixtures.len();

        initialize_rollover_calendar(&mut game);

        assert_no_past_scheduled_fixtures(&game);
        assert_eq!(
            game.competitions[0].fixtures.len(),
            count,
            "{id} retains its schedule"
        );
        assert!(
            game.competitions[0]
                .fixtures
                .iter()
                .all(|f| { f.competition != FixtureCompetition::Friendly }),
            "a retained {id} receives no preseason friendlies"
        );
    }

    fn regenerated_division_receives_future_friendlies(
        id: &str,
        region: &str,
        now: DateTime<Utc>,
        next_start: DateTime<Utc>,
        expected: usize,
    ) {
        let mut game = calendar_game(now);
        add_division(
            &mut game,
            id,
            region,
            next_start.with_year(next_start.year() - 1).unwrap(),
        );
        assert!(
            game.competitions[0]
                .fixtures
                .iter()
                .all(|f| f.status == FixtureStatus::Completed)
        );
        crate::schedule::regenerate_league_for_season(
            &mut game.competitions[0],
            next_start.year() as u32,
            next_start,
        );
        assert_eq!(game.competitions[0].season, next_start.year() as u32);
        assert!(
            game.competitions[0]
                .standings
                .iter()
                .all(|row| row.played == 0)
        );

        initialize_rollover_calendar(&mut game);

        assert_no_past_scheduled_fixtures(&game);
        assert_eq!(
            game.competitions[0]
                .fixtures
                .iter()
                .filter(|f| { f.competition == FixtureCompetition::Friendly })
                .count(),
            expected,
            "{id} keeps all remaining preseason slots"
        );
    }

    /// Given a division kept through the rollover because its season has not ended, with a match
    /// the player has already seen dated on the coming season's first international window,
    /// When the rollover settles the calendar,
    /// Then the match moves off the window, is recorded as postponed from the date the player saw,
    ///      and the user, whose club plays in it, is told.
    #[test]
    fn a_retained_divisions_match_moved_at_rollover_is_marked_postponed_and_announced() {
        let mut game = calendar_game(at(2035, 6, 20));
        add_division(&mut game, "ar-d1-apertura", "south-america", at(2035, 4, 1));
        let last = game.competitions[0]
            .fixtures
            .iter()
            .rposition(|f| f.status == FixtureStatus::Scheduled)
            .expect("the division still has matches to play");
        game.competitions[0].fixtures[last].date = "2035-09-09".to_string();
        let seen_id = game.competitions[0].fixtures[last].id.clone();
        let user_club = game.competitions[0].fixtures[last].home_team_id.clone();
        game.manager.hire(user_club);

        // Through the production path, so the derivation of the retained set is the one the
        // game runs: the division is kept (its season has not ended), not regenerated.
        regenerate_competitions_for_new_season(&mut game, 2036, at(2035, 7, 18));

        let moved = game.competitions[0]
            .fixtures
            .iter()
            .find(|f| f.id == seen_id)
            .expect("the match is kept");
        assert_ne!(moved.date, "2035-09-09");
        let postponement = moved
            .postponement
            .as_ref()
            .expect("a moved match is marked");
        assert_eq!(postponement.original_date, "2035-09-09");
        assert_eq!(
            postponement.reason,
            domain::league::RescheduleReason::InternationalWindow
        );
        assert_eq!(
            game.messages
                .iter()
                .filter(|m| m.subject_key.as_deref() == Some("be.msg.matchesMoved.subject"))
                .count(),
            1
        );
    }

    /// Given a published friendly on a tournament date and a club fixture nearby,
    /// when the World Cup rollover branch settles the calendar,
    /// then the friendly is retained and moved, and the club calendar clears the call-up.
    #[test]
    fn a_kept_friendly_moves_around_a_tournament_without_double_booking_players() {
        use domain::league::{Fixture, Postponement, RescheduleReason};
        use domain::national_team::NationalTeam;
        let mut game = calendar_game(at(2030, 5, 1));
        for id in ["nt-eng", "nt-fr"] {
            let mut team = NationalTeam::new(id.into(), id.into(), id.into(), None);
            team.squad_player_ids.push(format!("player-{id}"));
            game.national_teams.push(team);
        }
        game.national_teams[0].fixtures.push(Fixture {
            id: "published".into(),
            competition_id: "international-friendlies".into(),
            date: "2030-06-09".into(),
            home_team_id: "nt-eng".into(),
            away_team_id: "nt-fr".into(),
            competition: FixtureCompetition::InternationalNation,
            ..Default::default()
        });
        let mut tournament = League::new(
            "nation-cup".into(),
            "Nations".into(),
            2030,
            &["nt-eng".into(), "nt-fr".into()],
        );
        tournament.kind = CompetitionType::InternationalNation;
        tournament.scope = CompetitionScope::International;
        tournament.fixtures.push(Fixture {
            id: "cup-match".into(),
            competition_id: tournament.id.clone(),
            date: "2030-06-09".into(),
            home_team_id: "nt-eng".into(),
            away_team_id: "nt-fr".into(),
            competition: FixtureCompetition::InternationalNation,
            ..Default::default()
        });
        game.competitions.push(tournament);
        add_division(&mut game, "league", "europe", at(2030, 6, 12));
        game.competitions[1].fixtures.truncate(1);
        manage_international_calendar(
            &mut game,
            at(2030, 7, 1),
            at(2030, 6, 1),
            true,
            None,
            &Default::default(),
        );
        let fixtures: Vec<_> = game
            .national_teams
            .iter()
            .flat_map(|team| &team.fixtures)
            .collect();
        assert_eq!(
            fixtures.len(),
            1,
            "a tournament must not erase the published friendly"
        );
        assert_eq!(fixtures[0].id, "published");
        assert_eq!(fixtures[0].date, "2030-06-12");
        assert_eq!(
            fixtures[0].postponement,
            Some(Postponement {
                original_date: "2030-06-09".into(),
                reason: RescheduleReason::InternationalWindow,
            })
        );
        let club_match = &game.competitions[1].fixtures[0];
        let national_day =
            chrono::NaiveDate::parse_from_str(&fixtures[0].date, "%Y-%m-%d").unwrap();
        let club_day = chrono::NaiveDate::parse_from_str(&club_match.date, "%Y-%m-%d").unwrap();
        assert!(!crate::calendar_booking::too_close(national_day, club_day));
        assert_eq!(crate::calendar_repair::repair_loaded_calendar(&mut game), 0);
    }

    /// Given a rollover during an active qualifying campaign and a club match on a qualifying
    /// window, when the campaign continues, then placement moves the match and load repair is idle.
    #[test]
    fn continuing_qualifying_settles_club_matches_before_reload() {
        let mut game = calendar_game(at(2033, 6, 20));
        let first_windows = crate::national_team::international_window_dates(at(2032, 7, 1));
        crate::world_cup::schedule_world_cup_qualifying(&mut game, 2034, &first_windows);
        let qualifier = game
            .competitions
            .iter()
            .find(|c| crate::world_cup::is_world_cup_qualifying(c))
            .expect("a qualifying campaign exists");
        assert!(
            qualifier
                .fixtures
                .iter()
                .any(|f| f.status == FixtureStatus::Scheduled)
        );
        add_division(&mut game, "league", "europe", at(2033, 9, 11));
        let club_match = game.competitions.last().unwrap().fixtures[0].id.clone();
        assert_eq!(
            game.competitions.last().unwrap().fixtures[0].date,
            "2033-09-11"
        );
        game.competitions.last_mut().unwrap().fixtures.truncate(1);
        manage_international_calendar(
            &mut game,
            at(2033, 7, 18),
            at(2033, 6, 22),
            false,
            None,
            &Default::default(),
        );
        let fixture = game
            .competitions
            .iter()
            .flat_map(|c| &c.fixtures)
            .find(|f| f.id == club_match)
            .unwrap();
        assert_ne!(
            fixture.date, "2033-09-11",
            "the qualifying window must be cleared"
        );
        let before = serde_json::to_value(&game.competitions).unwrap();
        let notices = game.messages.len();
        assert_eq!(crate::calendar_repair::repair_loaded_calendar(&mut game), 0);
        assert_eq!(serde_json::to_value(&game.competitions).unwrap(), before);
        assert_eq!(game.messages.len(), notices);
    }

    /// Given a competition with a match on an international window, when rollover settles the
    /// calendar, then every competitive fixture survives even if its date moves.
    #[test]
    fn rollover_settlement_keeps_every_competitive_fixture() {
        let mut game = calendar_game(at(2033, 6, 20));
        add_division(&mut game, "league", "europe", at(2033, 9, 9));
        let ids = |game: &Game| -> std::collections::BTreeSet<String> {
            game.competitions
                .iter()
                .filter(|c| c.id == "league")
                .flat_map(|c| &c.fixtures)
                .filter(|f| f.competition != FixtureCompetition::Friendly)
                .map(|f| f.id.clone())
                .collect()
        };
        let before = ids(&game);
        assert!(!before.is_empty());
        initialize_rollover_calendar(&mut game);
        assert_eq!(
            ids(&game),
            before,
            "rollover settlement must not lose competitive fixtures"
        );
    }

    /// Given a World Cup year, where the rollover returns before the windows and friendlies, and
    /// two regenerated competitions whose dates clash for one club,
    /// When the rollover builds the international calendar,
    /// Then the clash is still settled and no friendly is added.
    #[test]
    fn the_world_cup_year_branch_still_settles_club_clashes() {
        let mut game = calendar_game(at(2035, 6, 20));
        let first_division_club = "ar-d1-apertura-0".to_string();
        add_division(&mut game, "ar-d1-apertura", "south-america", at(2035, 9, 1));
        let league_day = game.competitions[0].fixtures[0].date.clone();
        let mut cup = League::new("cup".into(), "Cup".into(), 2035, &[]);
        cup.id = "cup".into();
        cup.rules.format = CompetitionFormat::Knockout;
        cup.fixtures.push(domain::league::Fixture {
            id: "tie".into(),
            competition_id: "cup".into(),
            date: league_day.clone(),
            home_team_id: first_division_club,
            away_team_id: "outsider".into(),
            competition: FixtureCompetition::Cup,
            ..Default::default()
        });
        game.competitions.push(cup);
        // An existing tournament, so the branch has nothing to schedule.
        let mut world_cup = League::new("world-cup".into(), "World Cup".into(), 2035, &[]);
        world_cup.id = "world-cup".into();
        world_cup.kind = CompetitionType::InternationalNation;
        world_cup.scope = CompetitionScope::International;
        game.competitions.push(world_cup);

        manage_international_calendar(
            &mut game,
            at(2035, 7, 18),
            at(2035, 6, 22),
            true,
            None,
            &Default::default(),
        );

        let tie = game.competitions[1].fixtures[0].date.clone();
        assert!(
            game.competitions[0]
                .fixtures
                .iter()
                .filter(|f| {
                    f.home_team_id == "ar-d1-apertura-0" || f.away_team_id == "ar-d1-apertura-0"
                })
                .all(|f| {
                    let apart = (chrono::NaiveDate::parse_from_str(&f.date, "%Y-%m-%d").unwrap()
                        - chrono::NaiveDate::parse_from_str(&tie, "%Y-%m-%d").unwrap())
                    .num_days()
                    .abs();
                    apart >= crate::calendar_booking::MIN_GAP_DAYS
                }),
            "the league and the cup tie of one club are inside the rest window"
        );
        assert!(
            game.competitions
                .iter()
                .flat_map(|c| &c.fixtures)
                .all(|f| f.competition != FixtureCompetition::Friendly)
        );
    }

    /// Given a retained club fixture on an international window when a career rolls into a
    /// World Cup year, when the rollover settles its calendar, then the fixture avoids the window
    /// and a subsequent load repair changes nothing or announces another postponement.
    #[test]
    fn world_cup_rollover_settles_international_windows_before_reload() {
        let start = crate::world::start_date_for_year(2030).unwrap();
        assert_eq!(
            start.date_naive(),
            chrono::NaiveDate::from_ymd_opt(2030, 6, 1).unwrap()
        );
        let mut game = calendar_game(start);
        game.clock.current_date = at(2034, 6, 1);
        add_division(&mut game, "retained", "south-america", at(2034, 9, 9));
        game.competitions[0].fixtures.truncate(1);
        let fixture = &game.competitions[0].fixtures[0];
        assert_eq!(fixture.date, "2034-09-09", "the premise: a window fixture");
        assert_eq!(fixture.status, FixtureStatus::Scheduled);
        let fixture_id = fixture.id.clone();
        game.manager.hire(fixture.home_team_id.clone());
        assert!(!is_regenerated_at_rollover(&game.competitions[0]));
        assert!(crate::world_cup::is_world_cup_summer(
            (game.clock.current_date + Duration::days(2)).year()
        ));
        let blackout = crate::national_team::international_blackout_around(
            &game,
            game.clock.current_date.date_naive(),
        );
        assert!(blackout.contains(&chrono::NaiveDate::from_ymd_opt(2034, 9, 9).unwrap()));

        regenerate_competitions_for_new_season(&mut game, 2035, at(2034, 6, 29));

        let fixture = game
            .competitions
            .iter()
            .flat_map(|c| &c.fixtures)
            .find(|f| f.id == fixture_id)
            .expect("the retained fixture survives");
        assert_ne!(
            fixture.date, "2034-09-09",
            "the rollover must move the window fixture"
        );
        let blackout = crate::national_team::international_blackout_around(
            &game,
            game.clock.current_date.date_naive(),
        );
        for fixture in game
            .competitions
            .iter()
            .flat_map(|c| &c.fixtures)
            .filter(|f| {
                f.competition != FixtureCompetition::InternationalNation
                    && f.status == FixtureStatus::Scheduled
            })
        {
            let date = chrono::NaiveDate::parse_from_str(&fixture.date, "%Y-%m-%d").unwrap();
            assert!(
                !blackout.contains(&date),
                "{} remains on a window",
                fixture.id
            );
        }
        let before = serde_json::to_value(&game.competitions).unwrap();
        let messages = game.messages.len();
        assert_eq!(crate::calendar_repair::repair_loaded_calendar(&mut game), 0);
        assert_eq!(serde_json::to_value(&game.competitions).unwrap(), before);
        assert_eq!(game.messages.len(), messages);
    }

    /// Given a cup whose final was postponed past the rollover, so its edition is not finished,
    /// When the rollover regenerates the competitions,
    /// Then the edition is kept with its unplayed final: it is played or moved by the sweep, never
    ///      dropped.
    #[test]
    fn an_unplayed_cup_edition_is_not_dropped_at_rollover() {
        let mut game = calendar_game(at(2033, 7, 1));
        let mut cup = crate::competition_test_support::cup(8);
        let final_round = cup.knockout_rounds.last_mut().expect("a cup has a final");
        final_round.completed = false;
        let final_id = final_round.fixture_ids[0].clone();
        let unplayed = cup
            .fixtures
            .iter_mut()
            .find(|fixture| fixture.id == final_id)
            .expect("the final is a fixture");
        unplayed.status = FixtureStatus::Scheduled;
        unplayed.result = None;
        let season = cup.season;
        game.competitions.push(cup);

        regenerate_competitions_for_new_season(&mut game, season + 1, at(2033, 7, 1));

        let kept = &game.competitions[0];
        assert_eq!(kept.season, season, "the edition was not replaced");
        assert!(
            kept.fixtures
                .iter()
                .any(|fixture| fixture.id == final_id && fixture.status == FixtureStatus::Scheduled),
            "the postponed final is still to be played"
        );
    }

    /// Given a cup whose edition is finished, When the rollover regenerates, Then it starts the next
    /// edition: the guard above must not keep a finished cup.
    #[test]
    fn a_finished_cup_is_regenerated_at_rollover() {
        let mut game = calendar_game(at(2033, 7, 1));
        let cup = crate::competition_test_support::cup(8);
        let season = cup.season;
        game.competitions.push(cup);

        regenerate_competitions_for_new_season(&mut game, season + 1, at(2033, 7, 1));

        let renewed = &game.competitions[0];
        assert!(renewed.season > season, "a new edition");
        assert!(!renewed.fixtures.is_empty(), "with its ties scheduled");
        assert!(
            renewed
                .fixtures
                .iter()
                .all(|fixture| fixture.status == FixtureStatus::Scheduled)
        );
    }

    /// Given a club that moves division at a rollover whose renewed edition carries a different
    /// season label than "last season plus one" (a delayed edition renews to the calendar year),
    /// When the board writes to the user,
    /// Then the message names the renewed edition, in its id and in its text.
    #[test]
    fn the_division_change_message_uses_the_renewed_edition() {
        let mut game = calendar_game(at(2035, 7, 1));
        add_division(&mut game, "eng-d2", "europe", at(2035, 8, 1));
        game.competitions[0].priority = 1;
        game.competitions[0].season = 2036;
        game.manager.hire("eng-d2-0".to_string());

        notify_user_division_change(&mut game, Some(("eng-d3".to_string(), 2)), "2035-07-01");

        let message = game
            .messages
            .iter()
            .find(|message| message.id.starts_with("promotion_"))
            .expect("a promotion to a higher-ranked division is announced");
        assert_eq!(message.id, "promotion_2036");
        assert_eq!(message.i18n_params["season"], "2036");
    }

    /// Given the user's league whose last round is played but one match, postponed past it, is not,
    /// When the season-over check is made, Then the season is not over; once that match is played,
    /// it is. "Season over" means every fixture is played, wherever the calendar put the last one.
    #[test]
    fn season_over_means_all_fixtures_played() {
        let mut game = calendar_game(at(2035, 7, 1));
        add_division(&mut game, "eng-d1", "europe", at(2034, 8, 1));
        game.manager.hire("eng-d1-0".to_string());
        for fixture in &mut game.competitions[0].fixtures {
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(domain::league::MatchResult::default());
        }
        let postponed = game.competitions[0].fixtures.len() - 1;
        game.competitions[0].fixtures[postponed].status = FixtureStatus::Scheduled;
        game.competitions[0].fixtures[postponed].result = None;
        game.competitions[0].fixtures[postponed].date = "2035-09-20".to_string();
        game.sync_legacy_league();
        assert!(
            !is_season_complete(&game),
            "one match is still to be played"
        );

        game.competitions[0].fixtures[postponed].status = FixtureStatus::Completed;
        game.competitions[0].fixtures[postponed].result =
            Some(domain::league::MatchResult::default());
        game.sync_legacy_league();
        assert!(is_season_complete(&game), "every fixture is played");
    }

    /// Given a cup the completion hook has already renewed, When the rollover regenerates the
    /// competitions, Then the cup is not renewed a second time and its finished edition is archived
    /// once: renewal changes the state both the hook and the rollover test.
    #[test]
    fn a_cup_renewed_by_the_hook_is_not_renewed_again_at_the_rollover() {
        let mut game = calendar_game(at(2034, 7, 1));
        let mut finished = crate::competition_test_support::cup(8);
        finished.season = 2033;
        finished.season_start_month = 7;
        finished.season_start_day = 20;
        let season = finished.season;
        game.competitions.push(finished);

        assert_eq!(
            crate::turn::cup_renewal::renew_finished_cups(&mut game, "2034-07-01"),
            1
        );
        let renewed = game.competitions[0].clone();
        assert_eq!(
            renewed.fixtures.len(),
            4,
            "the hook drew four quarterfinals"
        );

        regenerate_competitions_for_new_season(&mut game, season + 1, at(2034, 7, 1));

        let blackout = crate::national_team::international_blackout_around(
            &game,
            game.clock.current_date.date_naive(),
        );
        let mut after = game.competitions[0].clone();
        assert_eq!(after.fixtures.len(), renewed.fixtures.len());
        for (fixture, original) in after.fixtures.iter_mut().zip(&renewed.fixtures) {
            assert_eq!(fixture.id, original.id, "the hook's fixture survives");
            let old_date = chrono::NaiveDate::parse_from_str(&original.date, "%Y-%m-%d").unwrap();
            let new_date = chrono::NaiveDate::parse_from_str(&fixture.date, "%Y-%m-%d").unwrap();
            assert!(
                blackout.contains(&old_date),
                "the published date clashes with the finals"
            );
            assert!(
                !blackout.contains(&new_date),
                "the moved date avoids the finals"
            );
            let postponement = fixture
                .postponement
                .as_ref()
                .expect("the published date was moved");
            assert_eq!(postponement.original_date, original.date);
            assert_eq!(
                postponement.reason,
                domain::league::RescheduleReason::InternationalWindow
            );
            fixture.date = original.date.clone();
            fixture.postponement = original.postponement.clone();
        }
        assert_eq!(
            serde_json::to_value(&after).unwrap(),
            serde_json::to_value(&renewed).unwrap(),
            "apart from justified postponements the hook's edition is unchanged"
        );
        assert_eq!(game.edition_archive.len(), 1);
    }

    /// Given a cup kept at the rollover because its final was postponed past it, When the final is
    /// played, Then the day's hook renews the cup without waiting for the next rollover.
    #[test]
    fn a_cup_that_finishes_after_the_rollover_is_renewed_without_waiting() {
        let mut game = calendar_game(at(2034, 7, 1));
        let mut cup = crate::competition_test_support::cup(8);
        cup.season = 2033;
        cup.season_start_month = 7;
        cup.season_start_day = 20;
        let season = cup.season;
        let final_round = cup.knockout_rounds.last_mut().expect("a final");
        final_round.completed = false;
        let final_id = final_round.fixture_ids[0].clone();
        let final_tie = cup
            .fixtures
            .iter_mut()
            .find(|fixture| fixture.id == final_id)
            .unwrap();
        let played = final_tie.result.take();
        final_tie.status = FixtureStatus::Scheduled;
        game.competitions.push(cup);
        regenerate_competitions_for_new_season(&mut game, season + 1, at(2034, 7, 1));
        assert_eq!(game.competitions[0].season, season, "kept at the rollover");

        // The postponed final is played.
        let cup = &mut game.competitions[0];
        if let Some(fixture) = cup
            .fixtures
            .iter_mut()
            .find(|fixture| fixture.id == final_id)
        {
            fixture.status = FixtureStatus::Completed;
            fixture.result = played;
        }
        crate::schedule::advance_knockout_competition_round(cup);
        assert_eq!(
            crate::turn::cup_renewal::renew_finished_cups(&mut game, "2034-07-02"),
            1
        );

        assert!(game.competitions[0].season > season, "renewed at once");
        assert_eq!(game.edition_archive.len(), 1);
    }

    /// Given a domestic cup the hook has renewed before the rollover, in a country whose league is
    /// still on the finished season,
    /// When the continental field is worked out at the rollover,
    /// Then the cup's winner qualifies: the archived edition holds it.
    #[test]
    fn a_cup_renewed_by_the_hook_still_qualifies_its_winner_at_the_rollover() {
        let mut game = calendar_game(at(2034, 7, 1));
        let mut cup = crate::competition_test_support::cup(8);
        cup.season = 2033;
        cup.season_start_month = 7;
        cup.season_start_day = 20;
        cup.kind = CompetitionType::Cup;
        cup.scope = CompetitionScope::Domestic;
        cup.country_id = Some("ES".to_string());
        cup.region_id = Some("europe".to_string());
        let winner = crate::world_cup::world_cup_champion(&cup).expect("a finished cup");
        let mut league = crate::competition_test_support::table(4, 2);
        league.season = 2033;
        league.kind = CompetitionType::League;
        league.scope = CompetitionScope::Domestic;
        league.country_id = Some("ES".to_string());
        league.region_id = Some("europe".to_string());
        let mut continental = League::new("europe-cup".into(), "Europe".into(), 2033, &[]);
        continental.kind = CompetitionType::ContinentalClub;
        continental.scope = CompetitionScope::Continental;
        continental.required_region_ids = vec!["europe".to_string()];
        game.competitions = vec![league, cup, continental];

        assert_eq!(
            crate::turn::cup_renewal::renew_finished_cups(&mut game, "2034-07-01"),
            1
        );
        let europe = game
            .competitions
            .iter()
            .find(|c| c.id == "europe-cup")
            .unwrap();
        let field = continental_qualified_entrants(&game, europe);

        assert!(
            field.contains(&winner),
            "{winner} is missing from {field:?}"
        );
    }

    /// Given a cup with no fixtures yet, entrants listed (a cup seeded for the coming season),
    /// When the rollover regenerates the competitions,
    /// Then it is drawn: an empty cup counts as finished, so it receives its edition.
    #[test]
    fn an_empty_cup_is_drawn_at_the_rollover() {
        let mut game = calendar_game(at(2033, 7, 1));
        let mut cup = crate::competition_test_support::cup(8);
        cup.fixtures.clear();
        cup.knockout_rounds.clear();
        cup.standings.clear();
        let season = cup.season;
        game.competitions.push(cup);

        regenerate_competitions_for_new_season(&mut game, season + 1, at(2033, 7, 1));

        let drawn = &game.competitions[0];
        assert!(!drawn.fixtures.is_empty(), "the empty cup was drawn");
        assert!(drawn.season > season);
    }

    #[test]
    fn preseason_rollover_retains_midseason_apertura() {
        retained_division_receives_no_friendlies("ar-d1-apertura", at(2035, 4, 18), at(2035, 2, 1));
    }

    #[test]
    fn preseason_rollover_regenerates_future_european_division() {
        regenerated_division_receives_future_friendlies(
            "eng-d1",
            "europe",
            at(2035, 4, 18),
            at(2035, 8, 1),
            16,
        );
    }

    #[test]
    fn preseason_rollover_retains_midseason_clausura() {
        retained_division_receives_no_friendlies("ar-d1-clausura", at(2035, 9, 18), at(2035, 7, 1));
    }

    /// Given a finished edition and the user's rollover, when competitions regenerate, then the
    /// finished edition is frozen with its pre-reset table before the live competition restarts.
    #[test]
    fn rollover_freezes_the_finished_edition_before_regenerating_it() {
        let mut game = calendar_game(at(2033, 7, 1));
        let mut finished = crate::competition_test_support::table(4, 2);
        finished.calendar = Some(domain::competition_calendar::CalendarMetadata {
            league_legs: Some(2),
            ..Default::default()
        });
        let final_table = serde_json::to_value(finished.sorted_standings()).unwrap();
        let (id, season) = (finished.id.clone(), finished.season);
        game.competitions.push(finished);

        regenerate_competitions_for_new_season(&mut game, season + 1, at(2033, 7, 1));

        let [record] = game.edition_archive.as_slice() else {
            panic!("expected one archived edition");
        };
        assert!(record.is_edition_of(&id, season));
        assert_eq!(
            serde_json::to_value(&record.standings).unwrap(),
            final_table
        );
    }

    /// Given a finished division regenerated at the rollover whose new first round falls on the
    /// coming season's first international window,
    /// When the rollover settles the calendar,
    /// Then the round moves off the window and nothing is recorded as postponed: its dates were
    ///      never shown to the player, and the user is told nothing.
    #[test]
    fn a_regenerated_divisions_moves_at_rollover_record_no_postponement() {
        let mut game = calendar_game(at(2035, 6, 20));
        add_division(&mut game, "eng-d1", "europe", at(2034, 9, 9));
        for fixture in &mut game.competitions[0].fixtures {
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(domain::league::MatchResult::default());
        }
        let season = game.competitions[0].season;
        let user_club = game.competitions[0].participant_ids[0].clone();
        game.manager.hire(user_club);

        regenerate_competitions_for_new_season(&mut game, season + 1, at(2035, 7, 18));

        let division = &game.competitions[0];
        assert!(
            division
                .fixtures
                .iter()
                .any(|f| f.status == FixtureStatus::Scheduled)
        );
        assert!(division.fixtures.iter().all(|f| f.date != "2035-09-09"));
        assert!(division.fixtures.iter().all(|f| f.postponement.is_none()));
        assert!(
            game.messages
                .iter()
                .all(|m| m.subject_key.as_deref() != Some("be.msg.matchesMoved.subject"))
        );
    }

    #[test]
    fn preseason_rollover_regenerates_next_season_clausura() {
        regenerated_division_receives_future_friendlies(
            "ar-d1-clausura",
            "south-america",
            at(2035, 6, 18),
            at(2035, 7, 1),
            4,
        );
    }

    /// Given a coach of 80 at a club and the season's end on 30 June 2030
    /// When the season's squad turnover runs
    /// Then he has retired, as part of that turnover: the rollover is where staff age out.
    #[test]
    fn the_season_end_retires_the_staff_who_are_due() {
        let mut game = calendar_game(at(2030, 6, 30));
        game.teams.push(domain::team::Team::new(
            "ai".into(),
            "AI FC".into(),
            "AI".into(),
            "ENG".into(),
            "City".into(),
            "Ground".into(),
            10_000,
        ));
        let mut coach = Staff::new(
            "old-coach".into(),
            "Old".into(),
            "Coach".into(),
            "1950-01-01".into(),
            StaffRole::Coach,
            StaffAttributes {
                coaching: 50,
                judging_ability: 50,
                judging_potential: 50,
                physiotherapy: 50,
            },
        );
        coach.team_id = Some("ai".into());
        game.staff.push(coach);

        apply_season_end_squad_turnover(
            &mut game,
            chrono::NaiveDate::from_ymd_opt(2030, 6, 30).unwrap(),
            2030,
        );

        assert!(game.staff.iter().all(|staff| staff.id != "old-coach"));
    }

    /// Given an AI club whose only coach is 80, and a younger coach on the market
    /// When the season's squad turnover runs
    /// Then the old coach has retired and the club has the market's coach in his place the same
    ///      day: it does not wait a week for its review.
    #[test]
    fn the_season_end_fills_the_post_a_retirement_left() {
        let mut game = calendar_game(at(2030, 6, 30));
        let mut ai_club = domain::team::Team::new(
            "ai".into(),
            "AI FC".into(),
            "AI".into(),
            "ENG".into(),
            "City".into(),
            "Ground".into(),
            10_000,
        );
        ai_club.wage_budget = 1_000_000;
        game.teams.push(ai_club);
        let coach = |id: &str, born: &str, club: Option<&str>| {
            let mut staff = Staff::new(
                id.into(),
                "Some".into(),
                id.into(),
                born.into(),
                StaffRole::Coach,
                StaffAttributes {
                    coaching: 60,
                    judging_ability: 50,
                    judging_potential: 50,
                    physiotherapy: 50,
                },
            );
            staff.wage = 100;
            staff.team_id = club.map(str::to_string);
            staff
        };
        game.staff.push(coach("old", "1950-01-01", Some("ai")));
        game.staff.push(coach("young", "1990-01-01", None));

        apply_season_end_squad_turnover(
            &mut game,
            chrono::NaiveDate::from_ymd_opt(2030, 6, 30).unwrap(),
            2030,
        );

        assert!(game.staff.iter().all(|staff| staff.id != "old"));
        let young = game.staff.iter().find(|staff| staff.id == "young").unwrap();
        assert_eq!(young.team_id.as_deref(), Some("ai"));
    }

    /// Given a season that ends on 30 May 2027
    /// When its squad turnover runs, and every player ages and develops
    /// Then the game keeps that day as its last rollover, so a scout's report from before it reads
    ///      as out of date
    #[test]
    fn a_season_end_records_the_day_players_developed() {
        let mut game = calendar_game(at(2027, 5, 30));
        game.last_season_rollover_on = Some("2026-05-28".to_string());

        apply_season_end_squad_turnover(
            &mut game,
            chrono::NaiveDate::from_ymd_opt(2027, 5, 30).unwrap(),
            2026,
        );

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-05-30"));
        assert_eq!(
            game.last_season_rollover_journal_len,
            Some(game.cash_journal.len() as u32)
        );
    }

    const MY_CLUB: &str = "mine";

    /// A career in its second season, saved before the rollover day was kept: the manager's club
    /// plays in "division-one", and `archived` lists (competition, format, completed_on) editions.
    fn career_saved_before_the_rollover_was_kept(
        archived: &[(&str, CompetitionFormat, &str)],
    ) -> Game {
        let mut game = calendar_game(at(2027, 9, 15));
        game.manager.team_id = Some(MY_CLUB.to_string());
        let clubs = [MY_CLUB.to_string(), "rival".to_string()];
        for (id, format, completed_on) in archived {
            let mut competition = League::new(id.to_string(), id.to_string(), 2027, &clubs);
            competition.rules.format = format.clone();
            game.competitions.push(competition);
            game.edition_archive
                .push(domain::edition_archive::CompletedEdition {
                    competition_id: id.to_string(),
                    season: 2026,
                    completed_on: completed_on.to_string(),
                    champion_id: MY_CLUB.to_string(),
                    participant_ids: clubs.to_vec(),
                    standings: vec![],
                    groups: vec![],
                    knockout_rounds: vec![],
                    fixtures: vec![],
                });
        }
        game.scouted_players.push(crate::game::ScoutedPlayer {
            player_id: "scouted".to_string(),
            scouted_on: "2027-03-10".to_string(),
            attributes: crate::test_support::uniform_attributes(60),
            potential: None,
            scout_name: None,
        });
        game
    }

    fn report_is_out_of_date(game: &Game) -> bool {
        crate::slices::scouted_report::query_scouted_report(game, "scouted")
            .unwrap()
            .out_of_date
    }

    /// Given a second-season career saved before the rollover day was kept, whose league season
    ///      finished on 22 May 2027, and a report taken on 10 March 2027
    /// When it is loaded
    /// Then the rollover day is taken from that league season, and the March report reads as out
    ///      of date, as it did before the day was kept
    #[test]
    fn an_old_career_takes_its_rollover_from_its_last_league_season() {
        let mut game = career_saved_before_the_rollover_was_kept(&[
            ("division-one", CompetitionFormat::LeagueTable, "2027-05-22"),
            (
                "division-one-2026",
                CompetitionFormat::LeagueTable,
                "2026-05-20",
            ),
        ]);

        assert!(backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-05-22"));
        assert!(report_is_out_of_date(&game));
    }

    /// Given an old career whose only finished edition is a cup (cups finish on their own dates)
    /// When it is loaded
    /// Then the cup does not stand in for a season's end: no rollover day is set
    #[test]
    fn a_finished_cup_does_not_set_the_rollover() {
        let mut game = career_saved_before_the_rollover_was_kept(&[(
            "cup",
            CompetitionFormat::Knockout,
            "2027-05-22",
        )]);

        assert!(!backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on, None);
    }

    /// Given an old career whose own league season finished on 22 May 2027, and another
    ///      country's league, which the club does not play in, that finished later, on 30 June
    /// When it is loaded
    /// Then only the club's own league counts: the rollover is 22 May
    #[test]
    fn a_league_the_club_did_not_play_in_does_not_set_the_rollover() {
        let mut game = career_saved_before_the_rollover_was_kept(&[(
            "division-one",
            CompetitionFormat::LeagueTable,
            "2027-05-22",
        )]);
        game.competitions.push(League::new(
            "abroad".to_string(),
            "abroad".to_string(),
            2027,
            &["far-1".to_string(), "far-2".to_string()],
        ));
        game.edition_archive
            .push(domain::edition_archive::CompletedEdition {
                competition_id: "abroad".to_string(),
                season: 2026,
                completed_on: "2027-06-30".to_string(),
                champion_id: "far-1".to_string(),
                participant_ids: vec!["far-1".to_string(), "far-2".to_string()],
                standings: vec![],
                groups: vec![],
                knockout_rounds: vec![],
                fixtures: vec![],
            });

        assert!(backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-05-22"));
    }

    /// Given an old career whose manager moved from "mine" (league season finished 22 May) to
    ///      "newclub", whose league season finished on 25 May
    /// When it is loaded
    /// Then the day comes from the club he manages now: 25 May
    #[test]
    fn a_manager_who_changed_club_takes_the_rollover_from_his_new_league() {
        let mut game = career_saved_before_the_rollover_was_kept(&[(
            "division-one",
            CompetitionFormat::LeagueTable,
            "2027-05-22",
        )]);
        let new_clubs = ["newclub".to_string(), "other".to_string()];
        game.competitions.push(League::new(
            "division-two".to_string(),
            "division-two".to_string(),
            2027,
            &new_clubs,
        ));
        game.edition_archive
            .push(domain::edition_archive::CompletedEdition {
                competition_id: "division-two".to_string(),
                season: 2026,
                completed_on: "2027-05-25".to_string(),
                champion_id: "other".to_string(),
                participant_ids: new_clubs.to_vec(),
                standings: vec![],
                groups: vec![],
                knockout_rounds: vec![],
                fixtures: vec![],
            });
        game.manager.team_id = Some("newclub".to_string());

        assert!(backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-05-25"));
    }

    /// Given an old career whose manager is out of work
    /// When it is loaded
    /// Then no club's league gives a day: none is set
    #[test]
    fn an_unemployed_manager_gets_no_backfilled_rollover() {
        let mut game = career_saved_before_the_rollover_was_kept(&[(
            "division-one",
            CompetitionFormat::LeagueTable,
            "2027-05-22",
        )]);
        game.manager.team_id = None;

        assert!(!backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on, None);
    }

    /// Given a career in its first season, with nothing archived yet
    /// When it is loaded
    /// Then there is no rollover day, and no report is out of date
    #[test]
    fn a_first_season_career_has_no_rollover_to_backfill() {
        let mut game = career_saved_before_the_rollover_was_kept(&[]);

        assert!(!backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on, None);
        assert!(!report_is_out_of_date(&game));
    }

    /// Given a career that already keeps its rollover day
    /// When it is loaded
    /// Then the kept day is left as it is
    #[test]
    fn a_kept_rollover_day_is_not_replaced() {
        let mut game = career_saved_before_the_rollover_was_kept(&[(
            "division-one",
            CompetitionFormat::LeagueTable,
            "2027-05-22",
        )]);
        game.last_season_rollover_on = Some("2027-05-30".to_string());

        assert!(!backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-05-30"));
    }
    fn national_rollover_publication_game(
        year: i32,
        month: u32,
        day: u32,
    ) -> (Game, Vec<String>, String) {
        let mut game = calendar_game(at(year, 5, 1));
        for code in ["ENG", "FR", "DE", "ES"] {
            game.national_teams
                .push(domain::national_team::NationalTeam::new(
                    format!("nt-{code}"),
                    code.into(),
                    code.into(),
                    None,
                ));
        }
        let mut regenerated = Vec::new();
        for (priority, opponent) in [(20_000, "nt-FR"), (21_000, "nt-DE")] {
            let mut cup = crate::schedule::generate_knockout_cup(
                &format!("Nations {priority}"),
                (year - 1) as u32,
                &["nt-ENG".into(), opponent.into()],
                at(year - 1, month, day),
                CompetitionType::InternationalNation,
                CompetitionScope::Continental,
            );
            cup.priority = priority;
            cup.season_start_month = month as u8;
            cup.season_start_day = day as u8;
            cup.fixtures[0].status = FixtureStatus::Completed;
            cup.fixtures[0].result = Some(domain::league::MatchResult {
                home_goals: 1,
                ..Default::default()
            });
            cup.knockout_rounds[0].completed = true;
            regenerated.push(cup.id.clone());
            game.competitions.push(cup);
        }
        let mut published = crate::schedule::generate_knockout_cup(
            "Published nations",
            year as u32,
            &["nt-ENG".into(), "nt-ES".into()],
            at(year, month, day),
            CompetitionType::InternationalNation,
            CompetitionScope::Continental,
        );
        published.priority = 30_000;
        published.fixtures[0].postponement = Some(domain::league::Postponement {
            original_date: format!("{year}-04-25"),
            reason: domain::league::RescheduleReason::LeagueClash,
        });
        let retained_id = published.id.clone();
        game.competitions.push(published);
        (game, regenerated, retained_id)
    }

    fn assert_national_rollover_publication(
        game: &Game,
        regenerated: &[String],
        retained_id: &str,
        opener: &str,
        appearances: usize,
    ) {
        let retained = game
            .competitions
            .iter()
            .find(|c| c.id == retained_id)
            .unwrap();
        assert_eq!(retained.fixtures.len(), 1);
        assert!(
            retained.fixtures[0].date.as_str() > opener,
            "a published rival must actually move too"
        );
        let record = retained.fixtures[0].postponement.as_ref().unwrap();
        assert_eq!(
            record.original_date,
            format!("{}-04-25", game.clock.current_date.year())
        );
        assert_eq!(record.reason, domain::league::RescheduleReason::LeagueClash);
        for id in regenerated {
            let cup = game.competitions.iter().find(|c| &c.id == id).unwrap();
            assert_eq!(cup.season, game.clock.current_date.year() as u32);
            assert_eq!(cup.fixtures.len(), 1);
            assert_eq!(cup.fixtures[0].status, FixtureStatus::Scheduled);
            assert!(cup.fixtures[0].result.is_none());
            assert!(
                cup.fixtures[0].postponement.is_none(),
                "regenerated {} was never published",
                cup.name
            );
        }
        let date = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let mut dates: Vec<_> = game
            .competitions
            .iter()
            .flat_map(|c| &c.fixtures)
            .filter(|f| f.home_team_id == "nt-ENG" || f.away_team_id == "nt-ENG")
            .map(|f| date(&f.date))
            .collect();
        dates.sort();
        assert_eq!(dates.len(), appearances);
        assert!(
            dates
                .windows(2)
                .all(|pair| (pair[1] - pair[0]).num_days() >= 3)
        );
    }

    /// Given two completed national cups and one genuinely published rival, When rollover
    /// regenerates them, Then new legal dates are unmarked and the rival keeps its first record.
    #[test]
    fn national_rollover_marks_only_retained_fixture_dates() {
        let (mut game, regenerated, retained) = national_rollover_publication_game(2035, 8, 1);
        regenerate_competitions_for_new_season(&mut game, 2035, at(2035, 5, 29));
        assert_eq!(
            game.edition_archive.len(),
            2,
            "completed matches remain archived"
        );
        assert_national_rollover_publication(&game, &regenerated, &retained, "2035-08-01", 3);
    }

    /// Given freshly regenerated national cups, When rollover stages a higher-priority World Cup,
    /// Then nested publication also knows the new editions were never shown to the player.
    #[test]
    fn national_rollover_keeps_publication_history_through_world_cup_staging() {
        let (mut game, regenerated, retained) = national_rollover_publication_game(2034, 6, 1);
        game.world_history
            .record_world_cup_host(domain::world_history::WorldCupHostRecord {
                year: 2034,
                nation_code: "ENG".into(),
                nation_name: "England".into(),
            });
        for cup in &mut game.competitions[..2] {
            crate::schedule::regenerate_knockout_for_season(cup, 2034, at(2034, 6, 1));
        }
        manage_international_calendar(
            &mut game,
            at(2034, 5, 29),
            at(2034, 6, 1),
            true,
            Some(vec!["ENG".into(), "FR".into(), "DE".into(), "ES".into()]),
            &std::collections::HashSet::from([retained.clone()]),
        );
        assert!(
            game.competitions
                .iter()
                .any(crate::world_cup::is_world_cup_competition),
            "the nested publication path must run"
        );
        assert_national_rollover_publication(&game, &regenerated, &retained, "2034-06-01", 6);
    }
}
