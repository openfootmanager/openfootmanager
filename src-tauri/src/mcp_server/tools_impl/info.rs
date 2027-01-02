//! MCP tool implementations: info

use mcp_results::info::{
    Attribute, DetailedFinancialSnapshot, FinanceFigures, FinancialOverview, FixtureRow, Fixtures,
    GameState, GameStatus, GameSummary, LeagueSnapshot, MatchPreview, MatchReport, NewsItem,
    NextMatch, PlayerAppearance, PlayerDetail, PlayerMatchHistory, PlayerProfile, PlayerStats,
    RecentNews, SeasonContext, StandingRow, Standings, TeamFinances, TeamLeagueFigures,
    TeamMatchHistory, TeamProfile, TeamResult, TeamStats, TransferNegotiation,
};

use crate::mcp_server::backend_text;
use crate::mcp_server::context::McpContext;
use crate::mcp_server::tools_impl::helpers::{
    age_from_dob, format_position, require_game, require_league, serde_label, user_team,
};
use domain::league::{Fixture, FixtureStatus, League};
use domain::player::PlayerAttributes;
use ofm_core::end_of_season::clubs_table_on_show;
use ofm_core::game::Game;
use ofm_core::player_knowledge::{player_knowledge, PlayerKnowledge};
use ofm_core::slices::scouted_report::query_scouted_report;
use ofm_core::state::StateManager;
use std::sync::Arc;

fn result_letter(our_goals: u8, their_goals: u8) -> &'static str {
    match our_goals.cmp(&their_goals) {
        std::cmp::Ordering::Greater => "W",
        std::cmp::Ordering::Less => "L",
        std::cmp::Ordering::Equal => "D",
    }
}

/// `team_id`'s completed fixtures, as (goals for, goals against), oldest first. By date, because a
/// moved match keeps its place in the fixture list.
fn completed_results(league: &League, team_id: &str) -> Vec<(u8, u8)> {
    let mut played: Vec<&Fixture> = league
        .fixtures
        .iter()
        .filter(|f| f.status == FixtureStatus::Completed)
        .filter(|f| f.home_team_id == team_id || f.away_team_id == team_id)
        .collect();
    played.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.id.cmp(&b.id)));
    played
        .into_iter()
        .filter_map(|f| {
            let result = f.result.as_ref()?;
            Some(if f.home_team_id == team_id {
                (result.home_goals, result.away_goals)
            } else {
                (result.away_goals, result.home_goals)
            })
        })
        .collect()
}

/// `team_id`'s last five results in `league`, newest first.
fn recent_form(league: &League, team_id: &str) -> Vec<&'static str> {
    completed_results(league, team_id)
        .into_iter()
        .rev()
        .take(5)
        .map(|(ours, theirs)| result_letter(ours, theirs))
        .collect()
}

/// The league table `team_id` plays in; a save from before `competitions` holds its only one in
/// the legacy copy.
fn club_table<'a>(game: &'a Game, team_id: &str) -> Option<&'a League> {
    ofm_core::end_of_season::club_league_table(game, team_id).or_else(|| {
        game.competitions
            .is_empty()
            .then_some(game.league.as_ref())
            .flatten()
    })
}

fn team_name_of(game: &ofm_core::game::Game, team_id: &str) -> String {
    game.teams
        .iter()
        .find(|t| t.id == team_id)
        .map(|t| t.name.clone())
        .unwrap_or_default()
}

fn player_name_of(game: &ofm_core::game::Game, player_id: String) -> String {
    game.players
        .iter()
        .find(|p| p.id == player_id)
        .map(|p| p.match_name.clone())
        .unwrap_or(player_id)
}

fn finance_figures(snapshot: &ofm_core::finances::TeamFinanceSnapshot) -> FinanceFigures {
    FinanceFigures {
        weekly_wage_spend: snapshot.weekly_wage_spend,
        weekly_wage_budget: snapshot.weekly_wage_budget,
        weekly_recurring_income: snapshot.weekly_recurring_income,
        weekly_sponsor_income: snapshot.weekly_sponsor_income,
        projected_weekly_net: snapshot.projected_weekly_net,
        wage_budget_usage_percent: snapshot.wage_budget_usage_percent,
        cash_runway_weeks: snapshot.cash_runway_weeks,
        in_debt: snapshot.currently_in_debt,
        over_budget: snapshot.currently_over_budget,
        wage_budget_status: serde_label(&snapshot.wage_budget_status),
        runway_status: serde_label(&snapshot.runway_status),
        overall_status: serde_label(&snapshot.overall_status),
    }
}

// ─── info_game_state ────────────────────────────────────────────────────────

/// Return the full game state as JSON, for agents that want the raw structured data.
/// It is not available in competition mode (`McpMode::disabled_tools`): the dump holds every
/// club's players and finances, and competition agents follow the same knowledge rule as players.
/// Sandbox uses the same player knowledge, value and wage projection as the screens.
pub fn info_game_state(ctx: Arc<McpContext>) -> Result<GameState, String> {
    reader_game_state(&ctx.state_manager)
}

/// The game as a reader receives it: `Game`'s own serializer, which writes every potential as 0.
fn reader_game_state(state: &StateManager) -> Result<GameState, String> {
    let game = require_game(state)?;
    let game = serde_json::to_value(&game)
        .map_err(|e| format!("Failed to serialize game state: {}", e))?;
    Ok(GameState { game })
}

/// One match's report. `info_game_state` sends other clubs' matches without theirs, as the screens
/// receive them, so this is where an agent reads one.
pub fn info_match_report(
    ctx: Arc<McpContext>,
    competition_id: String,
    fixture_id: String,
) -> Result<MatchReport, String> {
    match_report_of(&ctx.state_manager, &competition_id, &fixture_id)
}

fn match_report_of(
    state: &StateManager,
    competition_id: &str,
    fixture_id: &str,
) -> Result<MatchReport, String> {
    let named = crate::commands::slices::get_match_report_internal(
        state,
        ofm_core::state::Career::Active,
        competition_id,
        fixture_id,
    )?;
    Ok(MatchReport {
        report: serde_json::to_value(named.map(|named| named.report)).map_err(|e| e.to_string())?,
    })
}

/// The same dump for the end-to-end harness, which compares live state with the saved database and
/// checks that a refusal changed nothing. Registered only with `--dev-full-state`, never in
/// competition mode (`McpConfig::hidden_tools`, `parse_mcp_config_from_iter`).
pub fn dev_full_game_state(ctx: Arc<McpContext>) -> Result<GameState, String> {
    full_game_state(&ctx.state_manager)
}

/// The whole game with every true potential, for the developers' dump only: the harness compares
/// it with a saved game, so it must hold what the save holds (`ofm_core::wire::truthful_value`).
/// A competition server never offers it.
fn full_game_state(state: &StateManager) -> Result<GameState, String> {
    let game = require_game(state)?;
    let game = ofm_core::wire::truthful_value(&game)
        .map_err(|e| format!("Failed to serialize game state: {}", e))?;
    Ok(GameState { game })
}

#[cfg(test)]
mod potential_boundary_tests {
    use super::*;
    use domain::date::Day;
    use domain::message::InboxMessage;
    use domain::player::{Player, PlayerAttributes, Position};

    fn attributes() -> PlayerAttributes {
        serde_json::from_value(serde_json::json!({
            "pace": 50, "stamina": 50, "strength": 50, "agility": 50, "passing": 50,
            "shooting": 50, "tackling": 50, "dribbling": 50, "defending": 50,
            "positioning": 50, "vision": 50, "decisions": 50, "composure": 50,
            "aggression": 50, "teamwork": 50, "leadership": 50,
            "handling": 50, "reflexes": 50, "aerial": 50
        }))
        .expect("attributes")
    }

    fn player_with_potential(id: &str, potential: u8) -> Player {
        let mut player = Player::new(
            id.to_string(),
            "P".to_string(),
            "P".to_string(),
            "2000-01-01".to_string(),
            "GB".to_string(),
            Position::Midfielder,
            attributes(),
        );
        player.potential = potential;
        player
    }

    /// A game whose one player has potential 88 and whose youth report holds a prospect of 91.
    fn state_with_potentials() -> StateManager {
        let clock = ofm_core::clock::GameClock::new(Day::from_ymd(2033, 3, 1).unwrap().noon());
        let manager = domain::manager::Manager::new(
            "mgr".into(),
            "A".into(),
            "B".into(),
            "1980-01-01".into(),
            "England".into(),
        );
        let mut report = InboxMessage::new(
            "report-1".to_string(),
            "Youth".to_string(),
            "Body".to_string(),
            "Scout".to_string(),
            "2033-02-28".to_string(),
        );
        report.context.youth_prospects = Some(vec![player_with_potential("prospect-1", 91)]);
        let game = ofm_core::game::Game::new(
            clock,
            manager,
            vec![],
            vec![player_with_potential("player-1", 88)],
            vec![],
            vec![report],
        );
        let state = StateManager::new();
        state.set_game(game);
        state
    }

    fn player_potential(game: &serde_json::Value) -> u64 {
        game["players"][0]["potential"].as_u64().expect("a number")
    }

    fn prospect_potential(game: &serde_json::Value) -> u64 {
        game["messages"][0]["context"]["youth_prospects"][0]["potential"]
            .as_u64()
            .expect("a number")
    }

    /// Given a rival's contract, when both game dumps are requested,
    /// then only the explicit full-state dump carries either copy of his pay.
    #[test]
    fn the_sandbox_game_dump_hides_contract_wages() {
        let state = state_with_potentials();
        state
            .update_game(|game| {
                game.manager.team_id = Some("mine".into());
                let player = &mut game.players[0];
                player.team_id = Some("rival".into());
                player.stage_contract(None, Some("2035-06-30".into()), 14_321);
                player.open_initial_contract("2032-07-01", None).unwrap();
            })
            .unwrap();

        let reader = reader_game_state(&state).unwrap().game;
        let full = full_game_state(&state).unwrap().game;

        assert_eq!(reader["players"][0]["contract_end"], "2035-06-30");
        assert!(!reader.to_string().contains("14321"));
        assert_eq!(full["players"][0]["wage"], 14_321);
        assert_eq!(
            full["players"][0]["movement_history"][0]["contract"]["weekly_wage"],
            14_321
        );
    }

    /// Given a player worth 2,380,517 whom the club has not scouted
    /// When an agent asks for the game state
    /// Then it holds the range he falls in and nowhere his exact value
    #[test]
    fn the_agents_game_state_gives_a_strangers_value_as_a_range() {
        let state = state_with_a_stranger_worth(2_380_517);

        let reader = reader_game_state(&state).unwrap().game;

        assert_eq!(reader["players"][0]["market_value"], 2_000_000);
        assert_eq!(reader["players"][0]["market_value_to"], 3_000_000);
        assert!(!reader.to_string().contains("2380517"));
    }

    /// Given a player worth 2,380,517 whom the club has not scouted
    /// When the developers' dump is taken
    /// Then it holds the value itself
    #[test]
    fn the_developers_dump_keeps_a_strangers_exact_value() {
        let state = state_with_a_stranger_worth(2_380_517);

        let full = full_game_state(&state).unwrap().game;

        assert_eq!(full["players"][0]["market_value"], 2_380_517);
    }

    fn state_with_a_stranger_worth(value: u64) -> StateManager {
        let state = state_with_potentials();
        state
            .update_game(|game| game.players[0].market_value = value)
            .unwrap();
        state
    }

    /// Given a player of potential 88 and a youth prospect of 91
    /// When an agent asks for the game state
    /// Then both read 0: agents follow the knowledge rule, and no potential is a number.
    #[test]
    fn the_agents_game_state_carries_no_potential() {
        let state = state_with_potentials();

        let dump = reader_game_state(&state).expect("a dump").game;

        assert_eq!(player_potential(&dump), 0);
        assert_eq!(prospect_potential(&dump), 0);
    }

    /// Given the same game
    /// When the developers' dump is asked for
    /// Then it holds the truth, 88 and 91: the harness compares it with the saved game.
    #[test]
    fn the_developers_dump_keeps_the_true_potentials() {
        let state = state_with_potentials();

        let dump = full_game_state(&state).expect("a dump").game;

        assert_eq!(player_potential(&dump), 88);
        assert_eq!(prospect_potential(&dump), 91);
    }

    /// Given the same game
    /// When both dumps have been asked for
    /// Then the live game still holds 88 and 91: neither dump redacts the game itself.
    #[test]
    fn asking_for_either_dump_leaves_the_live_game_alone() {
        let state = state_with_potentials();

        reader_game_state(&state).expect("a dump");
        full_game_state(&state).expect("a dump");

        let (player, prospect) = state
            .get_game(|game| {
                (
                    game.players[0].potential,
                    game.messages[0]
                        .context
                        .youth_prospects
                        .as_ref()
                        .map(|prospects| prospects[0].potential),
                )
            })
            .expect("a game");
        assert_eq!((player, prospect), (88, Some(91)));
    }

    /// Given a match between two clubs that are not the agent's
    /// When the game dump and then that match's report are asked for
    /// Then the dump leaves the report out and the report's own tool gives it whole
    #[test]
    fn a_report_the_dump_leaves_out_is_read_on_its_own() {
        use domain::league::{CompactMatchReport, Fixture, League, MatchResult};
        let mut league = League::new("league".into(), "League".into(), 2033, &[]);
        league.fixtures = vec![Fixture {
            id: "f1".into(),
            home_team_id: "a".into(),
            away_team_id: "b".into(),
            result: Some(MatchResult {
                report: Some(CompactMatchReport {
                    total_minutes: 94,
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }];
        let state = state_with_potentials();
        state
            .update_game(|game| game.competitions = vec![league])
            .unwrap();

        let dump = reader_game_state(&state).expect("a dump").game;
        let result = &dump["competitions"][0]["fixtures"][0]["result"];
        assert_eq!(result["report"], serde_json::Value::Null);

        let read = match_report_of(&state, "league", "f1").expect("the report");
        assert_eq!(read.report["total_minutes"], 94);
        assert_eq!(
            match_report_of(&state, "league", "f2").err().as_deref(),
            Some("be.error.liveMatch.fixtureNotFound")
        );
    }
}

// ─── info_game_summary ──────────────────────────────────────────────────────

pub fn info_game_summary(ctx: Arc<McpContext>) -> Result<GameSummary, String> {
    let game = require_game(&ctx.state_manager)?;
    game_summary_from(&game)
}

fn game_summary_from(game: &Game) -> Result<GameSummary, String> {
    let team = user_team(game)?;
    let team_id = team.id.as_str();

    let league = game.user_league().map(|league| {
        let standings = league.sorted_standings();
        let standing = standings.iter().find(|s| s.team_id == team_id);
        let mut form = recent_form(league, team_id);
        form.reverse();
        LeagueSnapshot {
            position: standings
                .iter()
                .position(|s| s.team_id == team_id)
                .map_or(0, |i| i + 1),
            points: standing.map_or(0, |s| s.points),
            goal_difference: standing.map_or(0, |s| i64::from(s.goal_difference())),
            form: form.join("-"),
        }
    });

    let squad: Vec<&domain::player::Player> = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some(team_id))
        .collect();
    let average = |value: fn(&domain::player::Player) -> u8| {
        if squad.is_empty() {
            0.0
        } else {
            squad.iter().map(|p| f64::from(value(p))).sum::<f64>() / squad.len() as f64
        }
    };

    let next_match = game.user_next_scheduled_fixture().map(|fixture| {
        let at_home = fixture.home_team_id == team_id;
        let opponent_id = if at_home {
            &fixture.away_team_id
        } else {
            &fixture.home_team_id
        };
        NextMatch {
            opponent: team_name_of(game, opponent_id),
            at_home,
            date: fixture.date.clone(),
        }
    });

    let window = &game.season_context.transfer_window;
    let transfer_window = match window.status {
        domain::season::TransferWindowStatus::Open => {
            format!(
                "Open ({} days remaining)",
                window.days_remaining.unwrap_or(0)
            )
        }
        domain::season::TransferWindowStatus::Closed => "Closed".to_string(),
        _ => "Unknown".to_string(),
    };

    Ok(GameSummary {
        date: game.clock.today().to_english_padded(),
        manager_first_name: game.manager.first_name.clone(),
        manager_last_name: game.manager.last_name.clone(),
        team_name: team.name.clone(),
        season_phase: format!("{:?}", game.season_context.phase),
        transfer_window,
        league,
        balance: team.finance,
        wage_budget: team.wage_budget,
        transfer_budget: ofm_core::transfers::available_transfer_budget(game, team),
        avg_condition: average(|p| p.condition),
        avg_ovr: average(|p| p.ovr),
        injured: squad.iter().filter(|p| p.injury.is_some()).count(),
        squad_size: squad.len(),
        next_match,
        unread_messages: ofm_core::slices::inbox::unread_mail(&game.messages, game.clock.today())
            .unread,
    })
}

// ─── info_standings ─────────────────────────────────────────────────────────

/// The table of `competition_id`, or of the agent's own league when it names none: the same table
/// the screens show, last season's final one included.
pub fn info_standings(
    ctx: Arc<McpContext>,
    competition_id: Option<String>,
) -> Result<Standings, String> {
    standings_of(&ctx.state_manager, competition_id.as_deref())
}

fn standings_of(state: &StateManager, competition_id: Option<&str>) -> Result<Standings, String> {
    let game = require_game(state)?;
    let own_club = game.manager.team_id.as_deref();
    let league = match competition_id {
        Some(id) => league_by_id(&game, id)?,
        None => {
            let club = own_club.ok_or("be.error.noTeamAssigned")?;
            let own = require_league(&game)?;
            clubs_table_on_show(club, Some(own), &game.competitions, &game.edition_archive)
                .unwrap_or(own)
        }
    };
    let final_table = crate::commands::slices::get_final_table_internal(state, &league.id)?;
    let shown = final_table
        .as_ref()
        .map_or(league, |table| &table.competition);

    let rows = shown
        .sorted_standings()
        .iter()
        .enumerate()
        .map(|(i, s)| StandingRow {
            position: i + 1,
            team: game
                .teams
                .iter()
                .find(|t| t.id == s.team_id)
                .map_or_else(|| s.team_id.clone(), |t| t.name.clone()),
            is_your_team: own_club == Some(s.team_id.as_str()),
            played: s.played,
            won: s.won,
            drawn: s.drawn,
            lost: s.lost,
            goal_difference: i64::from(s.goal_difference()),
            points: s.points,
        })
        .collect();

    Ok(Standings {
        competition: shown.name.clone(),
        season: shown.season,
        is_last_seasons_final_table: final_table.is_some(),
        new_season_starts_on: final_table
            .as_ref()
            .map(|table| table.new_season_starts_on.clone()),
        rows,
    })
}

fn league_by_id<'a>(game: &'a Game, competition_id: &str) -> Result<&'a League, String> {
    let leagues = || {
        game.competitions_in_play()
            .iter()
            .filter(|competition| ofm_core::world::ladder::is_ladder_table(competition))
    };
    leagues()
        .find(|league| league.id == competition_id)
        .ok_or_else(|| {
            let known: Vec<String> = leagues()
                .map(|league| format!("{} ({})", league.id, league.name))
                .collect();
            format!(
                "No league has the id '{competition_id}'. Leagues: {}",
                known.join(", ")
            )
        })
}

// ─── game_is_finished ──────────────────────────────────────────────────────

pub fn game_is_finished(ctx: Arc<McpContext>) -> Result<GameStatus, String> {
    let game = require_game(&ctx.state_manager)?;

    // Game is "finished" if manager has no team (was fired)
    if game.manager.team_id.is_none() {
        return Ok(GameStatus::ManagerFired {});
    }

    // Or if the season is over, by the rule `season_advance` follows.
    Ok(game_status_for(
        crate::mcp_server::tools_impl::season::season_progress(&game),
    ))
}

fn game_status_for(progress: crate::mcp_server::tools_impl::season::SeasonProgress) -> GameStatus {
    use crate::mcp_server::tools_impl::season::SeasonProgress;
    match progress {
        SeasonProgress::Complete => GameStatus::AllFixturesCompleted {},
        SeasonProgress::OwnLeagueLeft(remaining_fixtures) => {
            GameStatus::InProgress { remaining_fixtures }
        }
        SeasonProgress::OtherDivisionsStillPlaying => GameStatus::OtherDivisionsStillPlaying {},
        SeasonProgress::NoLeague => GameStatus::NoLeagueYet {},
    }
}

#[cfg(test)]
mod game_status_tests {
    use super::game_status_for;
    use crate::mcp_server::tools_impl::season::SeasonProgress;
    use mcp_results::info::GameStatus;

    /// Given each reading of where the season stands
    /// When `game_is_finished` reports it
    /// Then a finished season is "all fixtures completed", a season waiting on another division is
    ///      in progress for that reason, a count is passed through, and no league is "no league yet"
    #[test]
    fn game_is_finished_reports_each_reading_of_the_season() {
        assert_eq!(
            game_status_for(SeasonProgress::Complete),
            GameStatus::AllFixturesCompleted {}
        );
        assert_eq!(
            game_status_for(SeasonProgress::OtherDivisionsStillPlaying),
            GameStatus::OtherDivisionsStillPlaying {}
        );
        assert_eq!(
            game_status_for(SeasonProgress::OwnLeagueLeft(3)),
            GameStatus::InProgress {
                remaining_fixtures: 3
            }
        );
        assert_eq!(
            game_status_for(SeasonProgress::NoLeague),
            GameStatus::NoLeagueYet {}
        );
    }
}

#[cfg(test)]
mod competition_mirror_tests {
    use super::{
        fixtures_from, game_summary_from, match_preview_from, season_context_from, standings_of,
        team_profile_in,
    };
    use crate::mcp_server::tools_impl::helpers::require_league;
    use crate::mcp_server::tools_impl::testkit::McpTestApp;
    use domain::date::Day;
    use domain::league::{
        CompetitionType, Fixture, FixtureCompetition, FixtureStatus, League, MatchResult,
        StandingEntry,
    };
    use domain::manager::{Manager, ManagerCareerEntry};
    use domain::team::Team;
    use mcp_results::info::{FixtureRow, MatchPreview, NextMatch};
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;

    fn team(id: &str, name: &str) -> Team {
        Team::new(
            id.to_string(),
            name.to_string(),
            name[..3].to_string(),
            "England".to_string(),
            "London".to_string(),
            "Ground".to_string(),
            20_000,
        )
    }

    fn scheduled(id: &str, date: &str, home: &str, away: &str) -> Fixture {
        Fixture {
            id: id.to_string(),
            date: date.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            status: FixtureStatus::Scheduled,
            ..Default::default()
        }
    }

    /// The manager of Alpha FC on 15 June 2025: a league match next week in the mirror, a cup
    /// tie tomorrow in competitions.
    fn game_with_cup_tomorrow() -> Game {
        let clock = GameClock::new(Day::from_ymd(2025, 6, 15).unwrap().noon());
        let mut manager = Manager::new(
            "mgr".to_string(),
            "A".to_string(),
            "B".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("alpha".to_string());
        let mut league = League::new(
            "league1".to_string(),
            "First Division".to_string(),
            2036,
            &["alpha".to_string(), "beta".to_string()],
        );
        league.standings = vec![
            StandingEntry {
                team_id: "alpha".to_string(),
                points: 10,
                ..StandingEntry::new("alpha".to_string())
            },
            StandingEntry::new("beta".to_string()),
        ];
        league.fixtures = vec![scheduled("league-week", "2025-06-22", "alpha", "beta")];
        let mut cup = League::new(
            "cup1".to_string(),
            "Cup".to_string(),
            1,
            &["alpha".to_string(), "gamma".to_string()],
        );
        cup.kind = CompetitionType::Cup;
        cup.fixtures = vec![scheduled("cup-tie", "2025-06-16", "gamma", "alpha")];
        let mut game = Game::new(
            clock,
            manager,
            vec![
                team("alpha", "Alpha FC"),
                team("beta", "Beta FC"),
                team("gamma", "Gamma FC"),
            ],
            vec![],
            vec![],
            vec![],
        );
        game.league = Some(cup.clone());
        game.competitions = vec![league, cup];
        game
    }

    /// The same game with the league renewed the evening it ended: Beta FC won its 2035 season.
    fn game_with_the_league_renewed() -> Game {
        let mut game = game_with_cup_tomorrow();
        let league = &mut game.competitions[0];
        for row in &mut league.standings {
            *row = StandingEntry::new(row.team_id.clone());
        }
        let mut winners = StandingEntry::new("beta".to_string());
        winners.record_result(2, 0);
        let mut runners_up = StandingEntry::new("alpha".to_string());
        runners_up.record_result(0, 2);
        game.edition_archive = vec![domain::edition_archive::CompletedEdition {
            competition_id: "league1".to_string(),
            season: 2035,
            completed_on: "2025-06-14".to_string(),
            champion_id: "beta".to_string(),
            participant_ids: vec!["alpha".to_string(), "beta".to_string()],
            standings: vec![winners, runners_up],
            groups: vec![],
            knockout_rounds: vec![],
            fixtures: vec![],
        }]
        .into();
        game
    }

    /// Given a league renewed the evening its season ended
    /// When an agent asks for its table by id, and for its own league's
    /// Then both are last season's final table, marked as such, with the new season's first day
    #[test]
    fn the_standings_of_a_renewed_league_are_last_seasons_final_table() {
        let app = McpTestApp::with_game(game_with_the_league_renewed());

        let by_id = standings_of(&app.ctx.state_manager, Some("league1")).unwrap();
        let own = standings_of(&app.ctx.state_manager, None).unwrap();

        assert_eq!(by_id, own);
        assert_eq!(
            (by_id.season, by_id.rows[0].team.as_str()),
            (2035, "Beta FC")
        );
        assert!(by_id.is_last_seasons_final_table);
        assert_eq!(by_id.new_season_starts_on.as_deref(), Some("2025-06-22"));
        assert!(
            by_id
                .to_string()
                .contains("Last season's final table. The new season starts on 2025-06-22."),
            "{by_id}"
        );
    }

    /// Given a club that changed division the evening its league ended
    /// When its agent asks for the table without naming a league
    /// Then it is the final table of the league the club finished in, with the club's row marked
    #[test]
    fn the_own_standings_of_a_promoted_club_are_the_league_it_finished_in() {
        let mut game = game_with_the_league_renewed();
        game.competitions[0].participant_ids = vec!["beta".to_string(), "delta".to_string()];
        game.competitions[0].standings = vec![
            StandingEntry::new("beta".to_string()),
            StandingEntry::new("delta".to_string()),
        ];
        let mut above = League::new(
            "league0".to_string(),
            "Top Division".to_string(),
            2036,
            &["alpha".to_string(), "gamma".to_string()],
        );
        above.fixtures = vec![scheduled("top-week", "2025-06-22", "alpha", "gamma")];
        game.competitions.insert(0, above);
        let app = McpTestApp::with_game(game);

        let table = standings_of(&app.ctx.state_manager, None).unwrap();

        assert_eq!(
            (table.competition.as_str(), table.season),
            ("First Division", 2035)
        );
        assert!(table.rows.iter().any(|row| row.is_your_team));
    }

    /// Given a league in the middle of its season
    /// When an agent asks for its table
    /// Then it is the league's own, with no mark and no date
    #[test]
    fn the_standings_of_a_league_under_way_carry_no_mark() {
        let mut game = game_with_the_league_renewed();
        game.competitions[0].fixtures[0].status = FixtureStatus::Completed;
        let app = McpTestApp::with_game(game);

        let table = standings_of(&app.ctx.state_manager, Some("league1")).unwrap();

        assert_eq!(
            (table.season, table.is_last_seasons_final_table),
            (2036, false)
        );
        assert_eq!(table.new_season_starts_on, None);
        assert!(!table.to_string().contains("final table"), "{table}");
    }

    /// Given a career with one league and a cup
    /// When an agent asks for the table of an id no league has
    /// Then it is told the leagues there are
    #[test]
    fn the_standings_of_an_unknown_league_name_the_leagues_there_are() {
        let app = McpTestApp::with_game(game_with_cup_tomorrow());

        let refusal = standings_of(&app.ctx.state_manager, Some("cup1")).unwrap_err();

        assert!(
            refusal.ends_with("Leagues: league1 (First Division)"),
            "{refusal}"
        );
    }

    /// Given a save from before competitions, whose only league is the legacy copy
    /// When an agent asks for that league's table by id
    /// Then it gets it
    #[test]
    fn the_standings_of_an_old_saves_only_league_can_be_asked_for_by_id() {
        let mut game = game_with_cup_tomorrow();
        game.league = Some(game.competitions[0].clone());
        game.competitions.clear();
        let app = McpTestApp::with_game(game);

        let table = standings_of(&app.ctx.state_manager, Some("league1")).unwrap();

        assert_eq!(table.rows[0].team, "Alpha FC");
    }

    /// Given an offset crossing midnight, when reading the game summary, then the UTC day is padded.
    #[test]
    fn the_game_summary_shows_the_padded_utc_day() {
        let mut game = game_with_cup_tomorrow();
        game.clock = GameClock::new("2025-06-02T00:15:00+01:00".parse().unwrap());
        assert_eq!(game_summary_from(&game).unwrap().date, "01 June 2025");
    }

    /// Given a club that spent 300,000 of its 500,000 limit, when the agent
    /// reads the summary, then the transfer budget shows 200,000 available.
    #[test]
    fn the_game_summary_reports_unspent_transfer_room() {
        use ofm_core::finances::{post, CashKind};

        let mut game = game_with_cup_tomorrow();
        game.teams[0].transfer_budget = 500_000;
        let today = game.clock.today();
        post(
            &mut game,
            "alpha",
            -300_000,
            CashKind::TransferFeeOut,
            today,
        )
        .unwrap();

        let summary = game_summary_from(&game).unwrap();

        assert_eq!(summary.transfer_budget, 200_000);
    }

    /// Given a cup sitting in the legacy mirror and the user's domestic league in competitions
    /// When an agent reads the game summary
    /// Then the next match is the cup tie tomorrow, and the table is the domestic league
    #[test]
    fn the_game_summary_next_match_is_the_cup_tie_not_the_mirrored_league() {
        let summary = game_summary_from(&game_with_cup_tomorrow()).expect("a club");

        assert_eq!(
            summary.next_match,
            Some(NextMatch {
                opponent: "Gamma FC".to_string(),
                at_home: false,
                date: "2025-06-16".to_string(),
            })
        );
        let league = summary.league.expect("the domestic table");
        assert_eq!(league.position, 1);
        assert_eq!(league.points, 10);
    }

    /// Given the domestic league sitting in the mirror (next week vs Beta) and a cup tie tomorrow
    /// When an agent reads the game summary
    /// Then the next match is the cup: a scan of the mirror alone would pick next week's league
    #[test]
    fn the_game_summary_chooses_tomorrows_cup_over_next_weeks_mirrored_league() {
        let mut game = game_with_cup_tomorrow();
        game.league = game.user_league().cloned();
        let summary = game_summary_from(&game).expect("a club");

        assert_eq!(
            summary.next_match,
            Some(NextMatch {
                opponent: "Gamma FC".to_string(),
                at_home: false,
                date: "2025-06-16".to_string(),
            })
        );
    }

    /// Given a cup sitting in the legacy mirror and the user's domestic league in competitions
    /// When the user's league is required
    /// Then it is the domestic league, never the cup
    #[test]
    fn require_league_reads_the_users_league_not_a_cup_in_the_mirror() {
        let game = game_with_cup_tomorrow();

        let league = require_league(&game).expect("the domestic league");

        assert_eq!(league.id, "league1");
        assert_eq!(league.season, 2036);
    }

    /// Given a cup tie tomorrow in competitions and the domestic league sitting in the mirror
    /// When the match preview is asked
    /// Then it is the cup tie: a scan of the mirror alone would pick the later league match
    #[test]
    fn the_match_preview_is_the_earliest_fixture_in_any_competition() {
        let mut game = game_with_cup_tomorrow();
        let league = game.user_league().cloned();
        game.league = league;
        let preview = match_preview_from(&game).expect("a club");

        match preview {
            MatchPreview::Upcoming {
                opponent,
                at_home,
                date,
                ..
            } => {
                assert_eq!(opponent, "Gamma FC");
                assert!(!at_home);
                assert_eq!(date, "2025-06-16");
            }
            MatchPreview::NoUpcomingFixtures {} => panic!("the cup tie is tomorrow"),
        }
    }

    /// Alpha FC with six league results: lost, won, drew, won, lost, won, oldest first.
    fn game_with_six_results() -> Game {
        let mut game = game_with_cup_tomorrow();
        let results = [(0, 1), (2, 0), (1, 1), (3, 1), (0, 2), (1, 0)];
        for (day, (ours, theirs)) in (1..).zip(results) {
            game.competitions[0].fixtures.push(completed(
                &format!("played-{day}"),
                &format!("2025-06-0{day}"),
                "alpha",
                "beta",
                ours,
                theirs,
            ));
        }
        game
    }

    /// Given a club with six league results
    /// When an agent reads the game summary
    /// Then its form is the last five, oldest first
    #[test]
    fn the_game_summary_form_is_the_last_five_oldest_first() {
        let summary = game_summary_from(&game_with_six_results()).expect("a club");

        assert_eq!(summary.league.expect("the table").form, "W-D-W-L-W");
    }

    /// Given a club with six league results
    /// When an agent reads that club's profile
    /// Then its form is the last five, newest first, and its place is that of its league table
    #[test]
    fn a_team_profile_form_is_the_last_five_newest_first() {
        let state = ofm_core::state::StateManager::new();
        state.set_game(game_with_six_results());

        let profile = team_profile_in(&state, "alpha".to_string()).expect("the club");

        assert_eq!(profile.recent_form.as_deref(), Some("W L W D W"));
        let league = profile.league.expect("its table");
        assert_eq!((league.position, league.points), (1, 10));
    }

    /// Given a club whose first match was moved and played last, keeping its place in the list
    /// When an agent reads the summary and the profile
    /// Then the form has it as the latest result
    #[test]
    fn a_moved_match_counts_in_the_form_from_the_day_it_was_played() {
        let mut game = game_with_six_results();
        let moved = game.competitions[0]
            .fixtures
            .iter_mut()
            .find(|fixture| fixture.id == "played-1")
            .expect("the first result, a defeat");
        moved.date = "2025-06-09".to_string();

        let summary = game_summary_from(&game).expect("a club");
        let state = ofm_core::state::StateManager::new();
        state.set_game(game);
        let profile = team_profile_in(&state, "alpha".to_string()).expect("the club");

        assert_eq!(summary.league.expect("the table").form, "D-W-L-W-L");
        assert_eq!(profile.recent_form.as_deref(), Some("L W L W D"));
    }

    /// Given a club that has played nothing
    /// When an agent reads its profile
    /// Then it has no form, rather than an empty one
    #[test]
    fn a_team_profile_without_results_has_no_form() {
        let state = ofm_core::state::StateManager::new();
        state.set_game(game_with_cup_tomorrow());

        let profile = team_profile_in(&state, "alpha".to_string()).expect("the club");

        assert_eq!(profile.recent_form, None);
    }

    /// Given a save from before competitions, whose only league is the legacy copy
    /// When an agent reads a club's profile
    /// Then its place comes from that copy
    #[test]
    fn a_team_profile_reads_the_legacy_league_of_an_old_save() {
        let mut game = game_with_cup_tomorrow();
        game.league = Some(game.competitions[0].clone());
        game.competitions.clear();
        let state = ofm_core::state::StateManager::new();
        state.set_game(game);

        let profile = team_profile_in(&state, "alpha".to_string()).expect("the club");

        assert_eq!(profile.league.expect("its table").position, 1);
    }

    /// Given one unread message from today, one read and one dated next week, which the inbox does
    ///       not list yet
    /// When an agent reads the game summary
    /// Then it counts one unread message, the one `inbox_get_messages` would show
    #[test]
    fn the_game_summary_counts_only_unread_mail_the_inbox_lists() {
        let mut game = game_with_cup_tomorrow();
        let mail = |id: &str, date: &str, read: bool| {
            let mut message = domain::message::InboxMessage::new(
                id.to_string(),
                "Subject".to_string(),
                "Body".to_string(),
                "Sender".to_string(),
                date.to_string(),
            );
            message.read = read;
            message
        };
        game.messages = vec![
            mail("today", "2025-06-15", false),
            mail("read", "2025-06-14", true),
            mail("next-week", "2025-06-22", false),
        ];

        let summary = game_summary_from(&game).expect("a club");

        assert_eq!(summary.unread_messages, 1);
    }

    /// Given a league match next week and a cup tie tomorrow, in two competitions
    /// When an agent asks for its fixtures
    /// Then both are listed by date, each naming its competition
    #[test]
    fn the_fixtures_list_the_cup_tie_and_the_league_match_by_date() {
        let fixtures = fixtures_from(&game_with_cup_tomorrow()).expect("a club in a league");

        let listed: Vec<(&str, &str, &str)> = fixtures
            .upcoming
            .iter()
            .map(|row| {
                (
                    row.date.as_str(),
                    row.competition.as_str(),
                    row.matchup.as_str(),
                )
            })
            .collect();
        assert_eq!(
            listed,
            [
                ("2025-06-16", "Cup", "Gamma FC vs Alpha FC"),
                ("2025-06-22", "First Division", "Alpha FC vs Beta FC"),
            ]
        );
        assert!(fixtures.recent.is_empty());
    }

    /// Given five league results and a cup result between the last two of them
    /// When an agent asks for its fixtures
    /// Then the last five results are listed newest first, the cup result in its place, and the
    ///      oldest is left out
    #[test]
    fn the_recent_results_are_the_last_five_across_competitions() {
        let mut game = game_with_cup_tomorrow();
        for day in ["01", "03", "05", "07", "11"] {
            game.competitions[0].fixtures.push(completed(
                &format!("league-{day}"),
                &format!("2025-06-{day}"),
                "alpha",
                "beta",
                1,
                0,
            ));
        }
        game.competitions[1].fixtures.push(completed(
            "cup-09",
            "2025-06-09",
            "gamma",
            "alpha",
            0,
            3,
        ));

        let fixtures = fixtures_from(&game).expect("a club in a league");

        let listed: Vec<(&str, &str)> = fixtures
            .recent
            .iter()
            .map(|row| (row.date.as_str(), row.competition.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("2025-06-11", "First Division"),
                ("2025-06-09", "Cup"),
                ("2025-06-07", "First Division"),
                ("2025-06-05", "First Division"),
                ("2025-06-03", "First Division"),
            ]
        );
        assert_eq!(fixtures.recent[1].score.as_deref(), Some("0 - 3"));
    }

    /// Given a preseason friendly to come and one already played, both held by the club's league,
    ///       which is where the game keeps them
    /// When an agent asks for its fixtures
    /// Then both read "Friendly", and the league match beside them keeps the league's name
    #[test]
    fn a_preseason_friendly_is_not_called_a_league_match() {
        let mut game = game_with_cup_tomorrow();
        let friendly = |fixture: Fixture| Fixture {
            competition: FixtureCompetition::Friendly,
            competition_id: String::new(),
            matchday: 0,
            ..fixture
        };
        game.competitions[0].fixtures.extend([
            friendly(completed("f1", "2025-06-10", "alpha", "beta", 2, 1)),
            friendly(scheduled("f2", "2025-06-18", "beta", "alpha")),
        ]);

        let fixtures = fixtures_from(&game).expect("a club in a league");

        let named = |rows: &[FixtureRow]| -> Vec<(String, String)> {
            rows.iter()
                .map(|row| (row.date.clone(), row.competition.clone()))
                .collect()
        };
        let row = |date: &str, competition: &str| (date.to_string(), competition.to_string());
        assert_eq!(named(&fixtures.recent), [row("2025-06-10", "Friendly")]);
        assert_eq!(
            named(&fixtures.upcoming),
            [
                row("2025-06-16", "Cup"),
                row("2025-06-18", "Friendly"),
                row("2025-06-22", "First Division"),
            ]
        );
    }

    /// Given a cup named by a key only the career's package has English text for, and a league
    ///       named by one of the game's own keys that the package also gives a text
    /// When an agent asks for its fixtures
    /// Then the cup reads as the package names it, and the league as the game does
    #[test]
    fn a_cup_is_named_by_its_packages_own_translation() {
        let mut game = game_with_cup_tomorrow();
        game.competitions[0].name_key = Some("season.friendly".to_string());
        game.competitions[1].name_key = Some("myPack.cups.open".to_string());
        game.extra_translations.insert(
            "en".to_string(),
            serde_json::json!({
                "myPack": { "cups": { "open": "The Open Cup" } },
                "season": { "friendly": "The package's text" }
            }),
        );

        let fixtures = fixtures_from(&game).expect("a club in a league");

        let names: Vec<&str> = fixtures
            .upcoming
            .iter()
            .map(|row| row.competition.as_str())
            .collect();
        assert_eq!(names, ["The Open Cup", "Friendly"]);
    }

    /// Given a competition named by a package's own `tierDivision` key, with no tier to put in it
    /// When an agent asks for its fixtures
    /// Then it reads the stored name, as on the screens, not the template
    #[test]
    fn a_packages_tier_template_is_not_used_without_a_tier() {
        let mut game = game_with_cup_tomorrow();
        game.competitions[1].name_key = Some("myPack.tierDivision".to_string());
        let stored = game.competitions[1].name.clone();
        game.extra_translations.insert(
            "en".to_string(),
            serde_json::json!({ "myPack": { "tierDivision": "Division {{tier}}" } }),
        );

        let fixtures = fixtures_from(&game).expect("a club in a cup");

        assert_eq!(fixtures.upcoming[0].competition, stored);
    }

    /// Given a cup named by a key its package has text for in `en-us`, as `translations.en-US.json`
    ///       is kept, and in German
    /// When an agent asks for its fixtures, before and after the package also has plain English
    /// Then it reads the American text, and then the plain one
    #[test]
    fn a_packages_regional_english_is_english() {
        let mut game = game_with_cup_tomorrow();
        game.competitions[1].name_key = Some("myPack.open".to_string());
        let text = |name: &str| serde_json::json!({ "myPack": { "open": name } });
        let cup_name = |game: &Game| {
            let fixtures = fixtures_from(game).expect("a club in a cup");
            fixtures.upcoming[0].competition.clone()
        };
        game.extra_translations
            .insert("de".to_string(), text("Der Pokal"));
        game.extra_translations
            .insert("en-us".to_string(), text("The US Open Cup"));

        assert_eq!(cup_name(&game), "The US Open Cup");

        game.extra_translations
            .insert("en".to_string(), text("The Open Cup"));
        assert_eq!(cup_name(&game), "The Open Cup");
    }

    fn package_league() -> Game {
        let mut game = game_with_cup_tomorrow();
        let league = &mut game.competitions[0];
        league.name = "Division Two".into();
        league.name_key = Some("emerald.second".into());
        league.season = 2030;
        game.extra_translations.insert(
            "en".into(),
            serde_json::json!({ "emerald": { "second": "Emerald League {{year}}" } }),
        );
        game
    }

    fn read_after_rollover(
        mut game: Game,
        article: domain::news::NewsArticle,
    ) -> mcp_results::info::NewsItem {
        game.competitions[0].season = 2031;
        game.clock.current_date = Day::from_ymd(2031, 1, 1).unwrap().noon();
        game.news = vec![article];
        let app = McpTestApp::with_game(game);
        let news = super::info_news(app.ctx.clone()).unwrap();
        news.articles.into_iter().next().expect("a visible article")
    }

    /// Given a report that names its competition, when read the next season,
    /// then both the headline and body use the package name for the match season.
    #[test]
    fn a_match_report_names_the_package_competition_for_the_saved_season() {
        use ofm_core::news::{
            match_report_article, MatchReportFacts, ReportCompetition, ReportSide,
        };

        let game = package_league();
        let competition = &game.competitions[0];
        let report = match_report_article(&MatchReportFacts {
            fixture_id: "final",
            competition: ReportCompetition {
                kind: FixtureCompetition::Cup,
                name: &competition.name,
                name_key: competition.name_key.as_deref(),
                country_id: None,
                season: competition.season,
            },
            date: "2030-05-20",
            matchday: 1,
            home: ReportSide {
                team_id: "alpha",
                name: "Alpha",
                goals: 0,
                scorers: &[],
            },
            away: ReportSide {
                team_id: "beta",
                name: "Beta",
                goals: 0,
                scorers: &[],
            },
            abandonment: None,
        });

        let item = read_after_rollover(game, report);

        assert_eq!(
            item.headline,
            "Alpha 0 - 0 Beta: Match report (Emerald League 2030)"
        );
        assert_eq!(
            item.body,
            "Emerald League 2030: the match ended Alpha 0 - 0 Beta."
        );
    }

    /// Given a preview of a package league, when read after rollover,
    /// then it names the edition that was about to start.
    #[test]
    fn a_preview_names_the_package_league_for_the_saved_season() {
        let game = package_league();
        let division = ofm_core::news::PreviewDivision::from(&game.competitions[0]);
        let preview = ofm_core::news::season_preview_article(&division, &[], "2030-01-01");

        let item = read_after_rollover(game, preview);

        assert!(item
            .body
            .starts_with("Emerald League 2030 is set to kick off"));
    }

    /// Given a package with only German text, when its preview is read in English,
    /// then the league keeps its stored name.
    #[test]
    fn a_preview_without_package_english_keeps_the_stored_name() {
        let mut game = package_league();
        game.extra_translations.clear();
        game.extra_translations.insert(
            "de".into(),
            serde_json::json!({ "emerald": { "second": "Smaragdliga {{year}}" } }),
        );
        let division = ofm_core::news::PreviewDivision::from(&game.competitions[0]);
        let preview = ofm_core::news::season_preview_article(&division, &[], "2030-01-01");

        let item = read_after_rollover(game, preview);

        assert!(item.body.starts_with("Division Two is set to kick off"));
    }

    /// Given awards in a package league, when read after rollover,
    /// then the details name the edition in which the award was won.
    #[test]
    fn award_details_name_the_package_league_for_the_finished_season() {
        use ofm_core::season_awards::{AwardEntry, SeasonAwards};

        let game = package_league();
        let awards = SeasonAwards {
            golden_boot: vec![AwardEntry {
                player_name: "Jo Doe".into(),
                team_name: "Alpha".into(),
                value: 18.0,
                ..Default::default()
            }],
            ..Default::default()
        };
        let article =
            ofm_core::news::season_awards_article(&awards, &game.competitions[0], "2030-05-20")
                .expect("a Golden Boot winner");

        let item = read_after_rollover(game, article);

        assert_eq!(item.details["competition"], "Emerald League 2030");
    }

    /// Given a club that plays in a cup and in no league
    /// When an agent asks for its fixtures
    /// Then the cup tie is listed, as on the schedule screen, not refused for want of a table
    #[test]
    fn a_club_with_no_league_is_told_its_cup_ties() {
        let mut game = game_with_cup_tomorrow();
        game.competitions.remove(0);

        let fixtures = fixtures_from(&game).expect("a club in a cup");

        assert_eq!(fixtures.upcoming.len(), 1);
        assert_eq!(fixtures.upcoming[0].competition, "Cup");
    }

    /// Given a manager with no club
    /// When an agent asks for its fixtures
    /// Then it is told so, rather than given an empty list
    #[test]
    fn an_unemployed_manager_has_no_fixtures_to_list() {
        let mut game = game_with_cup_tomorrow();
        game.manager.team_id = None;

        assert_eq!(fixtures_from(&game).unwrap_err(), "be.error.noTeamAssigned");
    }

    /// Given a club with a cup tie tomorrow, in a cup the career does not follow
    /// When an agent asks for its fixtures
    /// Then the tie is listed with the league's match, as on the schedule screen: it is the club's
    #[test]
    fn the_fixtures_name_a_cup_the_career_does_not_follow() {
        let mut game = game_with_cup_tomorrow();
        game.followed_competition_ids = vec!["league1".to_string()];

        let fixtures = fixtures_from(&game).expect("a club in a league");

        let listed: Vec<&str> = fixtures
            .upcoming
            .iter()
            .map(|row| row.competition.as_str())
            .collect();
        assert_eq!(listed, ["Cup", "First Division"]);
    }

    /// Given a cup tie between two other clubs
    /// When an agent asks for its fixtures
    /// Then it is not listed: the reply holds the club's own matches only
    #[test]
    fn the_fixtures_leave_out_other_clubs_matches() {
        let mut game = game_with_cup_tomorrow();
        game.competitions[1].fixtures = vec![scheduled("others", "2025-06-16", "gamma", "beta")];

        let fixtures = fixtures_from(&game).expect("a club in a league");

        assert_eq!(fixtures.upcoming.len(), 1);
        assert_eq!(fixtures.upcoming[0].date, "2025-06-22");
    }

    /// Given a national side with the same ID as my club, when I list fixtures,
    /// then only the club match is listed.
    #[test]
    fn a_national_team_match_is_not_listed_as_the_clubs() {
        let mut game = game_with_cup_tomorrow();
        game.competitions[1].kind = CompetitionType::InternationalNation;
        game.competitions[1].fixtures[0].competition = FixtureCompetition::InternationalNation;

        let fixtures = fixtures_from(&game).expect("a club in a league");

        assert_eq!(fixtures.upcoming.len(), 1);
        assert_eq!(fixtures.upcoming[0].date, "2025-06-22");
    }

    /// Given a fixture marked InProgress, when I list fixtures, then it has no IDs for a new start.
    #[test]
    fn a_match_in_progress_gets_no_start_ids() {
        let mut game = game_with_cup_tomorrow();
        let fixture = &mut game.competitions[1].fixtures[0];
        fixture.date = "2025-06-15".into();
        fixture.status = FixtureStatus::InProgress;

        let list = serde_json::to_value(fixtures_from(&game).unwrap()).unwrap();

        let row = &list["upcoming"][0];
        assert_eq!(row["date"], "2025-06-15");
        assert!(row.get("competition_id").is_none());
        assert!(row.get("fixture_id").is_none());
        assert!(list["upcoming"][1]["fixture_id"].is_string());
    }

    /// Given a generated second division, whose stored name is a template
    /// When an agent asks for its fixtures
    /// Then the row names it with its country, as the screen does
    #[test]
    fn a_generated_division_is_named_with_its_country() {
        let mut game = game_with_cup_tomorrow();
        game.competitions[0].name_key = Some("tournaments.competitions.secondDivision".to_string());
        game.competitions[0].country_id = Some("DE".to_string());

        let fixtures = fixtures_from(&game).expect("a club in a league");

        assert_eq!(fixtures.upcoming[1].competition, "Germany Second Division");
    }

    /// Given a sacked manager whose last club still contests a 2036 league in competitions
    /// When the season context is asked
    /// Then the season is 2036, the followed division, not 0 from user_league with no club
    #[test]
    fn the_season_number_follows_the_last_club_after_a_sacking() {
        let mut game = game_with_cup_tomorrow();
        game.manager.career_history.push(ManagerCareerEntry::open(
            "alpha".to_string(),
            "Alpha FC".to_string(),
            "2024-07-01".to_string(),
        ));
        game.manager.fire("2025-06-01");

        let context = season_context_from(&game);

        assert_eq!(context.season, 2036);
    }

    fn completed(
        id: &str,
        date: &str,
        home: &str,
        away: &str,
        home_goals: u8,
        away_goals: u8,
    ) -> Fixture {
        Fixture {
            id: id.to_string(),
            date: date.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals,
                away_goals,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// Given a cup tie tomorrow against a club from another division, and that club's last result
    ///       a 2-0 win in its own league
    /// When the match preview is asked
    /// Then the opponent's form is that win, and their position is first in their table
    #[test]
    fn the_match_preview_reads_a_cup_opponents_form_from_their_own_league() {
        let mut game = game_with_cup_tomorrow();
        let league = game.user_league().cloned();
        game.league = league;
        let mut their_league = League::new(
            "league2".to_string(),
            "Second Division".to_string(),
            2036,
            &["gamma".to_string(), "delta".to_string()],
        );
        their_league.standings = vec![
            StandingEntry {
                team_id: "gamma".to_string(),
                points: 15,
                ..StandingEntry::new("gamma".to_string())
            },
            StandingEntry::new("delta".to_string()),
        ];
        their_league.fixtures = vec![completed("gamma-win", "2025-06-08", "gamma", "delta", 2, 0)];
        game.competitions.push(their_league);

        let preview = match_preview_from(&game).expect("a club");

        match preview {
            MatchPreview::Upcoming {
                opponent_form,
                opponent_position,
                ..
            } => {
                assert_eq!(opponent_form, "W");
                assert_eq!(opponent_position, 1);
            }
            MatchPreview::NoUpcomingFixtures {} => panic!("the cup tie is tomorrow"),
        }
    }
}

// ─── info_fixtures ─────────────────────────────────────────────────────────

/// How many results `info_fixtures` lists; the matches to come are the club's own season.
const RECENT_RESULTS: usize = 5;

pub fn info_fixtures<R: tauri::Runtime>(ctx: Arc<McpContext<R>>) -> Result<Fixtures, String> {
    let game = require_game(&ctx.state_manager)?;
    fixtures_from(&game)
}

/// The club's matches in every competition it plays in, as the schedule screen has them.
fn fixtures_from(game: &Game) -> Result<Fixtures, String> {
    user_team(game)?;
    let today = game.clock.today().to_iso();

    let (past, to_come): (Vec<_>, Vec<_>) = game
        .user_fixtures()
        .into_iter()
        .partition(|(_, fixture)| fixture.status == FixtureStatus::Completed);
    let row = |(competition, fixture): (&League, &Fixture)| fixture_row(game, competition, fixture);

    Ok(Fixtures {
        upcoming: to_come
            .into_iter()
            .filter(|(_, fixture)| fixture.date >= today)
            .map(row)
            .collect(),
        recent: past
            .into_iter()
            .rev()
            .take(RECENT_RESULTS)
            .map(row)
            .collect(),
    })
}

fn fixture_row(game: &Game, competition: &League, f: &Fixture) -> FixtureRow {
    // match_start resolves the holding competition first. A friendly can have a blank
    // competition_id of its own even though the league holds it.
    let scheduled = f.status == FixtureStatus::Scheduled;
    FixtureRow {
        date: f.date.clone(),
        competition: backend_text::fixture_competition(game, competition, f),
        competition_id: scheduled.then(|| competition.id.clone()),
        fixture_id: scheduled.then(|| f.id.clone()),
        score: f
            .result
            .as_ref()
            .filter(|_| f.status == FixtureStatus::Completed)
            .map(|r| format!("{} - {}", r.home_goals, r.away_goals)),
        matchup: format!(
            "{} vs {}",
            team_name_of(game, &f.home_team_id),
            team_name_of(game, &f.away_team_id)
        ),
        matchday: f.matchday,
        rescheduled_from: f
            .postponement
            .as_ref()
            .map(|postponement| postponement.original_date.clone()),
    }
}

#[cfg(test)]
mod fixture_row_tests {
    use super::*;
    use domain::date::Day;
    use domain::league::{Postponement, RescheduleReason};

    fn game() -> ofm_core::game::Game {
        let clock = ofm_core::clock::GameClock::new(Day::from_ymd(2033, 3, 1).unwrap().noon());
        let manager = domain::manager::Manager::new(
            "mgr".into(),
            "A".into(),
            "B".into(),
            "1980-01-01".into(),
            "England".into(),
        );
        ofm_core::game::Game::new(clock, manager, vec![], vec![], vec![], vec![])
    }

    /// Given a moved fixture, when the MCP fixtures row is built, then it carries the original date.
    #[test]
    fn a_moved_fixture_row_names_its_original_date() {
        let moved = Fixture {
            postponement: Some(Postponement {
                original_date: "2033-03-01".into(),
                reason: RescheduleReason::CupTie,
            }),
            date: "2033-03-08".into(),
            ..Default::default()
        };
        assert_eq!(
            fixture_row(&game(), &League::default(), &moved)
                .rescheduled_from
                .as_deref(),
            Some("2033-03-01")
        );
        assert_eq!(
            fixture_row(&game(), &League::default(), &Fixture::default()).rescheduled_from,
            None
        );
    }
}

// ─── info_player_profile ────────────────────────────────────────────────────

pub fn info_player_profile<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    player_id: String,
) -> Result<PlayerProfile, String> {
    ctx.state_manager
        .get_game(|game| player_profile_in(game, &player_id))
        .ok_or("be.error.noActiveGameSession")?
}

/// A profile can include several buyers for our player. For a target elsewhere only
/// the negotiation the bid panel would resume belongs to us.
fn profile_negotiations(
    game: &Game,
    player: &domain::player::Player,
) -> Result<Vec<TransferNegotiation>, String> {
    let Some(club) = game.manager.team_id.as_deref() else {
        return Ok(Vec::new());
    };
    if player.transfer_offers.is_empty() {
        return Ok(Vec::new());
    }

    let resume = |offer_id: &str| {
        let feedback = crate::commands::transfers::get_resumed_transfer_feedback_internal(
            game, &player.id, offer_id,
        )?;
        Ok(TransferNegotiation {
            offer_id: offer_id.to_string(),
            round: feedback.round,
            mood: serde_label(&feedback.mood),
            tension: feedback.tension,
            patience: feedback.patience,
        })
    };
    if player.team_id.as_deref() == Some(club) {
        return player
            .transfer_offers
            .iter()
            .filter(|offer| offer.status == domain::player::TransferOfferStatus::Pending)
            .map(|offer| resume(&offer.id))
            .collect();
    }
    let status = ofm_core::transfers::bid_negotiation_status(game, &player.id)?;
    status
        .offer_id
        .as_deref()
        .filter(|_| status.continues_talks)
        .into_iter()
        .map(resume)
        .collect()
}

/// The 19 attributes in the order the profile lists them.
fn attribute_rows(a: &PlayerAttributes) -> Vec<Attribute> {
    let attribute = |name: &str, value: u8| Attribute {
        name: name.to_string(),
        value,
    };
    vec![
        attribute("Pace", a.pace),
        attribute("Shooting", a.shooting),
        attribute("Passing", a.passing),
        attribute("Dribbling", a.dribbling),
        attribute("Defending", a.defending),
        attribute("Tackling", a.tackling),
        attribute("Strength", a.strength),
        attribute("Stamina", a.stamina),
        attribute("Agility", a.agility),
        attribute("Vision", a.vision),
        attribute("Decisions", a.decisions),
        attribute("Composure", a.composure),
        attribute("Positioning", a.positioning),
        attribute("Aggression", a.aggression),
        attribute("Teamwork", a.teamwork),
        attribute("Leadership", a.leadership),
        attribute("Handling", a.handling),
        attribute("Reflexes", a.reflexes),
        attribute("Aerial", a.aerial),
    ]
}

/// The attributes a scout's report holds for `player_id`: a snapshot, never the live player's.
fn scouted_attributes(game: &Game, player_id: &str) -> Vec<Attribute> {
    query_scouted_report(game, player_id)
        .map(|view| attribute_rows(&view.report.attributes))
        .unwrap_or_default()
}

fn player_profile_in(game: &Game, player_id: &str) -> Result<PlayerProfile, String> {
    let player = game
        .players
        .iter()
        .find(|p| p.id == player_id)
        .ok_or_else(|| format!("Player {} not found", player_id))?;

    let team = player
        .team_id
        .as_deref()
        .and_then(|tid| game.teams.iter().find(|t| t.id == tid))
        .map_or_else(|| "Free Agent".to_string(), |t| t.name.clone());

    let detail = match player_knowledge(game, player) {
        PlayerKnowledge::Own => PlayerDetail::Own {
            ovr: player.ovr,
            condition: player.condition,
            morale: player.morale,
            fitness: player.fitness,
            wage: player.wage(),
            contract_end: player.contract_end().map(str::to_string),
            injury: player
                .injury
                .as_ref()
                .map(|injury| serde_json::to_string(injury).unwrap_or_default()),
            attributes: attribute_rows(&player.attributes),
        },
        PlayerKnowledge::Known => PlayerDetail::Known {
            ovr: player.ovr,
            attributes: attribute_rows(&player.attributes),
        },
        PlayerKnowledge::Scouted {
            scouted_on,
            current,
        } => PlayerDetail::Scouted {
            attributes: scouted_attributes(game, &player.id),
            scouted_on,
            current,
        },
        PlayerKnowledge::Unknown => PlayerDetail::Unknown,
    };

    Ok(PlayerProfile {
        id: player.id.clone(),
        match_name: player.match_name.clone(),
        full_name: player.full_name.clone(),
        position: format_position(&player.position).to_string(),
        age: age_from_dob(&player.date_of_birth, game),
        nationality: player.nationality.clone(),
        team,
        detail,
        negotiations: profile_negotiations(game, player)?,
    })
}

// ─── info_finances ──────────────────────────────────────────────────────────

pub fn info_finances(ctx: Arc<McpContext>) -> Result<FinancialOverview, String> {
    let response =
        crate::commands::finances::get_finance_snapshot_internal(&ctx.state_manager, None)?;
    Ok(FinancialOverview {
        figures: finance_figures(&response.snapshot),
    })
}

// ─── info_season_context ────────────────────────────────────────────────────

pub fn info_season_context(ctx: Arc<McpContext>) -> Result<SeasonContext, String> {
    let game = require_game(&ctx.state_manager)?;
    Ok(season_context_from(&game))
}

fn season_context_from(game: &Game) -> SeasonContext {
    SeasonContext {
        phase: format!("{:?}", game.season_context.phase),
        transfer_window_open: game.season_context.transfer_window.status
            == domain::season::TransferWindowStatus::Open,
        season: ofm_core::end_of_season::user_division(game).map_or(0, |league| league.season),
    }
}

// ─── info_news ──────────────────────────────────────────────────────────────

pub fn info_news<R: tauri::Runtime>(ctx: Arc<McpContext<R>>) -> Result<RecentNews, String> {
    let game = require_game(&ctx.state_manager)?;
    Ok(recent_news(
        &game.news,
        game.clock.today(),
        &game.extra_translations,
    ))
}

/// The ten most recent articles, hiding future-dated ones (e.g. a World Cup
/// kickoff dated at kickoff) so they don't show here every day before they
/// happen — the same rule the feed applies.
fn recent_news(
    news: &[domain::news::NewsArticle],
    today: domain::date::Day,
    translations: &backend_text::ExtraTranslations,
) -> RecentNews {
    let today = today.to_iso();
    RecentNews {
        articles: news
            .iter()
            .filter(|n| ofm_core::slices::news::article_is_visible(&n.date, &today))
            .take(10)
            .map(|n| {
                let text = backend_text::resolve_article(n, translations);
                NewsItem {
                    headline: text.headline,
                    body: text.body,
                    source: text.source,
                    date: n.date.clone(),
                    details: text.details,
                }
            })
            .collect(),
    }
}

// ─── info_match_preview ─────────────────────────────────────────────────────

pub fn info_match_preview(ctx: Arc<McpContext>) -> Result<MatchPreview, String> {
    let game = require_game(&ctx.state_manager)?;
    match_preview_from(&game)
}

fn match_preview_from(game: &Game) -> Result<MatchPreview, String> {
    let team_id = game
        .manager
        .team_id
        .as_deref()
        .ok_or("be.error.noTeamAssigned")?;

    let Some(fixture) = game.user_next_scheduled_fixture() else {
        return Ok(MatchPreview::NoUpcomingFixtures {});
    };

    let at_home = fixture.home_team_id == team_id;
    let opponent_id = if at_home {
        &fixture.away_team_id
    } else {
        &fixture.home_team_id
    };

    let opponent_league = club_table(game, opponent_id);
    let opponent_form = opponent_league
        .map(|league| recent_form(league, opponent_id).join(" "))
        .unwrap_or_default();

    Ok(MatchPreview::Upcoming {
        opponent: team_name_of(game, opponent_id),
        at_home,
        date: fixture.date.clone(),
        matchday: fixture.matchday,
        opponent_position: opponent_league
            .map(|league| {
                league
                    .sorted_standings()
                    .iter()
                    .position(|st| st.team_id == *opponent_id)
                    .map_or(0, |p| p + 1)
            })
            .unwrap_or(0),
        opponent_form,
    })
}

// ─── info_player_stats ──────────────────────────────────────────────────────

pub fn info_player_stats(ctx: Arc<McpContext>, player_id: String) -> Result<PlayerStats, String> {
    let response =
        crate::commands::stats::get_player_stats_overview_internal(&ctx.state_manager, &player_id)?;

    let game = require_game(&ctx.state_manager)?;
    Ok(PlayerStats {
        player_name: player_name_of(&game, player_id),
        stats: serde_json::to_value(&response).map_err(|e| e.to_string())?,
    })
}

// ─── info_player_match_history ──────────────────────────────────────────────

pub fn info_player_match_history(
    ctx: Arc<McpContext>,
    player_id: String,
    limit: Option<usize>,
) -> Result<PlayerMatchHistory, String> {
    let response = crate::commands::stats::get_player_match_history_internal(
        &ctx.state_manager,
        &player_id,
        limit,
    )?;

    let game = require_game(&ctx.state_manager)?;
    Ok(PlayerMatchHistory {
        player_name: player_name_of(&game, player_id),
        matches: response
            .into_iter()
            .map(|entry| PlayerAppearance {
                date: entry.date,
                opponent: entry.opponent_name,
                minutes_played: entry.minutes_played,
                goals: entry.goals,
                assists: entry.assists,
            })
            .collect(),
    })
}

// ─── info_team_profile ──────────────────────────────────────────────────────

pub fn info_team_profile(ctx: Arc<McpContext>, team_id: String) -> Result<TeamProfile, String> {
    team_profile_in(&ctx.state_manager, team_id)
}

fn team_profile_in(state: &StateManager, team_id: String) -> Result<TeamProfile, String> {
    let game = require_game(state)?;
    let team = game
        .teams
        .iter()
        .find(|t| t.id == team_id)
        .ok_or_else(|| format!("Team {} not found", team_id))?;

    let squad_size = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some(team_id.as_str()))
        .count();

    let table = club_table(&game, &team_id);
    let league = table.and_then(|league| {
        let standings = league.sorted_standings();
        let position = standings.iter().position(|st| st.team_id == team_id)?;
        let s = &standings[position];
        Some(TeamLeagueFigures {
            position: position + 1,
            points: s.points,
            won: s.won,
            drawn: s.drawn,
            lost: s.lost,
            goal_difference: i64::from(s.goal_difference()),
        })
    });

    let recent_form = table
        .map(|league| recent_form(league, &team_id).join(" "))
        .filter(|form| !form.is_empty());

    let finances = (game.manager.team_id.as_deref() == Some(team_id.as_str()))
        .then(|| {
            crate::commands::finances::get_finance_snapshot_internal(state, Some(team_id.as_str()))
                .ok()
        })
        .flatten()
        .map(|response| {
            let snap = &response.snapshot;
            TeamFinances {
                weekly_wage_spend: snap.weekly_wage_spend,
                weekly_wage_budget: snap.weekly_wage_budget,
                projected_weekly_net: snap.projected_weekly_net,
                in_debt: snap.currently_in_debt,
                overall_status: serde_label(&snap.overall_status),
            }
        });

    Ok(TeamProfile {
        id: team.id.clone(),
        name: team.name.clone(),
        formation: team.formation.clone(),
        play_style: serde_label(&team.play_style),
        squad_size,
        training_focus: serde_label(&team.training_focus),
        training_intensity: serde_label(&team.training_intensity),
        league,
        recent_form,
        finances,
    })
}

// ─── info_team_stats ────────────────────────────────────────────────────────

pub fn info_team_stats(ctx: Arc<McpContext>, team_id: String) -> Result<TeamStats, String> {
    let response =
        crate::commands::stats::get_team_stats_overview_internal(&ctx.state_manager, &team_id)?;

    let game = require_game(&ctx.state_manager)?;
    let team_name = game
        .teams
        .iter()
        .find(|t| t.id == team_id)
        .map(|t| t.name.clone())
        .unwrap_or(team_id);

    Ok(TeamStats {
        team_name,
        stats: response
            .map(|stats| serde_json::to_value(&stats))
            .transpose()
            .map_err(|e| e.to_string())?,
    })
}

// ─── info_team_match_history ────────────────────────────────────────────────

pub fn info_team_match_history(
    ctx: Arc<McpContext>,
    team_id: String,
    limit: Option<usize>,
) -> Result<TeamMatchHistory, String> {
    let response = crate::commands::stats::get_team_match_history_internal(
        &ctx.state_manager,
        &team_id,
        limit,
    )?;

    let game = require_game(&ctx.state_manager)?;
    let team_name = game
        .teams
        .iter()
        .find(|t| t.id == team_id)
        .map(|t| t.name.clone())
        .unwrap_or(team_id);

    Ok(TeamMatchHistory {
        team_name,
        matches: response
            .into_iter()
            .map(|entry| TeamResult {
                date: entry.date,
                opponent: entry.opponent_name,
                goals_for: entry.goals_for,
                goals_against: entry.goals_against,
            })
            .collect(),
    })
}

// ─── info_finance_snapshot ──────────────────────────────────────────────────

pub fn info_finance_snapshot(
    ctx: Arc<McpContext>,
    team_id: Option<String>,
) -> Result<DetailedFinancialSnapshot, String> {
    finance_snapshot_in(&ctx.state_manager, team_id.as_deref())
}

/// A club's money is its own business: only the manager's own club can be asked for, by leaving
/// `team_id` out or naming it. Another club's figures are not public (maintainer ruling, 28 Oct).
fn finance_snapshot_in(
    state: &StateManager,
    requested: Option<&str>,
) -> Result<DetailedFinancialSnapshot, String> {
    let own_club = state
        .get_game(|game| game.manager.team_id.clone())
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())?;
    if requested.is_some_and(|team| own_club.as_deref() != Some(team)) {
        return Err(
            "Other clubs' finances are not public: ask for your own club (leave team_id out)."
                .to_string(),
        );
    }
    let response = crate::commands::finances::get_finance_snapshot_internal(state, None)?;

    Ok(DetailedFinancialSnapshot {
        figures: finance_figures(&response.snapshot),
    })
}

#[cfg(test)]
mod info_news_tests {
    use super::recent_news;
    use crate::mcp_server::backend_text::ExtraTranslations;
    use domain::news::{NewsArticle, NewsCategory};

    fn today() -> domain::date::Day {
        domain::date::Day::from_ymd(2026, 2, 15).unwrap()
    }

    fn article(id: &str, date: &str) -> NewsArticle {
        NewsArticle::new(
            id.to_string(),
            format!("{id} headline"),
            "Body".to_string(),
            "Source".to_string(),
            date.to_string(),
            NewsCategory::Editorial,
        )
    }

    #[test]
    fn recent_news_hides_future_dated_articles() {
        let news = vec![
            article("today", "2026-02-15"),
            article("kickoff", "2026-06-03"),
        ];

        let rendered = recent_news(&news, today(), &ExtraTranslations::new()).to_string();

        assert!(rendered.contains("today headline"));
        assert!(
            !rendered.contains("kickoff headline"),
            "a future-dated article must not show in the MCP news tool"
        );
    }

    #[test]
    fn recent_news_shows_same_day_rfc3339_articles() {
        let news = vec![article("digest", "2026-02-15T08:00:00+00:00")];

        let rendered = recent_news(&news, today(), &ExtraTranslations::new()).to_string();

        assert!(rendered.contains("digest headline"));
    }

    /// Given the articles the game writes with keys and params (a major transfer, a roundup)
    /// When an agent reads the news
    /// Then each headline is English text, not blank and not a key, and the body is words too
    ///      (#1195: agents saw blank headlines)
    #[test]
    fn an_agent_reads_a_headline_for_the_articles_the_game_writes() {
        let news = vec![
            ofm_core::news::major_transfer_article(
                "n1",
                "p1",
                "J. Doe",
                "t1",
                "North",
                "t2",
                "South",
                12_500_000,
                "2026-02-14",
            ),
            ofm_core::news::season_preview_article(
                &ofm_core::news::PreviewDivision {
                    name: "Premier League",
                    name_key: None,
                    country_id: None,
                    season: 2026,
                    tier: None,
                    phase: None,
                },
                &[
                    ofm_core::news::PreviewClub {
                        name: "North".to_string(),
                        strength: Some(70.0),
                    },
                    ofm_core::news::PreviewClub {
                        name: "South".to_string(),
                        strength: Some(65.0),
                    },
                ],
                "2026-02-14",
            ),
        ];

        let read = recent_news(&news, today(), &ExtraTranslations::new());

        assert_eq!(read.articles[0].headline, "J. Doe Completes Move to South");
        assert_eq!(
            read.articles[0].body,
            "South have completed the signing of J. Doe from North for €12.5M."
        );
        for article in &read.articles {
            assert!(
                !article.headline.trim().is_empty(),
                "blank headline: {article:?}"
            );
            assert!(!article.headline.starts_with("be."), "a key: {article:?}");
            assert!(
                !article.headline.contains("{{"),
                "a placeholder: {article:?}"
            );
            assert!(!article.body.trim().is_empty(), "blank body: {article:?}");
        }
    }

    /// Given a roundup, whose results the game builds as structured data (`resultsData`) for the
    ///       screen to lay out
    /// When an agent reads the news
    /// Then the data is in `details` for the agent to read, and the sentence neither carries the
    ///      raw JSON nor a placeholder it could not fill
    #[test]
    fn a_roundup_hands_its_structured_results_over_as_details_not_as_raw_json_in_the_text() {
        let news = vec![ofm_core::news::league_roundup_article(
            "league",
            3,
            &[("North".to_string(), 2, "South".to_string(), 1)],
            "2026-02-14",
        )];

        let article = &recent_news(&news, today(), &ExtraTranslations::new()).articles[0];

        assert!(
            article.details.contains_key("resultsData"),
            "{:?}",
            article.details
        );
        assert!(
            !article.body.contains("{{"),
            "a placeholder is left: {}",
            article.body
        );
        assert!(
            !article.body.contains("[{"),
            "raw JSON in the sentence: {}",
            article.body
        );
        assert!(article.body.contains("North"), "{}", article.body);
    }

    /// Given a roundup whose result lines name a club "{{United}} FC" (a mod's club name), with its
    ///       structured results present
    /// When an agent reads the news
    /// Then the club's name stays as it was written: braces that came from a value are never read
    ///      as a slot of the template
    #[test]
    fn a_club_name_with_braces_is_never_read_as_a_slot() {
        let news = vec![ofm_core::news::league_roundup_article(
            "league",
            3,
            &[("{{United}} FC".to_string(), 2, "South".to_string(), 1)],
            "2026-02-14",
        )];

        let article = &recent_news(&news, today(), &ExtraTranslations::new()).articles[0];

        assert!(
            article.body.contains("{{United}} FC"),
            "the club's name was eaten: {}",
            article.body
        );
        assert!(
            article.details.contains_key("resultsData"),
            "{:?}",
            article.details
        );
    }
}

#[cfg(test)]
mod player_profile_tests {
    use super::{info_player_profile, player_profile_in};
    use crate::mcp_server::tools_impl::testkit::McpTestApp;
    use domain::date::Day;
    use domain::league::League;
    use domain::manager::Manager;
    use domain::player::{Injury, Player, Position};
    use ofm_core::clock::GameClock;
    use ofm_core::game::{Game, ScoutedPlayer};
    use serde_json::{json, Value};

    const MY_CLUB: &str = "mine";

    fn attributes(value: u8) -> domain::player::PlayerAttributes {
        domain::player::PlayerAttributes {
            pace: value,
            stamina: value,
            strength: value,
            agility: value,
            passing: value,
            shooting: value,
            tackling: value,
            dribbling: value,
            defending: value,
            positioning: value,
            vision: value,
            decisions: value,
            composure: value,
            aggression: value,
            teamwork: value,
            leadership: value,
            handling: value,
            reflexes: value,
            aerial: value,
        }
    }

    /// A 77-rated player (attributes 77) whose condition (31), morale (22), fitness (13) and wage
    /// differ from each other, so a value shown under the wrong name cannot pass as the right one.
    fn player(id: &str, team_id: Option<&str>) -> Player {
        let mut player = Player::new(
            id.to_string(),
            id.to_string(),
            format!("{id} Full"),
            "2000-01-01".to_string(),
            "GB".to_string(),
            Position::Midfielder,
            attributes(77),
        );
        player.team_id = team_id.map(str::to_string);
        player.ovr = 77;
        player.condition = 31;
        player.morale = 22;
        player.fitness = 13;
        player.stage_contract(None, Some("2028-06-30".to_string()), 4_200);
        player.injury = Some(Injury {
            name: "Hamstring".to_string(),
            days_remaining: 9,
        });
        player
    }

    /// My club and "rival" play in division one; "faraway" plays in division two.
    fn world(manager_club: Option<&str>, players: Vec<Player>) -> Game {
        let mut manager = Manager::new(
            "m1".to_string(),
            "A".to_string(),
            "B".to_string(),
            "1980-01-01".to_string(),
            "GB".to_string(),
        );
        manager.team_id = manager_club.map(str::to_string);
        let clock = GameClock::new(Day::from_ymd(2026, 9, 15).unwrap().noon());
        let mut game = Game::new(clock, manager, vec![], players, vec![], vec![]);
        let division = |id: &str, clubs: &[&str]| {
            let clubs: Vec<String> = clubs.iter().map(|club| club.to_string()).collect();
            League::new(id.to_string(), id.to_string(), 2026, &clubs)
        };
        game.competitions = vec![
            division("division-one", &[MY_CLUB, "rival"]),
            division("division-two", &["faraway", "other"]),
        ];
        game
    }

    fn detail_of(game: &Game, player_id: &str) -> Value {
        let profile = player_profile_in(game, player_id).expect("the player exists");
        serde_json::to_value(profile.detail).expect("serializes")
    }

    fn competition_app(target: Player) -> McpTestApp {
        let app = McpTestApp::in_competition_mode(world(Some(MY_CLUB), vec![target]));
        let hidden = app.ctx.config.hidden_tools();
        assert!(hidden.iter().any(|name| name == "info_game_state"));
        assert!(!hidden.iter().any(|name| name == "info_player_profile"));
        app
    }

    /// Given an unknown player with a rival bid and our own refused bid still in talks,
    /// when a competition agent opens his profile, then only our feedback appears,
    /// matching the screen without disclosing the seller's valuation.
    #[test]
    fn a_competition_profile_shows_only_our_bid_feedback_without_the_fee() {
        let mut target = player("p", Some("faraway"));
        target.transfer_offers = serde_json::from_value(json!([
            {"id": "private", "from_team_id": "rival", "fee": 720000, "wage_offered": 0},
            {"id": "ours", "from_team_id": MY_CLUB, "fee": 510000, "wage_offered": 0,
             "status": "Rejected", "closed_on": "2026-09-14", "negotiation_round": 2,
             "club_mood": {"mood": "guarded", "tension": 61, "patience": 23}}
        ]))
        .unwrap();
        let app = competition_app(target);
        let screen = crate::commands::transfers::resumed_feedback_for_active_game(
            &app.ctx.state_manager,
            "p",
            "ours",
        )
        .unwrap();

        let profile = info_player_profile(app.ctx.clone(), "p".into()).unwrap();
        let text = profile.to_string();
        let data = serde_json::to_value(&profile).unwrap();
        assert_eq!(data["detail"], json!({"visibility": "unknown"}));
        assert_eq!(
            data["negotiations"],
            json!([{
                "offer_id": "ours", "mood": screen.mood, "round": screen.round,
                "tension": screen.tension, "patience": screen.patience
            }])
        );
        assert!(text.contains("| ours | 2 | guarded | 61 | 23 |"), "{text}");
        assert!(!text.contains("private") && !text.contains("510000"));
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given a pending incoming counter and another buyer's old offer without a snapshot,
    /// when a competition agent resumes talks, then each offer has its own feedback
    /// and the old offer uses the screen's round fallback.
    #[test]
    fn a_competition_profile_shows_incoming_feedback_and_the_old_save_fallback() {
        let mut target = player("p", Some(MY_CLUB));
        target.transfer_offers = serde_json::from_value(json!([
            {"id": "counter", "from_team_id": "rival", "fee": 660000, "wage_offered": 0,
             "negotiation_round": 3, "club_mood": {"mood": "firm", "tension": 49, "patience": 55}},
            {"id": "old", "from_team_id": "faraway", "fee": 610000, "wage_offered": 0,
             "negotiation_round": 2}
        ]))
        .unwrap();
        let app = competition_app(target);

        let profile = info_player_profile(app.ctx.clone(), "p".into()).unwrap();
        assert_eq!(
            serde_json::to_value(profile).unwrap()["negotiations"],
            json!([
                {"offer_id": "counter", "mood": "firm", "round": 3, "tension": 49, "patience": 55},
                {"offer_id": "old", "mood": "firm", "round": 2, "tension": 50, "patience": 64}
            ])
        );
    }

    /// Every name the profile may not show for a player the club does not own.
    const OWN_ONLY: [&str; 6] = [
        "condition",
        "morale",
        "fitness",
        "wage",
        "contract_end",
        "injury",
    ];

    fn shows(detail: &Value, field: &str) -> bool {
        detail.get(field).is_some()
    }

    /// The profile lists all 19 attributes by name in the profile's order, each at `value`: a list
    /// that is empty, short, repeats a name, or carries someone else's numbers would not pass.
    fn shows_all_attributes_at(detail: &Value, value: u64) {
        const NAMES: [&str; 19] = [
            "Pace",
            "Shooting",
            "Passing",
            "Dribbling",
            "Defending",
            "Tackling",
            "Strength",
            "Stamina",
            "Agility",
            "Vision",
            "Decisions",
            "Composure",
            "Positioning",
            "Aggression",
            "Teamwork",
            "Leadership",
            "Handling",
            "Reflexes",
            "Aerial",
        ];
        let attributes = detail["attributes"].as_array().expect("an attributes list");
        assert_eq!(attributes.len(), 19, "{detail}");
        let names: Vec<&str> = attributes
            .iter()
            .map(|attribute| attribute["name"].as_str().expect("a name"))
            .collect();
        assert_eq!(names, NAMES, "{detail}");
        assert!(
            attributes
                .iter()
                .all(|attribute| attribute["value"] == value),
            "every attribute should be {value}: {detail}"
        );
    }

    /// Given a player at the manager's club
    /// When the profile is read
    /// Then everything shows: rating, condition, morale, fitness, injury and the attributes.
    #[test]
    fn the_clubs_own_player_shows_everything() {
        let game = world(Some(MY_CLUB), vec![player("p", Some(MY_CLUB))]);

        let detail = detail_of(&game, "p");

        assert_eq!(detail["visibility"], "own");
        for field in [
            "ovr",
            "condition",
            "morale",
            "fitness",
            "injury",
            "attributes",
        ] {
            assert!(shows(&detail, field), "{field} missing: {detail}");
        }
        assert_eq!(detail["condition"], 31);
        assert_eq!(detail["morale"], 22);
        assert_eq!(detail["fitness"], 13);
        assert!(
            detail["injury"]
                .as_str()
                .is_some_and(|injury| injury.contains("Hamstring")),
            "{detail}"
        );
        assert_eq!(detail["wage"], 4_200);
        assert_eq!(detail["contract_end"], "2028-06-30");
        shows_all_attributes_at(&detail, 77);
    }

    /// Given a player at a rival in the manager's own division
    /// When the profile is read
    /// Then the rating and attributes show, and condition, morale, fitness, wage and injury do not.
    #[test]
    fn a_rival_in_the_same_division_shows_rating_and_attributes_only() {
        let game = world(Some(MY_CLUB), vec![player("p", Some("rival"))]);

        let detail = detail_of(&game, "p");

        assert_eq!(detail["visibility"], "known");
        assert_eq!(detail["ovr"], 77);
        shows_all_attributes_at(&detail, 77);
        for field in OWN_ONLY {
            assert!(!shows(&detail, field), "{field} leaked: {detail}");
        }
    }

    /// Given a player in another division whom a scout reported on, as he was then
    /// When the profile is read
    /// Then the report's attributes and date show, not his live rating, condition or morale.
    #[test]
    fn a_scouted_player_shows_the_report_and_not_the_live_player() {
        let mut game = world(Some(MY_CLUB), vec![player("p", Some("faraway"))]);
        game.scouted_players.push(ScoutedPlayer {
            player_id: "p".to_string(),
            scouted_on: "2026-09-01".to_string(),
            attributes: attributes(55),
            potential: None,
            scout_name: None,
        });

        let detail = detail_of(&game, "p");

        assert_eq!(detail["visibility"], "scouted");
        assert_eq!(detail["scouted_on"], "2026-09-01");
        assert_eq!(detail["current"], true);
        shows_all_attributes_at(&detail, 55);
        assert!(!shows(&detail, "ovr"), "the live rating leaked: {detail}");
        for field in OWN_ONLY {
            assert!(!shows(&detail, field), "{field} leaked: {detail}");
        }
    }

    /// Given a player in another division whom nobody scouted
    /// When the profile is read
    /// Then only who he is shows: no rating, no attributes, nothing about his body or contract.
    #[test]
    fn an_unscouted_player_in_another_division_shows_identity_only() {
        let game = world(Some(MY_CLUB), vec![player("p", Some("faraway"))]);

        let profile = player_profile_in(&game, "p").expect("the player exists");
        let detail = serde_json::to_value(&profile.detail).unwrap();

        assert_eq!(profile.full_name, "p Full");
        assert_eq!(detail["visibility"], "unknown");
        for field in ["ovr", "attributes"].into_iter().chain(OWN_ONLY) {
            assert!(!shows(&detail, field), "{field} leaked: {detail}");
        }
    }

    /// Given a manager with no club, and a free agent nobody scouted
    /// When the free agent's profile is read
    /// Then he is unknown, not "the club's own" because both have no team.
    #[test]
    fn a_free_agent_is_not_the_players_of_a_manager_without_a_club() {
        let game = world(None, vec![player("p", None)]);

        let detail = detail_of(&game, "p");

        assert_eq!(detail["visibility"], "unknown");
        assert!(!shows(&detail, "condition"), "{detail}");
    }

    /// Given a player another club loaned to the manager's club
    /// When the profile is read
    /// Then he shows in full: he trains with the club every day.
    #[test]
    fn a_player_loaned_in_shows_everything() {
        let mut loanee = player("p", Some(MY_CLUB));
        loanee.active_loan = Some(domain::player::ActiveLoan {
            parent_team_id: "faraway".to_string(),
            loan_team_id: MY_CLUB.to_string(),
            start_date: "2026-07-01".to_string(),
            end_date: "2027-06-30".to_string(),
            wage_contribution_pct: 100,
            buy_option_fee: None,
            previous_seasons_minutes: 0,
            previous_seasons_appearances: 0,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
        let game = world(Some(MY_CLUB), vec![loanee]);

        assert_eq!(detail_of(&game, "p")["visibility"], "own");
    }
}

#[cfg(test)]
mod finance_snapshot_tests {
    use super::finance_snapshot_in;
    use domain::date::Day;
    use domain::manager::Manager;
    use domain::team::Team;
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;
    use ofm_core::state::StateManager;

    fn team(id: &str, wage_budget: i64) -> Team {
        let mut team = Team::new(
            id.to_string(),
            format!("{id} FC"),
            "TMS".to_string(),
            "England".to_string(),
            "London".to_string(),
            "Ground".to_string(),
            25_000,
        );
        team.wage_budget = wage_budget;
        team
    }

    /// The manager's club has a 120 000 wage budget, a rival 77 000, so the figures say whose they are.
    fn state(manager_club: Option<&str>) -> StateManager {
        let mut manager = Manager::new(
            "m1".to_string(),
            "A".to_string(),
            "B".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.team_id = manager_club.map(str::to_string);
        let clock = GameClock::new(Day::from_ymd(2026, 9, 15).unwrap().noon());
        let game = Game::new(
            clock,
            manager,
            vec![team("mine", 120_000), team("rival", 77_000)],
            vec![],
            vec![],
            vec![],
        );
        let state = StateManager::new();
        state.set_game(game);
        state
    }

    /// Given a manager asking for no team, or for their own club by id
    /// When the finance snapshot is read
    /// Then it is their club's figures.
    #[test]
    fn the_managers_own_club_is_available_by_omission_or_by_id() {
        let state = state(Some("mine"));

        for requested in [None, Some("mine")] {
            let snapshot = finance_snapshot_in(&state, requested).expect("own club");
            assert_eq!(snapshot.figures.weekly_wage_budget, 120_000);
        }
    }

    /// Given a manager asking for another club's finances
    /// When the finance snapshot is read
    /// Then it is refused and no figure of that club leaves.
    #[test]
    fn another_clubs_finances_are_not_available() {
        let state = state(Some("mine"));

        let refused = finance_snapshot_in(&state, Some("rival"));

        assert!(refused.is_err(), "the rival's figures were returned");
    }

    /// Given a manager without a club
    /// When they ask for a club's finances by id
    /// Then it is refused: they have no club of their own to match it against.
    #[test]
    fn a_manager_without_a_club_cannot_read_any_clubs_finances() {
        let state = state(None);

        assert!(finance_snapshot_in(&state, Some("rival")).is_err());
    }
}
