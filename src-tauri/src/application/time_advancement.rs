use domain::date::Day;
use log::info;
use serde::Serialize;
use ts_rs::TS;

use super::dismissal::JobAtStart;
use crate::commands::round_summary::{build_round_summary_dto, RoundSummaryDto};
use ofm_core::advance_results::{collect_advance_results, AdvanceMatchResult};
use ofm_core::game::Game;
use ofm_core::live_match_manager::{self, MatchMode};
use ofm_core::state::{Career, StateManager};
use ofm_core::turn::{build_cup_round_summaries, CupRoundSummary};

/// How a day advanced in a mode ended. Every ending is sent with the same fields, and a field that
/// only another one fills is sent as null, which is what `()` is in JSON.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ModeAdvanceOutcome {
    /// The user's match is open, and the day waits for it to be finished.
    LiveMatch {
        game: (),
        // The engine's types have no TypeScript yet, and some share a name with other wire types.
        #[ts(type = "unknown")]
        snapshot: Box<engine::MatchSnapshot>,
        fixture_index: usize,
        competition_id: String,
        fixture_id: String,
        mode: String,
    },
    /// The day passed.
    Advanced {
        game: Box<Game>,
        snapshot: (),
        fixture_index: (),
        competition_id: (),
        fixture_id: (),
        mode: (),
    },
    /// The day passed, and the board sacked the manager that day.
    Fired {
        game: Box<Game>,
        snapshot: (),
        fixture_index: (),
        competition_id: (),
        fixture_id: (),
        mode: (),
    },
}

impl ModeAdvanceOutcome {
    /// The ending of a day that passed and left `game`, begun by the manager with `job`.
    fn of_a_passed_day(game: &Game, job: JobAtStart) -> Self {
        let sacked = job.was_lost(game);
        let game = Box::new(game.clone());
        if sacked {
            Self::Fired {
                game,
                snapshot: (),
                fixture_index: (),
                competition_id: (),
                fixture_id: (),
                mode: (),
            }
        } else {
            Self::Advanced {
                game,
                snapshot: (),
                fixture_index: (),
                competition_id: (),
                fixture_id: (),
                mode: (),
            }
        }
    }
}

/// What advancing in a mode answers: how the day ended, and what it brought.
#[derive(Debug, Clone, Serialize, TS)]
pub struct AdvanceTimeWithModeResponse {
    #[serde(flatten)]
    pub outcome: ModeAdvanceOutcome,
    pub round_summary: Option<RoundSummaryDto>,
    /// The user's cup ties of the day, shown beside the league round; empty on a league-only day.
    pub cup_round_summaries: Vec<CupRoundSummary>,
    /// Matches finished during this advance (user's competitions + nationals).
    pub results: Vec<AdvanceMatchResult>,
    /// Set when a weekly auto-save was due and could not be written (#1181): a key the screen shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub auto_save_error: Option<String>,
}

pub fn advance_time_with_mode(
    state: &StateManager,
    career: Career,
    mode: &str,
) -> Result<AdvanceTimeWithModeResponse, String> {
    let _operation = super::live_session::idle_operation(state)?;
    info!("[cmd] advance_time_with_mode: mode={}", mode);
    // Delegation advances the day without starting a match session.
    if mode != "delegate" {
        super::live_match::parse_match_mode(mode)?;
    }

    // The whole day-start sequence runs under the game lock (update_game) so a
    // concurrent GUI/MCP mutation is never clobbered by writing back a stale
    // whole-game clone. Stats captures are appended and the live session is
    // stored only after the game lock is released, so the two state mutexes
    // are never held at once.
    let mut captures = Vec::new();
    let (response, session_out) = state.update_game_for(career, |game| {
        advance_day_in_mode(game, mode, &mut captures)
    })??;

    for capture in captures {
        state.append_stats_state(capture);
    }
    if let Some(session) = session_out {
        state.set_live_match(session);
    }

    Ok(response)
}

use ofm_core::matchday::LeagueRoundContext;

/// What a day answers, and the live match it opened, if it did.
type AdvancedDay = (
    AdvanceTimeWithModeResponse,
    Option<live_match_manager::LiveMatchSession>,
);

fn advance_day_in_mode(
    game: &mut Game,
    mode: &str,
    captures: &mut Vec<domain::stats::StatsState>,
) -> Result<AdvancedDay, String> {
    let today = game.clock.today();
    let job = JobAtStart::of(game);
    // Before anything is played, so a round drawn by today's results is known to be new.
    ofm_core::turn::begin_day(game);
    let round_context = ofm_core::matchday::user_league_round_context(game);
    let fixture_date = today.to_iso();
    let user_fixture = game.scheduled_user_fixture_on(&fixture_date);
    info!(
        "[cmd] advance_time_with_mode: date={}, user_team_id={:?}, user_fixture={:?}",
        fixture_date, game.manager.team_id, user_fixture
    );
    match (mode, user_fixture) {
        ("live" | "spectator", Some(fixture)) => {
            advance_live_matchday(game, mode, fixture, today, round_context, job, captures)
        }
        ("delegate", Some(fixture)) => {
            advance_delegated_matchday(game, fixture, today, round_context, job, captures)
                .map(|response| (response, None))
        }
        _ => Ok((
            advance_simulated_day(game, mode, today, round_context, job, captures),
            None,
        )),
    }
}

/// Opens the user's match to be played or watched. A match that a side has too few players for is
/// forfeited instead and the day is finished, so the answer is that of a day already advanced.
fn advance_live_matchday(
    game: &mut Game,
    mode: &str,
    fixture: (Option<usize>, usize),
    today: Day,
    round_context: Option<LeagueRoundContext>,
    job: JobAtStart,
    captures: &mut Vec<domain::stats::StatsState>,
) -> Result<AdvancedDay, String> {
    let (competition_index, index) = fixture;
    // Same hazard as the delegate path: the mirror is swapped before the session is
    // built, and the kick-off can refuse.
    // Called inside `update_game`, which mutates the live game in place,
    // so returning without putting the mirror back leaves the player looking at
    // another competition with no match to explain it.
    let mirror_before_the_swap = game.league.clone();
    if let Some(index) = competition_index {
        let Some(competition) = game.competitions.get(index).cloned() else {
            return Err("be.error.liveMatch.fixtureNotFound".to_string());
        };
        game.league = Some(competition);
    }
    let match_mode = if mode == "live" {
        MatchMode::Live
    } else {
        MatchMode::Spectator
    };
    let allows_extra_time = ofm_core::matchday::fixture_allows_extra_time(game, index);
    let session =
        match live_match_manager::kick_off_live_match(game, index, match_mode, allows_extra_time) {
            Ok(session) => session,
            Err(error) => {
                if ofm_core::matchday::finish_forfeited_matchday_with_capture(
                    game,
                    competition_index,
                    index,
                    &mut |capture| captures.push(capture),
                ) {
                    let round_summary =
                        round_context.and_then(|context| build_round_summary_dto(game, &context));
                    return Ok((advanced_day_response(game, today, round_summary, job), None));
                }
                game.league = mirror_before_the_swap;
                return Err(error);
            }
        };
    let snapshot = session.snapshot();
    let competition_id = session.competition_id.clone();
    let fixture_id = session.fixture_id.clone();
    info!(
        "[cmd] advance_time_with_mode: live_match fixture_idx={}, phase={:?}, home_team={}, away_team={}",
        index,
        snapshot.phase,
        snapshot.home_team.name,
        snapshot.away_team.name
    );

    let today = today.to_iso();
    ofm_core::turn::simulate_other_matches_with_capture(
        game,
        &today,
        Some(index),
        &mut |capture| captures.push(capture),
    );
    if let Some(competition_index) = competition_index {
        if let Some(updated_competition) = game.league.take() {
            game.competitions[competition_index] = updated_competition;
            game.sync_legacy_league();
        }
    }
    let round_summary = round_context
        .as_ref()
        .and_then(|context| build_round_summary_dto(game, context));

    Ok((
        AdvanceTimeWithModeResponse {
            outcome: ModeAdvanceOutcome::LiveMatch {
                game: (),
                snapshot: Box::new(snapshot),
                fixture_index: index,
                competition_id,
                fixture_id,
                mode: mode.to_string(),
            },
            round_summary,
            cup_round_summaries: build_cup_round_summaries(game, &today),
            results: Vec::new(),
            auto_save_error: None,
        },
        Some(session),
    ))
}

fn advance_delegated_matchday(
    game: &mut Game,
    fixture: (Option<usize>, usize),
    today: Day,
    round_context: Option<LeagueRoundContext>,
    job: JobAtStart,
    captures: &mut Vec<domain::stats::StatsState>,
) -> Result<AdvanceTimeWithModeResponse, String> {
    let (competition_index, index) = fixture;
    info!(
        "[cmd] advance_time_with_mode: delegate fixture_idx={}, date={}",
        index,
        today.to_iso()
    );
    // The whole day, in one call, so the harness and this branch cannot drift.
    let outcome = ofm_core::matchday::play_user_matchday_with_capture(
        game,
        competition_index,
        index,
        &mut |capture| captures.push(capture),
    )?;

    // The baseline comes with the outcome, captured before the round was played;
    // reading the table now would report every delta as zero. Built after the day
    // so it describes the round the response is carrying.
    let round_summary = outcome
        .league_round_context
        .or(round_context)
        .and_then(|context| build_round_summary_dto(game, &context));

    Ok(advanced_day_response(game, today, round_summary, job))
}

fn advance_simulated_day(
    game: &mut Game,
    mode: &str,
    today: Day,
    round_context: Option<LeagueRoundContext>,
    job: JobAtStart,
    captures: &mut Vec<domain::stats::StatsState>,
) -> AdvanceTimeWithModeResponse {
    info!(
        "[cmd] advance_time_with_mode: normal_advance date={}, mode={}",
        today.to_iso(),
        mode
    );
    ofm_core::turn::process_day_with_capture(game, &mut |capture| {
        captures.push(capture);
    });
    let round_summary = round_context
        .as_ref()
        .and_then(|context| build_round_summary_dto(game, context));

    advanced_day_response(game, today, round_summary, job)
}

fn advanced_day_response(
    game: &Game,
    today: Day,
    round_summary: Option<RoundSummaryDto>,
    job: JobAtStart,
) -> AdvanceTimeWithModeResponse {
    let today = today.to_iso();
    let results = collect_advance_results(game, &today);
    AdvanceTimeWithModeResponse {
        outcome: ModeAdvanceOutcome::of_a_passed_day(game, job),
        round_summary,
        cup_round_summaries: build_cup_round_summaries(game, &today),
        results,
        auto_save_error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::{advance_time_with_mode, JobAtStart, ModeAdvanceOutcome};
    use domain::date::Day;
    use domain::league::{Fixture, FixtureCompetition, FixtureStatus, League};
    use domain::manager::Manager;
    use domain::player::Player;
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;
    use ofm_core::state::StateManager;

    fn scheduled(id: &str, date: &str, home: &str, away: &str) -> Fixture {
        Fixture {
            id: id.to_string(),
            matchday: 1,
            date: date.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            competition: FixtureCompetition::League,
            status: FixtureStatus::Scheduled,
            ..Default::default()
        }
    }

    fn league(id: &str, fixtures: Vec<Fixture>) -> League {
        League {
            id: id.to_string(),
            name: id.to_string(),
            season: 2036,
            fixtures,
            ..Default::default()
        }
    }

    fn game_with(competitions: Vec<League>, mirror: Option<League>) -> Game {
        let mut manager = Manager::new(
            "mgr".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("eng-00".to_string());
        let clock = GameClock::new(Day::from_ymd(2036, 5, 1).unwrap().noon());
        let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
        game.competitions = competitions;
        game.league = mirror;
        game
    }

    /// Given a mirror that still shows a postponed match today,
    /// when the day looks for the user's match,
    /// then there is none, because the competition has the new date.
    #[test]
    fn a_stale_mirror_does_not_bring_a_postponed_match_back() {
        let mirror = league(
            "eng-d1",
            vec![scheduled("f1", "2036-05-01", "eng-00", "eng-01")],
        );
        let mut current = mirror.clone();
        current.fixtures[0].date = "2036-05-08".to_string();
        let game = game_with(vec![current], Some(mirror));

        assert_eq!(game.scheduled_user_fixture_on("2036-05-01"), None);
        assert_eq!(
            game.scheduled_user_fixture_on("2036-05-08"),
            Some((Some(0), 0))
        );
    }

    /// Given a package club with the id of a national side, which plays today,
    /// when the day is advanced to be watched,
    /// then the national side's match is played like any other and the next day comes: no club
    ///      match can be started from it.
    #[test]
    fn a_national_teams_match_does_not_hold_up_a_club_with_its_id() {
        let mut nations = league(
            "nations",
            vec![Fixture {
                competition: FixtureCompetition::InternationalNation,
                ..scheduled("international", "2036-05-01", "eng-00", "nt-ar")
            }],
        );
        nations.kind = domain::league::CompetitionType::InternationalNation;
        let state = StateManager::new();
        state.set_game(game_with(vec![nations], None));

        let response = advance_time_with_mode(&state, ofm_core::state::Career::Active, "live")
            .expect("the day goes on");

        assert!(matches!(
            response.outcome,
            ModeAdvanceOutcome::Advanced { .. }
        ));
        let (today, status) = state
            .get_game(|game| {
                (
                    game.clock.today().to_iso(),
                    game.competitions[0].fixtures[0].status.clone(),
                )
            })
            .expect("a game");
        assert_eq!(today, "2036-05-02");
        assert_eq!(status, FixtureStatus::Completed);
    }

    fn cup_tie(id: &str, date: &str) -> Fixture {
        Fixture {
            competition_id: "cup".to_string(),
            competition: FixtureCompetition::Cup,
            status: FixtureStatus::Completed,
            result: Some(domain::league::MatchResult {
                home_goals: 2,
                away_goals: 1,
                ..Default::default()
            }),
            ..scheduled(id, date, "eng-00", "eng-02")
        }
    }

    /// A game on 1 May whose user club plays in a knockout cup and a league.
    fn game_with_cup_and_league(cup_fixtures: Vec<Fixture>, league_fixtures: Vec<Fixture>) -> Game {
        let mut cup = league("cup", cup_fixtures);
        cup.rules.format = domain::league::CompetitionFormat::Knockout;
        cup.participant_ids = vec!["eng-00".to_string(), "eng-02".to_string()];
        let domestic = league("league", league_fixtures);
        game_with(vec![domestic.clone(), cup], Some(domestic))
    }

    fn cup_ties_in_response(game: &Game, today: Day) -> Vec<String> {
        super::advanced_day_response(game, today, None, JobAtStart::of(game))
            .cup_round_summaries
            .iter()
            .flat_map(|summary| summary.results.iter().map(|r| r.result.fixture_id.clone()))
            .collect()
    }

    /// **Given** the user's cup tie is the only match of the day,
    /// **when** the day is advanced,
    /// **then** the response carries the cup summary.
    #[test]
    fn a_cup_only_day_carries_the_cup_summary() {
        let game = game_with_cup_and_league(vec![cup_tie("tie", "2036-05-01")], vec![]);
        assert_eq!(
            cup_ties_in_response(&game, Day::from_ymd(2036, 5, 1).unwrap()),
            vec!["tie"]
        );
    }

    /// **Given** a cup tie and a league match on the same day,
    /// **when** the day is advanced,
    /// **then** the cup summary is carried beside the league round, not instead of it.
    #[test]
    fn a_cup_and_league_day_carries_both_summaries() {
        let game = game_with_cup_and_league(
            vec![cup_tie("tie", "2036-05-01")],
            vec![Fixture {
                status: FixtureStatus::Completed,
                result: Some(domain::league::MatchResult {
                    home_goals: 1,
                    away_goals: 0,
                    ..Default::default()
                }),
                ..scheduled("league-1", "2036-05-01", "eng-00", "eng-01")
            }],
        );
        let context = ofm_core::matchday::LeagueRoundContext {
            date: "2036-05-01".to_string(),
            matchday: 1,
            previous_standings: vec![],
        };
        let response = super::advanced_day_response(
            &game,
            game.clock.today(),
            super::build_round_summary_dto(&game, &context),
            JobAtStart::of(&game),
        );
        assert!(response.round_summary.is_some());
        assert_eq!(response.cup_round_summaries.len(), 1);
    }

    /// **Given** a day with only league fixtures,
    /// **when** the day is advanced,
    /// **then** no cup summary is carried.
    #[test]
    fn a_league_only_day_carries_no_cup_summary() {
        let game = game_with_cup_and_league(vec![cup_tie("tie", "2036-05-08")], vec![]);
        assert!(cup_ties_in_response(&game, Day::from_ymd(2036, 5, 1).unwrap()).is_empty());
    }

    /// **Given** a cup tie moved from 1 May to 4 May,
    /// **when** each day is advanced,
    /// **then** the tie appears on 4 May and not on the date it was moved from.
    #[test]
    fn a_moved_cup_tie_appears_on_the_day_it_is_played() {
        let game = game_with_cup_and_league(vec![cup_tie("tie", "2036-05-04")], vec![]);
        assert!(cup_ties_in_response(&game, Day::from_ymd(2036, 5, 1).unwrap()).is_empty());
        assert_eq!(
            cup_ties_in_response(&game, Day::from_ymd(2036, 5, 4).unwrap()),
            vec!["tie"]
        );
    }

    fn senior(id: &str, team_id: Option<&str>, position: domain::player::Position) -> Player {
        let attributes = domain::player::PlayerAttributes {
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
            handling: 60,
            reflexes: 60,
            aerial: 60,
        };
        let mut player = Player::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "1998-01-01".to_string(),
            "England".to_string(),
            position,
            attributes,
        );
        player.team_id = team_id.map(str::to_string);
        player
    }

    /// Both clubs of the user's fixture: a sound 2/5/5/3 squad each, except that
    /// the user's club has no keeper at all.
    fn clubs_for_a_keeperless_user(game: &mut Game) {
        use domain::player::Position;
        for (team_id, keepers) in [("eng-00", 0), ("eng-01", 2)] {
            game.teams.push(domain::team::Team::new(
                team_id.to_string(),
                team_id.to_string(),
                team_id.to_uppercase(),
                "England".to_string(),
                "London".to_string(),
                "Ground".to_string(),
                20_000,
            ));
            for (position, count) in [
                (Position::Goalkeeper, keepers),
                (Position::Defender, 5),
                (Position::Midfielder, 5),
                (Position::Forward, 3),
            ] {
                for index in 0..count {
                    game.players.push(senior(
                        &format!("{team_id}-{position:?}-{index}"),
                        Some(team_id),
                        position.clone(),
                    ));
                }
            }
        }
    }

    /// **Given** the user's club has no keeper on the day of its match and a keeper is on the
    /// free-agent market,
    /// **when** the manager starts the match live,
    /// **then** the match kicks off through the squad floor's gate: the keeper is signed first, and
    /// the manager is told.
    ///
    /// This branch builds its session itself rather than through `ofm_core::matchday`, so it needs
    /// its own pin: building it with `create_live_match` directly would skip the gate and leave the
    /// user's side without a keeper.
    #[test]
    fn a_live_match_kicks_off_through_the_squad_floor_gate() {
        let ours = league(
            "eng-d1",
            vec![scheduled("f1", "2036-05-01", "eng-00", "eng-01")],
        );
        let mut game = game_with(vec![ours], None);
        clubs_for_a_keeperless_user(&mut game);
        game.players.push(senior(
            "free-keeper",
            None,
            domain::player::Position::Goalkeeper,
        ));

        let state = StateManager::new();
        state.set_game(game);

        advance_time_with_mode(&state, ofm_core::state::Career::Active, "live")
            .expect("the live match starts");

        let signed = state
            .get_game(|game| {
                game.players
                    .iter()
                    .find(|player| player.id == "free-keeper")
                    .and_then(|player| player.team_id.clone())
            })
            .flatten();
        assert_eq!(
            signed.as_deref(),
            Some("eng-00"),
            "the keeper was not signed"
        );
    }

    /// The user's match of 1 May, "eng-00" at home to "eng-01", with nobody left at the `short` club
    /// and no free agent to sign, and another competition staged in the legacy slot.
    fn state_on_a_match_day_with_nobody_at(short: &str) -> StateManager {
        let ours = league(
            "eng-d1",
            vec![scheduled("f1", "2036-05-01", "eng-00", "eng-01")],
        );
        let staged = league("staged-elsewhere", Vec::new());
        let mut game = game_with(vec![ours], Some(staged));
        clubs_for_a_keeperless_user(&mut game);
        game.players.push(senior(
            "eng-00-keeper",
            Some("eng-00"),
            domain::player::Position::Goalkeeper,
        ));
        game.players
            .retain(|player| player.team_id.as_deref() != Some(short));
        let state = StateManager::new();
        state.set_game(game);
        state
    }

    /// The date, the score of the user's match and the mail about its forfeit.
    fn after_the_day(state: &StateManager) -> (String, Option<(u8, u8)>, Vec<String>) {
        state
            .get_game(|game| {
                let result = game.competitions[0].fixtures[0].result.as_ref();
                let mail = game
                    .messages
                    .iter()
                    .filter(|message| message.id == "forfeit_f1")
                    .filter_map(|message| message.subject_key.clone())
                    .collect();
                (
                    game.clock.today().to_iso(),
                    result.map(|result| (result.home_goals, result.away_goals)),
                    mail,
                )
            })
            .expect("a game")
    }

    /// Advances the user's match day in `mode` with nobody at the `short` club. The match is forfeited
    /// with that score, the user is told once, the next day comes, and the answer is that of a day
    /// already advanced, with no match left open.
    fn assert_forfeited_when_advanced(mode: &str, short: &str, score: (u8, u8), subject_key: &str) {
        let state = state_on_a_match_day_with_nobody_at(short);

        let response = advance_time_with_mode(&state, ofm_core::state::Career::Active, mode)
            .expect("the day goes on");

        assert!(matches!(
            response.outcome,
            ModeAdvanceOutcome::Advanced { .. }
        ));
        assert!(state.with_live_match(|_| ()).is_none());
        assert_eq!(
            after_the_day(&state),
            (
                "2036-05-02".to_string(),
                Some(score),
                vec![subject_key.to_string()]
            )
        );
    }

    /// Advances the match day of a manager whose board has had enough in `mode`, with nobody at his
    /// club for the match, and gives the day's ending.
    fn ending_of_a_forfeit_that_sacks_him(mode: &str) -> ModeAdvanceOutcome {
        let state = state_on_a_match_day_with_nobody_at("eng-00");
        state.update_game(|game| {
            game.manager.satisfaction = 0;
            game.manager.warning_stage = 2;
        });

        advance_time_with_mode(&state, ofm_core::state::Career::Active, mode)
            .expect("the day goes on")
            .outcome
    }

    /// **Given** a manager the board sacks on the day of his match, which his club has nobody for,
    /// **when** he goes to play it,
    /// **then** the forfeited day ends in his sacking: no match opens, so no match screen can tell
    /// him.
    #[test]
    fn a_forfeited_live_match_says_that_the_manager_was_sacked() {
        let ending = ending_of_a_forfeit_that_sacks_him("live");

        assert!(matches!(ending, ModeAdvanceOutcome::Fired { .. }));
    }

    /// **Given** a manager the board sacks on the day of his match,
    /// **when** he leaves the match to his assistant,
    /// **then** the day ends in his sacking.
    #[test]
    fn a_delegated_match_day_says_that_the_manager_was_sacked() {
        let ending = ending_of_a_forfeit_that_sacks_him("delegate");

        assert!(matches!(ending, ModeAdvanceOutcome::Fired { .. }));
    }

    fn assert_lost_when_the_users_club_has_nobody(mode: &str) {
        assert_forfeited_when_advanced(mode, "eng-00", (0, 3), "be.msg.matchForfeited.subject.us");
    }

    fn assert_won_when_the_opponent_has_nobody(mode: &str) {
        assert_forfeited_when_advanced(
            mode,
            "eng-01",
            (3, 0),
            "be.msg.matchForfeited.subject.opponent",
        );
    }

    /// **Given** the user's match today and nobody at their club,
    /// **when** the day is advanced to play it live,
    /// **then** the match is lost 3-0 and the next day comes.
    #[test]
    fn a_live_match_the_users_club_has_nobody_for_is_lost() {
        assert_lost_when_the_users_club_has_nobody("live");
    }

    /// **Given** the user's match today and nobody at the opponent,
    /// **when** the day is advanced to play it live,
    /// **then** the match is won 3-0 and the next day comes.
    #[test]
    fn a_live_match_the_opponent_has_nobody_for_is_won() {
        assert_won_when_the_opponent_has_nobody("live");
    }

    /// **Given** the user's match today and nobody at their club,
    /// **when** the day is advanced to watch it,
    /// **then** the match is lost 3-0 and the next day comes.
    #[test]
    fn a_watched_match_the_users_club_has_nobody_for_is_lost() {
        assert_lost_when_the_users_club_has_nobody("spectator");
    }

    /// **Given** the user's match today and nobody at the opponent,
    /// **when** the day is advanced to watch it,
    /// **then** the match is won 3-0 and the next day comes.
    #[test]
    fn a_watched_match_the_opponent_has_nobody_for_is_won() {
        assert_won_when_the_opponent_has_nobody("spectator");
    }

    /// **Given** the user's match today and nobody at their club,
    /// **when** the day is advanced to delegate it,
    /// **then** the match is lost 3-0 and the next day comes.
    #[test]
    fn a_delegated_match_the_users_club_has_nobody_for_is_lost() {
        assert_lost_when_the_users_club_has_nobody("delegate");
    }

    /// **Given** the user's match today and nobody at the opponent,
    /// **when** the day is advanced to delegate it,
    /// **then** the match is won 3-0 and the next day comes.
    #[test]
    fn a_delegated_match_the_opponent_has_nobody_for_is_won() {
        assert_won_when_the_opponent_has_nobody("delegate");
    }

    /// **Given** the user's match today and nobody at their club,
    /// **when** the day is advanced to have it played instantly,
    /// **then** the match is lost 3-0 and the next day comes.
    #[test]
    fn an_instant_match_the_users_club_has_nobody_for_is_lost() {
        assert_lost_when_the_users_club_has_nobody("instant");
    }

    /// **Given** the user's match today and nobody at the opponent,
    /// **when** the day is advanced to have it played instantly,
    /// **then** the match is won 3-0 and the next day comes.
    #[test]
    fn an_instant_match_the_opponent_has_nobody_for_is_won() {
        assert_won_when_the_opponent_has_nobody("instant");
    }

    /// **Given** another competition staged in the legacy slot,
    /// **when** a live match is started for a fixture the competition does not have,
    /// **then** the call fails and `game.league` still holds what it held before.
    ///
    /// This branch swaps the competition into the legacy slot before building the session, because
    /// that is where `create_live_match` reads the fixture from. The day runs inside `update_game`,
    /// which hands out `&mut Game` and keeps every mutation whether the closure returns `Ok` or
    /// `Err`. So an early return without restoring leaves the player's own game pointing at another
    /// competition, with no match played to explain why.
    ///
    /// The delegate path has the same shape and its own test in `ofm_core`.
    #[test]
    fn a_live_match_that_cannot_start_leaves_the_mirror_as_it_found_it() {
        let ours = league(
            "eng-d1",
            vec![scheduled("f1", "2036-05-01", "eng-00", "eng-01")],
        );
        // What the day-start code happened to leave staged in the legacy slot.
        let staged = league("staged-elsewhere", Vec::new());
        let mut game = game_with(vec![ours], Some(staged));
        let job = JobAtStart::of(&game);

        let outcome = super::advance_live_matchday(
            &mut game,
            "live",
            (Some(0), 9),
            Day::from_ymd(2036, 5, 1).unwrap(),
            None,
            job,
            &mut Vec::new(),
        );

        assert_eq!(
            outcome.err().as_deref(),
            Some("be.error.liveMatch.fixtureNotFound")
        );
        assert_eq!(
            game.league.as_ref().map(|league| league.id.as_str()),
            Some("staged-elsewhere"),
            "the mirror is restored, so the game the player returns to is the one they left"
        );
    }
}
