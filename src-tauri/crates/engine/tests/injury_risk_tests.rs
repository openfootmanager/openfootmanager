//! A foul leaves somebody hurt as often as the match's injury probability times the injury risk of
//! whoever it might be, in both engines, and it might be anyone on the pitch.

use engine::live_match::LiveMatchState;
use engine::{
    EventType, MatchConfig, MatchEvent, PlayStyle, PlayerData, PlayerRole, Position, Side,
    TacticsConfig, TeamData, simulate_with_rng,
};
use rand::SeedableRng;
use rand::rngs::StdRng;

mod play;
use play::play_minute;

const SEEDS: u64 = 400;

fn player(id: &str, position: Position, injury_risk: f64) -> PlayerData {
    PlayerData {
        id: id.to_string(),
        name: id.to_string(),
        position,
        ovr: 70,
        condition: 100,
        fitness: 100,
        injury_risk,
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

/// A 4-4-2 whose every player carries `injury_risk`.
fn side(id: &str, injury_risk: f64) -> TeamData {
    let mut players = vec![player(
        &format!("{id}_gk"),
        Position::Goalkeeper,
        injury_risk,
    )];
    for (position, count) in [
        (Position::Defender, 4),
        (Position::Midfielder, 4),
        (Position::Forward, 2),
    ] {
        for index in 0..count {
            players.push(player(
                &format!("{id}_{position:?}{index}"),
                position,
                injury_risk,
            ));
        }
    }
    TeamData {
        id: id.to_string(),
        name: id.to_string(),
        formation: "4-4-2".to_string(),
        play_style: PlayStyle::Balanced,
        tactics: TacticsConfig::default(),
        players,
    }
}

/// A higher injury probability than the default, so the counts carry signal at few seeds.
fn config() -> MatchConfig {
    MatchConfig {
        injury_probability: 0.1,
        ..MatchConfig::default()
    }
}

#[derive(Clone, Copy)]
enum Engine {
    Live,
    Instant,
}

/// The side and the id of everyone hurt in the matches of `home` against `away`.
fn hurt_in(engine: Engine, home: &TeamData, away: &TeamData) -> Vec<(Side, String)> {
    let mut hurt = Vec::new();
    let mut note = |events: &[MatchEvent]| {
        for event in events {
            if event.event_type == EventType::Injury {
                hurt.push((event.side, event.player_id.clone().unwrap_or_default()));
            }
        }
    };
    for seed in 0..SEEDS {
        let mut rng = StdRng::seed_from_u64(seed);
        match engine {
            Engine::Live => {
                let (home, away) = (home.clone(), away.clone());
                let mut state = LiveMatchState::new(home, away, config(), vec![], vec![], false);
                loop {
                    let minute = play_minute(&mut state, &mut rng);
                    note(&minute.events);
                    if minute.is_finished {
                        break;
                    }
                }
            }
            Engine::Instant => note(&simulate_with_rng(home, away, &config(), &mut rng).events),
        }
    }
    hurt
}

/// Injuries of the home side (risk 3.0) over those of the away side (risk 1.0). About 1,200 to
/// 400, so the ratio's standard error is about 6% and the tests' bands are four of them wide.
fn injury_ratio(engine: Engine) -> f64 {
    let hurt = hurt_in(engine, &side("h", 3.0), &side("a", 1.0));
    let of = |side: Side| {
        hurt.iter()
            .filter(|(hurt_side, _)| *hurt_side == side)
            .count() as f64
    };
    of(Side::Home) / of(Side::Away)
}

/// Given a side whose players carry three times the injury risk of an otherwise identical side,
/// When they play in the live engine,
/// Then it has about three times the injuries.
#[test]
fn a_player_with_three_times_the_risk_is_injured_about_three_times_as_often_live() {
    let ratio = injury_ratio(Engine::Live);
    assert!((2.3..=3.9).contains(&ratio), "ratio {ratio:.2}");
}

/// Given the same sides in the instant engine (sim-bench and the sim lab),
/// When they play,
/// Then it has about three times the injuries there too.
#[test]
fn a_player_with_three_times_the_risk_is_injured_about_three_times_as_often_instant() {
    let ratio = injury_ratio(Engine::Instant);
    assert!((2.3..=3.9).contains(&ratio), "ratio {ratio:.2}");
}

/// Every line has somebody hurt, and each is recorded for the side he plays for. Of about 800
/// injuries some 40 are goalkeepers', the fewest of any line.
fn assert_every_line_is_hurt(engine: Engine) {
    let hurt = hurt_in(engine, &side("h", 1.0), &side("a", 1.0));
    for line in ["_gk", "_Defender", "_Midfielder", "_Forward"] {
        let count = hurt.iter().filter(|(_, id)| id.contains(line)).count();
        assert!(count > 10, "{count} hurt in {line}");
    }
    for (side, id) in &hurt {
        assert_eq!(*side == Side::Home, id.starts_with("h_"), "{id}");
    }
}

/// Given two equal sides,
/// When they play many matches in the live engine,
/// Then goalkeepers and defenders are hurt as well as midfielders and forwards.
#[test]
fn players_of_every_line_are_hurt_live() {
    assert_every_line_is_hurt(Engine::Live);
}

/// Given the same sides in the instant engine,
/// When they play many matches,
/// Then players of every line are hurt there too.
#[test]
fn players_of_every_line_are_hurt_instant() {
    assert_every_line_is_hurt(Engine::Instant);
}

/// Given a player saved before injury risk existed, with no `injury_risk` field,
/// When the player is read back,
/// Then the player carries the match's own injury probability: a risk of 1.0.
#[test]
fn a_player_without_an_injury_risk_reads_as_the_matchs_own_probability() {
    let mut json = serde_json::to_value(player("p", Position::Forward, 2.5)).expect("serialises");
    json.as_object_mut()
        .expect("a player is an object")
        .remove("injury_risk");
    let read: PlayerData = serde_json::from_value(json).expect("an older player still reads");
    assert_eq!(read.injury_risk, 1.0);
}
