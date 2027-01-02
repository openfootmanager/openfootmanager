//! When the world's yearly work last ran, and when the season's figures began.
//!
//! Players growing and retiring, the academies' intake and the rest of the yearly work happen to
//! the whole world at once, on a season end the user's league decides. The two are not the same
//! day for good: a manager who moves abroad has a season end on another calendar. So the day of
//! the yearly work (`Game::last_season_rollover_on`) and the day of the last season end
//! ([`WorldYear::last_rollover_on`]) are kept apart.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::closing::country_key;
use super::{
    club_league_table, is_season_complete, rollover_division, season_tables, staff_market,
};
use crate::game::Game;
use domain::date::Day;
use domain::league::FixtureStatus;
use domain::player::CareerEntry;

/// How far from twelve months after the last run another country's season end may fall and still
/// run the yearly work, in days. Seasons end on slightly different days each year.
const SLACK_DAYS: i64 = 30;
pub(super) const DAYS_IN_A_YEAR: i64 = 365;

/// Whether the yearly work comes with a season end, which has just written what every player did to
/// his career, or on a day of its own while the figures are still counting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunAt {
    SeasonEnd,
    MidSeason,
}

impl RunAt {
    /// The last day whose matches and weekly reviews are over when the work runs on `today`. A season
    /// ends before the day on the clock is played; the other runs close one.
    pub(crate) fn last_day_played(self, today: Day) -> Day {
        match self {
            Self::SeasonEnd => today.add_days(-1),
            Self::MidSeason => today,
        }
    }
}

/// The yearly work's record. Persistence is `game_meta.world_year_json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldYear {
    /// The country whose season end ran the yearly work last, or the league's id for a league of no
    /// country. `None` when it ran on its anniversary, or when that country's season has ended
    /// without it since: the next run is then left to the anniversary.
    pub decided_by: Option<String>,
    /// The season the yearly work last ran under. No two runs share one.
    pub season: Option<u32>,
    /// The day of the last season end (ISO date): the season's figures count from it.
    pub last_rollover_on: Option<String>,
    /// What the career rows written at that season end carry as the day they began.
    pub rollover_before_on: Option<String>,
    /// The season those rows carry.
    pub last_rollover_season: Option<u32>,
    /// The season of the season end before that one.
    pub rollover_before_season: Option<u32>,
    /// The day twelve months are counted from until the first run (ISO date). `None` for the career's
    /// first day, as in most saves from before it was kept.
    pub counts_from: Option<String>,
    /// Whether the record has been started. Without it, every season end runs the yearly work.
    pub known: bool,
}

/// The day the season's figures began counting: the last season end.
pub fn last_rollover_on(game: &Game) -> Option<&str> {
    let year = &game.world_year;
    if year.known {
        year.last_rollover_on.as_deref()
    } else {
        // Before the record is started, both happened on one day.
        game.last_season_rollover_on.as_deref()
    }
}

/// The country whose season end is the user's, or the league's id for a league of no country.
pub(super) fn deciding_country(game: &Game) -> Option<String> {
    let tables = season_tables(game);
    let table = tables.first().copied().or_else(|| rollover_division(game));
    table.map(|table| country_key(table).to_string())
}

/// Starts the record of a career that opens now.
///
/// A world exported from a career does not say when its yearly work last ran, and its clock starts
/// in that career's first year. Twelve months counted from there would be over already, and the
/// first move abroad would age everyone at once. So they count from the last time that day of the
/// year came round.
pub(crate) fn open_world_year(game: &mut Game) {
    let counts_from = latest_return_of(first_day(game), game.clock.today());
    game.world_year = WorldYear {
        decided_by: deciding_country(game),
        // A world taken from another save can bring the day its figures began.
        last_rollover_on: game.last_season_rollover_on.clone(),
        counts_from: counts_from.map(Day::to_iso),
        known: true,
        ..WorldYear::default()
    };
}

/// The last day on or before `today` a whole number of years from `day`.
fn latest_return_of(day: Day, today: Day) -> Option<Day> {
    let after_years = |years: i32| day.checked_add_months(years.checked_mul(12)?);
    let years = today.year() - day.year();
    after_years(years)
        .filter(|this_year| *this_year <= today)
        .or_else(|| after_years(years - 1))
}

/// The day the figures of the rows written under `season` began counting.
///
/// A new career knows when its first figures began. Without that date its first rows
/// look like the undated past of a league the manager moved to. A world exported from a career can't
/// say: its figures began at a season end it doesn't name, so its first rows keep no day.
pub(super) fn career_rows_began_on(game: &Game, season: u32) -> Option<&str> {
    last_rollover_on(game).or_else(|| {
        let opened_on = game.world_year.counts_from.as_deref();
        opened_on.filter(|day| {
            *day == first_day(game).to_iso() && !has_a_dated_row_from_before(game, season)
        })
    })
}

/// Whether a season end before the one of `season` dated a player's row. Only a world exported after
/// it can have one before its own first season end. The retired count too: the answer is asked again
/// after the season end's retirements.
fn has_a_dated_row_from_before(game: &Game, season: u32) -> bool {
    let of_players = game.players.iter().flat_map(|player| &player.career);
    let of_retirees = game
        .retired_players
        .iter()
        .flat_map(|player| &player.career);
    of_players
        .chain(of_retirees)
        .any(|row| row.season < season && row.season_began_on.is_some())
}

/// Records a season end that wrote its career rows under `season`.
pub(super) fn note_rollover(game: &mut Game, season: u32) {
    let before = career_rows_began_on(game, season).map(str::to_string);
    let today = game.clock.today().to_iso();
    let year = &mut game.world_year;
    year.rollover_before_on = before;
    year.last_rollover_on = Some(today);
    year.rollover_before_season = year.last_rollover_season;
    year.last_rollover_season = Some(season);
    year.known = true;
}

/// Whether the last season end finished a season with the label of the one before it. Brazil's 2029
/// ends in December and England's in May, so a manager who moves between them ends 2029 twice.
pub(super) fn season_label_came_twice(game: &Game) -> bool {
    let year = &game.world_year;
    year.last_rollover_season.is_some() && year.last_rollover_season == year.rollover_before_season
}

/// The world's yearly work: the one place it happens, on `date`, under `season`.
///
/// Every player grows by a year, and those due retire. A retirement waits for the league the
/// player is in to finish, for at most one run. Free agents nobody signed for too long retire with
/// them. Staff age out here too. Several players can leave one club at once, so every AI club
/// rebuilds immediately. That is a youngster of 21's last chance to be promoted: whoever is still in
/// an academy then leaves the game ([`crate::leaving_the_game`]). The youth intake comes after that,
/// so a club cannot promote a recruit on the day he joins. The market values come last, from
/// the rating and the age each player goes on with.
///
/// `season` must be one no other run has had: retirements are rolled by it, and the intake's
/// letter is sent once for it. `season_due_at_rollover` and the day loop both give the next one.
pub fn run_the_worlds_year(game: &mut Game, date: Day, season: u32, at: RunAt) {
    crate::aging::apply_seasonal_aging(game, date, season, at);
    crate::leaving_the_game::before_the_clubs_plan(game, date, season, at);
    crate::staff_retirement::apply_staff_retirement(game, date);
    crate::ai_staff_hiring::hire_for_every_ai_club(game);
    game.last_season_rollover_on = Some(date.to_iso());
    crate::squad_planning::plan_every_ai_squad(game, at);
    crate::leaving_the_game::after_the_clubs_planned(game, date, season, at);
    crate::youth_intake::apply_youth_intake(game, date, season);
    crate::contracts::refresh_market_values(game);
    game.world_year.season = Some(season);
}

/// The season the yearly work runs under at a season end that finishes `finished_season`, or
/// `None` when it is not due.
///
/// It is due at every season end of the country that decided the last run, however many days
/// apart they fall, so a manager who stays has it once a season. Another country's season end runs
/// it only when a year has gone by, give or take [`SLACK_DAYS`], and that country decides from
/// then on.
pub(super) fn season_due_at_rollover(game: &Game, finished_season: u32) -> Option<u32> {
    let year = &game.world_year;
    let due = !year.known
        || country_still_decides(game)
        || anniversary(game).is_some_and(|due| game.clock.today().days_since(due) >= -SLACK_DAYS);
    due.then(|| match year.season {
        Some(last) => finished_season.max(last.saturating_add(1)),
        None => finished_season,
    })
}

/// Whether the user's season end is still that of the country that decided the last run.
pub(super) fn country_still_decides(game: &Game) -> bool {
    let decided_by = &game.world_year.decided_by;
    decided_by.is_some() && *decided_by == deciding_country(game)
}

/// The day the world's year last turned: the last run, or before any the day the first counts from.
fn last_turn(game: &Game) -> Day {
    game.last_season_rollover_on
        .as_deref()
        .and_then(Day::parse_lenient)
        .unwrap_or_else(|| first_year_began_on(game))
}

fn first_year_began_on(game: &Game) -> Day {
    game.world_year
        .counts_from
        .as_deref()
        .and_then(Day::parse_lenient)
        .unwrap_or_else(|| first_day(game))
}

fn first_day(game: &Game) -> Day {
    game.clock.start_date.day()
}

/// Leaves the next run to its anniversary once the country that decided the last one has had its
/// season end without it. A manager who goes home after that finds a new season there, and its end
/// would come a year too late.
pub(super) fn pass_on_to_the_anniversary(game: &mut Game, closing: &HashSet<String>) {
    let ended_without_it = game
        .competitions_in_play()
        .iter()
        .filter(|table| closing.contains(&table.id))
        .filter(|table| crate::world::ladder::is_ladder_table(table))
        .any(|table| game.world_year.decided_by.as_deref() == Some(country_key(table)));
    if ended_without_it {
        // In the first season the anniversary can fall in July, after the finals start.
        game.world_year.decided_by = None;
        super::competitions::draw_after_move(game, closing);
    }
}

fn anniversary(game: &Game) -> Option<Day> {
    last_turn(game).checked_add_months(12)
}

/// Runs the yearly work on its anniversary for a manager who has moved to a country whose season
/// ends at another time of year. Called at the end of each day; does nothing on all but one a year.
pub(crate) fn turn_on_the_anniversary(game: &mut Game) {
    if !is_due_on_the_anniversary(game) {
        return;
    }
    let season = match game.world_year.season {
        Some(last) => last.saturating_add(1),
        None => u32::try_from(first_year_began_on(game).year()).unwrap_or_default(),
    };
    let today = game.clock.today();
    run_the_worlds_year(game, today, season, RunAt::MidSeason);
    game.world_year.decided_by = None;
    staff_market::renew_candidates(game, season);
    super::competitions::draw_after_move(game, &HashSet::new());
    // The day's own check of the squads has already run.
    crate::squad_floor::warn_users_club_after_the_rollover(game);
}

fn is_due_on_the_anniversary(game: &Game) -> bool {
    let today = game.clock.today();
    let Some(anniversary) = anniversary(game) else {
        return false;
    };
    if !game.world_year.known || today < anniversary || country_still_decides(game) {
        return false;
    }
    let waits_until = anniversary.checked_add_days(SLACK_DAYS);
    let season_ends_soon = is_season_complete(game)
        || last_match_to_come(game).is_some_and(|last| Some(last) <= waits_until);
    !(season_ends_soon && Some(today) <= waits_until)
}

/// The day of the last match the deciding country's leagues still have to play.
fn last_match_to_come(game: &Game) -> Option<Day> {
    last_league_day(game, |status| *status == FixtureStatus::Scheduled)
}

/// The day of the last match of the deciding country's leagues, among those whose status `counts`.
pub(super) fn last_league_day(game: &Game, counts: impl Fn(&FixtureStatus) -> bool) -> Option<Day> {
    last_league_day_in(game, &deciding_country(game)?, counts)
}

pub(super) fn last_league_day_in(
    game: &Game,
    country: &str,
    counts: impl Fn(&FixtureStatus) -> bool,
) -> Option<Day> {
    game.matchday_competitions()
        .filter(|table| crate::world::ladder::is_ladder_table(table))
        .filter(|table| country_key(table) == country)
        .flat_map(|table| &table.fixtures)
        .filter(|fixture| fixture.counts_for_league_standings() && counts(&fixture.status))
        .filter_map(|fixture| Day::parse_lenient(&fixture.date))
        .max()
}

/// The day the yearly work is expected to run next, for whoever has to act or warn before it.
///
/// While the country that decided the last run still decides, and before a career's first run, it
/// is the last league match of that country's season: the season end comes the day after it, or
/// later if the user waits. Otherwise it is twelve months after the last run, or the season end of
/// the country the manager is in now when that falls within 30 days of it.
///
/// It is an estimate, so ask again each day rather than keep it. A postponed match moves it by
/// days. A move to another country before then replaces the season end by the anniversary or the
/// other way round, which is up to about a month either way; and a manager who moves in a career's
/// first season waits for twelve months from its first day, which can be up to three months later
/// than the season end it replaces. It is in the past between the last match and the season end.
/// `None` only when there is no such day in the calendar.
pub fn expected_yearly_run(game: &Game) -> Option<Day> {
    let anniversary = anniversary(game)?;
    let Some(season_end) = last_league_day(game, |_| true) else {
        return Some(anniversary);
    };
    let season_end_runs_it = !game.world_year.known
        || country_still_decides(game)
        || season_end.days_since(anniversary).abs() <= SLACK_DAYS;
    Some(if season_end_runs_it {
        season_end
    } else {
        anniversary
    })
}

/// The rows a player's retirement is judged on beyond this season's figures: those the last season
/// end wrote, and those of any season end before it whose season began on or after the last yearly
/// run. A season end writes this season's rows before the review, while its figures still count, so
/// those are left out.
pub(crate) struct EarlierRows {
    season: u32,
    began_on: Option<String>,
    last_run_on: Option<String>,
    this_season_began_on: Option<String>,
}

impl EarlierRows {
    pub(crate) fn include(&self, row: &CareerEntry) -> bool {
        let is_the_last = row.season == self.season && row.season_began_on == self.began_on;
        // A row that says no day is from before the first season end, so it began before any run.
        let began_since = row.season_began_on.is_some()
            && row.season_began_on >= self.last_run_on
            && row.season_began_on < self.this_season_began_on;
        is_the_last || began_since
    }
}

/// The rows of every season end that has come since the yearly work last ran. The season's figures
/// began again at each, so on their own they are only part of the year's. `None` when the last one
/// fell on the day of the run, as it always does for a manager who stays.
pub(crate) fn rows_since_the_last_run(game: &Game) -> Option<EarlierRows> {
    let since_the_run = game.world_year.last_rollover_on > game.last_season_rollover_on;
    (game.world_year.known && since_the_run)
        .then(|| rows_of_the_last_rollover(game))
        .flatten()
}

/// The rows of the season a put-off review looks back on, when that season's figures were cleared
/// at the season end that put it off. `None` when the anniversary put it off: the season went on.
pub(crate) fn rows_behind_a_put_off_review(game: &Game) -> Option<EarlierRows> {
    let cleared_since = game.world_year.last_rollover_on >= game.last_season_rollover_on;
    (game.world_year.known && cleared_since)
        .then(|| rows_of_the_last_rollover(game))
        .flatten()
}

fn rows_of_the_last_rollover(game: &Game) -> Option<EarlierRows> {
    let year = &game.world_year;
    year.last_rollover_season.map(|season| EarlierRows {
        season,
        began_on: year.rollover_before_on.clone(),
        last_run_on: game.last_season_rollover_on.clone(),
        this_season_began_on: year.last_rollover_on.clone(),
    })
}

/// The day an older save's first run counts from, when it is not the career's first day: its clock
/// is then that of the career its world was exported from (see [`open_world_year`]). A career pays
/// its gates from the day it opened, which tells the two apart. In a save without that day the
/// manager's first club does, taken as the career opened, unless the manager had a career in that
/// world already. A save neither tells apart is told by its age: no first season lasts two years.
fn first_year_in_an_exported_world(game: &Game) -> Option<Day> {
    let first_day = first_day(game);
    let counts_from =
        |opened_on: Day| latest_return_of(first_day, opened_on).filter(|day| *day > first_day);
    let gates_from = game.gate_settled_from.as_deref();
    if let Some(opened_on) = gates_from.and_then(Day::parse_lenient) {
        return counts_from(opened_on);
    }
    let spells = game.manager.career_history.iter();
    let first_club_on = spells
        .filter_map(|spell| Day::parse_lenient(&spell.start_date))
        .min();
    let is_too_old = |day: &Day| day.days_since(first_day) >= 2 * DAYS_IN_A_YEAR;
    first_club_on
        .and_then(counts_from)
        .or_else(|| counts_from(game.clock.today()).filter(is_too_old))
}

/// Works the record out for a save from before it was kept, from what the save does hold. The same
/// save always gives the same record, so nothing has to be written back for it.
///
/// The country that decided the last run is that of the club the manager had on the day. A manager
/// who has moved since is then told apart from one who stayed.
pub fn backfill_world_year(game: &mut Game) {
    let last_run = game.last_season_rollover_on.clone();
    let year = &game.world_year;
    // A manager out of work has no known season end until the next job tells which league's it was.
    let learned_since =
        year.decided_by.is_some() && year.last_rollover_on.is_none() && last_run.is_some();
    if year.known && !learned_since {
        return;
    }
    let club = club_held_before(game, last_run.as_deref());
    let decided_by = club
        .and_then(|club| club_league_table(game, club))
        .map(|table| country_key(table).to_string())
        .or_else(|| deciding_country(game));
    let season = last_run
        .as_deref()
        .and_then(|day| club.and_then(|club| season_finished_by(game, club, day)));
    let counts_from = match last_run {
        Some(_) => None,
        None => first_year_in_an_exported_world(game).map(Day::to_iso),
    };
    let last_rows = last_run.as_deref().and_then(|_| newest_career_row(game));
    game.world_year = WorldYear {
        decided_by,
        season,
        rollover_before_on: last_rows.and_then(|row| row.season_began_on.clone()),
        last_rollover_season: last_rows.map(|row| row.season),
        rollover_before_season: None,
        last_rollover_on: last_run,
        counts_from,
        known: true,
    };
}

/// Whether the record can be without a yearly run that came with a season end on `day`.
///
/// Before it is started it has none of them, and one kept from the career's first day has them all.
/// One worked out from an older save had the manager's own league to go by, so it can only be without
/// those from before his first club.
pub(super) fn may_miss_a_run(game: &Game, day: &str) -> bool {
    let year = &game.world_year;
    let spells = &game.manager.career_history;
    !year.known
        || (year.counts_from.is_none()
            && spells.iter().all(|spell| spell.start_date.as_str() > day))
}

/// The club the manager had when `day` came, or his first one when no day is given.
fn club_held_before<'a>(game: &'a Game, day: Option<&str>) -> Option<&'a str> {
    let spells = &game.manager.career_history;
    let first = || spells.iter().min_by(|a, b| a.start_date.cmp(&b.start_date));
    // A club taken on the day itself was taken after the season ended, unless that season end has
    // already given the spell its league finish.
    let held = day.and_then(|day| {
        spells
            .iter()
            .filter(|spell| {
                let began_on = spell.start_date.as_str();
                began_on < day || (began_on == day && spell.best_league_position.is_some())
            })
            .max_by(|a, b| a.start_date.cmp(&b.start_date))
    });
    held.or_else(first)
        .map(|spell| spell.team_id.as_str())
        .or(game.manager.team_id.as_deref())
}

/// The season of the last league edition `club` had finished by `day`.
fn season_finished_by(game: &Game, club: &str, day: &str) -> Option<u32> {
    let is_ladder = |id: &str| {
        game.competition_by_id(id)
            .is_some_and(crate::world::ladder::is_ladder_table)
    };
    game.edition_archive
        .iter()
        .filter(|edition| {
            edition.completed_on.as_str() <= day && is_ladder(&edition.competition_id)
        })
        .filter(|edition| edition.participant_ids.iter().any(|id| id == club))
        .max_by(|a, b| a.completed_on.cmp(&b.completed_on))
        .map(|edition| edition.season)
}

/// A row of the last season end: the newest day a row says its season began on, and among rows
/// that say none, as before the first season end, the latest season.
fn newest_career_row(game: &Game) -> Option<&CareerEntry> {
    let stamp = |row: &&CareerEntry| (row.season_began_on.clone(), row.season);
    game.players
        .iter()
        .flat_map(|player| &player.career)
        .max_by_key(stamp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::end_of_season::process_end_of_season;
    use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven, rated_player};
    use domain::league::{League, MatchResult};
    use domain::player::{Player, PlayerAttributes, Position, SquadRole};

    const CLUBS: [&str; 4] = ["eng", "eng-rival", "user", "bra-rival"];

    fn day(year: i32, month: u32, day: u32) -> Day {
        Day::from_ymd(year, month, day).unwrap()
    }

    /// A league of two clubs in `country` whose two matches are a week apart, the last on `last`.
    fn league(country: &str, season: u32, clubs: [&str; 2], last: Day) -> League {
        let clubs = clubs.map(str::to_string);
        let mut league = crate::schedule::generate_league(country, season, &clubs, last.midnight());
        league.country_id = Some(country.into());
        let rounds = league.fixtures.len() as i64;
        for (round, fixture) in league.fixtures.iter_mut().enumerate() {
            fixture.date = last.add_days(7 * (round as i64 + 1 - rounds)).to_iso();
        }
        league
    }

    fn play_out(league: &mut League) {
        for fixture in &mut league.fixtures {
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(MatchResult {
                home_goals: 1,
                report: Some(Default::default()),
                ..Default::default()
            });
        }
        for standing in &mut league.standings {
            standing.record_result(1, 0);
            standing.record_result(0, 1);
        }
    }

    /// The user's club "user" is Brazilian and "eng" English, each with a rival and an eleven. The
    /// yearly work last ran on 18 April 2027, at the English season end.
    fn a_manager_who_moved_to_brazil(brazil_ends: Day) -> Game {
        let mut players: Vec<_> = CLUBS
            .iter()
            .flat_map(|club| natural_eleven(club, club, 60))
            .collect();
        for player in &mut players {
            // Of an age to grow, with room to.
            player.date_of_birth = "2008-01-01".into();
            player.potential = 85;
        }
        let mut game = game_with_user_at_user(CLUBS.map(club_in_442).to_vec(), players);
        for team in &mut game.teams {
            team.wage_budget = 1_000_000;
        }
        game.competitions = vec![
            league("ENG", 2027, ["eng", "eng-rival"], day(2028, 4, 17)),
            league("BR", 2027, ["user", "bra-rival"], brazil_ends),
        ];
        game.last_season_rollover_on = Some("2027-04-18".into());
        game.world_year = WorldYear {
            decided_by: Some("ENG".into()),
            season: Some(2026),
            last_rollover_on: Some("2027-04-18".into()),
            rollover_before_on: None,
            last_rollover_season: Some(2026),
            rollover_before_season: None,
            counts_from: None,
            known: true,
        };
        game
    }

    fn move_to(game: &mut Game, club: &str) {
        game.manager.team_id = Some(club.into());
        game.sync_user_manager_record();
    }

    fn on(game: &mut Game, today: Day) {
        game.clock.current_date = today.noon();
    }

    fn youngsters_of(game: &Game, club: &str) -> usize {
        game.players
            .iter()
            .filter(|player| player.team_id.as_deref() == Some(club))
            .filter(|player| player.squad_role == SquadRole::Youth)
            .count()
    }

    fn intake_letters(game: &Game) -> Vec<&str> {
        game.messages
            .iter()
            .map(|message| message.id.as_str())
            .filter(|id| id.starts_with("youth_intake_"))
            .collect()
    }

    /// The attributes of the players the world began with.
    fn attributes(game: &Game) -> Vec<PlayerAttributes> {
        let from_the_start = |id: &str| CLUBS.iter().any(|club| id.starts_with(club));
        game.players
            .iter()
            .filter(|player| from_the_start(&player.id))
            .map(|player| player.attributes.clone())
            .collect()
    }

    /// Given England decided the last run and its season ends 343 days later
    /// When the season end asks
    /// Then the yearly work is due, under the season that ended.
    #[test]
    fn a_manager_who_stays_has_the_yearly_work_at_every_season_end() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 2, 22));
        move_to(&mut game, "eng");
        on(&mut game, day(2028, 3, 26));

        assert_eq!(season_due_at_rollover(&game, 2027), Some(2027));
    }

    /// Given England decided the last run, 200 days ago, and a manager still there
    /// When a season end asks
    /// Then it is due: a stay is counted in seasons and never in days.
    #[test]
    fn a_short_season_still_turns_the_year_for_a_manager_who_stays() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 2, 22));
        move_to(&mut game, "eng");
        on(&mut game, day(2027, 11, 4));

        assert_eq!(season_due_at_rollover(&game, 2027), Some(2027));
    }

    /// Given a yearly run on 18 April 2027 in England and a manager now in Brazil
    /// When Brazil's season ends on 22 February 2028
    /// Then no player develops, no academy takes anyone in and the date stands.
    #[test]
    fn a_season_end_ten_months_after_a_move_leaves_the_worlds_year_alone() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 2, 22));
        play_out(&mut game.competitions[1]);
        on(&mut game, day(2028, 2, 23));
        let before = attributes(&game);

        process_end_of_season(&mut game);

        assert_eq!(attributes(&game), before);
        assert!(CLUBS.iter().all(|club| youngsters_of(&game, club) == 0));
        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-04-18"));
        assert_eq!(last_rollover_on(&game), Some("2028-02-23"));
        assert_eq!(game.world_year.decided_by.as_deref(), Some("ENG"));
    }

    /// Given a yearly run on 18 April 2027 in England and a manager now in Brazil
    /// When 17 and then 18 April 2028 end
    /// Then nothing happens on the first day, and on the second players develop and every club
    ///      takes youngsters in, under the next season.
    #[test]
    fn the_worlds_year_turns_on_its_anniversary_after_a_move() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 12, 1));
        let before = attributes(&game);
        on(&mut game, day(2028, 4, 17));
        turn_on_the_anniversary(&mut game);
        assert_eq!(attributes(&game), before);

        on(&mut game, day(2028, 4, 18));
        turn_on_the_anniversary(&mut game);

        assert_ne!(attributes(&game), before);
        assert!(CLUBS.iter().all(|club| youngsters_of(&game, club) > 0));
        assert_eq!(intake_letters(&game), ["youth_intake_user_2027"]);
        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2028-04-18"));
        assert_eq!(game.world_year.season, Some(2027));
        assert_eq!(game.world_year.decided_by, None);
        assert_eq!(last_rollover_on(&game), Some("2027-04-18"));
    }

    fn mark_every_value(game: &mut Game) {
        for player in &mut game.players {
            player.market_value = 1;
        }
    }

    /// Given a manager who has moved to Brazil, and every player stored at a value of 1
    /// When the yearly work runs on its anniversary, 18 April 2028
    /// Then each is valued at what he is worth that day, by the rating he goes on with.
    #[test]
    fn the_anniversary_values_every_player_at_what_he_is_worth() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 12, 1));
        mark_every_value(&mut game);
        let today = day(2028, 4, 18);
        on(&mut game, today);

        turn_on_the_anniversary(&mut game);

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2028-04-18"));
        for player in &game.players {
            let worth = crate::contracts::worth_on(player, today);
            assert_eq!(player.market_value, worth, "{}", player.id);
        }
    }

    /// Given a manager who has moved to Brazil, and every player stored at a value of 1
    /// When Brazil's season ends without the yearly work
    /// Then the values stand: no rating has just changed, and nobody is updated a fourth time a year.
    #[test]
    fn a_season_end_without_the_yearly_work_leaves_the_market_values() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 2, 22));
        mark_every_value(&mut game);
        play_out(&mut game.competitions[1]);
        on(&mut game, day(2028, 2, 23));
        // The season end also signs players nobody marked.
        let marked = game.players.len();

        process_end_of_season(&mut game);

        assert_eq!(last_rollover_on(&game), Some("2028-02-23"));
        let still_marked = game
            .players
            .iter()
            .filter(|player| player.market_value == 1);
        assert_eq!(still_marked.count(), marked);
    }

    /// Given the yearly work has just run on its anniversary
    /// When the following days end
    /// Then it does not run again.
    #[test]
    fn the_anniversary_turns_the_year_once() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 12, 1));
        on(&mut game, day(2028, 4, 18));
        turn_on_the_anniversary(&mut game);
        let after = attributes(&game);

        for later in [19, 20, 30] {
            on(&mut game, day(2028, 4, later));
            turn_on_the_anniversary(&mut game);
        }

        assert_eq!(attributes(&game), after);
        assert_eq!(intake_letters(&game).len(), 1);
    }

    /// Given a move to a league whose last match is 20 days after the anniversary
    /// When the days pass until its season has ended
    /// Then the day loop leaves the year alone, and that season end turns it and decides from then.
    #[test]
    fn a_neighbouring_season_end_takes_the_worlds_year_over() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 5, 8));
        for today in [day(2028, 4, 18), day(2028, 5, 7)] {
            on(&mut game, today);
            turn_on_the_anniversary(&mut game);
        }
        play_out(&mut game.competitions[1]);
        on(&mut game, day(2028, 5, 9));
        turn_on_the_anniversary(&mut game);
        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-04-18"));

        process_end_of_season(&mut game);

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2028-05-09"));
        assert_eq!(game.world_year.decided_by.as_deref(), Some("BR"));
    }

    /// Given a run on 18 April 2027 and a season abroad that ends in the leap year after it
    /// When it ends on 18 March, 31 days before the anniversary, and on 19 March, 30 days before
    /// Then only the second runs the yearly work: 29 February adds no day to the month's slack.
    #[test]
    fn a_leap_day_leaves_the_month_before_the_anniversary_as_long() {
        let game = a_manager_who_moved_to_brazil(day(2028, 3, 17));
        let due_on = |today: Day| {
            let mut game = game.clone();
            on(&mut game, today);
            season_due_at_rollover(&game, 2027)
        };

        assert_eq!(due_on(day(2028, 3, 18)), None);
        assert_eq!(due_on(day(2028, 3, 19)), Some(2027));
    }

    /// Given a season that has ended 20 days after the anniversary, and a user who plays on
    /// When 31 days have passed since the anniversary
    /// Then the year turns without waiting any longer.
    #[test]
    fn the_year_waits_a_month_for_a_season_end_and_no_longer() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 5, 8));
        play_out(&mut game.competitions[1]);
        on(&mut game, day(2028, 5, 18));
        turn_on_the_anniversary(&mut game);
        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-04-18"));

        on(&mut game, day(2028, 5, 19));
        turn_on_the_anniversary(&mut game);

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2028-05-19"));
    }

    /// Given England decided the last run and its season is long past the anniversary
    /// When a day ends
    /// Then nothing runs: the season end of a manager who stays is the only one that turns it.
    #[test]
    fn a_late_season_end_does_not_turn_the_year_in_the_day_loop_for_a_manager_who_stays() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 12, 1));
        move_to(&mut game, "eng");
        game.competitions[0] = league("ENG", 2027, ["eng", "eng-rival"], day(2028, 7, 1));
        on(&mut game, day(2028, 6, 1));

        turn_on_the_anniversary(&mut game);

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-04-18"));
    }

    /// Given the year turned on its anniversary and a manager back in England two days later
    /// When England's season ends
    /// Then it is not due again.
    #[test]
    fn coming_home_just_after_the_anniversary_does_not_turn_the_year_twice() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 12, 1));
        on(&mut game, day(2028, 4, 18));
        turn_on_the_anniversary(&mut game);
        move_to(&mut game, "eng");
        on(&mut game, day(2028, 4, 20));

        assert_eq!(season_due_at_rollover(&game, 2027), None);
    }

    /// Given a manager in Brazil when England's season ends the day before the anniversary
    /// When he is back in England the next day
    /// Then the year turns that day: England's next season end would be a year too late.
    #[test]
    fn coming_home_after_the_old_league_was_renewed_misses_no_year() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 12, 1));
        // In play at the last season end, in Brazil.
        game.world_year.last_rollover_on = Some("2028-02-23".into());
        game.competitions[0].fixtures[0].date = "2028-02-20".into();
        play_out(&mut game.competitions[0]);
        let before = attributes(&game);
        on(&mut game, day(2028, 4, 17));
        crate::end_of_season::close_finished_countries(&mut game);
        assert_eq!(game.competitions[0].season, 2028);

        move_to(&mut game, "eng");
        on(&mut game, day(2028, 4, 18));
        turn_on_the_anniversary(&mut game);

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2028-04-18"));
        assert_ne!(attributes(&game), before);
    }

    /// Given England, which decided the last run, renewed at a season end in Brazil that is not due
    /// When the manager is back in England before the anniversary
    /// Then the year turns on the anniversary all the same.
    #[test]
    fn coming_home_after_a_season_end_abroad_renewed_the_old_league_misses_no_year() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 2, 22));
        game.competitions[0] = league("ENG", 2027, ["eng", "eng-rival"], day(2028, 2, 20));
        for league in &mut game.competitions {
            play_out(league);
        }
        on(&mut game, day(2028, 2, 23));
        process_end_of_season(&mut game);
        assert_eq!(game.competitions[0].season, 2028);
        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-04-18"));

        move_to(&mut game, "eng");
        on(&mut game, day(2028, 4, 18));
        turn_on_the_anniversary(&mut game);

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2028-04-18"));
    }

    /// Given the year turned under 2027 on its anniversary, and a season labelled 2027 that ends
    ///       a year later
    /// When that season end asks
    /// Then the run is under 2028: no two share a season.
    #[test]
    fn each_yearly_run_has_a_season_label_of_its_own() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 12, 1));
        on(&mut game, day(2028, 4, 18));
        turn_on_the_anniversary(&mut game);
        assert_eq!(game.world_year.season, Some(2027));
        on(&mut game, day(2029, 4, 18));

        assert_eq!(season_due_at_rollover(&game, 2027), Some(2028));
    }

    /// Given a manager sacked in England, whose last club's league still decides
    /// When that league ends
    /// Then the yearly work is due.
    #[test]
    fn a_manager_without_a_club_turns_the_year_with_the_league_he_follows() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 12, 1));
        game.manager.career_history = vec![domain::manager::ManagerCareerEntry::open(
            "eng".into(),
            "eng".into(),
            "2026-09-01".into(),
        )];
        game.manager.fire("2028-02-01");
        on(&mut game, day(2028, 3, 1));

        assert_eq!(season_due_at_rollover(&game, 2027), Some(2027));
    }

    /// Given a game whose record was never started
    /// When days pass and a season ends
    /// Then no day turns the year and every season end does.
    #[test]
    fn a_game_without_a_record_turns_the_year_at_every_season_end() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 12, 1));
        game.world_year = WorldYear::default();
        on(&mut game, day(2028, 6, 1));

        turn_on_the_anniversary(&mut game);

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-04-18"));
        assert_eq!(season_due_at_rollover(&game, 2027), Some(2027));
    }

    /// Given England decided the last run and the manager is still there
    /// When the next run is asked for
    /// Then it is the last match of England's season, also in a career's first season.
    #[test]
    fn a_manager_who_stays_can_expect_the_yearly_work_at_the_end_of_the_season() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 2, 22));
        move_to(&mut game, "eng");
        on(&mut game, day(2027, 9, 1));
        assert_eq!(expected_yearly_run(&game), Some(day(2028, 4, 17)));

        game.last_season_rollover_on = None;
        open_world_year(&mut game);

        assert_eq!(expected_yearly_run(&game), Some(day(2028, 4, 17)));
    }

    /// Given a world exported on 20 November 2031 from a career begun on 1 July 2026, and a manager
    ///       who opens a career in England there and moves to Brazil the same day
    /// When the day ends
    /// Then nobody ages, and the yearly work is expected on 1 July 2032, twelve months after the last
    ///      1 July.
    #[test]
    fn a_move_in_a_world_exported_from_a_long_career_ages_nobody_at_once() {
        let mut game = a_manager_who_moved_to_brazil(day(2032, 12, 1));
        game.last_season_rollover_on = None;
        game.clock.start_date = day(2026, 7, 1).noon();
        on(&mut game, day(2031, 11, 20));
        move_to(&mut game, "eng");
        open_world_year(&mut game);
        move_to(&mut game, "user");
        let before = attributes(&game);

        turn_on_the_anniversary(&mut game);

        assert_eq!(attributes(&game), before);
        assert_eq!(game.last_season_rollover_on, None);
        assert_eq!(expected_yearly_run(&game), Some(day(2032, 7, 1)));
    }

    /// Given a save from before the record, of a career opened in a world exported on 20 November
    ///       2031 from one begun on 1 July 2026, and a manager who has moved to Brazil since
    /// When it is loaded and the day ends
    /// Then nobody ages, and the yearly work is expected on 1 July 2032.
    #[test]
    fn a_move_in_an_older_save_of_an_exported_world_ages_nobody_at_once() {
        let mut game = a_manager_who_moved_to_brazil(day(2032, 12, 1));
        game.last_season_rollover_on = None;
        game.world_year = WorldYear::default();
        game.clock.start_date = day(2026, 7, 1).noon();
        on(&mut game, day(2031, 11, 20));
        backfill_world_year(&mut game);
        game.world_year.decided_by = Some("ENG".into());
        let before = attributes(&game);

        turn_on_the_anniversary(&mut game);

        assert_eq!(attributes(&game), before);
        assert_eq!(expected_yearly_run(&game), Some(day(2032, 7, 1)));
    }

    /// Fifty players of 34 at `club`. Eight in a hundred of that age retire only when the year's
    /// matches are fewer than ten, so more of these retire on nine than on ten.
    fn add_veterans(game: &mut Game, club: &str) {
        game.players.extend((0..50).map(|n| {
            let mut veteran = rated_player(&format!("veteran-{n}"), club, Position::Striker, 60);
            veteran.date_of_birth = "1994-01-01".into();
            veteran
        }));
    }

    fn veterans(game: &mut Game) -> impl Iterator<Item = &mut Player> {
        let players = game.players.iter_mut();
        players.filter(|player| player.id.starts_with("veteran-"))
    }

    fn retired_veterans(game: &Game) -> usize {
        let retired = game.retired_players.iter();
        retired
            .filter(|player| player.id.starts_with("veteran-"))
            .count()
    }

    /// Given veterans in Brazil with 3 matches before the yearly run that put their review off, and
    ///       6 or 7 after it
    /// When Brazil's season ends without the yearly work and the review is held
    /// Then more retire on 9 matches in all than on 10: the 6 of the season that ends count once.
    #[test]
    fn a_put_off_review_counts_the_season_that_ends_once() {
        let retirees = |before: u32, since: u32| {
            let mut game = a_manager_who_moved_to_brazil(day(2028, 2, 22));
            add_veterans(&mut game, "bra-rival");
            for veteran in veterans(&mut game) {
                veteran.season_stints.retirement_deferred = true;
                veteran.career = vec![CareerEntry {
                    season: 2026,
                    team_id: "bra-rival".into(),
                    appearances: before,
                    ..CareerEntry::default()
                }];
                veteran.stats.appearances = since;
            }
            play_out(&mut game.competitions[1]);
            on(&mut game, day(2028, 2, 23));

            process_end_of_season(&mut game);

            assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-04-18"));
            retired_veterans(&game)
        };

        let (on_nine, on_ten) = (retirees(3, 6), retirees(3, 7));

        assert!(on_nine > on_ten, "{on_nine} on 9, {on_ten} on 10");
    }

    /// Given a season end in Brazil that did not run the yearly work, a manager back in England, and
    ///       veterans there with 3 matches before that season end and 6 or 7 after it
    /// When England's season ends and runs the yearly work
    /// Then more retire on 9 matches in all than on 10: the 6 of the season that ends count once.
    #[test]
    fn a_yearly_run_after_another_season_end_counts_the_season_that_ends_once() {
        let retirees = |before: u32, since: u32| {
            let mut game = a_manager_who_moved_to_brazil(day(2028, 2, 22));
            add_veterans(&mut game, "eng-rival");
            veterans(&mut game).for_each(|veteran| veteran.stats.appearances = before);
            play_out(&mut game.competitions[1]);
            on(&mut game, day(2028, 2, 23));
            process_end_of_season(&mut game);
            assert_eq!(retired_veterans(&game), 0);

            move_to(&mut game, "eng");
            veterans(&mut game).for_each(|veteran| veteran.stats.appearances = since);
            play_out(&mut game.competitions[0]);
            on(&mut game, day(2028, 4, 18));
            process_end_of_season(&mut game);

            assert_eq!(game.last_season_rollover_on.as_deref(), Some("2028-04-18"));
            retired_veterans(&game)
        };

        let (on_nine, on_ten) = (retirees(3, 6), retirees(3, 7));

        assert!(on_nine > on_ten, "{on_nine} on 9, {on_ten} on 10");
    }

    /// Given two leagues of no country, and a manager who moved from one to the other
    /// When the new one ends ten months after the last yearly run
    /// Then the run is not due: they are not one country.
    #[test]
    fn a_move_between_leagues_of_no_country_is_a_move() {
        let mut game = a_manager_who_moved_to_brazil(day(2028, 2, 22));
        for league in &mut game.competitions {
            league.country_id = None;
        }
        move_to(&mut game, "eng");
        game.world_year.decided_by = deciding_country(&game);
        move_to(&mut game, "user");
        on(&mut game, day(2028, 2, 23));

        assert_eq!(season_due_at_rollover(&game, 2027), None);
    }

    /// Given a manager who has moved to a league that ends ten months after the last run, and one
    ///       that ends 20 days after its anniversary
    /// When the next run is asked for
    /// Then it is the anniversary for the first and the season's last match for the second.
    #[test]
    fn a_manager_who_moved_can_expect_it_a_year_after_the_last_or_at_a_season_end_near_it() {
        for (brazil_ends, expected) in [
            (day(2028, 2, 22), day(2028, 4, 18)),
            (day(2028, 5, 8), day(2028, 5, 8)),
        ] {
            let mut game = a_manager_who_moved_to_brazil(brazil_ends);
            on(&mut game, day(2027, 9, 1));

            assert_eq!(expected_yearly_run(&game), Some(expected));
        }
    }

    // -- who leaves the game early, for a manager who moves ---------------------------------

    /// Given a December start in Brazil and a move to England before May,
    /// when the first retirement review reads two rows labelled 2026,
    /// then only the appearances since the career opened count.
    #[test]
    fn a_first_year_move_counts_only_the_live_season_for_retirement() {
        let mut game = a_first_year_in_england();
        move_to(&mut game, "user");
        game.clock.start_date = day(2026, 12, 10).noon();
        on(&mut game, day(2026, 12, 10));
        open_world_year(&mut game);
        let player = game
            .players
            .iter_mut()
            .find(|p| p.team_id.as_deref() == Some("user"))
            .unwrap();
        let id = player.id.clone();
        player.career.push(CareerEntry {
            season: 2026,
            team_id: "user".into(),
            appearances: 30,
            ..Default::default()
        });
        player.stats.appearances = 4;

        move_to(&mut game, "eng");
        play_out(&mut game.competitions[0]);
        on(&mut game, day(2027, 5, 21));
        process_end_of_season(&mut game);

        let rows = rows_since_the_last_run(&game)
            .expect("the English season ended before the anniversary");
        let player = game.players.iter().find(|p| p.id == id).unwrap();
        assert_eq!(player.career.len(), 2);
        assert_eq!(player.career[0].season_began_on, None);
        let counted: Vec<_> = player
            .career
            .iter()
            .filter(|row| rows.include(row))
            .map(|row| row.appearances)
            .collect();
        assert_eq!(counted, [4]);
        assert_eq!(
            player.career[1].season_began_on.as_deref(),
            Some("2026-12-10")
        );
    }

    /// Given a world exported in March 2033 from a career begun on 10 December 2031,
    /// when its first season ends,
    /// then the rows carry no day, because nobody knows when their figures began.
    #[test]
    fn the_first_rows_in_a_world_from_an_older_career_have_no_start_day() {
        let mut game = a_first_year_in_england();
        game.clock.start_date = day(2031, 12, 10).noon();
        on(&mut game, day(2033, 3, 1));
        open_world_year(&mut game);

        assert_eq!(game.world_year.counts_from.as_deref(), Some("2032-12-10"));
        assert_eq!(career_rows_began_on(&game, 2033), None);
    }

    /// Given a world exported in June 2027, after the first season end of a career begun on
    ///       1 July 2026,
    /// when its first season ends,
    /// then the rows carry no day: the figures began at that season end, not when the career did.
    #[test]
    fn the_first_rows_in_a_world_exported_after_a_season_end_have_no_start_day() {
        let mut game = a_first_year_in_england();
        game.clock.start_date = day(2026, 7, 1).noon();
        on(&mut game, day(2027, 6, 10));
        game.players[0].career.push(CareerEntry {
            season: 2026,
            season_began_on: Some("2026-07-01".into()),
            ..Default::default()
        });
        open_world_year(&mut game);

        assert_eq!(game.world_year.counts_from.as_deref(), Some("2026-07-01"));
        assert_eq!(career_rows_began_on(&game, 2027), None);
    }

    /// Given a world exported after a season end, where one player's row alone has a day,
    /// when he retires at the next season end,
    /// then that season end is still recorded without the day its figures began, as on its rows.
    #[test]
    fn a_retirement_does_not_give_the_first_rows_a_start_day() {
        let mut game = a_first_year_in_england();
        game.clock.start_date = day(2026, 7, 1).noon();
        on(&mut game, day(2027, 6, 10));
        game.players[0].career.push(CareerEntry {
            season: 2026,
            season_began_on: Some("2026-07-01".into()),
            ..Default::default()
        });
        open_world_year(&mut game);

        game.players[0].retired = true;
        crate::retirees::archive_retired_players(&mut game, "2028-05-20", 2027);
        note_rollover(&mut game, 2027);

        assert!(!game.retired_players.is_empty());
        assert_eq!(game.world_year.rollover_before_on, None);
    }

    /// A career opened in England on 1 August 2026, before its first yearly run. England's last match
    /// is on 20 May 2027 and Brazil's on 1 December. Every club has two of everyone, none of them old
    /// enough to retire, so no club has a place to fill but in goal.
    fn a_first_year_in_england() -> Game {
        let mut game = a_manager_who_moved_to_brazil(day(2027, 12, 1));
        game.competitions[0] = league("ENG", 2026, ["eng", "eng-rival"], day(2027, 5, 20));
        for club in CLUBS {
            for mut spare in natural_eleven(&format!("{club}-spare"), club, 60) {
                spare.date_of_birth = "2004-01-01".into();
                game.players.push(spare);
            }
        }
        game.last_season_rollover_on = None;
        game.clock.start_date = day(2026, 8, 1).noon();
        on(&mut game, day(2026, 8, 1));
        move_to(&mut game, "eng");
        open_world_year(&mut game);
        game
    }

    /// An academy midfielder of `club` no club has a use for.
    fn add_youngster(game: &mut Game, club: &str, born: &str) {
        let mut youngster = rated_player("youngster", club, Position::Midfielder, 40);
        youngster.potential = 50;
        youngster.date_of_birth = born.into();
        youngster.squad_role = SquadRole::Youth;
        game.players.push(youngster);
    }

    /// A midfielder of 26 rated 60 who lost his club on `free_since`, in a market that can spare him.
    fn add_free_agent(game: &mut Game, free_since: &str) {
        let mut agent = rated_player("agent", "eng", Position::Midfielder, 60);
        agent.team_id = None;
        agent.potential = 60;
        agent.date_of_birth = "2000-01-01".into();
        agent.note_without_a_club(free_since);
        game.players.push(agent);
        crate::squad_planning::test_fixtures::fill_the_market(game);
    }

    /// Ends each day from `from` to `to` as the day loop does: the letters, the countries that have
    /// finished, and the anniversary.
    fn end_the_days(game: &mut Game, from: Day, to: Day) {
        let mut today = from;
        while today <= to {
            on(game, today);
            crate::last_academy_season::announce_last_seasons(game);
            crate::end_of_season::close_finished_countries(game);
            turn_on_the_anniversary(game);
            today = today.add_days(1);
        }
    }

    /// The manager takes the Brazilian club on 1 March 2027, and England finishes without the yearly
    /// work. The day is then 31 July, the last before twelve months of the career are over.
    fn move_to_brazil_in_the_first_year(game: &mut Game) {
        move_to(game, "user");
        end_the_days(game, day(2027, 3, 1), day(2027, 5, 19));
        play_out(&mut game.competitions[0]);
        end_the_days(game, day(2027, 5, 20), day(2027, 7, 31));
        assert_eq!(game.competitions[0].season, 2027, "England has closed");
        assert_eq!(game.last_season_rollover_on, None);
    }

    fn is_in_the_game(game: &Game, id: &str) -> bool {
        game.players.iter().any(|player| player.id == id)
    }

    fn times_retired(game: &Game, id: &str) -> usize {
        let retired = game.retired_players.iter();
        retired.filter(|player| player.id == id).count()
    }

    /// The days the letters about the youngster's last academy season came.
    fn last_season_letters(game: &Game) -> Vec<&str> {
        game.messages
            .iter()
            .filter(|message| message.id.starts_with("last_academy_season_youngster_"))
            .map(|message| message.date.as_str())
            .collect()
    }

    /// Given a manager who moves from England to Brazil in the first year, to a club with an academy
    ///       player who turns 21 on 1 June 2027, after England's season end
    /// When the days go by to the end of the career's twelve months on 1 August
    /// Then the letter comes 90 days before that day, and he leaves on it and not sooner.
    #[test]
    fn after_a_first_year_move_the_letter_comes_90_days_before_a_youngster_leaves() {
        let mut game = a_first_year_in_england();
        add_youngster(&mut game, "user", "2006-06-01");

        move_to_brazil_in_the_first_year(&mut game);
        assert_eq!(last_season_letters(&game), ["2027-05-03"]);
        assert!(is_in_the_game(&game, "youngster"));
        end_the_days(&mut game, day(2027, 8, 1), day(2027, 8, 1));

        assert!(!is_in_the_game(&game, "youngster"));
        assert_eq!(last_season_letters(&game), ["2027-05-03"]);
    }

    /// Given an academy player of 21 at an English club, whose manager had the letter about him in
    ///       February and moved to Brazil in March
    /// When England's season ends in May, and the career's twelve months on 1 August
    /// Then the first leaves him in the academy, and he leaves the game once, on the second.
    #[test]
    fn a_youngster_left_behind_in_england_is_judged_once_and_not_at_its_season_end() {
        let mut game = a_first_year_in_england();
        add_youngster(&mut game, "eng", "2006-01-10");
        end_the_days(&mut game, day(2027, 2, 18), day(2027, 2, 28));
        assert_eq!(last_season_letters(&game), ["2027-02-19"]);

        move_to_brazil_in_the_first_year(&mut game);
        assert!(is_in_the_game(&game, "youngster"));
        end_the_days(&mut game, day(2027, 8, 1), day(2027, 8, 2));

        assert!(!is_in_the_game(&game, "youngster"));
        assert_eq!(times_retired(&game, "youngster"), 1);
    }

    /// Given a manager back in England after a year in Brazil, with an academy player who turns 21 in
    ///       April 2028
    /// When England's season ends in May 2028 without the yearly work, and the work comes on 1 August
    /// Then the letter comes 90 days before 1 August, and he leaves on that day.
    #[test]
    fn a_manager_who_comes_home_has_the_letter_before_the_anniversary() {
        let mut game = a_first_year_in_england();
        add_youngster(&mut game, "eng", "2007-04-15");
        move_to_brazil_in_the_first_year(&mut game);
        end_the_days(&mut game, day(2027, 8, 1), day(2027, 8, 1));
        assert!(is_in_the_game(&game, "youngster"), "he is 20");

        move_to(&mut game, "eng");
        game.competitions[0] = league("ENG", 2027, ["eng", "eng-rival"], day(2028, 5, 20));
        game.competitions[1] = league("BR", 2028, ["user", "bra-rival"], day(2028, 12, 1));
        end_the_days(&mut game, day(2028, 4, 1), day(2028, 5, 19));
        play_out(&mut game.competitions[0]);
        on(&mut game, day(2028, 5, 21));
        process_end_of_season(&mut game);
        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-08-01"));
        assert!(is_in_the_game(&game, "youngster"));

        game.competitions[0] = league("ENG", 2028, ["eng", "eng-rival"], day(2029, 5, 20));
        end_the_days(&mut game, day(2028, 5, 22), day(2028, 7, 31));
        assert!(is_in_the_game(&game, "youngster"));
        end_the_days(&mut game, day(2028, 8, 1), day(2028, 8, 1));

        assert!(!is_in_the_game(&game, "youngster"));
        assert_eq!(last_season_letters(&game), ["2028-05-03"]);
    }

    /// Given a free agent without a club since 30 June 2025, in his second season, and a manager who
    ///       moves from England to Brazil in March 2027
    /// When England's season ends in May, and the career's twelve months on 1 August
    /// Then he is still there after the first and retires once, on the second.
    #[test]
    fn a_free_agent_in_his_second_season_retires_on_the_anniversary_after_a_move() {
        let mut game = a_first_year_in_england();
        add_free_agent(&mut game, "2025-06-30");

        move_to_brazil_in_the_first_year(&mut game);
        assert!(is_in_the_game(&game, "agent"));
        end_the_days(&mut game, day(2027, 8, 1), day(2027, 8, 2));

        assert!(!is_in_the_game(&game, "agent"));
        assert_eq!(times_retired(&game, "agent"), 1);
    }

    /// Given a free agent without a club since 30 June 2026, and the same move
    /// When the yearly work runs on 1 August 2027, and again on 1 August 2028
    /// Then he has had one season at the first and stays, and two at the second and retires.
    #[test]
    fn a_free_agent_in_his_first_season_keeps_his_second_after_a_move() {
        let mut game = a_first_year_in_england();
        add_free_agent(&mut game, "2026-06-30");
        move_to_brazil_in_the_first_year(&mut game);

        end_the_days(&mut game, day(2027, 8, 1), day(2027, 8, 1));
        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-08-01"));
        assert!(is_in_the_game(&game, "agent"));

        game.competitions[1] = league("BR", 2028, ["user", "bra-rival"], day(2028, 12, 1));
        end_the_days(&mut game, day(2028, 7, 31), day(2028, 7, 31));
        assert!(is_in_the_game(&game, "agent"));
        end_the_days(&mut game, day(2028, 8, 1), day(2028, 8, 1));

        assert!(!is_in_the_game(&game, "agent"));
    }
}
