//! A new world opens with a believable mix of ages (#869, slice 3).
//!
//! The limits are the maintainer's targets, not what the generator happens to give. Each is judged
//! on the average of four worlds: one world's best 100 players are few enough that the share of
//! them past 31 moves by four or five points between seeds.

use std::sync::OnceLock;

use season_harness::ageing::{Snapshot, ageing_report};
use season_harness::pyramid::age_pyramid;
use season_harness::worlds::WorldSpec;

const SEEDS: [u64; 4] = [1, 2, 3, 4];

/// Three shares of an opening world, each from 0 to 1.
#[derive(Debug, Clone, Copy)]
struct OpeningAges {
    aged_20_or_under: f64,
    aged_33_or_over: f64,
    best_100_aged_31_or_over: f64,
}

fn read(seed: u64) -> OpeningAges {
    let game = WorldSpec::shipped(seed).build().expect("the world builds");
    let pyramid = age_pyramid(&game);
    let share = |label: &str| {
        pyramid
            .bands
            .iter()
            .find(|band| band.label == label)
            .expect("the pyramid has the band")
            .share_of_players
    };
    let ages = OpeningAges {
        aged_20_or_under: share("<=20"),
        aged_33_or_over: share("33+"),
        best_100_aged_31_or_over: ageing_report(
            &Snapshot::new(),
            &game.players,
            game.clock.today(),
        )
        .top100_aged_31_plus_share,
    };
    eprintln!("OPENING AGES seed {seed}: {ages:?}");
    ages
}

/// The worlds' average of one share. The worlds are built once for all the tests in this file.
fn average(share: fn(&OpeningAges) -> f64) -> f64 {
    static WORLDS: OnceLock<[OpeningAges; SEEDS.len()]> = OnceLock::new();
    let worlds = WORLDS.get_or_init(|| SEEDS.map(read));
    worlds.iter().map(share).sum::<f64>() / worlds.len() as f64
}

/// Given the shipped world generated from four seeds,
/// When its players are counted on the opening day,
/// Then 25 to 28% of them are 20 or younger.
#[test]
fn about_a_quarter_of_a_new_worlds_players_are_twenty_or_under() {
    let share = average(|ages| ages.aged_20_or_under);

    assert!((0.25..=0.28).contains(&share), "{:.1}%", share * 100.0);
}

/// Given the shipped world generated from four seeds,
/// When its players are counted on the opening day,
/// Then 5 to 7% of them are 33 or older.
#[test]
fn few_of_a_new_worlds_players_are_thirty_three_or_over() {
    let share = average(|ages| ages.aged_33_or_over);

    assert!((0.05..=0.07).contains(&share), "{:.1}%", share * 100.0);
}

/// Given the shipped world generated from four seeds,
/// When its best 100 players are read on the opening day,
/// Then 20 to 30% of them are 31 or older: the stars do not all leave within a few seasons.
#[test]
fn a_new_worlds_best_players_are_not_mostly_veterans() {
    let share = average(|ages| ages.best_100_aged_31_or_over);

    assert!((0.20..=0.30).contains(&share), "{:.1}%", share * 100.0);
}
