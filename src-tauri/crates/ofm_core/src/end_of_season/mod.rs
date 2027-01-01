mod board;
mod career_history;
mod closing;
mod club_league;
pub(crate) mod club_records;
mod competitions;
pub(crate) mod final_table;
mod league_awards;
mod player_statistics;
mod season_letter;
mod season_preview;
mod season_report;
mod squads;
mod staff_market;
mod world_year;
use crate::game::Game;
pub(crate) use career_history::OpenSeason;
pub(crate) use closing::{close_finished_countries, country_key};
pub use closing::{closing_after_the_day, closing_at_rollover};
pub(crate) use club_league::club_league_tables;
pub use club_league::{club_league_table, club_league_table_in, followed_club, user_division};
pub(crate) use competitions::{LAST_SUMMER_MONTH, draw_overdue_finals};
use domain::league::{CompetitionFormat, CompetitionType, FixtureStatus, League};
pub use final_table::{FinalTable, clubs_table_on_show, final_table_on_show};
pub use season_preview::{division_phase, division_tier};
pub use staff_market::RETIRED_PLAYER_SCOUT_ID_PREFIX;
pub(crate) use staff_market::offer_the_days_retirees;
pub(crate) use world_year::{
    EarlierRows, open_world_year, rows_behind_a_put_off_review, rows_since_the_last_run,
    turn_on_the_anniversary,
};
pub use world_year::{
    RunAt, WorldYear, backfill_world_year, expected_yearly_run, last_rollover_on,
    run_the_worlds_year,
};

mod berths;
pub(crate) mod season_calendar;
pub(crate) use berths::{
    ExchangeLinks, field_from_last_finished, has_room_for_every_berth, table_zones,
};
pub use berths::{
    berth_qualified_entrants, competition_has_incoming_berths, continental_qualified_entrants,
    resolve_continental_fields,
};
pub use season_calendar::next_edition_opens_on;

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

/// Whether this competition's edition has ended, so that it can be renewed. A league table that is
/// mid-season returns false: its fixtures must not be wiped by the rollover of another country. A
/// league that has ended still waits while its country is playing (`closing`). A cup is regenerated
/// once its edition is finished, or when it has no fixtures yet (freshly-seeded cups must receive
/// new participants each season). A cup with a tie still to play, a final the calendar postponed
/// past the league's last round, say, is kept: the sweep plays or moves it, and it is never
/// dropped unplayed.
pub fn is_regenerated_at_rollover(competition: &League) -> bool {
    match competition.rules.format {
        CompetitionFormat::LeagueTable => is_league_season_ended(competition),
        CompetitionFormat::Knockout | CompetitionFormat::GroupAndKnockout => {
            is_cup_edition_finished(competition)
        }
    }
}

/// A cup with nothing in it is a fresh one; otherwise it is finished once every tie is played.
/// The round bookkeeping is not asked: a round closes, and the next one is drawn, in the same step
/// that records its last result.
pub(crate) fn is_cup_edition_finished(cup: &League) -> bool {
    cup.fixtures
        .iter()
        .all(|fixture| fixture.status == FixtureStatus::Completed)
}

/// Where a competition's current edition stands, as a screen says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum EditionStatus {
    /// Nothing has been played yet, or there is nothing to play yet.
    NotStarted,
    Running,
    Finished,
}

/// Where `competition`'s edition stands. A league goes by its league matches alone, so a friendly
/// neither starts nor ends it. Everything else goes by every match it has, whatever its format:
/// World Cup qualifying and a friendly cup can be tables too, and hold no league match.
pub(crate) fn edition_status(competition: &League) -> EditionStatus {
    let is_a_league = competition.kind == CompetitionType::League
        && competition.rules.format == CompetitionFormat::LeagueTable;
    let (started, finished) = if is_a_league {
        (
            season_has_started(competition),
            is_league_season_ended(competition),
        )
    } else {
        (
            competition
                .fixtures
                .iter()
                .any(|fixture| fixture.status == FixtureStatus::Completed),
            is_cup_edition_finished(competition),
        )
    };
    match (started, finished) {
        (false, _) => EditionStatus::NotStarted,
        (true, false) => EditionStatus::Running,
        (true, true) => EditionStatus::Finished,
    }
}

/// A table can survive in a save without a schedule. Even a nonempty table may
/// hold only friendlies or matches the day loop can no longer reach.
fn has_league_season(league: &League, today: &str) -> bool {
    has_a_fixture_still_to_come(league, today)
        || (is_league_season_ended(league)
            && league
                .fixtures
                .iter()
                .any(|fixture| fixture.counts_for_league_standings()))
}

/// Without a followed division the rollover takes the league that ranks first in the world. It must
/// stay the same one from year to year: taking whichever is under way would move to a league
/// abroad once this one is renewed, and roll the whole world over again when that one ends.
fn world_season_table(game: &Game) -> Option<&League> {
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    first_ranked_ladder_table(game, |table| has_league_season(table, &today))
}

/// By priority and then by id. The order of the list would not do: a save hands the competitions
/// back sorted by season too, so a renewed league changes places in it.
fn first_ranked_ladder_table(game: &Game, counts: impl Fn(&League) -> bool) -> Option<&League> {
    game.competitions_in_play()
        .iter()
        .filter(|table| crate::world::ladder::is_ladder_table(table) && counts(table))
        .min_by_key(|table| (table.priority, table.id.as_str()))
}

/// Both halves of a split season count, even when the screens still show the opening half.
fn user_league_tables(game: &Game) -> Vec<&League> {
    let Some(user_id) = game.manager.team_id.as_deref() else {
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        return followed_club(game)
            .into_iter()
            .flat_map(|club| club_league_tables(&game.competitions, club))
            .filter(|table| has_league_season(table, &today))
            .collect();
    };
    club_league_tables(&game.competitions, user_id)
        .filter(|table| {
            // Older saves record membership only in the standings.
            table.participant_ids.is_empty() || table.participant_ids.iter().any(|id| id == user_id)
        })
        .collect()
}

enum SeasonTables<'a> {
    Club(Vec<&'a League>),
    World(Option<&'a League>),
}

fn deciding_tables(game: &Game) -> SeasonTables<'_> {
    if game.competitions.is_empty() {
        let legacy = if game.manager.team_id.is_some() {
            game.league.as_ref()
        } else {
            world_season_table(game)
        };
        return SeasonTables::Club(legacy.into_iter().collect());
    }
    let tables = user_league_tables(game);
    if tables.is_empty() {
        SeasonTables::World(world_season_table(game))
    } else {
        SeasonTables::Club(tables)
    }
}

/// A wait for another division of the same country is reported separately
/// from the fixture count for the club or the fallback league.
pub fn season_tables(game: &Game) -> Vec<&League> {
    match deciding_tables(game) {
        SeasonTables::Club(tables) => tables,
        SeasonTables::World(table) => table.into_iter().collect(),
    }
}

pub fn is_season_complete(game: &Game) -> bool {
    let user_leagues = match deciding_tables(game) {
        SeasonTables::Club(tables) => {
            if tables.is_empty() || !tables.iter().copied().all(is_league_complete) {
                return false;
            }
            tables
        }
        SeasonTables::World(Some(table)) if is_league_season_ended(table) => vec![table],
        SeasonTables::World(_) => return false,
    };
    // Brazil's second division starts two months after the first. Ending the
    // season before it finishes would skip promotion for the whole country.
    let user_countries: std::collections::BTreeSet<&str> = user_leagues
        .iter()
        .copied()
        .map(closing::country_key)
        .collect();
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    !game.competitions.iter().any(|competition| {
        crate::world::ladder::is_ladder_table(competition)
            && user_countries.contains(closing::country_key(competition))
            && season_has_started(competition)
            && !is_league_season_ended(competition)
            && has_a_fixture_still_to_come(competition, &today)
    }) && !closing::any_still_plays(game, &user_countries)
}

/// True when `competition` still has a match the day loop can reach.
///
/// A fixture is played on the day it is dated, and the loop never looks back,
/// so one the clock has already passed is unreachable and its competition will
/// never report its season ended. Such a tier is stale rather than playing, and
/// waiting on it would mean the season could never complete at all: the
/// rollover would refuse forever and the end-of-season screen would never
/// appear — the very failure the country-wide wait exists to prevent. The same
/// goes for a date that is not one, which no day ever matches.
fn has_a_fixture_still_to_come(competition: &League, today: &str) -> bool {
    competition
        .fixtures
        .iter()
        .any(|fixture| fixture.counts_for_league_standings() && can_still_play(fixture, today))
}

fn can_still_play(fixture: &domain::league::Fixture, today: &str) -> bool {
    fixture.status == FixtureStatus::Scheduled
        && fixture.date.as_str() >= today
        && domain::date::Day::parse_strict(&fixture.date).is_some()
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
        .filter(|id| !game.followed_competition_ids.contains(id))
        .collect();
    let mut regions: Vec<String> = clubs_competitions
        .iter()
        .flat_map(|competition| crate::world::competition_required_region_ids(competition))
        .filter(|region| !game.followed_region_ids.contains(region))
        .collect();
    regions.sort();
    regions.dedup();
    if !game.followed_competition_ids.is_empty() {
        game.followed_competition_ids.extend(joined);
    }
    if !game.followed_region_ids.is_empty() {
        game.followed_region_ids.extend(regions);
    }
}

/// The mirror can point at a cup or World Cup qualifying when the club has no league.
pub(crate) fn rollover_division(game: &Game) -> Option<&League> {
    user_division(game)
        .or_else(|| world_season_table(game))
        // Player history still needs a calendar before fixtures have been drawn.
        .or_else(|| first_ranked_ladder_table(game, |_| true))
}

/// For a save from before the rollover day was kept: take it from the latest finished edition of a
/// league table the [`followed_club`] played in, so a report from an earlier season in that save
/// still reads as out of date, and the world's yearly work is not run again too soon. True when it filled the day in. A new career has no such edition and stays
/// without one. So does one whose record has a season end and no yearly run: a manager who moved in
/// the first season can finish the new country's before the world's year is over.
pub fn backfill_last_season_rollover(game: &mut Game) -> bool {
    if game.last_season_rollover_on.is_some() || game.world_year.last_rollover_on.is_some() {
        return false;
    }
    let Some(club) = followed_club(game) else {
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
        .filter(|edition| edition.participant_ids.iter().any(|id| id == club))
        .filter(|edition| is_league_table(&edition.competition_id))
        .map(|edition| edition.completed_on.as_str())
        .max()
        .map(str::to_string);
    game.last_season_rollover_on = last_league_season_end;
    game.last_season_rollover_on.is_some()
}

/// Record the season, settle the squads and renew completed competitions.
pub fn process_end_of_season(game: &mut Game) -> EndOfSeasonSummary {
    // Pay home fixtures since Monday while they are still on the calendar, once per fixture.
    crate::finances::gate::settle_gate_income(game, game.clock.today());

    let Some((report, awards_article)) = season_report::prepare(game) else {
        return EndOfSeasonSummary::default();
    };
    let season = report.summary.season;
    let shows_a_league = report.shows_a_league;
    let closing = closing::closing_at_rollover(game);
    let finishing_clubs = closing::clubs_that_finish_at_rollover(game, &closing);

    league_awards::record_finished_leagues(game, &closing);
    let prizes = club_records::record_results_and_pay_prizes(
        game,
        &report.user_team_id,
        &report.last_fixture_date,
        &closing,
    );

    career_history::record_season_career_entries(game, season);
    let yearly_season = world_year::season_due_at_rollover(game, season);
    squads::renew_squads_and_budgets(
        game,
        season,
        yearly_season,
        &prizes.renewed_envelope_clubs,
        &finishing_clubs,
    );
    player_statistics::reset_for_new_season(game, &closing);
    if let Some(yearly_season) = yearly_season {
        staff_market::renew_candidates(game, yearly_season);
    } else {
        world_year::pass_on_to_the_anniversary(game, &closing);
    }

    board::review_user_manager(game, &report, &closing);
    season_report::publish_awards(game, shows_a_league, awards_article, &closing);
    board::close_forecasts_and_renew_budgets(game, season, &finishing_clubs);

    let next_season = competitions::renew(game, season, &report.last_fixture_date, &closing);
    // After the competitions move on, so the warning is keyed to the season a load reads (#1555).
    crate::squad_floor::warn_users_club_after_the_rollover(game);

    // Promotion and relegation can change which division the preview covers (#1179).
    if shows_a_league {
        season_preview::publish(game);
    }

    season_letter::send_board_letters(game, &report, &prizes);
    season_letter::send_schedule(game, next_season, &report);
    crate::season_context::refresh_game_context(game);

    season_report::summary_for_user(report.summary, shows_a_league)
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

    // Read before the tables are replaced.
    let finishing_clubs =
        closing::clubs_that_finish_at_rollover(game, &closing::closing_at_rollover(game));
    let summary = process_end_of_season(game);
    crate::firing::check_manager_firing(game);
    // After the season's sackings, so a board is judged on the season it saw (#1514).
    crate::board_judgement::drift_toward_neutral(game, &finishing_clubs);
    crate::inbox_archive::archive_old_mail(game);
    Ok(summary)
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
use competitions::{
    notify_user_division_change, regenerate_competitions_for_new_season, renew_and_notify,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use chrono::{DateTime, TimeZone, Utc};
    use domain::league::FixtureCompetition;
    use domain::manager::Manager;

    pub(super) fn at(year: i32, month: u32, day: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, 12, 0, 0).unwrap()
    }

    /// A competition of `kind` and `format` whose matches, all `matches`, stand as `statuses` say.
    fn edition(
        kind: CompetitionType,
        format: CompetitionFormat,
        matches: FixtureCompetition,
        statuses: &[FixtureStatus],
    ) -> League {
        League {
            kind,
            rules: domain::league::CompetitionRules {
                format,
                ..Default::default()
            },
            fixtures: statuses
                .iter()
                .map(|status| domain::league::Fixture {
                    competition: matches.clone(),
                    status: status.clone(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    /// The edition has not started with no matches or with none played, runs with one of two played,
    /// and is finished with both played.
    fn assert_it_starts_runs_and_finishes(
        kind: CompetitionType,
        format: CompetitionFormat,
        matches: FixtureCompetition,
    ) {
        use FixtureStatus::{Completed, Scheduled};
        let status = |statuses: &[FixtureStatus]| {
            edition_status(&edition(
                kind.clone(),
                format.clone(),
                matches.clone(),
                statuses,
            ))
        };

        assert_eq!(status(&[]), EditionStatus::NotStarted);
        assert_eq!(status(&[Scheduled, Scheduled]), EditionStatus::NotStarted);
        assert_eq!(status(&[Completed, Scheduled]), EditionStatus::Running);
        assert_eq!(status(&[Completed, Completed]), EditionStatus::Finished);
    }

    /// Given a friendly cup played as a bracket
    /// When its matches are played one after the other
    /// Then its edition has not started, then runs, then is finished
    #[test]
    fn a_friendly_cup_played_as_a_bracket_starts_runs_and_finishes() {
        assert_it_starts_runs_and_finishes(
            CompetitionType::FriendlyCup,
            CompetitionFormat::Knockout,
            FixtureCompetition::FriendlyCup,
        );
    }

    /// Given a friendly cup played as a table
    /// When its matches are played one after the other
    /// Then its edition has not started, then runs, then is finished
    #[test]
    fn a_friendly_cup_played_as_a_table_starts_runs_and_finishes() {
        assert_it_starts_runs_and_finishes(
            CompetitionType::FriendlyCup,
            CompetitionFormat::LeagueTable,
            FixtureCompetition::FriendlyCup,
        );
    }

    /// Given a national cup
    /// When its matches are played one after the other
    /// Then its edition has not started, then runs, then is finished
    #[test]
    fn a_national_cup_starts_runs_and_finishes() {
        assert_it_starts_runs_and_finishes(
            CompetitionType::Cup,
            CompetitionFormat::Knockout,
            FixtureCompetition::Cup,
        );
    }

    /// Given a World Cup
    /// When its matches are played one after the other
    /// Then its edition has not started, then runs, then is finished
    #[test]
    fn a_world_cup_starts_runs_and_finishes() {
        assert_it_starts_runs_and_finishes(
            CompetitionType::InternationalNation,
            CompetitionFormat::GroupAndKnockout,
            FixtureCompetition::InternationalNation,
        );
    }

    /// Given World Cup qualifying, which is a table
    /// When its matches are played one after the other
    /// Then its edition has not started, then runs, then is finished
    #[test]
    fn world_cup_qualifying_starts_runs_and_finishes() {
        assert_it_starts_runs_and_finishes(
            CompetitionType::InternationalNation,
            CompetitionFormat::LeagueTable,
            FixtureCompetition::InternationalNation,
        );
    }

    /// Given a league
    /// When its matches are played one after the other
    /// Then its edition has not started, then runs, then is finished
    #[test]
    fn a_league_starts_runs_and_finishes() {
        assert_it_starts_runs_and_finishes(
            CompetitionType::League,
            CompetitionFormat::LeagueTable,
            FixtureCompetition::League,
        );
    }

    /// Where a league's edition stands with one league match and one friendly as given.
    fn league_with_a_friendly(
        league_match: FixtureStatus,
        friendly: FixtureStatus,
    ) -> EditionStatus {
        let mut league = edition(
            CompetitionType::League,
            CompetitionFormat::LeagueTable,
            FixtureCompetition::League,
            &[league_match, friendly],
        );
        league.fixtures[1].competition = FixtureCompetition::Friendly;
        edition_status(&league)
    }

    /// Given a league whose clubs have played a friendly and none of their league matches
    /// When it is asked where its edition stands
    /// Then it has not started: a friendly is no part of a table
    #[test]
    fn a_friendly_does_not_start_a_league() {
        assert_eq!(
            league_with_a_friendly(FixtureStatus::Scheduled, FixtureStatus::Completed),
            EditionStatus::NotStarted
        );
    }

    /// Given a league whose matches are over with a friendly still to come
    /// When it is asked where its edition stands
    /// Then it is finished
    #[test]
    fn a_friendly_still_to_come_does_not_hold_up_a_league() {
        assert_eq!(
            league_with_a_friendly(FixtureStatus::Completed, FixtureStatus::Scheduled),
            EditionStatus::Finished
        );
    }

    fn final_weekend() -> Game {
        use crate::test_support::{club_in_442, game_with_user_at_user, rated_player};
        use domain::player::Position;

        let mut league = crate::schedule::generate_league(
            "League",
            2026,
            &["away".into(), "user".into()],
            at(2027, 5, 22).into(),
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

    /// Given a manager whose season end in another country finished a season labelled 2026 too,
    /// when the season rolls over, then the three letters come again, under ids of their own.
    #[test]
    fn a_second_season_with_the_same_label_still_brings_its_letters() {
        let mut game = final_weekend();
        let sent = ["season_payout_2026", "season_end_2026", "new_season_2027"];
        game.emitted_events.extend(sent.map(str::to_string));
        game.world_year.last_rollover_season = Some(2026);
        let league = game.competitions[0].id.clone();

        process_end_of_season(&mut game);

        let received: Vec<&str> = game
            .messages
            .iter()
            .map(|message| message.id.as_str())
            .collect();
        for letter in sent {
            let id = format!("{letter}_{league}");
            assert!(received.contains(&id.as_str()), "{id}");
        }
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

    pub(super) fn calendar_game(now: DateTime<Utc>) -> Game {
        let manager = Manager::new(
            "mgr".into(),
            "A".into(),
            "B".into(),
            "1980-01-01".into(),
            "ENG".into(),
        );
        Game::new(GameClock::new(now), manager, vec![], vec![], vec![], vec![])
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

    /// Given an old career whose manager was sacked by "mine", whose league season finished on 22 May
    /// When it is loaded
    /// Then the day comes from the league he follows, that of his last club
    #[test]
    fn a_manager_out_of_work_takes_the_rollover_from_his_last_league() {
        let mut game = career_saved_before_the_rollover_was_kept(&[(
            "division-one",
            CompetitionFormat::LeagueTable,
            "2027-05-22",
        )]);
        game.manager
            .ensure_open_career_entry(MY_CLUB, "Mine", "2026-07-01");
        game.manager.fire("2027-06-10");

        assert!(backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-05-22"));
    }

    /// Given an old career whose manager has never had a club
    /// When it is loaded
    /// Then no club's league gives a day: none is set
    #[test]
    fn a_manager_who_never_had_a_club_gets_no_backfilled_rollover() {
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

    /// A manager who has never had a club, on 1 March 2027, and two countries' leagues of the same
    /// priority with matches still to play: "alpha" is listed first and "beta" second.
    fn two_countries_without_a_club() -> Game {
        let mut game = calendar_game(at(2027, 3, 1));
        for (id, country) in [("alpha", "AR"), ("beta", "ENG")] {
            let clubs = ["a", "b", "c", "d"].map(|club| format!("{id}-{club}"));
            let opening = at(2027, 2, 20);
            let mut league = crate::schedule::generate_league(id, 2026, &clubs, opening.into());
            league.id = id.into();
            league.country_id = Some(country.into());
            game.competitions.push(league);
        }
        game
    }

    fn renew_early(game: &mut Game, id: &str) {
        let league = game.competitions.iter_mut().find(|league| league.id == id);
        let league = league.unwrap();
        league.season += 1;
        for fixture in &mut league.fixtures {
            fixture.date = fixture.date.replace("2027-", "2028-");
        }
    }

    /// Given a manager who has never had a club, before and after the first matches are drawn
    /// When the same leagues are listed the other way round
    /// Then the same league decides when the season ends
    #[test]
    fn the_order_of_the_list_does_not_choose_the_league_that_ends_the_season() {
        for drawn in [true, false] {
            let mut game = two_countries_without_a_club();
            if !drawn {
                for league in &mut game.competitions {
                    league.fixtures.clear();
                }
            }
            let decides = |game: &Game| rollover_division(game).map(|league| league.id.clone());
            assert_eq!(decides(&game).as_deref(), Some("alpha"), "drawn: {drawn}");

            game.competitions.reverse();

            assert_eq!(decides(&game).as_deref(), Some("alpha"), "drawn: {drawn}");
        }
    }

    /// Given a manager who has never had a club, and one of two leagues already on its next season
    /// When a save hands the competitions back by priority, latest season and name
    /// Then the league that decided the season before still does, whichever of them was renewed
    #[test]
    fn a_renewed_league_does_not_change_the_league_that_ends_the_season() {
        for renewed in ["alpha", "beta"] {
            let mut game = two_countries_without_a_club();
            renew_early(&mut game, renewed);
            game.competitions.sort_by_key(|league| {
                let latest_first = std::cmp::Reverse(league.season);
                (league.priority, latest_first, league.name.clone())
            });
            assert_eq!(game.competitions[0].id, renewed);

            let tables = season_tables(&game);

            assert_eq!(tables.len(), 1);
            assert_eq!(tables[0].id, "alpha", "renewed: {renewed}");
        }
    }
}
