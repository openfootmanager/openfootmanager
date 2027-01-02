//! How far apart the clubs of one division are, at a world's opening and as its seasons pass
//! (#1524).
//!
//! Two measurements, each `#[ignore]`d. For every club of a domestic league they print its nation,
//! its division's place in the nation's pyramid (1 is the top) and its full-strength Club OVR:
//!
//! * `DIVISION_CLUB`: the club as a season is about to start (season 1 is the opening), with its
//!   reputation, cash, weekly wage bill as the game pays it (staff included, a loan shared by its
//!   two clubs) and the number of players registered with it.
//! * `DIVISION_SEASON`: the club's league season, against the Club OVR it opened the season with.
//!   Only tables played in full since the clubs were rated count at England's rollover.
//!   The first Argentine Apertura has already finished when the world opens in July.
//! * `DIVISION_WORLD`: the whole world as a season is about to start: the shares of S- and A-tier
//!   seniors, their mean rating, the wonderkids, and who holds the stars.
//!
//! `scripts/division_spread.py` reads the openings and `scripts/division_seasons.py` the seasons.
//!
//! * `SPREAD_SEEDS`: an inclusive range, `21-32` by default (the tuning seeds; 71 to 82 are kept
//!   for the final acceptance).
//! * `SPREAD_WORLDS`: `gate`, `shipped` or `gate,shipped` (the default).
//! * `SPREAD_SEASONS`: how many seasons the second measurement plays, 10 by default.
//!
//! `cargo test --release -p season-harness --test measure_division_spread -- --ignored --nocapture`
//! with the name of one of the tests.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use domain::league::{FixtureCompetition, FixtureStatus, League, standings_in_order};
use ofm_core::club_rating::{Availability, club_ovr};
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::finances::wage_bills_by_club;
use ofm_core::game::Game;
use ofm_core::schedule::generate_league;
use ofm_core::world::start_date_for_year;
use season_harness::distribution::distribution_report;
use season_harness::divisions::divisions;
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::economy::squad_sizes;
use season_harness::played::{Edition, editions};
use season_harness::reputation::reputation_report;
use season_harness::worlds::{Scope, WorldSpec};

/// The seeds in `SPREAD_SEEDS`, an inclusive range such as `21-32`, 21 to 32 by default.
fn seeds() -> Vec<u64> {
    let range = std::env::var("SPREAD_SEEDS").unwrap_or_else(|_| "21-32".to_string());
    let (first, last) = range
        .split_once('-')
        .and_then(|(first, last)| Some((first.parse::<u64>().ok()?, last.parse::<u64>().ok()?)))
        .filter(|(first, last)| first <= last)
        .unwrap_or_else(|| panic!("SPREAD_SEEDS is a range such as 21-32, not {range:?}"));
    (first..=last).collect()
}

fn seasons() -> u32 {
    std::env::var("SPREAD_SEASONS").map_or(10, |value| {
        value
            .parse()
            .unwrap_or_else(|_| panic!("SPREAD_SEASONS is a number of seasons, not {value:?}"))
    })
}

/// Every world to measure, by name and seed.
fn jobs() -> Vec<(String, WorldSpec)> {
    let worlds = std::env::var("SPREAD_WORLDS").unwrap_or_else(|_| "gate,shipped".to_string());
    worlds
        .split(',')
        .flat_map(|world| {
            seeds().into_iter().map(move |seed| {
                let spec = match world {
                    "gate" => WorldSpec::gate(seed),
                    "shipped" => WorldSpec::shipped(seed),
                    other => panic!("SPREAD_WORLDS names gate and shipped, not {other:?}"),
                };
                (world.to_string(), spec.with_scope(Scope::Everything))
            })
        })
        .collect()
}

/// To the last digit: two clubs are level only when their ratings are.
fn rating(game: &Game, club: &str) -> String {
    club_ovr(game, club, Availability::FullStrength)
        .map_or_else(|| "-".to_string(), |ovr| ovr.to_string())
}

/// Whether the whole of `league`'s season lies between `rated_on`, the day the clubs were last
/// rated, and now. The seasons measured are England's, and another league can be in the middle of
/// its own when one ends, or have begun before the ratings it would be held against.
fn was_played_since(league: Edition<'_>, rated_on: &str) -> bool {
    league.is_finished_league()
        && league
            .fixtures
            .iter()
            .filter(|fixture| fixture.counts_for_league_standings())
            .all(|fixture| fixture.date.as_str() >= rated_on)
}

fn tables_since<'a>(
    game: &'a Game,
    rated_on: &'a str,
) -> impl Iterator<Item = (Edition<'a>, String, u32)> {
    let divisions = divisions(game);
    editions(game)
        .filter(move |league| was_played_since(*league, rated_on))
        .filter_map(move |league| {
            let division = divisions
                .iter()
                .find(|division| division.league.id == league.id)?;
            Some((league, division.nation.clone(), division.tier))
        })
}

/// One world's rows, `season` being the one about to start.
struct SpreadRows {
    world: String,
    seed: u64,
    /// Each club's Club OVR as the season under way opened.
    opened_with: HashMap<String, String>,
    /// The day those ratings were taken.
    rated_on: String,
}

impl SpreadRows {
    fn new(world: String, seed: u64) -> Self {
        Self {
            world,
            seed,
            opened_with: HashMap::new(),
            rated_on: String::new(),
        }
    }

    fn print_start_of(&mut self, game: &Game, season: u32) -> usize {
        self.opened_with.clear();
        let bills = wage_bills_by_club(game);
        let squads = squad_sizes(game);
        for division in divisions(game) {
            for club in division.clubs {
                let ovr = rating(game, &club.id);
                let bill = bills.get(&club.id).copied().unwrap_or_default();
                let squad = squads.get(club.id.as_str()).copied().unwrap_or_default();
                println!(
                    "DIVISION_CLUB world={} seed={} season={season} nation={} tier={} club={} ovr={ovr} reputation={} cash={} wages={bill} squad={squad}",
                    self.world,
                    self.seed,
                    division.nation,
                    division.tier,
                    club.id,
                    club.reputation,
                    club.finance,
                );
                self.opened_with.insert(club.id.clone(), ovr);
            }
        }
        let (world, stars) = (distribution_report(game), reputation_report(game));
        println!(
            "DIVISION_WORLD world={} seed={} season={season} s={:.5} a={:.5} mean={:.3} wonderkids={:.5} top_fifth_s={:.4} bottom_fifth_s={:.4} free_agents_s={:.4} free_agents_a={:.4}",
            self.world,
            self.seed,
            world.senior_ovr_s_share,
            world.senior_ovr_a_share,
            world.mean_senior_ovr,
            world.wonderkid_share,
            stars.quintiles[4].s_share,
            stars.quintiles[0].s_share,
            stars.unattached.s_share,
            stars.unattached.a_share,
        );
        self.rated_on = game.clock.today().to_iso();
        self.opened_with.len()
    }

    fn print_tables(&self, game: &Game, season: u32) {
        for (league, nation, tier) in tables_since(game, &self.rated_on) {
            for (index, entry) in standings_in_order(league.standings).into_iter().enumerate() {
                let ovr = self
                    .opened_with
                    .get(&entry.team_id)
                    .map_or("-", String::as_str);
                println!(
                    "DIVISION_SEASON world={} seed={} season={season} nation={} tier={} club={} ovr={ovr} points={} games={} position={}",
                    self.world,
                    self.seed,
                    nation,
                    tier,
                    entry.team_id,
                    entry.points,
                    entry.played,
                    index + 1,
                );
            }
        }
    }
}

impl SeasonObserver for SpreadRows {
    fn on_before_rollover(&mut self, game: &Game, season: u32) {
        self.print_tables(game, season);
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, season: u32) {
        self.print_start_of(game, season + 1);
    }
}

/// Given the worlds and seeds asked for
/// When each opens
/// Then one row is printed per domestic league club, with its Club OVR and its division.
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn how_far_apart_a_divisions_clubs_open() {
    for (world, spec) in jobs() {
        let game = spec.build().expect("the world builds");
        let printed = SpreadRows::new(world, spec.seed).print_start_of(&game, 1);
        assert!(printed > 0, "seed {}: no domestic league club", spec.seed);
    }
}

/// Given the worlds and seeds asked for
/// When each plays its seasons
/// Then every club's Club OVR, books and league season are printed, season by season. A seed that
///      cannot be played fails the run: a report without it would look complete.
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn how_far_apart_a_divisions_clubs_stay() {
    let jobs = jobs();
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .min(jobs.len());
    // A failing worker panics, and the scope fails the test with it.
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                while let Some((world, spec)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut game = spec.build().expect("the world builds");
                    let mut rows = SpreadRows::new(world.clone(), spec.seed);
                    rows.print_start_of(&game, 1);
                    run_seasons(&mut game, RunOptions::seasons(seasons()), &mut rows)
                        .unwrap_or_else(|error| panic!("{world} seed {}: {error}", spec.seed));
                    println!("DIVISION_DONE world={world} seed={}", spec.seed);
                }
            });
        }
    });
}

/// A league of four clubs that kicked off on 1 August 2033, every match played.
fn finished_league() -> League {
    let clubs: Vec<String> = (0..4).map(|club| format!("club-{club}")).collect();
    let start = start_date_for_year(2033)
        .expect("a valid start year")
        .add_days(31);
    let mut league = generate_league("League", 2033, &clubs, start);
    for fixture in &mut league.fixtures {
        fixture.status = FixtureStatus::Completed;
    }
    league
}

const OPENING_DAY: &str = "2033-07-01";

/// Given a league whose every match was played after its clubs were rated,
/// When its season is held against those ratings,
/// Then it counts.
#[test]
fn a_season_played_since_the_ratings_counts() {
    assert!(was_played_since((&finished_league()).into(), OPENING_DAY));
}

/// Given a league with one match still to play,
/// When its season is held against the ratings,
/// Then it does not count: its leader is no champion yet.
#[test]
fn a_season_still_being_played_does_not_count() {
    let mut league = finished_league();
    league.fixtures[0].status = FixtureStatus::Scheduled;

    assert!(!was_played_since((&league).into(), OPENING_DAY));
}

/// Given a finished league whose first match was played the day before its clubs were rated,
/// When its season is held against those ratings,
/// Then it does not count: the ratings are not the ones it was opened with.
#[test]
fn a_season_begun_before_the_ratings_does_not_count() {
    let mut league = finished_league();
    league.fixtures[0].date = "2033-06-30".to_string();

    assert!(!was_played_since((&league).into(), OPENING_DAY));
}

/// Given a finished league with a friendly on its list from before the ratings,
/// When its season is held against those ratings,
/// Then it counts: a friendly is no part of the table.
#[test]
fn a_friendly_before_the_ratings_does_not_stop_a_season_counting() {
    let mut league = finished_league();
    let mut friendly = league.fixtures[0].clone();
    friendly.competition = FixtureCompetition::Friendly;
    friendly.date = "2033-06-30".to_string();
    league.fixtures.push(friendly);

    assert!(was_played_since((&league).into(), OPENING_DAY));
}

#[cfg(test)]
mod support;

#[cfg(test)]
mod tests {
    use super::*;
    use domain::team::Team;

    /// Given a league archived before the user's rollover
    /// When the opening ratings are renewed after the final match
    /// Then the finished table belongs to the first set of ratings alone.
    #[test]
    fn an_archived_table_counts_only_for_the_ratings_it_opened_with() {
        let mut game = support::renewed_league();
        game.competitions[0].country_id = Some("PT".into());
        game.teams = ["alpha", "beta"]
            .map(|club| {
                Team::new(
                    club.into(),
                    club.into(),
                    club.into(),
                    "PT".into(),
                    "Town".into(),
                    "Ground".into(),
                    1000,
                )
            })
            .into();
        let seasons: Vec<_> = tables_since(&game, "2026-09-01")
            .map(|(edition, nation, tier)| {
                (edition.season, nation, tier, edition.standings[0].points)
            })
            .collect();
        assert_eq!(seasons, [(2026, "PT".to_string(), 1, 4)]);
        assert_eq!(tables_since(&game, "2026-09-03").count(), 0);
    }
}
