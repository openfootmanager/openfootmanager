//! A new world on its opening day, over many seeds (#869).
//!
//! Measurement only: the test is `#[ignore]`d and prints its numbers. One world's stars and
//! wonderkids are few enough that two seeds cannot tell two settings of the generator apart: between
//! seeds the top fifth's share of the S tier moves by about three points, the A tier by about 0.3
//! and the wonderkids by a fifth of themselves. It builds worlds and plays nothing, so many seeds
//! are cheap.
//!
//! `OPENING_SEEDS=1-24 cargo test --release -p season-harness --test measure_opening -- --ignored --nocapture`
//!
//! `OPENING_SEEDS` is an inclusive range, 1 to 12 by default.

use season_harness::ageing::{Snapshot, ageing_report};
use season_harness::distribution::distribution_report;
use season_harness::pyramid::age_pyramid;
use season_harness::reputation::reputation_report;
use season_harness::worlds::WorldSpec;

/// What is read of each world, all in percent but the mean rating.
const COLUMNS: [&str; 15] = [
    "<=20", "33+", "best31+", "S", "A", "mean", "wonder", "S1", "S2", "S3", "S4", "S5", "A5",
    "freeS", "freeA",
];

fn seeds() -> Vec<u64> {
    let range = std::env::var("OPENING_SEEDS").unwrap_or_else(|_| "1-12".to_string());
    let (first, last) = range
        .split_once('-')
        .and_then(|(first, last)| Some((first.parse::<u64>().ok()?, last.parse::<u64>().ok()?)))
        .filter(|(first, last)| first <= last)
        .unwrap_or_else(|| panic!("OPENING_SEEDS is a range such as 1-12, not {range:?}"));
    (first..=last).collect()
}

/// The world of `seed` on its opening day, in the order of [`COLUMNS`]. `S1` is the share of the
/// world's S players at the fifth of clubs of lowest reputation, `S5` at the highest.
fn read(seed: u64) -> [f64; COLUMNS.len()] {
    let game = WorldSpec::shipped(seed).build().expect("the world builds");
    let pyramid = age_pyramid(&game);
    let band = |label: &str| {
        pyramid
            .bands
            .iter()
            .find(|band| band.label == label)
            .expect("the pyramid has the band")
            .share_of_players
    };
    let best = ageing_report(&Snapshot::new(), &game.players, game.clock.today());
    let world = distribution_report(&game);
    let clubs = reputation_report(&game);
    let [s1, s2, s3, s4, s5] = clubs
        .quintiles
        .each_ref()
        .map(|fifth| fifth.s_share * 100.0);
    [
        band("<=20") * 100.0,
        band("33+") * 100.0,
        best.top100_aged_31_plus_share * 100.0,
        world.senior_ovr_s_share * 100.0,
        world.senior_ovr_a_share * 100.0,
        world.mean_senior_ovr,
        world.wonderkid_share * 100.0,
        s1,
        s2,
        s3,
        s4,
        s5,
        clubs.quintiles[4].a_share * 100.0,
        clubs.unattached.s_share * 100.0,
        clubs.unattached.a_share * 100.0,
    ]
}

fn print_row(name: &str, values: &[f64]) {
    let cells: Vec<String> = COLUMNS
        .iter()
        .zip(values)
        .map(|(column, value)| format!("{column} {value:.3}"))
        .collect();
    eprintln!("OPENING {name} | {}", cells.join(" | "));
}

/// Given the shipped world on each seed of a range,
/// When it is read on its opening day,
/// Then one row a seed is printed, then their average and how far apart they are.
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn the_opening_day_over_many_seeds() {
    let seeds = seeds();
    let worlds: Vec<[f64; COLUMNS.len()]> = seeds
        .iter()
        .map(|&seed| {
            let world = read(seed);
            print_row(&format!("seed {seed}"), &world);
            world
        })
        .collect();
    let count = worlds.len() as f64;
    let average: [f64; COLUMNS.len()] =
        std::array::from_fn(|column| worlds.iter().map(|world| world[column]).sum::<f64>() / count);
    let spread: [f64; COLUMNS.len()] = std::array::from_fn(|column| {
        let squares = worlds
            .iter()
            .map(|world| (world[column] - average[column]).powi(2));
        (squares.sum::<f64>() / count).sqrt()
    });
    print_row(&format!("average of {}", seeds.len()), &average);
    print_row("spread between seeds", &spread);
}
