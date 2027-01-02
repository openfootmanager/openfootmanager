//! What a difference in skill is worth in the duels of midfield and the attacking third, in both
//! engines.

use engine::{
    EventType, LiveMatchState, MatchConfig, MatchEvent, PlayerData, Position, Side, TeamData, Zone,
    simulate_with_rng,
};
use rand::SeedableRng;
use rand::rngs::StdRng;

mod common;
mod play;

const SEEDS: u64 = 400;

/// An 80 beats a 70 by this much more than a 70 does: (80 / 70) to the fourth power.
const ODDS_OF_80_AGAINST_70: f64 = 1.706;

/// Room for the luck of `SEEDS` matches, about three standard errors. The plain ratio, 80 / 70, is
/// 1.14 and far outside it.
const TOLERANCE: f64 = 1.1;

/// Who is better, his side and line, what he gains, and the odds each zone should move by.
type Better = (&'static str, Side, Position, fn(&mut PlayerData), [f64; 2]);

/// Gives every man of `line` what `improve` does to him.
fn with_better(side: &mut TeamData, line: Position, improve: fn(&mut PlayerData)) {
    for player in side.players.iter_mut().filter(|one| one.position == line) {
        improve(player);
    }
}

/// The home side's won duels for each it lost, in midfield and in the attacking third. Half the
/// duels lost up front are cleared, not tackled, and are not counted.
fn duel_odds(events: &[MatchEvent]) -> [f64; 2] {
    let count = |side: Side, kinds: &[EventType], zone: Zone| {
        events
            .iter()
            .filter(|event| {
                event.side == side && event.zone == zone && kinds.contains(&event.event_type)
            })
            .count() as f64
    };
    let (midfield, third) = (Zone::Midfield, Zone::attacking_third(Side::Home));
    let stopped = [EventType::Tackle, EventType::Interception];
    [
        count(Side::Home, &[EventType::PassCompleted], midfield)
            / count(Side::Away, &stopped, midfield),
        count(Side::Home, &[EventType::Dribble], third)
            / count(Side::Home, &[EventType::DribbleTackled], third),
    ]
}

/// Every event of `SEEDS` matches between `home` and `away` on neutral ground.
fn play_all(home: &TeamData, away: &TeamData, live: bool) -> Vec<MatchEvent> {
    let config = MatchConfig {
        home_advantage: 1.0,
        ..MatchConfig::default()
    };
    (0..SEEDS)
        .flat_map(|seed| {
            let mut rng = StdRng::seed_from_u64(seed);
            if !live {
                return simulate_with_rng(home, away, &config, &mut rng).events;
            }
            let mut state = LiveMatchState::new(
                home.clone(),
                away.clone(),
                config.clone(),
                vec![],
                vec![],
                false,
            );
            while !state.is_finished() {
                play::play_minute(&mut state, &mut rng);
            }
            state.into_report().events
        })
        .collect()
}

/// Given two equal sides, and then one line of one of them rated 80 instead of 70 in its duel skills
/// When both engines play them
/// Then that line's duels go better by the fourth power of 80 / 70, and the other duels as before.
#[test]
fn a_difference_in_skill_counts_to_the_fourth_power_in_a_duel() {
    let better: [Better; 4] = [
        (
            "home midfielders on the ball",
            Side::Home,
            Position::Midfielder,
            |one| (one.dribbling, one.passing, one.vision, one.teamwork) = (80, 80, 80, 80),
            [ODDS_OF_80_AGAINST_70, 1.0],
        ),
        (
            "away midfielders off the ball",
            Side::Away,
            Position::Midfielder,
            |one| (one.tackling, one.positioning, one.decisions, one.teamwork) = (80, 80, 80, 80),
            [1.0 / ODDS_OF_80_AGAINST_70, 1.0],
        ),
        (
            "home forwards on the ball",
            Side::Home,
            Position::Forward,
            |one| (one.dribbling, one.pace, one.agility, one.composure) = (80, 80, 80, 80),
            [1.0, ODDS_OF_80_AGAINST_70],
        ),
        (
            "away defenders off the ball",
            Side::Away,
            Position::Defender,
            |one| (one.defending, one.tackling, one.positioning, one.aerial) = (80, 80, 80, 80),
            [1.0, 1.0 / ODDS_OF_80_AGAINST_70],
        ),
    ];

    for live in [true, false] {
        let (home, away) = (common::equal_side("h"), common::equal_side("a"));
        let equal = duel_odds(&play_all(&home, &away, live));
        for (who, side, line, improve, expected) in &better {
            let (mut home, mut away) = (home.clone(), away.clone());
            let improved = if *side == Side::Home {
                &mut home
            } else {
                &mut away
            };
            with_better(improved, *line, *improve);

            let odds = duel_odds(&play_all(&home, &away, live));

            for zone in [0, 1] {
                let gain = odds[zone] / equal[zone];
                let off_by = gain / expected[zone];
                assert!(
                    (1.0 / TOLERANCE..TOLERANCE).contains(&off_by),
                    "{who}, live {live}, zone {zone}: {gain:.3} against {:.3}",
                    expected[zone]
                );
            }
        }
    }
}
