//! What it costs a new career to play the matches it missed (#807).
//!
//! Measurement only. The test is `#[ignore]`d and prints its numbers, so it runs outside the PR
//! gate, in release mode like the shipped game:
//!
//! `cargo test --release -p season-harness --test measure_missed_days -- --ignored --nocapture`
//!
//! The world is the shipped one, 440 clubs.

use std::time::Instant;

use domain::league::{CompetitionType, FixtureStatus};
use ofm_core::career::{CareerScope, StartPhase, begin_career_with_progress};
use season_harness::worlds::WorldSpec;

const SEEDS: [u64; 2] = [1, 7];

struct Case {
    name: &'static str,
    user_nation: &'static str,
    start_phase: StartPhase,
}

const CASES: [Case; 4] = [
    Case {
        name: "a European club at season start",
        user_nation: "ENG",
        start_phase: StartPhase::SeasonStart,
    },
    Case {
        name: "a Brazilian club at season start",
        user_nation: "BR",
        start_phase: StartPhase::SeasonStart,
    },
    Case {
        name: "an Argentine club at season start",
        user_nation: "AR",
        start_phase: StartPhase::SeasonStart,
    },
    Case {
        name: "a mid-season start",
        user_nation: "ENG",
        start_phase: StartPhase::MidSeason,
    },
];

fn measure(case: &Case, seed: u64) {
    let spec = WorldSpec {
        user_nation: case.user_nation,
        start_phase: case.start_phase,
        ..WorldSpec::shipped(seed)
    };
    let (mut game, stats) = spec.build_before_the_career().expect("the world builds");
    let club = spec.club(&game).expect("a club to manage");

    let mut days = 0_usize;
    let started = Instant::now();
    begin_career_with_progress(&mut game, &club, CareerScope::default(), stats, &mut |_| {
        days += 1
    })
    .expect("the career begins");
    let took = started.elapsed();

    let opening = game.clock.current_date.format("%Y-%m-%d").to_string();
    let missed: Vec<_> = game
        .competitions
        .iter()
        .filter(|competition| competition.kind != CompetitionType::InternationalNation)
        .flat_map(|competition| &competition.fixtures)
        .filter(|fixture| fixture.date < opening)
        .collect();
    let unplayed = missed
        .iter()
        .filter(|fixture| fixture.status != FixtureStatus::Completed)
        .count();
    let without_report = missed
        .iter()
        .filter(|fixture| {
            fixture
                .result
                .as_ref()
                .is_none_or(|result| result.report.is_none())
        })
        .count();
    let injured = game
        .players
        .iter()
        .filter(|player| player.injury.is_some())
        .count();
    eprintln!(
        "P807 seed {seed}, {} ({opening}): the career began in {took:.1?}, {} matches over {days} \
         missed days; {unplayed} left unplayed, {without_report} without a report, {injured} \
         players injured on the opening day",
        case.name,
        missed.len()
    );
}

/// Given the shipped world, on two seeds, for a European, a Brazilian and an Argentine club at season
///       start and for a career that opens in mid-season
/// When the career begins
/// Then the number of matches it missed and the time it took are reported
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn the_cost_of_the_days_a_career_missed() {
    for seed in SEEDS {
        for case in &CASES {
            measure(case, seed);
        }
    }
}
