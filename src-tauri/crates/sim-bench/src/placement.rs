//! Placement sweep: what standing one starter somewhere on the pitch does to a match.
//!
//! A manager can stand a slot of his eleven at a spot, and the spot's depth gives its starter a
//! share of each line's work (`PlayerData::line_presence`). Only the user's club ever does it, so
//! the lever has to be measured: each scenario plays every match twice from the same seed, once
//! with nobody placed and once with one home starter placed, and tabulates the results and who
//! took the side's shots and passes. The two squads are drawn afresh for every match, so that
//! what is measured is the placement and not one drawn striker being a better finisher than the
//! other: a single drawn squad moved the first scenario's win rate by several points by itself.
//!
//! The matches are live ones, as the game plays them: an eleven and a bench each. The away side is
//! run by `ai_decide`. The home side stands for the user's and is left alone, in both arms, so the
//! placement is the only thing that differs and no change of shape clears it part-way through.
//!
//! The shares are given as the engine takes them, with the depth they stand for in the label. The
//! rule that turns a depth into shares is the game's (`ofm_core::pitch_spot::line_presence`), and
//! this tool sees the engine alone.

use std::collections::HashMap;

use engine::ai::{ai_decide, AiPersonality, AiProfile};
use engine::{
    LiveMatchState, MatchConfig, MatchReport, PlayStyle, PlayerData, Position, Side, TeamData,
};
use rand::rngs::StdRng;
use rand::SeedableRng;

use crate::builder::{build_squad_with_bench, place, shift_rating};

/// How much weaker the bench is than the eleven, as in the A/B mode.
const BENCH_PENALTY: u8 = 5;

/// One placement to measure: a starter of the home side, and what he is given.
struct Scenario {
    name: &'static str,
    formation: &'static str,
    /// The starter, as his place in the eleven: the keeper is 0, then the lines in order.
    starter: usize,
    /// Points added to every attribute of his, in both arms: a weak link or a star.
    rating_shift: i8,
    /// His share of each line's work when placed: goalkeeper, defence, midfield, attack.
    presence: [f64; 4],
}

/// In a 4-4-2 the eleven is the keeper, defenders 1 to 4, midfielders 5 to 8, strikers 9 and 10.
/// In a 4-5-1 the lone striker is 10.
const SCENARIOS: [Scenario; 6] = [
    Scenario {
        name: "4-4-2, a striker in midfield (depth 60)",
        formation: "4-4-2",
        starter: 9,
        rating_shift: 0,
        presence: [0.0, 0.0, 1.0, 0.0],
    },
    Scenario {
        name: "4-5-1, the striker between the lines (depth 66)",
        formation: "4-5-1",
        starter: 10,
        rating_shift: 0,
        presence: [0.0, 0.0, 0.75, 0.25],
    },
    Scenario {
        name: "4-4-2, a weak centre-back (-15) in midfield (depth 50)",
        formation: "4-4-2",
        starter: 2,
        rating_shift: -15,
        presence: [0.0, 0.0, 1.0, 0.0],
    },
    Scenario {
        name: "4-4-2, a centre midfielder pushed up (depth 68)",
        formation: "4-4-2",
        starter: 6,
        rating_shift: 0,
        presence: [0.0, 0.0, 0.5, 0.5],
    },
    Scenario {
        name: "4-4-2, a star midfielder (+15) pushed up (depth 68)",
        formation: "4-4-2",
        starter: 6,
        rating_shift: 15,
        presence: [0.0, 0.0, 0.5, 0.5],
    },
    // The game refuses this one (it leaves the attack with nobody in it). It is here to show what
    // the refusal prevents: the engine hands the empty line back to him on top of his new share.
    Scenario {
        name: "4-5-1, the striker wholly in midfield (depth 60): REFUSED IN THE GAME",
        formation: "4-5-1",
        starter: 10,
        rating_shift: 0,
        presence: [0.0, 0.0, 1.0, 0.0],
    },
];

/// What one arm of a scenario added up to over its matches.
#[derive(Default)]
struct ArmTotals {
    games: u32,
    wins: u32,
    draws: u32,
    goals_for: u64,
    goals_against: u64,
    shots: u64,
    passes: u64,
    starter_shots: u64,
    starter_passes: u64,
    /// The side's shots by the line of the player who took them: defence, midfield, attack.
    shots_by_line: [u64; 3],
}

impl ArmTotals {
    fn add(&mut self, report: &MatchReport, home: &TeamData, starter_id: &str) {
        self.games += 1;
        match report.home_goals.cmp(&report.away_goals) {
            std::cmp::Ordering::Greater => self.wins += 1,
            std::cmp::Ordering::Equal => self.draws += 1,
            std::cmp::Ordering::Less => {}
        }
        self.goals_for += u64::from(report.home_goals);
        self.goals_against += u64::from(report.away_goals);
        let lines: HashMap<&str, Position> = home
            .players
            .iter()
            .map(|player| (player.id.as_str(), player.position))
            .collect();
        for (id, stats) in &report.player_stats {
            let Some(line) = lines.get(id.as_str()) else {
                continue;
            };
            let (shots, passes) = (u64::from(stats.shots), u64::from(stats.passes_completed));
            self.shots += shots;
            self.passes += passes;
            if id == starter_id {
                self.starter_shots += shots;
                self.starter_passes += passes;
            }
            match line {
                Position::Defender => self.shots_by_line[0] += shots,
                Position::Midfielder => self.shots_by_line[1] += shots,
                Position::Forward => self.shots_by_line[2] += shots,
                Position::Goalkeeper => {}
            }
        }
    }

    fn win_pct(&self) -> f64 {
        percent(u64::from(self.wins), u64::from(self.games))
    }
}

fn percent(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        part as f64 / whole as f64 * 100.0
    }
}

/// Plays one live match: the away side run by the AI, the home side left as it was sent out.
fn play(
    home: &(TeamData, Vec<PlayerData>),
    away: &(TeamData, Vec<PlayerData>),
    config: &MatchConfig,
    seed: u64,
) -> MatchReport {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut state = LiveMatchState::new(
        home.0.clone(),
        away.0.clone(),
        config.clone(),
        home.1.clone(),
        away.1.clone(),
        false,
    );
    let profile = AiProfile {
        reputation: 500,
        experience: 50,
        personality: AiPersonality::Pragmatist,
    };
    // Bounded so a phase-machine bug in the engine cannot hang the bench.
    for _ in 0..200 {
        if state.is_finished() {
            break;
        }
        state.step_minute(&mut rng);
        for command in ai_decide(&state, Side::Away, &profile, &mut rng) {
            // A refused command changed nothing, which is all this sweep needs of it.
            let _refused = state.apply_command(command);
        }
    }
    state.into_report()
}

/// The two squads of a scenario with nobody placed, and the home side again with its starter
/// placed. The two home sides are the same players: the placement is all that differs.
fn squads(scenario: &Scenario, rating: u8, seed: u64) -> [(TeamData, Vec<PlayerData>); 3] {
    let mut rng = StdRng::seed_from_u64(seed.wrapping_add(0xDEAD_BEEF));
    let mut unplaced = build_squad_with_bench(
        "home",
        "Home FC",
        rating,
        BENCH_PENALTY,
        PlayStyle::Balanced,
        scenario.formation,
        &mut rng,
    );
    let away = build_squad_with_bench(
        "away",
        "Away FC",
        rating,
        BENCH_PENALTY,
        PlayStyle::Balanced,
        scenario.formation,
        &mut rng,
    );
    shift_rating(&mut unplaced.0, scenario.starter, scenario.rating_shift);
    let mut placed = unplaced.clone();
    place(&mut placed.0, scenario.starter, scenario.presence);
    [unplaced, placed, away]
}

fn measure(
    scenario: &Scenario,
    config: &MatchConfig,
    games: u32,
    seed: u64,
    rating: u8,
) -> [ArmTotals; 2] {
    let mut totals = [ArmTotals::default(), ArmTotals::default()];
    for game in 0..games {
        let match_seed = seed.wrapping_add(u64::from(game));
        let [unplaced, placed, away] = squads(scenario, rating, match_seed);
        let starter_id = unplaced.0.players[scenario.starter].id.clone();
        for (arm, home) in [&unplaced, &placed].into_iter().enumerate() {
            let report = play(home, &away, config, match_seed);
            totals[arm].add(&report, &home.0, &starter_id);
        }
    }
    totals
}

pub fn run(config: &MatchConfig, games: u32, seed: Option<u64>, rating: u8) {
    let seed = seed.unwrap_or(42);
    eprintln!(
        "Placement sweep: {games} live matches per arm, both sides rated {rating} (seed: {seed})…"
    );
    let rule = "─".repeat(108);
    println!("{rule}");
    println!(
        "{:<10} {:>6} {:>6} {:>6} {:>6} {:>6} {:>7}  {:>9} {:>10}  {:>20}",
        "home side",
        "win%",
        "draw%",
        "loss%",
        "GF",
        "GA",
        "shots",
        "his shots",
        "his passes",
        "shots DEF/MID/FWD %"
    );
    for scenario in &SCENARIOS {
        let [unplaced, placed] = measure(scenario, config, games, seed, rating);
        println!("{rule}");
        println!("{}", scenario.name);
        for (label, arm) in [("unplaced", &unplaced), ("placed", &placed)] {
            let per_game = |total: u64| total as f64 / f64::from(arm.games.max(1));
            println!(
                "{:<10} {:>6.1} {:>6.1} {:>6.1} {:>6.2} {:>6.2} {:>7.2}  {:>8.1}% {:>9.1}%  {:>6.1} /{:>5.1} /{:>5.1}",
                label,
                arm.win_pct(),
                percent(u64::from(arm.draws), u64::from(arm.games)),
                percent(u64::from(arm.games - arm.wins - arm.draws), u64::from(arm.games)),
                per_game(arm.goals_for),
                per_game(arm.goals_against),
                per_game(arm.shots),
                percent(arm.starter_shots, arm.shots),
                percent(arm.starter_passes, arm.passes),
                percent(arm.shots_by_line[0], arm.shots),
                percent(arm.shots_by_line[1], arm.shots),
                percent(arm.shots_by_line[2], arm.shots),
            );
        }
        println!(
            "placing him moves the home win rate by {:+.1} points",
            placed.win_pct() - unplaced.win_pct()
        );
    }
    println!("{rule}");
}

#[cfg(test)]
mod tests {
    use super::*;

    const STRIKER_IN_MIDFIELD: &Scenario = &SCENARIOS[0];
    const WEAK_CENTRE_BACK: &Scenario = &SCENARIOS[2];

    /// Given a scenario that stands a striker of a 4-4-2 in midfield
    /// When its squads are built
    /// Then the two home sides are the same players, the placed one's striker carries the
    ///      scenario's shares and the unplaced one's carries none, and nobody else is placed.
    #[test]
    fn the_two_arms_differ_only_by_the_placement() {
        let [unplaced, placed, _away] = squads(STRIKER_IN_MIDFIELD, 70, 7);

        assert_eq!(unplaced.0.players.len(), 11);
        for (slot, (before, after)) in unplaced.0.players.iter().zip(&placed.0.players).enumerate()
        {
            assert_eq!(before.id, after.id);
            assert_eq!(before.shooting, after.shooting);
            assert!(before.line_presence.is_none());
            let expected =
                (slot == STRIKER_IN_MIDFIELD.starter).then_some(STRIKER_IN_MIDFIELD.presence);
            assert_eq!(after.line_presence, expected);
        }
        assert_eq!(
            unplaced.0.players[STRIKER_IN_MIDFIELD.starter].position,
            Position::Forward
        );
    }

    /// Given the scenario with a centre-back 15 points weaker than the squad it is built from
    /// When its squads are built
    /// Then he is weaker in both arms than the same squad built without the scenario's shift,
    ///      and he is a defender: the weak link is there whether or not he is placed.
    #[test]
    fn a_rating_shift_applies_to_both_arms() {
        let [unplaced, placed, _away] = squads(WEAK_CENTRE_BACK, 70, 7);
        let level = Scenario {
            rating_shift: 0,
            ..SCENARIOS[2]
        };
        let [as_built, _, _] = squads(&level, 70, 7);
        let slot = WEAK_CENTRE_BACK.starter;

        assert_eq!(unplaced.0.players[slot].position, Position::Defender);
        assert!(unplaced.0.players[slot].defending < as_built.0.players[slot].defending);
        assert_eq!(
            unplaced.0.players[slot].defending,
            placed.0.players[slot].defending
        );
    }

    /// Given a striker of a 4-4-2 stood wholly in midfield, and the same side unplaced
    /// When both arms are played over the same forty seeds
    /// Then each arm counts forty matches, and the placed striker takes a smaller share of his
    ///      side's shots than he does unplaced: the sweep measures what the placement moves.
    #[test]
    fn a_striker_stood_in_midfield_takes_fewer_of_his_sides_shots() {
        let [unplaced, placed] = measure(STRIKER_IN_MIDFIELD, &MatchConfig::default(), 40, 11, 70);

        assert_eq!((unplaced.games, placed.games), (40, 40));
        assert!(unplaced.shots > 0 && placed.shots > 0);
        assert!(
            percent(placed.starter_shots, placed.shots)
                < percent(unplaced.starter_shots, unplaced.shots)
        );
    }
}
