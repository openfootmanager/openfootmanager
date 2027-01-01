//! What it costs to play the last three seasons before a career, and what they look like (#809).
//!
//! Measurement only. The test is `#[ignore]`d and prints its numbers, so it runs outside the PR
//! gate, in release mode like the shipped game:
//!
//! `cargo test --release -p season-harness --test measure_past_seasons -- --ignored --nocapture`
//!
//! The world is the shipped one, 440 clubs.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::time::Instant;

use domain::age::{age_on, season_midpoint};
use domain::player::{Player, Position};
use ofm_core::game::Game;
use ofm_core::history::{SeasonRecords, play_on_a_copy, play_past_seasons};
use season_harness::calendar::closest_matches;
use season_harness::worlds::WorldSpec;

const SEEDS: [u64; 2] = [1, 7];
const SEASONS: u32 = 3;
/// On three threads first: the peak of memory is theirs, whatever the system lets us start over.
const THREADS: [usize; 2] = [3, 1];
const AGES: [(&str, Range<i32>); 7] = [
    ("under 16", 0..16),
    ("16 and 17", 16..18),
    ("18 to 20", 18..21),
    ("21 to 23", 21..24),
    ("24 to 27", 24..28),
    ("28 to 31", 28..32),
    ("32 and over", 32..100),
];

/// The most memory the process has held, where the system tells (Linux).
fn peak_memory() -> String {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            let line = status.lines().find(|line| line.starts_with("VmHWM:"))?;
            let kilobytes: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
            Some(format!("{} MB", kilobytes / 1024))
        })
        .unwrap_or_else(|| "unknown".to_string())
}

/// Starts the peak over, so that it is the seasons' and not the world build's. Linux again; without
/// it the peak is that of the whole run.
fn forget_the_peak() -> bool {
    std::fs::write("/proc/self/clear_refs", "5").is_ok()
}

fn percentage(part: usize, whole: usize) -> f64 {
    part as f64 * 100.0 / whole.max(1) as f64
}

/// Who played in the season of `records`, by his age on 1 July of it, among the players who are at a
/// club today.
fn print_playing_time(seed: u64, world: &Game, records: &SeasonRecords) {
    let season = records.season;
    let first_of_july = season_midpoint(i32::try_from(season).expect("a year"));
    let appearances: HashMap<&str, u32> = records
        .players
        .iter()
        .map(|(player, row)| (player.as_str(), row.appearances))
        .collect();
    let squads: Vec<(i32, u32)> = world
        .players
        .iter()
        .filter(|player| player.team_id.is_some())
        .filter_map(|player| {
            let age = age_on(first_of_july, &player.date_of_birth)?;
            let played = appearances.get(player.id.as_str()).copied();
            Some((age, played.unwrap_or_default()))
        })
        .collect();

    let adults: Vec<u32> = squads
        .iter()
        .filter(|(age, _)| *age >= 18)
        .map(|(_, played)| *played)
        .collect();
    let idle = adults.iter().filter(|played| **played == 0).count();
    eprintln!(
        "P809 seed {seed}, {season}: {idle} of {} adults without a match ({:.1}%)",
        adults.len(),
        percentage(idle, adults.len())
    );
    for (name, ages) in AGES {
        let of_that_age: Vec<u32> = squads
            .iter()
            .filter(|(age, _)| ages.contains(age))
            .map(|(_, played)| *played)
            .collect();
        let used = of_that_age.iter().filter(|played| **played > 0).count();
        let matches: u32 = of_that_age.iter().sum();
        eprintln!(
            "P809 seed {seed}, {season}, {name}: {used} of {} played ({:.1}%), {:.1} matches each",
            of_that_age.len(),
            percentage(used, of_that_age.len()),
            f64::from(matches) / used.max(1) as f64
        );
    }
}

/// The clubs whose keepers were all under sixteen on 1 July of `year`, and how many of their matches
/// `played` has with somebody else in goal: those none of its keepers was called up for.
fn print_clubs_without_a_keeper(seed: u64, played: &Game, year: i32) {
    let first_of_july = season_midpoint(year);
    let mut keepers: BTreeMap<&str, Vec<&Player>> = BTreeMap::new();
    for player in &played.players {
        if player.natural_position == Position::Goalkeeper
            && let Some(club) = player.team_id.as_deref()
        {
            keepers.entry(club).or_default().push(player);
        }
    }
    let under_sixteen =
        |player: &&Player| age_on(first_of_july, &player.date_of_birth).is_some_and(|age| age < 16);
    keepers.retain(|_, of_club| of_club.iter().all(under_sixteen));

    let without_one: usize = keepers
        .iter()
        .map(|(club, of_club)| {
            let matches = played
                .competitions
                .iter()
                .flat_map(|competition| &competition.fixtures)
                .filter(|fixture| fixture.result.is_some())
                .filter(|fixture| fixture.home_team_id == *club || fixture.away_team_id == *club)
                .count();
            let kept: u32 = of_club.iter().map(|player| player.stats.appearances).sum();
            matches.saturating_sub(kept as usize)
        })
        .sum();
    eprintln!(
        "P809 seed {seed}, {year}: {} clubs with no keeper of sixteen or more, {without_one} \
         matches with an outfield player in goal",
        keepers.len()
    );
}

fn measure(seed: u64) {
    let spec = WorldSpec::shipped(seed);
    let world = spec.build_as_the_app_does().expect("the world builds");

    let mut runs = Vec::new();
    for threads in THREADS {
        let peak_is_theirs = forget_the_peak();
        let started = Instant::now();
        let seasons = play_past_seasons(&world, spec.start_year, SEASONS, threads, &mut |_| {});
        eprintln!(
            "P809 seed {seed}: {SEASONS} seasons on {threads} thread(s) in {:.1?}, {} of memory at \
             the peak{}",
            started.elapsed(),
            peak_memory(),
            if peak_is_theirs {
                ""
            } else {
                " of the whole run"
            }
        );
        runs.push(seasons);
    }
    let same = runs.windows(2).all(|pair| pair[0] == pair[1]);
    eprintln!("P809 seed {seed}: the same records on any number of threads: {same}");

    for records in &runs[0] {
        eprintln!(
            "P809 seed {seed}, {}: {} club rows, {} player rows, {} leagues with awards",
            records.season,
            records.clubs.len(),
            records.players.len(),
            records.awards.len()
        );
        print_playing_time(seed, &world, records);
        // The records keep neither dates nor squads, so the season is played once more to look at them.
        let year = i32::try_from(records.season).expect("a year");
        let played = play_on_a_copy(&world, year);
        print_clubs_without_a_keeper(seed, &played, year);
        let closest = closest_matches(&played);
        eprintln!(
            "P809 seed {seed}, {}: two matches of a club are at least {closest:?} days apart",
            records.season
        );
    }
}

/// Given the shipped world, on two seeds
/// When the three seasons before its career are played on three threads and on one
/// Then the time and memory they take are reported, with the share of adults without a match, the
///      appearances by age, the clubs without a keeper old enough and the closest two matches of a
///      club
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn the_cost_and_the_look_of_the_seasons_before_a_career() {
    for seed in SEEDS {
        measure(seed);
    }
}
