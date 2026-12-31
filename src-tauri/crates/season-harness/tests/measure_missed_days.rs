//! What it costs to play the matches a new career missed (#807).
//!
//! Measurement only: nothing in the game calls the routine yet. The test is `#[ignore]`d and prints
//! its numbers, so it runs outside the PR gate, in release mode like the shipped game:
//!
//! `cargo test --release -p season-harness --test measure_missed_days -- --ignored --nocapture`
//!
//! The world build settles the past by scoreline, so each competition it settled is given its
//! calendar again, unplayed, with the functions the build itself uses. The world is the shipped one,
//! 440 clubs.

use std::time::Instant;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use domain::league::{
    CompetitionFormat, CompetitionType, Fixture, FixtureStatus, League, UnplayedReason,
};
use ofm_core::game::Game;
use ofm_core::matchday::is_stranded;
use ofm_core::turn::missed_days;
use season_harness::worlds::WorldSpec;

const SEEDS: [u64; 2] = [1, 7];
/// Days into a European season for the career that opens in the middle of one.
const MID_SEASON_DAYS: i64 = 120;

struct Case {
    name: &'static str,
    user_nation: &'static str,
    days_later: i64,
}

const CASES: [Case; 3] = [
    Case {
        name: "a summer-season club at season start",
        user_nation: "ENG",
        days_later: 0,
    },
    Case {
        name: "a Brazilian club at season start",
        user_nation: "BR",
        days_later: 0,
    },
    Case {
        name: "a mid-season start",
        user_nation: "ENG",
        days_later: MID_SEASON_DAYS,
    },
];

fn club_fixtures(game: &Game) -> impl Iterator<Item = &Fixture> {
    game.competitions
        .iter()
        .filter(|competition| competition.kind != CompetitionType::InternationalNation)
        .flat_map(|competition| &competition.fixtures)
}

fn settled_by_the_world_build(competition: &League) -> bool {
    competition.kind != CompetitionType::InternationalNation
        && competition.fixtures.iter().any(|fixture| {
            fixture
                .result
                .as_ref()
                .is_some_and(|result| result.unplayed == Some(UnplayedReason::BeforeTheCareer))
        })
}

/// Gives `competition` the calendar it had before the world build settled its past.
fn unsettle(competition: &mut League, opening: DateTime<Utc>) {
    let (start, _) = ofm_core::generator::start_date_at_game_open(
        opening,
        competition.season_start_month,
        competition.season_start_day,
    );
    let season = competition.season;
    match competition.rules.format {
        CompetitionFormat::LeagueTable => {
            ofm_core::schedule::regenerate_league_for_season(competition, season, start);
        }
        CompetitionFormat::GroupAndKnockout => {
            ofm_core::group_stage::regenerate_for_season(competition, season, start);
        }
        CompetitionFormat::Knockout => {
            ofm_core::schedule::regenerate_knockout_for_season(competition, season, start);
        }
    }
}

/// The world as it would stand on the opening day with its past still to play, and nobody at the
/// user's club yet.
fn world_with_its_past_unplayed(case: &Case, seed: u64) -> Game {
    let mut game = WorldSpec {
        user_nation: case.user_nation,
        ..WorldSpec::shipped(seed)
    }
    .build()
    .expect("the world builds");
    let opening = game.clock.current_date;
    for competition in &mut game.competitions {
        if settled_by_the_world_build(competition) {
            unsettle(competition, opening);
        }
    }
    game.manager.team_id = None;
    game.sync_legacy_league();
    game.clock.current_date = opening + Duration::days(case.days_later);
    game
}

fn measure(case: &Case, seed: u64) {
    let mut game = world_with_its_past_unplayed(case, seed);
    let opening_day = game.clock.current_date.date_naive();
    let day_before = opening_day.pred_opt().expect("a day before the opening");
    let label = format!("P807 seed {seed}, {} ({opening_day})", case.name);
    let Some(first_day) = club_fixtures(&game)
        .filter(|fixture| is_stranded(fixture, day_before))
        .filter_map(|fixture| NaiveDate::parse_from_str(&fixture.date, "%Y-%m-%d").ok())
        .min()
    else {
        eprintln!("{label}: no match was missed");
        return;
    };
    let known_at_the_start = club_fixtures(&game)
        .filter(|fixture| is_stranded(fixture, day_before))
        .count();

    let (mut played, mut days) = (0_usize, 0_usize);
    let started = Instant::now();
    missed_days::play(
        &mut game,
        first_day..opening_day,
        &mut |_| played += 1,
        &mut |_| days += 1,
    );
    let took = started.elapsed();

    let still_unplayed = club_fixtures(&game)
        .filter(|fixture| is_stranded(fixture, day_before))
        .count();
    let without_report = club_fixtures(&game)
        .filter(|fixture| fixture.status == FixtureStatus::Completed)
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
        "{label}: {played} matches over {days} days from {first_day} in {took:.1?} \
         ({known_at_the_start} known at the start, the rest drawn on the way); \
         {still_unplayed} left unplayed, {without_report} without a report, \
         {injured} players injured on the opening day"
    );
}

/// Given the shipped world with its past unplayed, on two seeds, for a summer-season club and a
///       Brazilian one at season start and for a career that opens in mid-season
/// When the missed days are played
/// Then the number of matches and the time they took are reported
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn the_cost_of_the_days_a_career_missed() {
    for seed in SEEDS {
        for case in &CASES {
            measure(case, seed);
        }
    }
}
