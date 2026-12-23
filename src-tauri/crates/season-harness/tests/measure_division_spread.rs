//! How far apart the clubs of one division are, at a world's opening and as its seasons pass
//! (#1524).
//!
//! Two measurements, each `#[ignore]`d. For every club of a domestic league they print its nation,
//! its division's place in the nation's pyramid (1 is the top) and its full-strength Club OVR:
//!
//! * `DIVISION_CLUB`: the club as a season is about to start (season 1 is the opening), with its
//!   reputation, cash, wage bill and squad size.
//! * `DIVISION_SEASON`: the club's league season, against the Club OVR it opened the season with.
//! * `DIVISION_WORLD`: the whole world as a season is about to start: the shares of S- and A-tier
//!   seniors, their mean rating, the wonderkids, and who holds the stars.
//!
//! `scripts/division_spread.py` reads the rows. Every club is simulated in full.
//!
//! * `SPREAD_SEEDS`: an inclusive range, `21-32` by default (the tuning seeds; 71 to 82 are kept
//!   for the final acceptance).
//! * `SPREAD_WORLDS`: `gate`, `shipped` or `gate,shipped` (the default).
//! * `SPREAD_SEASONS`: how many seasons the second measurement plays, 10 by default.
//!
//! `cargo test --release -p season-harness --test measure_division_spread -- --ignored --nocapture`
//! with the name of one of the tests.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use domain::league::{CompetitionScope, CompetitionType, League};
use domain::team::Team;
use ofm_core::club_rating::{Availability, club_ovr};
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;
use season_harness::distribution::distribution_report;
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::reputation::reputation_report;
use season_harness::worlds::{Scope, WorldSpec};

/// The seeds in `SPREAD_SEEDS`, an inclusive range such as `21-32`, 21 to 32 by default.
fn seeds() -> Vec<u64> {
    let range = std::env::var("SPREAD_SEEDS").unwrap_or_else(|_| "21-32".to_string());
    let (first, last) = range
        .split_once('-')
        .and_then(|(first, last)| Some((first.parse::<u64>().ok()?, last.parse::<u64>().ok()?)))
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

/// A division: its nation, its place in the pyramid (1 is the top), its league and its clubs.
struct Division<'a> {
    nation: String,
    tier: u32,
    league: &'a League,
    clubs: Vec<&'a Team>,
}

/// Every domestic division, a nation's from the top down. A club is in the first league that lists
/// it: a split season is two competitions with the same clubs.
fn divisions(game: &Game) -> Vec<Division<'_>> {
    let teams: HashMap<&str, &Team> = game
        .teams
        .iter()
        .map(|team| (team.id.as_str(), team))
        .collect();
    let mut leagues: Vec<&League> = game
        .competitions
        .iter()
        .filter(|league| {
            league.kind == CompetitionType::League && league.scope == CompetitionScope::Domestic
        })
        .collect();
    leagues.sort_by_key(|league| league.priority);
    let mut seen: HashSet<&str> = HashSet::new();
    let mut tiers: BTreeMap<String, u32> = BTreeMap::new();
    let mut divisions = Vec::new();
    for league in leagues {
        let clubs: Vec<&Team> = league
            .participant_ids
            .iter()
            .filter(|club| seen.insert(club.as_str()))
            .filter_map(|club| teams.get(club.as_str()).copied())
            .collect();
        let Some(first) = clubs.first() else { continue };
        let nation = first.football_nation.clone();
        let tier = tiers.entry(nation.clone()).or_insert(0);
        *tier += 1;
        divisions.push(Division {
            nation,
            tier: *tier,
            league,
            clubs,
        });
    }
    divisions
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
}

impl SpreadRows {
    fn new(world: String, seed: u64) -> Self {
        Self {
            world,
            seed,
            opened_with: HashMap::new(),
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
        self.opened_with.len()
    }

    fn print_tables(&self, game: &Game, season: u32) {
        for division in divisions(game) {
            let mut table: Vec<_> = division.league.standings.iter().collect();
            table.sort_by_key(|entry| {
                std::cmp::Reverse((
                    i64::from(entry.points),
                    i64::from(entry.goals_for) - i64::from(entry.goals_against),
                    i64::from(entry.goals_for),
                ))
            });
            for (index, entry) in table.iter().enumerate() {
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
