//! The age pyramid over many seasons (#869, slice 3).
//!
//! Measurement only: every test is `#[ignore]`d and prints its numbers, so it runs outside the PR
//! gate, in release mode like the shipped game:
//!
//! `cargo test --release -p season-harness --test measure_pyramid -- --ignored --nocapture`
//!
//! The shipped world is read at its opening and after seasons 5, 10 and 20 on seeds 1 and 2, the
//! gate world at its opening and after season 10: the share of all players and of seniors in each
//! age band, and the age profile of the best 100 players.
//!
//! A world opens with almost nobody under 17 and recruits at 14 to 16 every summer, so the `<=20`
//! band of an opening and of a later season do not hold the same ages. The share of 17 to 20 among
//! those of 17 or more is printed beside it, which does compare.

use season_harness::ageing::{AgeingReport, Snapshot, ageing_report};
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::pyramid::{AgePyramid, age_pyramid};
use season_harness::worlds::WorldSpec;

use domain::age::age_on_or_unknown;
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;

struct Reading {
    pyramid: AgePyramid,
    ageing: AgeingReport,
    /// Of the players aged 17 or more, the share aged 17 to 20.
    under_21_among_17_plus: f64,
}

fn read(game: &Game) -> Reading {
    let on = game.clock.today();
    let of_17_plus: Vec<i32> = game
        .players
        .iter()
        .filter(|player| !player.retired)
        .map(|player| age_on_or_unknown(on.into(), &player.date_of_birth))
        .filter(|age| *age >= 17)
        .collect();
    let under_21 = of_17_plus.iter().filter(|age| **age <= 20).count();
    Reading {
        pyramid: age_pyramid(game),
        ageing: ageing_report(&Snapshot::new(), &game.players, on),
        under_21_among_17_plus: under_21 as f64 / of_17_plus.len() as f64,
    }
}

#[derive(Default)]
struct EverySeason(Vec<Reading>);

impl SeasonObserver for EverySeason {
    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, _season: u32) {
        self.0.push(read(game));
    }
}

fn print_reading(world: &str, label: &str, reading: &Reading) {
    let Reading {
        pyramid,
        ageing,
        under_21_among_17_plus,
    } = reading;
    let bands: Vec<String> = pyramid
        .bands
        .iter()
        .map(|band| {
            format!(
                "{} {:>4.1}% of players / {:>4.1}% of seniors",
                band.label,
                band.share_of_players * 100.0,
                band.share_of_seniors * 100.0
            )
        })
        .collect();
    eprintln!(
        "{world} {label:>9} | {} players, {} seniors | {} | 17-20 among 17+ {:>4.1}%",
        pyramid.players,
        pyramid.seniors,
        bands.join(" | "),
        under_21_among_17_plus * 100.0
    );
    eprintln!(
        "{world} {label:>9} | top100: median age {:>4.1}, 31+ {:>4.1}%, 33+ {:>4.1}%, 35+ {:>4.1}%",
        ageing.top100_median_age,
        ageing.top100_aged_31_plus_share * 100.0,
        ageing.top100_aged_33_plus_share * 100.0,
        ageing.top100_aged_35_plus_share * 100.0,
    );
}

/// Every line names its world, because the tests print at the same time.
fn measure(world: &str, spec: WorldSpec, read_after: &[u32]) {
    let mut game = spec.build().expect("the world builds");
    print_reading(world, "opening", &read(&game));
    let mut log = EverySeason::default();
    let seasons = read_after.iter().copied().max().unwrap_or(0);
    run_seasons(&mut game, RunOptions::seasons(seasons), &mut log).expect("the run completes");
    for &season in read_after {
        let label = format!("season {season}");
        print_reading(world, &label, &log.0[season as usize - 1]);
    }
}

/// Given the gate world on seed 1,
/// When it is played for ten seasons,
/// Then the age bands and the best players' ages are printed at the opening and after the tenth.
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn the_gate_worlds_age_pyramid_over_ten_seasons() {
    measure("gate seed 1", WorldSpec::gate(1), &[10]);
}

/// Given the shipped world on seed 1,
/// When it is played for twenty seasons,
/// Then the age bands and the best players' ages are printed at the opening, 5, 10 and 20.
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn the_shipped_worlds_age_pyramid_over_twenty_seasons_on_seed_1() {
    measure("shipped seed 1", WorldSpec::shipped(1), &[5, 10, 20]);
}

/// Given the shipped world on seed 2,
/// When it is played for twenty seasons,
/// Then the age bands and the best players' ages are printed at the opening, 5, 10 and 20.
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn the_shipped_worlds_age_pyramid_over_twenty_seasons_on_seed_2() {
    measure("shipped seed 2", WorldSpec::shipped(2), &[5, 10, 20]);
}
