//! What each rollover does to the whole world, and what it finds unfinished (#1802).
//!
//! Track repeated development, missed openers and the day of each yearly run.
//! A move can put that run on its anniversary between two season ends.
//!
//! Measurement only.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use chrono::{Months, NaiveDate};
use domain::age::age_on_or_unknown;
use domain::date::Day;
use domain::league::{FixtureStatus, League};
use domain::player::{PlayerAttributes, SquadRole};
use ofm_core::end_of_season::{
    EndOfSeasonSummary, closing_at_rollover, is_regenerated_at_rollover, next_edition_opens_on,
    season_tables,
};
use ofm_core::game::Game;
use ofm_core::world::ladder::domestic_tables_by_country;
use ofm_core::world_cup::{
    is_world_cup_competition, is_world_cup_playoff, is_world_cup_qualifying,
};

use crate::driver::SeasonObserver;

/// How far from the anniversary of the last run the next may fall. A season's end moves by days from
/// one year to the next, and one within a month of the anniversary runs the work instead of it.
const SLACK_DAYS: i64 = 30;

/// No anniversary comes sooner after the last run than this.
const YEAR_DAYS: i64 = 365;

/// The break the game leaves between two editions. A country at rest for longer is standing idle.
const REST_DAYS: i64 = 28;

/// Players retire from this age (`FIRST_RETIREMENT_AGE` in `ofm_core::aging`, which is private).
const FIRST_AGE_REPORTED: i32 = 33;

/// A competition the rollover leaves as it is: its edition, or its country's season, has not ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldCompetition {
    pub id: String,
    pub season: u32,
    pub played: usize,
    pub fixtures: usize,
}

/// A country whose league tables have all ended, and how long it had waited for this rollover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdleCountry {
    pub country: String,
    pub ended_on: NaiveDate,
    pub days: i64,
}

/// The players of one age: how many there were before the rollover, and how many it retired.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AgeRetirements {
    pub retired: usize,
    pub players: usize,
}

/// One day on which the yearly work was done, by the game's own record of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YearlyRun {
    pub on: NaiveDate,
    pub days_since_last: Option<i64>,
    pub at_a_rollover: bool,
    /// `None` when nobody looked at the world the evening before, as less than a year after the
    /// last run. What it did is then missing from the early counts of later runs too.
    pub work: Option<YearlyWork>,
}

/// The yearly work seen between two looks at the world. On a day of its own the day's training is
/// in it too, so a few more players have changed than developed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct YearlyWork {
    /// Players in the game on both sides.
    pub players: usize,
    /// Those whose attributes changed. One who develops without a change is not told apart, so
    /// this and `developed_early` are lower bounds.
    pub developed: usize,
    /// Those of them changed by an earlier run less than a year before.
    pub developed_early: usize,
    /// Clubs that took at least one new youngster.
    pub intakes: usize,
    /// Those of them that had taken one less than a year before.
    pub intakes_early: usize,
    /// By age, from the first at which players retire.
    pub retirements: BTreeMap<i32, AgeRetirements>,
}

impl fmt::Display for YearlyWork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "players={} developed={} developed_early={} intakes={} intakes_early={} retired_of={}",
            self.players,
            self.developed,
            self.developed_early,
            self.intakes,
            self.intakes_early,
            listed(
                self.retirements
                    .iter()
                    .map(|(age, of_age)| format!("{age}:{}/{}", of_age.retired, of_age.players))
            ),
        )
    }
}

impl fmt::Display for YearlyRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let since = self
            .days_since_last
            .map_or("-".to_string(), |days| days.to_string());
        let work = self
            .work
            .as_ref()
            .map_or("work=unknown".to_string(), |work| work.to_string());
        write!(
            f,
            "on={} days_since_last={since} at_a_rollover={} {work}",
            self.on, self.at_a_rollover
        )
    }
}

/// One rollover, and what it did to the world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rollover {
    pub on: NaiveDate,
    pub days_since_last: Option<i64>,
    /// The tables whose end decided it.
    pub deciding: Vec<String>,
    pub held: Vec<HeldCompetition>,
    pub idle: Vec<IdleCountry>,
    pub clubs: usize,
    pub work: YearlyWork,
}

fn listed(items: impl Iterator<Item = String>) -> String {
    format!("[{}]", items.collect::<Vec<_>>().join(" "))
}

impl fmt::Display for Rollover {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let since = self
            .days_since_last
            .map_or("-".to_string(), |days| days.to_string());
        write!(
            f,
            "on={} days_since_last={since} deciding={} clubs={} {} idle={} held={} {}",
            self.on,
            listed(self.deciding.iter().cloned()),
            self.clubs,
            self.work,
            listed(
                self.idle
                    .iter()
                    .map(|idle| format!("{}:{}:{}d", idle.country, idle.ended_on, idle.days))
            ),
            self.held.len(),
            listed(self.held.iter().map(|held| format!(
                "{}:{}:{}/{}",
                held.id, held.season, held.played, held.fixtures
            ))),
        )
    }
}

/// A World Cup's first and last match so far on the calendar, and how many are played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldCupDates {
    pub first: String,
    pub last: String,
    pub played: usize,
    pub fixtures: usize,
}

/// Each player's attributes and age, by id.
type Players = HashMap<String, (PlayerAttributes, i32)>;

struct BeforeRollover {
    deciding: Vec<String>,
    held: Vec<HeldCompetition>,
    idle: Vec<IdleCountry>,
    players: Players,
}

fn players_now(game: &Game) -> Players {
    let today = game.clock.current_date.date_naive();
    game.players
        .iter()
        .map(|player| {
            let age = age_on_or_unknown(today, &player.date_of_birth);
            (player.id.clone(), (player.attributes.clone(), age))
        })
        .collect()
}

fn last_run(game: &Game) -> Option<NaiveDate> {
    let day = game.last_season_rollover_on.as_deref()?;
    NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()
}

/// Every rollover and every yearly run in order, and every World Cup by its year.
#[derive(Default)]
pub struct WorldYearLog {
    before: Option<BeforeRollover>,
    /// The players at the end of yesterday, from a year after the last run on: copying them every
    /// day of a career would take longer than playing it.
    before_the_day: Option<Players>,
    developed_on: HashMap<String, NaiveDate>,
    intake_on: HashMap<String, NaiveDate>,
    pub rollovers: Vec<Rollover>,
    pub yearly_runs: Vec<YearlyRun>,
    /// Each country that stood idle past the day its next season should have opened, once a stand.
    pub missed_openers: BTreeSet<String>,
    pub world_cups: BTreeMap<u32, WorldCupDates>,
}

fn played(competition: &League) -> usize {
    competition
        .fixtures
        .iter()
        .filter(|fixture| fixture.status == FixtureStatus::Completed)
        .count()
}

fn held_competitions(game: &Game) -> Vec<HeldCompetition> {
    let closing = closing_at_rollover(game);
    game.competitions
        .iter()
        .filter(|competition| !closing.contains(&competition.id))
        .map(|competition| HeldCompetition {
            id: competition.id.clone(),
            season: competition.season,
            played: played(competition),
            fixtures: competition.fixtures.len(),
        })
        .collect()
}

fn last_league_match(table: &League) -> Option<NaiveDate> {
    table
        .fixtures
        .iter()
        .filter(|fixture| fixture.counts_for_league_standings())
        .filter_map(|fixture| NaiveDate::parse_from_str(&fixture.date, "%Y-%m-%d").ok())
        .max()
}

/// A country counts by all its tables together: a second division still in play, or the other half
/// of a split season, means it is not standing idle.
fn idle_countries(game: &Game, today: NaiveDate) -> Vec<IdleCountry> {
    domestic_tables_by_country(game)
        .into_iter()
        .filter(|(_, tables)| tables.iter().all(|table| is_regenerated_at_rollover(table)))
        .filter_map(|(country, tables)| {
            let ended_on = tables
                .iter()
                .filter_map(|table| last_league_match(table))
                .max()?;
            let days = (today - ended_on).num_days();
            (days > REST_DAYS).then(|| IdleCountry {
                country: country.to_string(),
                ended_on,
                days,
            })
        })
        .collect()
}

/// Notes the yearly work done for `id` today, and says whether it had been done within the year.
fn repeated_within_a_year(
    last_done: &mut HashMap<String, NaiveDate>,
    id: &str,
    today: NaiveDate,
) -> bool {
    last_done
        .insert(id.to_string(), today)
        .is_some_and(|previous| days_past_the_anniversary(previous, today) < -SLACK_DAYS)
}

/// How many days after the anniversary of `last` the day `on` is, by the calendar: a leap year's
/// 366th day moves neither. Below nought before it.
fn days_past_the_anniversary(last: NaiveDate, on: NaiveDate) -> i64 {
    let anniversary = last.checked_add_months(Months::new(12));
    (on - anniversary.expect("a year later is a date")).num_days()
}

/// The countries whose leagues have all ended and whose next opening day had gone by before
/// `today`. Only the country the manager follows waits for the screen.
fn countries_past_their_opener(game: &Game, today: Day) -> Vec<String> {
    let deciding = season_tables(game)
        .first()
        .and_then(|table| table.country_id.as_deref());
    if deciding.is_none() {
        return Vec::new();
    }
    domestic_tables_by_country(game)
        .into_iter()
        .filter(|(country, _)| deciding != Some(*country))
        .filter(|(_, tables)| tables.iter().all(|table| is_regenerated_at_rollover(table)))
        .filter_map(|(country, tables)| {
            let ended_on = tables
                .iter()
                .filter_map(|table| last_league_match(table))
                .max()?;
            let opens_on = tables
                .iter()
                .map(|table| next_edition_opens_on(table, &game.clock, ended_on.into()))
                .min()?;
            (opens_on < today).then(|| {
                let opens_on = opens_on.to_iso();
                format!("{country} ended on {ended_on} and did not open on {opens_on}")
            })
        })
        .collect()
}

impl WorldYearLog {
    /// The stretches between `opened_on` and `now` in which the yearly work was not done once a
    /// year, the time before the first run and since the last one included. Only the first run may
    /// come early: a career can open in the middle of a season.
    pub fn years_not_turned_once(&self, opened_on: NaiveDate, now: NaiveDate) -> Vec<String> {
        let mut broken = Vec::new();
        let mut last = opened_on;
        for (runs_before, run) in self.yearly_runs.iter().enumerate() {
            let days = days_past_the_anniversary(last, run.on);
            let is_early = runs_before > 0 && days < -SLACK_DAYS;
            if is_early || days > SLACK_DAYS {
                broken.push(format!(
                    "from {last} to {}, {days} days past the anniversary",
                    run.on
                ));
            }
            last = run.on;
        }
        let days = days_past_the_anniversary(last, now);
        if days > SLACK_DAYS {
            broken.push(format!(
                "no run since {last}, {days} days past the anniversary"
            ));
        }
        broken
    }

    fn note_world_cups(&mut self, game: &Game) {
        for cup in game.competitions.iter().filter(|competition| {
            is_world_cup_competition(competition)
                && !is_world_cup_qualifying(competition)
                && !is_world_cup_playoff(competition)
        }) {
            let dates = || cup.fixtures.iter().map(|fixture| fixture.date.as_str());
            if let (Some(first), Some(last)) = (dates().min(), dates().max()) {
                let dates = WorldCupDates {
                    first: first.to_string(),
                    last: last.to_string(),
                    played: played(cup),
                    fixtures: cup.fixtures.len(),
                };
                self.world_cups.insert(cup.season, dates);
            }
        }
    }

    fn work_since(&mut self, before: &Players, game: &Game, today: NaiveDate) -> YearlyWork {
        let (players, developed, developed_early) = self.count_development(before, game, today);
        let (intakes, intakes_early) = self.count_intakes(before, game, today);
        YearlyWork {
            players,
            developed,
            developed_early,
            intakes,
            intakes_early,
            retirements: retirements_by_age(before, game),
        }
    }

    /// The game's record of the last run, when it is not the last one noted.
    fn run_to_note(&self, game: &Game) -> Option<NaiveDate> {
        let noted = self.yearly_runs.last().map(|run| run.on);
        last_run(game).filter(|on| noted != Some(*on))
    }

    /// Notes a run if the game's record of the last one has moved on.
    fn note_yearly_run(&mut self, game: &Game, at_a_rollover: bool, work: Option<YearlyWork>) {
        if let Some(on) = self.run_to_note(game) {
            let previous = self.yearly_runs.last().map(|run| run.on);
            self.yearly_runs.push(YearlyRun {
                on,
                days_since_last: previous.map(|previous| (on - previous).num_days()),
                at_a_rollover,
                work,
            });
        }
    }

    /// Notes a run on a day of its own, with what it did when the players of the evening before are
    /// known.
    fn watch_for_an_anniversary(&mut self, game: &Game) {
        let before = self.before_the_day.take();
        if let Some(on) = self.run_to_note(game) {
            let work = before.map(|before| self.work_since(&before, game, on));
            self.note_yearly_run(game, false, work);
        }
        // The clock is on the next day by now, so this is how far apart a run then would be.
        let since = last_run(game).unwrap_or_else(|| game.clock.start_date.date_naive());
        let next = game.clock.current_date.date_naive();
        if (next - since).num_days() >= YEAR_DAYS {
            self.before_the_day = Some(players_now(game));
        }
    }

    /// The players on both sides, those changed, and those changed too soon.
    fn count_development(
        &mut self,
        before: &Players,
        game: &Game,
        today: NaiveDate,
    ) -> (usize, usize, usize) {
        let (mut players, mut developed, mut early) = (0, 0, 0);
        for player in &game.players {
            let Some((attributes, _)) = before.get(&player.id) else {
                continue;
            };
            players += 1;
            if *attributes != player.attributes {
                developed += 1;
                early += usize::from(repeated_within_a_year(
                    &mut self.developed_on,
                    &player.id,
                    today,
                ));
            }
        }
        (players, developed, early)
    }

    /// The clubs with a new youngster, and those that had one too soon before.
    fn count_intakes(&mut self, before: &Players, game: &Game, today: NaiveDate) -> (usize, usize) {
        let clubs: HashSet<&str> = game
            .players
            .iter()
            .filter(|player| player.squad_role == SquadRole::Youth)
            .filter(|player| !before.contains_key(&player.id))
            .filter_map(|player| player.contract_club_id())
            .collect();
        let early = clubs
            .iter()
            .filter(|club| repeated_within_a_year(&mut self.intake_on, club, today))
            .count();
        (clubs.len(), early)
    }
}

fn retirements_by_age(before: &Players, game: &Game) -> BTreeMap<i32, AgeRetirements> {
    let mut by_age: BTreeMap<i32, AgeRetirements> = BTreeMap::new();
    for (_, age) in before.values() {
        if *age >= FIRST_AGE_REPORTED {
            by_age.entry(*age).or_default().players += 1;
        }
    }
    for retired in &game.retired_players {
        if let Some((_, age)) = before.get(&retired.id)
            && let Some(of_age) = by_age.get_mut(age)
        {
            of_age.retired += 1;
        }
    }
    by_age
}

impl SeasonObserver for WorldYearLog {
    fn on_day_end(&mut self, game: &Game, _season: u32, _day: u32) {
        self.note_world_cups(game);
        self.watch_for_an_anniversary(game);
        let missed = countries_past_their_opener(game, game.clock.today());
        self.missed_openers.extend(missed);
    }

    fn on_before_rollover(&mut self, game: &Game, _season: u32) {
        let today = game.clock.current_date.date_naive();
        self.before = Some(BeforeRollover {
            deciding: season_tables(game)
                .into_iter()
                .map(|table| table.id.clone())
                .collect(),
            held: held_competitions(game),
            idle: idle_countries(game, today),
            players: players_now(game),
        });
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, _season: u32) {
        self.note_world_cups(game);
        let Some(before) = self.before.take() else {
            return;
        };
        let today = game.clock.current_date.date_naive();
        let work = self.work_since(&before.players, game, today);
        self.before_the_day = None;
        self.note_yearly_run(game, true, Some(work.clone()));
        let days_since_last = self
            .rollovers
            .last()
            .map(|previous| (today - previous.on).num_days());
        self.rollovers.push(Rollover {
            on: today,
            days_since_last,
            deciding: before.deciding,
            held: before.held,
            idle: before.idle,
            clubs: game.teams.len(),
            work,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::league::{CompetitionScope, CompetitionType, Fixture};
    use domain::manager::Manager;
    use domain::player::{Player, Position};
    use domain::retired_player::RetiredPlayer;
    use ofm_core::clock::GameClock;

    /// The day every world of these tests opens on, and the first rollover's.
    const TODAY: &str = "2027-04-18";

    fn game_with(players: Vec<Player>, competitions: Vec<League>) -> Game {
        let manager = Manager::new(
            "manager".to_string(),
            "First".to_string(),
            "Last".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        let clock = GameClock::new(format!("{TODAY}T00:00:00Z").parse().expect("a date"));
        let mut game = Game::new(clock, manager, vec![], players, vec![], vec![]);
        game.competitions = competitions;
        game
    }

    fn player(id: &str, born: &str) -> Player {
        Player::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            born.to_string(),
            "England".to_string(),
            Position::Midfielder,
            PlayerAttributes {
                pace: 50,
                stamina: 50,
                strength: 50,
                agility: 50,
                passing: 50,
                shooting: 50,
                tackling: 50,
                dribbling: 50,
                defending: 50,
                positioning: 50,
                vision: 50,
                decisions: 50,
                composure: 50,
                aggression: 50,
                teamwork: 50,
                leadership: 50,
                handling: 50,
                reflexes: 50,
                aerial: 50,
            },
        )
    }

    fn youngster(id: &str, club: &str) -> Player {
        let mut youngster = player(id, "2010-01-01");
        youngster.squad_role = SquadRole::Youth;
        youngster.team_id = Some(club.to_string());
        youngster
    }

    /// A league of `country` with one match on each of `days`, played up to and including today.
    fn table(id: &str, country: &str, days: &[&str]) -> League {
        let clubs = [format!("{id}-home"), format!("{id}-away")];
        let mut league = League::new(id.to_string(), id.to_string(), 2026, &clubs);
        league.country_id = Some(country.to_string());
        league.fixtures = days
            .iter()
            .map(|day| Fixture {
                id: format!("{id}-{day}"),
                date: (*day).to_string(),
                status: if *day <= TODAY {
                    FixtureStatus::Completed
                } else {
                    FixtureStatus::Scheduled
                },
                ..Fixture::default()
            })
            .collect();
        league
    }

    /// Has `log` see a rollover in which `yearly_work` is all that happens.
    fn roll_over(
        log: &mut WorldYearLog,
        game: &mut Game,
        yearly_work: impl FnOnce(&mut Game),
    ) -> Rollover {
        log.on_before_rollover(game, 1);
        yearly_work(game);
        log.on_season_end(game, &EndOfSeasonSummary::default(), 1);
        log.rollovers
            .last()
            .expect("the rollover is logged")
            .clone()
    }

    /// The players and the clubs counted as early at a second rollover `days` after the first.
    fn early_after(days: i64) -> (usize, usize) {
        let mut game = game_with(vec![player("grows", "2005-01-01")], vec![]);
        let mut log = WorldYearLog::default();
        roll_over(&mut log, &mut game, |game| {
            game.players[0].attributes.passing += 1;
            game.players.push(youngster("first", "club"));
        });
        game.clock.advance_days(days);

        let second = roll_over(&mut log, &mut game, |game| {
            game.players[0].attributes.passing += 1;
            game.players.push(youngster("second", "club"));
        });

        assert_eq!(second.days_since_last, Some(days));
        (second.work.developed_early, second.work.intakes_early)
    }

    /// Given a rollover that did the yearly work, and one ten months later that did not
    /// When the work is done on a day of its own a year after the first
    /// Then the log has two runs, the second 365 days after the first and with what it changed
    #[test]
    fn a_yearly_run_on_a_day_of_its_own_is_logged() {
        let mut game = game_with(vec![player("grows", "2005-01-01")], vec![]);
        let mut log = WorldYearLog::default();
        roll_over(&mut log, &mut game, |game| {
            game.last_season_rollover_on = Some(TODAY.to_string());
            game.players[0].attributes.passing += 1;
        });
        game.clock.advance_days(304);
        roll_over(&mut log, &mut game, |_| {});
        // The evening before: the clock already shows the day the work is done on.
        game.clock.advance_days(61);
        log.on_day_end(&game, 2, 61);

        game.players[0].attributes.passing += 1;
        game.last_season_rollover_on = Some("2028-04-17".to_string());
        game.clock.advance_days(1);
        log.on_day_end(&game, 2, 62);
        log.on_day_end(&game, 2, 63);

        let [first, second] = log.yearly_runs.as_slice() else {
            panic!("{:?}", log.yearly_runs);
        };
        assert!(first.at_a_rollover && !second.at_a_rollover);
        assert_eq!(second.days_since_last, Some(365));
        let work = second.work.as_ref().expect("the evening before was seen");
        assert_eq!((work.developed, work.developed_early), (1, 0));
    }

    /// Given a rollover that did the yearly work on 18 April 2027
    /// When the work is done again on 18 February 2028, a day of its own, and at a rollover on
    ///      18 April 2028
    /// Then all three runs are logged, the one in between with its work unknown, and neither
    ///      stretch between them passes for a year.
    #[test]
    fn a_yearly_run_ten_months_after_another_is_found_when_a_rollover_follows_it() {
        let date = |day: &str| -> NaiveDate { day.parse().expect("a date") };
        let mut game = game_with(vec![], vec![]);
        let mut log = WorldYearLog::default();
        roll_over(&mut log, &mut game, |game| {
            game.last_season_rollover_on = Some(TODAY.to_string());
        });
        // The evening before: the clock already shows the day the work is done on.
        game.clock.advance_days(306);
        assert_eq!(game.clock.today().to_iso(), "2028-02-18");
        log.on_day_end(&game, 2, 306);

        game.last_season_rollover_on = Some("2028-02-18".to_string());
        game.clock.advance_days(1);
        log.on_day_end(&game, 2, 307);
        game.clock.advance_days(59);
        roll_over(&mut log, &mut game, |game| {
            game.last_season_rollover_on = Some("2028-04-18".to_string());
        });

        let known: Vec<bool> = log
            .yearly_runs
            .iter()
            .map(|run| run.work.is_some())
            .collect();
        assert_eq!(known, [true, false, true]);
        assert_eq!(
            log.years_not_turned_once(date("2026-07-01"), date("2028-06-01")),
            [
                "from 2027-04-18 to 2028-02-18, -60 days past the anniversary",
                "from 2028-02-18 to 2028-04-18, -306 days past the anniversary",
            ]
        );
    }

    /// A log of yearly runs on each of `days`.
    fn runs_on(days: &[&str]) -> WorldYearLog {
        let date = |day: &str| -> NaiveDate { day.parse().expect("a date") };
        WorldYearLog {
            yearly_runs: days
                .iter()
                .map(|day| YearlyRun {
                    on: date(day),
                    days_since_last: None,
                    at_a_rollover: true,
                    work: None,
                })
                .collect(),
            ..WorldYearLog::default()
        }
    }

    /// Given a career from July 2026 to June 2029
    /// When its yearly runs are held to one a year
    /// Then a run each spring passes, and a first or last run that is missing, or one ten months
    ///      after another, does not.
    #[test]
    fn a_year_without_its_run_is_found_at_either_end_of_a_career() {
        let day = |year, month| NaiveDate::from_ymd_opt(year, month, 1).expect("a date");
        let stretches = |days: &[&str]| {
            runs_on(days)
                .years_not_turned_once(day(2026, 7), day(2029, 6))
                .len()
        };

        assert_eq!(stretches(&["2027-04-18", "2028-04-18", "2029-04-18"]), 0);
        assert_eq!(stretches(&["2028-04-18", "2029-04-18"]), 1, "no first run");
        assert_eq!(stretches(&["2027-04-18", "2028-04-18"]), 1, "no last run");
        assert_eq!(
            stretches(&["2027-04-18", "2028-02-18", "2029-02-18"]),
            1,
            "a run ten months after another"
        );
        assert_eq!(stretches(&[]), 1, "no run at all");
    }

    /// Given a yearly run on 18 April 2027, and a leap year after it
    /// When the next run comes 31 or 30 days before its anniversary, or 30 or 31 after it, or the
    ///      career ends without one 30 or 31 days after it
    /// Then the 30 days pass and the 31 do not: 29 February is no day of the slack.
    #[test]
    fn a_leap_day_does_not_change_how_far_from_its_anniversary_a_run_may_be() {
        let date = |day: &str| -> NaiveDate { day.parse().expect("a date") };
        let broken = |days: &[&str], now: &str| {
            runs_on(days)
                .years_not_turned_once(date("2026-07-01"), date(now))
                .len()
        };
        let next_run_on = |day| broken(&["2027-04-18", day], "2028-06-01");

        assert_eq!(
            (next_run_on("2028-03-18"), next_run_on("2028-03-19")),
            (1, 0)
        );
        assert_eq!(
            (next_run_on("2028-05-18"), next_run_on("2028-05-19")),
            (0, 1)
        );
        assert_eq!(broken(&["2027-04-18"], "2028-05-18"), 0);
        assert_eq!(broken(&["2027-04-18"], "2028-05-19"), 1);
    }

    /// Given a manager in England on 18 April, Brazil's league, which ended in November and opens in
    ///       January, and Portugal's, which ended in March and opens in August
    /// When the last yearly run was decided by Brazil, and when it was decided by England
    /// Then Brazil alone has missed its start in both careers.
    #[test]
    fn a_country_idle_past_its_opening_day_is_found_even_when_the_manager_stays() {
        let mut brazil = table("bra", "BR", &["2026-04-01", "2026-11-30"]);
        (brazil.season_start_month, brazil.season_start_day) = (1, 28);
        // A manager without a club waits for the league that ranks first.
        brazil.priority = 1;
        let mut game = game_with(
            vec![],
            vec![
                table("eng", "ENG", &["2026-08-15", "2027-05-23"]),
                brazil,
                table("por", "PT", &["2026-08-15", "2027-03-28"]),
            ],
        );
        let mut missed_after_a_run_in = |country: &str| {
            game.world_year.decided_by = Some(country.to_string());
            let mut log = WorldYearLog::default();
            log.on_day_end(&game, 1, 1);
            log.missed_openers.into_iter().collect::<Vec<_>>()
        };

        assert_eq!(
            missed_after_a_run_in("BR"),
            ["BR ended on 2026-11-30 and did not open on 2027-01-28"]
        );
        assert_eq!(
            missed_after_a_run_in("ENG"),
            ["BR ended on 2026-11-30 and did not open on 2027-01-28"]
        );
    }

    /// Given a manager in England, and Portugal's 2026 season, which opened on 1 August and ran past
    ///       its next opening day to 15 August 2027
    /// When four weeks have gone by since, and then one day more
    /// Then Portugal has missed its start on the second day only, and not a year later.
    #[test]
    fn a_season_that_ran_past_its_next_opening_day_is_late_after_the_break() {
        let england = table("eng", "ENG", &["2027-08-14", "2028-05-21"]);
        let mut portugal = table("por", "PT", &["2026-08-01", "2027-08-15"]);
        (portugal.season_start_month, portugal.season_start_day) = (8, 1);
        for fixture in &mut portugal.fixtures {
            fixture.status = FixtureStatus::Completed;
        }
        let mut game = game_with(vec![], vec![england, portugal]);
        let mut log = WorldYearLog::default();

        game.clock.advance_days(147);
        assert_eq!(game.clock.today().to_iso(), "2027-09-12");
        log.on_day_end(&game, 1, 147);
        assert!(log.missed_openers.is_empty(), "{:?}", log.missed_openers);
        game.clock.advance_days(1);
        log.on_day_end(&game, 1, 148);

        assert_eq!(
            log.missed_openers.into_iter().collect::<Vec<_>>(),
            ["PT ended on 2027-08-15 and did not open on 2027-09-12"]
        );
    }

    /// Given two players
    /// When a rollover changes the attributes of one
    /// Then one of the two has developed
    #[test]
    fn a_player_whose_attributes_change_at_the_rollover_has_developed() {
        let players = vec![player("grows", "2005-01-01"), player("same", "2000-01-01")];
        let mut game = game_with(players, vec![]);
        let mut log = WorldYearLog::default();

        let rollover = roll_over(&mut log, &mut game, |game| {
            game.players[0].attributes.passing += 1;
        });

        assert_eq!((rollover.work.players, rollover.work.developed), (2, 1));
    }

    /// Given a player who develops and a club that takes a youngster at a rollover
    /// When the same happens at another rollover ten months later
    /// Then both are counted as done twice within a year
    #[test]
    fn yearly_work_done_again_after_ten_months_is_counted_as_early() {
        assert_eq!(early_after(304), (1, 1));
    }

    /// Given a player who develops and a club that takes a youngster at a rollover
    /// When the same happens a year later less a day, the last match having moved
    /// Then neither is counted as done twice within a year
    #[test]
    fn yearly_work_done_again_the_next_season_is_not_early() {
        assert_eq!(early_after(364), (0, 0));
    }

    /// Given a club with a youngster in its academy
    /// When a rollover brings it a new senior, and another club two new youngsters
    /// Then one club has taken an intake
    #[test]
    fn only_a_club_with_a_new_youngster_has_taken_an_intake() {
        let mut game = game_with(vec![youngster("there", "a")], vec![]);
        let mut log = WorldYearLog::default();

        let rollover = roll_over(&mut log, &mut game, |game| {
            let mut senior = player("signing", "2000-01-01");
            senior.team_id = Some("a".to_string());
            game.players.push(senior);
            game.players.push(youngster("one", "b"));
            game.players.push(youngster("two", "b"));
        });

        assert_eq!(rollover.work.intakes, 1);
    }

    /// Given two players of 34 and one of 25, and one who retired years ago
    /// When a rollover retires one of the 34-year-olds
    /// Then one in two of that age retired, and no other age is listed
    #[test]
    fn retirements_are_counted_against_the_players_of_that_age() {
        let players = vec![
            player("retires", "1993-01-01"),
            player("goes-on", "1993-01-02"),
            player("young", "2002-01-01"),
        ];
        let mut game = game_with(players, vec![]);
        let long_gone = player("long-gone", "1980-01-01");
        game.retired_players
            .push(RetiredPlayer::from_player(&long_gone, "2020-05-01", 2019));
        let mut log = WorldYearLog::default();

        let rollover = roll_over(&mut log, &mut game, |game| {
            let retiree = game.players.remove(0);
            game.retired_players
                .push(RetiredPlayer::from_player(&retiree, TODAY, 2026));
        });

        let one_in_two = AgeRetirements {
            retired: 1,
            players: 2,
        };
        assert_eq!(
            rollover.work.retirements,
            BTreeMap::from([(34, one_in_two)])
        );
    }

    /// Given a league that ended today, one with a match to come and one that ended in November
    /// When the season is rolled over
    /// Then the second is held with what it has played, and only the third's country has stood
    ///      idle, since its last match
    #[test]
    fn a_league_in_play_is_held_and_one_long_ended_has_stood_idle() {
        let competitions = vec![
            table("eng", "ENG", &["2026-08-15", TODAY]),
            table("arg", "AR", &["2027-02-01", "2027-06-01"]),
            table("bra", "BR", &["2026-04-01", "2026-11-30"]),
        ];
        let mut game = game_with(vec![], competitions);
        let mut log = WorldYearLog::default();

        let rollover = roll_over(&mut log, &mut game, |_| {});

        let held = HeldCompetition {
            id: "arg".to_string(),
            season: 2026,
            played: 1,
            fixtures: 2,
        };
        let idle = IdleCountry {
            country: "BR".to_string(),
            ended_on: NaiveDate::from_ymd_opt(2026, 11, 30).expect("a date"),
            days: 139,
        };
        assert_eq!(rollover.held, vec![held]);
        assert_eq!(rollover.idle, vec![idle]);
    }

    /// Given a split season whose first half ended in December and whose second is in play
    /// When the season is rolled over
    /// Then the country is not standing idle
    #[test]
    fn a_country_in_the_second_half_of_a_split_season_is_not_idle() {
        let competitions = vec![
            table("apertura", "AR", &["2026-08-15", "2026-12-10"]),
            table("clausura", "AR", &["2027-02-01", "2027-06-01"]),
        ];
        let mut game = game_with(vec![], competitions);
        let mut log = WorldYearLog::default();

        let rollover = roll_over(&mut log, &mut game, |_| {});

        assert!(rollover.idle.is_empty(), "{:?}", rollover.idle);
    }

    /// Given a World Cup on the calendar whose final has been played
    /// When the rollover takes it off the calendar
    /// Then the log still has its first and last day
    #[test]
    fn a_world_cups_dates_outlive_its_competition() {
        let mut cup = table("cup", "", &["2026-06-11", "2026-07-19"]);
        cup.kind = CompetitionType::InternationalNation;
        cup.scope = CompetitionScope::International;
        let mut game = game_with(vec![], vec![cup]);
        let mut log = WorldYearLog::default();
        log.on_day_end(&game, 1, 1);

        roll_over(&mut log, &mut game, |game| game.competitions.clear());

        let dates = WorldCupDates {
            first: "2026-06-11".to_string(),
            last: "2026-07-19".to_string(),
            played: 2,
            fixtures: 2,
        };
        assert_eq!(log.world_cups, BTreeMap::from([(2026, dates)]));
    }
}
