use chrono::{TimeZone, Utc};
use domain::league::{
    CompetitionScope, CompetitionType, Fixture, FixtureCompetition, FixtureStatus,
    KnockoutRoundState, League, StandingEntry,
};
use domain::manager::Manager;
use domain::news::NewsCategory;
use domain::player::{
    Injury, Player, PlayerAttributes, PlayerIssue, PlayerIssueCategory, PlayerPromise,
    PlayerPromiseKind, Position,
};
use domain::staff::{Staff, StaffAttributes, StaffRole};
use domain::team::Team;
use engine::Side;
use engine::report::{GoalDetail, MatchReport, PlayerMatchStats, TeamStats};
use ofm_core::clock::GameClock;
use ofm_core::game::Game;
use ofm_core::turn;
use std::collections::HashMap;

#[path = "turn_tests/determinism.rs"]
mod determinism;
#[path = "turn_tests/fixtures.rs"]
mod fixtures;
#[path = "turn_tests/kick_off_expectation.rs"]
mod kick_off_expectation;
#[path = "turn_tests/live_match_day.rs"]
mod live_match_day;
#[path = "turn_tests/match_injuries.rs"]
mod match_injuries;
#[path = "turn_tests/own_forfeit.rs"]
mod own_forfeit;
#[path = "turn_tests/post_match_reactions.rs"]
mod post_match_reactions;
#[path = "turn_tests/squad_floor.rs"]
mod squad_floor;
#[path = "turn_tests/training_ground.rs"]
mod training_ground;
#[path = "turn_tests/training_injuries.rs"]
mod training_injuries;
#[path = "turn_tests/unfollowed.rs"]
mod unfollowed;
#[path = "turn_tests/unwatched.rs"]
mod unwatched;
#[path = "turn_tests/user_matchday.rs"]
mod user_matchday;

use fixtures::*;

#[test]
fn process_day_simulates_due_national_team_fixture() {
    use domain::national_team::NationalTeam;

    // No club match today (the helper shifts the club fixture to 2025-06-16).
    let mut game = make_game_without_match_today();
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();

    let home_squad: Vec<String> = vec!["t1_fwd0".into(), "t1_mid0".into(), "t1_def0".into()];
    let away_squad: Vec<String> = vec!["t2_fwd0".into(), "t2_mid0".into()];

    let mut home = NationalTeam::new("nt-eng".into(), "England".into(), "ENG".into(), None);
    home.squad_player_ids = home_squad;
    home.fixtures.push(Fixture {
        postponement: None,
        id: "ntf-x".into(),
        competition_id: "international-friendlies".into(),
        matchday: 1,
        date: today,
        home_team_id: "nt-eng".into(),
        away_team_id: "nt-bra".into(),
        competition: FixtureCompetition::InternationalNation,
        status: FixtureStatus::Scheduled,
        result: None,
    });
    let mut away = NationalTeam::new("nt-bra".into(), "Brazil".into(), "BRA".into(), None);
    away.squad_player_ids = away_squad;
    game.national_teams = vec![home, away];

    turn::process_day(&mut game);

    let fixture = &game.national_teams[0].fixtures[0];
    assert_eq!(
        fixture.status,
        FixtureStatus::Completed,
        "process_day should simulate a national-team fixture due today"
    );
    assert!(fixture.result.is_some());
}

#[test]
fn process_day_routes_world_cup_fixtures_to_the_national_team_engine() {
    use domain::national_team::NationalTeam;

    let mut game = make_game_without_match_today();
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();

    let mut england = NationalTeam::new("nt-eng".into(), "England".into(), "ENG".into(), None);
    england.squad_player_ids = vec!["t1_fwd0".into(), "t1_mid0".into()];
    let mut brazil = NationalTeam::new("nt-bra".into(), "Brazil".into(), "BR".into(), None);
    brazil.squad_player_ids = vec!["t2_fwd0".into()];
    game.national_teams = vec![england, brazil];

    let mut cup = League::new(
        "wc".to_string(),
        "World Cup 2026".to_string(),
        2026,
        &["nt-eng".to_string(), "nt-bra".to_string()],
    );
    cup.kind = CompetitionType::InternationalNation;
    cup.scope = CompetitionScope::International;
    cup.rules.format = domain::league::CompetitionFormat::Knockout;
    cup.standings.clear();
    cup.fixtures.push(Fixture {
        postponement: None,
        id: "wc-final".to_string(),
        competition_id: "wc".to_string(),
        matchday: 1,
        date: today,
        home_team_id: "nt-eng".to_string(),
        away_team_id: "nt-bra".to_string(),
        competition: FixtureCompetition::InternationalNation,
        status: FixtureStatus::Scheduled,
        result: None,
    });
    cup.knockout_rounds.push(KnockoutRoundState {
        id: "wc-round-1".to_string(),
        name: "Final".to_string(),
        fixture_ids: vec!["wc-final".to_string()],
        ..Default::default()
    });
    game.competitions.push(cup);

    turn::process_day(&mut game);

    let cup = game.competitions.iter().find(|c| c.id == "wc").unwrap();
    assert_eq!(
        cup.fixtures[0].status,
        FixtureStatus::Completed,
        "the national-team engine must simulate the World Cup fixture"
    );
    assert!(cup.fixtures[0].result.is_some());
    // The club league (no match today) is untouched by the tournament.
    assert!(
        game.league
            .as_ref()
            .unwrap()
            .fixtures
            .iter()
            .all(|f| f.status == FixtureStatus::Scheduled),
        "club fixtures must not be dragged into the national-team matchday"
    );
}

/// Given an AI manager already warned, whose board has fallen to 5 (league results move it match
///       by match, #1509; the day's turn no longer rebuilds it from form)
/// When a day with no match is processed
/// Then he is sacked: the club has no manager, the news reports the change, and the user keeps
///      his job
#[test]
fn process_day_fires_an_ai_manager_whose_board_has_run_out_of_patience() {
    let mut game = make_game_without_match_today();

    game.teams
        .iter_mut()
        .find(|team| team.id == "team2")
        .unwrap()
        .manager_id = Some("mgr2".to_string());

    let mut ai_manager = Manager::new(
        "mgr2".to_string(),
        "Marco".to_string(),
        "Rossi".to_string(),
        "1978-03-12".to_string(),
        "Italy".to_string(),
    );
    ai_manager.hire("team2".to_string());
    ai_manager.satisfaction = 5;
    ai_manager.warning_stage = 1;
    game.managers.push(ai_manager);

    turn::process_day(&mut game);

    let rival_team = game.teams.iter().find(|team| team.id == "team2").unwrap();
    assert!(rival_team.manager_id.is_none());
    assert!(game.news.iter().any(|article| {
        article.category == NewsCategory::ManagerialChange
            && article.team_ids.contains(&"team2".to_string())
    }));
    assert_eq!(game.manager.team_id.as_deref(), Some("team1"));
}

/// Given an AI manager on a final warning, the board at 5, three league matches into a stint
/// When a day with no match is processed
/// Then the manager keeps the job: no manager is dismissed in a stint's first ten league matches
#[test]
fn process_day_keeps_an_ai_manager_in_a_stints_first_ten_league_matches() {
    let mut game = make_game_without_match_today();
    let mut ai_manager = Manager::new(
        "mgr2".to_string(),
        "Marco".to_string(),
        "Rossi".to_string(),
        "1978-03-12".to_string(),
        "Italy".to_string(),
    );
    ai_manager.hire("team2".to_string());
    ai_manager.satisfaction = 5;
    ai_manager.warning_stage = 2;
    game.managers.push(ai_manager);
    open_stint(&mut game, 2, "mgr2", "team2");
    let stint = game
        .board
        .stints
        .iter_mut()
        .find(|stint| stint.manager_id == "mgr2")
        .unwrap();
    stint.league_matches_judged = Some(3);

    turn::process_day(&mut game);

    let rival_team = game.teams.iter().find(|team| team.id == "team2").unwrap();
    assert_eq!(rival_team.manager_id.as_deref(), Some("mgr2"));
}

#[test]
fn process_day_hires_replacement_for_long_vacant_ai_club() {
    let mut game = make_game_without_match_today();
    game.staff.push(make_staff(
        "staff-team2",
        "team2",
        StaffRole::AssistantManager,
        "Marco",
        "Rossi",
    ));

    let mut fired_manager = Manager::new(
        "mgr2".to_string(),
        "Former".to_string(),
        "Boss".to_string(),
        "1978-03-12".to_string(),
        "England".to_string(),
    );
    fired_manager.hire("team2".to_string());
    fired_manager.fire("2025-06-14");
    game.managers.push(fired_manager.clone());
    game.vacant_team_days.insert("team2".to_string(), 6);

    turn::process_day(&mut game);

    let replacement_manager_id = game
        .teams
        .iter()
        .find(|team| team.id == "team2")
        .and_then(|team| team.manager_id.clone())
        .expect("aged vacancy should be filled during daily processing");

    assert_ne!(replacement_manager_id, fired_manager.id);
    assert!(
        game.managers
            .iter()
            .any(|manager| manager.id == replacement_manager_id
                && manager.team_id.as_deref() == Some("team2"))
    );
    assert!(!game.vacant_team_days.contains_key("team2"));
}

/// Given an AI club covered for two months by an interim and an unemployed manager of matching standing
/// When a day is processed
/// Then the unemployed manager takes the club and the interim leaves the active pool.
#[test]
fn process_day_replaces_a_long_serving_interim_from_the_unemployed_market() {
    let mut game = make_game_without_match_today();
    let reputation = game
        .teams
        .iter()
        .find(|t| t.id == "team2")
        .unwrap()
        .reputation;
    let mut stand_in = Manager::new(
        "mgr_team2_assistant".to_string(),
        "Stand".to_string(),
        "In".to_string(),
        "1975-01-01".to_string(),
        "England".to_string(),
    );
    stand_in.interim = true;
    stand_in.hire("team2".to_string());
    stand_in.satisfaction = 80;
    stand_in
        .career_history
        .push(domain::manager::ManagerCareerEntry::open(
            "team2".to_string(),
            "Rival FC".to_string(),
            "2020-01-01".to_string(),
        ));
    game.teams
        .iter_mut()
        .find(|t| t.id == "team2")
        .unwrap()
        .manager_id = Some(stand_in.id.clone());
    game.managers.push(stand_in);
    let mut free = Manager::new(
        "free-agent".to_string(),
        "Free".to_string(),
        "Agent".to_string(),
        "1975-01-01".to_string(),
        "England".to_string(),
    );
    free.reputation = reputation;
    game.managers.push(free);

    turn::process_day(&mut game);

    let team2 = game.teams.iter().find(|t| t.id == "team2").unwrap();
    assert_eq!(team2.manager_id.as_deref(), Some("free-agent"));
    assert!(
        game.retired_managers
            .iter()
            .any(|m| m.id == "mgr_team2_assistant")
    );
}

// ---------------------------------------------------------------------------

#[test]
fn process_day_advances_clock() {
    let mut game = make_game_with_match();
    let before = game.clock.current_date;
    turn::process_day(&mut game);
    assert_eq!(
        (game.clock.current_date - before).num_days(),
        1,
        "Clock should advance by 1 day"
    );
}

#[test]
fn process_day_simulates_match() {
    let mut game = make_game_with_match();
    turn::process_day(&mut game);

    let fixture = &game.league.as_ref().unwrap().fixtures[0];
    assert_eq!(fixture.status, FixtureStatus::Completed);
    assert!(fixture.result.is_some());
}

#[test]
fn process_day_updates_standings() {
    let mut game = make_game_with_match();
    turn::process_day(&mut game);

    let standings = &game.league.as_ref().unwrap().standings;
    let total_played: u32 = standings.iter().map(|s| s.played).sum();
    assert_eq!(
        total_played, 2,
        "Both teams should have played 1 match each"
    );
}

#[test]
fn process_day_no_match_runs_training() {
    let mut game = make_game_with_match();
    // Set fixture to a different date so there's no match today
    game.league.as_mut().unwrap().fixtures[0].date = "2025-06-20".to_string();

    turn::process_day(&mut game);

    // Training may or may not affect condition depending on schedule, but clock advances
    assert_eq!(
        game.clock.current_date.format("%Y-%m-%d").to_string(),
        "2025-06-16"
    );
}

#[test]
fn process_day_no_league_no_crash() {
    let mut game = make_game_with_match();
    game.league = None;
    turn::process_day(&mut game);
    assert_eq!(
        game.clock.current_date.format("%Y-%m-%d").to_string(),
        "2025-06-16"
    );
}

#[test]
fn process_day_generates_match_result_message() {
    let mut game = make_game_with_match();
    turn::process_day(&mut game);

    // Should have a match result message for the user's team
    let result_msgs = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("result_"))
        .count();
    assert!(
        result_msgs > 0,
        "Should generate match result message for user's team"
    );
}

#[test]
fn process_day_generates_news() {
    let mut game = make_game_with_match();
    turn::process_day(&mut game);

    assert!(
        !game.news.is_empty(),
        "Should generate news articles after match day"
    );
}

#[test]
fn process_day_releases_players_with_expired_contracts() {
    let mut game = make_game_with_match();
    game.league.as_mut().unwrap().fixtures[0].date = "2025-06-20".to_string();
    // The AI rival is sound and at its planning target, so it has no reason to
    // sign the player this release puts on the market.
    deepen_squad(&mut game, "team2", "t2");

    let player = game.players.iter_mut().find(|p| p.id == "t1_fwd0").unwrap();
    player.stage_contract_end(Some("2025-06-15".to_string()));
    player.stage_wage(12_000);
    player.morale = 70;

    turn::process_day(&mut game);

    let released_player = game.players.iter().find(|p| p.id == "t1_fwd0").unwrap();
    assert_eq!(released_player.team_id, None);
    assert_eq!(released_player.contract_end(), None);
    assert_eq!(released_player.wage(), 0);
    let message = game
        .messages
        .iter()
        .find(|message| message.id == "contract_expired_t1_fwd0_2025-06-15_1")
        .expect("An inbox message should explain that the player left on a free");
    assert_eq!(
        message.subject_key.as_deref(),
        Some("be.msg.contractExpired.subject")
    );
    assert_eq!(
        message.body_key.as_deref(),
        Some("be.msg.contractExpired.body")
    );
    assert_eq!(
        message.sender_key.as_deref(),
        Some("be.sender.assistantManager")
    );
    assert_eq!(
        message.sender_role_key.as_deref(),
        Some("be.role.assistantManager")
    );
    assert!(message.subject.is_empty());
    assert!(message.body.is_empty());
    assert!(message.sender.is_empty());
    assert!(message.sender_role.is_empty());
}

// ---------------------------------------------------------------------------
// finish_live_match_day tests
// ---------------------------------------------------------------------------

#[test]
fn finish_live_match_day_advances_clock() {
    let mut game = make_game_with_match();
    let before = game.clock.current_date;
    turn::finish_live_match_day(&mut game);
    assert_eq!((game.clock.current_date - before).num_days(), 1);
}

// ---------------------------------------------------------------------------
// simulate_other_matches tests
// ---------------------------------------------------------------------------

#[test]
fn simulate_other_matches_processes_all() {
    let mut game = make_game_with_match();
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    turn::simulate_other_matches(&mut game, &today, None);

    let fixture = &game.league.as_ref().unwrap().fixtures[0];
    assert_eq!(fixture.status, FixtureStatus::Completed);
}

#[test]
fn simulate_other_matches_skips_fixture() {
    let mut game = make_game_with_match();
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    // Skip the only fixture
    turn::simulate_other_matches(&mut game, &today, Some(0));

    let fixture = &game.league.as_ref().unwrap().fixtures[0];
    assert_eq!(
        fixture.status,
        FixtureStatus::Scheduled,
        "Skipped fixture should remain scheduled"
    );
}

#[test]
fn simulate_other_matches_no_league_no_crash() {
    let mut game = make_game_with_match();
    game.league = None;
    turn::simulate_other_matches(&mut game, "2025-06-15", None);
}

// ---------------------------------------------------------------------------
// apply_match_report tests
// ---------------------------------------------------------------------------

#[test]
fn apply_match_report_updates_fixture_status() {
    let mut game = make_game_with_match();
    let report = empty_report(2, 1);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let fixture = &game.league.as_ref().unwrap().fixtures[0];
    assert_eq!(fixture.status, FixtureStatus::Completed);
    let result = fixture.result.as_ref().unwrap();
    assert_eq!(result.home_goals, 2);
    assert_eq!(result.away_goals, 1);
    let persisted_report = result
        .report
        .as_ref()
        .expect("compact report should persist");
    assert_eq!(persisted_report.total_minutes, 90);
    assert_eq!(persisted_report.home_stats.possession_pct, 50);
    assert_eq!(persisted_report.away_stats.possession_pct, 50);
}

#[test]
fn apply_match_report_persists_shootout_score() {
    // Regression: a live match decided on penalties used to persist with
    // home_penalties: None (and, before the engine fix, an inflated
    // scoreline). The regulation draw and the shootout score must both land
    // on the fixture's MatchResult so advancing_is_home() picks the winner.
    let mut game = make_game_with_match();
    let mut report = empty_report(1, 1);
    report.home_penalties = Some(3);
    report.away_penalties = Some(4);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let fixture = &game.league.as_ref().unwrap().fixtures[0];
    let result = fixture.result.as_ref().unwrap();
    assert_eq!(result.home_goals, 1);
    assert_eq!(result.away_goals, 1);
    assert_eq!(result.home_penalties, Some(3));
    assert_eq!(result.away_penalties, Some(4));
    assert!(!result.advancing_is_home());
}

#[test]
fn apply_match_report_updates_standings() {
    let mut game = make_game_with_match();
    let report = empty_report(2, 1);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let standings = &game.league.as_ref().unwrap().standings;
    let home = standings.iter().find(|s| s.team_id == "team1").unwrap();
    let away = standings.iter().find(|s| s.team_id == "team2").unwrap();

    assert_eq!(home.played, 1);
    assert_eq!(home.won, 1);
    assert_eq!(home.points, 3);
    assert_eq!(home.goals_for, 2);
    assert_eq!(home.goals_against, 1);

    assert_eq!(away.played, 1);
    assert_eq!(away.lost, 1);
    assert_eq!(away.points, 0);
}

#[test]
fn apply_match_report_draw_standings() {
    let mut game = make_game_with_match();
    let report = empty_report(1, 1);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let standings = &game.league.as_ref().unwrap().standings;
    let home = standings.iter().find(|s| s.team_id == "team1").unwrap();
    let away = standings.iter().find(|s| s.team_id == "team2").unwrap();

    assert_eq!(home.drawn, 1);
    assert_eq!(home.points, 1);
    assert_eq!(away.drawn, 1);
    assert_eq!(away.points, 1);
}

#[test]
fn apply_match_report_updates_player_stats() {
    let mut game = make_game_with_match();
    let report = report_with_scorer(2, 0, "t1_fwd0", Side::Home);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let scorer = game.players.iter().find(|p| p.id == "t1_fwd0").unwrap();
    assert_eq!(scorer.stats.appearances, 1);
    assert_eq!(scorer.stats.goals, 2);
    assert_eq!(scorer.stats.shots, 3);
    assert_eq!(scorer.stats.shots_on_target, 2);
    assert_eq!(scorer.stats.passes_completed, 30);
    assert_eq!(scorer.stats.passes_attempted, 35);
    assert_eq!(scorer.stats.tackles_won, 2);
    assert_eq!(scorer.stats.interceptions, 1);
    assert_eq!(scorer.stats.fouls_committed, 1);
    assert!(scorer.stats.avg_rating > 0.0);
}

/// Given a league match in which a forward scores twice, its report already applied
/// When the same report is applied to that fixture a second time
/// Then nothing counts twice: the forward keeps one appearance and two goals, each club's form
///      keeps one result, and the table one match each
#[test]
fn a_match_report_applied_twice_counts_once() {
    let mut game = make_game_with_match();
    let report = report_with_scorer(2, 0, "t1_fwd0", Side::Home);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);
    let form_lengths = |game: &Game| -> Vec<usize> {
        ["team1", "team2"]
            .iter()
            .map(|club| {
                game.teams
                    .iter()
                    .find(|team| team.id == *club)
                    .unwrap()
                    .form
                    .len()
            })
            .collect()
    };
    let form_after_one = form_lengths(&game);

    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let scorer = game.players.iter().find(|p| p.id == "t1_fwd0").unwrap();
    assert_eq!((scorer.stats.appearances, scorer.stats.goals), (1, 2));
    assert_eq!(form_lengths(&game), form_after_one);
    let standings = &game.league.as_ref().unwrap().standings;
    for club in ["team1", "team2"] {
        let row = standings.iter().find(|row| row.team_id == club).unwrap();
        assert_eq!(row.played, 1, "{club} played once");
    }
}

/// team1's fixture, played as `competition`, with t1_fwd0 scoring twice in a 2-0.
fn scorer_after(competition: FixtureCompetition) -> domain::player::PlayerSeasonStats {
    let mut game = make_game_with_match();
    game.league.as_mut().unwrap().fixtures[0].competition = competition;
    let report = report_with_scorer(2, 0, "t1_fwd0", Side::Home);

    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let scorer = game.players.iter().find(|p| p.id == "t1_fwd0").unwrap();
    scorer.stats.clone()
}

/// Given a pre-season friendly in which a forward scores twice,
/// When the report is applied,
/// Then his season stats do not move: a friendly is played for nothing, and the Golden Boot,
/// his development and his valuation read these stats.
#[test]
fn a_friendly_is_not_part_of_a_players_season_stats() {
    for competition in [
        FixtureCompetition::Friendly,
        FixtureCompetition::FriendlyCup,
        FixtureCompetition::PreseasonTournament,
    ] {
        let stats = scorer_after(competition.clone());
        assert_eq!(
            (stats.appearances, stats.goals),
            (0, 0),
            "{competition:?} counts for nothing"
        );
    }
}

/// Given a cup tie in which a forward scores twice,
/// When the report is applied,
/// Then it is not part of his league season: the division's awards rank by league matches.
#[test]
fn a_cup_tie_is_not_part_of_a_players_league_season() {
    let mut game = make_game_with_match();
    game.league.as_mut().unwrap().fixtures[0].competition = FixtureCompetition::Cup;

    turn::apply_match_report(
        &mut game,
        0,
        "team1",
        "team2",
        &report_with_scorer(2, 0, "t1_fwd0", Side::Home),
    );

    let scorer = game.players.iter().find(|p| p.id == "t1_fwd0").unwrap();
    assert!(scorer.league_stats_by_competition.is_empty());
}

/// Given a league match in which a forward scores twice,
/// When the report is applied,
/// Then it is part of both his season and his league season, rating included.
#[test]
fn a_league_match_is_part_of_a_players_season_and_league_season() {
    let mut game = make_game_with_match();

    turn::apply_match_report(
        &mut game,
        0,
        "team1",
        "team2",
        &report_with_scorer(2, 0, "t1_fwd0", Side::Home),
    );

    let scorer = game.players.iter().find(|p| p.id == "t1_fwd0").unwrap();
    let league_stats = &scorer.league_stats_by_competition["league1"];
    assert_eq!((league_stats.appearances, league_stats.goals), (1, 2));
    assert_eq!(*league_stats, scorer.stats);
}

/// Given a cup tie in which a forward scores twice,
/// When the report is applied,
/// Then his season stats count it: a cup match is played for something.
#[test]
fn a_cup_tie_is_part_of_a_players_season_stats() {
    let stats = scorer_after(FixtureCompetition::Cup);
    assert_eq!((stats.appearances, stats.goals), (1, 2));
}

/// Given a division whose fixture list holds two league matches and a cup tie for team1, in
/// which t1_fwd0 scores 1 league goal and 3 cup goals and t1_fwd1 scores 2 league goals,
/// When the three reports are applied and the division's awards are read,
/// Then its Golden Boot goes to t1_fwd1 with 2: a division award counts the division's own
/// matches, as its Top Scorers list does, not a cup run.
#[test]
fn a_divisions_golden_boot_counts_its_league_goals_alone() {
    let mut game = make_game_with_match();
    let league = game.league.as_mut().unwrap();
    let first = league.fixtures[0].clone();
    league.fixtures.push(Fixture {
        id: "cup1".to_string(),
        competition: FixtureCompetition::Cup,
        ..first.clone()
    });
    league.fixtures.push(Fixture {
        id: "fix2".to_string(),
        ..first
    });
    turn::apply_match_report(
        &mut game,
        0,
        "team1",
        "team2",
        &report_with_scorer(1, 0, "t1_fwd0", Side::Home),
    );
    turn::apply_match_report(
        &mut game,
        1,
        "team1",
        "team2",
        &report_with_scorer(3, 0, "t1_fwd0", Side::Home),
    );
    turn::apply_match_report(
        &mut game,
        2,
        "team1",
        "team2",
        &report_with_scorer(2, 0, "t1_fwd1", Side::Home),
    );

    let division = game.league.clone().unwrap();
    let awards = ofm_core::season_awards::compute_division_season_awards(&game, &division);

    let leader = awards.golden_boot.first().expect("someone scored");
    assert_eq!((leader.player_id.as_str(), leader.value), ("t1_fwd1", 2.0));
}

/// Given a league match in which a midfielder makes two assists,
/// When the report is applied,
/// Then both his season and his league season carry the two: assists are added, not combined.
#[test]
fn a_matchs_assists_are_added_to_a_players_season_and_league_season() {
    let mut game = make_game_with_match();
    let mut player_stats = HashMap::new();
    player_stats.insert(
        "t1_mid0".to_string(),
        PlayerMatchStats {
            minutes_played: 90,
            assists: 2,
            rating: 7.0,
            ..Default::default()
        },
    );
    let report = MatchReport {
        player_stats,
        ..empty_report(1, 0)
    };

    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let assister = game.players.iter().find(|p| p.id == "t1_mid0").unwrap();
    assert_eq!(assister.stats.assists, 2);
    assert_eq!(assister.league_stats_by_competition["league1"].assists, 2);
}

#[test]
fn apply_match_report_gk_clean_sheet() {
    let mut game = make_game_with_match();
    // Home team wins 1-0, and the report credits the home GK with the clean sheet
    let mut player_stats = HashMap::new();
    player_stats.insert(
        "t1_gk".to_string(),
        PlayerMatchStats {
            minutes_played: 90,
            rating: 7.0,
            clean_sheet: true,
            ..Default::default()
        },
    );
    let report = MatchReport {
        home_goals: 1,
        away_goals: 0,
        player_stats,
        ..empty_report(1, 0)
    };
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let gk = game.players.iter().find(|p| p.id == "t1_gk").unwrap();
    assert_eq!(gk.stats.clean_sheets, 1);
}

/// team1 at home, with a second registered keeper, `t1_gk2`, on its books.
fn game_with_two_keepers() -> Game {
    let mut game = make_game_with_match();
    let mut reserve = game
        .players
        .iter()
        .find(|p| p.id == "t1_gk")
        .expect("team1 has a keeper")
        .clone();
    reserve.id = "t1_gk2".to_string();
    game.players.push(reserve);
    game
}

/// A 0-0 in which team1's two keepers played `first` and `second` minutes, and the report's
/// ratings credited the clean sheet to the ones named: it is the report that decides, so the
/// fixture says who earned it.
fn goalless_report(first: (u8, bool), second: (u8, bool)) -> MatchReport {
    let mut player_stats = HashMap::new();
    for (id, (minutes_played, clean_sheet)) in [("t1_gk", first), ("t1_gk2", second)] {
        player_stats.insert(
            id.to_string(),
            PlayerMatchStats {
                minutes_played,
                clean_sheet,
                ..Default::default()
            },
        );
    }
    MatchReport {
        home_goals: 0,
        away_goals: 0,
        player_stats,
        ..empty_report(0, 0)
    }
}

fn clean_sheets_of(game: &Game, id: &str) -> u32 {
    game.players
        .iter()
        .find(|p| p.id == id)
        .unwrap_or_else(|| panic!("{id} is registered"))
        .stats
        .clean_sheets
}

/// Given a 0-0 for team1 in which its keeper played 85 minutes and the reserve keeper came on
/// for the last 8, the report crediting the clean sheet to the keeper,
/// When the report is applied,
/// Then the keeper has the clean sheet and the reserve does not.
#[test]
fn a_keeper_on_for_the_last_minutes_of_a_clean_sheet_is_not_credited_with_it() {
    let mut game = game_with_two_keepers();

    turn::apply_match_report(
        &mut game,
        0,
        "team1",
        "team2",
        &goalless_report((85, true), (8, false)),
    );

    assert_eq!(clean_sheets_of(&game, "t1_gk"), 1);
    assert_eq!(clean_sheets_of(&game, "t1_gk2"), 0);
}

/// Given a 0-0 for team1 whose keeper was sent off after 20 minutes and replaced by the
/// reserve keeper for the other 70, the report crediting the reserve,
/// When the report is applied,
/// Then the reserve has the clean sheet and the keeper sent off does not.
#[test]
fn a_keeper_sent_off_early_in_a_clean_sheet_is_not_credited_with_it() {
    let mut game = game_with_two_keepers();

    turn::apply_match_report(
        &mut game,
        0,
        "team1",
        "team2",
        &goalless_report((20, false), (70, true)),
    );

    assert_eq!(clean_sheets_of(&game, "t1_gk"), 0);
    assert_eq!(clean_sheets_of(&game, "t1_gk2"), 1);
}

/// Given a 0-0 for team1 in which an outfielder went in goal after the keeper was sent off, the
/// report crediting him,
/// When the report is applied,
/// Then he has the clean sheet: the season counts what the report says, whoever stood in goal.
#[test]
fn an_outfielder_who_kept_goal_for_a_clean_sheet_is_credited_with_it() {
    let mut game = make_game_with_match();
    let mut player_stats = HashMap::new();
    player_stats.insert(
        "t1_def0".to_string(),
        PlayerMatchStats {
            minutes_played: 90,
            clean_sheet: true,
            ..Default::default()
        },
    );
    let report = MatchReport {
        home_goals: 0,
        away_goals: 0,
        player_stats,
        ..empty_report(0, 0)
    };

    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    assert_eq!(clean_sheets_of(&game, "t1_def0"), 1);
}

#[test]
fn apply_match_report_gk_no_clean_sheet_on_conceding() {
    let mut game = make_game_with_match();
    let mut player_stats = HashMap::new();
    player_stats.insert(
        "t1_gk".to_string(),
        PlayerMatchStats {
            minutes_played: 90,
            rating: 6.0,
            ..Default::default()
        },
    );
    let report = MatchReport {
        home_goals: 1,
        away_goals: 2,
        player_stats,
        ..empty_report(1, 2)
    };
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let gk = game.players.iter().find(|p| p.id == "t1_gk").unwrap();
    assert_eq!(gk.stats.clean_sheets, 0);
}

#[test]
fn apply_match_report_depletes_stamina() {
    let mut game = make_game_with_match();
    let report = full_squad_report(1, 0);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    // All players on both teams should have reduced condition
    for p in &game.players {
        assert!(
            p.condition < 100,
            "Player {} condition should be depleted after match",
            p.id
        );
    }
}

#[test]
fn apply_match_report_updates_morale() {
    let mut game = make_game_with_match();
    // Set all morale to 70
    for p in &mut game.players {
        p.morale = 70;
    }
    let report = empty_report(3, 0); // Home team big win
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    // Home team players should generally have higher morale, away team lower
    let home_avg: f64 = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some("team1"))
        .map(|p| p.morale as f64)
        .sum::<f64>()
        / 11.0;
    let away_avg: f64 = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some("team2"))
        .map(|p| p.morale as f64)
        .sum::<f64>()
        / 11.0;

    assert!(
        home_avg > away_avg,
        "Winning team morale ({:.1}) should be higher than losing team ({:.1})",
        home_avg,
        away_avg
    );
}

#[test]
fn apply_match_report_updates_team_form() {
    let mut game = make_game_with_match();
    let report = empty_report(2, 1);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let home_team = game.teams.iter().find(|t| t.id == "team1").unwrap();
    let away_team = game.teams.iter().find(|t| t.id == "team2").unwrap();

    assert_eq!(home_team.form, vec!["W"]);
    assert_eq!(away_team.form, vec!["L"]);
}

#[test]
fn apply_match_report_form_draw() {
    let mut game = make_game_with_match();
    let report = empty_report(1, 1);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let home_team = game.teams.iter().find(|t| t.id == "team1").unwrap();
    assert_eq!(home_team.form, vec!["D"]);
}

#[test]
fn apply_match_report_form_caps_at_5() {
    let mut game = make_game_with_match();
    // Pre-fill form with 5 wins
    for team in &mut game.teams {
        team.form = vec![
            "W".to_string(),
            "W".to_string(),
            "W".to_string(),
            "W".to_string(),
            "W".to_string(),
        ];
    }
    let report = empty_report(0, 1); // Home loss
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let home_team = game.teams.iter().find(|t| t.id == "team1").unwrap();
    assert_eq!(home_team.form.len(), 5);
    assert_eq!(home_team.form.last().unwrap(), "L");
}

#[test]
fn apply_match_report_board_satisfaction_increases_on_win() {
    let mut game = make_game_with_match();
    open_stint(&mut game, 1, "mgr1", "team1");
    game.manager.satisfaction = 50;
    let report = empty_report(3, 0);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);
    assert!(
        game.manager.satisfaction > 50,
        "Satisfaction should increase after win"
    );
}

#[test]
fn apply_match_report_board_satisfaction_decreases_on_loss() {
    let mut game = make_game_with_match();
    open_stint(&mut game, 1, "mgr1", "team1");
    game.manager.satisfaction = 50;
    let report = empty_report(0, 3);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);
    assert!(
        game.manager.satisfaction < 50,
        "Satisfaction should decrease after loss"
    );
}

#[test]
fn apply_match_report_fan_approval_changes() {
    let mut game = make_game_with_match();
    game.manager.fan_approval = 50;
    let report = empty_report(5, 0); // Big win for extra bonus
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);
    assert!(
        game.manager.fan_approval > 50,
        "Fan approval should increase after big win"
    );
}

#[test]
fn apply_match_report_fan_approval_decreases_on_big_loss() {
    let mut game = make_game_with_match();
    game.manager.fan_approval = 50;
    let report = empty_report(0, 5); // Big loss for extra penalty
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);
    assert!(
        game.manager.fan_approval < 50,
        "Fan approval should decrease after big loss"
    );
}

#[test]
fn apply_match_report_no_satisfaction_change_for_non_user_team() {
    let mut game = make_game_with_match();
    game.manager.team_id = Some("team3".to_string()); // Different team
    game.manager.satisfaction = 50;
    game.manager.fan_approval = 50;
    let report = empty_report(3, 0);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);
    assert_eq!(game.manager.satisfaction, 50);
    assert_eq!(game.manager.fan_approval, 50);
}

#[test]
fn apply_match_report_running_avg_rating() {
    let mut game = make_game_with_match();

    // First match: player gets 8.0 rating
    let mut ps1 = HashMap::new();
    ps1.insert(
        "t1_mid0".to_string(),
        PlayerMatchStats {
            minutes_played: 90,
            rating: 8.0,
            ..Default::default()
        },
    );
    let report1 = MatchReport {
        player_stats: ps1,
        ..empty_report(1, 0)
    };
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report1);

    let player = game.players.iter().find(|p| p.id == "t1_mid0").unwrap();
    assert!((player.stats.avg_rating - 8.0).abs() < 0.01);

    // Reset fixture for second match
    game.league.as_mut().unwrap().fixtures[0].status = FixtureStatus::Scheduled;
    game.league.as_mut().unwrap().fixtures[0].result = None;

    // Second match: player gets 6.0 rating
    let mut ps2 = HashMap::new();
    ps2.insert(
        "t1_mid0".to_string(),
        PlayerMatchStats {
            minutes_played: 90,
            rating: 6.0,
            ..Default::default()
        },
    );
    let report2 = MatchReport {
        player_stats: ps2,
        ..empty_report(0, 0)
    };
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report2);

    let player = game.players.iter().find(|p| p.id == "t1_mid0").unwrap();
    // Running average of 8.0 and 6.0 = 7.0
    assert!(
        (player.stats.avg_rating - 7.0).abs() < 0.01,
        "Running avg should be 7.0, got {}",
        player.stats.avg_rating
    );
}

#[test]
fn apply_match_report_yellow_and_red_cards() {
    let mut game = make_game_with_match();
    let mut player_stats = HashMap::new();
    player_stats.insert(
        "t1_mid0".to_string(),
        PlayerMatchStats {
            minutes_played: 90,
            yellow_cards: 1,
            red_cards: 0,
            rating: 5.0,
            ..Default::default()
        },
    );
    player_stats.insert(
        "t2_def0".to_string(),
        PlayerMatchStats {
            minutes_played: 90,
            yellow_cards: 0,
            red_cards: 1,
            rating: 3.0,
            ..Default::default()
        },
    );
    let report = MatchReport {
        player_stats,
        ..empty_report(1, 0)
    };
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let mid = game.players.iter().find(|p| p.id == "t1_mid0").unwrap();
    assert_eq!(mid.stats.yellow_cards, 1);

    let def = game.players.iter().find(|p| p.id == "t2_def0").unwrap();
    assert_eq!(def.stats.red_cards, 1);
}

#[test]
fn apply_match_report_individual_morale_boost_from_goals() {
    let mut game = make_game_with_match();
    for p in &mut game.players {
        p.morale = 50;
    }
    let report = report_with_scorer(2, 0, "t1_fwd0", Side::Home);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let scorer = game.players.iter().find(|p| p.id == "t1_fwd0").unwrap();
    // Win boost (3-8) + 2 goals * 3 + high rating bonus (2) = at least 50 + 3 + 6 + 2 = 61
    assert!(
        scorer.morale > 55,
        "Scorer morale should be boosted significantly, got {}",
        scorer.morale
    );
}

#[test]
fn broken_playing_time_promise_reduces_trust_after_match() {
    let mut game = make_game_with_match();
    let promised = game.players.iter_mut().find(|p| p.id == "t1_fwd0").unwrap();
    promised.morale_core.manager_trust = 60;
    promised.morale_core.pending_promise = Some(PlayerPromise {
        kind: PlayerPromiseKind::PlayingTime,
        matches_remaining: 1,
    });

    let report = empty_report(1, 0);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let promised = game.players.iter().find(|p| p.id == "t1_fwd0").unwrap();
    assert!(promised.morale_core.manager_trust < 60);
    assert!(promised.morale_core.pending_promise.is_none());
    assert_eq!(
        promised
            .morale_core
            .unresolved_issue
            .as_ref()
            .map(|issue| &issue.category),
        Some(&PlayerIssueCategory::PlayingTime)
    );
}

#[test]
fn severe_unresolved_issue_blocks_match_and_streak_recovery() {
    let mut game = make_game_with_match();
    for team in &mut game.teams {
        if team.id == "team1" {
            team.form = vec!["W".to_string(), "W".to_string()];
        }
    }

    let player = game.players.iter_mut().find(|p| p.id == "t1_fwd0").unwrap();
    player.morale = 60;
    player.morale_core.unresolved_issue = Some(PlayerIssue {
        category: PlayerIssueCategory::Contract,
        severity: 80,
    });

    let report = report_with_scorer(2, 0, "t1_fwd0", Side::Home);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let player = game.players.iter().find(|p| p.id == "t1_fwd0").unwrap();
    assert!(
        player.morale <= 60,
        "severe unresolved issues should block easy recovery from wins and streaks, got {}",
        player.morale
    );
}

#[test]
fn moderate_unresolved_issue_slows_post_match_recovery() {
    let mut game = make_game_with_match();
    let player = game.players.iter_mut().find(|p| p.id == "t1_fwd0").unwrap();
    player.morale = 50;
    player.morale_core.unresolved_issue = Some(PlayerIssue {
        category: PlayerIssueCategory::Contract,
        severity: 60,
    });

    let report = report_with_scorer(2, 0, "t1_fwd0", Side::Home);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let player = game.players.iter().find(|p| p.id == "t1_fwd0").unwrap();
    assert!(
        player.morale <= 57,
        "moderate unresolved issues should slow post-match recovery, got {}",
        player.morale
    );
}

#[test]
fn apply_match_report_morale_drop_from_red_card() {
    let mut game = make_game_with_match();
    for p in &mut game.players {
        p.morale = 70;
    }
    let mut player_stats = HashMap::new();
    player_stats.insert(
        "t1_mid0".to_string(),
        PlayerMatchStats {
            minutes_played: 90,
            red_cards: 1,
            rating: 4.0,
            ..Default::default()
        },
    );
    let report = MatchReport {
        player_stats,
        ..empty_report(0, 2) // Loss
    };
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let mid = game.players.iter().find(|p| p.id == "t1_mid0").unwrap();
    // Loss (-8 to -2) + red card (-8) + poor rating (-3) = substantial drop
    assert!(
        mid.morale < 65,
        "Red card + loss should significantly drop morale, got {}",
        mid.morale
    );
}

// ---------------------------------------------------------------------------
// Streak morale tests
// ---------------------------------------------------------------------------

#[test]
fn three_win_streak_boosts_team_morale() {
    let mut game = make_game_with_match();
    // Pre-set 2 wins in form, this match will add a 3rd
    for team in &mut game.teams {
        team.form = vec!["W".to_string(), "W".to_string()];
    }
    for p in &mut game.players {
        p.morale = 60;
    }

    let report = empty_report(2, 0); // Home win
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let home_team = game.teams.iter().find(|t| t.id == "team1").unwrap();
    assert_eq!(home_team.form, vec!["W", "W", "W"]);

    // Home team players should have extra morale from streak
    let home_avg: f64 = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some("team1"))
        .map(|p| p.morale as f64)
        .sum::<f64>()
        / 11.0;
    assert!(
        home_avg > 65.0,
        "3-win streak should boost morale significantly, avg={}",
        home_avg
    );
}

#[test]
fn three_loss_streak_drops_team_morale() {
    let mut game = make_game_with_match();
    for team in &mut game.teams {
        team.form = vec!["L".to_string(), "L".to_string()];
    }
    for p in &mut game.players {
        p.morale = 70;
    }

    let report = empty_report(0, 2); // Home loss
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let home_avg: f64 = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some("team1"))
        .map(|p| p.morale as f64)
        .sum::<f64>()
        / 11.0;
    assert!(
        home_avg < 65.0,
        "3-loss streak should drop morale, avg={}",
        home_avg
    );
}

// ---------------------------------------------------------------------------
// generate_matchday_news tests
// ---------------------------------------------------------------------------

#[test]
fn generate_matchday_news_creates_roundup_and_standings() {
    let mut game = make_game_with_match();
    // Complete the fixture first
    let report = empty_report(1, 0);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let today = "2025-06-15";
    game.news.clear();
    turn::generate_matchday_news(&mut game, today);

    let roundup = game.news.iter().any(|n| n.id.starts_with("roundup_"));
    let standings = game.news.iter().any(|n| n.id.starts_with("standings_"));
    assert!(roundup, "Should generate roundup article");
    assert!(standings, "Should generate standings article");
}

#[test]
fn generate_matchday_news_no_duplicates() {
    let mut game = make_game_with_match();
    let report = empty_report(1, 0);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let today = "2025-06-15";
    turn::generate_matchday_news(&mut game, today);
    let count = game.news.len();
    turn::generate_matchday_news(&mut game, today);
    assert_eq!(game.news.len(), count, "Should not duplicate news articles");
}

#[test]
fn generate_matchday_news_no_league_no_crash() {
    let mut game = make_game_with_match();
    game.league = None;
    turn::generate_matchday_news(&mut game, "2025-06-15");
    assert!(game.news.is_empty());
}

#[test]
fn generate_matchday_news_no_completed_fixtures_no_crash() {
    let mut game = make_game_with_match();
    // Fixture is still scheduled (not completed)
    turn::generate_matchday_news(&mut game, "2025-06-15");
    // Should produce no roundup since nothing completed
    let roundup = game.news.iter().any(|n| n.id.starts_with("roundup_"));
    assert!(!roundup);
}

// ---------------------------------------------------------------------------
// Stamina depletion tests
// ---------------------------------------------------------------------------

#[test]
fn stamina_depletion_varies_by_attribute() {
    let mut game = make_game_with_match();
    // Give one player high stamina, another low
    if let Some(p) = game.players.iter_mut().find(|p| p.id == "t1_mid0") {
        p.attributes.stamina = 90;
        p.condition = 100;
    }
    if let Some(p) = game.players.iter_mut().find(|p| p.id == "t1_mid1") {
        p.attributes.stamina = 30;
        p.condition = 100;
    }

    let report = full_squad_report(1, 0);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    let high_stam = game.players.iter().find(|p| p.id == "t1_mid0").unwrap();
    let low_stam = game.players.iter().find(|p| p.id == "t1_mid1").unwrap();
    assert!(
        high_stam.condition > low_stam.condition,
        "High stamina player ({}) should retain more condition than low ({}) ",
        high_stam.condition,
        low_stam.condition
    );
}

// ---------------------------------------------------------------------------
// Injury recovery progression tests
// ---------------------------------------------------------------------------

#[test]
fn process_day_progresses_injury_recovery() {
    let mut game = make_game_with_match();
    // Ensure non-match path by moving fixture date away from today
    game.league.as_mut().unwrap().fixtures[0].date = "2025-06-20".to_string();
    // Detach manager to skip user-specific random/player events
    game.manager.team_id = None;

    let short = game.players.iter_mut().find(|p| p.id == "t1_def0").unwrap();
    short.injury = Some(Injury {
        name: "Hamstring".to_string(),
        days_remaining: 1,
    });
    let long = game.players.iter_mut().find(|p| p.id == "t1_mid0").unwrap();
    long.injury = Some(Injury {
        name: "Ankle".to_string(),
        days_remaining: 3,
    });

    turn::process_day(&mut game);

    let short_after = game.players.iter().find(|p| p.id == "t1_def0").unwrap();
    assert!(
        short_after.injury.is_none(),
        "1-day injury should be cleared after a day"
    );

    let long_after = game.players.iter().find(|p| p.id == "t1_mid0").unwrap();
    assert_eq!(
        long_after.injury.as_ref().map(|inj| inj.days_remaining),
        Some(2),
        "3-day injury should decrement to 2 after a day"
    );
}

#[test]
fn finish_live_match_day_progresses_injury_recovery() {
    let mut game = make_game_with_match();
    // Detach manager to skip user-specific random/player events
    game.manager.team_id = None;

    let recovering = game.players.iter_mut().find(|p| p.id == "t2_def1").unwrap();
    recovering.injury = Some(Injury {
        name: "Knee".to_string(),
        days_remaining: 2,
    });

    turn::finish_live_match_day(&mut game);

    let recovering_after = game.players.iter().find(|p| p.id == "t2_def1").unwrap();
    assert_eq!(
        recovering_after
            .injury
            .as_ref()
            .map(|inj| inj.days_remaining),
        Some(1),
        "2-day injury should decrement to 1 after live match day ends"
    );
}

#[test]
fn injury_with_zero_days_is_cleared() {
    let mut game = make_game_with_match();
    game.league.as_mut().unwrap().fixtures[0].date = "2025-06-20".to_string();
    game.manager.team_id = None;

    // Defensive: even if someone somehow creates an injury with 0 days, it should clear
    let p = game.players.iter_mut().find(|p| p.id == "t1_def1").unwrap();
    p.injury = Some(Injury {
        name: "Bruise".to_string(),
        days_remaining: 0,
    });

    turn::process_day(&mut game);

    let p_after = game.players.iter().find(|p| p.id == "t1_def1").unwrap();
    assert!(
        p_after.injury.is_none(),
        "0-day injury should be cleared after a day"
    );
}

// ---------------------------------------------------------------------------
// Pre-match message tests
// ---------------------------------------------------------------------------

#[test]
fn pre_match_message_generated_3_days_before() {
    let mut game = make_game_with_match();
    // Set fixture 3 days in the future
    let future = (game.clock.current_date + chrono::Duration::days(3))
        .format("%Y-%m-%d")
        .to_string();
    game.league.as_mut().unwrap().fixtures[0].date = future;

    turn::process_day(&mut game);

    let prematch = game.messages.iter().any(|m| m.id.starts_with("prematch_"));
    assert!(prematch, "Should generate pre-match message 3 days before");
}

#[test]
fn pre_match_message_not_duplicated() {
    let mut game = make_game_with_match();
    let future = (game.clock.current_date + chrono::Duration::days(3))
        .format("%Y-%m-%d")
        .to_string();
    game.league.as_mut().unwrap().fixtures[0].date = future.clone();

    turn::process_day(&mut game);
    let count = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("prematch_"))
        .count();

    // Process another day — pre-match should not duplicate
    // Need to keep fixture 3 days ahead of new clock
    let future2 = (game.clock.current_date + chrono::Duration::days(3))
        .format("%Y-%m-%d")
        .to_string();
    game.league.as_mut().unwrap().fixtures[0].date = future2;
    turn::process_day(&mut game);

    let count2 = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("prematch_"))
        .count();
    // Each day creates a message for the fixture 3 days out; if same fixture, no dup
    assert!(count2 >= count);
}

// ---------------------------------------------------------------------------
// Edge cases
// ---------------------------------------------------------------------------

#[test]
fn apply_match_report_satisfaction_clamps() {
    let mut game = make_game_with_match();
    open_stint(&mut game, 1, "mgr1", "team1");
    game.manager.satisfaction = 1;
    let report = empty_report(0, 5); // a home defeat: -2
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);
    assert_eq!(game.manager.satisfaction, 0);

    game.league.as_mut().unwrap().fixtures[0].status = FixtureStatus::Scheduled;
    game.league.as_mut().unwrap().fixtures[0].result = None;
    game.manager.satisfaction = 99;
    let report = empty_report(5, 0); // a home win: +2
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);
    assert_eq!(game.manager.satisfaction, 100);
}

#[test]
fn apply_match_report_morale_clamped_to_10_100() {
    let mut game = make_game_with_match();
    for p in &mut game.players {
        p.morale = 10; // Already at minimum
    }
    let report = empty_report(0, 5); // Big loss
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    for p in &game.players {
        assert!(
            p.morale >= 10,
            "Morale should never go below 10, player {} has {}",
            p.id,
            p.morale
        );
    }
}

#[test]
fn apply_match_report_condition_doesnt_underflow() {
    let mut game = make_game_with_match();
    for p in &mut game.players {
        p.condition = 5; // Very low
    }
    let report = empty_report(1, 0);
    turn::apply_match_report(&mut game, 0, "team1", "team2", &report);

    for p in &game.players {
        // saturating_sub should prevent underflow
        assert!(
            p.condition <= 5,
            "Condition should not underflow for {}",
            p.id
        );
    }
}

#[test]
fn process_day_full_integration() {
    // Full integration: 2 teams, match day, verify everything updates
    let mut game = make_game_with_match();
    turn::process_day(&mut game);

    // Fixture completed
    let fixture = &game.league.as_ref().unwrap().fixtures[0];
    assert_eq!(fixture.status, FixtureStatus::Completed);

    // Standings updated
    let total_played: u32 = game
        .league
        .as_ref()
        .unwrap()
        .standings
        .iter()
        .map(|s| s.played)
        .sum();
    assert_eq!(total_played, 2);

    // Players have stats
    let has_appearances = game.players.iter().any(|p| p.stats.appearances > 0);
    assert!(has_appearances);

    // Condition depleted
    let all_full_condition = game.players.iter().all(|p| p.condition == 100);
    assert!(!all_full_condition);

    // Form updated
    let home_form = &game.teams.iter().find(|t| t.id == "team1").unwrap().form;
    assert_eq!(home_form.len(), 1);

    // News generated
    assert!(!game.news.is_empty());

    // Clock advanced
    assert_eq!(
        game.clock.current_date.format("%Y-%m-%d").to_string(),
        "2025-06-16"
    );

    // Satisfaction/approval may have changed (user team played)
    // Just verify they're in valid range
    assert!(game.manager.satisfaction <= 100);
    assert!(game.manager.fan_approval <= 100);
}

#[test]
fn build_round_summary_collects_results_and_deltas() {
    let mut game = make_round_summary_game();
    game.players.retain(|player| player.id != "bra_fwd0");
    game.players
        .iter_mut()
        .find(|player| player.id == "t1_fwd0")
        .unwrap()
        .stats
        .goals = 5;
    let summary =
        turn::build_round_summary(&game, &round_context(7)).expect("expected round summary");

    assert_eq!(summary.matchday, 7);
    assert!(summary.is_complete);
    assert_eq!(summary.completed_results.len(), 2);

    let chargers = summary
        .standings_delta
        .iter()
        .find(|entry| entry.team_id == "team3")
        .expect("team3 standings delta");
    assert_eq!(chargers.previous_position, 2);
    assert_eq!(chargers.current_position, 1);
    assert_eq!(chargers.points_delta, 3);

    let leaders = summary
        .standings_delta
        .iter()
        .find(|entry| entry.team_id == "team1")
        .expect("team1 standings delta");
    assert_eq!(leaders.previous_position, 1);
    assert_eq!(leaders.current_position, 2);
    assert_eq!(leaders.points_delta, 0);

    let scorer = summary
        .top_scorer_delta
        .iter()
        .find(|entry| entry.player_id == "t3_fwd0")
        .expect("top scorer delta for t3_fwd0");
    assert_eq!(scorer.previous_rank, 2);
    assert_eq!(scorer.current_rank, 1);
    assert_eq!(scorer.previous_goals, 4);
    assert_eq!(scorer.current_goals, 6);
}

/// Given a division whose round has two scorers, a world where a player of another country's
///       league has fourteen season goals, and a division scorer with extra goals in a cup
/// When the round summary is built
/// Then the top scorers are the division's own: the round's two scorers and the division's earlier
///      scorer, and the player of another competition is not among them.
#[test]
fn the_round_summarys_top_scorers_are_the_divisions_own() {
    let game = make_round_summary_game();

    let summary =
        turn::build_round_summary(&game, &round_context(7)).expect("expected round summary");

    let listed: Vec<&str> = summary
        .top_scorer_delta
        .iter()
        .map(|entry| entry.player_id.as_str())
        .collect();
    assert_eq!(listed, ["t3_fwd0", "t1_fwd0", "t2_fwd0"]);
    assert!(!listed.contains(&"bra_fwd0"));
}

/// Given a division scorer with eight season goals, five of them in the division and three in a cup
/// When the round summary is built
/// Then his goals are the five of the division, and so are the goals before the round.
#[test]
fn a_cup_goal_is_not_a_division_scorers_goal() {
    let game = make_round_summary_game();

    let summary =
        turn::build_round_summary(&game, &round_context(7)).expect("expected round summary");

    let scorer = summary
        .top_scorer_delta
        .iter()
        .find(|entry| entry.player_id == "t1_fwd0")
        .expect("t1_fwd0 has division goals");
    assert_eq!((scorer.previous_goals, scorer.current_goals), (5, 5));
}

/// Given the first round of a season in a division where nobody had scored, and a player elsewhere
///       with fourteen goals
/// When the round summary is built
/// Then it lists only the round's scorer, with the division's goals from the round.
#[test]
fn after_the_first_round_only_its_scorers_are_listed() {
    let mut game = make_round_summary_game();
    for player in &mut game.players {
        player.league_stats_by_competition.remove("league1");
    }
    for (id, goals) in [("t2_fwd0", 1), ("t3_fwd0", 2)] {
        let player = game.players.iter_mut().find(|p| p.id == id).unwrap();
        player.league_stats_by_competition.insert(
            "league1".to_string(),
            domain::player::PlayerSeasonStats {
                goals,
                ..Default::default()
            },
        );
    }

    let summary =
        turn::build_round_summary(&game, &round_context(1)).expect("expected round summary");

    let tally: Vec<(&str, u32, u32)> = summary
        .top_scorer_delta
        .iter()
        .map(|entry| {
            (
                entry.player_id.as_str(),
                entry.previous_goals,
                entry.current_goals,
            )
        })
        .collect();
    assert_eq!(tally, [("t3_fwd0", 0, 2), ("t2_fwd0", 0, 1)]);
}

/// Given two division scorers who share a surname but have different first names
/// When the round summary is built
/// Then their displayed names include their first initials.
#[test]
fn round_summary_distinguishes_scorers_with_the_same_surname() {
    let mut game = make_round_summary_game();
    for (id, full_name) in [("t1_fwd0", "Ana Pereira"), ("t3_fwd0", "Bruno Pereira")] {
        let player = game
            .players
            .iter_mut()
            .find(|player| player.id == id)
            .unwrap();
        player.full_name = full_name.to_string();
        player.match_name = "Pereira".to_string();
    }
    let summary = turn::build_round_summary(&game, &round_context(7)).unwrap();
    let names: Vec<&str> = summary
        .top_scorer_delta
        .iter()
        .filter(|entry| entry.player_id == "t1_fwd0" || entry.player_id == "t3_fwd0")
        .map(|entry| entry.player_name.as_str())
        .collect();
    assert_eq!(names, ["B. Pereira", "A. Pereira"]);
}

/// Given two division scorers whose match name is part of a longer full surname
/// When the round summary is built
/// Then their displayed names include their different first initials.
#[test]
fn round_summary_distinguishes_scorers_with_compound_surnames() {
    let mut game = make_round_summary_game();
    for (id, full_name) in [
        ("t1_fwd0", "Iker Casillas Fernández"),
        ("t3_fwd0", "José Casillas López"),
    ] {
        let player = game
            .players
            .iter_mut()
            .find(|player| player.id == id)
            .unwrap();
        player.full_name = full_name.to_string();
        player.match_name = "Casillas".to_string();
    }
    let summary = turn::build_round_summary(&game, &round_context(7)).unwrap();
    let names: Vec<&str> = summary
        .top_scorer_delta
        .iter()
        .filter(|entry| entry.player_id == "t1_fwd0" || entry.player_id == "t3_fwd0")
        .map(|entry| entry.player_name.as_str())
        .collect();
    assert_eq!(names, ["J. Casillas", "I. Casillas"]);
}

/// Given a division scorer whose match name already includes his initial
/// When the round summary is built
/// Then the existing match name is displayed without a second initial.
#[test]
fn round_summary_keeps_a_scorers_existing_initial() {
    let mut game = make_round_summary_game();
    let player = game
        .players
        .iter_mut()
        .find(|player| player.id == "t1_fwd0")
        .unwrap();
    player.full_name = "John Doe".to_string();
    player.match_name = "J. Doe".to_string();

    let summary = turn::build_round_summary(&game, &round_context(7)).unwrap();
    let scorer = summary
        .top_scorer_delta
        .iter()
        .find(|entry| entry.player_id == "t1_fwd0")
        .unwrap();
    assert_eq!(scorer.player_name, "J. Doe");
}

/// Given a division scorer whose match name starts with an initial without a space
/// When the round summary is built
/// Then the existing match name is displayed without a second initial.
#[test]
fn round_summary_keeps_an_initial_without_a_space() {
    let mut game = make_round_summary_game();
    let player = game
        .players
        .iter_mut()
        .find(|player| player.id == "t1_fwd0")
        .unwrap();
    player.full_name = "John Doe".to_string();
    player.match_name = "J.Doe".to_string();

    let summary = turn::build_round_summary(&game, &round_context(7)).unwrap();
    let scorer = summary
        .top_scorer_delta
        .iter()
        .find(|entry| entry.player_id == "t1_fwd0")
        .unwrap();
    assert_eq!(scorer.player_name, "J.Doe");
}

/// Given a division scorer with a multiword surname as his match name
/// When the round summary is built
/// Then his first initial distinguishes the surname.
#[test]
fn round_summary_adds_an_initial_to_a_multiword_surname() {
    let mut game = make_round_summary_game();
    let player = game
        .players
        .iter_mut()
        .find(|player| player.id == "t1_fwd0")
        .unwrap();
    player.full_name = "Alfredo Di Stefano".to_string();
    player.match_name = "Di Stefano".to_string();
    let summary = turn::build_round_summary(&game, &round_context(7)).unwrap();
    let scorer = summary
        .top_scorer_delta
        .iter()
        .find(|entry| entry.player_id == "t1_fwd0")
        .unwrap();
    assert_eq!(scorer.player_name, "A. Di Stefano");
}

/// Given a division scorer whose match name already includes his full first name
/// When the round summary is built
/// Then the full match name is preserved.
#[test]
fn round_summary_keeps_a_scorers_full_first_name() {
    let mut game = make_round_summary_game();
    let player = game
        .players
        .iter_mut()
        .find(|player| player.id == "t1_fwd0")
        .unwrap();
    player.full_name = "John Doe".to_string();
    player.match_name = "John Doe".to_string();
    let summary = turn::build_round_summary(&game, &round_context(7)).unwrap();
    let scorer = summary
        .top_scorer_delta
        .iter()
        .find(|entry| entry.player_id == "t1_fwd0")
        .unwrap();
    assert_eq!(scorer.player_name, "John Doe");
}

#[test]
fn build_round_summary_picks_biggest_overall_gap_upset() {
    let game = make_round_summary_game();
    let summary =
        turn::build_round_summary(&game, &round_context(7)).expect("expected round summary");

    let upset = summary.notable_upset.expect("expected notable upset");
    assert_eq!(upset.fixture_id, "fix1");
    assert_eq!(upset.underdog_team_id, "team2");
    assert_eq!(upset.favorite_team_id, "team1");
    assert!(upset.strength_gap > 0.0);
}

/// Given the round where Leaders FC (rated 90) lost 0-1 to Underdogs FC (rated 50), with every
///       Leaders FC player exhausted (condition 20) after the match
/// When the round summary is built
/// Then the result is still the upset of the round, Leaders FC the favourite: who was stronger is
///      a judgement of the squads (Club OVR), and tired legs do not make the better squad the
///      underdog
#[test]
fn a_tired_favourite_beaten_by_a_weaker_squad_is_still_an_upset() {
    let mut game = make_round_summary_game();
    for player in game
        .players
        .iter_mut()
        .filter(|player| player.team_id.as_deref() == Some("team1"))
    {
        player.condition = 20;
    }

    let summary =
        turn::build_round_summary(&game, &round_context(7)).expect("expected round summary");

    let upset = summary
        .notable_upset
        .expect("the tired favourite's defeat is an upset");
    assert_eq!(upset.fixture_id, "fix1");
    assert_eq!(upset.favorite_team_id, "team1");
}

#[test]
fn build_round_summary_detects_a_penalty_decided_upset() {
    let mut game = make_round_summary_game();
    {
        let league = game.league.as_mut().unwrap();
        // Favourite team1 (90) drew the underdog team2 (50) 1-1 and lost the
        // shootout — a penalty-decided giant-killing that must still register.
        league.fixtures[0].result = Some(domain::league::MatchResult {
            home_goals: 1,
            away_goals: 1,
            home_scorers: vec![],
            away_scorers: vec![],
            report: None,
            home_penalties: Some(3),
            away_penalties: Some(5),
            expected_points: None,
            unplayed: None,
        });
        // The other match is an ordinary draw, so the shootout is the only upset.
        league.fixtures[1].result = Some(domain::league::MatchResult {
            home_goals: 1,
            away_goals: 1,
            home_scorers: vec![],
            away_scorers: vec![],
            report: None,
            home_penalties: None,
            away_penalties: None,
            expected_points: None,
            unplayed: None,
        });
    }

    let summary =
        turn::build_round_summary(&game, &round_context(7)).expect("expected round summary");
    let upset = summary
        .notable_upset
        .expect("a penalty-decided upset is reported");
    assert_eq!(upset.fixture_id, "fix1");
    assert_eq!(upset.underdog_team_id, "team2");
    assert_eq!(upset.favorite_team_id, "team1");
}

#[test]
fn build_round_summary_handles_incomplete_rounds() {
    let mut game = make_round_summary_game();
    let league = game.league.as_mut().unwrap();
    league.fixtures[1].status = FixtureStatus::Scheduled;
    league.fixtures[1].result = None;

    let summary = turn::build_round_summary(&game, &round_context(7))
        .expect("expected partial round summary");

    assert!(!summary.is_complete);
    assert_eq!(summary.completed_results.len(), 1);
    assert_eq!(summary.pending_fixture_count, 1);
}

#[test]
fn build_round_summary_returns_none_when_round_has_no_completed_matches() {
    let mut game = make_round_summary_game();
    let league = game.league.as_mut().unwrap();
    league.fixtures.iter_mut().for_each(|fixture| {
        fixture.status = FixtureStatus::Scheduled;
        fixture.result = None;
    });

    let summary = turn::build_round_summary(&game, &round_context(7));

    assert!(summary.is_none());
}

#[test]
fn build_round_summary_ignores_non_competitive_matchday_zero_fixtures() {
    let mut game = make_round_summary_game();
    let league = game.league.as_mut().unwrap();

    league.fixtures.iter_mut().for_each(|fixture| {
        fixture.matchday = 0;
        fixture.competition = FixtureCompetition::Friendly;
    });

    let summary = turn::build_round_summary(&game, &round_context(0));

    assert!(summary.is_none());
}

/// No generator may date a message ahead of the clock.
///
/// The news feed hides future-dated articles because some are deliberately
/// dated at the event they announce — the World Cup kickoff is created months
/// early. The inbox has no such producer and should not gain one: a message
/// dated at a fixture or a deadline would sit unread, and count against the
/// badge, from the day it was written until the day it refers to. The display
/// guard in `slices::inbox::message_is_visible` catches that if it ever
/// happens; this catches it at the source, which is where it should be fixed.
#[test]
fn no_generator_dates_a_message_ahead_of_the_clock() {
    let mut game = make_game_with_match();

    for _ in 0..90 {
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        turn::process_day(&mut game);
        let ahead: Vec<&str> = game
            .messages
            .iter()
            .filter(|message| message.date.get(..10).unwrap_or(&message.date) > today.as_str())
            .map(|message| message.id.as_str())
            .collect();
        assert!(
            ahead.is_empty(),
            "messages dated after {today}: {ahead:?}. An inbox message must be dated \
             when it is sent, not at the event it is about."
        );
    }
}

fn read_mail_from(id: &str, date: &str) -> domain::message::InboxMessage {
    let mut message = domain::message::InboxMessage::new(
        id.into(),
        "Subject".into(),
        "Body".into(),
        "Board".into(),
        date.into(),
    );
    message.read = true;
    message
}

/// Given read mail from long ago
/// When the day processed is the 1st of the month
/// Then it leaves the live inbox for the archive.
#[test]
fn the_first_of_the_month_archives_old_read_mail() {
    let mut game = make_game_without_match_today();
    game.clock.current_date = Utc.with_ymd_and_hms(2025, 7, 1, 12, 0, 0).unwrap();
    game.messages.push(read_mail_from("ancient", "2024-01-01"));

    turn::process_day(&mut game);

    assert!(game.messages.iter().all(|m| m.id != "ancient"));
    assert!(game.archived_messages.iter().any(|m| m.id == "ancient"));
}

/// Given the same old read mail
/// When the day processed is not the 1st
/// Then the live inbox is left alone.
#[test]
fn another_day_of_the_month_leaves_old_mail_in_the_inbox() {
    let mut game = make_game_without_match_today();
    game.clock.current_date = Utc.with_ymd_and_hms(2025, 7, 2, 12, 0, 0).unwrap();
    game.messages.push(read_mail_from("ancient", "2024-01-01"));

    turn::process_day(&mut game);

    assert!(game.messages.iter().any(|m| m.id == "ancient"));
    assert!(game.archived_messages.is_empty());
}
