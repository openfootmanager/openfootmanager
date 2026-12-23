//! How far apart the clubs of one division are when a world opens (#1524).
//!
//! Builds the gate world and the shipped world on each seed, plays nothing, and prints one
//! `DIVISION_CLUB` row per club of a domestic league: its nation, its division's place in the
//! nation's pyramid (1 is the top), its full-strength Club OVR and its reputation.
//! `scripts/division_spread.py` reads the rows.
//!
//! * `SPREAD_SEEDS`: an inclusive range, `21-32` by default (the tuning seeds).
//!
//! Measurement only: the test is `#[ignore]`d and prints its rows, so it runs outside the PR gate,
//! in release mode:
//!
//! `cargo test --release -p season-harness --test measure_division_spread -- --ignored --nocapture`

use std::collections::{BTreeMap, HashMap, HashSet};

use domain::league::{CompetitionScope, CompetitionType, League};
use domain::team::Team;
use ofm_core::club_rating::{Availability, club_ovr};
use ofm_core::game::Game;
use season_harness::worlds::WorldSpec;

/// The seeds in `SPREAD_SEEDS`, an inclusive range such as `21-32`, 21 to 32 by default.
fn seeds() -> Vec<u64> {
    let range = std::env::var("SPREAD_SEEDS").unwrap_or_else(|_| "21-32".to_string());
    let (first, last) = range
        .split_once('-')
        .and_then(|(first, last)| Some((first.parse::<u64>().ok()?, last.parse::<u64>().ok()?)))
        .unwrap_or_else(|| panic!("SPREAD_SEEDS is a range such as 21-32, not {range:?}"));
    (first..=last).collect()
}

/// Every domestic league's clubs by nation and division priority, each club in the first league
/// that lists it: a split season is two competitions with the same clubs.
fn divisions(game: &Game) -> BTreeMap<(String, u32), Vec<&Team>> {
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
    let mut divisions: BTreeMap<(String, u32), Vec<&Team>> = BTreeMap::new();
    for league in leagues {
        for club in &league.participant_ids {
            let Some(team) = teams.get(club.as_str()).copied() else {
                continue;
            };
            if seen.insert(club.as_str()) {
                divisions
                    .entry((team.football_nation.clone(), league.priority))
                    .or_default()
                    .push(team);
            }
        }
    }
    divisions
}

fn print_world(world: &str, seed: u64, game: &Game) -> usize {
    let mut printed = 0;
    let mut tiers: HashMap<String, u32> = HashMap::new();
    // In key order, so a nation's divisions come from its top one down.
    for ((nation, _priority), clubs) in divisions(game) {
        let tier = tiers.entry(nation.clone()).or_insert(0);
        *tier += 1;
        for club in clubs {
            let ovr = club_ovr(game, &club.id, Availability::FullStrength)
                .unwrap_or_else(|| panic!("{} cannot field a side at opening", club.id));
            println!(
                "DIVISION_CLUB world={world} seed={seed} nation={nation} tier={tier} club={} ovr={ovr:.4} reputation={}",
                club.id, club.reputation
            );
            printed += 1;
        }
    }
    printed
}

/// Given the gate world and the shipped world on the seeds of `SPREAD_SEEDS`
/// When each opens
/// Then one row is printed per domestic league club, with its Club OVR and its division.
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn how_far_apart_a_divisions_clubs_open() {
    for seed in seeds() {
        for (world, spec) in [
            ("gate", WorldSpec::gate(seed)),
            ("shipped", WorldSpec::shipped(seed)),
        ] {
            let game = spec.build().expect("the world builds");
            let printed = print_world(world, seed, &game);
            assert!(printed > 0, "{world} seed {seed}: no domestic league club");
        }
    }
}
