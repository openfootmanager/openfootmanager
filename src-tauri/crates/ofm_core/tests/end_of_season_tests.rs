#[path = "end_of_season_tests/advance_sequence.rs"]
mod advance_sequence;
#[path = "end_of_season_tests/ai_wage_budgets.rs"]
mod ai_wage_budgets;
#[path = "end_of_season_tests/between_jobs.rs"]
mod between_jobs;
#[path = "end_of_season_tests/continental_qualification.rs"]
mod continental_qualification;
#[path = "end_of_season_tests/division_movement.rs"]
mod division_movement;
#[path = "end_of_season_tests/envelope_rollover.rs"]
mod envelope_rollover;
#[path = "end_of_season_tests/league_awards.rs"]
mod league_awards;
#[path = "end_of_season_tests/manager_without_a_club.rs"]
mod manager_without_a_club;
#[path = "end_of_season_tests/mid_season_job.rs"]
mod mid_season_job;
#[path = "end_of_season_tests/national_calendar.rs"]
mod national_calendar;
#[path = "end_of_season_tests/player_statistics.rs"]
mod player_statistics;
#[path = "end_of_season_tests/prizes_and_messages.rs"]
mod prizes_and_messages;
#[path = "end_of_season_tests/promotion_notices.rs"]
mod promotion_notices;
#[path = "end_of_season_tests/retirees.rs"]
mod retirees;
#[path = "end_of_season_tests/retirement.rs"]
mod retirement;
#[path = "end_of_season_tests/season_completeness.rs"]
mod season_completeness;
#[path = "end_of_season_tests/season_letters.rs"]
mod season_letters;
#[path = "end_of_season_tests/season_preview.rs"]
mod season_preview_division;
#[path = "end_of_season_tests/season_snapshot.rs"]
mod season_snapshot;
#[path = "end_of_season_tests/season_story.rs"]
mod season_story;
#[path = "end_of_season_tests/world_year.rs"]
mod world_year;

use chrono::{TimeZone, Utc};
use domain::board::Stint;
use domain::competition_calendar::CalendarMetadata;
use domain::league::{
    Berth, BerthRule, CompetitionFormat, CompetitionScope, CompetitionType, Fixture,
    FixtureCompetition, FixtureStatus, KnockoutRoundState, League, MatchResult, StandingEntry,
};
use domain::manager::Manager;
use domain::player::{Player, PlayerAttributes, PlayerSeasonStats, Position};
use domain::team::{FinancialTransactionKind, Team};
use ofm_core::clock::GameClock;
use ofm_core::end_of_season::{
    advance_to_next_season, berth_qualified_entrants, continental_qualified_entrants,
    is_season_complete, process_end_of_season, resolve_continental_fields,
};
use ofm_core::game::{BoardObjective, Game, ObjectiveType};
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Test helpers
// ---------------------------------------------------------------------------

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

fn make_player(id: &str, name: &str, team_id: &str, pos: Position) -> Player {
    let attrs = PlayerAttributes {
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
        aggression: 50,
        teamwork: 65,
        leadership: 50,
        handling: 20,
        reflexes: 30,
        aerial: 60,
    };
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

fn make_completed_fixture(id: &str, home: &str, away: &str, hg: u8, ag: u8) -> Fixture {
    Fixture {
        id: id.to_string(),
        matchday: 1,
        date: "2025-06-01".to_string(),
        home_team_id: home.to_string(),
        away_team_id: away.to_string(),
        competition: FixtureCompetition::League,
        status: FixtureStatus::Completed,
        result: Some(MatchResult {
            home_goals: hg,
            away_goals: ag,
            home_scorers: vec![],
            away_scorers: vec![],
            report: Some(Default::default()),
            home_penalties: None,
            away_penalties: None,
            expected_points: None,
            unplayed: None,
        }),
        ..Default::default()
    }
}

fn make_standing(
    team_id: &str,
    won: u32,
    drawn: u32,
    lost: u32,
    gf: u32,
    ga: u32,
) -> StandingEntry {
    StandingEntry {
        team_id: team_id.to_string(),
        played: won + drawn + lost,
        won,
        drawn,
        lost,
        goals_for: gf,
        goals_against: ga,
        points: won * 3 + drawn,
    }
}

/// Build a game with a completed season (2 teams, all fixtures done).
fn make_completed_season_game() -> Game {
    let date = Utc.with_ymd_and_hms(2026, 5, 20, 12, 0, 0).unwrap();
    let clock = GameClock::new(date);
    let mut manager = Manager::new(
        "mgr1".to_string(),
        "Test".to_string(),
        "Manager".to_string(),
        "1980-01-01".to_string(),
        "England".to_string(),
    );
    manager.hire("team1".to_string());
    manager.satisfaction = 60;

    let team1 = make_team("team1", "Test FC");
    let team2 = make_team("team2", "Rival FC");

    let mut p1 = make_player("p1", "Star", "team1", Position::Forward);
    p1.stats = PlayerSeasonStats {
        appearances: 30,
        goals: 20,
        assists: 10,
        clean_sheets: 0,
        avg_rating: 7.5,
        rated_appearances: 30,
        minutes_played: 2700,
        yellow_cards: 3,
        red_cards: 0,
        ..PlayerSeasonStats::default()
    };
    p1.league_stats_by_competition
        .insert("league1".into(), p1.stats.clone());

    let mut p2 = make_player("p2", "Rival", "team2", Position::Forward);
    p2.stats = PlayerSeasonStats {
        appearances: 28,
        goals: 15,
        assists: 8,
        clean_sheets: 0,
        avg_rating: 7.0,
        rated_appearances: 28,
        minutes_played: 2500,
        yellow_cards: 1,
        red_cards: 0,
        ..PlayerSeasonStats::default()
    };
    p2.league_stats_by_competition
        .insert("league1".into(), p2.stats.clone());

    let fixtures = vec![
        make_completed_fixture("f1", "team1", "team2", 2, 1),
        make_completed_fixture("f2", "team2", "team1", 0, 1),
    ];

    // team1 won both: 6 pts, team2 lost both: 0 pts
    let standings = vec![
        make_standing("team1", 2, 0, 0, 3, 1),
        make_standing("team2", 0, 0, 2, 1, 3),
    ];

    let league = League {
        id: "league1".to_string(),
        name: "Test League".to_string(),
        season: 1,
        fixtures,
        standings,
        transfer_log: vec![],
        transfer_rumours: vec![],
        ..Default::default()
    };

    let mut game = Game::new(
        clock,
        manager,
        vec![team1, team2],
        vec![p1, p2],
        vec![],
        vec![],
    );
    game.league = Some(league);
    game
}

fn make_club(id: &str, nation: &str, reputation: u32) -> Team {
    let mut team = make_team(id, id);
    team.football_nation = nation.to_string();
    team.reputation = reputation;
    team
}

/// A single-division domestic league with `clubs` listed strongest-first; the
/// final standings are set so the listed order is the finishing order.
fn first_division(id: &str, country: &str, region: &str, clubs: &[&str]) -> League {
    let total = clubs.len() as u32;
    let standings = clubs
        .iter()
        .enumerate()
        .map(|(rank, club)| {
            let won = total - rank as u32; // strictly decreasing → unique order
            make_standing(club, won, 0, total - won, won * 2, 0)
        })
        .collect();
    League {
        id: id.to_string(),
        name: id.to_string(),
        season: 1,
        kind: CompetitionType::League,
        scope: CompetitionScope::Domestic,
        country_id: Some(country.to_string()),
        region_id: Some(region.to_string()),
        participant_ids: clubs.iter().map(|c| c.to_string()).collect(),
        standings,
        priority: 0,
        ..Default::default()
    }
}

/// A domestic knockout cup whose final has been won by `winner`.
fn domestic_cup(id: &str, country: &str, region: &str, winner: &str, loser: &str) -> League {
    let final_id = format!("{id}-final");
    let mut final_fixture = make_completed_fixture(&final_id, winner, loser, 2, 1);
    final_fixture.competition = FixtureCompetition::Cup;
    League {
        id: id.to_string(),
        name: id.to_string(),
        season: 1,
        kind: CompetitionType::Cup,
        scope: CompetitionScope::Domestic,
        country_id: Some(country.to_string()),
        region_id: Some(region.to_string()),
        fixtures: vec![final_fixture],
        knockout_rounds: vec![KnockoutRoundState {
            id: format!("{id}-final-round"),
            name: "Final".to_string(),
            fixture_ids: vec![final_id],
            bye_team_ids: vec![],
            completed: true,
        }],
        ..Default::default()
    }
}

/// A continental club competition fed by `region`, with a `field_size`-club
/// field (the placeholder entrants are replaced at qualification time).
fn continental_cup(id: &str, region: &str, field_size: usize) -> League {
    League {
        id: id.to_string(),
        name: id.to_string(),
        season: 1,
        kind: CompetitionType::ContinentalClub,
        scope: CompetitionScope::Continental,
        required_region_ids: vec![region.to_string()],
        participant_ids: (0..field_size).map(|i| format!("seed-{i}")).collect(),
        ..Default::default()
    }
}

#[test]
fn process_end_of_season_records_history_and_prizes_for_every_division() {
    fn prize_money_total(team: &domain::team::Team) -> i64 {
        team.financial_ledger
            .iter()
            .filter(|t| matches!(t.kind, domain::team::FinancialTransactionKind::PrizeMoney))
            .map(|t| t.amount)
            .sum()
    }

    let mut game = make_completed_season_game();
    game.teams.push(make_team("team3", "Third FC"));
    game.teams.push(make_team("team4", "Fourth FC"));
    let team3_initial_reputation = game
        .teams
        .iter()
        .find(|t| t.id == "team3")
        .unwrap()
        .reputation;

    let div1 = League {
        id: "eng-1".to_string(),
        name: "ENG First Division".to_string(),
        country_id: Some("ENG".to_string()),
        priority: 0,
        season: 1,
        participant_ids: vec!["team1".to_string(), "team2".to_string()],
        fixtures: vec![
            make_completed_fixture("d1f1", "team1", "team2", 2, 0),
            make_completed_fixture("d1f2", "team2", "team1", 0, 1),
        ],
        standings: vec![
            make_standing("team1", 2, 0, 0, 3, 0),
            make_standing("team2", 0, 0, 2, 0, 3),
        ],
        ..Default::default()
    };
    let div2 = League {
        id: "eng-2".to_string(),
        name: "ENG Second Division".to_string(),
        country_id: Some("ENG".to_string()),
        priority: 1,
        season: 1,
        participant_ids: vec!["team3".to_string(), "team4".to_string()],
        fixtures: vec![make_completed_fixture("d2f1", "team3", "team4", 3, 0)],
        standings: vec![
            make_standing("team3", 1, 0, 0, 3, 0),
            make_standing("team4", 0, 0, 1, 0, 3),
        ],
        ..Default::default()
    };
    game.league = Some(div1.clone());
    game.competitions = vec![div1, div2];

    process_end_of_season(&mut game);

    let team1 = game.teams.iter().find(|t| t.id == "team1").unwrap();
    let team3 = game.teams.iter().find(|t| t.id == "team3").unwrap();

    // Both divisions record season history with within-division positions.
    let team3_record = team3
        .history
        .last()
        .expect("second-division history recorded");
    assert_eq!(team3_record.league_position, 1);
    assert_eq!(team3_record.season, 1);
    // Each record names the division it was won in, so a second-division win is not a title.
    assert_eq!(team3_record.competition_id, "eng-2");
    assert_eq!(team1.history.last().unwrap().competition_id, "eng-1");

    // The second-division champion earns half the top-flight champion's prize.
    assert!(prize_money_total(team1) > 0);
    assert_eq!(prize_money_total(team3) * 2, prize_money_total(team1));

    // Winning its division improves the club's reputation.
    assert!(team3.reputation > team3_initial_reputation);
}

/// Two-division game: div1 = team1 (champion), team2 (relegated);
/// div2 = team3 (promoted), team4. The manager runs `user_team`.
fn make_two_division_game(user_team: &str) -> Game {
    let mut game = make_completed_season_game();
    for player in &mut game.players {
        let stats = player
            .league_stats_by_competition
            .remove("league1")
            .unwrap();
        player
            .league_stats_by_competition
            .insert("eng-1".into(), stats);
    }
    game.teams.push(make_team("team3", "Third FC"));
    game.teams.push(make_team("team4", "Fourth FC"));
    game.manager.team_id = Some(user_team.to_string());

    let div1 = League {
        id: "eng-1".to_string(),
        name: "ENG First Division".to_string(),
        country_id: Some("ENG".to_string()),
        priority: 0,
        season: 1,
        participant_ids: vec!["team1".to_string(), "team2".to_string()],
        fixtures: vec![
            make_completed_fixture("d1f1", "team1", "team2", 2, 0),
            make_completed_fixture("d1f2", "team2", "team1", 0, 1),
        ],
        standings: vec![
            make_standing("team1", 2, 0, 0, 3, 0),
            make_standing("team2", 0, 0, 2, 0, 3),
        ],
        ..Default::default()
    };
    let div2 = League {
        id: "eng-2".to_string(),
        name: "ENG Second Division".to_string(),
        country_id: Some("ENG".to_string()),
        priority: 1,
        season: 1,
        participant_ids: vec!["team3".to_string(), "team4".to_string()],
        fixtures: vec![make_completed_fixture("d2f1", "team3", "team4", 3, 0)],
        standings: vec![
            make_standing("team3", 1, 0, 0, 3, 0),
            make_standing("team4", 0, 0, 1, 0, 3),
        ],
        ..Default::default()
    };
    game.league = Some(div1.clone());
    game.competitions = vec![div1, div2];
    game
}

/// The season preview article the rollover published, and the clubs it names.
fn season_preview(game: &Game) -> (String, Vec<String>, String, String) {
    let preview = game
        .news
        .iter()
        .find(|article| article.category == domain::news::NewsCategory::SeasonPreview)
        .expect("the rollover publishes a season preview");
    let param = |name: &str| preview.i18n_params.get(name).cloned().unwrap_or_default();
    let mut listed: Vec<String> = param("teamList").split(", ").map(str::to_string).collect();
    listed.sort();
    (
        param("teamCount"),
        listed,
        param("favourite"),
        param("darkHorse"),
    )
}

/// Given a two-division world where the user's club stays in the first division and the second
/// division's winner comes up; when the season rolls over; then the preview covers the user's
/// division as it will be next season, not every club in the world (#1179).
#[test]
fn the_season_preview_covers_the_users_division_only() {
    let mut game = make_two_division_game("team1");

    process_end_of_season(&mut game);

    let (count, listed, favourite, dark_horse) = season_preview(&game);
    assert_eq!(count, "2");
    assert_eq!(listed, ["Test FC", "Third FC"]);
    assert!(
        listed.contains(&favourite),
        "favourite {favourite} is not in the division"
    );
    assert!(
        listed.contains(&dark_horse),
        "dark horse {dark_horse} is not in the division"
    );
}

/// Given the user's club relegated to the second division; when the season rolls over; then the
/// preview covers the division the club now plays in.
#[test]
fn a_relegated_users_season_preview_covers_the_division_they_drop_into() {
    let mut game = make_two_division_game("team2");

    process_end_of_season(&mut game);

    let (count, listed, _, _) = season_preview(&game);
    assert_eq!(count, "2");
    assert_eq!(listed, ["Fourth FC", "Rival FC"]);
}

/// Given a world whose user's club plays in no league table, and no legacy league to fall back
/// on; when the season rolls over; then no preview is published: the rollover has no division to
/// summarise and stops before it, so there is never one of "0 teams".
#[test]
fn a_user_with_no_division_gets_no_season_preview() {
    let mut game = make_two_division_game("team1");
    game.teams.push(make_team("team9", "Tableless FC"));
    game.manager.team_id = Some("team9".to_string());
    game.league = None;

    process_end_of_season(&mut game);

    assert!(
        game.news
            .iter()
            .all(|article| article.category != domain::news::NewsCategory::SeasonPreview)
    );
}

/// The two-division world with the user's manager sacked from `last_club`: his stint there opened
/// and closed as the game records it, and the `game.league` mirror put back on the first division,
/// the world's first competition. The game now syncs a sacked manager's mirror to his last club's
/// league (#1296), but the end-of-season screens must follow that club by themselves, not through the
/// mirror (a mirror that is stale, as the turn loop leaves it between syncs, must not change them).
fn sacked_from(last_club: &str) -> Game {
    let mut game = make_two_division_game(last_club);
    game.manager
        .career_history
        .push(domain::manager::ManagerCareerEntry::open(
            last_club.to_string(),
            last_club.to_string(),
            "2024-07-01".to_string(),
        ));
    game.manager.fire("2025-03-01");
    game.sync_legacy_league();
    game.league = game.competitions.first().cloned();
    game
}

/// A world whose manager has never had a club (no club, no stint on record: the career stage
/// "awaiting a club"), with the `game.league` mirror synced as the game syncs it, on the first
/// division.
fn never_employed() -> Game {
    let mut game = make_two_division_game("team1");
    game.manager.team_id = None;
    game.manager.career_history.clear();
    game.sync_legacy_league();
    game
}

#[test]
fn season_awards_are_scoped_to_the_users_division() {
    let mut game = make_two_division_game("team1");
    // A second-division striker outscores everyone in the user's division.
    let mut lower_star = make_player("p3", "Lower Star", "team3", Position::Forward);
    lower_star.stats = PlayerSeasonStats {
        appearances: 20,
        goals: 30,
        avg_rating: 8.0,
        rated_appearances: 20,
        minutes_played: 1800,
        ..PlayerSeasonStats::default()
    };
    lower_star
        .league_stats_by_competition
        .insert("eng-2".into(), lower_star.stats.clone());
    game.players.push(lower_star);

    let summary = process_end_of_season(&mut game);

    assert_eq!(
        summary.golden_boot_player, "Star",
        "the golden boot belongs to the user's division, not the whole world"
    );
    assert_eq!(summary.golden_boot_goals, 20);
}

#[test]
fn summary_reflects_the_users_division_when_not_in_the_primary_competition() {
    let mut game = make_completed_season_game();
    game.teams.push(make_team("team3", "Third FC"));
    game.teams.push(make_team("team4", "Fourth FC"));
    // The user manages the second-division champion, not a primary-league club.
    game.manager.team_id = Some("team3".to_string());

    let div1 = League {
        id: "eng-1".to_string(),
        name: "ENG First Division".to_string(),
        country_id: Some("ENG".to_string()),
        priority: 0,
        season: 1,
        participant_ids: vec!["team1".to_string(), "team2".to_string()],
        fixtures: vec![
            make_completed_fixture("d1f1", "team1", "team2", 2, 0),
            make_completed_fixture("d1f2", "team2", "team1", 0, 1),
        ],
        standings: vec![
            make_standing("team1", 2, 0, 0, 3, 0),
            make_standing("team2", 0, 0, 2, 0, 3),
        ],
        ..Default::default()
    };
    let div2 = League {
        id: "eng-2".to_string(),
        name: "ENG Second Division".to_string(),
        country_id: Some("ENG".to_string()),
        priority: 1,
        season: 1,
        participant_ids: vec!["team3".to_string(), "team4".to_string()],
        fixtures: vec![make_completed_fixture("d2f1", "team3", "team4", 3, 0)],
        standings: vec![
            make_standing("team3", 1, 0, 0, 3, 0),
            make_standing("team4", 0, 0, 1, 0, 3),
        ],
        ..Default::default()
    };
    game.league = Some(div1.clone());
    game.competitions = vec![div1, div2];

    let summary = process_end_of_season(&mut game);

    assert_eq!(summary.league_name, "ENG Second Division");
    assert_eq!(summary.competition_id, "eng-2");
    assert_eq!(summary.user_position, 1);
    assert_eq!(summary.champion_id, "team3");
    assert_eq!(summary.total_teams, 2);
    assert_eq!(
        game.manager.career_stats.trophies, 1,
        "winning your division counts as a trophy"
    );

    // The payout message matches the tier-scaled ledger (half the top-flight
    // champion's 5,000,000).
    let payout = game
        .messages
        .iter()
        .find(|m| m.id == "season_payout_1")
        .expect("payout message for the user's division");
    assert_eq!(
        payout.i18n_params.get("amount"),
        Some(&"2500000".to_string())
    );
}

/// The user's league of `club_count` clubs, scheduled over `legs` legs, every fixture played and
/// won by the home side. `stored_legs` is what the league's calendar says it was authored with;
/// `None` is a save from before it was stored. With `in_competitions`, the league is also the
/// world's one competition, the path every new career takes; without, it sits only in the legacy
/// `game.league` slot.
fn round_robin_season_game(
    club_count: usize,
    legs: u8,
    stored_legs: Option<u8>,
    in_competitions: bool,
) -> Game {
    let mut game = make_completed_season_game();
    for index in 3..=club_count {
        game.teams
            .push(make_team(&format!("team{index}"), &format!("Club {index}")));
    }
    let clubs: Vec<String> = (1..=club_count)
        .map(|index| format!("team{index}"))
        .collect();
    let start = Utc.with_ymd_and_hms(2025, 8, 1, 0, 0, 0).unwrap();
    let mut fixtures = ofm_core::schedule::build_round_robin_fixtures_with(
        "league1",
        &clubs,
        start.date_naive().into(),
        FixtureCompetition::League,
        legs,
        7,
    );
    let mut standings: Vec<StandingEntry> = clubs
        .iter()
        .map(|id| StandingEntry::new(id.clone()))
        .collect();
    for fixture in &mut fixtures {
        fixture.status = FixtureStatus::Completed;
        fixture.result = Some(MatchResult {
            home_goals: 1,
            away_goals: 0,
            home_scorers: vec![],
            away_scorers: vec![],
            report: None,
            home_penalties: None,
            away_penalties: None,
            expected_points: None,
            unplayed: None,
        });
        for entry in &mut standings {
            if entry.team_id == fixture.home_team_id {
                entry.record_result(1, 0);
            } else if entry.team_id == fixture.away_team_id {
                entry.record_result(0, 1);
            }
        }
    }
    let league = game.league.as_mut().unwrap();
    league.participant_ids = clubs;
    league.fixtures = fixtures;
    league.standings = standings;
    league.calendar = stored_legs.map(|legs| CalendarMetadata {
        league_legs: Some(legs),
        ..CalendarMetadata::default()
    });
    if in_competitions {
        game.competitions = vec![league.clone()];
    }
    game
}

fn single_round_robin_season_game(stored_legs: Option<u8>) -> Game {
    round_robin_season_game(4, 1, stored_legs, false)
}

// ---------------------------------------------------------------------------
// process_end_of_season — summary
// ---------------------------------------------------------------------------

#[test]
fn summary_has_correct_champion() {
    let mut game = make_completed_season_game();
    let summary = process_end_of_season(&mut game);
    assert_eq!(summary.champion_id, "team1");
    assert_eq!(summary.champion_name, "Test FC");
    assert_eq!(summary.season, 1);
}

#[test]
fn summary_has_correct_user_position() {
    let mut game = make_completed_season_game();
    let summary = process_end_of_season(&mut game);
    // team1 (user) is champion
    assert_eq!(summary.user_position, 1);
    assert_eq!(summary.user_points, 6);
    assert_eq!(summary.user_won, 2);
    assert_eq!(summary.user_drawn, 0);
    assert_eq!(summary.user_lost, 0);
}

#[test]
fn summary_has_correct_goals() {
    let mut game = make_completed_season_game();
    let summary = process_end_of_season(&mut game);
    assert_eq!(summary.user_goals_for, 3);
    assert_eq!(summary.user_goals_against, 1);
}

#[test]
fn summary_total_teams() {
    let mut game = make_completed_season_game();
    let summary = process_end_of_season(&mut game);
    assert_eq!(summary.total_teams, 2);
}

// ---------------------------------------------------------------------------
// process_end_of_season — history recording
// ---------------------------------------------------------------------------

#[test]
fn team_history_recorded() {
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);

    let team1 = game.teams.iter().find(|t| t.id == "team1").unwrap();
    assert_eq!(team1.history.len(), 1);
    let record = &team1.history[0];
    assert_eq!(record.season, 1);
    assert_eq!(record.league_position, 1);
    assert_eq!(record.won, 2);
    assert_eq!(record.drawn, 0);
    assert_eq!(record.lost, 0);

    let team2 = game.teams.iter().find(|t| t.id == "team2").unwrap();
    assert_eq!(team2.history.len(), 1);
    assert_eq!(team2.history[0].league_position, 2);
}

#[test]
fn team_form_cleared() {
    let mut game = make_completed_season_game();
    // Give team1 some form
    game.teams
        .iter_mut()
        .find(|t| t.id == "team1")
        .unwrap()
        .form = vec!["W".to_string(), "W".to_string()];

    process_end_of_season(&mut game);

    let team1 = game.teams.iter().find(|t| t.id == "team1").unwrap();
    assert!(
        team1.form.is_empty(),
        "Form should be cleared after season end"
    );
}

// ---------------------------------------------------------------------------
// process_end_of_season — player career/stats reset
// ---------------------------------------------------------------------------

#[test]
fn player_career_entry_added() {
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);

    let p1 = game.players.iter().find(|p| p.id == "p1").unwrap();
    assert_eq!(p1.career.len(), 1);
    let entry = &p1.career[0];
    assert_eq!(entry.season, 1);
    assert_eq!(entry.appearances, 30);
    assert_eq!(entry.goals, 20);
    assert_eq!(entry.assists, 10);
}

#[test]
fn season_end_ages_players_and_retires_out_of_contract_veterans() {
    let mut game = make_completed_season_game();
    let veteran = game
        .players
        .iter_mut()
        .find(|player| player.id == "p1")
        .unwrap();
    veteran.date_of_birth = "1988-01-01".to_string();
    veteran.stage_contract_end(Some("2026-05-01".to_string()));
    veteran.attributes.pace = 16;
    veteran.attributes.passing = 70;

    process_end_of_season(&mut game);

    assert!(
        game.players.iter().all(|player| player.id != "p1"),
        "a retired veteran leaves the roster"
    );
    let veteran = game
        .retired_players
        .iter()
        .find(|record| record.id == "p1")
        .expect("older out-of-contract veterans should retire into the archive")
        .to_player();
    assert_eq!(
        veteran.team_id, None,
        "retired players should leave their club"
    );
    assert!(
        veteran.attributes.pace < 16,
        "seasonal aging should reduce veteran pace"
    );
    assert!(
        veteran.attributes.passing < 70,
        "technique declines too, more slowly than pace, at thirty-eight"
    );
}

#[test]
fn player_with_zero_appearances_no_career_entry() {
    let mut game = make_completed_season_game();
    // Add a player with 0 appearances
    let p3 = make_player("p3", "Bench", "team1", Position::Defender);
    game.players.push(p3);

    process_end_of_season(&mut game);

    let p3 = game.players.iter().find(|p| p.id == "p3").unwrap();
    assert!(
        p3.career.is_empty(),
        "No career entry for 0-appearance player"
    );
}

// ---------------------------------------------------------------------------
// process_end_of_season — manager career
// ---------------------------------------------------------------------------

#[test]
fn manager_career_stats_updated() {
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);

    assert_eq!(game.manager.career_stats.matches_managed, 2);
    assert_eq!(game.manager.career_stats.wins, 2);
    assert_eq!(game.manager.career_stats.draws, 0);
    assert_eq!(game.manager.career_stats.losses, 0);
}

/// Given a finished season in which Rival FC (team2), managed by another manager, lost both matches
/// When the season ends
/// Then his record has that season too, not only the user's: two matches, two defeats, last place
#[test]
fn another_clubs_manager_has_his_season_on_his_record() {
    let mut game = make_completed_season_game();
    let mut rival_boss = Manager::new(
        "mgr2".to_string(),
        "Rival".to_string(),
        "Boss".to_string(),
        "1978-01-01".to_string(),
        "England".to_string(),
    );
    rival_boss.hire("team2".to_string());
    game.managers.push(rival_boss);
    // A generated world's league, which the rollover can archive: its clubs, and a calendar that
    // says it is a double round robin.
    let league = game.league.as_mut().unwrap();
    league.participant_ids = vec!["team1".to_string(), "team2".to_string()];
    league.calendar = Some(domain::competition_calendar::CalendarMetadata {
        league_legs: Some(2),
        ..Default::default()
    });
    for fixture in &mut league.fixtures {
        fixture.competition_id = league.id.clone();
    }

    process_end_of_season(&mut game);

    let rival_boss = game.managers.iter().find(|m| m.id == "mgr2").unwrap();
    assert_eq!(rival_boss.career_stats.matches_managed, 2);
    assert_eq!(rival_boss.career_stats.losses, 2);
    assert_eq!(rival_boss.career_stats.best_finish, Some(2));
    assert_eq!(game.manager.career_stats.matches_managed, 2);
}

#[test]
fn manager_trophy_awarded_for_first_place() {
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);
    assert_eq!(game.manager.career_stats.trophies, 1);
}

/// Given the user's manager also listed in `game.managers` (the managers list and a live match's
///      AI profile read him there), in step with `game.manager`
/// When his season is credited at the season's end
/// Then the listed copy carries the same record and satisfaction, not last season's until the
///      next day's sync
#[test]
fn the_users_listed_record_takes_his_season_too() {
    let mut game = make_completed_season_game();
    game.sync_user_manager_record();

    process_end_of_season(&mut game);

    // The record as the managers list shows it: totals, then each stint's club, end and matches.
    let record = |manager: &Manager| {
        let stats = &manager.career_stats;
        (
            (
                stats.matches_managed,
                stats.wins,
                stats.draws,
                stats.losses,
                stats.trophies,
                stats.best_finish,
            ),
            manager
                .career_history
                .iter()
                .map(|stint| (stint.team_id.clone(), stint.end_date.clone(), stint.matches))
                .collect::<Vec<_>>(),
            manager.satisfaction,
        )
    };
    let listed = game
        .managers
        .iter()
        .find(|manager| manager.id == game.manager_id)
        .expect("the user's manager is listed");
    assert_eq!(record(listed), record(&game.manager));
    assert_eq!(listed.career_stats.trophies, 1);
}

#[test]
fn manager_no_trophy_for_non_first() {
    let mut game = make_completed_season_game();
    // Swap standings so team2 is first
    if let Some(league) = &mut game.league {
        league.standings = vec![
            make_standing("team2", 2, 0, 0, 3, 1),
            make_standing("team1", 0, 0, 2, 1, 3),
        ];
    }
    process_end_of_season(&mut game);
    assert_eq!(game.manager.career_stats.trophies, 0);
}

#[test]
fn manager_best_finish_set() {
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);
    assert_eq!(game.manager.career_stats.best_finish, Some(1));
}

#[test]
fn manager_career_history_entry_created() {
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);

    assert_eq!(game.manager.career_history.len(), 1);
    let entry = &game.manager.career_history[0];
    assert_eq!(entry.team_id, "team1");
    assert_eq!(entry.matches, 2);
    assert_eq!(entry.wins, 2);
    assert_eq!(entry.best_league_position, Some(1));
}

#[test]
fn manager_career_history_entry_updated_on_second_season() {
    let mut game = make_completed_season_game();
    // Add pre-existing career history entry
    game.manager
        .career_history
        .push(domain::manager::ManagerCareerEntry {
            team_id: "team1".to_string(),
            team_name: "Test FC".to_string(),
            start_date: "2025-08-01".to_string(),
            end_date: None,
            matches: 10,
            wins: 5,
            draws: 3,
            losses: 2,
            best_league_position: Some(3),
            stint_id: None,
        });

    process_end_of_season(&mut game);

    // Should update existing entry, not create new
    assert_eq!(game.manager.career_history.len(), 1);
    let entry = &game.manager.career_history[0];
    assert_eq!(entry.matches, 12); // 10 + 2
    assert_eq!(entry.wins, 7); // 5 + 2
    assert_eq!((entry.draws, entry.losses), (3, 2)); // a season without either adds none
    assert_eq!(entry.best_league_position, Some(1)); // improved from 3 to 1
}

// ---------------------------------------------------------------------------
// process_end_of_season — next season generation
// ---------------------------------------------------------------------------

#[test]
fn new_league_generated() {
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);

    let league = game.league.as_ref().unwrap();
    assert_eq!(league.season, 2026, "Should be season 2026");
    assert!(
        !league.fixtures.is_empty(),
        "Should have fixtures for new season"
    );
    // All fixtures should be Scheduled
    assert!(
        league
            .fixtures
            .iter()
            .all(|f| f.status == FixtureStatus::Scheduled),
        "All new fixtures should be Scheduled"
    );
}

#[test]
fn board_objectives_cleared() {
    let mut game = make_completed_season_game();
    game.board_objectives.push(BoardObjective {
        id: "obj1".to_string(),
        objective_type: ObjectiveType::LeaguePosition,
        description: "Finish top 2".to_string(),
        target: 2,
        met: true,
    });

    process_end_of_season(&mut game);
    assert!(
        game.board_objectives.is_empty(),
        "Objectives should be cleared"
    );
}

/// Given a season that ends with a cup final still to play, conferences about its semi-final and
///       about a league match, and one about each from an older save, which carry only their day
/// When the season rolls over
/// Then only those about the semi-final are kept, since it is the one match still in the game
#[test]
fn a_conference_outlives_the_season_while_its_match_does() {
    let mut game = make_completed_season_game();
    game.promote_legacy_league();
    let mut semi_final = make_completed_fixture("semi", "team1", "team2", 3, 0);
    semi_final.date = "2026-04-10".to_string();
    semi_final.competition = FixtureCompetition::Cup;
    let mut final_tie = semi_final.clone();
    final_tie.id = "final".to_string();
    final_tie.date = "2026-07-20".to_string();
    final_tie.status = FixtureStatus::Scheduled;
    final_tie.result = None;
    let mut cup = League {
        id: "cup".to_string(),
        name: "Cup".to_string(),
        season: 1,
        kind: CompetitionType::Cup,
        fixtures: vec![semi_final, final_tie],
        ..Default::default()
    };
    cup.rules.format = CompetitionFormat::Knockout;
    game.competitions.push(cup);
    let conference = |id: &str, date: &str, result: &str| {
        domain::news::NewsArticle::new(
            id.to_string(),
            String::new(),
            String::new(),
            String::new(),
            date.to_string(),
            domain::news::NewsCategory::MatchReport,
        )
        .with_teams(vec!["team1".to_string()])
        .with_i18n(
            "",
            "",
            "",
            HashMap::from([("result".to_string(), result.to_string())]),
        )
    };
    game.news = vec![
        conference(
            "press_conf_team1_semi",
            "2026-04-10",
            "Test FC 3 - 0 Rival FC",
        ),
        conference(
            "press_conf_team1_f1",
            "2025-06-01",
            "Test FC 2 - 1 Rival FC",
        ),
        conference(
            "press_conf_2026-04-11",
            "2026-04-11",
            "Test FC 3 - 0 Rival FC",
        ),
        conference(
            "press_conf_2025-06-01",
            "2025-06-01",
            "Test FC 2 - 1 Rival FC",
        ),
    ];

    process_end_of_season(&mut game);

    let kept: Vec<&str> = game
        .news
        .iter()
        .map(|article| article.id.as_str())
        .filter(|id| id.starts_with("press_conf_"))
        .collect();
    assert_eq!(kept, ["press_conf_team1_semi", "press_conf_2026-04-11"]);
}

#[test]
fn news_cleared() {
    let mut game = make_completed_season_game();
    game.news.push(domain::news::NewsArticle::new(
        "n1".to_string(),
        "Old news".to_string(),
        "...".to_string(),
        "Source".to_string(),
        "2025-01-01".to_string(),
        domain::news::NewsCategory::MatchReport,
    ));

    process_end_of_season(&mut game);
    assert!(
        game.news.iter().all(|article| article.id != "n1"),
        "Old news from the previous season should be cleared"
    );
    assert!(
        game.news
            .iter()
            .any(|article| article.category == domain::news::NewsCategory::SeasonPreview),
        "A season preview should be added for the new season"
    );
}

#[test]
fn season_awards_article_added_when_marquee_winners_exist() {
    // The fixture has a top scorer (Star, 20 goals) and a clear POTY (Star, 7.5 rating).
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);

    let awards_article = game
        .news
        .iter()
        .find(|article| article.id == "season_awards_1");
    assert!(
        awards_article.is_some(),
        "A season awards article should be published when there are marquee winners"
    );
}

#[test]
fn season_awards_article_references_top_scorer_and_their_team() {
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);

    let awards_article = game
        .news
        .iter()
        .find(|article| article.id == "season_awards_1")
        .expect("awards article should exist");

    assert_eq!(awards_article.body, "");
    assert_eq!(
        awards_article.headline_key.as_deref(),
        Some("be.news.seasonAwards.headline")
    );
    assert_eq!(
        awards_article.body_key.as_deref(),
        Some("be.news.seasonAwards.bodyBoth")
    );
    assert_eq!(
        awards_article.i18n_params.get("goldenBootWinner"),
        Some(&"Star".to_string())
    );
    assert_eq!(
        awards_article.i18n_params.get("goldenBootTeam"),
        Some(&"Test FC".to_string())
    );
    assert!(
        awards_article.player_ids.contains(&"p1".to_string()),
        "Awards article should link the winning player by id"
    );
    assert!(
        awards_article.team_ids.contains(&"team1".to_string()),
        "Awards article should link the winning club by id"
    );
}

#[test]
fn season_awards_article_not_added_when_no_marquee_winners() {
    // Strip players' goals and ratings so there's no Golden Boot / POTY winner.
    let mut game = make_completed_season_game();
    for player in game.players.iter_mut() {
        player.stats.goals = 0;
        player.stats.assists = 0;
        player.stats.avg_rating = 0.0;
        player
            .league_stats_by_competition
            .insert("league1".into(), player.stats.clone());
    }
    process_end_of_season(&mut game);

    assert!(
        game.news
            .iter()
            .all(|article| article.id != "season_awards_1"),
        "No awards article should be published when no marquee award has a winner"
    );
}

// ---------------------------------------------------------------------------
// process_end_of_season — no league edge case
// ---------------------------------------------------------------------------

#[test]
fn no_league_returns_default_summary() {
    let date = Utc.with_ymd_and_hms(2026, 5, 20, 12, 0, 0).unwrap();
    let clock = GameClock::new(date);
    let mut manager = Manager::new(
        "mgr1".to_string(),
        "Test".to_string(),
        "Manager".to_string(),
        "1980-01-01".to_string(),
        "England".to_string(),
    );
    manager.hire("team1".to_string());

    let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
    // No league set
    let summary = process_end_of_season(&mut game);
    assert_eq!(summary.season, 0);
    assert!(summary.league_name.is_empty());
}

// ---------------------------------------------------------------------------
// process_end_of_season — satisfaction adjustment
// ---------------------------------------------------------------------------

#[test]
fn satisfaction_unchanged_when_the_board_set_no_objectives() {
    let mut game = make_completed_season_game();
    let initial_sat = game.manager.satisfaction;
    process_end_of_season(&mut game);
    // Nothing was asked, so nothing is judged.
    assert_eq!(game.manager.satisfaction, initial_sat);
}

/// The test above only ever proved that zero objectives change nothing, which
/// stays true however the evaluation is written — replacing the whole
/// calculation with a constant zero left it green. These two do the judging.
#[test]
fn meeting_the_board_objective_raises_satisfaction() {
    let mut game = make_completed_season_game();
    // Objectives are marked met as the season runs; the rollover only counts
    // them. team1 won its league, so this one came in.
    game.board_objectives.push(BoardObjective {
        id: "obj1".to_string(),
        objective_type: ObjectiveType::LeaguePosition,
        description: "Finish top 2".to_string(),
        target: 2,
        met: true,
    });
    let before = game.manager.satisfaction;

    process_end_of_season(&mut game);

    assert!(
        game.manager.satisfaction > before,
        "meeting the board's objective should please them: {before} -> {}",
        game.manager.satisfaction
    );
}

#[test]
fn missing_the_board_objective_lowers_satisfaction() {
    let mut game = make_completed_season_game();
    // team2 finished bottom, so the title the board asked for was not won.
    game.manager.hire("team2".to_string());
    game.board_objectives.push(BoardObjective {
        id: "obj1".to_string(),
        objective_type: ObjectiveType::LeaguePosition,
        description: "Win the league".to_string(),
        target: 1,
        met: false,
    });
    let before = game.manager.satisfaction;

    process_end_of_season(&mut game);

    assert!(
        game.manager.satisfaction < before,
        "team2 finished last and missed the objective: {before} -> {}",
        game.manager.satisfaction
    );
}

/// Given a legacy season (objectives set before the mandates) whose objective team2 missed, a
///       board at 40, and the manager's open stint holding a fall of 4 from results and 3 from
///       finances
/// When the season ends
/// Then the stint's record holds the objectives' fall under the review, as a mandate's season
///      review would, and keeps the results and finances it held
#[test]
fn a_legacy_seasons_objectives_are_recorded_as_review_pressure() {
    let mut game = make_completed_season_game();
    game.manager.hire("team2".to_string());
    game.manager.satisfaction = 40;
    game.board_objectives.push(BoardObjective {
        id: "obj1".to_string(),
        objective_type: ObjectiveType::LeaguePosition,
        description: "Win the league".to_string(),
        target: 1,
        met: false,
    });
    let manager_id = game.manager.id.clone();
    game.board.stints.push(Stint {
        id: 1,
        manager_id,
        club_id: "team2".into(),
        started_on: "2024-07-01".into(),
        pressure: domain::board::BoardPressure {
            results: -4,
            finance: -3,
            ..domain::board::BoardPressure::default()
        },
        ..Stint::default()
    });

    process_end_of_season(&mut game);

    let pressure = game.board.stints[0].pressure;
    assert!(
        pressure.review < 0,
        "the missed objective is a fall under the review: {pressure:?}"
    );
    assert_eq!((pressure.results, pressure.finance), (-4, -3));
}

// ---------------------------------------------------------------------------
// process_end_of_season — team reputation updates
// ---------------------------------------------------------------------------

#[test]
fn low_reputation_champion_gains_reputation() {
    let mut game = make_completed_season_game();
    let team1 = game
        .teams
        .iter_mut()
        .find(|team| team.id == "team1")
        .unwrap();
    team1.reputation = 320;

    process_end_of_season(&mut game);

    let updated_team1 = game.teams.iter().find(|team| team.id == "team1").unwrap();
    assert!(
        updated_team1.reputation > 320,
        "Winning the league from a low starting reputation should raise the club's reputation"
    );
}

#[test]
fn high_reputation_bottom_side_loses_reputation() {
    let mut game = make_completed_season_game();

    for i in 3..=10 {
        let team_id = format!("team{}", i);
        game.teams
            .push(make_team(&team_id, &format!("Team{} FC", i)));
    }

    game.teams
        .iter_mut()
        .find(|team| team.id == "team1")
        .unwrap()
        .reputation = 860;

    if let Some(league) = &mut game.league {
        let mut standings = Vec::new();
        for i in 2..=10 {
            standings.push(make_standing(&format!("team{}", i), 10, 2, 6, 20, 15));
        }
        standings.push(make_standing("team1", 0, 0, 18, 2, 40));
        league.standings = standings;
    }

    process_end_of_season(&mut game);

    let updated_team1 = game.teams.iter().find(|team| team.id == "team1").unwrap();
    assert!(
        updated_team1.reputation < 860,
        "A high-reputation club collapsing to the bottom should lose reputation"
    );
}

/// Given a board forecast for team1's edition of the first division, not yet closed
/// When the season rolls over
/// Then the forecast holds team1's final points and games from that edition's table, read before
///      the competitions are regenerated
#[test]
fn the_rollover_closes_the_boards_forecasts_with_the_final_table() {
    let mut game = make_two_division_game("team1");
    let edition = game.competitions[0].clone();
    let row = edition
        .standings
        .iter()
        .find(|row| row.team_id == "team1")
        .expect("team1 in the table")
        .clone();
    game.board
        .forecasts
        .push(domain::board::ClubEditionForecast {
            club_id: "team1".into(),
            competition_id: edition.id.clone(),
            season: edition.season,
            ..Default::default()
        });

    process_end_of_season(&mut game);

    let forecast = game
        .board
        .forecasts
        .iter()
        .find(|forecast| forecast.club_id == "team1" && forecast.season == edition.season)
        .expect("the closed forecast is kept");
    assert!(row.points > 0);
    assert_eq!(
        (forecast.actual_points, forecast.actual_games),
        (Some(row.points), Some(row.played))
    );
}

/// Given a stint still running that used 11 of its finance envelope this season, and one that ended
///       with 9 used
/// When the season rolls over
/// Then the running stint starts the new season with its whole envelope, and the ended one is
///      left as it was
#[test]
fn a_new_season_opens_a_new_finance_envelope_on_every_running_stint() {
    let mut game = make_two_division_game("team1");
    let stint = |id: u64, club_id: &str, ended_on: Option<&str>, used: u32| domain::board::Stint {
        id,
        manager_id: format!("mgr-{club_id}"),
        club_id: club_id.into(),
        started_on: "2025-08-01".into(),
        ended_on: ended_on.map(str::to_string),
        finance_used: used,
        ..Default::default()
    };
    let last_day = game.clock.current_date.format("%Y-%m-%d").to_string();
    game.board.stints = vec![
        stint(41, "team2", None, 11),
        stint(42, "team3", Some(last_day.as_str()), 9),
    ];

    process_end_of_season(&mut game);

    let used: Vec<(u64, u32)> = game
        .board
        .stints
        .iter()
        .filter(|stint| stint.id >= 41)
        .map(|stint| (stint.id, stint.finance_used))
        .collect();
    assert_eq!(used, vec![(41, 0), (42, 9)]);
}

/// Given a stint still running seven league matches into its dismissal grace, and one under way
///       before the board counted its matches
/// When the season rolls over
/// Then each keeps its count: the grace counts a stint's matches, not a season's, and a new
///      season gives no one a fresh grace
#[test]
fn the_judged_league_matches_of_a_running_stint_survive_the_rollover() {
    let mut game = make_two_division_game("team1");
    let stint = |id: u64, club_id: &str, judged: Option<u32>| domain::board::Stint {
        id,
        manager_id: format!("mgr-{club_id}"),
        club_id: club_id.into(),
        started_on: "2025-08-01".into(),
        league_matches_judged: judged,
        ..Default::default()
    };
    game.board.stints = vec![stint(41, "team2", Some(7)), stint(42, "team3", None)];

    process_end_of_season(&mut game);

    let judged: Vec<(u64, Option<u32>)> = game
        .board
        .stints
        .iter()
        .filter(|stint| stint.id >= 41)
        .map(|stint| (stint.id, stint.league_matches_judged))
        .collect();
    assert_eq!(judged, vec![(41, Some(7)), (42, None)]);
}

/// Given the user in charge of team1 on an open board stint (adopted from an old save), with no
///       career entry at team1 yet
/// When the season ends and credits him with team1's season, which opens the entry
/// Then the new entry names that stint
#[test]
fn the_users_spell_opened_by_his_season_credit_names_his_board_stint() {
    let mut game = make_two_division_game("team1");
    game.manager.career_history.clear();
    game.sync_user_manager_record();
    game.board.stints.push(domain::board::Stint {
        id: 5,
        manager_id: game.manager.id.clone(),
        club_id: "team1".into(),
        started_on: "2025-08-01".into(),
        ..Default::default()
    });
    game.board.next_stint_id = 6;

    process_end_of_season(&mut game);

    let entry = game
        .manager
        .career_history
        .iter()
        .find(|entry| entry.team_id == "team1")
        .expect("the entry the season opened");
    assert_eq!(entry.stint_id, Some(5));
}

/// Given the user's club below the squad floor when the season ends, not yet warned
/// When the season rolls over
/// Then the club is warned that day, keyed to the new season, so the first load of a save from
///      that day has nothing to add to the warnings it reads (#1555)
#[test]
fn the_rollover_warns_the_users_short_club_as_a_load_would() {
    let mut game = make_two_division_game("team1");
    let users_markers = |game: &Game| -> Vec<String> {
        game.emitted_events
            .iter()
            .filter(|marker| marker.starts_with("squad_floor_state:team1:"))
            .cloned()
            .collect()
    };

    process_end_of_season(&mut game);

    let mut loaded = game.clone();
    ofm_core::squad_floor::repair_squads_on_load(&mut loaded);
    assert!(
        !users_markers(&game).is_empty(),
        "the short club was not warned on the day"
    );
    assert_eq!(users_markers(&game), users_markers(&loaded));
}

/// Given a finished season and an AI manager in post whose board stands at 90
/// When the season rolls over
/// Then his board moves part of the way back toward 50, and not past it: each board drifts toward
///      the middle at the rollover, so one season's swing does not carry whole into the next
///      (#1514, #1560)
#[test]
fn the_rollover_moves_every_board_part_of_the_way_back_toward_the_middle() {
    let mut game = single_round_robin_season_game(Some(1));
    let mut rival = Manager::new(
        "mgr-ai".to_string(),
        "Ai".to_string(),
        "Manager".to_string(),
        "1975-01-01".to_string(),
        "England".to_string(),
    );
    rival.hire("team3".to_string());
    rival.satisfaction = 90;
    game.teams
        .iter_mut()
        .find(|team| team.id == "team3")
        .unwrap()
        .manager_id = Some(rival.id.clone());
    game.managers.push(rival);

    advance_to_next_season(&mut game).expect("the season should roll over");

    let after = game
        .managers
        .iter()
        .find(|manager| manager.id == "mgr-ai")
        .unwrap()
        .satisfaction;
    assert!((50..90).contains(&after), "{after}");
}
