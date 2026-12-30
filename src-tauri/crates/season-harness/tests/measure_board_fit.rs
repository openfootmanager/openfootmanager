//! The rows the board's per-match model and season forecast are fitted on (epic #1526, PR 4).
//!
//! One run per seed of the gate world for [`SEASONS`] seasons. For every league of England and
//! Portugal it prints: a `BOARD_FIT_MATCH` row per league match and a `BOARD_FIT_EDITION` row per
//! club and closed league edition (see [`season_harness::board_fit`] for the fields and meaning).
//!
//! Argentina is left out: its split season is not at its end at England's rollover.
//!
//! * `BOARD_FIT_SEEDS`: an inclusive range, `21-32` by default (the fitting seeds of the design;
//!   33 to 40 validate, 41 to 50 are kept for the final confirmation).
//! * `BOARD_AI_SCOPE=followed`: what a career gets, the player's competitions in full and the rest
//!   settled by scoreline. By default every club is simulated in full.
//!
//! Measurement only: the test is `#[ignore]`d and prints its rows, so it runs outside the PR gate,
//! in release mode:
//!
//! `cargo test --release -p season-harness --test measure_board_fit -- --ignored --nocapture`

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use season_harness::board_fit::{BoardFitRows, has_match_and_edition_rows};
use season_harness::driver::{RunOptions, run_seasons};
use season_harness::worlds::{Scope, WorldSpec};

const SEASONS: u32 = 5;

/// The scope of the run: every club in full by default; `BOARD_AI_SCOPE=followed` gives what a
/// career gets.
fn scope() -> (Scope, &'static str) {
    match std::env::var("BOARD_AI_SCOPE").as_deref() {
        Ok("followed") => (Scope::Followed, "followed"),
        _ => (Scope::Everything, "everything"),
    }
}

/// The seeds in `BOARD_FIT_SEEDS`, an inclusive range such as `21-32`, 21 to 32 by default.
fn seeds() -> Vec<u64> {
    let range = std::env::var("BOARD_FIT_SEEDS").unwrap_or_else(|_| "21-32".to_string());
    let (first, last) = range
        .split_once('-')
        .and_then(|(first, last)| Some((first.parse::<u64>().ok()?, last.parse::<u64>().ok()?)))
        .unwrap_or_else(|| panic!("BOARD_FIT_SEEDS is a range such as 21-32, not {range:?}"));
    (first..=last).collect()
}

fn seasons() -> u32 {
    std::env::var("BOARD_FIT_SEASONS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(SEASONS)
}

fn run(seed: u64) -> Result<Vec<String>, String> {
    let (scope, scope_name) = scope();
    let mut game = WorldSpec::gate(seed).with_scope(scope).build()?;
    let mut rows = BoardFitRows::new(&game, seed, scope_name);
    run_seasons(&mut game, RunOptions::seasons(seasons()), &mut rows)
        .map_err(|error| error.to_string())?;
    Ok(rows.into_rows())
}

fn run_in_parallel<J: Sync, R: Send>(jobs: &[J], work: impl Fn(&J) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .min(jobs.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(job) = jobs.get(index) else { break };
                    let result = work(job);
                    results
                        .lock()
                        .expect("no worker panicked")
                        .push((index, result));
                }
            });
        }
    });
    let mut results = results.into_inner().expect("no worker panicked");
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

/// Given the gate world on the seeds of `BOARD_FIT_SEEDS`
/// When it plays five seasons
/// Then one row is printed per English and Portuguese league match and per closed club-edition
///      forecast, for the offline fit of the board's model.
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn the_rows_the_boards_model_is_fitted_on() {
    let seeds = seeds();
    let mut failed = Vec::new();
    for (seed, rows) in seeds.iter().zip(run_in_parallel(&seeds, |seed| run(*seed))) {
        match rows {
            // A seed that played its seasons but printed no match or no edition rows would read
            // as complete to the fit, so it fails like a seed that could not be played.
            Ok(rows) if !has_match_and_edition_rows(&rows) => {
                println!("BOARD_FIT seed {seed}: RUN FAILED: no match or no edition rows");
                failed.push(*seed);
            }
            Ok(rows) => rows.iter().for_each(|row| println!("{row}")),
            Err(error) => {
                println!("BOARD_FIT seed {seed}: RUN FAILED: {error}");
                failed.push(*seed);
            }
        }
    }
    // A fit on a log missing a seed would look complete, so a failed seed fails the run.
    assert!(failed.is_empty(), "seeds that failed: {failed:?}");
}
