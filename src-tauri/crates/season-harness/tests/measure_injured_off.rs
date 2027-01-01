//! What serious injuries do to a season of the shipped world: how many there are, how many
//! substitutions are made, how often an outfield player stands in goal, how many goals are scored,
//! and the points taken by a side that lost a player to a serious injury.
//!
//! `OUTCOME_SEED=<n> cargo test --release --manifest-path src-tauri/Cargo.toml -p season-harness --test measure_injured_off -- --ignored --nocapture`
//!
//! Made to be run before and after a change to what an injury does to a match (#1843), so it reads
//! only what both sides of such a change record. An injury's length is rolled again from the dice
//! the match report uses, and a side counts as having lost a player when that roll is serious,
//! whether or not the match took the player off.

use std::collections::{HashMap, HashSet};

use domain::league::{CompactMatchReport, CompetitionType, Fixture, MatchResult, league_points};
use domain::player::Position;
use domain::stats::StatsState;
use ofm_core::game::Game;
use ofm_core::player_wear::roll_injury;
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::worlds::{Scope, WorldSpec};

/// An injury that keeps a player out this many days or more is serious.
const SERIOUS_DAYS: u32 = 8;

#[derive(Default)]
struct Watch {
    matches: u64,
    goals: u64,
    injuries: u64,
    serious: u64,
    substitutions: u64,
    sides_that_lost_a_player: u64,
    points_of_those_sides: u64,
    /// Matches in which a side's goalkeepers together played fewer minutes than the match lasted.
    outfielder_in_goal: u64,
    /// The minutes each side's goalkeepers played, by fixture and club.
    keeper_minutes: HashMap<(String, String), u32>,
    /// Today's minutes, held until the day's end gives the players' positions.
    today: Vec<Minutes>,
}

struct Minutes {
    fixture_id: String,
    team_id: String,
    player_id: String,
    played: u8,
}

impl Watch {
    fn note(&mut self, game: &Game, fixture: &Fixture, result: &MatchResult) {
        let Some(report) = result.report.as_ref() else {
            return;
        };
        self.matches += 1;
        // Counted from the events: an abandoned match is awarded a score nobody played for.
        for scored in ["Goal", "PenaltyGoal"] {
            self.goals += events(report, scored).count() as u64;
        }
        self.substitutions += events(report, "Substitution").count() as u64;

        let mut hurt_sides = HashSet::new();
        for event in events(report, "Injury") {
            self.injuries += 1;
            let player = event.player_id.as_deref().unwrap_or_default();
            let dice = format!("post-match/injury/{}/{player}", fixture.id);
            let days = roll_injury(&mut game.rng_for(&dice, &fixture.date)).days_remaining;
            if days >= SERIOUS_DAYS {
                self.serious += 1;
                hurt_sides.insert(event.side.as_str());
            }
        }
        for side in hurt_sides {
            let (scored, conceded) = if side == "Home" {
                (result.home_goals, result.away_goals)
            } else {
                (result.away_goals, result.home_goals)
            };
            self.sides_that_lost_a_player += 1;
            self.points_of_those_sides += u64::from(league_points(scored, conceded));
        }

        let without_a_keeper = [&fixture.home_team_id, &fixture.away_team_id]
            .into_iter()
            .filter_map(|team| {
                self.keeper_minutes
                    .get(&(fixture.id.clone(), team.clone()))
                    .copied()
            })
            .any(|minutes| minutes < u32::from(report.total_minutes));
        self.outfielder_in_goal += u64::from(without_a_keeper);
    }
}

fn events<'a>(
    report: &'a CompactMatchReport,
    event_type: &'a str,
) -> impl Iterator<Item = &'a domain::league::CompactMatchEvent> {
    report
        .events
        .iter()
        .filter(move |event| event.event_type == event_type)
}

impl SeasonObserver for Watch {
    fn on_stats_captured(&mut self, stats: &StatsState) {
        self.today.extend(stats.player_matches().map(|row| Minutes {
            fixture_id: row.fixture_id.to_string(),
            team_id: row.team_id.to_string(),
            player_id: row.player_id.to_string(),
            played: row.minutes_played,
        }));
    }

    fn on_day_end(&mut self, game: &Game, _season: u32, _day: u32) {
        if self.today.is_empty() {
            return;
        }
        let keepers: HashSet<&str> = game
            .players
            .iter()
            .filter(|player| player.natural_position == Position::Goalkeeper)
            .map(|player| player.id.as_str())
            .collect();
        for row in self.today.drain(..) {
            let minutes = self
                .keeper_minutes
                .entry((row.fixture_id, row.team_id))
                .or_default();
            if keepers.contains(row.player_id.as_str()) {
                *minutes += u32::from(row.played);
            }
        }
    }

    fn on_before_rollover(&mut self, game: &Game, _season: u32) {
        for fixture in game
            .competitions
            .iter()
            .filter(|competition| competition.kind != CompetitionType::InternationalNation)
            .flat_map(|competition| &competition.fixtures)
        {
            if let Some(result) = fixture.result.as_ref() {
                self.note(game, fixture, result);
            }
        }
    }
}

/// Given the shipped world with every competition played,
/// When one season is played,
/// Then one line reports its serious injuries, substitutions, matches with an outfield player in
/// goal, goals, and the points of a side that lost a player to a serious injury.
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn serious_injuries_in_the_shipped_world() {
    let seeds: Vec<u64> = match std::env::var("OUTCOME_SEED") {
        Ok(seed) => vec![seed.parse().expect("OUTCOME_SEED is a number")],
        Err(_) => vec![1, 2],
    };
    for seed in seeds {
        let spec = WorldSpec::shipped(seed).with_scope(Scope::Everything);
        let mut game = spec.build().expect("the world builds");
        let mut watch = Watch::default();
        run_seasons(&mut game, RunOptions::seasons(1), &mut watch).expect("the season plays");
        let per_match = |count: u64| count as f64 / watch.matches.max(1) as f64;
        println!(
            "INJURED_OFF seed {seed}: matches {} | injuries {} ({:.4} per match) | serious {} ({:.4} per match) | substitutions {:.3} per match | matches with an outfielder in goal {} | goals {:.4} per match | sides that lost a player {} taking {:.3} points per match",
            watch.matches,
            watch.injuries,
            per_match(watch.injuries),
            watch.serious,
            per_match(watch.serious),
            per_match(watch.substitutions),
            watch.outfielder_in_goal,
            per_match(watch.goals),
            watch.sides_that_lost_a_player,
            watch.points_of_those_sides as f64 / watch.sides_that_lost_a_player.max(1) as f64,
        );
    }
}
