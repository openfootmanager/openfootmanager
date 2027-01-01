//! A club match injures its players by their match fitness, through the path the user's own live
//! match takes: the same step table that drives training and international-duty injuries. A player
//! it injures seriously leaves the match there and then (#1843).

use domain::date::Day;
use domain::league::{Fixture, FixtureCompetition, FixtureStatus, League, StandingEntry};
use domain::manager::Manager;
use domain::player::{Player, PlayerAttributes, Position};
use domain::team::Team;
use engine::{EventType, MatchPhase, MatchReport, MatchSnapshot, MinuteResult, Side};
use ofm_core::clock::GameClock;
use ofm_core::game::Game;
use ofm_core::live_match_manager::{self, MatchMode};
use ofm_core::turn::apply_played_match_with_capture;

const MATCHES: u64 = 300;
const EXHAUSTED: u8 = 20;
const FIT: u8 = 95;

fn attributes() -> PlayerAttributes {
    PlayerAttributes {
        pace: 65,
        stamina: 65,
        strength: 65,
        agility: 65,
        passing: 65,
        shooting: 65,
        tackling: 65,
        dribbling: 65,
        defending: 65,
        positioning: 65,
        vision: 65,
        decisions: 65,
        composure: 65,
        aggression: 65,
        teamwork: 65,
        leadership: 65,
        handling: 65,
        reflexes: 65,
        aerial: 65,
    }
}

/// Eighteen players, every one at match fitness `fitness`.
fn squad(team_id: &str, fitness: u8) -> Vec<Player> {
    let mut players = Vec::new();
    for (position, count) in [
        (Position::Goalkeeper, 2),
        (Position::Defender, 6),
        (Position::Midfielder, 6),
        (Position::Forward, 4),
    ] {
        for index in 0..count {
            let id = format!("{team_id}_{position:?}{index}");
            let mut player = Player::new(
                id.clone(),
                id.clone(),
                id,
                "1995-01-01".to_string(),
                "England".to_string(),
                position.clone(),
                attributes(),
            );
            player.team_id = Some(team_id.to_string());
            player.condition = 100;
            player.fitness = fitness;
            players.push(player);
        }
    }
    players
}

fn club(id: &str) -> Team {
    Team::new(
        id.to_string(),
        format!("{id} FC"),
        id[..3].to_uppercase(),
        "England".to_string(),
        "London".to_string(),
        "Stadium".to_string(),
        30_000,
    )
}

/// The user's club alpha, exhausted, at home to bravo, fit, with seed `seed`.
fn game(seed: u64) -> Game {
    let date = Day::from_ymd(2025, 6, 15).unwrap().noon().into();
    let mut manager = Manager::new(
        "mgr".to_string(),
        "Probe".to_string(),
        "Manager".to_string(),
        "1980-01-01".to_string(),
        "England".to_string(),
    );
    manager.hire("alpha".to_string());
    let mut players = squad("alpha", EXHAUSTED);
    players.extend(squad("bravo", FIT));
    let league = League {
        id: "league1".to_string(),
        name: "Test League".to_string(),
        season: 1,
        fixtures: vec![Fixture {
            id: "fix1".to_string(),
            matchday: 1,
            date: "2025-06-15".to_string(),
            home_team_id: "alpha".to_string(),
            away_team_id: "bravo".to_string(),
            competition: FixtureCompetition::League,
            status: FixtureStatus::Scheduled,
            result: None,
            ..Default::default()
        }],
        standings: vec![
            StandingEntry::new("alpha".to_string()),
            StandingEntry::new("bravo".to_string()),
        ],
        ..Default::default()
    };
    let mut game = Game::new(
        GameClock::new(date),
        manager,
        vec![club("alpha"), club("bravo")],
        players,
        vec![],
        vec![],
    );
    game.league = Some(league);
    game.seed = seed;
    game
}

/// Fouls and injuries each side suffered over every match, home first.
#[derive(Default)]
struct Suffered {
    fouls: [u32; 2],
    injuries: [u32; 2],
}

impl Suffered {
    /// Injuries per foul suffered, home over away.
    fn injury_rate_ratio(&self) -> f64 {
        let rate = |side: usize| f64::from(self.injuries[side]) / f64::from(self.fouls[side]);
        rate(0) / rate(1)
    }
}

fn index(side: Side) -> usize {
    match side {
        Side::Home => 0,
        Side::Away => 1,
    }
}

/// Given the user's exhausted club (match fitness 20) at home to a fit one (95), otherwise alike,
/// When their live matches are played out, as the user's own match is,
/// Then each foul the exhausted side suffers injures its player about 3.0 / 0.7 ≈ 4.3 times as
/// often as a foul on the fit side: the fitness table's bottom step against its top.
#[test]
fn an_exhausted_side_is_injured_more_often_in_a_club_match_than_a_fit_one() {
    let mut suffered = Suffered::default();
    for seed in 0..MATCHES {
        let mut session =
            live_match_manager::create_live_match(&game(seed), 0, MatchMode::Live, false)
                .expect("the fixture starts");
        session.run_to_completion().unwrap();
        for event in session.snapshot().events {
            match event.event_type {
                // A foul is recorded against the side that commits it.
                EventType::Foul => suffered.fouls[1 - index(event.side)] += 1,
                // An injury is recorded for the side whose player is hurt.
                EventType::Injury => suffered.injuries[index(event.side)] += 1,
                _ => {}
            }
        }
    }
    let ratio = suffered.injury_rate_ratio();
    assert!(
        (3.0..=6.0).contains(&ratio),
        "injuries per foul suffered, exhausted over fit, was {ratio:.2} \
         (fouls {:?}, injuries {:?})",
        suffered.fouls,
        suffered.injuries
    );
}

/// A player the match hurt: when it first did, and the days its result keeps him out.
struct Hurt {
    player_id: String,
    side: Side,
    minute: u8,
    days_out: u32,
}

/// A match with the AI in both dugouts, played to the end and its result applied.
struct Finished {
    last_look: MatchSnapshot,
    report: MatchReport,
    hurt: Vec<Hurt>,
}

fn finished_match(seed: u64) -> Finished {
    let mut game = game(seed);
    let mut session = live_match_manager::create_live_match(&game, 0, MatchMode::Spectator, false)
        .expect("the fixture starts");
    session.run_to_completion().unwrap();
    let last_look = session.snapshot();
    let report = session.match_state.into_report();
    apply_played_match_with_capture(&mut game, 0, ("alpha", "bravo"), &report, None, &mut |_| {});
    let mut hurt: Vec<Hurt> = Vec::new();
    for event in &report.events {
        let Some(player_id) = event.player_id.clone() else {
            continue;
        };
        if event.event_type != EventType::Injury || hurt.iter().any(|h| h.player_id == player_id) {
            continue;
        }
        let days_out = game
            .players
            .iter()
            .find(|player| player.id == player_id)
            .and_then(|player| player.injury.as_ref())
            .expect("the result injures whoever the match hurt")
            .days_remaining;
        hurt.push(Hurt {
            player_id,
            side: event.side,
            minute: event.minute,
            days_out,
        });
    }
    Finished {
        last_look,
        report,
        hurt,
    }
}

/// Given matches in which players are hurt,
/// When each is played and its result applied,
/// Then exactly those the result keeps out for 8 days or more had left the pitch, unless they had
///      been sent off: the match and the result agree on how bad each injury is.
#[test]
fn the_players_who_leave_the_pitch_are_those_the_result_injures_seriously() {
    let (mut serious, mut knocks) = (0, 0);
    for seed in 0..40 {
        let match_played = finished_match(seed);
        for hurt in &match_played.hurt {
            let went_off = match_played.last_look.injured_off.contains(&hurt.player_id);
            if hurt.days_out >= 8 {
                serious += 1;
                let sent_off = match_played.last_look.sent_off.contains(&hurt.player_id);
                assert!(went_off || sent_off, "seed {seed}: {}", hurt.player_id);
            } else {
                knocks += 1;
                assert!(!went_off, "seed {seed}: {}", hurt.player_id);
            }
        }
    }
    assert!(serious > 5 && knocks > 5, "{serious} serious, {knocks} not");
}

/// Given matches in which players are seriously hurt,
/// When the reports are drawn up,
/// Then each of them is credited with the minutes until he was hurt, and no more.
#[test]
fn a_seriously_injured_players_minutes_end_when_he_is_hurt() {
    let mut checked = 0;
    for seed in 0..40 {
        let match_played = finished_match(seed);
        for hurt in &match_played.hurt {
            let came_on = match_played
                .last_look
                .substitutions
                .iter()
                .find(|change| change.player_on_id == hurt.player_id)
                .map_or(0, |change| change.minute);
            if match_played.last_look.injured_off.contains(&hurt.player_id) {
                checked += 1;
                assert_eq!(
                    match_played.report.player_stats[&hurt.player_id].minutes_played,
                    hurt.minute - came_on,
                    "seed {seed}: {}",
                    hurt.player_id
                );
            }
        }
    }
    assert!(checked > 5, "only {checked} to look at");
}

/// Given matches in which players are seriously hurt with a few minutes left or more,
/// When the AI manages both sides,
/// Then it has brought somebody on for each of them, unless it had no substitution left when he was
///      hurt, or spent its last ones on others off injured.
#[test]
fn the_ai_replaces_every_seriously_injured_player_it_can() {
    let mut replaced = 0;
    for seed in 0..40 {
        let match_played = finished_match(seed);
        let look = &match_played.last_look;
        for hurt in &match_played.hurt {
            if !look.injured_off.contains(&hurt.player_id)
                || hurt.minute + 2 >= match_played.report.total_minutes
            {
                continue;
            }
            let was_replaced = look
                .substitutions
                .iter()
                .any(|change| change.player_off_id == hurt.player_id);
            let spent_without_him = look
                .substitutions
                .iter()
                .filter(|change| change.side == hurt.side && change.player_off_id != hurt.player_id)
                .filter(|change| {
                    change.minute < hurt.minute || look.injured_off.contains(&change.player_off_id)
                })
                .count();
            assert!(
                was_replaced || spent_without_him == usize::from(look.max_subs),
                "seed {seed}: nobody came on for {}, with {spent_without_him} substitutions spent",
                hurt.player_id
            );
            replaced += u32::from(was_replaced);
        }
    }
    assert!(replaced > 5, "only {replaced} replaced");
}

/// A match played in steps of more minutes than a half has: the minutes of each step, and the match
/// at its end. In a live one the manager plays on after every loss, with an outfielder in an empty
/// goal.
fn played_in_long_steps(seed: u64, mode: MatchMode) -> (Vec<Vec<MinuteResult>>, MatchSnapshot) {
    let mut session = live_match_manager::kick_off_live_match(&mut game(seed), 0, mode, false)
        .expect("the fixture starts");
    let mut steps = Vec::new();
    while !session.is_finished() {
        let order = session.match_state.order_a_stand_in(Side::Home);
        if let Some(order) = order.filter(|_| mode == MatchMode::Live) {
            session.apply_command(order).unwrap();
        }
        steps.push(session.step_many(500).unwrap());
    }
    (steps, session.snapshot())
}

fn is_an_interval_or_the_end(minute: &MinuteResult) -> bool {
    minute.is_finished || minute.phase == MatchPhase::HalfTime
}

/// Given live matches the user manages at home,
/// When each is played on in steps of more minutes than a half has,
/// Then every step ends in the minute a player of his own side was lost, at half-time, or with the
///      match.
#[test]
fn a_long_step_stops_at_the_minute_the_manager_loses_a_player() {
    let mut losses = 0;
    for seed in 0..20 {
        for minutes in played_in_long_steps(seed, MatchMode::Live).0 {
            let (last, earlier) = minutes.split_last().unwrap();
            assert!(
                earlier.iter().all(|minute| minute.incidents.is_empty()),
                "seed {seed}: played on past a loss"
            );
            assert!(
                !last.incidents.is_empty() || is_an_interval_or_the_end(last),
                "seed {seed}: stopped at minute {} for nothing",
                last.minute
            );
            for incident in &last.incidents {
                losses += 1;
                let his_own_loss = last.events.iter().any(|event| {
                    event.player_id.as_ref() == Some(&incident.player_id)
                        && event.side == Side::Home
                        && event.minute == last.minute
                        && matches!(
                            event.event_type,
                            EventType::Injury | EventType::RedCard | EventType::SecondYellow
                        )
                });
                assert!(
                    his_own_loss,
                    "seed {seed}: minute {} stopped for {}",
                    last.minute, incident.player_id
                );
            }
        }
    }
    assert!(losses > 0);
}

/// Given the same matches watched as a spectator, in which players are seriously hurt,
/// When each is played on in the same steps,
/// Then none stops for a player lost: every step ends at half-time or with the match.
#[test]
fn a_long_step_of_a_watched_match_stops_for_no_loss() {
    let mut seriously_hurt = 0;
    for seed in 0..20 {
        let (steps, at_the_end) = played_in_long_steps(seed, MatchMode::Spectator);
        seriously_hurt += at_the_end.injured_off.len();
        for minutes in steps {
            let last = minutes.last().unwrap();
            assert!(
                is_an_interval_or_the_end(last),
                "seed {seed}: stopped at minute {}",
                last.minute
            );
            assert!(
                minutes.iter().all(|minute| minute.incidents.is_empty()),
                "seed {seed}"
            );
        }
    }
    assert!(seriously_hurt > 0);
}

/// Given matches in which players are seriously hurt,
/// When each is played unwatched, and again watched ten minutes at a time,
/// Then the two reports are the same.
#[test]
fn a_match_with_a_serious_injury_is_the_same_watched_or_not() {
    let mut with_an_injury = 0;
    for seed in 0..20 {
        let unwatched = live_match_manager::play_unwatched_fixture(&mut game(seed), 0)
            .expect("the fixture plays")
            .report;
        let mut session = live_match_manager::kick_off_live_match(
            &mut game(seed),
            0,
            MatchMode::Spectator,
            false,
        )
        .expect("the fixture starts");
        while !session.is_finished() {
            session.step_many(10).unwrap();
        }
        with_an_injury += u32::from(!session.snapshot().injured_off.is_empty());
        let watched = session.match_state.into_report();
        assert_eq!(
            serde_json::to_value(&unwatched).unwrap(),
            serde_json::to_value(&watched).unwrap(),
            "seed {seed}"
        );
    }
    assert!(with_an_injury > 0);
}
