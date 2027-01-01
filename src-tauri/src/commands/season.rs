use log::info;
use std::sync::Arc;
use tauri::State;

use domain::league::League;
use domain::world_history::HistoricalSeasonAwardsRecord;
use ofm_core::state::{Career, StateManager};

#[tauri::command]
pub fn check_season_complete(state: State<'_, Arc<StateManager>>) -> Result<bool, String> {
    log::debug!("[cmd] check_season_complete");
    state
        .get_game(ofm_core::end_of_season::is_season_complete)
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())
}

#[tauri::command]
pub fn advance_to_next_season(
    state: State<'_, Arc<StateManager>>,
    career_token: u64,
) -> Result<serde_json::Value, String> {
    advance_to_next_season_internal(&state, Career::Token(career_token))
}

pub fn advance_to_next_season_internal(
    state: &StateManager,
    career: Career,
) -> Result<serde_json::Value, String> {
    let _operation = crate::application::live_session::idle_operation(state)?;
    info!("[cmd] advance_to_next_season");
    state
        .update_game_for(career, |game| {
            // "fired" is a dismissal this rollover made, as advance_one_day reads it: a manager
            // already out of work must not be shown the sacking letter again (#1208).
            let was_employed = game.manager.team_id.is_some();
            let summary = ofm_core::end_of_season::advance_to_next_season(game)?;

            if was_employed && game.manager.team_id.is_none() {
                Ok(serde_json::json!({
                    "action": "fired",
                    "game": game,
                    "summary": summary,
                }))
            } else {
                Ok(serde_json::json!({
                    "game": game,
                    "summary": summary,
                }))
            }
        })
        .and_then(|response| response)
}

#[tauri::command]
pub fn get_season_awards(
    state: State<'_, Arc<StateManager>>,
) -> Result<ofm_core::season_awards::SeasonAwards, String> {
    log::debug!("[cmd] get_season_awards");
    state
        .get_game(ofm_core::season_awards::user_division_season_awards)
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())
}

/// The awards recorded for one league's finished season, or `None` when it has none.
#[tauri::command]
pub fn get_league_season_awards(
    state: State<'_, Arc<StateManager>>,
    career_token: u64,
    competition_id: String,
    season: u32,
) -> Result<Option<HistoricalSeasonAwardsRecord>, String> {
    log::debug!("[cmd] get_league_season_awards: {competition_id} {season}");
    get_league_season_awards_internal(&state, Career::Token(career_token), &competition_id, season)
}

pub(crate) fn get_league_season_awards_internal(
    state: &StateManager,
    career: Career,
    competition_id: &str,
    season: u32,
) -> Result<Option<HistoricalSeasonAwardsRecord>, String> {
    state
        .get_game(|game| {
            career.check(game)?;
            Ok(game
                .world_history
                .league_season_awards(competition_id, season)
                .cloned())
        })
        .unwrap_or_else(|| Err("be.error.noActiveGameSession".to_string()))
}

#[tauri::command]
pub fn get_followed_division(
    state: State<'_, Arc<StateManager>>,
    career_token: u64,
) -> Result<Option<League>, String> {
    get_followed_division_internal(&state, Career::Token(career_token))
}

fn get_followed_division_internal(
    state: &StateManager,
    career: Career,
) -> Result<Option<League>, String> {
    state
        .get_game(|game| {
            career.check(game)?;
            Ok(ofm_core::end_of_season::user_division(game)
                .cloned()
                .map(League::with_tables_in_order))
        })
        .unwrap_or_else(|| Err("be.error.noActiveGameSession".to_string()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{
        advance_to_next_season_internal, get_followed_division_internal,
        get_league_season_awards_internal,
    };
    use domain::date::Day;
    use domain::league::{
        Fixture, FixtureCompetition, FixtureStatus, League, MatchResult, StandingEntry,
    };
    use domain::manager::Manager;
    use domain::player::{Player, PlayerAttributes, Position};
    use domain::team::Team;
    use ofm_core::clock::GameClock;
    use ofm_core::game::{BoardObjective, Game, ObjectiveType};
    use ofm_core::state::Career;
    use ofm_core::state::StateManager;

    pub(crate) fn completed_checkpoint() -> Game {
        let mut manager = Manager::new(
            "manager".into(),
            "Test".into(),
            "Manager".into(),
            "1980-01-01".into(),
            "England".into(),
        );
        manager.hire("home".into());
        let teams = [("home", "Home FC"), ("away", "Away FC")]
            .into_iter()
            .map(|(id, name)| {
                Team::new(
                    id.into(),
                    name.into(),
                    name[..3].into(),
                    "England".into(),
                    "London".into(),
                    "Ground".into(),
                    10_000,
                )
            })
            .collect();
        let players = ["home", "away"]
            .into_iter()
            .map(|team| {
                let mut player = Player::new(
                    format!("{team}-player"),
                    team.into(),
                    format!("{team} Player"),
                    "1995-01-01".into(),
                    "England".into(),
                    Position::Forward,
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
                        aggression: 50,
                        teamwork: 65,
                        leadership: 50,
                        handling: 20,
                        reflexes: 30,
                        aerial: 60,
                    },
                );
                player.team_id = Some(team.into());
                player.stats.appearances = 2;
                player.stats.goals = if team == "home" { 3 } else { 1 };
                player
                    .league_stats_by_competition
                    .insert("league".into(), player.stats.clone());
                player
            })
            .collect();
        let fixtures = [
            ("first", "home", "away", 2, 1),
            ("return", "away", "home", 0, 1),
        ]
        .into_iter()
        .map(|(id, home, away, home_goals, away_goals)| Fixture {
            id: id.into(),
            competition_id: "league".into(),
            date: "2025-06-01".into(),
            matchday: 1,
            home_team_id: home.into(),
            away_team_id: away.into(),
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals,
                away_goals,
                report: Some(Default::default()),
                ..Default::default()
            }),
            ..Default::default()
        })
        .collect();
        let mut home = StandingEntry::new("home".into());
        home.played = 2;
        home.won = 2;
        home.points = 6;
        home.goals_for = 3;
        home.goals_against = 1;
        let mut away = StandingEntry::new("away".into());
        away.played = 2;
        away.lost = 2;
        away.goals_for = 1;
        away.goals_against = 3;
        let league = League {
            id: "league".into(),
            name: "Test League".into(),
            season: 2025,
            participant_ids: vec!["home".into(), "away".into()],
            country_id: Some("ENG".into()),
            fixtures,
            standings: vec![home, away],
            ..Default::default()
        };
        let mut game = Game::new(
            GameClock::at(Day::from_ymd(2025, 6, 15).unwrap().noon()),
            manager,
            teams,
            players,
            vec![],
            vec![],
        );
        game.seed = 17;
        game.league = Some(league.clone());
        game.competitions = vec![league];
        game
    }

    /// Given a manager without a club or career history, when reading the review division,
    /// then the unrelated mirror is not returned.
    #[test]
    fn review_division_is_empty_without_a_followed_club() {
        let mut game = completed_checkpoint();
        game.manager.team_id = None;
        game.manager.career_history.clear();
        let state = StateManager::new();
        state.set_game(game);
        assert!(get_followed_division_internal(&state, Career::Active)
            .unwrap()
            .is_none());
    }

    /// Given a sacked manager whose former club is in another division, when reading the review,
    /// then the former club's division is returned instead of the mirror.
    #[test]
    fn review_division_follows_the_sacked_managers_last_club() {
        let mut game = completed_checkpoint();
        let mut former_division = game.league.clone().unwrap();
        former_division.id = "former".into();
        former_division.participant_ids = vec!["away".into()];
        game.competitions[0].participant_ids = vec!["home".into()];
        game.competitions[0]
            .standings
            .retain(|entry| entry.team_id == "home");
        game.competitions.push(former_division);
        game.manager
            .career_history
            .push(domain::manager::ManagerCareerEntry::open(
                "away".into(),
                "Away FC".into(),
                "2024-01-01".into(),
            ));
        game.manager.fire("2025-01-01");
        let state = StateManager::new();
        state.set_game(game);
        assert_eq!(
            get_followed_division_internal(&state, Career::Active)
                .unwrap()
                .unwrap()
                .id,
            "former"
        );
    }

    /// Given a division stored with its champion last, when reading the review division, then the
    /// champion comes first and the game keeps its own order.
    #[test]
    fn review_division_comes_in_table_order() {
        let mut game = completed_checkpoint();
        let row = |team: &str, points| StandingEntry {
            points,
            ..StandingEntry::new(team.into())
        };
        game.competitions[0].standings = vec![row("away", 0), row("home", 6)];
        let state = StateManager::new();
        state.set_game(game);

        let division = get_followed_division_internal(&state, Career::Active)
            .unwrap()
            .unwrap();

        assert_eq!(division.standings[0].team_id, "home");
        let stored = state.get_game(|game| game.competitions[0].standings[0].team_id.clone());
        assert_eq!(stored.as_deref(), Some("away"));
    }

    /// Given a league whose season has been rolled over, when its awards for that season are read,
    /// then the recorded winner is returned although his season's stats have been cleared.
    #[test]
    fn a_past_seasons_awards_are_read_after_the_rollover() {
        let state = StateManager::new();
        let mut game = completed_checkpoint();
        let league = game.competitions[0].clone();
        game.players[0].league_stats_by_competition.insert(
            league.id.clone(),
            domain::player::PlayerSeasonStats {
                appearances: 2,
                goals: 9,
                ..Default::default()
            },
        );
        let scorer = game.players[0].id.clone();
        state.set_game(game);
        advance_to_next_season_internal(&state, Career::Active).unwrap();

        let awards =
            get_league_season_awards_internal(&state, Career::Active, &league.id, league.season)
                .unwrap()
                .expect("the finished season has awards");

        let top_scorer = awards.golden_boot.expect("a top scorer");
        assert_eq!((top_scorer.player_id, top_scorer.value), (scorer, 9.0));
        assert!(state
            .get_game(|game| game.players[0].league_stats_by_competition.is_empty())
            .unwrap());
    }

    /// Given a league whose season has not been rolled over, when its awards are read, then there
    /// are none and it is not an error.
    #[test]
    fn a_season_not_rolled_over_has_no_recorded_awards() {
        let game = completed_checkpoint();
        let league = game.competitions[0].clone();
        let state = StateManager::new();
        state.set_game(game);

        assert_eq!(
            get_league_season_awards_internal(&state, Career::Active, &league.id, league.season),
            Ok(None)
        );
    }

    /// Given a screen from a replaced career, when it reads a league's awards, then the read is
    /// refused.
    #[test]
    fn league_awards_are_refused_to_a_replaced_career() {
        let mut game = completed_checkpoint();
        game.career_token = 2;
        let state = StateManager::new();
        state.set_game(game);
        assert_eq!(
            get_league_season_awards_internal(&state, Career::Token(1), "any", 2025).unwrap_err(),
            "be.error.careerChanged"
        );
    }

    /// Given a screen from a replaced career, when it reads the division, then the read is refused.
    #[test]
    fn review_division_rejects_a_replaced_career() {
        let mut game = completed_checkpoint();
        game.career_token = 2;
        let state = StateManager::new();
        state.set_game(game);
        assert_eq!(
            get_followed_division_internal(&state, Career::Token(1)).unwrap_err(),
            "be.error.careerChanged"
        );
    }

    /// Given a finished season in career B (token 2) and a screen holding career A's token (1)
    /// When the screen asks to roll the season over
    /// Then it is refused with the career-changed key and B's season is not rolled over.
    #[test]
    fn rolling_the_season_over_for_a_replaced_career_is_refused() {
        let state = StateManager::new();
        let mut game = completed_checkpoint();
        game.career_token = 2;
        state.set_game(game);
        let before = crate::commands::game_json::active_game_json(&state);

        let result = advance_to_next_season_internal(&state, Career::Token(1));

        assert_eq!(result.err(), Some("be.error.careerChanged".to_string()));
        let after = crate::commands::game_json::active_game_json(&state);
        assert_eq!(after, before);
    }

    /// Given all required fixtures completed, when the shared command rolls over,
    /// then the season increments, the table and player stats reset, and fixtures regenerate.
    #[test]
    fn season_advance_rolls_the_season_over() {
        let state = StateManager::new();
        state.set_game(completed_checkpoint());
        let response = advance_to_next_season_internal(&state, Career::Active).unwrap();
        assert_eq!(response["summary"]["season"], 2025);
        let after = state.get_game(Clone::clone).unwrap();
        let league = &after.competitions[0];
        assert_eq!(league.season, 2026);
        assert_eq!(
            league
                .fixtures
                .iter()
                .filter(|fixture| fixture.competition == FixtureCompetition::League)
                .count(),
            2
        );
        assert!(league
            .fixtures
            .iter()
            .all(|fixture| fixture.status == FixtureStatus::Scheduled && fixture.result.is_none()));
        assert!(league
            .standings
            .iter()
            .all(|row| row.played == 0 && row.points == 0));
        assert!(after
            .players
            .iter()
            .all(|player| player.stats.goals == 0 && player.stats.appearances == 0));
    }

    /// Given a required scheduled fixture, when rollover is requested,
    /// then the season-not-complete key is returned and the whole game stays unchanged.
    #[test]
    fn rolling_over_before_completion_is_refused() {
        let state = StateManager::new();
        let mut game = completed_checkpoint();
        game.competitions[0].fixtures[0].status = FixtureStatus::Scheduled;
        game.league = Some(game.competitions[0].clone());
        let before = crate::commands::game_json::game_json(&game);
        state.set_game(game);
        assert_eq!(
            advance_to_next_season_internal(&state, Career::Active).unwrap_err(),
            "be.error.seasonNotComplete"
        );
        assert_eq!(crate::commands::game_json::active_game_json(&state), before);
    }

    /// Given a rolled-over season, when rollover is requested again,
    /// then it is refused with no second date tick, prize payment or reset.
    #[test]
    fn rolling_over_twice_is_refused() {
        let state = StateManager::new();
        state.set_game(completed_checkpoint());
        advance_to_next_season_internal(&state, Career::Active).unwrap();
        let before = crate::commands::game_json::active_game_json(&state);
        assert_eq!(
            advance_to_next_season_internal(&state, Career::Active).unwrap_err(),
            "be.error.seasonNotComplete"
        );
        assert_eq!(crate::commands::game_json::active_game_json(&state), before);
    }

    /// Given a finished season whose failed objective triggers dismissal,
    /// when it rolls over, then the new season, summary and firing are one operation.
    #[test]
    fn the_board_can_fire_at_rollover() {
        let state = StateManager::new();
        let mut game = completed_checkpoint();
        game.manager.satisfaction = 20;
        game.manager.warning_stage = 1;
        game.board_objectives.push(BoardObjective {
            id: "objective".into(),
            objective_type: ObjectiveType::LeaguePosition,
            description: "Win the league".into(),
            target: 1,
            met: false,
        });
        state.set_game(game);
        let response = advance_to_next_season_internal(&state, Career::Active).unwrap();
        assert_eq!(response["action"], "fired");
        assert_eq!(response["summary"]["season"], 2025);
        assert_eq!(response["game"]["competitions"][0]["season"], 2026);
        assert!(response["game"]["manager"]["team_id"].is_null());
    }

    /// Given a finished season and a manager already out of work before it ends; when the season
    /// rolls over; then the response does not say he was fired: the rollover dismissed nobody
    /// (#1208: he was shown the sacking letter for his old club again, every season).
    #[test]
    fn an_unemployed_manager_rolling_the_season_over_is_not_fired_again() {
        let state = StateManager::new();
        let mut game = completed_checkpoint();
        // Sacked as the game records it: a stint at his club, closed. A manager with no stint at all
        // has never had a club and is shown no league (#1270).
        let club = game.manager.team_id.clone().unwrap();
        game.manager
            .career_history
            .push(domain::manager::ManagerCareerEntry::open(
                club.clone(),
                club,
                "2024-07-01".to_string(),
            ));
        game.manager.fire("2025-03-01");
        state.set_game(game);

        let response = advance_to_next_season_internal(&state, Career::Active).unwrap();

        assert!(
            response.get("action").is_none(),
            "{:?}",
            response.get("action")
        );
        assert_eq!(response["summary"]["season"], 2025);
        assert!(response["game"]["manager"]["team_id"].is_null());
    }

    /// Given one saved checkpoint loaded twice, when the shared command used by both adapters runs,
    /// then both games are identical, including generated fixture identities.
    #[test]
    fn the_tool_and_the_command_agree() {
        let directory = tempfile::tempdir().unwrap();
        let mut writer = db::save_manager::SaveManager::init(directory.path()).unwrap();
        let save_id = writer
            .create_save(&completed_checkpoint(), "Parity")
            .unwrap();
        drop(writer);
        let mut first_reader = db::save_manager::SaveManager::init(directory.path()).unwrap();
        let first = first_reader.load_game(&save_id).unwrap();
        drop(first_reader);
        let mut second_reader = db::save_manager::SaveManager::init(directory.path()).unwrap();
        let second = second_reader.load_game(&save_id).unwrap();
        let command = StateManager::new();
        let tool = StateManager::new();
        command.set_game(first);
        tool.set_game(second);
        let command_result = advance_to_next_season_internal(&command, Career::Active).unwrap();
        let tool_result = advance_to_next_season_internal(&tool, Career::Active).unwrap();
        let ids = |result: &serde_json::Value| {
            result["game"]["competitions"][0]["fixtures"]
                .as_array()
                .unwrap()
                .iter()
                .map(|fixture| fixture["id"].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&command_result),
            ids(&tool_result),
            "same checkpoint must regenerate identical fixture IDs"
        );
        assert!(
            command_result["game"] == tool_result["game"],
            "same checkpoint must produce an identical game"
        );
    }
}
