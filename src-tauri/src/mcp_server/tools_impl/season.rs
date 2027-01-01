//! MCP tool implementations: season

use mcp_results::season::{
    AvailableJobs, AwardWinner, BoardExpectation, BoardMandate, BoardPreview, JobApplication,
    JobApplicationOutcome, JobOpening, SeasonAdvanced, SeasonAwards, SeasonStatus,
};
use ofm_core::board_view::{BoardExpectationView, MandateScope};
use ofm_core::firing::WarningCause;

use crate::commands::season::get_league_season_awards_internal;
use crate::mcp_server::context::McpContext;
use crate::mcp_server::tools_impl::helpers::require_game;
use domain::world_history::HistoricalPlayerAwardWinner;
use ofm_core::game::Game;
use ofm_core::state::{Career, StateManager};
use std::sync::Arc;

/// Where the user's season stands, for the agent's status tools.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SeasonProgress {
    /// `season_advance` will roll the season over.
    Complete,
    /// League fixtures left in the tables that decide the season (`end_of_season::season_tables`).
    OwnLeagueLeft(usize),
    /// Those tables are played out, but the season is not over: another division of his country is
    /// still playing.
    OtherDivisionsStillPlaying,
    NoLeague,
}

/// The verdict is the game's own rule, `end_of_season::is_season_complete`, the one
/// `season_advance` is refused by, and the count is over the same tables it judges
/// (`season_tables`). Counting the `game.league` mirror told an agent "complete" while a lower
/// division still had rounds to play (Brazil's second division starts two months after its first),
/// and "your league has played all its fixtures" through an Argentine Clausura, the mirror being
/// the finished Apertura.
pub(crate) fn season_progress(game: &Game) -> SeasonProgress {
    if ofm_core::end_of_season::is_season_complete(game) {
        return SeasonProgress::Complete;
    }
    let tables = ofm_core::end_of_season::season_tables(game);
    if tables.is_empty() {
        return SeasonProgress::NoLeague;
    }
    let remaining_fixtures = tables
        .iter()
        .flat_map(|table| &table.fixtures)
        .filter(|fixture| {
            fixture.counts_for_league_standings()
                && fixture.status != domain::league::FixtureStatus::Completed
        })
        .count();
    if remaining_fixtures == 0 {
        SeasonProgress::OtherDivisionsStillPlaying
    } else {
        SeasonProgress::OwnLeagueLeft(remaining_fixtures)
    }
}

// ─── season_check_complete ──────────────────────────────────────────────────

pub fn season_check_complete(ctx: Arc<McpContext>) -> Result<SeasonStatus, String> {
    let game = require_game(&ctx.state_manager)?;
    Ok(season_status(&game))
}

fn season_status(game: &Game) -> SeasonStatus {
    match season_progress(game) {
        SeasonProgress::Complete => SeasonStatus::Complete {},
        SeasonProgress::OwnLeagueLeft(remaining_fixtures) => {
            SeasonStatus::InProgress { remaining_fixtures }
        }
        SeasonProgress::OtherDivisionsStillPlaying => SeasonStatus::OtherDivisionsStillPlaying {},
        SeasonProgress::NoLeague => SeasonStatus::NoLeague {},
    }
}

// ─── season_advance ─────────────────────────────────────────────────────────

pub fn season_advance(ctx: Arc<McpContext>) -> Result<SeasonAdvanced, String> {
    let output = season_advance_for_state(&ctx.state_manager)?;
    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }
    Ok(output)
}

fn season_advance_for_state(
    state: &ofm_core::state::StateManager,
) -> Result<SeasonAdvanced, String> {
    let response = crate::commands::season::advance_to_next_season_internal(state, Career::Active)?;
    Ok(SeasonAdvanced {
        fired: response["action"] == "fired",
        summary: response["summary"].clone(),
    })
}

// ─── help_find_tool ─────────────────────────────────────────────────────────

// ─── season_board_expectation ───────────────────────────────────────────────

/// The board's target for the agent's league season, read through the command's own adapter.
pub fn season_board_expectation(ctx: Arc<McpContext>) -> Result<BoardExpectation, String> {
    let view = crate::commands::slices::get_board_expectation_internal(&ctx.state_manager)?;
    Ok(board_expectation_result(view))
}

fn board_expectation_result(view: Option<BoardExpectationView>) -> BoardExpectation {
    BoardExpectation {
        mandate: view.map(|view| BoardMandate {
            competition: view.competition_name,
            season: view.season,
            in_play: view.in_play,
            scope: scope_name(view.scope).to_string(),
            position_target: view.position_target,
            points_floor: view.points_floor,
            requested_points: view.requested_points,
            games: view.games,
            place: view.progress.place,
            clubs: view.progress.clubs,
            points: view.progress.points,
            played: view.progress.played,
            remaining: view.progress.remaining,
            judged: view.pace.judged,
            earned: view.pace.earned,
            expected_points: view.pace.expected,
            on_course_from: view.pace.on_course_from,
            on_course: view.pace.on_course,
            ovr_rank: view.basis.map(|basis| basis.ovr_rank),
            pressure_results: view.pressure.results,
            pressure_finance: view.pressure.finance,
            pressure_review: view.pressure.review,
            blamed: match view.pressure.cause {
                WarningCause::Results => "results",
                WarningCause::Finances => "finances",
                WarningCause::Both => "both",
            }
            .to_string(),
        }),
    }
}

fn scope_name(scope: MandateScope) -> &'static str {
    match scope {
        MandateScope::FullEdition => "full_edition",
        MandateScope::MatchesLeft => "matches_left",
    }
}

/// The screens' preview of a club's board (`ofm_core::board_preview`), as the job, inbox and
/// club-choice tools word it to an agent.
pub(crate) fn board_preview_result(preview: ofm_core::board_preview::BoardPreview) -> BoardPreview {
    let asked = preview.expectation;
    BoardPreview {
        competition: asked.competition_name,
        season: asked.season,
        scope: scope_name(asked.scope).to_string(),
        position_target: asked.position_target,
        points_floor: asked.points_floor,
        games: asked.games,
        expected_wins: asked.expected_wins,
        wage_budget_percent: preview.wage_budget_percent,
        ovr_rank: asked.basis.map(|basis| basis.ovr_rank),
    }
}

/// What the board of `team_id` would ask if the agent took the job there today. It reads the `game`
/// the jobs or offers were listed from: the user may load another career in the meantime.
pub(crate) fn job_board_preview(game: &Game, team_id: &str) -> Option<BoardPreview> {
    ofm_core::board_preview::job_board_preview(game.clone(), team_id).map(board_preview_result)
}

// ─── season_get_awards ──────────────────────────────────────────────────────

/// The club an award names, as the agent reads it. A winner at no club has no name stored (the
/// screens word it in the player's language), so the agent, who reads English, is told so.
fn award_team_label(team_name: &str) -> String {
    if team_name.is_empty() {
        "Free Agent".to_string()
    } else {
        team_name.to_string()
    }
}

pub fn season_get_awards(ctx: Arc<McpContext>) -> Result<SeasonAwards, String> {
    let game = require_game(&ctx.state_manager)?;
    // The screen's awards: the user's league (`end_of_season::user_division`), so an agent and the
    // player read the same race.
    let awards = ofm_core::season_awards::user_division_season_awards(&game);

    let winners = |entries: &[ofm_core::season_awards::AwardEntry]| -> Vec<AwardWinner> {
        entries
            .iter()
            .map(|e| AwardWinner {
                name: e.player_name.clone(),
                team: award_team_label(&e.team_name),
                value: e.value,
            })
            .collect()
    };

    Ok(SeasonAwards {
        golden_boot: winners(&awards.golden_boot),
        assist_king: winners(&awards.assist_king),
        player_of_year: winners(&awards.player_of_year),
        clean_sheet_king: winners(&awards.clean_sheet_king),
        most_appearances: winners(&awards.most_appearances),
        young_player: winners(&awards.young_player),
        manager_of_season: awards
            .manager_of_season
            .iter()
            .map(|e| AwardWinner {
                name: e.manager_name.clone(),
                team: award_team_label(&e.team_name),
                value: e.value,
            })
            .collect(),
    })
}

// ─── season_get_league_awards ───────────────────────────────────────────────

/// One league's recorded winners for a finished season, through the read the Tauri command uses.
pub fn season_get_league_awards(
    ctx: Arc<McpContext>,
    competition_id: String,
    season: u32,
) -> Result<SeasonAwards, String> {
    league_awards_for_state(&ctx.state_manager, &competition_id, season)
}

fn league_awards_for_state(
    state: &StateManager,
    competition_id: &str,
    season: u32,
) -> Result<SeasonAwards, String> {
    let record = get_league_season_awards_internal(state, Career::Active, competition_id, season)?;
    let Some(record) = record else {
        return Err(state
            .get_game(|game| no_league_awards(game, competition_id, season))
            .unwrap_or_else(|| "be.error.noActiveGameSession".to_string()));
    };
    let winner = |entry: Option<HistoricalPlayerAwardWinner>| -> Vec<AwardWinner> {
        entry
            .into_iter()
            .map(|e| AwardWinner {
                team: award_team_label(&e.team_name),
                name: e.player_name,
                value: e.value,
            })
            .collect()
    };
    Ok(SeasonAwards {
        golden_boot: winner(record.golden_boot),
        assist_king: winner(record.assist_king),
        player_of_year: winner(record.player_of_year),
        clean_sheet_king: winner(record.clean_sheet_king),
        most_appearances: winner(record.most_appearances),
        young_player: winner(record.young_player),
        manager_of_season: record
            .manager_of_season
            .into_iter()
            .map(|e| AwardWinner {
                team: award_team_label(&e.team_name),
                name: e.manager_name,
                value: e.value,
            })
            .collect(),
    })
}

/// Says which leagues do have awards for the season, or which seasons do: no other tool gives an
/// agent a league's id.
fn no_league_awards(game: &Game, competition_id: &str, season: u32) -> String {
    let recorded = || {
        game.world_history
            .season_awards
            .iter()
            .filter_map(|record| Some((record.season, record.competition_id.as_deref()?)))
    };
    let leagues: Vec<String> = recorded()
        .filter(|(recorded_season, _)| *recorded_season == season)
        .map(|(_, id)| {
            game.competitions
                .iter()
                .find(|competition| competition.id == id)
                .map_or_else(
                    || id.to_string(),
                    |league| format!("{id} ({})", league.name),
                )
        })
        .collect();
    if !leagues.is_empty() {
        return format!(
            "No awards are recorded for '{competition_id}' in season {season}. Leagues with awards that season: {}",
            leagues.join(", ")
        );
    }
    let mut seasons: Vec<u32> = recorded().map(|(season, _)| season).collect();
    seasons.dedup();
    if seasons.is_empty() {
        return "No league's awards are recorded yet: they are kept when its season rolls over"
            .to_string();
    }
    let seasons: Vec<String> = seasons.iter().map(u32::to_string).collect();
    format!(
        "No league's awards are recorded for season {season}. Seasons with awards: {}",
        seasons.join(", ")
    )
}

// ─── jobs_available ─────────────────────────────────────────────────────────

pub fn jobs_available(ctx: Arc<McpContext>) -> Result<AvailableJobs, String> {
    available_jobs_for_state(&ctx.state_manager)
}

fn available_jobs_for_state(state: &StateManager) -> Result<AvailableJobs, String> {
    let mut game = require_game(state)?;
    let openings = ofm_core::job_offers::get_available_jobs(&game);
    ofm_core::board_preview::drop_what_no_preview_reads(&mut game);
    let jobs = openings
        .into_iter()
        .map(|job| JobOpening {
            board_preview: job_board_preview(&game, &job.team_id),
            team_id: job.team_id,
            team_name: job.team_name,
            city: job.city,
            reputation: job.reputation,
            last_league_position: job.last_league_position,
        })
        .collect();
    Ok(AvailableJobs { jobs })
}

// ─── jobs_apply ──────────────────────────────────────────────────────────────

// ─── jobs_apply ──────────────────────────────────────────────────────────────

pub fn jobs_apply<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    team_id: String,
) -> Result<JobApplication, String> {
    let response = crate::commands::jobs::apply_for_job_internal(
        &ctx.state_manager,
        Career::Active,
        &team_id,
    )?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    use ofm_core::job_offers::JobApplicationResult as Applied;
    let outcome = match response.result {
        Applied::Hired => JobApplicationOutcome::Hired,
        Applied::Rejected => JobApplicationOutcome::Rejected,
        Applied::InvalidTeam => JobApplicationOutcome::InvalidTeam,
        Applied::AlreadyEmployed => JobApplicationOutcome::AlreadyEmployed,
        Applied::SameTeam => JobApplicationOutcome::SameTeam,
        Applied::NotBetterClub => JobApplicationOutcome::NotBetterClub,
    };

    Ok(JobApplication { outcome })
}

// ─── game_new ───────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::{
        available_jobs_for_state, award_team_label, board_expectation_result, jobs_apply,
        league_awards_for_state, season_advance_for_state, season_status,
    };
    use crate::commands::season::{advance_to_next_season_internal, tests::completed_checkpoint};
    use crate::mcp_server::tools_impl::testkit::McpTestApp;
    use domain::league::{CompetitionType, FixtureStatus};
    use mcp_results::season::{JobApplication, JobApplicationOutcome, SeasonStatus};
    use ofm_core::game::{BoardObjective, ObjectiveType};
    use ofm_core::state::StateManager;
    use std::sync::Arc;

    /// Given the board's view of a contract for the matches left, off course, blamed on both
    /// When the agent's result is built from it
    /// Then the agent reads the same target, course and cause the view carries
    #[test]
    fn the_agent_reads_the_boards_own_view() {
        use ofm_core::board_view::{
            BoardExpectationView, BoardPressureView, MandatePace, MandateProgress, MandateScope,
        };
        use ofm_core::firing::WarningCause;
        let view = BoardExpectationView {
            competition_id: "l1".into(),
            competition_name: "Premier Division".into(),
            season: 2026,
            in_play: true,
            scope: MandateScope::MatchesLeft,
            position_target: None,
            points_floor: 20,
            requested_points: 23.0,
            games: 20,
            expected_wins: 5,
            progress: MandateProgress {
                place: Some(17),
                clubs: 20,
                points: 6,
                won: 1,
                played: 8,
                remaining: 12,
            },
            pace: MandatePace {
                judged: 8,
                earned: 6,
                expected: 9.5,
                line: 8.3,
                on_course_from: 9,
                on_course: false,
            },
            basis: None,
            pressure: BoardPressureView {
                results: -10,
                finance: -6,
                review: 0,
                drift: 1,
                cause: WarningCause::Both,
            },
        };

        let mandate = board_expectation_result(Some(view))
            .mandate
            .expect("the board set a target");

        assert_eq!(mandate.scope, "matches_left");
        assert_eq!((mandate.position_target, mandate.points_floor), (None, 20));
        assert_eq!((mandate.place, mandate.remaining), (Some(17), 12));
        assert_eq!((mandate.earned, mandate.on_course_from), (6, 9));
        assert!(!mandate.on_course);
        assert_eq!(mandate.ovr_rank, None);
        assert_eq!(
            (mandate.pressure_results, mandate.pressure_finance),
            (-10, -6)
        );
        assert_eq!(mandate.blamed, "both");
    }

    /// Given no board view: the user out of work, or set no target
    /// When the agent's result is built from it
    /// Then the agent reads no target
    #[test]
    fn the_agent_reads_no_target_without_a_board_view() {
        assert_eq!(board_expectation_result(None).mandate, None);
    }

    /// Given a job open at a club whose board has set its mandate, and one at a club in no league
    /// When the agent lists the jobs
    /// Then the first carries what its board would ask, as the screens' preview has it, and the
    ///      text says it; the second carries none
    #[test]
    fn a_listed_job_carries_what_its_board_would_ask() {
        use crate::commands::board_preview::{
            get_job_board_preview_internal, tests::career_with_a_vacant_club,
        };
        let (mut game, vacant) = career_with_a_vacant_club();
        let mut no_league = game.teams[1].clone();
        no_league.id = "no-league".into();
        no_league.name = "No League FC".into();
        game.teams.push(no_league);
        let state = StateManager::new();
        state.set_game(game);
        let screens = get_job_board_preview_internal(&state, &vacant)
            .expect("a game is loaded")
            .expect("the club has a mandate");

        let listed = available_jobs_for_state(&state).expect("a game is loaded");

        let opening = |club: &str| {
            listed
                .jobs
                .iter()
                .find(|job| job.team_id == club)
                .unwrap_or_else(|| panic!("{club} has a job open"))
        };
        let asked = opening(&vacant)
            .board_preview
            .as_ref()
            .expect("its board would set a target");
        assert_eq!(asked.scope, "full_edition");
        assert_eq!(asked.position_target, screens.expectation.position_target);
        assert_eq!(asked.points_floor, screens.expectation.points_floor);
        assert_eq!(asked.games, screens.expectation.games);
        assert_eq!(asked.expected_wins, screens.expectation.expected_wins);
        assert_eq!(asked.wage_budget_percent, screens.wage_budget_percent);
        // A rival in the agent's own division: it knows the squad.
        assert!(asked.ovr_rank.is_some());
        assert!(listed.to_string().contains(&format!("would ask: {asked}.")));
        assert_eq!(opening("no-league").board_preview, None);
    }

    /// Given an agent out of work, who knows no squad, and a job open at a club with a mandate
    /// When the agent lists the jobs
    /// Then the job says what its board would ask and not how its squad ranks, in the text neither
    #[test]
    fn a_job_listed_to_an_agent_out_of_work_does_not_rank_the_squad() {
        use crate::commands::board_preview::tests::career_with_a_vacant_club;
        let (mut game, vacant) = career_with_a_vacant_club();
        let own = game.manager.team_id.clone();
        game.manager.fire("2031-07-01");
        for team in &mut game.teams {
            if Some(&team.id) == own.as_ref() {
                team.manager_id = None;
            }
        }
        let state = StateManager::new();
        state.set_game(game);

        let listed = available_jobs_for_state(&state).expect("a game is loaded");

        let asked = listed
            .jobs
            .iter()
            .find(|job| job.team_id == vacant)
            .and_then(|job| job.board_preview.as_ref())
            .expect("its board would set a target");
        assert!(asked.points_floor > 0);
        assert_eq!(asked.ovr_rank, None);
        assert!(!listed.to_string().contains("Club OVR rank"));
    }

    /// Given an award won by a player at no club (no team name stored)
    /// When the agent reads it
    /// Then the team column says "Free Agent", never a blank cell; a club keeps its name.
    #[test]
    fn an_award_won_at_no_club_reads_free_agent_to_the_agent() {
        assert_eq!(award_team_label(""), "Free Agent");
        assert_eq!(award_team_label("Alpha FC"), "Alpha FC");
    }

    /// A career whose league has been rolled over with a nine-goal top scorer, and that league as
    /// it finished.
    fn with_a_leagues_awards_recorded() -> (StateManager, domain::league::League) {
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
        let state = StateManager::new();
        state.set_game(game);
        advance_to_next_season_internal(&state, ofm_core::state::Career::Active).unwrap();
        (state, league)
    }

    /// Given a league whose finished season has been rolled over
    /// When the agent asks for its awards that season
    /// Then it reads the recorded top scorer.
    #[test]
    fn a_leagues_recorded_awards_are_read() {
        let (state, league) = with_a_leagues_awards_recorded();

        let awards = league_awards_for_state(&state, &league.id, league.season).unwrap();

        assert_eq!(awards.golden_boot.len(), 1);
        assert_eq!(awards.golden_boot[0].value, 9.0);
    }

    /// Given a season for which one league has awards
    /// When the agent asks for a league that has none
    /// Then the error names the league it can ask for.
    #[test]
    fn a_miss_names_the_leagues_that_have_awards() {
        let (state, league) = with_a_leagues_awards_recorded();

        let miss = league_awards_for_state(&state, "nowhere", league.season).unwrap_err();

        assert!(miss.contains(&league.id), "{miss}");
    }

    /// A world with four seasons behind it, the last three of them played, and its first league.
    fn with_four_past_seasons() -> (StateManager, domain::league::League) {
        let game = crate::commands::board_preview::tests::world_with_a_past(4);
        let league = game
            .competitions
            .iter()
            .find(|competition| competition.kind == CompetitionType::League)
            .expect("the world has a league")
            .clone();
        let state = StateManager::new();
        state.set_game(game);
        (state, league)
    }

    /// Given a career's world whose last three seasons were played
    /// When an agent asks for a league's awards of the first of them
    /// Then it reads that season's top scorer.
    #[test]
    fn a_played_past_seasons_awards_are_read() {
        let (state, league) = with_four_past_seasons();

        let awards = league_awards_for_state(&state, &league.id, league.season - 3).unwrap();

        assert_eq!(awards.golden_boot.len(), 1);
        assert!(awards.golden_boot[0].value > 0.0);
    }

    /// Given a career's world with an older season that was not played
    /// When an agent asks for a league's awards of that season
    /// Then it is told that there are none, and which seasons have them.
    #[test]
    fn a_past_season_nobody_played_has_no_awards() {
        let (state, league) = with_four_past_seasons();

        let miss = league_awards_for_state(&state, &league.id, league.season - 4).unwrap_err();

        assert_eq!(
            miss,
            format!(
                "No league's awards are recorded for season {}. Seasons with awards: {}, {}, {}",
                league.season - 4,
                league.season - 1,
                league.season - 2,
                league.season - 3
            )
        );
    }

    /// The completed checkpoint with a second English division that has kicked off and still has a
    /// round to play after today (the shape of Brazil's staggered second division).
    fn with_a_second_division_still_playing() -> ofm_core::game::Game {
        use domain::league::{Fixture, League, MatchResult, StandingEntry};
        let mut game = completed_checkpoint();
        let played = Fixture {
            id: "second-first".into(),
            competition_id: "second".into(),
            date: "2025-06-01".into(),
            home_team_id: "b1".into(),
            away_team_id: "b2".into(),
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals: 1,
                away_goals: 0,
                report: Some(Default::default()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let to_come = Fixture {
            id: "second-return".into(),
            competition_id: "second".into(),
            date: "2025-06-20".into(),
            home_team_id: "b2".into(),
            away_team_id: "b1".into(),
            status: FixtureStatus::Scheduled,
            ..Default::default()
        };
        let mut b1 = StandingEntry::new("b1".into());
        b1.played = 1;
        let mut b2 = StandingEntry::new("b2".into());
        b2.played = 1;
        game.competitions.push(League {
            id: "second".into(),
            name: "Second Division".into(),
            season: 2025,
            participant_ids: vec!["b1".into(), "b2".into()],
            country_id: Some("ENG".into()),
            fixtures: vec![played, to_come],
            standings: vec![b1, b2],
            ..Default::default()
        });
        game
    }

    /// Given a split season whose Apertura is finished, the `game.league` mirror, while the
    ///      Clausura, which the user's club also plays in, has a fixture to come
    /// When the agent asks whether the season is complete
    /// Then it is in progress with that fixture left (it said the user's league had played all its
    ///      fixtures, reading the mirror)
    #[test]
    fn a_split_season_counts_the_table_still_playing() {
        use domain::league::{Fixture, League};
        let mut game = completed_checkpoint();
        game.competitions.push(League {
            id: "clausura".into(),
            name: "Clausura".into(),
            season: 2025,
            participant_ids: vec!["home".into(), "away".into()],
            country_id: Some("ENG".into()),
            fixtures: vec![Fixture {
                id: "clausura-first".into(),
                competition_id: "clausura".into(),
                date: "2025-06-20".into(),
                home_team_id: "home".into(),
                away_team_id: "away".into(),
                status: FixtureStatus::Scheduled,
                ..Default::default()
            }],
            ..Default::default()
        });

        assert_eq!(
            season_status(&game),
            SeasonStatus::InProgress {
                remaining_fixtures: 1
            }
        );
    }

    /// Given the user's league has played every fixture and nothing else in his country is playing
    /// When the agent asks whether the season is complete
    /// Then it is
    #[test]
    fn a_finished_season_reads_complete() {
        assert_eq!(
            season_status(&completed_checkpoint()),
            SeasonStatus::Complete {}
        );
    }

    /// Given the user's league has played every fixture but a second division of his country still
    ///      has a round to play
    /// When the agent asks whether the season is complete
    /// Then it is not: the other division is still playing, and `season_advance` is refused alike
    ///      (it read Complete, and the advance was then refused)
    #[test]
    fn a_division_still_playing_keeps_the_season_open() {
        let game = with_a_second_division_still_playing();

        assert_eq!(
            season_status(&game),
            SeasonStatus::OtherDivisionsStillPlaying {}
        );
        let state = StateManager::new();
        state.set_game(game);
        assert_eq!(
            season_advance_for_state(&state).map(|_| ()),
            Err("be.error.seasonNotComplete".to_string())
        );
    }

    fn game_value(state: &StateManager) -> serde_json::Value {
        crate::commands::game_json::active_game_json(state)
    }

    /// Given every required fixture completed, when the MCP adapter advances the season,
    /// then the season, table, fixtures, player stats and returned summary all roll over.
    #[test]
    fn season_advance_rolls_the_season_over() {
        let state = StateManager::new();
        state.set_game(completed_checkpoint());
        let advanced = season_advance_for_state(&state).unwrap();
        let text = advanced.to_string();
        let after = state.get_game(Clone::clone).unwrap();
        assert_eq!(after.competitions[0].season, 2026);
        assert!(after.competitions[0]
            .standings
            .iter()
            .all(|row| row.played == 0 && row.points == 0));
        assert_eq!(
            after.competitions[0]
                .fixtures
                .iter()
                .filter(|fixture| fixture.competition == domain::league::FixtureCompetition::League)
                .count(),
            2
        );
        assert!(after.competitions[0]
            .fixtures
            .iter()
            .all(|fixture| fixture.status == FixtureStatus::Scheduled && fixture.result.is_none()));
        assert!(after
            .players
            .iter()
            .all(|player| player.stats.goals == 0 && player.stats.appearances == 0));
        assert!(text.starts_with("## Season Advanced"), "{text}");
        assert!(text.contains("Completed Season Summary"), "{text}");
        assert!(!text.contains("Day Advanced"), "{text}");
    }

    /// Given a required scheduled fixture, when the MCP adapter requests rollover,
    /// then the exact season-not-complete key is returned without changing any game state.
    #[test]
    fn rolling_over_before_completion_is_refused() {
        let state = StateManager::new();
        let mut game = completed_checkpoint();
        game.competitions[0].fixtures[0].status = FixtureStatus::Scheduled;
        game.league = Some(game.competitions[0].clone());
        state.set_game(game);
        let before = game_value(&state);
        assert_eq!(
            season_advance_for_state(&state).unwrap_err(),
            "be.error.seasonNotComplete"
        );
        assert_eq!(game_value(&state), before);
    }

    /// Given a season just rolled over, when the MCP adapter requests another rollover,
    /// then it is refused without another prize payment, date tick or stats reset.
    #[test]
    fn rolling_over_twice_is_refused() {
        let state = StateManager::new();
        state.set_game(completed_checkpoint());
        season_advance_for_state(&state).unwrap();
        let before = game_value(&state);
        assert_eq!(
            season_advance_for_state(&state).unwrap_err(),
            "be.error.seasonNotComplete"
        );
        assert_eq!(game_value(&state), before);
    }

    /// Given a completed season with dismissal-triggering objectives,
    /// when the MCP adapter rolls over, then it returns the summary and firing together.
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
        let advanced = season_advance_for_state(&state).unwrap();
        let text = advanced.to_string();
        let after = state.get_game(Clone::clone).unwrap();
        assert_eq!(after.competitions[0].season, 2026);
        assert!(after.manager.team_id.is_none());
        assert!(text.contains("Completed Season Summary"), "{text}");
        assert!(text.contains("You have been fired"), "{text}");
        assert!(advanced.fired);
    }

    /// Given one database save loaded through two fresh readers,
    /// when the Tauri command and MCP adapter roll over their copies,
    /// then the complete games agree, including every generated fixture identity.
    #[test]
    fn the_tool_and_the_command_agree() {
        let directory = tempfile::tempdir().unwrap();
        let mut writer = db::save_manager::SaveManager::init(directory.path()).unwrap();
        let id = writer
            .create_save(&completed_checkpoint(), "Parity")
            .unwrap();
        drop(writer);
        let mut first_reader = db::save_manager::SaveManager::init(directory.path()).unwrap();
        let first = first_reader.load_game(&id).unwrap();
        drop(first_reader);
        let mut second_reader = db::save_manager::SaveManager::init(directory.path()).unwrap();
        let second = second_reader.load_game(&id).unwrap();
        let command = StateManager::new();
        let tool = StateManager::new();
        command.set_game(first);
        tool.set_game(second);
        advance_to_next_season_internal(&command, ofm_core::state::Career::Active).unwrap();
        season_advance_for_state(&tool).unwrap();
        let command_game = game_value(&command);
        let tool_game = game_value(&tool);
        let ids = |game: &serde_json::Value| {
            game["competitions"][0]["fixtures"]
                .as_array()
                .unwrap()
                .iter()
                .map(|fixture| fixture["id"].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(&command_game),
            ids(&tool_game),
            "same checkpoint must regenerate identical fixture IDs"
        );
        assert_eq!(
            command_game, tool_game,
            "same checkpoint must produce an identical game"
        );
    }

    /// Given an agent out of work and a vacant club of his standing
    /// When he applies for the job
    /// Then the reply says hired, he manages the club and the screens are told once.
    #[test]
    fn a_successful_job_application_reads_hired() {
        let app = McpTestApp::new(crate::commands::jobs::tests::state_in_career(2));

        let applied = jobs_apply(Arc::clone(&app.ctx), "team-9".to_string());

        assert_eq!(
            applied,
            Ok(JobApplication {
                outcome: JobApplicationOutcome::Hired
            })
        );
        assert_eq!(app.game().manager.team_id.as_deref(), Some("team-9"));
        assert_eq!(app.changes_announced(), 1);
    }

    /// Given an agent out of work
    /// When he applies to a club that does not exist
    /// Then the reply is an outcome, not an error: invalid team, and he is still out of work.
    #[test]
    fn a_job_application_to_no_club_reads_invalid_team() {
        let app = McpTestApp::new(crate::commands::jobs::tests::state_in_career(2));

        let applied = jobs_apply(Arc::clone(&app.ctx), "nowhere".to_string());

        assert_eq!(
            applied,
            Ok(JobApplication {
                outcome: JobApplicationOutcome::InvalidTeam
            })
        );
        assert_eq!(app.game().manager.team_id, None);
    }

    /// Given the manager of a club
    /// When he applies for the job he holds
    /// Then the reply says it is the same team.
    #[test]
    fn a_job_application_to_his_own_club_reads_same_team() {
        let state = crate::commands::jobs::tests::state_in_career(2);
        state.update_game(|game| game.manager.hire("team-9".to_string()));
        let app = McpTestApp::new(state);

        let applied = jobs_apply(Arc::clone(&app.ctx), "team-9".to_string());

        assert_eq!(
            applied,
            Ok(JobApplication {
                outcome: JobApplicationOutcome::SameTeam
            })
        );
    }

    /// Given no active game
    /// When an agent applies for a job
    /// Then it is told there is no session.
    #[test]
    fn a_job_application_needs_an_active_game() {
        let app = McpTestApp::new(StateManager::new());

        let refused = jobs_apply(Arc::clone(&app.ctx), "team-9".to_string());

        assert_eq!(
            refused.err().as_deref(),
            Some("be.error.noActiveGameSession")
        );
    }
}
