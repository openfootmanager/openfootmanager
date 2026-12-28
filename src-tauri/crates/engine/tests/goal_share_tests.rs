//! Who scores: a goal in open play can come from every outfield line, and a lone striker is not
//! the only player who shoots. `SHOT_WEIGHT_*` in `shared.rs` gives the source of the shares.

use std::collections::HashMap;

use engine::live_match::LiveMatchState;
use engine::{EventType, MatchConfig, Position, Side, TeamData};
use rand::SeedableRng;
use rand::rngs::StdRng;

mod common;
use common::equal_side;

const SEEDS: u64 = 2000;

/// An equal side in a shape given as defenders and midfielders; the rest are forwards.
fn side_in(prefix: &str, formation: &str, defenders: usize, midfielders: usize) -> TeamData {
    let mut side = equal_side(prefix);
    side.formation = formation.to_string();
    for (index, player) in side.players.iter_mut().enumerate().skip(1) {
        player.position = if index <= defenders {
            Position::Defender
        } else if index <= defenders + midfielders {
            Position::Midfielder
        } else {
            Position::Forward
        };
    }
    side
}

/// The home side's open-play goals over every seed, as (scorer, assister).
fn home_goals(home: &TeamData) -> Vec<(String, String)> {
    let mut goals = Vec::new();
    for seed in 0..SEEDS {
        let mut state = LiveMatchState::new(
            home.clone(),
            equal_side("a"),
            MatchConfig::default(),
            vec![],
            vec![],
            false,
        );
        let mut rng = StdRng::seed_from_u64(seed);
        loop {
            let minute = state.step_minute(&mut rng);
            for event in minute.events {
                if event.event_type == EventType::Goal && event.side == Side::Home {
                    goals.push((
                        event.player_id.expect("a goal has a scorer"),
                        event.secondary_player_id.unwrap_or_default(),
                    ));
                }
            }
            if minute.is_finished {
                break;
            }
        }
    }
    assert!(goals.len() > 1500, "only {} goals to look at", goals.len());
    goals
}

/// The share of the goals each line scored.
fn shares(home: &TeamData) -> HashMap<String, f64> {
    let goals = home_goals(home);
    let mut shares = HashMap::new();
    for (scorer, _) in &goals {
        let player = home.players.iter().find(|player| &player.id == scorer);
        let line = format!("{:?}", player.expect("the scorer is in the side").position);
        *shares.entry(line).or_insert(0.0) += 1.0 / goals.len() as f64;
    }
    shares
}

/// Given a side of equal players with one striker,
/// When its open-play goals are counted over many matches,
/// Then he scores the most of anybody and still well under half of them.
#[test]
fn a_lone_striker_does_not_score_every_goal() {
    let shares = shares(&side_in("h", "4-5-1", 4, 5));
    let striker = shares["Forward"];
    assert!((0.33..0.44).contains(&striker), "{striker:.2} of the goals");
}

/// Given a 4-4-2 of equal players,
/// When its open-play goals are counted over many matches,
/// Then midfielders and defenders score a share of them and the forwards most.
#[test]
fn midfielders_and_defenders_score_too() {
    let shares = shares(&side_in("h", "4-4-2", 4, 4));
    let share = |line: &str| shares.get(line).copied().unwrap_or(0.0);
    assert!((0.54..0.66).contains(&share("Forward")), "{shares:?}");
    assert!((0.24..0.36).contains(&share("Midfielder")), "{shares:?}");
    assert!((0.07..0.15).contains(&share("Defender")), "{shares:?}");
}

/// Given a side with outfield players on the pitch,
/// When it shoots in open play,
/// Then its goalkeeper never scores.
#[test]
fn a_goalkeeper_does_not_score_in_open_play() {
    let shares = shares(&side_in("h", "4-4-2", 4, 4));
    assert!(!shares.contains_key("Goalkeeper"), "{shares:?}");
}

/// Given a side whose midfielders both score and assist,
/// When its open-play goals are counted over many matches,
/// Then nobody is given the assist for his own goal.
#[test]
fn nobody_assists_his_own_goal() {
    let goals = home_goals(&side_in("h", "4-5-1", 4, 5));
    let own_assists = goals.iter().filter(|(by, from)| by == from).count();
    assert_eq!(own_assists, 0, "of {} goals", goals.len());
}
