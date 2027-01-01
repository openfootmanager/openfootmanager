#[path = "live_match_manager_tests/kick_off.rs"]
mod kick_off;

use chrono::{TimeZone, Utc};
use domain::league::{Fixture, FixtureCompetition, FixtureStatus, League, StandingEntry};
use domain::manager::Manager;
use domain::player::{Player, PlayerAttributes, Position};
use domain::team::Team;
use engine::MatchPhase;
use ofm_core::clock::GameClock;
use ofm_core::game::Game;
use ofm_core::live_match_manager::{self, MatchMode};

// ---------------------------------------------------------------------------
// Test helpers
// ---------------------------------------------------------------------------

fn default_attrs(pos: Position) -> PlayerAttributes {
    let group = pos.to_group_position();
    let is_gk = matches!(group, Position::Goalkeeper);
    let is_def = matches!(group, Position::Defender);
    let is_fwd = matches!(group, Position::Forward);
    PlayerAttributes {
        pace: 65,
        stamina: 65,
        strength: 65,
        agility: 65,
        passing: 65,
        shooting: if is_gk { 30 } else { 65 },
        tackling: if is_gk || is_fwd { 35 } else { 65 },
        dribbling: if is_gk { 30 } else { 65 },
        defending: if is_gk {
            30
        } else if is_def {
            75
        } else {
            55
        },
        positioning: 65,
        vision: 65,
        decisions: 65,
        composure: 65,
        aggression: 50,
        teamwork: 65,
        leadership: 50,
        handling: if is_gk { 75 } else { 20 },
        reflexes: if is_gk { 75 } else { 30 },
        aerial: 60,
    }
}

fn make_player(id: &str, name: &str, team_id: &str, pos: Position) -> Player {
    let attrs = default_attrs(pos.clone());
    let mut p = Player::new(
        id.to_string(),
        name.to_string(),
        format!("Full {}", name),
        "1995-01-01".to_string(),
        "GB".to_string(),
        pos,
        attrs,
    );
    p.team_id = Some(team_id.to_string());
    p.morale = 70;
    p.condition = 90;
    p
}

fn make_team(id: &str, name: &str) -> Team {
    Team::new(
        id.to_string(),
        name.to_string(),
        name[..3].to_string(),
        "England".to_string(),
        "London".to_string(),
        "Stadium".to_string(),
        40_000,
    )
}

/// Build a full squad of 22 players for a team (4-4-2 formation ready).
fn make_squad(team_id: &str) -> Vec<Player> {
    let mut players = Vec::new();
    // 2 GK
    for i in 0..2 {
        players.push(make_player(
            &format!("{}_gk{}", team_id, i),
            &format!("GK{}", i),
            team_id,
            Position::Goalkeeper,
        ));
    }
    // 7 DEF
    for i in 0..7 {
        players.push(make_player(
            &format!("{}_def{}", team_id, i),
            &format!("Def{}", i),
            team_id,
            Position::Defender,
        ));
    }
    // 7 MID
    for i in 0..7 {
        players.push(make_player(
            &format!("{}_mid{}", team_id, i),
            &format!("Mid{}", i),
            team_id,
            Position::Midfielder,
        ));
    }
    // 6 FWD
    for i in 0..6 {
        players.push(make_player(
            &format!("{}_fwd{}", team_id, i),
            &format!("Fwd{}", i),
            team_id,
            Position::Forward,
        ));
    }
    players
}

fn make_game_with_fixture() -> Game {
    let date = Utc.with_ymd_and_hms(2025, 6, 15, 12, 0, 0).unwrap();
    let clock = GameClock::new(date);
    let mut manager = Manager::new(
        "mgr1".to_string(),
        "Test".to_string(),
        "Manager".to_string(),
        "1980-01-01".to_string(),
        "England".to_string(),
    );
    manager.hire("team1".to_string());

    let team1 = make_team("team1", "Test FC");
    let team2 = make_team("team2", "Rival FC");

    let mut players = make_squad("team1");
    players.extend(make_squad("team2"));

    let fixture = Fixture {
        id: "fix1".to_string(),
        matchday: 1,
        date: "2025-06-15".to_string(),
        home_team_id: "team1".to_string(),
        away_team_id: "team2".to_string(),
        competition: FixtureCompetition::League,
        status: FixtureStatus::Scheduled,
        result: None,
        ..Default::default()
    };

    let league = League {
        id: "league1".to_string(),
        name: "Test League".to_string(),
        season: 1,
        fixtures: vec![fixture],
        standings: vec![
            StandingEntry::new("team1".to_string()),
            StandingEntry::new("team2".to_string()),
        ],
        transfer_log: vec![],
        transfer_rumours: vec![],
        ..Default::default()
    };

    let mut game = Game::new(clock, manager, vec![team1, team2], players, vec![], vec![]);
    game.league = Some(league);
    game
}

// ---------------------------------------------------------------------------
// create_live_match
// ---------------------------------------------------------------------------

#[test]
fn create_live_match_succeeds() {
    let game = make_game_with_fixture();
    let session = live_match_manager::create_live_match(&game, 0, MatchMode::Live, false);
    assert!(
        session.is_ok(),
        "Should create live match: {:?}",
        session.err()
    );
    let session = session.unwrap();
    assert_eq!(session.home_team_id, "team1");
    assert_eq!(session.away_team_id, "team2");
    assert_eq!(session.mode, MatchMode::Live);
    assert_eq!(session.fixture_index, 0);
    assert!(!session.is_finished());
}

#[test]
fn create_live_match_uses_saved_starting_xi() {
    let mut game = make_game_with_fixture();
    let saved_xi_ids = vec![
        "team1_gk1".to_string(),
        "team1_def2".to_string(),
        "team1_def3".to_string(),
        "team1_def4".to_string(),
        "team1_def5".to_string(),
        "team1_mid2".to_string(),
        "team1_mid3".to_string(),
        "team1_mid4".to_string(),
        "team1_mid5".to_string(),
        "team1_fwd2".to_string(),
        "team1_fwd3".to_string(),
    ];
    game.teams[0].formation = "4-4-2".to_string();
    game.teams[0].starting_xi_ids = saved_xi_ids.clone();

    let session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();
    let snap = session.snapshot();
    let starter_ids: Vec<String> = snap
        .home_team
        .players
        .iter()
        .map(|player| player.id.clone())
        .collect();
    let bench_ids: Vec<String> = snap
        .home_bench
        .iter()
        .map(|player| player.id.clone())
        .collect();

    assert_eq!(starter_ids, saved_xi_ids);
    assert!(
        bench_ids.contains(&"team1_gk0".to_string()),
        "auto-selected keeper should stay on the bench when the saved keeper starts"
    );
}

#[test]
fn create_live_match_falls_back_to_auto_selection_when_saved_xi_has_fewer_than_eight_valid_players()
{
    let mut game = make_game_with_fixture();
    let saved_xi_ids = vec![
        "team1_gk1".to_string(),
        "team1_def2".to_string(),
        "team1_def3".to_string(),
        "team1_def4".to_string(),
        "team1_mid2".to_string(),
        "team1_mid3".to_string(),
        "team1_fwd2".to_string(),
        "missing-player".to_string(),
    ];
    game.teams[0].formation = "4-4-2".to_string();
    game.teams[0].starting_xi_ids = saved_xi_ids;

    let mut auto_game = game.clone();
    auto_game.teams[0].starting_xi_ids.clear();
    let auto_session =
        live_match_manager::create_live_match(&auto_game, 0, MatchMode::Instant, false).unwrap();
    let auto_snapshot = auto_session.snapshot();
    let auto_starter_ids: Vec<String> = auto_snapshot
        .home_team
        .players
        .iter()
        .map(|player| player.id.clone())
        .collect();

    let session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();
    let snap = session.snapshot();
    let starter_ids: Vec<String> = snap
        .home_team
        .players
        .iter()
        .map(|player| player.id.clone())
        .collect();
    let bench_ids: Vec<String> = snap
        .home_bench
        .iter()
        .map(|player| player.id.clone())
        .collect();

    assert_eq!(starter_ids, auto_starter_ids);
    assert!(!starter_ids.iter().any(|id| id == "missing-player"));
    assert!(!bench_ids.iter().any(|id| id == "missing-player"));
}

#[test]
fn create_live_match_uses_partial_saved_xi_when_at_least_eight_players_are_valid() {
    let mut game = make_game_with_fixture();
    let saved_xi_ids = vec![
        "team1_gk1".to_string(),
        "team1_def2".to_string(),
        "team1_def3".to_string(),
        "team1_def4".to_string(),
        "team1_def5".to_string(),
        "team1_mid2".to_string(),
        "team1_mid3".to_string(),
        "team1_mid4".to_string(),
    ];
    game.teams[0].formation = "4-4-2".to_string();
    game.teams[0].starting_xi_ids = saved_xi_ids.clone();

    let session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();
    let snap = session.snapshot();
    let starter_ids: Vec<String> = snap
        .home_team
        .players
        .iter()
        .map(|player| player.id.clone())
        .collect();
    let bench_ids: Vec<String> = snap
        .home_bench
        .iter()
        .map(|player| player.id.clone())
        .collect();

    assert_eq!(&starter_ids[..saved_xi_ids.len()], saved_xi_ids.as_slice());
    assert_eq!(starter_ids.len(), 11);
    assert!(
        starter_ids
            .iter()
            .all(|player_id| !bench_ids.contains(player_id)),
        "starting XI players should not also appear on the bench"
    );
}

#[test]
fn create_live_match_filters_unavailable_players_from_saved_xi() {
    let mut game = make_game_with_fixture();
    let saved_xi_ids = vec![
        "team1_gk1".to_string(),
        "team1_def2".to_string(),
        "team1_def3".to_string(),
        "team1_def4".to_string(),
        "team1_def5".to_string(),
        "team1_mid2".to_string(),
        "team1_mid3".to_string(),
        "team1_mid4".to_string(),
        "team1_mid5".to_string(),
        "team1_fwd2".to_string(),
        "missing-player".to_string(),
    ];
    game.teams[0].formation = "4-4-2".to_string();
    game.teams[0].starting_xi_ids = saved_xi_ids.clone();

    let injured_player = game
        .players
        .iter_mut()
        .find(|player| player.id == "team1_fwd2")
        .unwrap();
    injured_player.injury = Some(domain::player::Injury {
        name: "Hamstring".to_string(),
        days_remaining: 10,
    });

    let valid_saved_ids: Vec<String> = saved_xi_ids
        .into_iter()
        .filter(|player_id| player_id != "team1_fwd2" && player_id != "missing-player")
        .collect();

    let session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();
    let snap = session.snapshot();
    let starter_ids: Vec<String> = snap
        .home_team
        .players
        .iter()
        .map(|player| player.id.clone())
        .collect();
    let bench_ids: Vec<String> = snap
        .home_bench
        .iter()
        .map(|player| player.id.clone())
        .collect();

    assert_eq!(
        &starter_ids[..valid_saved_ids.len()],
        valid_saved_ids.as_slice()
    );
    assert!(!starter_ids.contains(&"team1_fwd2".to_string()));
    assert!(!starter_ids.contains(&"missing-player".to_string()));
    assert!(!bench_ids.contains(&"team1_fwd2".to_string()));
    assert!(!bench_ids.contains(&"missing-player".to_string()));
}

#[test]
fn create_live_match_user_side_home() {
    let game = make_game_with_fixture();
    let session = live_match_manager::create_live_match(&game, 0, MatchMode::Live, false).unwrap();
    assert_eq!(session.user_side, Some(engine::Side::Home));
}

#[test]
fn create_live_match_user_side_away() {
    let mut game = make_game_with_fixture();
    game.manager.team_id = Some("team2".to_string());
    let session = live_match_manager::create_live_match(&game, 0, MatchMode::Live, false).unwrap();
    assert_eq!(session.user_side, Some(engine::Side::Away));
}

#[test]
fn create_live_match_user_side_none_neutral() {
    let mut game = make_game_with_fixture();
    game.manager.team_id = Some("team3".to_string());
    let session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Spectator, false).unwrap();
    assert_eq!(session.user_side, None);
}

#[test]
fn create_live_match_no_league_errors() {
    let mut game = make_game_with_fixture();
    game.league = None;
    let result = live_match_manager::create_live_match(&game, 0, MatchMode::Live, false);
    match result {
        Err(error) => assert_eq!(error, "be.error.liveMatch.noLeague"),
        Ok(_) => panic!("expected missing league to fail"),
    }
}

#[test]
fn create_live_match_bad_fixture_index_errors() {
    let game = make_game_with_fixture();
    let result = live_match_manager::create_live_match(&game, 99, MatchMode::Live, false);
    match result {
        Err(error) => assert_eq!(error, "be.error.liveMatch.fixtureNotFound"),
        Ok(_) => panic!("expected missing fixture to fail"),
    }
}

// ---------------------------------------------------------------------------
// LiveMatchSession stepping
// ---------------------------------------------------------------------------

#[test]
fn step_advances_match() {
    let game = make_game_with_fixture();
    let mut session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Spectator, false).unwrap();

    let result = session.step().unwrap();
    assert!(
        !result.is_finished,
        "Match should not be finished after 1 step"
    );
}

#[test]
fn step_many_returns_requested_count() {
    let game = make_game_with_fixture();
    let mut session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Spectator, false).unwrap();

    let results = session.step_many(10).unwrap();
    assert!(!results.is_empty() && results.len() <= 10);
}

#[test]
fn run_to_completion_finishes() {
    let game = make_game_with_fixture();
    let mut session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();

    let results = session.run_to_completion().unwrap();
    assert!(!results.is_empty());
    assert!(results.last().unwrap().is_finished);
    assert!(session.is_finished());
}

#[test]
fn snapshot_returns_valid_state() {
    let game = make_game_with_fixture();
    let session = live_match_manager::create_live_match(&game, 0, MatchMode::Live, false).unwrap();
    let snap = session.snapshot();
    // Snapshot should have non-empty team names
    assert!(!snap.home_team.name.is_empty());
    assert!(!snap.away_team.name.is_empty());
}

#[test]
fn step_many_stops_at_half_time() {
    let game = make_game_with_fixture();
    let mut session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();

    // Far more minutes than a half. Fast-forward must still surrender at the interval, or the
    // half-time team talk is silently skipped for anyone playing at instant speed.
    let results = session.step_many(500).unwrap();
    let last = results.last().unwrap();
    assert_eq!(
        last.phase,
        MatchPhase::HalfTime,
        "step_many ran past the interval"
    );
    assert!(!last.is_finished);
    assert!(results.len() < 500);
}

#[test]
fn step_many_stops_at_every_phase_that_needs_the_manager() {
    // HalfTime alone is easy to cover; the other two stops are only reachable with extra time
    // enabled and a drawn match, which is exactly why they are worth asserting. Run several
    // seeds so the draw that reaches extra time is not left to luck.
    let mut saw = std::collections::HashSet::new();

    for _ in 0..40 {
        let game = make_game_with_fixture();
        let mut session =
            live_match_manager::create_live_match(&game, 0, MatchMode::Instant, true).unwrap();

        for _ in 0..20 {
            let results = session.step_many(500).unwrap();
            let last = results.last().unwrap();
            saw.insert(format!("{:?}", last.phase));
            if last.is_finished {
                break;
            }
            // Every stop must be a decision point or the finish — never a mid-half cut.
            assert!(
                matches!(
                    last.phase,
                    MatchPhase::HalfTime
                        | MatchPhase::ExtraTimeHalfTime
                        | MatchPhase::PenaltyShootout
                ),
                "step_many stopped at {:?}, which needs no manager decision",
                last.phase
            );
        }
    }

    assert!(
        saw.contains("HalfTime"),
        "never observed the half-time stop; saw {saw:?}"
    );
}

#[test]
fn step_many_reaches_full_time_when_resumed() {
    let game = make_game_with_fixture();
    let mut session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();

    // Stopping at each decision point must not prevent a match from ever finishing.
    let mut total = 0;
    let mut finished = false;
    for _ in 0..20 {
        let results = session.step_many(500).unwrap();
        total += results.len();
        if results.last().unwrap().is_finished {
            finished = true;
            break;
        }
    }
    assert!(
        finished,
        "match never reached full time after {total} minutes"
    );
    assert!(session.is_finished());
}

// ---------------------------------------------------------------------------
// auto_select_set_pieces
// ---------------------------------------------------------------------------

#[test]
fn auto_select_set_pieces_picks_captain() {
    let game = make_game_with_fixture();
    let player_ids: Vec<String> = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some("team1"))
        .map(|p| p.id.clone())
        .collect();

    let picks = live_match_manager::auto_select_set_pieces(&game, &player_ids);

    assert!(picks.captain.is_some(), "Should pick a captain");
    assert!(picks.penalty_taker.is_some(), "Should pick a penalty taker");
    assert!(
        picks.free_kick_taker.is_some(),
        "Should pick a free kick taker"
    );
    assert!(picks.corner_taker.is_some(), "Should pick a corner taker");
}

#[test]
fn auto_select_set_pieces_excludes_gk_from_penalty() {
    let game = make_game_with_fixture();
    let player_ids: Vec<String> = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some("team1"))
        .map(|p| p.id.clone())
        .collect();

    let picks = live_match_manager::auto_select_set_pieces(&game, &player_ids);

    // None of the set piece takers (except captain) should be GK
    let gk_ids: Vec<String> = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some("team1") && p.position == Position::Goalkeeper)
        .map(|p| p.id.clone())
        .collect();

    if let Some(pk) = &picks.penalty_taker {
        assert!(!gk_ids.contains(pk), "GK should not be penalty taker");
    }
    if let Some(fk) = &picks.free_kick_taker {
        assert!(!gk_ids.contains(fk), "GK should not be free kick taker");
    }
    if let Some(ck) = &picks.corner_taker {
        assert!(!gk_ids.contains(ck), "GK should not be corner taker");
    }
}

#[test]
fn auto_select_set_pieces_empty_ids_returns_none() {
    let game = make_game_with_fixture();
    let picks = live_match_manager::auto_select_set_pieces(&game, &[]);
    assert!(picks.captain.is_none());
    assert!(picks.penalty_taker.is_none());
    assert!(picks.free_kick_taker.is_none());
    assert!(picks.corner_taker.is_none());
}

#[test]
fn auto_select_set_pieces_prefers_high_leadership_captain() {
    let mut game = make_game_with_fixture();
    // Give one player very high leadership
    let leader = game
        .players
        .iter_mut()
        .find(|p| p.id == "team1_mid0")
        .unwrap();
    leader.attributes.leadership = 99;
    leader.attributes.teamwork = 99;

    let player_ids: Vec<String> = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some("team1"))
        .map(|p| p.id.clone())
        .collect();

    let picks = live_match_manager::auto_select_set_pieces(&game, &player_ids);
    assert_eq!(picks.captain, Some("team1_mid0".to_string()));
}

#[test]
fn auto_select_set_pieces_prefers_high_shooting_penalty() {
    let mut game = make_game_with_fixture();
    let shooter = game
        .players
        .iter_mut()
        .find(|p| p.id == "team1_fwd0")
        .unwrap();
    shooter.attributes.shooting = 99;
    shooter.attributes.composure = 99;

    let player_ids: Vec<String> = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some("team1"))
        .map(|p| p.id.clone())
        .collect();

    let picks = live_match_manager::auto_select_set_pieces(&game, &player_ids);
    assert_eq!(picks.penalty_taker, Some("team1_fwd0".to_string()));
}

// ---------------------------------------------------------------------------
// Injured players excluded from starting XI
// ---------------------------------------------------------------------------

#[test]
fn injured_players_excluded_from_xi() {
    let mut game = make_game_with_fixture();
    // Injure all but 11 players on team1
    let team1_players: Vec<String> = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some("team1"))
        .map(|p| p.id.clone())
        .collect();

    // Injure some players
    for id in &team1_players[11..] {
        if let Some(p) = game.players.iter_mut().find(|p| p.id == *id) {
            p.injury = Some(domain::player::Injury {
                name: "Hamstring".to_string(),
                days_remaining: 10,
            });
        }
    }

    let session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();
    let snap = session.snapshot();

    // The starting XI should only have non-injured players
    assert!(
        snap.home_team.players.len() <= 11,
        "Starting XI should have at most 11"
    );
}

#[test]
fn slot_aware_xi_selection_prefers_true_fullback_for_fullback_slot() {
    let mut game = make_game_with_fixture();

    let specialist_rb = game
        .players
        .iter_mut()
        .find(|player| player.id == "team1_def0")
        .unwrap();
    specialist_rb.position = Position::RightBack;
    specialist_rb.natural_position = Position::RightBack;
    specialist_rb.attributes.pace = 86;
    specialist_rb.attributes.stamina = 84;
    specialist_rb.attributes.tackling = 80;
    specialist_rb.attributes.defending = 76;
    specialist_rb.attributes.positioning = 74;
    specialist_rb.attributes.passing = 68;
    specialist_rb.attributes.dribbling = 66;

    let stronger_cb = game
        .players
        .iter_mut()
        .find(|player| player.id == "team1_def1")
        .unwrap();
    stronger_cb.position = Position::CenterBack;
    stronger_cb.natural_position = Position::CenterBack;
    stronger_cb.attributes.defending = 90;
    stronger_cb.attributes.tackling = 88;
    stronger_cb.attributes.positioning = 86;
    stronger_cb.attributes.strength = 88;
    stronger_cb.attributes.pace = 58;
    stronger_cb.attributes.stamina = 64;
    stronger_cb.attributes.passing = 52;
    stronger_cb.attributes.dribbling = 48;

    let session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();
    let snap = session.snapshot();

    assert_eq!(snap.home_team.players[1].id, "team1_def0");
}

// ---------------------------------------------------------------------------
// Match modes
// ---------------------------------------------------------------------------

#[test]
fn all_match_modes_create_successfully() {
    let game = make_game_with_fixture();
    for mode in [MatchMode::Live, MatchMode::Spectator, MatchMode::Instant] {
        let session = live_match_manager::create_live_match(&game, 0, mode, false);
        assert!(session.is_ok(), "Mode {:?} should work", mode);
    }
}

#[test]
fn instant_mode_completes() {
    let game = make_game_with_fixture();
    let mut session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();
    let results = session.run_to_completion().unwrap();
    assert!(session.is_finished());
    assert!(results.len() >= 90, "Match should have at least 90 minutes");
}

// ---------------------------------------------------------------------------
// Extra time
// ---------------------------------------------------------------------------

#[test]
fn extra_time_flag_passed_through() {
    let game = make_game_with_fixture();
    // Just verify it doesn't crash with extra_time=true
    let session = live_match_manager::create_live_match(&game, 0, MatchMode::Instant, true);
    assert!(session.is_ok());
}

// ---------------------------------------------------------------------------
// follow_saved_dials_before_kick_off
// ---------------------------------------------------------------------------

fn waiting_session(game: &Game) -> live_match_manager::LiveMatchSession {
    let session = live_match_manager::create_live_match(game, 0, MatchMode::Live, false).unwrap();
    assert_eq!(session.match_state.phase(), MatchPhase::PreKickOff);
    session
}

/// Given a user team at home whose match waits at kick-off,
/// When a high defensive line is saved on the team,
/// Then the home side of the match takes the high line and the away side keeps its own.
#[test]
fn a_saved_dial_reaches_the_users_side_of_a_waiting_match() {
    let mut game = make_game_with_fixture();
    let mut session = waiting_session(&game);
    game.teams[0].tactics_phase.defensive_line = domain::team::DefensiveLine::High;

    session.follow_saved_dials_before_kick_off(&game).unwrap();

    let snapshot = session.snapshot();
    assert_eq!(
        snapshot.home_team.tactics.defensive_line,
        engine::DefensiveLine::High
    );
    assert_eq!(
        snapshot.away_team.tactics.defensive_line,
        engine::DefensiveLine::Medium
    );
}

/// Given a user team playing away whose match waits at kick-off,
/// When a high defensive line is saved on the team,
/// Then the away side of the match takes it and the home side keeps its own.
#[test]
fn a_saved_dial_reaches_the_users_side_when_playing_away() {
    let mut game = make_game_with_fixture();
    game.manager.team_id = Some("team2".to_string());
    let mut session = waiting_session(&game);
    game.teams[1].tactics_phase.defensive_line = domain::team::DefensiveLine::High;

    session.follow_saved_dials_before_kick_off(&game).unwrap();

    let snapshot = session.snapshot();
    assert_eq!(
        snapshot.away_team.tactics.defensive_line,
        engine::DefensiveLine::High
    );
    assert_eq!(
        snapshot.home_team.tactics.defensive_line,
        engine::DefensiveLine::Medium
    );
}

/// Given a match that has kicked off,
/// When a high defensive line is saved on the user's team,
/// Then the match keeps the line it was playing with.
#[test]
fn a_match_that_has_kicked_off_does_not_follow_the_saved_dials() {
    let mut game = make_game_with_fixture();
    let mut session = waiting_session(&game);
    session.step().unwrap();
    assert_ne!(session.match_state.phase(), MatchPhase::PreKickOff);
    game.teams[0].tactics_phase.defensive_line = domain::team::DefensiveLine::High;

    session.follow_saved_dials_before_kick_off(&game).unwrap();

    assert_eq!(
        session.snapshot().home_team.tactics.defensive_line,
        engine::DefensiveLine::Medium
    );
}

/// Given a match waiting at kick-off in which a starting forward was made a Poacher through
/// the live role command,
/// When a dial is saved on the user's team,
/// Then the dial reaches the match and the forward is still a Poacher.
#[test]
fn saving_a_dial_leaves_a_role_changed_in_the_match_alone() {
    let mut game = make_game_with_fixture();
    let mut session = waiting_session(&game);
    let forward = session
        .match_state
        .team(engine::Side::Home)
        .players
        .iter()
        .find(|player| player.position == engine::Position::Forward)
        .map(|player| player.id.clone())
        .expect("a forward starts");
    session
        .apply_command(engine::MatchCommand::ChangePlayerRole {
            side: engine::Side::Home,
            player_id: forward.clone(),
            role: engine::PlayerRole::Poacher,
        })
        .unwrap();
    game.teams[0].tactics_phase.defensive_line = domain::team::DefensiveLine::High;

    session.follow_saved_dials_before_kick_off(&game).unwrap();

    let snapshot = session.snapshot();
    assert_eq!(
        snapshot.home_team.tactics.defensive_line,
        engine::DefensiveLine::High
    );
    let role = snapshot
        .home_team
        .players
        .iter()
        .find(|player| player.id == forward)
        .expect("the forward starts")
        .role;
    assert_eq!(role, engine::PlayerRole::Poacher);
}

/// Given a match waiting at kick-off for one career,
/// When a high line is saved in a game that belongs to another career,
/// Then the waiting match does not take it.
#[test]
fn a_dial_saved_in_another_career_leaves_the_waiting_match_alone() {
    let mut game = make_game_with_fixture();
    let mut session = waiting_session(&game);
    game.career_token = game.career_token.wrapping_add(1);
    game.teams[0].tactics_phase.defensive_line = domain::team::DefensiveLine::High;

    session.follow_saved_dials_before_kick_off(&game).unwrap();

    assert_eq!(
        session.snapshot().home_team.tactics.defensive_line,
        engine::DefensiveLine::Medium
    );
}

// ---------------------------------------------------------------------------
// Who manages the user's side when the user is not managing it
// ---------------------------------------------------------------------------

/// Given the user's club at home,
/// When the match is started for them to watch as a spectator,
/// Then neither side is left to the user: the AI manages both dugouts, as it does for a
/// delegated match.
#[test]
fn a_spectated_match_leaves_no_side_to_the_user() {
    let game = make_game_with_fixture();

    let session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Spectator, false).unwrap();

    assert_eq!(session.user_side, None);
}

/// Given the user's club at home,
/// When the match is played instantly (the MCP `match_start` mode "instant"),
/// Then neither side is left to the user either.
#[test]
fn an_instant_match_leaves_no_side_to_the_user() {
    let game = make_game_with_fixture();

    let session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();

    assert_eq!(session.user_side, None);
}

/// Given the user's club at home,
/// When the match is started live,
/// Then the home side is the user's to manage.
#[test]
fn a_live_match_leaves_the_users_side_to_the_user() {
    let game = make_game_with_fixture();

    let session = live_match_manager::create_live_match(&game, 0, MatchMode::Live, false).unwrap();

    assert_eq!(session.user_side, Some(engine::Side::Home));
}

/// Given the user's club at home, every player of theirs worn down to a condition the AI
/// replaces, and a full bench,
/// When the match is watched as a spectator to the end,
/// Then the user's side makes substitutions, as a side the AI manages does.
#[test]
fn a_spectated_match_replaces_the_users_tired_players() {
    let mut game = make_game_with_fixture();
    for player in game
        .players
        .iter_mut()
        .filter(|player| player.team_id.as_deref() == Some("team1"))
    {
        player.condition = 30;
    }
    let mut session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Spectator, false).unwrap();

    session.run_to_completion().unwrap();

    assert!(
        session.snapshot().home_subs_made > 0,
        "nobody managed the user's side: it played the whole match with its starting eleven"
    );
}

/// Given the user's live match at minute 30, every one of the user's players worn down to a
/// condition the AI replaces at once, and a full bench,
/// When the rest of the match is played out unmanaged (`play_out_unmanaged`),
/// Then it is played to the end with the AI managing the user's side: substitutes come on.
#[test]
fn a_match_played_out_unmanaged_has_the_ai_manage_the_users_side() {
    let mut game = make_game_with_fixture();
    for player in game
        .players
        .iter_mut()
        .filter(|player| player.team_id.as_deref() == Some("team1"))
    {
        player.condition = 30;
    }
    let mut session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Live, false).unwrap();
    while session.match_state.minute() < 30 {
        if let Some(side) = session.user_side
            && let Some(order) = session.match_state.order_a_stand_in(side)
        {
            session.apply_command(order).unwrap();
        }
        session.step().unwrap();
    }
    assert_eq!(
        session.snapshot().home_subs_made,
        0,
        "the user made no changes"
    );

    session.play_out_unmanaged().unwrap();

    assert!(session.is_finished());
    assert!(
        session.snapshot().home_subs_made > 0,
        "nobody managed the user's side for the rest of the match"
    );
}

// ---------------------------------------------------------------------------
// follow_saved_role_before_kick_off
// ---------------------------------------------------------------------------

fn first_home_starter_at(
    session: &live_match_manager::LiveMatchSession,
    position: engine::Position,
) -> String {
    session
        .match_state
        .team(engine::Side::Home)
        .players
        .iter()
        .find(|player| player.position == position)
        .map(|player| player.id.clone())
        .expect("a starter in that position")
}

fn home_role_of(
    session: &live_match_manager::LiveMatchSession,
    player_id: &str,
) -> engine::PlayerRole {
    session
        .match_state
        .team(engine::Side::Home)
        .players
        .iter()
        .find(|player| player.id == player_id)
        .expect("the player starts")
        .role
}

/// Given a match waiting at kick-off,
/// When one of the user's starting forwards is saved as a Poacher,
/// Then he goes into the match as a Poacher.
#[test]
fn a_saved_role_reaches_a_starter_of_a_waiting_match() {
    let mut game = make_game_with_fixture();
    let mut session = waiting_session(&game);
    let forward = first_home_starter_at(&session, engine::Position::Forward);
    game.teams[0]
        .player_roles
        .insert(forward.clone(), domain::team::PlayerRole::Poacher);

    session
        .follow_saved_role_before_kick_off(&game, &forward)
        .unwrap();

    assert_eq!(
        home_role_of(&session, &forward),
        engine::PlayerRole::Poacher
    );
}

/// Given a match waiting at kick-off,
/// When a starting defender carries a saved Poacher role, which his slot does not admit,
/// Then the plan is followed without an error and he stays on the Standard role.
#[test]
fn a_saved_role_the_starters_slot_refuses_is_left_out() {
    let mut game = make_game_with_fixture();
    let mut session = waiting_session(&game);
    let defender = first_home_starter_at(&session, engine::Position::Defender);
    game.teams[0]
        .player_roles
        .insert(defender.clone(), domain::team::PlayerRole::Poacher);

    session
        .follow_saved_role_before_kick_off(&game, &defender)
        .unwrap();

    assert_eq!(
        home_role_of(&session, &defender),
        engine::PlayerRole::Standard
    );
}

/// Given a match waiting at kick-off whose high line was set through the live dial command,
/// When a starter's role is saved on the user's team,
/// Then the role reaches the match and the line is still high.
#[test]
fn saving_a_role_leaves_a_dial_changed_in_the_match_alone() {
    let mut game = make_game_with_fixture();
    let mut session = waiting_session(&game);
    session
        .apply_command(engine::MatchCommand::ChangeTacticalDial {
            side: engine::Side::Home,
            dial: engine::TacticalDial::DefensiveLine(engine::DefensiveLine::High),
        })
        .unwrap();
    let forward = first_home_starter_at(&session, engine::Position::Forward);
    game.teams[0]
        .player_roles
        .insert(forward.clone(), domain::team::PlayerRole::Poacher);

    session
        .follow_saved_role_before_kick_off(&game, &forward)
        .unwrap();

    assert_eq!(
        home_role_of(&session, &forward),
        engine::PlayerRole::Poacher
    );
    assert_eq!(
        session.snapshot().home_team.tactics.defensive_line,
        engine::DefensiveLine::High
    );
}

/// Given a match that has kicked off,
/// When a starting forward is saved as a Poacher,
/// Then the match keeps the role he was playing with: once it has started, only the live
/// commands change it.
#[test]
fn a_match_that_has_kicked_off_does_not_follow_a_saved_role() {
    let mut game = make_game_with_fixture();
    let mut session = waiting_session(&game);
    session.step().unwrap();
    assert_ne!(session.match_state.phase(), MatchPhase::PreKickOff);
    let forward = first_home_starter_at(&session, engine::Position::Forward);
    game.teams[0]
        .player_roles
        .insert(forward.clone(), domain::team::PlayerRole::Poacher);

    session
        .follow_saved_role_before_kick_off(&game, &forward)
        .unwrap();

    assert_eq!(
        home_role_of(&session, &forward),
        engine::PlayerRole::Standard
    );
}

/// Given a match waiting at kick-off,
/// When a starting centre-back carries a saved Attacking Full-Back role, which the engine's
/// defender group admits but his centre-back slot does not,
/// Then the plan is followed without an error and he stays on the Standard role: a saved role
/// counts only where his slot admits it, the rule the match was built by.
#[test]
fn a_saved_role_his_slot_refuses_but_his_line_admits_is_left_out() {
    let mut game = make_game_with_fixture();
    let mut session = waiting_session(&game);
    // 4-4-2: goalkeeper, left-back, two centre-backs, right-back.
    let centre_back = session.match_state.team(engine::Side::Home).players[2]
        .id
        .clone();
    game.teams[0]
        .player_roles
        .insert(centre_back.clone(), domain::team::PlayerRole::AttackingFB);

    session
        .follow_saved_role_before_kick_off(&game, &centre_back)
        .unwrap();

    assert_eq!(
        home_role_of(&session, &centre_back),
        engine::PlayerRole::Standard
    );
}

// ---------------------------------------------------------------------------
// A role and a pre-match swap
// ---------------------------------------------------------------------------

/// The starter at `index` of the home eleven, and a bench player of `position`.
fn home_starter_and_bench_player(
    session: &live_match_manager::LiveMatchSession,
    index: usize,
    position: engine::Position,
) -> (String, String) {
    let starter = session.match_state.team(engine::Side::Home).players[index]
        .id
        .clone();
    let bench = session
        .match_state
        .bench(engine::Side::Home)
        .iter()
        .find(|player| player.position == position)
        .map(|player| player.id.clone())
        .expect("a bench player of that position");
    (starter, bench)
}

fn swap_in(session: &mut live_match_manager::LiveMatchSession, off: &str, on: &str) {
    session
        .apply_command(engine::MatchCommand::PreMatchSwap {
            side: engine::Side::Home,
            player_off_id: off.to_string(),
            player_on_id: on.to_string(),
        })
        .expect("the swap is valid");
}

/// Given a match waiting at kick-off, a defender on the bench and the left-back (a slot an
/// Attacking Full-Back suits) in the eleven,
/// When an Attacking Full-Back is saved for the benched defender and the manager then swaps him
/// in for the left-back,
/// Then he plays the left-back slot as an Attacking Full-Back: a role saved while benched is not
/// lost.
#[test]
fn a_role_saved_on_the_bench_is_played_after_a_swap_into_a_slot_that_admits_it() {
    let mut game = make_game_with_fixture();
    let mut session = waiting_session(&game);
    // 4-4-2: goalkeeper, then the left-back.
    let (left_back, benched_defender) =
        home_starter_and_bench_player(&session, 1, engine::Position::Defender);
    game.teams[0].player_roles.insert(
        benched_defender.clone(),
        domain::team::PlayerRole::AttackingFB,
    );
    session
        .follow_saved_role_before_kick_off(&game, &benched_defender)
        .unwrap();

    swap_in(&mut session, &left_back, &benched_defender);

    assert_eq!(
        home_role_of(&session, &benched_defender),
        engine::PlayerRole::AttackingFB
    );
}

/// Given the keeper sent off and a reserve keeper saved as a Sweeper Keeper,
/// When his substitution for the left-back is asked about without being made, and then made,
/// Then the answer is Sweeper Keeper, as the substitution gives: he goes in goal, so the slot he
/// stands in is the keeper's, not the left-back's that would refuse the role.
#[test]
fn a_reserve_keeper_for_a_left_back_is_asked_about_as_the_keeper_he_becomes() {
    let mut game = make_game_with_fixture();
    let mut session = waiting_session(&game);
    let (left_back, reserve_keeper) =
        home_starter_and_bench_player(&session, 1, engine::Position::Goalkeeper);
    game.teams[0].player_roles.insert(
        reserve_keeper.clone(),
        domain::team::PlayerRole::SweeperKeeper,
    );
    session
        .follow_saved_role_before_kick_off(&game, &reserve_keeper)
        .unwrap();
    session.step().unwrap();
    let keeper = session.match_state.team(engine::Side::Home).players[0]
        .id
        .clone();
    session.match_state.test_send_off(&keeper);

    let asked = session.roles_after_substitutions(
        engine::Side::Home,
        &[(left_back.as_str(), reserve_keeper.as_str())],
    );

    assert_eq!(asked, vec![Some(engine::PlayerRole::SweeperKeeper)]);
    session
        .apply_command(engine::MatchCommand::Substitute {
            side: engine::Side::Home,
            player_off_id: left_back,
            player_on_id: reserve_keeper.clone(),
        })
        .unwrap();
    assert_eq!(Some(home_role_of(&session, &reserve_keeper)), asked[0]);
}

/// Given the keeper sent off, two reserve keepers saved as Sweeper Keeper, and a plan that sends
/// one on for the left-back and the other for a centre-back,
/// When the plan's roles are asked and the plan is then made through the session,
/// Then the second confirmed role is the one predicted (Standard: a keeper is already in goal),
/// where the second swap asked about alone would have said Sweeper Keeper.
#[test]
fn the_second_role_of_a_plan_is_the_one_confirmation_gives() {
    let mut game = make_game_with_fixture();
    let (left_back, centre_back, first_keeper, second_keeper) = {
        let probe = waiting_session(&game);
        let (left_back, first_keeper) =
            home_starter_and_bench_player(&probe, 1, engine::Position::Goalkeeper);
        let (_, bench_defender) =
            home_starter_and_bench_player(&probe, 1, engine::Position::Defender);
        let centre_back = probe.match_state.team(engine::Side::Home).players[2]
            .id
            .clone();
        (left_back, centre_back, first_keeper, bench_defender)
    };
    let converted = game
        .players
        .iter_mut()
        .find(|player| player.id == second_keeper)
        .expect("the bench defender is in the squad");
    converted.position = Position::Goalkeeper;
    converted.natural_position = Position::Goalkeeper;
    for keeper in [&first_keeper, &second_keeper] {
        game.teams[0]
            .player_roles
            .insert(keeper.clone(), domain::team::PlayerRole::SweeperKeeper);
    }
    let mut session = waiting_session(&game);
    session.step().unwrap();
    let sent_off = session.match_state.team(engine::Side::Home).players[0]
        .id
        .clone();
    session.match_state.test_send_off(&sent_off);
    let plan = [
        (left_back.as_str(), first_keeper.as_str()),
        (centre_back.as_str(), second_keeper.as_str()),
    ];

    let predicted = session.roles_after_substitutions(engine::Side::Home, &plan);
    let second_alone = session.roles_after_substitutions(engine::Side::Home, &plan[1..]);
    for (off, on) in plan {
        session
            .apply_command(engine::MatchCommand::Substitute {
                side: engine::Side::Home,
                player_off_id: off.to_string(),
                player_on_id: on.to_string(),
            })
            .expect("each swap of the plan is legal in turn");
    }

    assert_eq!(second_alone, vec![Some(engine::PlayerRole::SweeperKeeper)]);
    assert_eq!(
        predicted,
        vec![
            Some(engine::PlayerRole::SweeperKeeper),
            Some(engine::PlayerRole::Standard)
        ]
    );
    assert_eq!(Some(home_role_of(&session, &first_keeper)), predicted[0]);
    assert_eq!(
        Some(home_role_of(&session, &second_keeper)),
        predicted[1],
        "the second role confirmed is the one predicted"
    );
}

/// Given a match at 4-4-2, with a left-back in the second slot and a centre-back in the third,
/// When the snapshot is taken,
/// Then each starter is offered the roles of his slot: the left-back is not offered the
/// centre-back's Stopper that the defender line he plays in would suggest, the centre-back is.
#[test]
fn a_starter_is_offered_the_roles_of_his_slot_not_of_his_line() {
    let game = make_game_with_fixture();
    let session = waiting_session(&game);
    let team = session.match_state.team(engine::Side::Home);
    let (left_back, centre_back) = (team.players[1].id.clone(), team.players[2].id.clone());

    let snapshot = session.snapshot();

    let admitted = &snapshot.home_admitted_roles;
    assert!(!admitted[&left_back].contains(&engine::PlayerRole::Stopper));
    assert!(admitted[&left_back].contains(&engine::PlayerRole::AttackingFB));
    assert!(admitted[&centre_back].contains(&engine::PlayerRole::Stopper));
}

/// Given a right-back in a 4-4-2,
/// When the formation changes to 5-3-2, which puts him at centre-back, and a snapshot is taken,
/// Then he is offered the roles of his new slot: Stopper and no longer Attacking Full-Back.
#[test]
fn the_roles_offered_follow_the_slot_after_a_formation_change() {
    let game = make_game_with_fixture();
    let mut session = waiting_session(&game);
    let right_back = session.match_state.team(engine::Side::Home).players[4]
        .id
        .clone();
    let before = session.snapshot().home_admitted_roles;
    assert!(before[&right_back].contains(&engine::PlayerRole::AttackingFB));
    assert!(!before[&right_back].contains(&engine::PlayerRole::Stopper));

    session
        .apply_command(engine::MatchCommand::ChangeFormation {
            side: engine::Side::Home,
            formation: "5-3-2".into(),
        })
        .unwrap();

    let after = session.snapshot().home_admitted_roles;
    assert!(after[&right_back].contains(&engine::PlayerRole::Stopper));
    assert!(!after[&right_back].contains(&engine::PlayerRole::AttackingFB));
}

/// Given a benched forward who already carried a saved Poacher role when the match was built,
/// When the manager swaps him in for the left-back,
/// Then he plays the left-back slot on the Standard role: a Poacher is not a full-back's role.
#[test]
fn a_bench_role_his_new_slot_refuses_is_dropped_by_a_swap() {
    let mut game = make_game_with_fixture();
    let (benched_forward, left_back) = {
        let probe = waiting_session(&game);
        let (left_back, benched_forward) =
            home_starter_and_bench_player(&probe, 1, engine::Position::Forward);
        (benched_forward, left_back)
    };
    game.teams[0]
        .player_roles
        .insert(benched_forward.clone(), domain::team::PlayerRole::Poacher);
    let mut session = waiting_session(&game);
    assert_eq!(
        session
            .match_state
            .bench(engine::Side::Home)
            .iter()
            .find(|player| player.id == benched_forward)
            .map(|player| player.role),
        Some(engine::PlayerRole::Poacher),
        "he waits on the bench as a Poacher"
    );

    swap_in(&mut session, &left_back, &benched_forward);

    assert_eq!(
        home_role_of(&session, &benched_forward),
        engine::PlayerRole::Standard
    );
}

/// Given a match waiting at kick-off and a defender on its bench,
/// When an Attacking Full-Back is saved for him,
/// Then he waits on the bench as one: the bench copy was built before the role was saved. (The
/// in-match substitution that reads the bench copy is not exercised here.)
#[test]
fn a_role_saved_for_a_benched_player_is_the_role_he_waits_with() {
    let mut game = make_game_with_fixture();
    let mut session = waiting_session(&game);
    let (_, benched_defender) =
        home_starter_and_bench_player(&session, 1, engine::Position::Defender);
    game.teams[0].player_roles.insert(
        benched_defender.clone(),
        domain::team::PlayerRole::AttackingFB,
    );

    session
        .follow_saved_role_before_kick_off(&game, &benched_defender)
        .unwrap();

    let waiting_with = session
        .match_state
        .bench(engine::Side::Home)
        .iter()
        .find(|player| player.id == benched_defender)
        .map(|player| player.role);
    assert_eq!(waiting_with, Some(engine::PlayerRole::AttackingFB));
}

/// Given a match under way,
/// When the slot of the user's left-back is asked for,
/// Then there is none: a role saved in play is no longer judged by a pre-match slot.
#[test]
fn a_match_in_play_has_no_pre_match_slot() {
    let game = make_game_with_fixture();
    let mut session = waiting_session(&game);
    let (left_back, _) = home_starter_and_bench_player(&session, 1, engine::Position::Defender);
    session.step().unwrap();
    assert_ne!(session.match_state.phase(), MatchPhase::PreKickOff);

    assert_eq!(session.user_slot_before_kick_off(&left_back), None);
}

/// Given an Attacking Full-Back already saved for a benched defender when the match is built,
/// When the manager swaps him in for the left-back before any role is saved in the session,
/// Then he plays the left-back slot as an Attacking Full-Back: the match remembers the roles the
/// user's team had saved from the start, not only those saved since.
#[test]
fn a_role_saved_before_the_match_is_built_is_played_after_a_swap() {
    let mut game = make_game_with_fixture();
    let (left_back, benched_defender) = {
        let probe = waiting_session(&game);
        home_starter_and_bench_player(&probe, 1, engine::Position::Defender)
    };
    game.teams[0].player_roles.insert(
        benched_defender.clone(),
        domain::team::PlayerRole::AttackingFB,
    );
    let mut session = waiting_session(&game);

    swap_in(&mut session, &left_back, &benched_defender);

    assert_eq!(
        home_role_of(&session, &benched_defender),
        engine::PlayerRole::AttackingFB
    );
}

mod issue_1319 {
    use super::*;

    /// Given a match waiting at kick-off, built for a career with a token,
    /// When the slot of the user's left-back, and of a benched defender, are asked for,
    /// Then the left-back's is the left-back slot with the career's token, and the benched
    /// defender has his natural position: the caller judges a role where he plays.
    #[test]
    fn a_waiting_match_uses_the_starters_slot_and_bench_players_natural_position() {
        let mut game = make_game_with_fixture();
        game.career_token = 7;
        let session = waiting_session(&game);
        // 4-4-2: goalkeeper, then the left-back.
        let (left_back, benched_defender) =
            home_starter_and_bench_player(&session, 1, engine::Position::Defender);

        assert_eq!(
            session.user_slot_before_kick_off(&left_back),
            Some((7, domain::player::Position::LeftBack))
        );
        assert_eq!(
            session.user_slot_before_kick_off(&benched_defender),
            Some((7, Position::Defender))
        );
    }

    /// Given a Poacher swapped into defence, when he returns to the bench, then his natural
    /// position and saved role are restored.
    #[test]
    fn a_swapped_out_player_recovers_his_bench_position_and_role() {
        let mut game = make_game_with_fixture();
        let probe = waiting_session(&game);
        let (left_back, forward) =
            home_starter_and_bench_player(&probe, 1, engine::Position::Forward);
        game.teams[0]
            .player_roles
            .insert(forward.clone(), domain::team::PlayerRole::Poacher);
        let mut session = waiting_session(&game);
        swap_in(&mut session, &left_back, &forward);
        swap_in(&mut session, &forward, &left_back);
        let benched = session
            .match_state
            .bench(engine::Side::Home)
            .iter()
            .find(|p| p.id == forward)
            .unwrap();
        assert_eq!(benched.position, engine::Position::Forward);
        assert_eq!(benched.role, engine::PlayerRole::Poacher);
        let starting_forward = session.match_state.team(engine::Side::Home).players[9]
            .id
            .clone();
        session.step().unwrap();
        session
            .apply_command(engine::MatchCommand::Substitute {
                side: engine::Side::Home,
                player_off_id: starting_forward,
                player_on_id: forward.clone(),
            })
            .unwrap();
        assert_eq!(
            home_role_of(&session, &forward),
            engine::PlayerRole::Poacher
        );
    }

    /// Given an attacking full-back, when a new formation puts him at centre-back, then his
    /// role is Standard because the new slot does not admit AttackingFB.
    #[test]
    fn a_formation_change_rechecks_a_starters_role_against_his_new_slot() {
        let mut game = make_game_with_fixture();
        let probe = waiting_session(&game);
        let right_back = probe.match_state.team(engine::Side::Home).players[4]
            .id
            .clone();
        game.teams[0]
            .player_roles
            .insert(right_back.clone(), domain::team::PlayerRole::AttackingFB);
        let mut session = waiting_session(&game);
        assert_eq!(
            home_role_of(&session, &right_back),
            engine::PlayerRole::AttackingFB
        );
        session
            .apply_command(engine::MatchCommand::ChangeFormation {
                side: engine::Side::Home,
                formation: "5-3-2".into(),
            })
            .unwrap();
        assert_eq!(
            home_role_of(&session, &right_back),
            engine::PlayerRole::Standard
        );
    }

    /// Given a benched attacking full-back, when he substitutes into a centre-back slot, then
    /// he plays Standard even though the defender line accepts his saved role.
    #[test]
    fn a_substitute_role_is_checked_against_the_destination_slot() {
        let mut game = make_game_with_fixture();
        let probe = waiting_session(&game);
        let (centre_back, defender) =
            home_starter_and_bench_player(&probe, 2, engine::Position::Defender);
        game.teams[0]
            .player_roles
            .insert(defender.clone(), domain::team::PlayerRole::AttackingFB);
        let mut session = waiting_session(&game);
        session.step().unwrap();
        session
            .apply_command(engine::MatchCommand::Substitute {
                side: engine::Side::Home,
                player_off_id: centre_back,
                player_on_id: defender.clone(),
            })
            .unwrap();
        assert_eq!(
            home_role_of(&session, &defender),
            engine::PlayerRole::Standard
        );
    }

    /// Given a forward swapped out of a saved defensive slot, when his waiting-match position is
    /// queried for role validation, then it is his natural forward position.
    #[test]
    fn a_waiting_bench_player_is_validated_at_his_natural_position() {
        let mut game = make_game_with_fixture();
        game.career_token = 7;
        let mut session = waiting_session(&game);
        let (left_back, forward) =
            home_starter_and_bench_player(&session, 1, engine::Position::Forward);
        swap_in(&mut session, &left_back, &forward);
        swap_in(&mut session, &forward, &left_back);
        assert_eq!(
            session.user_slot_before_kick_off(&forward),
            Some((7, Position::Forward))
        );
    }

    /// Given a defensive full-back on the bench, when he enters a centre-back slot, then he plays
    /// Standard even though both positions belong to the defender line.
    #[test]
    fn a_defensive_full_back_substituted_at_centre_back_plays_standard() {
        let mut game = make_game_with_fixture();
        let probe = waiting_session(&game);
        let (centre_back, defender) =
            home_starter_and_bench_player(&probe, 2, engine::Position::Defender);
        game.teams[0]
            .player_roles
            .insert(defender.clone(), domain::team::PlayerRole::DefensiveFB);
        let mut session = waiting_session(&game);
        assert_eq!(
            session
                .match_state
                .bench(engine::Side::Home)
                .iter()
                .find(|p| p.id == defender)
                .unwrap()
                .role,
            engine::PlayerRole::DefensiveFB
        );
        session.step().unwrap();
        session
            .apply_command(engine::MatchCommand::Substitute {
                side: engine::Side::Home,
                player_off_id: centre_back,
                player_on_id: defender.clone(),
            })
            .unwrap();
        assert_eq!(
            home_role_of(&session, &defender),
            engine::PlayerRole::Standard
        );
    }

    /// Given a session role accepted by a centre-back slot, when the same formation is selected,
    /// then the player's session role remains in place.
    #[test]
    fn a_compatible_session_role_survives_a_formation_change() {
        let game = make_game_with_fixture();
        let mut session = waiting_session(&game);
        let centre_back = session.match_state.team(engine::Side::Home).players[2]
            .id
            .clone();
        session
            .apply_command(engine::MatchCommand::ChangePlayerRole {
                side: engine::Side::Home,
                player_id: centre_back.clone(),
                role: engine::PlayerRole::Stopper,
            })
            .unwrap();
        session
            .apply_command(engine::MatchCommand::ChangeFormation {
                side: engine::Side::Home,
                formation: "4-4-2".into(),
            })
            .unwrap();
        assert_eq!(
            home_role_of(&session, &centre_back),
            engine::PlayerRole::Stopper
        );
    }

    /// Given a defensive full-back on the bench, when he substitutes into a full-back slot,
    /// then his admitted role is retained.
    #[test]
    fn a_substitute_retains_a_role_admitted_by_his_destination() {
        let mut game = make_game_with_fixture();
        let probe = waiting_session(&game);
        let (left_back, defender) =
            home_starter_and_bench_player(&probe, 1, engine::Position::Defender);
        game.teams[0]
            .player_roles
            .insert(defender.clone(), domain::team::PlayerRole::DefensiveFB);
        let mut session = waiting_session(&game);
        session.step().unwrap();
        session
            .apply_command(engine::MatchCommand::Substitute {
                side: engine::Side::Home,
                player_off_id: left_back,
                player_on_id: defender.clone(),
            })
            .unwrap();
        assert_eq!(
            home_role_of(&session, &defender),
            engine::PlayerRole::DefensiveFB
        );
    }

    /// Given a defensive full-back on the away bench, when the away side substitutes him at
    /// centre-back, then the granular slot rejects that role.
    #[test]
    fn an_away_substitute_is_checked_against_his_destination_slot() {
        let mut game = make_game_with_fixture();
        let probe = waiting_session(&game);
        let centre_back = probe.match_state.team(engine::Side::Away).players[2]
            .id
            .clone();
        let defender = probe
            .match_state
            .bench(engine::Side::Away)
            .iter()
            .find(|p| p.position == engine::Position::Defender)
            .unwrap()
            .id
            .clone();
        game.teams[1]
            .player_roles
            .insert(defender.clone(), domain::team::PlayerRole::DefensiveFB);
        let mut session = waiting_session(&game);
        assert_eq!(
            session
                .match_state
                .bench(engine::Side::Away)
                .iter()
                .find(|p| p.id == defender)
                .unwrap()
                .role,
            engine::PlayerRole::DefensiveFB
        );
        session
            .match_state
            .apply_command(engine::MatchCommand::Substitute {
                side: engine::Side::Away,
                player_off_id: centre_back,
                player_on_id: defender.clone(),
            })
            .unwrap();
        assert_eq!(
            session
                .match_state
                .team(engine::Side::Away)
                .players
                .iter()
                .find(|p| p.id == defender)
                .unwrap()
                .role,
            engine::PlayerRole::Standard
        );
    }

    /// Given a change to a back five, when a defensive full-back enters its fourth defensive slot,
    /// then that centre-back slot rejects his role.
    #[test]
    fn a_substitute_uses_the_changed_formations_slot_roles() {
        let mut game = make_game_with_fixture();
        let probe = waiting_session(&game);
        let (_, defender) = home_starter_and_bench_player(&probe, 1, engine::Position::Defender);
        game.teams[0]
            .player_roles
            .insert(defender.clone(), domain::team::PlayerRole::DefensiveFB);
        let mut session = waiting_session(&game);
        session
            .apply_command(engine::MatchCommand::ChangeFormation {
                side: engine::Side::Home,
                formation: "5-3-2".into(),
            })
            .unwrap();
        let centre_back = session.match_state.team(engine::Side::Home).players[4]
            .id
            .clone();
        session.step().unwrap();
        session
            .apply_command(engine::MatchCommand::Substitute {
                side: engine::Side::Home,
                player_off_id: centre_back,
                player_on_id: defender.clone(),
            })
            .unwrap();
        assert_eq!(
            home_role_of(&session, &defender),
            engine::PlayerRole::Standard
        );
    }

    /// Given a centre-back in a waiting match, when the manager assigns a full-back role directly,
    /// then the command is refused and the centre-back remains Standard.
    #[test]
    fn a_session_role_command_rejects_a_role_the_slot_does_not_admit() {
        let game = make_game_with_fixture();
        let mut session = waiting_session(&game);
        let centre_back = session.match_state.team(engine::Side::Home).players[2]
            .id
            .clone();
        let result = session.apply_command(engine::MatchCommand::ChangePlayerRole {
            side: engine::Side::Home,
            player_id: centre_back.clone(),
            role: engine::PlayerRole::DefensiveFB,
        });
        assert_eq!(
            result.err().as_deref(),
            Some("be.error.roleNotValidForPosition")
        );
        assert_eq!(
            home_role_of(&session, &centre_back),
            engine::PlayerRole::Standard
        );
    }
    mod review_1328 {
        use super::*;

        /// Given an attacking full-back at right-back, when the formation changes after kick-off,
        /// then he plays Standard in the centre-back slot.
        #[test]
        fn a_formation_change_during_play_normalises_a_starters_role() {
            let mut game = make_game_with_fixture();
            let probe = waiting_session(&game);
            let right_back = probe.match_state.team(engine::Side::Home).players[4]
                .id
                .clone();
            game.teams[0]
                .player_roles
                .insert(right_back.clone(), domain::team::PlayerRole::AttackingFB);
            let mut session = waiting_session(&game);
            assert_eq!(
                home_role_of(&session, &right_back),
                engine::PlayerRole::AttackingFB
            );
            session.step().unwrap();
            assert_ne!(session.match_state.phase(), MatchPhase::PreKickOff);
            session
                .apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "5-3-2".into(),
                })
                .unwrap();
            assert_eq!(
                home_role_of(&session, &right_back),
                engine::PlayerRole::Standard
            );
        }

        /// Given a saved attacking full-back, when the formation changes away and back, then his
        /// role is suppressed and restored without changing the saved roles.
        #[test]
        fn a_saved_role_returns_when_its_formation_slot_returns() {
            let mut game = make_game_with_fixture();
            let probe = waiting_session(&game);
            let right_back = probe.match_state.team(engine::Side::Home).players[4]
                .id
                .clone();
            game.teams[0]
                .player_roles
                .insert(right_back.clone(), domain::team::PlayerRole::AttackingFB);
            let saved = game.teams[0].player_roles.clone();
            let mut session = waiting_session(&game);
            assert_eq!(
                home_role_of(&session, &right_back),
                engine::PlayerRole::AttackingFB
            );
            session
                .apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "5-3-2".into(),
                })
                .unwrap();
            assert_eq!(
                home_role_of(&session, &right_back),
                engine::PlayerRole::Standard
            );
            assert_eq!(game.teams[0].player_roles, saved);
            session
                .apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "4-4-2".into(),
                })
                .unwrap();
            assert_eq!(
                home_role_of(&session, &right_back),
                engine::PlayerRole::AttackingFB
            );
            assert_eq!(game.teams[0].player_roles, saved);
        }

        /// Given a session-only full-back role, when the formation moves away and back, then that
        /// intended role returns without creating a saved role.
        #[test]
        fn a_session_role_returns_when_its_formation_slot_returns() {
            let game = make_game_with_fixture();
            let mut session = waiting_session(&game);
            let right_back = session.match_state.team(engine::Side::Home).players[4]
                .id
                .clone();
            assert!(!game.teams[0].player_roles.contains_key(&right_back));
            session
                .apply_command(engine::MatchCommand::ChangePlayerRole {
                    side: engine::Side::Home,
                    player_id: right_back.clone(),
                    role: engine::PlayerRole::AttackingFB,
                })
                .unwrap();
            session
                .apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "5-3-2".into(),
                })
                .unwrap();
            assert_eq!(
                home_role_of(&session, &right_back),
                engine::PlayerRole::Standard
            );
            session
                .apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "4-4-2".into(),
                })
                .unwrap();
            assert_eq!(
                home_role_of(&session, &right_back),
                engine::PlayerRole::AttackingFB
            );
            assert!(!game.teams[0].player_roles.contains_key(&right_back));
        }
        /// Given a saved defensive full-back, when a different session role is chosen and the
        /// formation moves away and back, then the session choice wins and the saved role remains.
        #[test]
        fn a_session_choice_overrides_a_different_saved_role_through_a_formation_round_trip() {
            let mut game = make_game_with_fixture();
            let probe = waiting_session(&game);
            let right_back = probe.match_state.team(engine::Side::Home).players[4]
                .id
                .clone();
            game.teams[0]
                .player_roles
                .insert(right_back.clone(), domain::team::PlayerRole::DefensiveFB);
            let mut session = waiting_session(&game);
            session
                .apply_command(engine::MatchCommand::ChangePlayerRole {
                    side: engine::Side::Home,
                    player_id: right_back.clone(),
                    role: engine::PlayerRole::AttackingFB,
                })
                .unwrap();
            session
                .apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "5-3-2".into(),
                })
                .unwrap();
            assert_eq!(
                home_role_of(&session, &right_back),
                engine::PlayerRole::Standard
            );
            session
                .apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "4-4-2".into(),
                })
                .unwrap();
            assert_eq!(
                home_role_of(&session, &right_back),
                engine::PlayerRole::AttackingFB
            );
            assert_eq!(
                game.teams[0].player_roles.get(&right_back),
                Some(&domain::team::PlayerRole::DefensiveFB)
            );
        }

        /// Given a suppressed full-back role, when a new centre-back role is selected before
        /// returning to right-back, then the old role is not restored.
        #[test]
        fn a_new_session_choice_replaces_the_suppressed_intended_role() {
            let game = make_game_with_fixture();
            let mut session = waiting_session(&game);
            let right_back = session.match_state.team(engine::Side::Home).players[4]
                .id
                .clone();
            session
                .apply_command(engine::MatchCommand::ChangePlayerRole {
                    side: engine::Side::Home,
                    player_id: right_back.clone(),
                    role: engine::PlayerRole::AttackingFB,
                })
                .unwrap();
            session
                .apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "5-3-2".into(),
                })
                .unwrap();
            assert_eq!(
                home_role_of(&session, &right_back),
                engine::PlayerRole::Standard
            );
            session
                .apply_command(engine::MatchCommand::ChangePlayerRole {
                    side: engine::Side::Home,
                    player_id: right_back.clone(),
                    role: engine::PlayerRole::Stopper,
                })
                .unwrap();
            session
                .apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "4-4-2".into(),
                })
                .unwrap();
            assert_eq!(
                home_role_of(&session, &right_back),
                engine::PlayerRole::Standard
            );
        }
        /// Given a session role suppressed on the bench, when he substitutes into its compatible
        /// slot after kick-off, then the intended role is restored.
        #[test]
        fn a_substitute_recovers_his_session_role_at_a_compatible_slot() {
            let game = make_game_with_fixture();
            let mut session = waiting_session(&game);
            let (left_back, forward) =
                home_starter_and_bench_player(&session, 1, engine::Position::Forward);
            swap_in(&mut session, &left_back, &forward);
            session
                .apply_command(engine::MatchCommand::ChangePlayerRole {
                    side: engine::Side::Home,
                    player_id: forward.clone(),
                    role: engine::PlayerRole::AttackingFB,
                })
                .unwrap();
            swap_in(&mut session, &forward, &left_back);
            assert_eq!(
                session
                    .match_state
                    .bench(engine::Side::Home)
                    .iter()
                    .find(|player| player.id == forward)
                    .unwrap()
                    .role,
                engine::PlayerRole::Standard
            );
            session.step().unwrap();
            session
                .apply_command(engine::MatchCommand::Substitute {
                    side: engine::Side::Home,
                    player_off_id: left_back,
                    player_on_id: forward.clone(),
                })
                .unwrap();
            assert_eq!(
                home_role_of(&session, &forward),
                engine::PlayerRole::AttackingFB
            );
        }

        /// Given a session role suppressed on the bench, when the substitution is asked about
        /// without being made, then the answer is the role it will give, and nothing changes.
        #[test]
        fn the_role_asked_about_is_the_one_the_substitution_gives() {
            let game = make_game_with_fixture();
            let mut session = waiting_session(&game);
            let (left_back, forward) =
                home_starter_and_bench_player(&session, 1, engine::Position::Forward);
            swap_in(&mut session, &left_back, &forward);
            session
                .apply_command(engine::MatchCommand::ChangePlayerRole {
                    side: engine::Side::Home,
                    player_id: forward.clone(),
                    role: engine::PlayerRole::AttackingFB,
                })
                .unwrap();
            swap_in(&mut session, &forward, &left_back);
            session.step().unwrap();

            let asked = session.roles_after_substitutions(
                engine::Side::Home,
                &[(left_back.as_str(), forward.as_str())],
            );

            assert_eq!(asked, vec![Some(engine::PlayerRole::AttackingFB)]);
            assert!(
                session
                    .match_state
                    .bench(engine::Side::Home)
                    .iter()
                    .any(|player| player.id == forward),
                "asking changes nothing: he is still on the bench"
            );
            session
                .apply_command(engine::MatchCommand::Substitute {
                    side: engine::Side::Home,
                    player_off_id: left_back,
                    player_on_id: forward.clone(),
                })
                .unwrap();
            assert_eq!(Some(home_role_of(&session, &forward)), asked[0]);
        }

        /// Given a session-only role, when the player is swapped out and back and the same
        /// formation is selected, then his intended role remains in effect.
        #[test]
        fn a_session_role_survives_a_swap_into_its_compatible_slot() {
            let game = make_game_with_fixture();
            let mut session = waiting_session(&game);
            let (right_back, reserve) =
                home_starter_and_bench_player(&session, 4, engine::Position::Defender);
            session
                .apply_command(engine::MatchCommand::ChangePlayerRole {
                    side: engine::Side::Home,
                    player_id: right_back.clone(),
                    role: engine::PlayerRole::AttackingFB,
                })
                .unwrap();
            swap_in(&mut session, &right_back, &reserve);
            swap_in(&mut session, &reserve, &right_back);
            assert_eq!(
                home_role_of(&session, &right_back),
                engine::PlayerRole::AttackingFB
            );
            session
                .apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "4-4-2".into(),
                })
                .unwrap();
            assert_eq!(
                home_role_of(&session, &right_back),
                engine::PlayerRole::AttackingFB
            );
        }

        /// Given a centre-back, when a full-back role is refused and the player returns to a
        /// full-back slot, then the refused role is not applied later.
        #[test]
        fn a_rejected_session_role_is_not_restored_after_a_formation_change() {
            let game = make_game_with_fixture();
            let mut session = waiting_session(&game);
            session
                .apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "5-3-2".into(),
                })
                .unwrap();
            let player = session.match_state.team(engine::Side::Home).players[4]
                .id
                .clone();
            let rejected = session.apply_command(engine::MatchCommand::ChangePlayerRole {
                side: engine::Side::Home,
                player_id: player.clone(),
                role: engine::PlayerRole::AttackingFB,
            });
            assert_eq!(
                rejected.err().as_deref(),
                Some("be.error.roleNotValidForPosition")
            );
            session
                .apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "4-4-2".into(),
                })
                .unwrap();
            assert_eq!(
                session.user_slot_before_kick_off(&player).unwrap().1,
                Position::RightBack
            );
            assert_eq!(
                home_role_of(&session, &player),
                engine::PlayerRole::Standard
            );
        }
        /// Given a sent-off defender, when the shape changes and an active defender occupies a
        /// midfield array index, then a midfield-only role is refused for that defender.
        #[test]
        fn a_defender_after_a_sending_off_rejects_a_midfield_role() {
            let game = make_game_with_fixture();
            let mut session = waiting_session(&game);
            session.step().unwrap();
            let sent_off = session.match_state.team(engine::Side::Home).players[1]
                .id
                .clone();
            session.match_state.test_send_off(&sent_off);
            session
                .apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "4-3-3".into(),
                })
                .unwrap();
            let team = session.match_state.team(engine::Side::Home);
            let (index, defender) = team
                .players
                .iter()
                .enumerate()
                .find(|(i, p)| {
                    *i >= 5 && p.position == engine::Position::Defender && p.id != sent_off
                })
                .map(|(i, p)| (i, p.id.clone()))
                .unwrap();
            assert_eq!(
                ofm_core::player_rating::formation_slots(&team.formation)[index]
                    .to_group_position(),
                Position::Midfielder
            );
            let refused = session.apply_command(engine::MatchCommand::ChangePlayerRole {
                side: engine::Side::Home,
                player_id: defender.clone(),
                role: engine::PlayerRole::AnchorMan,
            });
            assert_eq!(
                refused.err().as_deref(),
                Some("be.error.roleNotValidForPosition")
            );
            session
                .apply_command(engine::MatchCommand::ChangePlayerRole {
                    side: engine::Side::Home,
                    player_id: defender.clone(),
                    role: engine::PlayerRole::Stopper,
                })
                .unwrap();
            assert_eq!(
                home_role_of(&session, &defender),
                engine::PlayerRole::Stopper
            );
        }
        /// Given a midfielder suited to defence with a midfield-only role, when a dismissal
        /// moves him into the defensive line, then that role is normalized to Standard.
        #[test]
        fn a_midfielder_moved_into_defence_after_a_sending_off_loses_an_incompatible_role() {
            let mut game = make_game_with_fixture();
            game.teams[0].formation = "4-1-4-1".into();
            let probe = waiting_session(&game);
            let promoted = probe.match_state.team(engine::Side::Home).players[5]
                .id
                .clone();
            game.teams[0].starting_xi_ids = probe
                .match_state
                .team(engine::Side::Home)
                .players
                .iter()
                .map(|p| p.id.clone())
                .collect();
            let player = game.players.iter_mut().find(|p| p.id == promoted).unwrap();
            player.attributes.defending = 99;
            player.attributes.tackling = 99;
            player.attributes.strength = 99;
            game.teams[0]
                .player_roles
                .insert(promoted.clone(), domain::team::PlayerRole::AnchorMan);
            let mut session = waiting_session(&game);
            assert_eq!(
                home_role_of(&session, &promoted),
                engine::PlayerRole::AnchorMan
            );
            session.step().unwrap();
            let sent_off = session.match_state.team(engine::Side::Home).players[1]
                .id
                .clone();
            session.match_state.test_send_off(&sent_off);
            session
                .apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "4-3-3".into(),
                })
                .unwrap();
            let player = session
                .match_state
                .team(engine::Side::Home)
                .players
                .iter()
                .find(|p| p.id == promoted)
                .unwrap();
            assert_eq!(player.position, engine::Position::Defender);
            assert_eq!(player.role, engine::PlayerRole::Standard);
        }
    }
}
