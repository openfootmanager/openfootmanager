//! What each rollover does to the whole world, and what it finds unfinished (#1802).
//!
//! The rollover follows the season of the manager's country but does a year's work for everyone:
//! every player develops and every club takes a youth intake. Two rollovers less than a year apart
//! do that work twice. A league still in play at one rollover is not renewed until the next, and
//! stands idle once it has ended. This log counts both.
//!
//! Measurement only, and only at rollovers: yearly work done on any other day would not be seen.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;

use chrono::NaiveDate;
use domain::age::age_on_or_unknown;
use domain::league::{FixtureStatus, League};
use domain::player::{PlayerAttributes, SquadRole};
use ofm_core::end_of_season::{EndOfSeasonSummary, is_regenerated_at_rollover, season_tables};
use ofm_core::game::Game;
use ofm_core::world::ladder::domestic_tables_by_country;
use ofm_core::world_cup::{
    is_world_cup_competition, is_world_cup_playoff, is_world_cup_qualifying,
};

use crate::driver::SeasonObserver;

/// Work repeated sooner than this is a second time in one year. A season's end moves by days from
/// one year to the next, so a full year would count ordinary seasons.
const SHORT_YEAR_DAYS: i64 = 335;

/// The break the game leaves between two editions. A country at rest for longer is standing idle.
const REST_DAYS: i64 = 28;

/// Players retire from this age (`FIRST_RETIREMENT_AGE` in `ofm_core::aging`, which is private).
const FIRST_AGE_REPORTED: i32 = 33;

/// A competition the rollover leaves as it is, because its edition has not ended.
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

/// One rollover, and what it did to the world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rollover {
    pub on: NaiveDate,
    pub days_since_last: Option<i64>,
    /// The tables whose end decided it.
    pub deciding: Vec<String>,
    pub held: Vec<HeldCompetition>,
    pub idle: Vec<IdleCountry>,
    /// Players in the game on both sides of the rollover.
    pub players: usize,
    /// Those whose attributes it changed. One who develops without a change is not told apart, so
    /// this and `developed_early` are lower bounds.
    pub developed: usize,
    /// Those of them an earlier rollover had changed less than a year before.
    pub developed_early: usize,
    pub clubs: usize,
    /// Clubs that took at least one new youngster.
    pub intakes: usize,
    /// Those of them that had taken one less than a year before.
    pub intakes_early: usize,
    /// By age, from the first at which players retire.
    pub retirements: BTreeMap<i32, AgeRetirements>,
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
            "on={} days_since_last={since} deciding={} players={} developed={} developed_early={} \
             clubs={} intakes={} intakes_early={} retired_of={} idle={} held={} {}",
            self.on,
            listed(self.deciding.iter().cloned()),
            self.players,
            self.developed,
            self.developed_early,
            self.clubs,
            self.intakes,
            self.intakes_early,
            listed(
                self.retirements
                    .iter()
                    .map(|(age, of_age)| format!("{age}:{}/{}", of_age.retired, of_age.players))
            ),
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

struct BeforeRollover {
    deciding: Vec<String>,
    held: Vec<HeldCompetition>,
    idle: Vec<IdleCountry>,
    /// Each player's attributes and age.
    players: HashMap<String, (PlayerAttributes, i32)>,
}

/// Every rollover of a run in order, and every World Cup by its year.
#[derive(Default)]
pub struct WorldYearLog {
    before: Option<BeforeRollover>,
    developed_on: HashMap<String, NaiveDate>,
    intake_on: HashMap<String, NaiveDate>,
    pub rollovers: Vec<Rollover>,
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
    game.competitions
        .iter()
        .filter(|competition| !is_regenerated_at_rollover(competition))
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
        .is_some_and(|previous| (today - previous).num_days() < SHORT_YEAR_DAYS)
}

impl WorldYearLog {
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

    /// The players on both sides of the rollover, those it changed, and those changed too soon.
    fn count_development(
        &mut self,
        before: &BeforeRollover,
        game: &Game,
        today: NaiveDate,
    ) -> (usize, usize, usize) {
        let (mut players, mut developed, mut early) = (0, 0, 0);
        for player in &game.players {
            let Some((attributes, _)) = before.players.get(&player.id) else {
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
    fn count_intakes(
        &mut self,
        before: &BeforeRollover,
        game: &Game,
        today: NaiveDate,
    ) -> (usize, usize) {
        let clubs: HashSet<&str> = game
            .players
            .iter()
            .filter(|player| player.squad_role == SquadRole::Youth)
            .filter(|player| !before.players.contains_key(&player.id))
            .filter_map(|player| player.contract_club_id())
            .collect();
        let early = clubs
            .iter()
            .filter(|club| repeated_within_a_year(&mut self.intake_on, club, today))
            .count();
        (clubs.len(), early)
    }
}

fn retirements_by_age(before: &BeforeRollover, game: &Game) -> BTreeMap<i32, AgeRetirements> {
    let mut by_age: BTreeMap<i32, AgeRetirements> = BTreeMap::new();
    for (_, age) in before.players.values() {
        if *age >= FIRST_AGE_REPORTED {
            by_age.entry(*age).or_default().players += 1;
        }
    }
    for retired in &game.retired_players {
        if let Some((_, age)) = before.players.get(&retired.id)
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
            players: game
                .players
                .iter()
                .map(|player| {
                    let age = age_on_or_unknown(today, &player.date_of_birth);
                    (player.id.clone(), (player.attributes.clone(), age))
                })
                .collect(),
        });
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, _season: u32) {
        self.note_world_cups(game);
        let Some(before) = self.before.take() else {
            return;
        };
        let today = game.clock.current_date.date_naive();
        let (players, developed, developed_early) = self.count_development(&before, game, today);
        let (intakes, intakes_early) = self.count_intakes(&before, game, today);
        let retirements = retirements_by_age(&before, game);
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
            players,
            developed,
            developed_early,
            clubs: game.teams.len(),
            intakes,
            intakes_early,
            retirements,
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
        (second.developed_early, second.intakes_early)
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

        assert_eq!((rollover.players, rollover.developed), (2, 1));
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

        assert_eq!(rollover.intakes, 1);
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
        assert_eq!(rollover.retirements, BTreeMap::from([(34, one_in_two)]));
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
