//! What injuries and sendings-off do to a season of the shipped world: how many injuries there are
//! in all and in each line, and the days they cost a club; how many cards and penalties; how often
//! a goalkeeper is lost and an outfield player stands in goal; how many matches are abandoned; how
//! many goals are scored and substitutions made; and the points taken by a side that lost a player
//! to a serious injury, or its goalkeeper.
//!
//! `OUTCOME_SEED=<n> cargo test --release --manifest-path src-tauri/Cargo.toml -p season-harness --test measure_injured_off -- --ignored --nocapture`
//!
//! Made to be run before and after a change to what an injury does to a match (#1843), so it reads
//! only what both sides of such a change record. An injury's length is rolled again from the dice
//! the match report uses, and a side counts as having lost a player when that roll is serious,
//! whether or not the match took the player off. A player's line is that of his natural position,
//! and a penalty counts once it is taken.

use std::collections::{HashMap, HashSet};

use domain::league::{
    CompactMatchReport, CompetitionType, Fixture, MATCH_ABANDONED_EVENT, MatchResult, league_points,
};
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
    lines: [LineCount; 4],
    clubs: HashSet<String>,
    /// Days out for every injury the matches gave. A player hurt twice in a match is out once.
    days_lost: u64,
    yellow_cards: u64,
    red_cards: u64,
    goalkeepers_sent_off: u64,
    penalties: u64,
    abandoned: u64,
    sides_that_lost_their_keeper: u64,
    points_of_sides_without_their_keeper: u64,
}

/// The injuries of one line's players.
#[derive(Default)]
struct LineCount {
    injuries: u64,
    serious: u64,
}

const LINES: [Position; 4] = [
    Position::Goalkeeper,
    Position::Defender,
    Position::Midfielder,
    Position::Forward,
];

/// Where each player plays, by id.
type PlayerLines<'a> = HashMap<&'a str, Position>;

struct Minutes {
    fixture_id: String,
    team_id: String,
    player_id: String,
    played: u8,
}

impl Watch {
    fn note(&mut self, game: &Game, lines: &PlayerLines, fixture: &Fixture, result: &MatchResult) {
        let Some(report) = result.report.as_ref() else {
            return;
        };
        self.matches += 1;
        for club in [&fixture.home_team_id, &fixture.away_team_id] {
            self.clubs.insert(club.clone());
        }
        let count = |types: &[&str]| {
            types
                .iter()
                .map(|event_type| events(report, event_type).count() as u64)
                .sum::<u64>()
        };
        // Counted from the events: an abandoned match is awarded a score nobody played for.
        self.goals += count(&["Goal", "PenaltyGoal"]);
        self.substitutions += count(&["Substitution"]);
        self.yellow_cards += count(&["YellowCard"]);
        self.red_cards += count(&RED_CARDS);
        self.penalties += count(&["PenaltyGoal", "PenaltyMiss"]);
        self.abandoned += u64::from(count(&[MATCH_ABANDONED_EVENT]) > 0);
        self.outfielder_in_goal +=
            u64::from(self.a_goal_was_kept_by_an_outfielder(fixture, report));

        let (hurt_sides, mut sides_without_their_keeper) =
            self.note_injuries(game, lines, fixture, report);
        for event in RED_CARDS.iter().flat_map(|card| events(report, card)) {
            let player = event.player_id.as_deref().unwrap_or_default();
            if lines.get(player) == Some(&Position::Goalkeeper) {
                self.goalkeepers_sent_off += 1;
                sides_without_their_keeper.insert(event.side.as_str());
            }
        }
        self.sides_that_lost_a_player += hurt_sides.len() as u64;
        self.points_of_those_sides += points_of(&hurt_sides, result);
        self.sides_that_lost_their_keeper += sides_without_their_keeper.len() as u64;
        self.points_of_sides_without_their_keeper += points_of(&sides_without_their_keeper, result);
    }

    /// Counts a match's injuries. Returns the sides that had a player badly hurt, and those whose
    /// goalkeeper was.
    fn note_injuries<'a>(
        &mut self,
        game: &Game,
        lines: &PlayerLines,
        fixture: &Fixture,
        report: &'a CompactMatchReport,
    ) -> (HashSet<&'a str>, HashSet<&'a str>) {
        let mut hurt_sides = HashSet::new();
        let mut sides_without_their_keeper = HashSet::new();
        let mut already_out = HashSet::new();
        for event in events(report, "Injury") {
            let player = event.player_id.as_deref().unwrap_or_default();
            let dice = format!("post-match/injury/{}/{player}", fixture.id);
            let days = roll_injury(&mut game.rng_for(&dice, &fixture.date)).days_remaining;
            let serious = days >= SERIOUS_DAYS;
            self.injuries += 1;
            self.serious += u64::from(serious);
            if already_out.insert(player) {
                self.days_lost += u64::from(days);
            }
            let line = lines.get(player);
            if let Some(index) = LINES.iter().position(|group| Some(group) == line) {
                self.lines[index].injuries += 1;
                self.lines[index].serious += u64::from(serious);
            }
            if serious {
                hurt_sides.insert(event.side.as_str());
                if line == Some(&Position::Goalkeeper) {
                    sides_without_their_keeper.insert(event.side.as_str());
                }
            }
        }
        (hurt_sides, sides_without_their_keeper)
    }

    fn a_goal_was_kept_by_an_outfielder(
        &self,
        fixture: &Fixture,
        report: &CompactMatchReport,
    ) -> bool {
        [&fixture.home_team_id, &fixture.away_team_id]
            .into_iter()
            .filter_map(|team| {
                self.keeper_minutes
                    .get(&(fixture.id.clone(), team.clone()))
                    .copied()
            })
            .any(|minutes| minutes < u32::from(report.total_minutes))
    }

    fn print(&self, seed: u64) {
        let per_match = |count: u64| count as f64 / self.matches.max(1) as f64;
        let per_thousand = |count: u64| 1000.0 * per_match(count);
        println!(
            "INJURED_OFF seed {seed}: matches {} | injuries {} ({:.4} per match) | serious {} ({:.4} per match) | substitutions {:.3} per match | matches with an outfielder in goal {} | goals {:.4} per match | sides that lost a player {} taking {:.3} points per match",
            self.matches,
            self.injuries,
            per_match(self.injuries),
            self.serious,
            per_match(self.serious),
            per_match(self.substitutions),
            self.outfielder_in_goal,
            per_match(self.goals),
            self.sides_that_lost_a_player,
            self.points_of_those_sides as f64 / self.sides_that_lost_a_player.max(1) as f64,
        );
        for (line, count) in LINES.iter().zip(&self.lines) {
            println!(
                "INJURED_LINE seed {seed}: {line:?} | injuries {} ({:.4} per match) | serious {} ({:.4} per match)",
                count.injuries,
                per_match(count.injuries),
                count.serious,
                per_match(count.serious),
            );
        }
        println!(
            "INJURED_CARDS seed {seed}: yellow cards {:.3} per match | red cards {} ({:.4} per match) | goalkeepers sent off {} ({:.3} per 1000 matches) | penalties taken {} ({:.4} per match)",
            per_match(self.yellow_cards),
            self.red_cards,
            per_match(self.red_cards),
            self.goalkeepers_sent_off,
            per_thousand(self.goalkeepers_sent_off),
            self.penalties,
            per_match(self.penalties),
        );
        println!(
            "INJURED_KEEPER seed {seed}: matches with an outfielder in goal {:.3} per 1000 | matches abandoned {} ({:.3} per 1000) | days lost to match injuries {:.1} per club, {} clubs | sides that lost their goalkeeper {} taking {:.3} points per match",
            per_thousand(self.outfielder_in_goal),
            self.abandoned,
            per_thousand(self.abandoned),
            self.days_lost as f64 / self.clubs.len().max(1) as f64,
            self.clubs.len(),
            self.sides_that_lost_their_keeper,
            self.points_of_sides_without_their_keeper as f64
                / self.sides_that_lost_their_keeper.max(1) as f64,
        );
    }
}

/// A sending-off is one of these two events, never both.
const RED_CARDS: [&str; 2] = ["RedCard", "SecondYellow"];

/// The league points the match gave `sides`, each `Home` or `Away`.
fn points_of(sides: &HashSet<&str>, result: &MatchResult) -> u64 {
    sides
        .iter()
        .map(|side| {
            let (scored, conceded) = if *side == "Home" {
                (result.home_goals, result.away_goals)
            } else {
                (result.away_goals, result.home_goals)
            };
            u64::from(league_points(scored, conceded))
        })
        .sum()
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
        let lines: PlayerLines = game
            .players
            .iter()
            .map(|player| {
                let line = player.natural_position.to_group_position();
                (player.id.as_str(), line)
            })
            .collect();
        for fixture in game
            .competitions
            .iter()
            .filter(|competition| competition.kind != CompetitionType::InternationalNation)
            .flat_map(|competition| &competition.fixtures)
        {
            if let Some(result) = fixture.result.as_ref() {
                self.note(game, &lines, fixture, result);
            }
        }
    }
}

/// Given the shipped world with every competition played,
/// When one season is played,
/// Then its lines report the injuries in all and by line, the cards and penalties, what became of
/// the goals left without their keeper, and the points of the sides that lost somebody.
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
        watch.print(seed);
    }
}
