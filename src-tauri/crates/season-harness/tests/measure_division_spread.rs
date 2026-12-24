//! How far apart the clubs of one division are, at a world's opening and as its seasons pass
//! (#1524).
//!
//! Two measurements, each `#[ignore]`d. For every club of a domestic league they print its nation,
//! its division's place in the nation's pyramid (1 is the top) and its full-strength Club OVR:
//!
//! * `DIVISION_CLUB`: the club as a season is about to start (season 1 is the opening), with its
//!   reputation, cash, wage bill and squad size.
//! * `DIVISION_SEASON`: the club's league season, against the Club OVR it opened the season with.
//!   Only for a league whose season lies within England's, whose rollover ends one: Brazil and
//!   Argentina, among others, have none.
//! * `DIVISION_WORLD`: the whole world as a season is about to start: the shares of S- and A-tier
//!   seniors, their mean rating, the wonderkids, and who holds the stars.
//!
//! `scripts/division_spread.py` reads the openings and `scripts/division_seasons.py` the seasons. Every club is simulated in full.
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

use domain::league::League;
use ofm_core::club_rating::{Availability, club_ovr};
use ofm_core::end_of_season::{EndOfSeasonSummary, is_league_complete};
use ofm_core::game::Game;
use season_harness::distribution::distribution_report;
use season_harness::divisions::divisions;
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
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

fn rating(game: &Game, club: &str) -> String {
    club_ovr(game, club, Availability::FullStrength)
        .map_or_else(|| "-".to_string(), |ovr| format!("{ovr:.4}"))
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
        let mut wages: HashMap<&str, (i64, usize)> = HashMap::new();
        for player in &game.players {
            if let Some(club) = player.team_id.as_deref() {
                let (bill, squad) = wages.entry(club).or_default();
                *bill += i64::from(player.wage());
                *squad += 1;
            }
        }
        for division in divisions(game) {
            for club in division.clubs {
                let ovr = rating(game, &club.id);
                let (bill, squad) = wages.get(club.id.as_str()).copied().unwrap_or_default();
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
        self.rated_on = game.clock.current_date.format("%Y-%m-%d").to_string();
        self.opened_with.len()
    }

    /// Whether the whole of `league`'s season lies between the day the clubs were last rated and
    /// now. The seasons are England's: Brazil's divisions are in the middle of theirs at its
    /// rollover, and their leader is no champion.
    fn was_played_since_the_ratings(&self, league: &League) -> bool {
        is_league_complete(league)
            && league
                .fixtures
                .iter()
                .filter(|fixture| fixture.counts_for_league_standings())
                .all(|fixture| fixture.date >= self.rated_on)
    }

    fn print_tables(&self, game: &Game, season: u32) {
        for division in divisions(game) {
            if !self.was_played_since_the_ratings(division.league) {
                continue;
            }
            for (index, entry) in division.league.sorted_standings().iter().enumerate() {
                let ovr = self
                    .opened_with
                    .get(&entry.team_id)
                    .map_or("-", String::as_str);
                println!(
                    "DIVISION_SEASON world={} seed={} season={season} nation={} tier={} club={} ovr={ovr} points={} games={} position={}",
                    self.world,
                    self.seed,
                    division.nation,
                    division.tier,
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
