//! Players and sides for the engine's unit tests that pin an exact figure: every attribute is
//! the same, so a figure moves only by what a test changes.

use rand::Rng;

use crate::live_match::{LiveMatchState, MinuteResult};
use crate::types::{
    MatchConfig, PlayStyle, PlayerData, PlayerRole, Position, Side, TacticsConfig, TeamData,
};

pub(crate) fn player(id: &str, position: Position) -> PlayerData {
    PlayerData {
        id: id.to_string(),
        name: id.to_string(),
        position,
        ovr: 70,
        condition: 100,
        fitness: 100,
        injury_risk: 1.0,
        line_familiarity: [1.0; 4],
        morale_factor: 1.0,
        pace: 70,
        stamina: 70,
        strength: 70,
        agility: 70,
        passing: 70,
        shooting: 70,
        tackling: 70,
        dribbling: 70,
        defending: 70,
        positioning: 70,
        vision: 70,
        decisions: 70,
        composure: 70,
        aggression: 70,
        teamwork: 70,
        leadership: 70,
        handling: 70,
        reflexes: 70,
        aerial: 70,
        traits: vec![],
        role: PlayerRole::Standard,
    }
}

/// A 4-4-2 of eleven equal players: `{prefix}_gk`, `_def0` to `_def3`, `_mid0` to `_mid3` and
/// `_fwd0`, `_fwd1`, on the Standard role, Balanced, with neutral dials.
pub(crate) fn full_side(prefix: &str) -> TeamData {
    let line = |name: &str, count: usize, position: Position| -> Vec<PlayerData> {
        (0..count)
            .map(|index| player(&format!("{prefix}_{name}{index}"), position))
            .collect()
    };
    let mut players = vec![player(&format!("{prefix}_gk"), Position::Goalkeeper)];
    players.extend(line("def", 4, Position::Defender));
    players.extend(line("mid", 4, Position::Midfielder));
    players.extend(line("fwd", 2, Position::Forward));
    TeamData {
        id: prefix.to_string(),
        name: prefix.to_string(),
        formation: "4-4-2".to_string(),
        play_style: PlayStyle::Balanced,
        tactics: TacticsConfig::default(),
        players,
    }
}

/// Both forwards shoot at 70. The first is calmer and the second makes better decisions.
pub(crate) fn side_with_two_penalty_takers() -> TeamData {
    let mut home = full_side("h");
    home.players[9].composure = 90;
    home.players[9].decisions = 30;
    home.players[10].composure = 30;
    home.players[10].decisions = 90;
    home
}

/// Whether two figures are the same to within rounding.
pub(crate) fn same(left: f64, right: f64) -> bool {
    (left - right).abs() < 1e-9
}

/// Equal sides with plenty of shots on target and no cards to change the eleven.
pub(crate) fn keeper_match_config() -> MatchConfig {
    MatchConfig {
        home_advantage: 1.0,
        fatigue_per_minute: 0.0,
        stoppage_time_max: 0,
        foul_probability: 0.0,
        yellow_card_probability: 0.0,
        penalty_probability: 1.0,
        shot_accuracy_base: 0.75,
        ..MatchConfig::default()
    }
}

/// Every foul in the box gives a penalty and a red card, and there are no others.
pub(crate) fn box_fouls_see_red() -> MatchConfig {
    MatchConfig {
        yellow_card_probability: 10.0,
        red_card_probability: 1.0,
        ..keeper_match_config()
    }
}

/// Plays a minute of a match nobody manages, after putting an outfielder in goal for a side whose
/// keeper is off. The twin of `play_minute` in `tests/play`, which cannot reach this crate's own
/// tests.
pub(crate) fn play_minute<R: Rng>(state: &mut LiveMatchState, rng: &mut R) -> MinuteResult {
    for side in [Side::Home, Side::Away] {
        if state.needs_a_keeper(side)
            && let Some(order) = state.order_a_stand_in(side)
        {
            state.apply_command(order).unwrap();
        }
    }
    state.step_minute(rng).unwrap()
}
