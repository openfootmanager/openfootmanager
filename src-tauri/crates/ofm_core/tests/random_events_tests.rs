#[path = "random_events_tests/injuries.rs"]
mod injuries;
#[path = "random_events_tests/rates.rs"]
mod rates;
#[path = "random_events_tests/targets.rs"]
mod targets;

use chrono::{TimeZone, Utc};
use domain::league::{
    CompetitionType, Fixture, FixtureCompetition, FixtureStatus, League, MatchResult, StandingEntry,
};
use domain::manager::Manager;
use domain::message::{
    ActionOption, ActionType, InboxMessage, MessageAction, MessageCategory, MessageContext,
    MessagePriority,
};
use domain::player::{Player, PlayerAttributes, Position};
use domain::team::{SponsorshipBonusCriterion, Team};
use ofm_core::clock::GameClock;
use ofm_core::game::Game;
use ofm_core::random_events::{apply_event_response, check_random_events, rival_interest_weight};
use ofm_core::training::roll_training_injuries;
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Test helpers
// ---------------------------------------------------------------------------

fn default_attrs() -> PlayerAttributes {
    PlayerAttributes {
        pace: 60,
        stamina: 60,
        strength: 60,
        agility: 60,
        passing: 60,
        shooting: 60,
        tackling: 60,
        dribbling: 60,
        defending: 60,
        positioning: 60,
        vision: 60,
        decisions: 60,
        composure: 60,
        aggression: 60,
        teamwork: 60,
        leadership: 60,
        handling: 30,
        reflexes: 30,
        aerial: 60,
    }
}

fn make_player(id: &str, name: &str, team_id: &str) -> Player {
    let mut p = Player::new(
        id.to_string(),
        name.to_string(),
        name.to_string(),
        "1995-01-01".to_string(),
        "England".to_string(),
        Position::Midfielder,
        default_attrs(),
    );
    p.team_id = Some(team_id.to_string());
    p.morale = 70;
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

fn make_game() -> Game {
    let clock = GameClock::new(Utc.with_ymd_and_hms(2025, 6, 15, 12, 0, 0).unwrap());
    let mut manager = Manager::new(
        "mgr1".to_string(),
        "Test".to_string(),
        "Manager".to_string(),
        "1980-01-01".to_string(),
        "England".to_string(),
    );
    manager.hire("team1".to_string());

    let team = make_team("team1", "Test FC");
    let players: Vec<Player> = (0..11)
        .map(|i| make_player(&format!("p{}", i), &format!("Player {}", i), "team1"))
        .collect();

    Game::new(clock, manager, vec![team], players, vec![], vec![])
}

fn make_game_with_league() -> Game {
    let mut game = make_game();
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    game.league = Some(League {
        id: "league1".to_string(),
        name: "Test League".to_string(),
        season: 1,
        fixtures: vec![Fixture {
            id: "fix1".to_string(),
            matchday: 1,
            date: today,
            home_team_id: "team1".to_string(),
            away_team_id: "team2".to_string(),
            competition: FixtureCompetition::League,
            status: FixtureStatus::Scheduled,
            result: None,
            ..Default::default()
        }],
        standings: vec![StandingEntry::new("team1".to_string())],
        transfer_log: vec![],
        transfer_rumours: vec![],
        ..Default::default()
    });
    game
}

/// The game's date `days` from now, as fixtures store it.
fn date_in(game: &Game, days: i64) -> String {
    (game.clock.current_date.date_naive() + chrono::Duration::days(days))
        .format("%Y-%m-%d")
        .to_string()
}

/// A league holding these fixtures and nothing else.
fn league_of(fixtures: Vec<Fixture>) -> League {
    League {
        id: "league1".to_string(),
        name: "Test League".to_string(),
        season: 1,
        fixtures,
        ..Default::default()
    }
}

fn fixture(id: &str, date: String, home: &str, away: &str, status: FixtureStatus) -> Fixture {
    Fixture {
        id: id.to_string(),
        matchday: 1,
        date,
        home_team_id: home.to_string(),
        away_team_id: away.to_string(),
        competition: FixtureCompetition::League,
        status,
        ..Default::default()
    }
}

/// The user's next match, three days from the game's current date.
fn a_match_in_three_days(game: &mut Game) {
    let date = date_in(game, 3);
    game.league = Some(league_of(vec![fixture(
        "next",
        date,
        "team1",
        "team2",
        FixtureStatus::Scheduled,
    )]));
}

fn assert_choose_option_keys(message: &InboxMessage) {
    for action in &message.actions {
        if let ActionType::ChooseOption { options } = &action.action_type {
            assert!(
                options.iter().all(|option| option.label_key.is_some()),
                "all choose-option labels should have i18n keys"
            );
            assert!(
                options
                    .iter()
                    .all(|option| option.description_key.is_some()),
                "all choose-option descriptions should have i18n keys"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// check_random_events tests
// ---------------------------------------------------------------------------

#[test]
fn check_random_events_no_crash_basic() {
    let mut game = make_game();
    check_random_events(&mut game);
    // Should not crash; messages may or may not be generated due to randomness
}

#[test]
fn check_random_events_no_team_id_is_noop() {
    let mut game = make_game();
    game.manager.team_id = None;
    let msg_count_before = game.messages.len();
    check_random_events(&mut game);
    assert_eq!(game.messages.len(), msg_count_before);
}

#[test]
fn check_random_events_empty_players_no_crash() {
    let mut game = make_game();
    game.players.clear();
    check_random_events(&mut game);
}

#[test]
fn check_random_events_no_league_no_crash() {
    let mut game = make_game();
    game.league = None;
    check_random_events(&mut game);
}

#[test]
fn check_random_events_with_league_no_crash() {
    let mut game = make_game_with_league();
    check_random_events(&mut game);
}

#[test]
fn check_random_events_does_not_duplicate_messages() {
    let mut game = make_game();
    // Run multiple times on the same day
    for _ in 0..20 {
        check_random_events(&mut game);
    }
    // Message IDs should be unique
    let ids: Vec<String> = game.messages.iter().map(|m| m.id.clone()).collect();
    let unique: std::collections::HashSet<String> = ids.iter().cloned().collect();
    assert_eq!(ids.len(), unique.len(), "No duplicate message IDs");
}

#[test]
fn check_random_events_generates_messages_over_many_days() {
    let mut game = make_game();
    // Run for many simulated days to exercise all event branches
    for _ in 0..500 {
        check_random_events(&mut game);
        game.clock.advance_days(1);
    }
    assert!(
        !game.messages.is_empty(),
        "Over 500 days, at least some messages should be generated"
    );
}

#[test]
fn check_random_events_sponsor_offer_has_correct_structure() {
    let mut game = make_game();
    // Run many days to get a sponsor message
    for _ in 0..2000 {
        check_random_events(&mut game);
        game.clock.advance_days(1);
    }
    let sponsor_msgs: Vec<&InboxMessage> = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("sponsor_"))
        .collect();
    if !sponsor_msgs.is_empty() {
        let msg = sponsor_msgs[0];
        assert_eq!(msg.category, MessageCategory::Finance);
        assert_eq!(msg.priority, MessagePriority::Normal);
        assert!(!msg.actions.is_empty());
        assert!(msg.i18n_params.contains_key("amount"));
        assert_choose_option_keys(msg);
    }
}

#[test]
fn a_training_injury_reported_in_the_inbox_is_applied_to_the_player() {
    let mut game = make_game();
    // Remove the league so no match-day exclusion applies
    game.league = None;
    // Run many days
    for _ in 0..2000 {
        roll_training_injuries(&mut game);
        game.clock.advance_days(1);
    }
    let injury_msgs: Vec<&InboxMessage> = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("training_injury_"))
        .collect();
    if !injury_msgs.is_empty() {
        // At least one player should have an injury
        let injured = game.players.iter().any(|p| p.injury.is_some());
        assert!(
            injured,
            "A training injury event should apply the injury to the player"
        );
    }
}

/// Given a squad training for four thousand days, each injured player healed once his injury is
///      read
/// When the day's training injuries roll
/// Then a knee bruise or a minor strain lasts 1-2 days, as after a match, and a moderate injury (an
///      ankle sprain, a hamstring tear) turns up: the injuries come from the shared match bands,
///      not training's old flat 3-14 days over five names
#[test]
fn training_injuries_come_from_the_shared_injury_bands() {
    let mut game = make_game();
    game.league = None;
    let mut moderate = 0;
    let mut slight = 0;
    for _ in 0..4000 {
        roll_training_injuries(&mut game);
        for player in &mut game.players {
            let Some(injury) = player.injury.take() else {
                continue;
            };
            match injury.name.as_str() {
                "common.injuries.kneeBruise" | "common.injuries.minorMuscleStrain" => {
                    slight += 1;
                    assert!(
                        (1..=2).contains(&injury.days_remaining),
                        "{} for {} days",
                        injury.name,
                        injury.days_remaining
                    );
                }
                "common.injuries.ankleLigamentSprain" | "common.injuries.hamstringTear" => {
                    moderate += 1;
                }
                _ => {}
            }
        }
        game.clock.advance_days(1);
    }
    assert!(slight > 0, "no slight training injury in 4000 days");
    assert!(moderate > 0, "no moderate training injury in 4000 days");
}

#[test]
fn check_random_events_media_story_affects_morale() {
    let mut game = make_game();
    // Set all players to morale 70
    for p in &mut game.players {
        p.morale = 70;
    }
    for _ in 0..2000 {
        check_random_events(&mut game);
        game.clock.advance_days(1);
    }
    let media_msgs: Vec<&InboxMessage> = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("media_"))
        .collect();
    if !media_msgs.is_empty() {
        // At least one player's morale should have changed
        let morale_changed = game.players.iter().any(|p| p.morale != 70);
        assert!(morale_changed, "Media stories should affect player morale");
    }
}

#[test]
fn check_random_events_board_confidence_triggers_on_losses() {
    let mut game = make_game();
    let _today = game.clock.current_date.format("%Y-%m-%d").to_string();
    // Set up 3 consecutive losses
    game.league = Some(League {
        id: "league1".to_string(),
        name: "Test League".to_string(),
        season: 1,
        fixtures: vec![
            Fixture {
                id: "f1".to_string(),
                matchday: 1,
                date: "2025-06-01".to_string(),
                home_team_id: "team1".to_string(),
                away_team_id: "opp1".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 0,
                    away_goals: 2,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                    unplayed: None,
                }),
                ..Default::default()
            },
            Fixture {
                id: "f2".to_string(),
                matchday: 2,
                date: "2025-06-05".to_string(),
                home_team_id: "opp2".to_string(),
                away_team_id: "team1".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 3,
                    away_goals: 1,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                    unplayed: None,
                }),
                ..Default::default()
            },
            Fixture {
                id: "f3".to_string(),
                matchday: 3,
                date: "2025-06-10".to_string(),
                home_team_id: "team1".to_string(),
                away_team_id: "opp3".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 0,
                    away_goals: 1,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                    unplayed: None,
                }),
                ..Default::default()
            },
        ],
        standings: vec![],
        transfer_log: vec![],
        transfer_rumours: vec![],
        ..Default::default()
    });

    check_random_events(&mut game);

    let board_msgs: Vec<&InboxMessage> = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("board_confidence_"))
        .collect();
    assert_eq!(
        board_msgs.len(),
        1,
        "Board confidence message should trigger after 3 losses"
    );
    // Use the most recent lost match as the msg id
    assert_eq!(board_msgs[0].id, "board_confidence_2025-06-10");
    // Date of the message should still be game date
    assert_eq!(board_msgs[0].date, _today);
    assert_eq!(board_msgs[0].category, MessageCategory::BoardDirective);
    assert_eq!(board_msgs[0].priority, MessagePriority::Urgent);
    assert_choose_option_keys(board_msgs[0]);
}

fn lost(
    id: &str,
    matchday: u32,
    date: &str,
    home: &str,
    away: &str,
    home_goals: u8,
    away_goals: u8,
) -> Fixture {
    Fixture {
        id: id.to_string(),
        matchday,
        date: date.to_string(),
        home_team_id: home.to_string(),
        away_team_id: away.to_string(),
        competition: FixtureCompetition::League,
        status: FixtureStatus::Completed,
        result: Some(MatchResult {
            home_goals,
            away_goals,
            home_scorers: vec![],
            away_scorers: vec![],
            report: None,
            home_penalties: None,
            away_penalties: None,
            expected_points: None,
            unplayed: None,
        }),
        ..Default::default()
    }
}

/// Given three consecutive league losses in competitions, and a cup with no results in the mirror
/// When daily random events run
/// Then the board sends its confidence warning: three losses are not lost because the slot holds a cup
#[test]
fn board_confidence_counts_losses_in_competitions_when_the_mirror_is_a_cup() {
    let mut game = make_game();
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    let mut league = League::new(
        "league1".to_string(),
        "Test League".to_string(),
        1,
        &["team1".to_string(), "opp1".to_string()],
    );
    league.fixtures = vec![
        lost("f1", 1, "2025-06-01", "team1", "opp1", 0, 2),
        lost("f2", 2, "2025-06-05", "opp2", "team1", 3, 1),
        lost("f3", 3, "2025-06-10", "team1", "opp3", 0, 1),
    ];
    game.competitions = vec![league];
    let mut cup = League::new(
        "cup1".to_string(),
        "Cup".to_string(),
        1,
        &["team1".to_string(), "opp1".to_string()],
    );
    cup.kind = CompetitionType::Cup;
    cup.standings.clear();
    game.league = Some(cup);

    check_random_events(&mut game);

    let board_msgs: Vec<&InboxMessage> = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("board_confidence_"))
        .collect();
    assert_eq!(board_msgs.len(), 1);
    assert_eq!(board_msgs[0].id, "board_confidence_2025-06-10");
    assert_eq!(board_msgs[0].date, today);
}

#[test]
fn check_random_events_board_confidence_no_trigger_without_losses() {
    let mut game = make_game();
    // Set up 3 wins
    game.league = Some(League {
        id: "league1".to_string(),
        name: "Test League".to_string(),
        season: 1,
        fixtures: vec![
            Fixture {
                id: "f1".to_string(),
                matchday: 1,
                date: "2025-06-01".to_string(),
                home_team_id: "team1".to_string(),
                away_team_id: "opp1".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 3,
                    away_goals: 0,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                    unplayed: None,
                }),
                ..Default::default()
            },
            Fixture {
                id: "f2".to_string(),
                matchday: 2,
                date: "2025-06-05".to_string(),
                home_team_id: "team1".to_string(),
                away_team_id: "opp2".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 2,
                    away_goals: 1,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                    unplayed: None,
                }),
                ..Default::default()
            },
            Fixture {
                id: "f3".to_string(),
                matchday: 3,
                date: "2025-06-10".to_string(),
                home_team_id: "team1".to_string(),
                away_team_id: "opp3".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 1,
                    away_goals: 0,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                    unplayed: None,
                }),
                ..Default::default()
            },
        ],
        standings: vec![],
        transfer_log: vec![],
        transfer_rumours: vec![],
        ..Default::default()
    });

    check_random_events(&mut game);
    let board_msgs = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("board_confidence_"))
        .count();
    assert_eq!(
        board_msgs, 0,
        "Board confidence should not trigger with wins"
    );
}

#[test]
fn check_random_events_international_callup_with_upcoming_match() {
    let mut game = make_game();
    // Set up a match 3 days from now
    let future_date = (game.clock.current_date + chrono::Duration::days(3))
        .format("%Y-%m-%d")
        .to_string();
    game.league = Some(League {
        id: "league1".to_string(),
        name: "Test League".to_string(),
        season: 1,
        fixtures: vec![Fixture {
            id: "fix1".to_string(),
            matchday: 1,
            date: future_date,
            home_team_id: "team1".to_string(),
            away_team_id: "opp1".to_string(),
            competition: FixtureCompetition::League,
            status: FixtureStatus::Scheduled,
            result: None,
            ..Default::default()
        }],
        standings: vec![],
        transfer_log: vec![],
        transfer_rumours: vec![],
        ..Default::default()
    });

    // Run many times to trigger the 2% chance
    for _ in 0..2000 {
        // Only uninjured players can be called up, and nothing here ever heals the training
        // injuries the same call hands out. Left alone, the 11-man squad is sometimes all
        // injured before the first call-up, and the test fails for a reason it isn't testing.
        for player in &mut game.players {
            player.injury = None;
        }
        check_random_events(&mut game);
        game.clock.advance_days(1);
        // Reset league fixture to always be upcoming
        if let Some(league) = &mut game.league {
            let future = (game.clock.current_date + chrono::Duration::days(3))
                .format("%Y-%m-%d")
                .to_string();
            league.fixtures[0].date = future;
        }
    }
    let callup_msgs = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("intl_callup_"))
        .count();
    assert!(
        callup_msgs > 0,
        "Should generate international call-up messages over many days"
    );
}

#[test]
fn check_random_events_mood_report_structure() {
    let mut game = make_game();
    for _ in 0..200 {
        check_random_events(&mut game);
        game.clock.advance_days(1);
    }
    let mood_msgs: Vec<&InboxMessage> = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("mood_report_"))
        .collect();
    if !mood_msgs.is_empty() {
        let msg = mood_msgs[0];
        assert_eq!(msg.category, MessageCategory::PlayerMorale);
        assert!(msg.i18n_params.contains_key("mood"));
        assert!(msg.i18n_params.contains_key("avgMorale"));
        assert!(msg.i18n_params.contains_key("highCount"));
        assert!(msg.i18n_params.contains_key("lowCount"));
        assert!(msg.i18n_params.contains_key("total"));
    }
}

#[test]
fn check_random_events_fan_petition_structure() {
    let mut game = make_game();
    for _ in 0..2000 {
        check_random_events(&mut game);
        game.clock.advance_days(1);
    }
    let fan_msgs: Vec<&InboxMessage> = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("fan_petition_"))
        .collect();
    if !fan_msgs.is_empty() {
        let msg = fan_msgs[0];
        assert_eq!(msg.category, MessageCategory::Media);
        assert!(!msg.actions.is_empty());
        assert_choose_option_keys(msg);
    }
}

#[test]
fn check_random_events_rival_interest_structure() {
    let mut game = make_game();
    for _ in 0..2000 {
        check_random_events(&mut game);
        game.clock.advance_days(1);
    }
    let rival_msgs: Vec<&InboxMessage> = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("rival_interest_"))
        .collect();
    if !rival_msgs.is_empty() {
        let msg = rival_msgs[0];
        assert_eq!(msg.category, MessageCategory::Transfer);
        assert!(msg.context.player_id.is_some());
        assert_choose_option_keys(msg);
    }
}

#[test]
fn expiring_contract_players_draw_more_rival_interest() {
    let current_date = Utc
        .with_ymd_and_hms(2025, 6, 15, 12, 0, 0)
        .unwrap()
        .date_naive();

    let mut expiring_player = make_player("expiring", "Expiring Star", "team1");
    expiring_player.stage_contract_end(Some("2025-08-01".to_string()));

    let mut secure_player = make_player("secure", "Secure Squad", "team1");
    secure_player.stage_contract_end(Some("2028-06-30".to_string()));

    let expiring_weight = rival_interest_weight(&expiring_player, current_date);
    let secure_weight = rival_interest_weight(&secure_player, current_date);

    assert!(
        expiring_weight > secure_weight,
        "Players with expiring deals should attract more rival interest"
    );
}

#[test]
fn check_random_events_community_event_structure() {
    let mut game = make_game();
    for _ in 0..2000 {
        check_random_events(&mut game);
        game.clock.advance_days(1);
    }
    let comm_msgs: Vec<&InboxMessage> = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("community_"))
        .collect();
    if !comm_msgs.is_empty() {
        let msg = comm_msgs[0];
        assert_eq!(msg.category, MessageCategory::System);
        assert_eq!(msg.priority, MessagePriority::Low);
    }
}

// ---------------------------------------------------------------------------
// InjuryNews article tests
// ---------------------------------------------------------------------------

#[test]
fn injury_news_article_created_for_notable_player() {
    let mut game = make_game();
    // Make one user-team player notable and the only eligible training target.
    game.players[0].market_value = 1_000_000;
    game.players[0].fitness = 1;
    for player in game.players.iter_mut().skip(1) {
        player.team_id = Some("other-team".to_string());
    }
    game.league = None;
    // Run many days to trigger training injuries
    for _ in 0..2000 {
        roll_training_injuries(&mut game);
        // Clear injury messages so the same player can be injured again next day
        game.messages
            .retain(|m| !m.id.starts_with("training_injury_"));
        // Clear the actual injury so the player is eligible again
        for p in &mut game.players {
            p.injury = None;
        }
        game.clock.advance_days(1);
    }
    let injury_news: Vec<_> = game
        .news
        .iter()
        .filter(|a| a.id.starts_with("injury_news_"))
        .collect();
    assert!(
        !injury_news.is_empty(),
        "A notable player (market_value = 1_000_000, above the 500K threshold) should generate InjuryNews articles"
    );
}

// ---------------------------------------------------------------------------
// apply_event_response tests
// ---------------------------------------------------------------------------

fn sponsor_message(amount: u64) -> InboxMessage {
    let mut params = HashMap::new();
    params.insert("amount".to_string(), amount.to_string());
    params.insert("sponsor".to_string(), "Test Sponsor".to_string());
    InboxMessage {
        id: "sponsor_2025-06-15".to_string(),
        subject: "Sponsorship Offer".to_string(),
        body: "Test sponsor offer".to_string(),
        sender: "Commercial Director".to_string(),
        sender_role: "Commercial Director".to_string(),
        date: "2025-06-15".to_string(),
        read: false,
        category: MessageCategory::Finance,
        priority: MessagePriority::Normal,
        actions: vec![MessageAction {
            id: "respond".to_string(),
            label: "Respond".to_string(),
            action_type: ActionType::ChooseOption {
                options: vec![
                    ActionOption {
                        id: "accept".to_string(),
                        label: "Accept".to_string(),
                        description: "Accept the deal".to_string(),
                        label_key: None,
                        description_key: None,
                    },
                    ActionOption {
                        id: "decline".to_string(),
                        label: "Decline".to_string(),
                        description: "Decline the offer".to_string(),
                        label_key: None,
                        description_key: None,
                    },
                ],
            },
            resolved: false,
            label_key: None,
        }],
        context: MessageContext::default(),
        subject_key: None,
        body_key: None,
        sender_key: None,
        sender_role_key: None,
        i18n_params: params,
    }
}

#[test]
fn apply_sponsor_accept_adds_finance() {
    let mut game = make_game();
    let initial_finance = game.teams[0].finance;
    game.messages.push(sponsor_message(100_000));

    let result = apply_event_response(&mut game, "sponsor_2025-06-15", "respond", "accept");

    assert!(result.is_some());
    let effect = result.unwrap();
    assert_eq!(effect.i18n_key, "be.msg.sponsor.effects.accepted");
    assert_eq!(
        effect.i18n_params.get("amount"),
        Some(&"100000".to_string())
    );
    assert_eq!(game.teams[0].finance, initial_finance);
    assert_eq!(game.teams[0].season_income, 0);
    let sponsorship = game.teams[0]
        .sponsorship
        .as_ref()
        .expect("accepted sponsor should create active sponsorship state");
    assert_eq!(sponsorship.base_value, 100_000);
    assert_eq!(sponsorship.remaining_weeks, 12);
    assert_eq!(sponsorship.sponsor_name, "Test Sponsor");
    assert!(matches!(
        sponsorship.bonus_criteria.as_slice(),
        [SponsorshipBonusCriterion::UnbeatenRun { .. }]
    ));
    // Actions should be resolved
    let msg = game
        .messages
        .iter()
        .find(|m| m.id == "sponsor_2025-06-15")
        .unwrap();
    assert!(msg.actions.iter().all(|a| a.resolved));
}

#[test]
fn apply_sponsor_decline_no_finance_change() {
    let mut game = make_game();
    let initial_finance = game.teams[0].finance;
    game.messages.push(sponsor_message(100_000));

    let result = apply_event_response(&mut game, "sponsor_2025-06-15", "respond", "decline");

    assert!(result.is_some());
    assert_eq!(result.unwrap().i18n_key, "be.msg.sponsor.effects.declined");
    assert_eq!(game.teams[0].finance, initial_finance);
    assert!(game.teams[0].sponsorship.is_none());
    let msg = game
        .messages
        .iter()
        .find(|m| m.id == "sponsor_2025-06-15")
        .unwrap();
    assert!(msg.actions.iter().all(|a| a.resolved));
}

#[test]
fn apply_sponsor_unknown_option_returns_none() {
    let mut game = make_game();
    game.messages.push(sponsor_message(100_000));
    let result = apply_event_response(&mut game, "sponsor_2025-06-15", "respond", "unknown");
    assert!(result.is_none());
}

#[test]
fn apply_sponsor_no_manager_team_returns_none() {
    let mut game = make_game();
    game.manager.team_id = None;
    game.messages.push(sponsor_message(100_000));
    let result = apply_event_response(&mut game, "sponsor_2025-06-15", "respond", "accept");
    assert!(result.is_none());
}

#[test]
fn apply_sponsor_accept_parses_formatted_amount_param() {
    let mut game = make_game();
    let mut message = sponsor_message(100_000);
    message
        .i18n_params
        .insert("amount".to_string(), "100,000".to_string());
    game.messages.push(message);

    let result = apply_event_response(&mut game, "sponsor_2025-06-15", "respond", "accept");

    assert!(result.is_some());
    let sponsorship = game.teams[0]
        .sponsorship
        .as_ref()
        .expect("accepted sponsor should create active sponsorship state");
    assert_eq!(sponsorship.base_value, 100_000);
}

#[test]
fn apply_sponsor_accept_parses_compact_amount_param_from_existing_messages() {
    let mut game = make_game();
    let mut message = sponsor_message(100_000);
    message
        .i18n_params
        .insert("amount".to_string(), "1.2M".to_string());
    game.messages.push(message);

    let result = apply_event_response(&mut game, "sponsor_2025-06-15", "respond", "accept");

    assert!(result.is_some());
    let sponsorship = game.teams[0]
        .sponsorship
        .as_ref()
        .expect("accepted sponsor should create active sponsorship state");
    assert_eq!(sponsorship.base_value, 1_200_000);
}

fn board_message() -> InboxMessage {
    InboxMessage {
        id: "board_confidence_2025-06-15".to_string(),
        subject: "Board Meeting".to_string(),
        body: "The board is concerned...".to_string(),
        sender: "Board of Directors".to_string(),
        sender_role: "Chairman".to_string(),
        date: "2025-06-15".to_string(),
        read: false,
        category: MessageCategory::BoardDirective,
        priority: MessagePriority::Urgent,
        actions: vec![MessageAction {
            id: "respond".to_string(),
            label: "Respond".to_string(),
            action_type: ActionType::ChooseOption {
                options: vec![
                    ActionOption {
                        id: "reassure_board".to_string(),
                        label: "Reassure".to_string(),
                        description: "Reassure with a plan".to_string(),
                        label_key: None,
                        description_key: None,
                    },
                    ActionOption {
                        id: "accept_pressure".to_string(),
                        label: "Accept".to_string(),
                        description: "Accept responsibility".to_string(),
                        label_key: None,
                        description_key: None,
                    },
                    ActionOption {
                        id: "blame_circumstances".to_string(),
                        label: "Blame".to_string(),
                        description: "Blame circumstances".to_string(),
                        label_key: None,
                        description_key: None,
                    },
                ],
            },
            resolved: false,
            label_key: None,
        }],
        context: MessageContext::default(),
        subject_key: None,
        body_key: None,
        sender_key: None,
        sender_role_key: None,
        i18n_params: HashMap::new(),
    }
}

#[test]
fn apply_board_reassure_resolves() {
    let mut game = make_game();
    game.messages.push(board_message());
    let result = apply_event_response(
        &mut game,
        "board_confidence_2025-06-15",
        "respond",
        "reassure_board",
    );
    assert!(result.is_some());
    assert_eq!(
        result.unwrap().i18n_key,
        "be.msg.boardConfidence.effects.reassureBoard"
    );
    let msg = game
        .messages
        .iter()
        .find(|m| m.id == "board_confidence_2025-06-15")
        .unwrap();
    assert!(msg.actions.iter().all(|a| a.resolved));
}

#[test]
fn apply_board_accept_pressure_resolves() {
    let mut game = make_game();
    game.messages.push(board_message());
    let result = apply_event_response(
        &mut game,
        "board_confidence_2025-06-15",
        "respond",
        "accept_pressure",
    );
    assert!(result.is_some());
    assert_eq!(
        result.unwrap().i18n_key,
        "be.msg.boardConfidence.effects.acceptPressure"
    );
}

#[test]
fn apply_board_blame_resolves() {
    let mut game = make_game();
    game.messages.push(board_message());
    let result = apply_event_response(
        &mut game,
        "board_confidence_2025-06-15",
        "respond",
        "blame_circumstances",
    );
    assert!(result.is_some());
    assert_eq!(
        result.unwrap().i18n_key,
        "be.msg.boardConfidence.effects.blameCircumstances"
    );
}

#[test]
fn apply_board_unknown_option_returns_none() {
    let mut game = make_game();
    game.messages.push(board_message());
    let result = apply_event_response(
        &mut game,
        "board_confidence_2025-06-15",
        "respond",
        "unknown",
    );
    assert!(result.is_none());
}

fn fan_petition_msg() -> InboxMessage {
    InboxMessage {
        id: "fan_petition_2025-06-15".to_string(),
        subject: "Fan Petition".to_string(),
        body: "Fans want changes".to_string(),
        sender: "Community Manager".to_string(),
        sender_role: "Community Manager".to_string(),
        date: "2025-06-15".to_string(),
        read: false,
        category: MessageCategory::Media,
        priority: MessagePriority::Normal,
        actions: vec![MessageAction {
            id: "respond".to_string(),
            label: "Respond".to_string(),
            action_type: ActionType::ChooseOption { options: vec![] },
            resolved: false,
            label_key: None,
        }],
        context: MessageContext::default(),
        subject_key: None,
        body_key: None,
        sender_key: None,
        sender_role_key: None,
        i18n_params: HashMap::new(),
    }
}

#[test]
fn apply_fan_listen_boosts_morale() {
    let mut game = make_game();
    for p in &mut game.players {
        p.morale = 50;
    }
    game.messages.push(fan_petition_msg());
    let result = apply_event_response(
        &mut game,
        "fan_petition_2025-06-15",
        "respond",
        "listen_fans",
    );
    assert!(result.is_some());
    assert_eq!(
        result.unwrap().i18n_key,
        "be.msg.fanPetition.effects.listenFans"
    );
    // At least some players should have morale > 50 now
    let boosted = game.players.iter().any(|p| p.morale > 50);
    assert!(boosted, "Listening to fans should boost morale");
}

/// Given a squad at morale 0
/// When the manager listens to the fans' petition, news worth 1 to 3 to each player
/// Then each player gains 1 to 3, not the jump to 10 a floor would give him
#[test]
fn listening_to_the_fans_lifts_a_very_unhappy_squad_by_what_it_is_worth() {
    let mut game = make_game();
    for p in &mut game.players {
        p.morale = 0;
    }
    game.messages.push(fan_petition_msg());

    apply_event_response(
        &mut game,
        "fan_petition_2025-06-15",
        "respond",
        "listen_fans",
    )
    .expect("the response applies");

    let squad: Vec<u8> = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some("team1"))
        .map(|p| p.morale)
        .collect();
    assert!(!squad.is_empty());
    assert!(
        squad.iter().all(|morale| (1..=3).contains(morale)),
        "{squad:?}"
    );
}

#[test]
fn apply_fan_ignore_resolves() {
    let mut game = make_game();
    game.messages.push(fan_petition_msg());
    let result = apply_event_response(
        &mut game,
        "fan_petition_2025-06-15",
        "respond",
        "ignore_fans",
    );
    assert!(result.is_some());
    assert_eq!(
        result.unwrap().i18n_key,
        "be.msg.fanPetition.effects.ignoreFans"
    );
}

#[test]
fn apply_fan_address_publicly_resolves() {
    let mut game = make_game();
    game.messages.push(fan_petition_msg());
    let result = apply_event_response(
        &mut game,
        "fan_petition_2025-06-15",
        "respond",
        "address_publicly",
    );
    assert!(result.is_some());
    assert_eq!(
        result.unwrap().i18n_key,
        "be.msg.fanPetition.effects.addressPublicly"
    );
}

#[test]
fn apply_fan_unknown_option_returns_none() {
    let mut game = make_game();
    game.messages.push(fan_petition_msg());
    let result = apply_event_response(&mut game, "fan_petition_2025-06-15", "respond", "unknown");
    assert!(result.is_none());
}

fn rival_interest_msg(player_id: &str) -> InboxMessage {
    InboxMessage {
        id: "rival_interest_2025-06-15".to_string(),
        subject: "Transfer Rumour".to_string(),
        body: "A rival is interested".to_string(),
        sender: "Director of Football".to_string(),
        sender_role: "Director of Football".to_string(),
        date: "2025-06-15".to_string(),
        read: false,
        category: MessageCategory::Transfer,
        priority: MessagePriority::Normal,
        actions: vec![MessageAction {
            id: "respond".to_string(),
            label: "Respond".to_string(),
            action_type: ActionType::ChooseOption { options: vec![] },
            resolved: false,
            label_key: None,
        }],
        context: MessageContext {
            player_id: Some(player_id.to_string()),
            ..Default::default()
        },
        subject_key: None,
        body_key: None,
        sender_key: None,
        sender_role_key: None,
        i18n_params: HashMap::new(),
    }
}

#[test]
fn apply_rival_not_for_sale_boosts_morale() {
    let mut game = make_game();
    game.players[0].morale = 50;
    game.messages.push(rival_interest_msg("p0"));
    let result = apply_event_response(
        &mut game,
        "rival_interest_2025-06-15",
        "respond",
        "not_for_sale",
    );
    assert!(result.is_some());
    assert_eq!(
        result.unwrap().i18n_key,
        "be.msg.rivalInterest.effects.notForSale"
    );
    assert!(game.players[0].morale > 50, "Morale should increase");
}

#[test]
fn apply_rival_open_to_offers_drops_morale() {
    let mut game = make_game();
    game.players[0].morale = 80;
    game.messages.push(rival_interest_msg("p0"));
    let result = apply_event_response(
        &mut game,
        "rival_interest_2025-06-15",
        "respond",
        "open_to_offers",
    );
    assert!(result.is_some());
    assert_eq!(
        result.unwrap().i18n_key,
        "be.msg.rivalInterest.effects.openToOffers"
    );
    assert!(game.players[0].morale < 80, "Morale should decrease");
}

/// Given a player whose morale is already 3, below the floor of 10 that bad news stops at
/// When the manager tells a rival club he is open to offers for him
/// Then the bad news leaves him at 3: it is no reason to lift him to 10
#[test]
fn telling_a_rival_a_very_unhappy_player_is_available_never_lifts_his_morale() {
    let mut game = make_game();
    game.players[0].morale = 3;
    game.messages.push(rival_interest_msg("p0"));

    apply_event_response(
        &mut game,
        "rival_interest_2025-06-15",
        "respond",
        "open_to_offers",
    )
    .expect("the response applies");

    assert_eq!(game.players[0].morale, 3);
}

/// Given a player at morale 0
/// When the manager tells a rival club he is not for sale, news worth 3 to 8 morale
/// Then he gains 3 to 8, not the jump to 10 a floor would give him
#[test]
fn a_very_unhappy_player_told_he_is_not_for_sale_gains_only_what_the_news_is_worth() {
    let mut game = make_game();
    game.players[0].morale = 0;
    game.messages.push(rival_interest_msg("p0"));

    apply_event_response(
        &mut game,
        "rival_interest_2025-06-15",
        "respond",
        "not_for_sale",
    )
    .expect("the response applies");

    let morale = game.players[0].morale;
    assert!((3..=8).contains(&morale), "morale {morale}");
}

#[test]
fn apply_rival_no_comment_resolves() {
    let mut game = make_game();
    game.messages.push(rival_interest_msg("p0"));
    let result = apply_event_response(
        &mut game,
        "rival_interest_2025-06-15",
        "respond",
        "no_comment",
    );
    assert!(result.is_some());
    assert_eq!(
        result.unwrap().i18n_key,
        "be.msg.rivalInterest.effects.noComment"
    );
}

#[test]
fn apply_rival_unknown_option_returns_none() {
    let mut game = make_game();
    game.messages.push(rival_interest_msg("p0"));
    let result = apply_event_response(&mut game, "rival_interest_2025-06-15", "respond", "unknown");
    assert!(result.is_none());
}

#[test]
fn apply_unknown_message_type_returns_none() {
    let mut game = make_game();
    let result = apply_event_response(&mut game, "unknown_msg", "respond", "accept");
    assert!(result.is_none());
}

// ---------------------------------------------------------------------------
// Edge cases for check_random_events
// ---------------------------------------------------------------------------

#[test]
fn already_injured_players_excluded_from_training_injury() {
    let mut game = make_game();
    game.league = None;
    // Injure all players
    for p in &mut game.players {
        p.injury = Some(domain::player::Injury {
            name: "Existing injury".to_string(),
            days_remaining: 5,
        });
    }
    for _ in 0..500 {
        roll_training_injuries(&mut game);
        game.clock.advance_days(1);
    }
    let injury_msgs = game
        .messages
        .iter()
        .filter(|m| m.id.starts_with("training_injury_"))
        .count();
    assert_eq!(
        injury_msgs, 0,
        "Already injured players should not get training injuries"
    );
}

fn monday_without_a_media_story() -> Game {
    let mut game = make_game();
    game.clock.advance_days(1);
    // A media story ahead of the report could move a player across a boundary.
    game.emitted_events.insert("media_2025-06-16".to_string());
    game
}

/// Given the entire club at 90, when Monday arrives, then the average is graded veryGood.
#[test]
fn monday_report_at_90() {
    let mut game = monday_without_a_media_story();
    for player in &mut game.players {
        player.morale = 90;
    }
    check_random_events(&mut game);
    let report = game
        .messages
        .iter()
        .find(|m| m.id.starts_with("mood_report_"))
        .expect("Monday report");
    assert_eq!(report.i18n_params["mood"], "tactics.moraleLevels.veryGood");
    assert_eq!(report.priority, MessagePriority::Low);
}

/// Given the entire club at 30, when Monday arrives, then the average is graded poor.
#[test]
fn monday_report_at_30() {
    let mut game = monday_without_a_media_story();
    for player in &mut game.players {
        player.morale = 30;
    }
    check_random_events(&mut game);
    let report = game
        .messages
        .iter()
        .find(|m| m.id.starts_with("mood_report_"))
        .expect("Monday report");
    assert_eq!(report.i18n_params["mood"], "tactics.moraleLevels.poor");
    assert_eq!(report.priority, MessagePriority::High);
}

/// Given players around both group boundaries, when Monday arrives, then the whole club counts.
#[test]
fn mood_report_counts_both_bottom_levels_and_only_the_top_level() {
    let mut game = monday_without_a_media_story();
    for (p, morale) in game
        .players
        .iter_mut()
        .zip([29, 30, 39, 40, 79, 80, 100, 50, 50, 50, 50])
    {
        p.morale = morale;
    }
    game.players[0].squad_role = domain::player::SquadRole::Youth;
    check_random_events(&mut game);
    let report = game
        .messages
        .iter()
        .find(|m| m.id.starts_with("mood_report_"))
        .expect("Monday report");
    assert_eq!(report.i18n_params["lowCount"], "3");
    assert_eq!(report.i18n_params["highCount"], "2");
    assert_eq!(report.i18n_params["total"], "11");
    assert_eq!(report.i18n_params["mood"], "tactics.moraleLevels.okay");
    assert_eq!(report.priority, MessagePriority::High);
}

#[test]
fn check_random_events_all_message_types_generated() {
    // Run for a very long time to exercise all event types
    let mut game = make_game();
    game.league = None; // No league to simplify

    for _ in 0..5000 {
        check_random_events(&mut game);
        game.clock.advance_days(1);
    }

    let has_sponsor = game.messages.iter().any(|m| m.id.starts_with("sponsor_"));
    let has_media = game.messages.iter().any(|m| m.id.starts_with("media_"));
    let has_community = game.messages.iter().any(|m| m.id.starts_with("community_"));
    let has_mood = game
        .messages
        .iter()
        .any(|m| m.id.starts_with("mood_report_"));
    let has_fan = game
        .messages
        .iter()
        .any(|m| m.id.starts_with("fan_petition_"));
    let has_rival = game
        .messages
        .iter()
        .any(|m| m.id.starts_with("rival_interest_"));

    assert!(
        has_sponsor,
        "Should generate sponsor messages over 5000 days"
    );
    assert!(has_media, "Should generate media messages over 5000 days");
    assert!(
        has_community,
        "Should generate community messages over 5000 days"
    );
    assert!(
        has_mood,
        "Should generate mood report messages over 5000 days"
    );
    assert!(
        has_fan,
        "Should generate fan petition messages over 5000 days"
    );
    assert!(
        has_rival,
        "Should generate rival interest messages over 5000 days"
    );
}

// ---------------------------------------------------------------------------
// Fitness affects injury probability
// ---------------------------------------------------------------------------

#[test]
fn unfit_players_get_more_training_injuries() {
    // Players with very low fitness should be injured more often than peak-fitness players.
    // We run many simulated days and compare injury message counts.

    fn run_days_and_count_injury_msgs(fitness: u8) -> usize {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2025, 1, 1, 12, 0, 0).unwrap());
        let mut manager = Manager::new(
            "mgr1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team1".to_string());
        let team = Team::new(
            "team1".to_string(),
            "Test FC".to_string(),
            "TFC".to_string(),
            "England".to_string(),
            "London".to_string(),
            "Stadium".to_string(),
            40_000,
        );
        // Single player so all picks go to them
        let mut player = Player::new(
            "p1".to_string(),
            "TestPlayer".to_string(),
            "TestPlayer".to_string(),
            "1995-01-01".to_string(),
            "England".to_string(),
            Position::Midfielder,
            PlayerAttributes {
                pace: 60,
                stamina: 60,
                strength: 60,
                agility: 60,
                passing: 60,
                shooting: 60,
                tackling: 60,
                dribbling: 60,
                defending: 60,
                positioning: 60,
                vision: 60,
                decisions: 60,
                composure: 60,
                aggression: 60,
                teamwork: 60,
                leadership: 60,
                handling: 30,
                reflexes: 30,
                aerial: 60,
            },
        );
        player.team_id = Some("team1".to_string());
        player.fitness = fitness;

        let mut game = Game::new(clock, manager, vec![team], vec![player], vec![], vec![]);

        let mut injury_count = 0;
        for _ in 0..3000 {
            let before = game.players[0].injury.is_some();
            roll_training_injuries(&mut game);
            let after = game.players[0].injury.is_some();
            if !before && after {
                injury_count += 1;
                // Clear injury so player is eligible again
                game.players[0].injury = None;
            }
            // Clear injury messages so the ID dedup doesn't block future events
            game.messages
                .retain(|m| !m.id.starts_with("training_injury_"));
            game.clock.advance_days(1);
        }
        injury_count
    }

    let unfit_injuries = run_days_and_count_injury_msgs(20);
    let peak_injuries = run_days_and_count_injury_msgs(95);

    assert!(
        unfit_injuries > peak_injuries,
        "Unfit players ({} injuries) should be injured more than peak-fitness players ({} injuries)",
        unfit_injuries,
        peak_injuries
    );
}

// ---------------------------------------------------------------------------
// Random events come from the game's seed
// ---------------------------------------------------------------------------

/// What a year of daily checks left in the inbox. Not the message ids, which can carry
/// a generated id: what was said and when.
fn a_year_of_random_events(seed: u64) -> Vec<String> {
    let mut game = make_game();
    game.seed = seed;
    for _ in 0..400 {
        ofm_core::random_events::check_random_events(&mut game);
        game.clock.advance_days(1);
    }
    game.messages
        .iter()
        .map(|message| {
            format!(
                "{} {:?} {:?}",
                message.date, message.subject_key, message.body_key
            )
        })
        .collect()
}

/// Given a club and a year of days,
/// When the random events are checked each day, twice, from the same seed,
/// Then the same things happen on the same days.
#[test]
fn random_events_fall_the_same_way_from_the_same_seed() {
    assert_eq!(a_year_of_random_events(11), a_year_of_random_events(11));
}

/// The control: a year with no events at all could not tell a seeded generator from
/// one that ignores its seed.
#[test]
fn the_seed_decides_which_random_events_happen() {
    let years: std::collections::BTreeSet<Vec<String>> =
        (0..20).map(a_year_of_random_events).collect();

    assert!(years.len() > 1, "twenty seeds all gave the same year");
    assert!(
        years.iter().any(|year| !year.is_empty()),
        "no seed produced a single event"
    );
}
