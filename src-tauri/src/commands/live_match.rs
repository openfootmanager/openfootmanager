use log::info;
use std::sync::Arc;
use tauri::State;

pub use crate::application::live_match::FinishLiveMatchResponse;
use crate::application::live_match::ObservedMatch;
use crate::application::live_match::StagedSwap;
use crate::application::live_match::{
    apply_match_command as apply_match_command_service,
    auto_select_match_eleven as auto_select_match_eleven_service,
    finish_live_match as finish_live_match_service,
    finish_observed_live_match as finish_observed_live_match_service,
    get_match_snapshot as get_match_snapshot_service,
    live_match_user_side as live_match_user_side_service,
    live_player_status as live_player_status_service,
    live_roles_after_substitutions as live_roles_after_substitutions_service,
    start_live_match_with_identity as start_live_match_service,
    step_live_match as step_live_match_service,
};
use crate::application::press_conference::{hold_press_conference, PressConferenceAnswer};
use crate::application::team_talk::apply_team_talk as apply_team_talk_service;
use ofm_core::game::Game;
use ofm_core::live_player_status::LiveClubStatus;
use ofm_core::state::{Career, StateManager, NO_ACTIVE_GAME_ERROR};
use ofm_core::team_talk_moment::{
    interval_moment, post_match_moment, TeamTalkMoment, TeamTalkTone, ALREADY_GIVEN_ERROR,
    NOT_AT_A_BREAK_ERROR,
};

// ---------------------------------------------------------------------------
// Live Match Commands
// ---------------------------------------------------------------------------

pub fn finish_live_match_internal(
    state: &StateManager,
    career: Career,
) -> Result<FinishLiveMatchResponse, String> {
    finish_live_match_service(state, career)
}

/// The seed a team talk's morale swings are drawn from: the game's, for this tone and this
/// moment of the match, so the same talk in the same spot replays the same way.
/// The seed for a talk given in a named phase of the match (half-time, full-time): the same tone in the same score line is a different talk at each, and must not draw the
/// same swings twice.
pub(crate) fn team_talk_seed_in_phase(game: &Game, tone: &str, context: &str, phase: &str) -> u64 {
    use rand::RngExt;
    game.rng_today(&format!("team-talk/{tone}/{context}/{phase}"))
        .random()
}

/// The phase the live match is in, as a tag for [`team_talk_seed_in_phase`]; empty when there
/// is no live match.
pub(crate) fn live_phase_tag(state: &ofm_core::state::StateManager) -> String {
    state
        .with_live_match(|session| format!("{:?}", session.match_state.phase()))
        .unwrap_or_default()
}

pub fn apply_team_talk_internal(
    game: &mut Game,
    tone: TeamTalkTone<'_>,
    context: &str,
    seed: u64,
) -> Result<Vec<serde_json::Value>, String> {
    apply_team_talk_service(game, tone, context, seed)
}

/// Shared command path for GUI restoration and MCP match starts.
/// The application service derives extra-time eligibility from the selected fixture;
/// `allows_extra_time` is retained only for existing callers' compatibility.
pub fn start_live_match_internal(
    state: &StateManager,
    career: Career,
    fixture_index: usize,
    mode: &str,
    allows_extra_time: bool,
    competition_id: Option<&str>,
    fixture_id: Option<&str>,
) -> Result<engine::MatchSnapshot, String> {
    start_live_match_service(
        state,
        career,
        fixture_index,
        mode,
        allows_extra_time,
        competition_id,
        fixture_id,
    )
}

/// Start a live match for a given fixture.
/// mode: "live" | "spectator" | "instant"
#[tauri::command]
pub fn start_live_match(
    state: State<'_, Arc<StateManager>>,
    fixture_index: usize,
    mode: String,
    allows_extra_time: bool,
    competition_id: Option<String>,
    fixture_id: Option<String>,
    career_token: u64,
) -> Result<engine::MatchSnapshot, String> {
    if competition_id.is_none() || fixture_id.is_none() {
        return Err("be.error.liveMatch.fixtureNotFound".to_string());
    }
    start_live_match_internal(
        &state,
        Career::Token(career_token),
        fixture_index,
        &mode,
        allows_extra_time,
        competition_id.as_deref(),
        fixture_id.as_deref(),
    )
}

/// Step the live match forward by N minutes. Returns the events from each minute.
#[tauri::command]
pub fn step_live_match(
    state: State<'_, Arc<StateManager>>,
    minutes: u16,
    career_token: u64,
) -> Result<Vec<engine::MinuteResult>, String> {
    step_live_match_service(&state, Career::Token(career_token), minutes)
}

/// Apply a match command (substitution, tactic change, set piece taker, etc.)
#[tauri::command]
pub fn apply_match_command(
    state: State<'_, Arc<StateManager>>,
    command: engine::MatchCommand,
    career_token: u64,
) -> Result<engine::MatchSnapshot, String> {
    apply_match_command_service(&state, Career::Token(career_token), command)
}

pub fn auto_select_match_eleven_internal(
    state: &StateManager,
    career: Career,
) -> Result<engine::MatchSnapshot, String> {
    auto_select_match_eleven_service(state, career)
}

/// Before kick-off, field the eleven the match-day rule picks for the user's side, each player in
/// his slot. Refused once the match has kicked off.
#[tauri::command]
pub fn auto_select_match_eleven(
    state: State<'_, Arc<StateManager>>,
    career_token: u64,
) -> Result<engine::MatchSnapshot, String> {
    auto_select_match_eleven_internal(&state, Career::Token(career_token))
}

/// Get current match snapshot without advancing time.
#[tauri::command]
pub fn get_match_snapshot(
    state: State<'_, Arc<StateManager>>,
) -> Result<engine::MatchSnapshot, String> {
    get_match_snapshot_service(&state)
}

/// How the user's own players stand in the live match: each one's condition (band, word and tone,
/// by the one rule) and the club's morale for him. Empty when the user only watches.
#[tauri::command]
pub fn get_live_player_status(
    state: State<'_, Arc<StateManager>>,
) -> Result<LiveClubStatus, String> {
    live_player_status_service(&state)
}

/// The role each lined-up substitution of the user's would leave its substitute with, in the
/// order they would be made. Asks; makes no change. A later swap meets the state the earlier
/// ones leave; `null` for a swap that would be refused and for each after it.
#[tauri::command]
pub fn get_roles_after_substitutions(
    state: State<'_, Arc<StateManager>>,
    swaps: Vec<StagedSwap>,
) -> Result<Vec<Option<engine::PlayerRole>>, String> {
    live_roles_after_substitutions_service(&state, &swaps)
}

/// The side the user manages in the match in progress (`"Home"` or `"Away"`), or `null` when the
/// user only watches it. For a screen that joins a match it did not start.
#[tauri::command]
pub fn get_live_match_user_side(
    state: State<'_, Arc<StateManager>>,
) -> Result<Option<engine::Side>, String> {
    live_match_user_side_service(&state)
}

/// Finish the live match: generate report, update game state, clean up. A screen names the two
/// clubs of the match it saw; the finish is then refused, and the match in progress left alone,
/// when another match has taken its place. With either club missing, whichever match is in
/// progress is finished.
#[tauri::command]
pub fn finish_live_match(
    state: State<'_, Arc<StateManager>>,
    career_token: u64,
    home_team_id: Option<String>,
    away_team_id: Option<String>,
) -> Result<FinishLiveMatchResponse, String> {
    let career = Career::Token(career_token);
    match (&home_team_id, &away_team_id) {
        (Some(home_team_id), Some(away_team_id)) => finish_observed_live_match_service(
            &state,
            career,
            Some(ObservedMatch {
                home_team_id,
                away_team_id,
            }),
        ),
        _ => finish_live_match_internal(&state, career),
    }
}

/// Apply a team talk and return per-player morale changes.
/// tone: "calm" | "motivational" | "assertive" | "aggressive" | "praise" | "disappointed"
///
/// The context (winning, losing, drawing) is the game's to say, from the score: it is not asked
/// for, so a caller cannot choose the one its talk reads best in.
#[tauri::command]
pub fn apply_team_talk(
    state: State<'_, Arc<StateManager>>,
    tone: String,
    career_token: u64,
) -> Result<Vec<serde_json::Value>, String> {
    info!("[cmd] apply_team_talk: tone={}", tone);
    let talk = apply_team_talk_on(&state, Career::Token(career_token), &tone)?;
    info!("[cmd] apply_team_talk: context={}", talk.context);
    Ok(talk.changes)
}

/// A team talk as the game gave it.
pub struct TeamTalkOutcome {
    /// How the match stood for the user's side when the talk was given.
    pub context: &'static str,
    /// Each player's morale change.
    pub changes: Vec<serde_json::Value>,
}

/// Applies a team talk to the career `career` names; refused if another career is active, if no
/// moment the screen offers a talk in is under way, or if that moment's talk was given. The
/// command and the MCP tool share it.
pub fn apply_team_talk_on(
    state: &StateManager,
    career: Career,
    tone: &str,
) -> Result<TeamTalkOutcome, String> {
    // The lifecycle lock a career install holds, across reading the moment, claiming it and
    // writing the morale: an install clears the claimed moments, so one that landed between two
    // talks would let both give the old career's half-time talk.
    let _operation = crate::application::live_session::operation();
    let (moment, career) = team_talk_moment_of(state, career)?;
    give_team_talk_at(state, career, &moment, tone)
}

/// Gives the talk of `moment`, claimed first so two callers at the same moment cannot both pass
/// the check, and given back if the talk then fails, so a refused talk does not use it up.
fn give_team_talk_at(
    state: &StateManager,
    career: Career,
    moment: &TeamTalkMoment,
    tone: &str,
) -> Result<TeamTalkOutcome, String> {
    let tone = TeamTalkTone::parse(tone)?;
    if !state.claim_team_talk_moment(&moment.key) {
        return Err(ALREADY_GIVEN_ERROR.to_string());
    }
    // apply_team_talk validates (team assigned) before mutating morale.
    let phase = live_phase_tag(state);
    let talk = state
        .update_game_for(career, |game| {
            let seed = team_talk_seed_in_phase(game, tone.name(), moment.context, &phase);
            apply_team_talk_internal(game, tone, moment.context, seed)
        })
        .and_then(|talk| talk);
    match talk {
        Ok(changes) => {
            hand_morale_to_the_match(state, career, &changes);
            Ok(TeamTalkOutcome {
                context: moment.context,
                changes,
            })
        }
        Err(error) => {
            state.release_team_talk_moment(&moment.key);
            Err(error)
        }
    }
}

/// A talk's change of mood reaches the match in play: each player the talk moved plays the rest
/// of it at the factor his new morale gives (`LiveMatchSession::refit_morale`). The game's lock
/// is released by now and the session's is taken on its own, never both at once. A match of
/// another career, or none (the talk after a match that is over), takes nothing.
fn hand_morale_to_the_match(state: &StateManager, career: Career, changes: &[serde_json::Value]) {
    let morales: Vec<(String, u8)> = changes
        .iter()
        .filter_map(|change| {
            let id = change.get("player_id")?.as_str()?;
            let morale = u8::try_from(change.get("new_morale")?.as_u64()?).ok()?;
            Some((id.to_string(), morale))
        })
        .collect();
    state.with_live_match(|session| {
        if career.check_token(session.career_token).is_ok() {
            session.refit_morale(&morales);
        }
    });
}

/// The moment a team talk would be given in now, how the match stands, and the career it was read
/// for. A live match decides the moment by its phase, and with none, the user's match just played
/// does. The game and the live match are each looked at in turn, never both held, so the talk
/// has to be given for the career read here (`Career::Token`), not for whichever is active by
/// then: the screen can install another career in between.
fn team_talk_moment_of(
    state: &StateManager,
    career: Career,
) -> Result<(TeamTalkMoment, Career), String> {
    let (token, after_match) = state
        .get_game(|game| {
            career
                .check(game)
                .map(|()| (game.career_token, post_match_moment(game)))
        })
        .unwrap_or_else(|| Err(NO_ACTIVE_GAME_ERROR.to_string()))?;
    let read_for = Career::Token(token);
    let live = state.with_live_match(|session| {
        read_for.check_token(session.career_token)?;
        let Some(side) = session.user_side else {
            return Err(NOT_AT_A_BREAK_ERROR.to_string());
        };
        let snapshot = session.match_state.snapshot();
        interval_moment(
            &session.fixture_id,
            session.match_state.phase(),
            side,
            snapshot.home_score,
            snapshot.away_score,
        )
        .map_err(str::to_string)
    });
    let mut moment = match live {
        Some(moment) => moment,
        None => after_match.ok_or_else(|| NOT_AT_A_BREAK_ERROR.to_string()),
    }?;
    // The career is part of the moment, so a used moment of one career is never read as another's.
    moment.key = format!("{token}/{}", moment.key);
    Ok((moment, read_for))
}

/// Process press conference answers: generate news article, affect squad morale.
#[tauri::command]
pub fn submit_press_conference(
    state: State<'_, Arc<StateManager>>,
    answers: Vec<PressConferenceAnswer>,
    career_token: u64,
) -> Result<serde_json::Value, String> {
    info!("[cmd] submit_press_conference: {} answers", answers.len());
    submit_press_conference_on(&state, Career::Token(career_token), &answers)
}

/// Applies press conference answers to the career `career` names; refused if another career is
/// active.
pub fn submit_press_conference_on(
    state: &StateManager,
    career: Career,
    answers: &[PressConferenceAnswer],
) -> Result<serde_json::Value, String> {
    hold_press_conference(
        state,
        career,
        answers,
        |game, outcome| serde_json::json!({ "game": game, "morale_delta": outcome.morale_delta }),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        apply_team_talk_internal, finish_live_match_internal, PressConferenceAnswer, TeamTalkTone,
    };
    use crate::application::press_conference::apply_press_conference;
    use domain::date::Day;
    use domain::league::{
        CompetitionFormat, CompetitionRules, CompetitionType, Fixture, FixtureCompetition,
        FixtureStatus, KnockoutRoundState, League, StandingEntry,
    };
    use domain::manager::Manager;
    use domain::player::{Player, PlayerAttributes, PlayerIssue, PlayerIssueCategory, Position};
    use domain::team::Team;
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;
    use ofm_core::live_match_manager::{self, MatchMode};
    use ofm_core::match_outcome::MatchOutcome;
    use ofm_core::state::StateManager;
    use std::collections::HashMap;

    fn default_attrs(position: Position) -> PlayerAttributes {
        let is_goalkeeper = matches!(position, Position::Goalkeeper);

        PlayerAttributes {
            pace: 65,
            stamina: 65,
            strength: 65,
            agility: 65,
            passing: 65,
            shooting: if is_goalkeeper { 30 } else { 65 },
            tackling: if is_goalkeeper { 30 } else { 65 },
            dribbling: if is_goalkeeper { 30 } else { 65 },
            defending: if is_goalkeeper { 30 } else { 65 },
            positioning: 65,
            vision: 65,
            decisions: 65,
            composure: 65,
            aggression: 50,
            teamwork: 65,
            leadership: 50,
            handling: if is_goalkeeper { 75 } else { 20 },
            reflexes: if is_goalkeeper { 75 } else { 20 },
            aerial: 60,
        }
    }

    fn make_player(id: &str, name: &str, team_id: &str, position: Position) -> Player {
        let mut player = Player::new(
            id.to_string(),
            name.to_string(),
            name.to_string(),
            "1995-01-01".to_string(),
            "England".to_string(),
            position.clone(),
            default_attrs(position),
        );
        player.team_id = Some(team_id.to_string());
        player.condition = 100;
        player.morale = 70;
        player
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

    fn make_squad(team_id: &str, prefix: &str) -> Vec<Player> {
        let mut players = Vec::new();
        players.push(make_player(
            &format!("{}_gk", prefix),
            &format!("{} GK", prefix),
            team_id,
            Position::Goalkeeper,
        ));
        for index in 0..4 {
            players.push(make_player(
                &format!("{}_def{}", prefix, index),
                &format!("{} Def{}", prefix, index),
                team_id,
                Position::Defender,
            ));
        }
        for index in 0..4 {
            players.push(make_player(
                &format!("{}_mid{}", prefix, index),
                &format!("{} Mid{}", prefix, index),
                team_id,
                Position::Midfielder,
            ));
        }
        for index in 0..2 {
            players.push(make_player(
                &format!("{}_fwd{}", prefix, index),
                &format!("{} Fwd{}", prefix, index),
                team_id,
                Position::Forward,
            ));
        }
        players
    }

    fn make_game_with_round() -> Game {
        let clock = GameClock::at(Day::from_ymd(2025, 6, 15).unwrap().noon());
        let mut manager = Manager::new(
            "mgr1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team1".to_string());

        let teams = vec![
            make_team("team1", "Home FC"),
            make_team("team2", "Away FC"),
            make_team("team3", "Third FC"),
            make_team("team4", "Fourth FC"),
        ];
        let mut players = make_squad("team1", "t1");
        players.extend(make_squad("team2", "t2"));
        players.extend(make_squad("team3", "t3"));
        players.extend(make_squad("team4", "t4"));

        let league = League {
            id: "league1".to_string(),
            name: "Test League".to_string(),
            season: 1,
            fixtures: vec![
                Fixture {
                    postponement: None,
                    id: "fix1".to_string(),
                    competition_id: "league1".to_string(),
                    matchday: 1,
                    date: "2025-06-15".to_string(),
                    home_team_id: "team1".to_string(),
                    away_team_id: "team2".to_string(),
                    competition: FixtureCompetition::League,
                    status: FixtureStatus::Scheduled,
                    result: None,
                },
                Fixture {
                    postponement: None,
                    id: "fix2".to_string(),
                    competition_id: "league1".to_string(),
                    matchday: 1,
                    date: "2025-06-15".to_string(),
                    home_team_id: "team3".to_string(),
                    away_team_id: "team4".to_string(),
                    competition: FixtureCompetition::League,
                    status: FixtureStatus::Scheduled,
                    result: None,
                },
            ],
            standings: vec![
                StandingEntry::new("team1".to_string()),
                StandingEntry::new("team2".to_string()),
                StandingEntry::new("team3".to_string()),
                StandingEntry::new("team4".to_string()),
            ],
            transfer_log: vec![],
            transfer_rumours: vec![],
            ..League::default()
        };

        let mut game = Game::new(clock, manager, teams, players, vec![], vec![]);
        game.league = Some(league.clone());
        // `game.competitions` is the modern source of truth; the legacy `league`
        // field is only a mirror. Real saves always have both populated, so the
        // test fixture mirrors that to exercise sync_legacy_league realistically.
        game.competitions = vec![league];
        game
    }

    #[cfg(feature = "mcp")]
    mod fixture_list {
        use super::{
            game_with_only_a_cup_tie_for_my_club_today, make_game_with_round, FixtureStatus,
        };
        use crate::mcp_server::tools_impl::{
            info::info_fixtures, live_match::match_start, testkit::McpTestApp,
        };
        use ofm_core::game::Game;
        use serde_json::json;
        use std::sync::Arc;

        fn competition_app(game: Game) -> McpTestApp {
            let app = McpTestApp::in_competition_mode(game);
            let hidden = app.ctx.config.hidden_tools();
            assert!(hidden.iter().any(|name| name == "info_game_state"));
            assert!(!hidden
                .iter()
                .any(|name| name == "info_fixtures" || name == "match_start"));
            app
        }

        fn start_from_list(app: &McpTestApp, date: &str) -> Result<(), String> {
            let answer = serde_json::to_value(info_fixtures(Arc::clone(&app.ctx))?).unwrap();
            let row = answer["upcoming"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["date"] == date)
                .expect("a match on the requested date");
            let competition = row["competition_id"]
                .as_str()
                .expect("listed competition_id");
            let fixture = row["fixture_id"].as_str().expect("listed fixture_id");
            // The router passes zero when both IDs are supplied without an index.
            match_start(
                Arc::clone(&app.ctx),
                0,
                "live".into(),
                None,
                Some(competition.into()),
                Some(fixture.into()),
            )?;
            Ok(())
        }

        /// Given another match at index zero, when I use the listed IDs, then my league match opens.
        #[test]
        fn the_list_starts_my_league_match() {
            let mut game = make_game_with_round();
            game.competitions[0].fixtures.swap(0, 1);
            game.sync_legacy_league();
            let app = McpTestApp::with_game(game);

            start_from_list(&app, "2025-06-15").unwrap();

            let session = app.ctx.state_manager.take_live_match().expect("open match");
            assert_eq!(session.competition_id, "league1");
            assert_eq!(session.fixture_id, "fix1");
        }

        /// Given a cup tie today in competition mode, when I use its listed IDs, then the tie opens.
        #[test]
        fn the_list_starts_my_cup_tie_in_competition_mode() {
            let mut game = game_with_only_a_cup_tie_for_my_club_today();
            // The fixture's own competition tag can be empty even when its owner has an ID.
            game.competitions[1].fixtures[0].competition_id.clear();
            let app = competition_app(game);

            start_from_list(&app, "2025-06-15").unwrap();

            let session = app.ctx.state_manager.take_live_match().expect("open tie");
            assert_eq!(session.competition_id, "cup1");
            assert_eq!(session.fixture_id, "cupfix1");
        }

        /// Given other clubs playing in competition mode, when I list fixtures, then only my
        /// scheduled match gains the two IDs and the result keeps its old fields.
        #[test]
        fn competition_mode_adds_only_the_two_ids_to_my_upcoming_match() {
            let mut game = make_game_with_round();
            let fixtures = &mut game.competitions[0].fixtures;
            let mut played = fixtures[0].clone();
            played.id = "previous".into();
            played.date = "2025-06-08".into();
            played.status = FixtureStatus::Completed;
            played.result = Some(Default::default());
            fixtures.push(played);
            let app = competition_app(game);

            let list = info_fixtures(Arc::clone(&app.ctx)).unwrap();

            assert_eq!(
                serde_json::to_value(&list).unwrap(),
                json!({
                    "upcoming": [{
                        "date": "2025-06-15", "competition": "Test League",
                        "score": null, "matchup": "Home FC vs Away FC", "matchday": 1,
                        "competition_id": "league1", "fixture_id": "fix1"
                    }],
                    "recent": [{
                        "date": "2025-06-08", "competition": "Test League",
                        "score": "0 - 0", "matchup": "Home FC vs Away FC", "matchday": 1
                    }]
                })
            );
            let table = list.to_string();
            assert!(
                table.contains("`competition_id=league1` `fixture_id=fix1`"),
                "{table}"
            );
            assert!(!table.contains("previous"), "{table}");
        }

        /// Given next week's league match, when I use its listed IDs today, then it stays closed.
        #[test]
        fn the_list_cannot_start_next_weeks_match_early() {
            let app = competition_app(game_with_only_a_cup_tie_for_my_club_today());

            let error = start_from_list(&app, "2025-06-22").unwrap_err();

            assert_eq!(error, "be.error.liveMatch.fixtureNotToday");
            assert!(app.ctx.state_manager.take_live_match().is_none());
            assert_eq!(app.changes_announced(), 0);
        }
    }

    /// The user's 4-4-2 for the waiting-match tests: team1's squad made natural players of the
    /// formation's own positions, saved in slot order (slot 6 is "t1_mid1", a centre midfielder),
    /// its match waiting at kick-off in the state, as the screen holds it.
    fn waiting_match_of_a_natural_442() -> StateManager {
        let mut game = make_game_with_round();
        let naturals = [
            ("t1_gk", Position::Goalkeeper),
            ("t1_def0", Position::LeftBack),
            ("t1_def1", Position::CenterBack),
            ("t1_def2", Position::CenterBack),
            ("t1_def3", Position::RightBack),
            ("t1_mid0", Position::LeftMidfielder),
            ("t1_mid1", Position::CentralMidfielder),
            ("t1_mid2", Position::CentralMidfielder),
            ("t1_mid3", Position::RightMidfielder),
            ("t1_fwd0", Position::Striker),
            ("t1_fwd1", Position::Striker),
        ];
        let mut bench_cm = make_player(
            "t1_bench_cm",
            "t1 Bench CM",
            "team1",
            Position::CentralMidfielder,
        );
        bench_cm.natural_position = Position::CentralMidfielder;
        game.players.push(bench_cm);
        for (id, natural) in &naturals {
            let player = game.players.iter_mut().find(|p| p.id == *id).unwrap();
            player.position = natural.to_group_position();
            player.natural_position = natural.clone();
        }
        let team = game.teams.iter_mut().find(|t| t.id == "team1").unwrap();
        team.formation = "4-4-2".to_string();
        team.starting_xi_ids = naturals.iter().map(|(id, _)| id.to_string()).collect();
        let session =
            live_match_manager::create_live_match(&game, 0, MatchMode::Live, false).unwrap();
        let state = StateManager::new();
        state.set_game(game);
        state.set_live_match(session);
        state
    }

    /// The midfield familiarity the waiting match carries for `player_id`.
    fn waiting_midfield_familiarity(state: &StateManager, player_id: &str) -> f64 {
        state
            .with_live_match(|session| {
                session
                    .snapshot()
                    .home_team
                    .players
                    .iter()
                    .find(|player| player.id == player_id)
                    .map(|player| player.line_familiarity[2])
            })
            .flatten()
            .expect("the player starts in the waiting match")
    }

    /// The role the waiting match plays `player_id` at.
    fn waiting_role(state: &StateManager, player_id: &str) -> engine::PlayerRole {
        state
            .with_live_match(|session| {
                session
                    .snapshot()
                    .home_team
                    .players
                    .iter()
                    .find(|player| player.id == player_id)
                    .map(|player| player.role)
            })
            .flatten()
            .expect("the player starts in the waiting match")
    }

    /// A centre midfielder playing defensive midfield "can play" it.
    const CAN_PLAY: f64 = 1.0 - 0.10 / 3.0;

    /// Given the user's match waiting at kick-off
    /// When the manager moves the slot of a centre midfielder to defensive midfield through the
    ///      command, and then gives him an anchor man's role
    /// Then the saved team has the moved slot, the waiting match carries his "can play" familiarity
    ///      there, and it takes the anchor man role only the moved slot admits.
    #[test]
    fn moving_a_slot_reaches_the_waiting_match_through_the_command() {
        let state = waiting_match_of_a_natural_442();
        assert!((waiting_midfield_familiarity(&state, "t1_mid1") - 1.0).abs() < 1e-12);

        crate::commands::squad::set_slot_position_internal(
            &state,
            ofm_core::state::Career::Active,
            6,
            "DefensiveMidfielder",
        )
        .expect("the slot moves");
        crate::commands::squad::set_player_role_internal(
            &state,
            ofm_core::state::Career::Active,
            "t1_mid1".to_string(),
            Some("AnchorMan".to_string()),
        )
        .expect("the moved slot admits the role");

        let saved = state
            .get_game(|game| ofm_core::player_rating::team_slots(&game.teams[0])[6].clone())
            .unwrap();
        assert_eq!(saved, Position::DefensiveMidfielder);
        assert!((waiting_midfield_familiarity(&state, "t1_mid1") - CAN_PLAY).abs() < 1e-12);
        assert_eq!(
            waiting_role(&state, "t1_mid1"),
            engine::PlayerRole::AnchorMan
        );
    }

    /// Given the user's match waiting at kick-off, slot 6 moved to defensive midfield, a natural
    ///       centre midfielder from the bench swapped into it in the match, and an anchor man role
    ///       given to him (valid at the slot he plays in the match)
    /// When the manager moves an unrelated slot (left back to left wing-back)
    /// Then his role stays, saved and in the match: the move only judges the roles of the slot it
    ///      moves, not the whole saved team (where he is still a substitute).
    #[test]
    fn moving_an_unrelated_slot_keeps_a_role_given_for_the_waiting_matchs_deployment() {
        let state = waiting_match_of_a_natural_442();
        crate::commands::squad::set_slot_position_internal(
            &state,
            ofm_core::state::Career::Active,
            6,
            "DefensiveMidfielder",
        )
        .unwrap();
        state
            .with_live_match(|session| {
                session.apply_command(engine::MatchCommand::PreMatchSwap {
                    side: engine::Side::Home,
                    player_off_id: "t1_mid1".to_string(),
                    player_on_id: "t1_bench_cm".to_string(),
                })
            })
            .unwrap()
            .expect("the swap is valid");
        crate::commands::squad::set_player_role_internal(
            &state,
            ofm_core::state::Career::Active,
            "t1_bench_cm".to_string(),
            Some("AnchorMan".to_string()),
        )
        .expect("the waiting match's slot admits the role");

        crate::commands::squad::set_slot_position_internal(
            &state,
            ofm_core::state::Career::Active,
            1,
            "LeftWingBack",
        )
        .unwrap();

        let role = state
            .get_game(|game| game.teams[0].player_roles.get("t1_bench_cm").cloned())
            .unwrap();
        assert_eq!(role, Some(domain::team::PlayerRole::AnchorMan));
        assert_eq!(
            waiting_role(&state, "t1_bench_cm"),
            engine::PlayerRole::AnchorMan
        );
    }

    /// Given the user's match waiting at kick-off, a starter with a box-to-box role saved, and his role
    ///       changed in the match since (to a mezzala: the match's own change, not saved)
    /// When the manager moves an unrelated slot (left back to left wing-back)
    /// Then his role in the match stays a mezzala: a slot move hands the match only the moved
    ///      slot's starter, not every saved role (which would put his box-to-box back).
    #[test]
    fn moving_a_slot_leaves_a_role_changed_in_the_match_alone() {
        let state = waiting_match_of_a_natural_442();
        crate::commands::squad::set_player_role_internal(
            &state,
            ofm_core::state::Career::Active,
            "t1_mid2".to_string(),
            Some("BoxToBox".to_string()),
        )
        .expect("a central midfielder may play box to box");
        state
            .with_live_match(|session| {
                session.apply_command(engine::MatchCommand::ChangePlayerRole {
                    side: engine::Side::Home,
                    player_id: "t1_mid2".to_string(),
                    role: engine::PlayerRole::Mezzala,
                })
            })
            .unwrap()
            .expect("a central midfielder may play mezzala");
        assert_eq!(waiting_role(&state, "t1_mid2"), engine::PlayerRole::Mezzala);

        crate::commands::squad::set_slot_position_internal(
            &state,
            ofm_core::state::Career::Active,
            1,
            "LeftWingBack",
        )
        .unwrap();

        assert_eq!(waiting_role(&state, "t1_mid2"), engine::PlayerRole::Mezzala);
    }

    /// Given the user's match waiting at kick-off, with the left-back swapped for a midfielder
    /// When the best eleven is asked for through the command
    /// Then the answer has the left-back in his slot again, and the saved eleven stays as it was
    #[test]
    fn the_best_eleven_reaches_the_waiting_match_through_the_command() {
        let state = waiting_match_of_a_natural_442();
        swap_in_the_waiting_match(&state, &[("t1_def0", "t1_bench_cm")]);
        let saved = state.get_game(|game| game.teams[0].starting_xi_ids.clone());

        let snapshot =
            super::auto_select_match_eleven_internal(&state, ofm_core::state::Career::Active)
                .expect("the match waits at kick-off");

        assert_eq!(snapshot.home_team.players[1].id, "t1_def0");
        assert_eq!(snapshot.home_team.players.len(), 11);
        assert_eq!(
            state.get_game(|game| game.teams[0].starting_xi_ids.clone()),
            saved
        );
    }

    /// Given the same match, with the left-back swapped for a midfielder
    /// When another career asks for the best eleven
    /// Then it is refused, and neither the match nor the saved eleven changes
    #[test]
    fn another_careers_request_for_the_best_eleven_changes_nothing() {
        let state = waiting_match_of_a_natural_442();
        swap_in_the_waiting_match(&state, &[("t1_def0", "t1_bench_cm")]);
        let in_the_match = || {
            state
                .with_live_match(|session| serde_json::to_value(session.snapshot()).unwrap())
                .unwrap()
        };
        let saved = || state.get_game(|game| game.teams[0].starting_xi_ids.clone());
        let before = (in_the_match(), saved());

        let refused = super::auto_select_match_eleven_internal(
            &state,
            ofm_core::state::Career::Token(u64::MAX),
        );

        assert_eq!(
            refused.err().as_deref(),
            Some(ofm_core::state::CAREER_CHANGED_ERROR)
        );
        assert_eq!((in_the_match(), saved()), before);
    }

    /// Gives the waiting match's players a swap each, in order: (taken off, put on).
    fn swap_in_the_waiting_match(state: &StateManager, swaps: &[(&str, &str)]) {
        for (off, on) in swaps {
            state
                .with_live_match(|session| {
                    session.apply_command(engine::MatchCommand::PreMatchSwap {
                        side: engine::Side::Home,
                        player_off_id: off.to_string(),
                        player_on_id: on.to_string(),
                    })
                })
                .unwrap()
                .expect("the swap is valid");
        }
    }

    /// Given the user's match waiting at kick-off, the saved starter of slot 6 with a box-to-box role
    ///       saved, swapped into match slot 7, and his role changed in the match to a mezzala
    /// When the manager moves slot 6 to defensive midfield (which still admits a box-to-box)
    /// Then his saved role stays and so does his mezzala in the match: the move removed nothing of
    ///      his, so there is nothing to hand the match for him.
    #[test]
    fn moving_his_saved_slot_leaves_a_role_changed_in_the_match_for_the_swapped_starter_himself() {
        let state = waiting_match_of_a_natural_442();
        crate::commands::squad::set_player_role_internal(
            &state,
            ofm_core::state::Career::Active,
            "t1_mid1".to_string(),
            Some("BoxToBox".to_string()),
        )
        .expect("a central midfielder may play box to box");
        swap_in_the_waiting_match(
            &state,
            &[("t1_mid1", "t1_bench_cm"), ("t1_mid2", "t1_mid1")],
        );
        state
            .with_live_match(|session| {
                session.apply_command(engine::MatchCommand::ChangePlayerRole {
                    side: engine::Side::Home,
                    player_id: "t1_mid1".to_string(),
                    role: engine::PlayerRole::Mezzala,
                })
            })
            .unwrap()
            .expect("a midfielder may play mezzala");
        assert_eq!(waiting_role(&state, "t1_mid1"), engine::PlayerRole::Mezzala);

        crate::commands::squad::set_slot_position_internal(
            &state,
            ofm_core::state::Career::Active,
            6,
            "DefensiveMidfielder",
        )
        .unwrap();

        let saved = state
            .get_game(|game| game.teams[0].player_roles.get("t1_mid1").cloned())
            .unwrap();
        assert_eq!(saved, Some(domain::team::PlayerRole::BoxToBox));
        assert_eq!(waiting_role(&state, "t1_mid1"), engine::PlayerRole::Mezzala);
    }

    /// Given the user's match waiting at kick-off, saved slot 6 at defensive midfield with an anchor
    ///       man saved for its starter, who is swapped into match slot 4, and the match's shape
    ///       changed to 3-5-2 (slot 4 is a midfield slot of a 3-5-2, a right-back slot of the saved
    ///       4-4-2; the saved team still plays 4-4-2)
    /// When the manager chooses defensive midfield for saved slot 6 again
    /// Then his saved role stays: the move does not reach a match of another shape, so it is judged
    ///      at the saved slot (which admits it), not at match slot 4 of the saved team's slots.
    #[test]
    fn moving_a_slot_judges_at_the_saved_slot_when_the_waiting_match_has_another_shape() {
        let state = waiting_match_of_a_natural_442();
        crate::commands::squad::set_slot_position_internal(
            &state,
            ofm_core::state::Career::Active,
            6,
            "DefensiveMidfielder",
        )
        .unwrap();
        crate::commands::squad::set_player_role_internal(
            &state,
            ofm_core::state::Career::Active,
            "t1_mid1".to_string(),
            Some("AnchorMan".to_string()),
        )
        .expect("a defensive-midfield slot admits an anchor man");
        swap_in_the_waiting_match(
            &state,
            &[("t1_mid1", "t1_bench_cm"), ("t1_def3", "t1_mid1")],
        );
        state
            .with_live_match(|session| {
                session.apply_command(engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "3-5-2".to_string(),
                })
            })
            .unwrap()
            .expect("the match may change shape before kick-off");
        let shape = state
            .with_live_match(|session| session.snapshot().home_team.formation.clone())
            .unwrap();
        assert_eq!(shape, "3-5-2", "the match plays the new shape");
        let before = state
            .get_game(|game| game.teams[0].player_roles.get("t1_mid1").cloned())
            .unwrap();
        assert_eq!(
            before,
            Some(domain::team::PlayerRole::AnchorMan),
            "the role is saved before the move"
        );

        crate::commands::squad::set_slot_position_internal(
            &state,
            ofm_core::state::Career::Active,
            6,
            "DefensiveMidfielder",
        )
        .unwrap();

        let saved = state
            .get_game(|game| game.teams[0].player_roles.get("t1_mid1").cloned())
            .unwrap();
        assert_eq!(saved, Some(domain::team::PlayerRole::AnchorMan));
    }

    /// Given the user's match waiting at kick-off, slots 6 and 7 moved to defensive midfield, an
    ///       anchor man role given to the saved starter of slot 6, and a swap in the match that
    ///       puts him into match slot 7 (he is taken off, and put on for the starter of slot 7)
    /// When the manager moves slot 6 back to central midfield
    /// Then his role stays, saved and in the match: it is judged where he plays in the match
    ///      (slot 7, which still admits it), not at the saved slot he no longer fills.
    #[test]
    fn moving_a_slot_judges_the_starter_where_he_plays_in_the_waiting_match() {
        let state = waiting_match_of_a_natural_442();
        for slot in [6, 7] {
            crate::commands::squad::set_slot_position_internal(
                &state,
                ofm_core::state::Career::Active,
                slot,
                "DefensiveMidfielder",
            )
            .unwrap();
        }
        crate::commands::squad::set_player_role_internal(
            &state,
            ofm_core::state::Career::Active,
            "t1_mid1".to_string(),
            Some("AnchorMan".to_string()),
        )
        .unwrap();
        for (off, on) in [("t1_mid1", "t1_bench_cm"), ("t1_mid2", "t1_mid1")] {
            state
                .with_live_match(|session| {
                    session.apply_command(engine::MatchCommand::PreMatchSwap {
                        side: engine::Side::Home,
                        player_off_id: off.to_string(),
                        player_on_id: on.to_string(),
                    })
                })
                .unwrap()
                .expect("the swap is valid");
        }

        crate::commands::squad::set_slot_position_internal(
            &state,
            ofm_core::state::Career::Active,
            6,
            "CentralMidfielder",
        )
        .unwrap();

        let role = state
            .get_game(|game| game.teams[0].player_roles.get("t1_mid1").cloned())
            .unwrap();
        assert_eq!(role, Some(domain::team::PlayerRole::AnchorMan));
        assert_eq!(
            waiting_role(&state, "t1_mid1"),
            engine::PlayerRole::AnchorMan
        );
    }

    /// Given the user's match waiting at kick-off, a tactic saved with slot 6 unmoved, and the slot
    ///       since moved to defensive midfield
    /// When the saved tactic is applied
    /// Then the move is gone from the team and from the waiting match: it is back at "natural".
    #[test]
    fn applying_a_tactic_that_clears_a_move_reaches_the_waiting_match() {
        let state = waiting_match_of_a_natural_442();
        let draft = domain::custom_tactic::CustomTactic {
            id: "plain".to_string(),
            name: "Plain".to_string(),
            description: String::new(),
            formation: "4-4-2".to_string(),
            play_style: "Balanced".to_string(),
            source_preset_name: None,
            contents: None,
        };
        crate::commands::custom_tactics::save_current_tactic_internal(
            &state,
            &draft,
            ofm_core::state::Career::Active,
        )
        .unwrap();
        crate::commands::squad::set_slot_position_internal(
            &state,
            ofm_core::state::Career::Active,
            6,
            "DefensiveMidfielder",
        )
        .unwrap();
        assert!((waiting_midfield_familiarity(&state, "t1_mid1") - CAN_PLAY).abs() < 1e-12);

        crate::commands::custom_tactics::apply_custom_tactic_internal(
            &state,
            "plain",
            ofm_core::state::Career::Active,
        )
        .unwrap();

        let moved = state
            .get_game(|game| game.teams[0].slot_positions.clone())
            .unwrap();
        assert!(moved.is_empty());
        assert!((waiting_midfield_familiarity(&state, "t1_mid1") - 1.0).abs() < 1e-12);
    }

    /// Given the user's match waiting at kick-off, a tactic saved with slot 6 moved to defensive
    ///       midfield and an anchor man there, and the slot since moved back
    /// When the saved tactic is applied
    /// Then the move and the anchor man come back, in the team and in the waiting match (a match
    ///      built after the manager moved the slot back, so it never held the role).
    #[test]
    fn applying_a_tactic_that_restores_a_move_reaches_the_waiting_match() {
        let state = waiting_match_of_a_natural_442();
        crate::commands::squad::set_slot_position_internal(
            &state,
            ofm_core::state::Career::Active,
            6,
            "DefensiveMidfielder",
        )
        .unwrap();
        crate::commands::squad::set_player_role_internal(
            &state,
            ofm_core::state::Career::Active,
            "t1_mid1".to_string(),
            Some("AnchorMan".to_string()),
        )
        .unwrap();
        let draft = domain::custom_tactic::CustomTactic {
            id: "holding".to_string(),
            name: "Holding".to_string(),
            description: String::new(),
            formation: "4-4-2".to_string(),
            play_style: "Balanced".to_string(),
            source_preset_name: None,
            contents: None,
        };
        crate::commands::custom_tactics::save_current_tactic_internal(
            &state,
            &draft,
            ofm_core::state::Career::Active,
        )
        .unwrap();
        crate::commands::squad::set_slot_position_internal(
            &state,
            ofm_core::state::Career::Active,
            6,
            "CentralMidfielder",
        )
        .unwrap();
        assert!((waiting_midfield_familiarity(&state, "t1_mid1") - 1.0).abs() < 1e-12);
        assert_eq!(
            waiting_role(&state, "t1_mid1"),
            engine::PlayerRole::Standard
        );
        // A match built now, with no history of the role the manager once gave him: the tactic's
        // role reaches a match that never held it.
        let rebuilt = state
            .get_game(|game| {
                live_match_manager::create_live_match(game, 0, MatchMode::Live, false).unwrap()
            })
            .unwrap();
        state.set_live_match(rebuilt);

        crate::commands::custom_tactics::apply_custom_tactic_internal(
            &state,
            "holding",
            ofm_core::state::Career::Active,
        )
        .unwrap();

        let (slot, role) = state
            .get_game(|game| {
                (
                    ofm_core::player_rating::team_slots(&game.teams[0])[6].clone(),
                    game.teams[0].player_roles.get("t1_mid1").cloned(),
                )
            })
            .unwrap();
        assert_eq!(slot, Position::DefensiveMidfielder);
        assert_eq!(role, Some(domain::team::PlayerRole::AnchorMan));
        assert!((waiting_midfield_familiarity(&state, "t1_mid1") - CAN_PLAY).abs() < 1e-12);
        assert_eq!(
            waiting_role(&state, "t1_mid1"),
            engine::PlayerRole::AnchorMan
        );
    }

    fn delta_for(results: &[serde_json::Value], player_id: &str) -> i64 {
        results
            .iter()
            .find(|result| result["player_id"] == player_id)
            .and_then(|result| result["delta"].as_i64())
            .unwrap()
    }

    /// A game whose user team has played — the state a press conference is held in.
    ///
    /// `make_game_with_round` leaves both fixtures unplayed, which is the state *before* kick-off;
    /// a conference is held after. Loading through `promote_legacy_league` is what every real load
    /// path does, so the fixture reaches the state production actually reaches rather than one
    /// where only the legacy `league` mirror is populated.
    fn game_after_a_match() -> Game {
        let mut game = make_game_with_round();
        game.competitions[0].fixtures[0].status = FixtureStatus::Completed;
        game.competitions[0].fixtures[0].result = Some(domain::league::MatchResult {
            home_goals: 2,
            away_goals: 1,
            ..Default::default()
        });
        game.league = None;
        game.promote_legacy_league();
        game
    }

    /// Every player's morale, in order. Compared whole so a test asserting "nothing moved" cannot
    /// be satisfied by a fixture whose baseline happens to match a hardcoded number.
    fn morale_snapshot(game: &Game) -> Vec<u8> {
        game.players.iter().map(|p| p.morale).collect()
    }

    /// The same, for every player outside one club.
    fn morale_snapshot_excluding(game: &Game, team_id: &str) -> Vec<u8> {
        game.players
            .iter()
            .filter(|p| p.team_id.as_deref() != Some(team_id))
            .map(|p| p.morale)
            .collect()
    }

    fn press_answer(
        question_id: &str,
        response_id: &str,
        player_id: &str,
    ) -> PressConferenceAnswer {
        PressConferenceAnswer {
            question_id: question_id.to_string(),
            response_id: response_id.to_string(),
            response_text: "Something quotable".to_string(),
            response_text_key: String::new(),
            response_text_params: HashMap::new(),
            player_id: player_id.to_string(),
        }
    }

    /// Given a completed match, when a later answer is unknown, then neither answer takes effect.
    #[test]
    fn an_unknown_answer_leaves_the_whole_press_conference_available() {
        let state = StateManager::new();
        state.set_game(squad_at(50));
        let snapshot =
            || state.get_game(|game| (game.revision, morale_snapshot(game), game.news.len()));
        let before = snapshot();
        let answers = [
            press_answer("result", "confident", ""),
            press_answer("player_focus", "prasie", "t1_mid0"),
        ];
        let career = ofm_core::state::Career::Active;
        let result = super::submit_press_conference_on(&state, career, &answers);
        assert_eq!(
            result.err().as_deref(),
            Some("be.error.liveMatch.unknownPressAnswer")
        );
        assert_eq!(snapshot(), before);
        super::submit_press_conference_on(&state, career, &answers[..1]).unwrap();
    }

    /// Given the tactical question, when the answer is brief, then it is published without a morale draw.
    #[test]
    fn a_brief_tactical_answer_keeps_the_squad_morale() {
        let mut game = squad_at(50);
        let before = morale_snapshot(&game);
        let articles = game.news.len();
        let outcome =
            apply_press_conference(&mut game, &[press_answer("tactics", "brief", "")]).unwrap();
        assert_eq!(outcome.morale_delta, 0);
        assert_eq!(morale_snapshot(&game), before);
        assert_eq!(game.news.len(), articles + 1);
    }

    fn morale_after_a_press_conference(seed: u64) -> Vec<u8> {
        let mut game = game_after_a_match();
        game.seed = seed;
        apply_press_conference(
            &mut game,
            &[
                press_answer("q1", "confident", ""),
                press_answer("q2", "demanding", ""),
            ],
        )
        .expect("press conference applied");
        morale_snapshot(&game)
    }

    /// The user's squad after a match, every player at one morale.
    fn squad_at(morale: u8) -> Game {
        let mut game = game_after_a_match();
        for player in game
            .players
            .iter_mut()
            .filter(|player| player.team_id.as_deref() == Some("team1"))
        {
            player.morale = morale;
        }
        game
    }

    /// Each user's player's morale, by id.
    fn squad_morale(game: &Game) -> Vec<(String, u8)> {
        game.players
            .iter()
            .filter(|player| player.team_id.as_deref() == Some("team1"))
            .map(|player| (player.id.clone(), player.morale))
            .collect()
    }

    /// Where each player at 0 should end, from where the same player went from 50: up by what
    /// the news was worth, or nowhere if it was bad.
    fn expected_from_zero(steady: &Game) -> Vec<(String, u8)> {
        squad_morale(steady)
            .into_iter()
            .map(|(id, morale)| (id, morale.saturating_sub(50)))
            .collect()
    }

    /// Given the user's squad at morale 50, and the same squad at morale 0
    /// When the same team talk is given to both, from the same seed
    /// Then each player at 0 rises by what the talk gave the same player at 50, or stays at 0 if
    ///      the talk went badly: no talk lifts a player to 10 whatever he hears
    #[test]
    fn a_team_talk_moves_a_very_unhappy_player_by_what_it_is_worth_and_no_more() {
        let mut steady = squad_at(50);
        let mut unhappy = squad_at(0);

        apply_team_talk_internal(
            &mut steady,
            TeamTalkTone::parse("aggressive").unwrap(),
            "losing",
            7,
        )
        .unwrap();
        apply_team_talk_internal(
            &mut unhappy,
            TeamTalkTone::parse("aggressive").unwrap(),
            "losing",
            7,
        )
        .unwrap();

        let expected = expected_from_zero(&steady);
        assert!(
            expected.iter().any(|(_, morale)| *morale < 10),
            "the talk must move someone by less than 10 to tell the floor apart: {expected:?}"
        );
        assert_eq!(squad_morale(&unhappy), expected);
    }

    /// Given the user's squad at morale 50, and the same squad at morale 0
    /// When the same upbeat press conference is held for both, from the same seed, praising one
    ///      player by name
    /// Then each player at 0 rises by exactly what the same player at 50 rose, not to 10
    #[test]
    fn good_press_moves_a_very_unhappy_squad_by_what_it_is_worth_and_no_more() {
        let answers = [press_answer("player_focus", "praise", "t1_mid0")];
        let mut steady = squad_at(50);
        steady.seed = 11;
        let mut unhappy = squad_at(0);
        unhappy.seed = 11;

        apply_press_conference(&mut steady, &answers).expect("press conference applied");
        apply_press_conference(&mut unhappy, &answers).expect("press conference applied");

        assert_eq!(squad_morale(&unhappy), expected_from_zero(&steady));
    }

    /// Given the user's squad at morale 50, and the same squad at morale 3
    /// When the same curt press conference is held for both, from the same seed
    /// Then the squad at 50 drops and the squad at 3 stays at 3: bad press lifts nobody to 10
    #[test]
    fn bad_press_never_lifts_a_squad_whose_morale_is_below_ten() {
        let answers = [
            press_answer("q1", "curt", ""),
            press_answer("q2", "evasive", ""),
        ];
        let seed = (0..)
            .find(|&seed| {
                let mut probe = squad_at(50);
                probe.seed = seed;
                apply_press_conference(&mut probe, &answers).expect("press conference applied");
                squad_morale(&probe).iter().all(|(_, morale)| *morale < 50)
            })
            .expect("some seed makes the answers cost morale");
        let mut unhappy = squad_at(3);
        unhappy.seed = seed;

        apply_press_conference(&mut unhappy, &answers).expect("press conference applied");

        let unhappy_morale = squad_morale(&unhappy);
        assert!(
            unhappy_morale.iter().all(|(_, morale)| *morale == 3),
            "{unhappy_morale:?}"
        );
    }

    /// Given a club after a match,
    /// When the same press conference is held twice from the same seed,
    /// Then the squad's mood moves the same way both times, and the seed is what decides by
    ///      how much.
    #[test]
    fn a_press_conference_moves_morale_the_same_way_from_the_same_seed() {
        for seed in 0..20 {
            assert_eq!(
                morale_after_a_press_conference(seed),
                morale_after_a_press_conference(seed),
                "seed {seed}"
            );
        }
        let outcomes: std::collections::BTreeSet<Vec<u8>> =
            (0..40).map(morale_after_a_press_conference).collect();
        assert!(outcomes.len() > 1, "forty seeds all moved the squad alike");
    }

    /// Given a game and a team talk,
    /// When its seed is asked for twice,
    /// Then it is the same; and another tone, another moment or another game's seed asks
    ///      for another.
    #[test]
    fn a_team_talks_seed_comes_from_the_game() {
        let mut game = game_after_a_match();
        game.seed = 5;
        let seed = super::team_talk_seed_in_phase(&game, "calm", "losing", "HalfTime");

        assert_eq!(
            seed,
            super::team_talk_seed_in_phase(&game, "calm", "losing", "HalfTime")
        );
        assert_ne!(
            seed,
            super::team_talk_seed_in_phase(&game, "aggressive", "losing", "HalfTime")
        );
        assert_ne!(
            seed,
            super::team_talk_seed_in_phase(&game, "calm", "winning", "HalfTime")
        );
        assert_ne!(
            seed,
            super::team_talk_seed_in_phase(&game, "calm", "losing", "FullTime"),
            "the same talk at half-time and at full-time is two talks"
        );
        game.seed = 6;
        assert_ne!(
            seed,
            super::team_talk_seed_in_phase(&game, "calm", "losing", "HalfTime")
        );
    }

    #[test]
    fn praising_a_player_from_another_club_is_rejected() {
        // The player id used to be resolved against every player in the world, so a stale or
        // mistaken id could hand an opposition striker the morale boost meant for one of ours.
        let mut game = game_after_a_match();
        let answers = vec![press_answer("player_focus", "praise", "t2_fwd0")];
        let morale_before = morale_snapshot(&game);

        let result = apply_press_conference(&mut game, &answers);

        assert_eq!(result.unwrap_err(), "be.error.playerNotInSquad");
        assert_eq!(
            morale_snapshot(&game),
            morale_before,
            "the rival's morale must not have moved"
        );
        assert!(game.news.is_empty(), "and no article may be filed");
    }

    #[test]
    fn a_press_conference_names_the_match_actually_played() {
        // The scoreline used to arrive over IPC next to the answers, so the article reported
        // whatever the caller passed. It is now read from the last completed fixture.
        let mut game = game_after_a_match();

        apply_press_conference(&mut game, &[press_answer("q1", "humble", "")])
            .expect("press conference applied");

        let params = game.news[0].i18n_params.clone();
        assert_eq!(
            params.get("result").map(String::as_str),
            Some("Home FC 2 - 1 Away FC")
        );
        assert_eq!(params.get("team").map(String::as_str), Some("Home FC"));
    }

    #[test]
    fn a_press_conference_covers_the_last_match_played_not_the_last_league_match() {
        // A cup tie played after the league game is the match the press will ask about. Reading
        // `game.league` — one competition's mirror — would report the league game instead.
        let mut game = game_after_a_match();
        let cup = League {
            id: "cup1".to_string(),
            name: "Test Cup".to_string(),
            season: 1,
            fixtures: vec![Fixture {
                postponement: None,
                id: "cup_fix1".to_string(),
                competition_id: "cup1".to_string(),
                matchday: 1,
                date: "2025-06-16".to_string(),
                home_team_id: "team3".to_string(),
                away_team_id: "team1".to_string(),
                competition: FixtureCompetition::Cup,
                status: FixtureStatus::Completed,
                result: Some(domain::league::MatchResult {
                    home_goals: 0,
                    away_goals: 3,
                    ..Default::default()
                }),
            }],
            ..League::default()
        };
        game.competitions.push(cup);

        apply_press_conference(&mut game, &[press_answer("q1", "humble", "")])
            .expect("press conference applied");

        let params = game.news[0].i18n_params.clone();
        assert_eq!(
            params.get("result").map(String::as_str),
            Some("Third FC 0 - 3 Home FC")
        );
    }

    #[test]
    fn a_second_press_conference_on_the_same_day_is_rejected() {
        // Both articles would carry the same id, so the second is unreachable in a news list that
        // selects by id — and the squad would take the morale swing twice.
        let mut game = game_after_a_match();
        let answers = vec![press_answer("q1", "praise", "")];
        apply_press_conference(&mut game, &answers).expect("first conference applied");
        let morale_after_first: Vec<u8> = game.players.iter().map(|p| p.morale).collect();

        let result = apply_press_conference(&mut game, &answers);

        assert_eq!(
            result.unwrap_err(),
            "be.error.liveMatch.pressConferenceAlreadyHeld"
        );
        assert_eq!(game.news.len(), 1, "no second article");
        let morale_now: Vec<u8> = game.players.iter().map(|p| p.morale).collect();
        assert_eq!(morale_now, morale_after_first, "and no second morale swing");
    }

    const ALREADY_HELD: &str = "be.error.liveMatch.pressConferenceAlreadyHeld";

    /// The career as a fresh reader of its save file has it.
    fn saved_and_reloaded(game: &Game) -> Game {
        let dir = tempfile::tempdir().expect("a saves folder");
        let mut saves = db::save_manager::SaveManager::init(dir.path()).expect("save manager");
        let save_id = saves.create_save(game, "Press").expect("saved");
        saves.load_game(&save_id).expect("loaded")
    }

    /// The article a version before #1656 filed for `team_id`: its id is its date, and only its
    /// scoreline tells which match it was about.
    fn article_named_by_its_day(
        date: &str,
        team_id: &str,
        result: &str,
    ) -> domain::news::NewsArticle {
        domain::news::NewsArticle::new(
            format!("press_conf_{date}"),
            String::new(),
            String::new(),
            String::new(),
            date.to_string(),
            domain::news::NewsCategory::MatchReport,
        )
        .with_teams(vec![team_id.to_string()])
        .with_i18n(
            "",
            "",
            "",
            HashMap::from([("result".to_string(), result.to_string())]),
        )
    }

    /// An older save of a club that beat team2 on 14 June and beat team3 on the 15th, scoring
    /// `home_goals`, with a conference held on the 15th that reports `result`; loaded on the 16th.
    fn older_save_with_a_match_on_each_day(home_goals: u8, result: &str) -> Game {
        let mut game = game_after_a_match();
        let mut second = game.competitions[0].fixtures[0].clone();
        game.competitions[0].fixtures[0].date = "2025-06-14".to_string();
        second.id = "fix3".to_string();
        second.away_team_id = "team3".to_string();
        second.result.as_mut().expect("played").home_goals = home_goals;
        game.competitions[0].fixtures.push(second);
        game.news
            .push(article_named_by_its_day("2025-06-15", "team1", result));
        let mut game = saved_and_reloaded(&game);
        game.clock.advance_days(1);
        game
    }

    /// Given an older save with matches on two days running, and a conference held on the second
    ///       day that reports the first match's score
    /// When it is loaded and a conference about the second match is held
    /// Then it is accepted: the club had not spoken about that one
    #[test]
    fn an_older_saves_morning_conference_is_about_the_day_befores_match() {
        let mut game = older_save_with_a_match_on_each_day(4, "Home FC 2 - 1 Away FC");

        let held = apply_press_conference(&mut game, &[press_answer("q1", "humble", "")]);

        assert_eq!(held.map(|_| ()), Ok(()));
    }

    /// Given the same save, but the conference reports the second match's score
    /// When it is loaded and a conference about the second match is held
    /// Then it is refused
    #[test]
    fn an_older_saves_evening_conference_is_about_that_days_match() {
        let mut game = older_save_with_a_match_on_each_day(4, "Home FC 4 - 1 Third FC");

        let held = apply_press_conference(&mut game, &[press_answer("q1", "humble", "")]);

        assert_eq!(held.map(|_| ()), Err(ALREADY_HELD.to_string()));
    }

    /// Given the same save with both matches against one club and ending alike
    /// When it is loaded and a conference about the second match is held
    /// Then it is accepted: the article cannot tell which match it was about
    #[test]
    fn an_older_saves_conference_that_fits_two_matches_refuses_neither() {
        let mut game = older_save_with_a_match_on_each_day(2, "Home FC 2 - 1 Away FC");
        for fixture in &mut game.competitions[0].fixtures {
            if fixture.id == "fix3" {
                fixture.away_team_id = "team2".to_string();
            }
        }

        let held = apply_press_conference(&mut game, &[press_answer("q1", "humble", "")]);

        assert_eq!(held.map(|_| ()), Ok(()));
    }

    /// Given a manager who spoke about a match, whose career was saved and loaded
    /// When the screen submits answers three days later, no other match having been played
    /// Then they are refused: one conference about a match, whatever the day
    #[test]
    fn a_match_is_spoken_about_once_after_a_reload() {
        let mut game = game_after_a_match();
        let answers = [press_answer("q1", "praise", "")];
        apply_press_conference(&mut game, &answers).expect("the first conference");
        let mut game = saved_and_reloaded(&game);
        game.clock.advance_days(3);
        let morale = morale_snapshot(&game);
        let state = StateManager::new();
        state.set_game(game);

        let refused =
            super::submit_press_conference_on(&state, ofm_core::state::Career::Active, &answers)
                .map(|_| ());

        assert_eq!(refused, Err(ALREADY_HELD.to_string()));
        let left = state.get_game(Game::clone).expect("a game");
        assert_eq!(left.news.len(), 1);
        assert_eq!(morale_snapshot(&left), morale);
    }

    /// Given a save from before #1656, whose conference article carries only the day it was held:
    ///       the day of the latest match
    /// When it is loaded and a conference is held the next day
    /// Then it is refused
    #[test]
    fn an_older_saves_conference_counts_for_the_match_before_it() {
        let mut game = game_after_a_match();
        game.news.push(article_named_by_its_day(
            "2025-06-15",
            "team1",
            "Home FC 2 - 1 Away FC",
        ));
        let mut game = saved_and_reloaded(&game);
        game.clock.advance_days(1);

        let result = apply_press_conference(&mut game, &[press_answer("q1", "praise", "")]);

        assert_eq!(result.unwrap_err(), ALREADY_HELD);
    }

    /// Given a save from before #1656, whose last conference was held the day before the latest
    ///       match
    /// When it is loaded and a conference is held
    /// Then it is accepted: that one was about an earlier match
    #[test]
    fn an_older_saves_conference_does_not_count_for_a_later_match() {
        let mut game = game_after_a_match();
        game.news.push(article_named_by_its_day(
            "2025-06-14",
            "team1",
            "Home FC 2 - 1 Away FC",
        ));
        let mut game = saved_and_reloaded(&game);

        apply_press_conference(&mut game, &[press_answer("q1", "praise", "")])
            .expect("the match has not been spoken about");
    }

    /// Given a manager who spoke about a match
    /// When the club plays again and they speak about that match
    /// Then it is accepted, and its article has an id of its own
    #[test]
    fn the_next_match_is_worth_another_conference() {
        let mut game = game_after_a_match();
        let answers = [press_answer("q1", "humble", "")];
        apply_press_conference(&mut game, &answers).expect("the first conference");
        let mut next = game.competitions[0].fixtures[0].clone();
        next.id = "fix3".to_string();
        next.date = "2025-06-18".to_string();
        game.competitions[0].fixtures.push(next);
        game.clock.advance_days(3);

        apply_press_conference(&mut game, &answers).expect("the second match's conference");

        assert_eq!(game.news.len(), 2);
        assert_ne!(game.news[0].id, game.news[1].id);
    }

    /// Given a manager who spoke for a club, with an article that names the match and with an
    ///       older save's that names the day
    /// When they take over the club they had just played, or one that played the same day
    /// Then they can speak about the new club's match
    #[test]
    fn a_manager_who_changes_club_can_speak_about_the_new_clubs_match() {
        let answers = [press_answer("q1", "humble", "")];
        for new_club in ["team2", "team3"] {
            for older_save in [false, true] {
                let mut game = game_after_a_match();
                let result = game.competitions[0].fixtures[0].result.clone();
                game.competitions[0].fixtures[1].status = FixtureStatus::Completed;
                game.competitions[0].fixtures[1].result = result;
                if older_save {
                    game.news.push(article_named_by_its_day(
                        "2025-06-15",
                        "team1",
                        "Home FC 2 - 1 Away FC",
                    ));
                } else {
                    apply_press_conference(&mut game, &answers).expect("the old club's");
                }
                game.manager.hire(new_club.to_string());

                let held = apply_press_conference(&mut game, &answers).map(|_| ());

                assert_eq!(held, Ok(()), "{new_club}, older save: {older_save}");
            }
        }
    }

    /// Given a submission that answers one question twice
    /// When the conference is held
    /// Then it is refused, and nothing moves or is filed
    #[test]
    fn a_question_answered_twice_is_refused() {
        let mut game = game_after_a_match();
        let morale = morale_snapshot(&game);

        let result = apply_press_conference(
            &mut game,
            &[
                press_answer("fans", "praise", ""),
                press_answer("ahead", "ambitious", ""),
                press_answer("fans", "praise", ""),
            ],
        );

        assert_eq!(
            result.unwrap_err(),
            "be.error.liveMatch.pressQuestionAnsweredTwice"
        );
        assert_eq!(morale_snapshot(&game), morale);
        assert!(game.news.is_empty());
    }

    #[test]
    fn a_press_conference_before_any_match_is_rejected() {
        // Nothing has been played, so there is no result to report and no article to file.
        let mut game = make_game_with_round();

        let morale_before = morale_snapshot(&game);

        let result = apply_press_conference(&mut game, &[press_answer("q1", "humble", "")]);

        assert_eq!(result.unwrap_err(), "be.error.liveMatch.noCompletedMatch");
        assert!(game.news.is_empty());
        assert_eq!(morale_snapshot(&game), morale_before);
    }

    #[test]
    fn only_the_user_squad_takes_the_press_conference_morale() {
        let mut game = game_after_a_match();
        let others_before = morale_snapshot_excluding(&game, "team1");

        apply_press_conference(&mut game, &[press_answer("q1", "confident", "")])
            .expect("press conference applied");

        assert_eq!(
            morale_snapshot_excluding(&game, "team1"),
            others_before,
            "no other club hears the manager's press conference"
        );
    }

    #[test]
    fn finish_live_match_persists_user_standings_update() {
        // Regression: finish_live_match_day calls sync_legacy_league at the end,
        // which copies game.competitions[i] back into game.league. If
        // apply_match_report's standings/fixture update only landed on the legacy
        // mirror, the sync silently wipes it out — leaving the user's team with
        // played=0 in the table even though the result mail was sent.
        let state = StateManager::new();
        let game = make_game_with_round();

        let mut session =
            live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();
        session.run_to_completion().unwrap();

        state.set_game(game);
        state.set_live_match(session);

        finish_live_match_internal(&state, ofm_core::state::Career::Active)
            .expect("finish live match response");

        // Assert against the persisted state — not just the cloned response.game
        // — so a missing state.set_game() call would surface here.
        let persisted_game = state
            .get_game(|game| game.clone())
            .expect("game persisted in state after finish_live_match_internal");

        let competition = persisted_game
            .competitions
            .first()
            .expect("user competition retained");
        let user_entry = competition
            .standings
            .iter()
            .find(|entry| entry.team_id == "team1")
            .expect("user team standings entry");
        assert_eq!(
            user_entry.played, 1,
            "user team must have played count incremented after live match",
        );
        let opp_entry = competition
            .standings
            .iter()
            .find(|entry| entry.team_id == "team2")
            .expect("opponent team standings entry");
        assert_eq!(
            opp_entry.played, 1,
            "opponent played count must also update"
        );
        assert_eq!(
            user_entry.points + opp_entry.points,
            user_entry.won * 3 + opp_entry.won * 3 + (user_entry.drawn + opp_entry.drawn),
            "points must agree with W/D record",
        );

        let user_fixture = competition.fixtures.first().expect("user fixture retained");
        assert!(
            matches!(
                user_fixture.status,
                domain::league::FixtureStatus::Completed
            ),
            "user fixture must be marked Completed",
        );
        assert!(
            user_fixture.result.is_some(),
            "user fixture result must be recorded",
        );
    }

    /// Given a live league match whose session carries what each side was expected to take at
    ///       kick-off
    /// When the match is finished
    /// Then the stored result keeps the session's expectation, not one worked out after the match
    #[test]
    fn finishing_a_live_match_keeps_the_expectation_its_session_kicked_off_with() {
        let state = StateManager::new();
        let game = make_game_with_round();
        let mut session =
            live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();
        session.run_to_completion().unwrap();
        // Values no rating of these squads gives, so only the session can be their source.
        let frozen = domain::league::ExpectedPoints {
            home: 2.75,
            away: 0.125,
            home_stint: None,
            away_stint: None,
        };
        session.expected_points = Some(frozen.clone());
        state.set_game(game);
        state.set_live_match(session);

        finish_live_match_internal(&state, ofm_core::state::Career::Active)
            .expect("finish live match response");

        let persisted = state
            .get_game(|game| game.clone())
            .expect("game persisted in state after finish_live_match_internal");
        let result = persisted.competitions[0].fixtures[0]
            .result
            .clone()
            .expect("the user's fixture was played");
        assert_eq!(result.expected_points, Some(frozen));
    }

    #[test]
    fn finish_live_match_returns_completed_round_summary_response() {
        let state = StateManager::new();
        let mut game = make_game_with_round();
        let today = game.clock.today().to_iso();
        ofm_core::turn::simulate_other_matches(&mut game, &today, Some(0));
        // Mirror the GUI day-start flow, which writes the updated competition
        // back before the match finishes: finish_live_match treats
        // game.competitions as the source of truth.
        game.competitions[0] = game.league.clone().unwrap();

        let mut session =
            live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();
        session.run_to_completion().unwrap();

        state.set_game(game);
        state.set_live_match(session);

        let response = finish_live_match_internal(&state, ofm_core::state::Career::Active)
            .expect("finish live match response");

        let round_summary = response.round_summary.expect("round summary response");
        assert!(round_summary.is_complete);
        assert_eq!(round_summary.pending_fixture_count, 0);
        assert_eq!(round_summary.completed_results.len(), 2);
        // The digest exists to show movement, so at least one club has to have moved. Taking the
        // baseline at finish time instead of at session creation makes every delta zero — the
        // round has already been played by then — and the assertions above all still pass.
        assert!(
            round_summary
                .standings_delta
                .iter()
                .any(|delta| delta.points_delta != 0),
            "a played round must move somebody: {:?}",
            round_summary
                .standings_delta
                .iter()
                .map(|delta| (
                    delta.team_id.as_str(),
                    delta.previous_position,
                    delta.current_position,
                    delta.points_delta
                ))
                .collect::<Vec<_>>()
        );
        assert_eq!(response.game.clock.today().to_iso(), "2025-06-16");
    }

    /// Finishes the user's match of the day in `game` as the match screen does, and gives the reply.
    fn reply_to_finishing_todays_match(game: Game) -> super::FinishLiveMatchResponse {
        let session =
            live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();
        let state = StateManager::new();
        state.set_game(game);
        state.set_live_match(session);
        finish_live_match_internal(&state, ofm_core::state::Career::Active)
            .expect("finish live match response")
    }

    /// Given a manager the board sacks on the day of his match
    /// When he finishes the match
    /// Then the reply says so, with the game he is out of work in
    #[test]
    fn finishing_a_live_match_says_that_the_manager_was_sacked() {
        let mut game = make_game_with_round();
        game.manager.satisfaction = 0;
        game.manager.warning_stage = 2;

        let reply = reply_to_finishing_todays_match(game);

        assert_eq!(reply.game.manager.team_id, None);
        assert!(reply.fired);
    }

    /// Given a manager the board keeps
    /// When he finishes his match
    /// Then the reply does not say that he was sacked
    #[test]
    fn finishing_a_live_match_does_not_sack_a_manager_who_keeps_his_job() {
        let reply = reply_to_finishing_todays_match(make_game_with_round());

        assert!(reply.game.manager.team_id.is_some());
        assert!(!reply.fired);
    }

    /// Given a manager without a club
    /// When he finishes a match he watched
    /// Then the reply does not say that he was sacked: he had no club to lose that day
    #[test]
    fn finishing_a_watched_match_does_not_sack_a_manager_without_a_club() {
        let state = watching_a_league_match_without_a_club();

        let reply = finish_live_match_internal(&state, ofm_core::state::Career::Token(2))
            .expect("finish the watched match");

        assert_eq!(reply.game.manager.team_id, None);
        assert!(!reply.fired);
    }

    // Regression: MCP match_finish could be called mid-match and persisted the
    // partial score (or a half-taken shootout) as the final result. The finish
    // path must run the remainder so the report describes a completed match.
    #[test]
    fn finish_live_match_completes_an_unfinished_match_first() {
        let state = StateManager::new();
        let game = make_game_with_round();

        let mut session =
            live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false).unwrap();
        // Step only a few minutes — nowhere near full time.
        session.step_many(5).unwrap();
        assert!(!session.is_finished());

        state.set_game(game);
        state.set_live_match(session);

        finish_live_match_internal(&state, ofm_core::state::Career::Active)
            .expect("finish live match");

        let fixture = state
            .get_game(|g| g.competitions[0].fixtures[0].clone())
            .unwrap();
        assert_eq!(fixture.status, FixtureStatus::Completed);
        let report = fixture
            .result
            .expect("result persisted")
            .report
            .expect("compact report persisted");
        assert!(
            report.total_minutes >= 90,
            "persisted report must describe a full match, got {} minutes",
            report.total_minutes
        );
    }

    /// Given a league fixture tied at regulation time, when a caller requests extra time,
    /// then the fixture ends as a draw without extra time or a shootout.
    #[test]
    fn a_drawn_league_match_ignores_a_callers_extra_time_request() {
        let mut session = level_at_regulation_full_time(|seed| {
            let state = StateManager::new();
            let mut game = make_game_with_round();
            game.seed = seed;
            state.set_game(game);
            super::start_live_match_internal(
                &state,
                ofm_core::state::Career::Active,
                0,
                "spectator",
                true,
                Some("league1"),
                Some("fix1"),
            )
            .expect("start league fixture");
            state.take_live_match().unwrap()
        });
        let remainder = session.run_to_completion().unwrap();
        assert!(
            remainder
                .iter()
                .all(|minute| minute.phase == engine::MatchPhase::Finished),
            "a league draw must finish without entering extra time"
        );
        assert_eq!(session.snapshot().home_score, session.snapshot().away_score);
        assert!(session.snapshot().penalty_shootout.is_none());
    }

    /// The fixture `start` kicks off for a game seed, at regulation full time, for the first seed
    /// in 1..=200 where it is level then. The scenario is a draw, not any one seed: a change to
    /// how often the engine scores moves which seeds draw (#1132 did).
    fn level_at_regulation_full_time(
        start: impl Fn(u64) -> live_match_manager::LiveMatchSession,
    ) -> live_match_manager::LiveMatchSession {
        for seed in 1..=200 {
            let mut session = start(seed);
            advance_to_regulation_end(&mut session);
            let regulation = session.snapshot();
            if regulation.home_score == regulation.away_score {
                return session;
            }
        }
        panic!("no seed in 1..=200 is level at regulation full time");
    }

    fn advance_to_regulation_end(session: &mut live_match_manager::LiveMatchSession) {
        for _ in 0..200 {
            if session.snapshot().phase == engine::MatchPhase::FullTime {
                return;
            }
            super::live_session_tests::fill_an_empty_goal(session);
            session.step().unwrap();
        }
        panic!("the fixture must reach regulation full time");
    }

    /// Given a cup tie between the league fixture's clubs and a domestic mirror,
    /// when the tie is selected by stable identity with extra time disabled by the caller,
    /// then its regulation draw continues to extra time and yields one winner in that cup.
    #[test]
    fn a_knockout_draw_uses_its_own_competition_despite_a_callers_flag() {
        let mut session = level_at_regulation_full_time(|seed| {
            let state = StateManager::new();
            let mut game = make_game_with_round();
            game.seed = seed;
            let mut cup = make_knockout_cup("2025-06-15");
            cup.fixtures[0].away_team_id = "team2".to_string();
            game.competitions.push(cup);
            state.set_game(game);
            super::start_live_match_internal(
                &state,
                ofm_core::state::Career::Active,
                1,
                "spectator",
                false,
                Some("cup1"),
                Some("cupfix1"),
            )
            .expect("stable identity selects the cup, not the raw league index");
            state.take_live_match().unwrap()
        });
        assert_eq!(session.competition_id, "cup1");
        assert_eq!(session.fixture_id, "cupfix1");
        assert_eq!(session.snapshot().home_score, session.snapshot().away_score);
        let remainder = session.run_to_completion().unwrap();
        assert!(
            remainder
                .iter()
                .any(|minute| minute.phase == engine::MatchPhase::ExtraTimeFirstHalf),
            "a knockout draw must enter extra time"
        );
        let final_score = session.snapshot();
        assert!(
            final_score.home_score != final_score.away_score
                || final_score
                    .penalty_shootout
                    .as_ref()
                    .is_some_and(|shootout| shootout.home_scored != shootout.away_scored),
            "the tie must produce one winner"
        );
    }

    /// Given a scheduled round, when the start mode is unknown, then no match starts or is played.
    #[test]
    fn an_unknown_start_mode_leaves_the_round_unplayed() {
        let state = StateManager::new();
        state.set_game(make_game_with_round());
        for mode in ["spectater", "delegate", ""] {
            let result = super::start_live_match_internal(
                &state,
                ofm_core::state::Career::Active,
                0,
                mode,
                false,
                Some("league1"),
                Some("fix1"),
            );
            assert_eq!(result.err().as_deref(), Some("be.error.unknownMatchMode"));
            assert!(state.with_live_match(|_| ()).is_none());
            assert_eq!(state.get_game(|game| game.revision), Some(0));
        }
    }

    /// Given a cup tie next week and a league game today, when the desktop requests the tie,
    /// then the league stays in place and no player is signed or match started.
    #[test]
    fn the_desktop_refuses_next_weeks_cup_tie_before_kick_off() {
        use crate::commands::{game_json::active_game_json, wrapper_testkit::WrapperApp};

        let mut game = make_game_with_round();
        game.competitions.push(make_knockout_cup("2025-06-22"));
        game.players[0].team_id = None;
        let app = WrapperApp::new(game, false);
        let before = active_game_json(&app.state());

        let result = super::start_live_match(
            app.state(),
            0,
            "live".into(),
            false,
            Some("cup1".into()),
            Some("cupfix1".into()),
            app.token,
        );
        assert_eq!(result.unwrap_err(), "be.error.liveMatch.fixtureNotToday");
        assert_eq!(active_game_json(&app.state()), before);
        assert_eq!(
            app.state().get_game(|game| game.day_start.is_none()),
            Some(true)
        );
        assert!(app.state().with_live_match(|_| ()).is_none());
    }

    /// Given a league copy and its competition disagree on the date, when starting by index,
    /// then neither a stale copy nor a rescheduled fixture can start the match on the wrong day.
    #[test]
    fn an_index_start_requires_today_in_both_copies_of_the_fixture() {
        use crate::commands::game_json::active_game_json;

        for stale_mirror in [false, true] {
            let mut game = make_game_with_round();
            let league = if stale_mirror {
                game.league.as_mut().unwrap()
            } else {
                &mut game.competitions[0]
            };
            league.fixtures[0].date = "2025-06-14".into();
            let state = StateManager::new();
            state.set_game(game);
            let before = active_game_json(&state);
            let result = super::start_live_match_internal(
                &state,
                ofm_core::state::Career::Active,
                0,
                "instant",
                false,
                None,
                None,
            );
            assert_eq!(result.unwrap_err(), "be.error.liveMatch.fixtureNotToday");
            assert_eq!(active_game_json(&state), before);
            assert!(state.with_live_match(|_| ()).is_none());
        }
    }

    fn assert_other_match_refused(mut game: Game, index: usize, fixture_id: Option<&str>) {
        use crate::commands::game_json::active_game_json;

        game.seed = 1747;
        let state = StateManager::new();
        state.set_game(game);
        // Includes the clock and the seed from which match RNGs are derived, but not day_start.
        let before = active_game_json(&state);
        let result = super::start_live_match_internal(
            &state,
            ofm_core::state::Career::Active,
            index,
            "spectator",
            false,
            fixture_id.map(|_| "league1"),
            fixture_id,
        );
        assert_eq!(result.unwrap_err(), "be.error.liveMatch.notYourMatch");
        assert_eq!(active_game_json(&state), before);
        assert_eq!(state.get_game(|game| game.day_start.is_none()), Some(true));
        assert!(state.get_stats_state(|_| ()).is_none());
        assert!(state.with_live_match(|_| ()).is_none());
    }

    /// Given my league match today, when I pick the other index, then the round stays unplayed.
    #[test]
    fn another_clubs_match_is_refused_by_index() {
        assert_other_match_refused(make_game_with_round(), 1, None);
    }

    /// Given my match at index zero, when the IDs name another match, then even the old mirror stays.
    #[test]
    fn another_clubs_match_is_refused_by_id() {
        let mut game = make_game_with_round();
        game.league.as_mut().unwrap().name = "Old league name".into();
        assert_other_match_refused(game, 0, Some("fix2"));
    }

    /// Given a legacy save with only a league, when I pick another match, then mine stays unplayed.
    #[test]
    fn a_mirror_only_save_still_protects_my_clubs_match() {
        let mut game = make_game_with_round();
        game.competitions.clear();
        assert_other_match_refused(game, 1, None);
    }

    /// Given stale teams under the same ID, when I start by index, then both copies must include my club.
    #[test]
    fn an_index_cannot_pass_off_another_clubs_match_as_mine() {
        for stale_index in [0, 1] {
            let mut game = make_game_with_round();
            let mirror = game.league.as_mut().unwrap();
            mirror.fixtures.swap(0, 1);
            mirror.fixtures[0].id = "fix1".into();
            mirror.fixtures[1].id = "fix2".into();
            assert_other_match_refused(game, stale_index, None);
        }
    }

    fn assert_own_match_starts_after_a_wrong_choice(by_id: bool) {
        let mut game = make_game_with_round();
        game.manager.hire("team2".into());
        let state = StateManager::new();
        state.set_game(game);
        // With IDs the raw index deliberately points at the other match.
        let start = |index: usize, id: &str| {
            super::start_live_match_internal(
                &state,
                ofm_core::state::Career::Active,
                if by_id { 1 - index } else { index },
                "live",
                false,
                by_id.then_some("league1"),
                by_id.then_some(id),
            )
        };
        start(1, "fix2").expect_err("the wrong choice must leave our match available");
        start(0, "fix1").expect("start our away match");
        let session = state.take_live_match().unwrap();
        assert_eq!(session.fixture_id, "fix1");
        assert_eq!(session.user_side, Some(engine::Side::Away));
        let fixtures = state
            .get_game(|game| game.competitions[0].fixtures.clone())
            .unwrap();
        assert_eq!(fixtures[0].status, FixtureStatus::Scheduled);
        assert!(fixtures[0].result.is_none());
        assert_eq!(fixtures[1].status, FixtureStatus::Completed);
        assert!(fixtures[1].result.is_some());
    }

    /// Given a wrong index, when I retry with my own, then only the rest of the round is simulated.
    #[test]
    fn my_own_match_starts_by_index_after_a_wrong_choice() {
        assert_own_match_starts_after_a_wrong_choice(false);
    }

    /// Given a wrong fixture ID, when I name my own match, then only the other match is simulated.
    #[test]
    fn my_own_match_starts_by_id_after_a_wrong_choice() {
        assert_own_match_starts_after_a_wrong_choice(true);
    }

    fn game_with_only_a_cup_tie_for_my_club_today() -> Game {
        let mut game = make_game_with_round();
        game.competitions[0].fixtures[0].date = "2025-06-22".into();
        game.sync_legacy_league();
        let mut cup = make_knockout_cup("2025-06-15");
        cup.fixtures[0].away_team_id = "team2".into();
        game.competitions.push(cup);
        game
    }

    /// Given my cup tie today, when I pick a league index, then neither competition changes.
    #[test]
    fn a_cup_tie_protects_my_match_from_a_league_start_by_index() {
        assert_other_match_refused(game_with_only_a_cup_tie_for_my_club_today(), 1, None);
    }

    /// Given my cup tie today, when I name a league fixture, then neither competition changes.
    #[test]
    fn a_cup_tie_protects_my_match_from_a_league_start_by_id() {
        assert_other_match_refused(
            game_with_only_a_cup_tie_for_my_club_today(),
            0,
            Some("fix2"),
        );
    }

    /// Given a career that follows only the league, and my cup tie today
    /// When I pick a league match between two other clubs
    /// Then I am sent to my own and nothing changes: following a competition decides whose matches
    ///      make the news, not whether my club's match is mine to play.
    #[test]
    fn a_cup_tie_i_do_not_follow_still_protects_my_match() {
        let mut game = game_with_only_a_cup_tie_for_my_club_today();
        game.active_competition_ids = vec!["league1".into()];
        assert_other_match_refused(game, 1, None);
    }

    /// Given no club, when I name a league fixture, then I can still watch it.
    #[test]
    fn a_manager_without_a_club_can_still_watch_a_match() {
        let mut game = make_game_with_round();
        game.manager.team_id = None;
        let state = StateManager::new();
        state.set_game(game);
        super::start_live_match_internal(
            &state,
            ofm_core::state::Career::Active,
            0,
            "spectator",
            false,
            Some("league1"),
            Some("fix2"),
        )
        .expect("watch a match without a club");
        assert_eq!(state.take_live_match().unwrap().fixture_id, "fix2");
    }

    /// Given a league or knockout fixture and any supported match mode,
    /// when it starts with a contradictory caller flag, then fixture rules decide eligibility.
    #[test]
    fn live_spectator_and_instant_use_the_same_fixture_eligibility() {
        for mode in ["live", "spectator", "instant"] {
            for knockout in [false, true] {
                for stable_identity in [false, true] {
                    let state = StateManager::new();
                    let mut game = make_game_with_round();
                    if knockout {
                        let cup = make_knockout_cup("2025-06-15");
                        if !stable_identity {
                            game.league = Some(cup.clone());
                        }
                        game.competitions.push(cup);
                    }
                    state.set_game(game);
                    let (competition, fixture) = if !stable_identity {
                        (None, None)
                    } else if knockout {
                        (Some("cup1"), Some("cupfix1"))
                    } else {
                        (Some("league1"), Some("fix1"))
                    };
                    let snapshot = super::start_live_match_internal(
                        &state,
                        ofm_core::state::Career::Active,
                        0,
                        mode,
                        !knockout,
                        competition,
                        fixture,
                    )
                    .expect("fixture starts");
                    assert_eq!(
                        snapshot.allows_extra_time, knockout,
                        "mode {mode}, stable identity {stable_identity}"
                    );
                }
            }
        }
    }

    /// Given a serialized career with a cup fixture and a domestic mirror,
    /// when loaded and started by the saved competition/fixture identity,
    /// then the cup's extra-time eligibility survives loading.
    #[test]
    fn a_loaded_cup_fixture_keeps_its_extra_time_eligibility() {
        let state = StateManager::new();
        let mut game = make_game_with_round();
        game.competitions.push(make_knockout_cup("2025-06-15"));
        let loaded =
            serde_json::from_value(ofm_core::wire::truthful_value(&game).unwrap()).unwrap();
        state.set_game(loaded);
        let snapshot = super::start_live_match_internal(
            &state,
            ofm_core::state::Career::Active,
            0,
            "live",
            false,
            Some("cup1"),
            Some("cupfix1"),
        )
        .expect("loaded cup fixture starts");
        assert!(
            snapshot.allows_extra_time,
            "the loaded cup must allow a decider"
        );
        assert_eq!(
            state
                .with_live_match(|session| session.fixture_id.clone())
                .as_deref(),
            Some("cupfix1")
        );
    }

    fn watching_a_league_match_without_a_club() -> StateManager {
        let mut game = game_with_only_a_cup_tie_for_my_club_today();
        game.manager.team_id = None;
        game.sync_user_manager_record();
        game.teams[0].reputation = game.manager.reputation;
        game.seed = 42; // The club would hire the manager today or tomorrow.
        game.career_token = 2;
        let state = StateManager::new();
        state.set_game(game);
        super::start_live_match_internal(
            &state,
            ofm_core::state::Career::Token(2),
            1,
            "spectator",
            false,
            Some("league1"),
            Some("fix2"),
        )
        .expect("watch the league match");
        state
    }

    fn assert_job_refused_without_changes(state: &StateManager, attempt: impl FnOnce() -> String) {
        // Even the revision must stay put. Entering the write would raise it.
        let game = || {
            state
                .get_game(ofm_core::wire::truthful_value)
                .unwrap()
                .unwrap()
        };
        let open_match = || {
            state
                .with_live_match(|session| {
                    (
                        session.competition_id.clone(),
                        session.fixture_id.clone(),
                        session.mode,
                        session.user_side,
                        session.rng.clone(),
                        serde_json::to_value(session.snapshot()).unwrap(),
                    )
                })
                .expect("the match is still open")
        };
        let before = game();
        let watched = open_match();
        assert_eq!(before["manager"]["team_id"], serde_json::Value::Null);

        assert_eq!(attempt(), "be.error.liveMatch.inProgress");
        assert_eq!(game(), before);
        assert_eq!(open_match(), watched);
    }

    /// Given I have no club and am watching a league match
    /// When I apply to a club with a cup tie today
    /// Then I must finish first and both the career and the open match stay unchanged.
    #[test]
    fn applying_during_a_match_leaves_the_game_and_match_unchanged() {
        let state = watching_a_league_match_without_a_club();
        assert_job_refused_without_changes(&state, || {
            crate::commands::jobs::apply_for_job_internal(
                &state,
                ofm_core::state::Career::Token(2),
                "team1",
            )
            .unwrap_err()
        });
    }

    /// Given I had to finish watching a match before I could apply
    /// When I finish the match and apply for the same job through jobs_apply
    /// Then the club hires me and the screens hear about the hire once.
    #[cfg(feature = "mcp")]
    #[test]
    fn jobs_apply_can_hire_me_for_the_same_job_after_match_finish() {
        use crate::mcp_server::tools_impl::{
            live_match::match_finish, season::jobs_apply, testkit::McpTestApp,
        };
        use mcp_results::season::JobApplicationOutcome;

        let app = McpTestApp::new(watching_a_league_match_without_a_club());
        let apply = || jobs_apply(app.ctx.clone(), "team1".into());
        assert_eq!(apply().unwrap_err(), "be.error.liveMatch.inProgress");
        assert_eq!(app.changes_announced(), 0);

        match_finish(app.ctx.clone()).expect("finish the watched match");
        let changes = app.changes_announced();
        let applied = apply().expect("apply again after the match");

        assert_eq!(applied.outcome, JobApplicationOutcome::Hired);
        assert_eq!(app.game().manager.team_id.as_deref(), Some("team1"));
        assert_eq!(app.changes_announced(), changes + 1);
    }

    /// Given I am watching a match without a club
    /// When I choose a team through the tool
    /// Then the match stays open and no career is installed or saved.
    #[cfg(feature = "mcp")]
    #[test]
    fn choosing_a_club_during_a_match_keeps_it_open_and_writes_no_save() {
        use crate::mcp_server::tools_impl::{game::game_select_team, testkit::McpTestApp};

        let app = McpTestApp::new(watching_a_league_match_without_a_club());
        assert_job_refused_without_changes(&app.ctx.state_manager, || {
            game_select_team(app.ctx.clone(), "team1".into()).unwrap_err()
        });
        assert_eq!(app.changes_announced(), 0);
        let saves = app.ctx.save_manager_state.0.lock().expect("save manager");
        assert!(saves.saves_on_disk().expect("read saves").is_empty());
    }

    /// Given a club choice refused during a match
    /// When I finish the match and choose the same club
    /// Then the tool installs and saves my choice.
    #[cfg(feature = "mcp")]
    #[test]
    fn game_select_team_saves_my_club_after_match_finish() {
        use crate::mcp_server::tools_impl::{
            game::game_select_team, live_match::match_finish, testkit::McpTestApp,
        };

        let app = McpTestApp::new(watching_a_league_match_without_a_club());
        let choose = || game_select_team(app.ctx.clone(), "team1".into());
        assert_eq!(choose().unwrap_err(), "be.error.liveMatch.inProgress");
        match_finish(app.ctx.clone()).expect("finish the watched match");

        let chosen = choose().expect("choose the club");
        assert_eq!(app.game().manager.team_id.as_deref(), Some("team1"));
        let saved = app.saved_game(&chosen.save_id);
        assert_eq!(saved.manager.team_id.as_deref(), Some("team1"));
    }

    const JOB_OFFER: &str = "job_offer_team1_2025-06-15";
    const JOB_ACTION: &str = "respond_team1";

    fn watching_with_a_job_offer() -> StateManager {
        let state = watching_a_league_match_without_a_club();
        state
            .update_game(|game| {
                // Only the cup club is within reach. Ask it to send a real offer.
                for team in &mut game.teams[1..] {
                    team.reputation = 950;
                }
                game.days_since_last_job_offer = Some(10);
                ofm_core::job_offers::check_job_offers(game);
                let offer = game.messages.iter().find(|m| m.id == JOB_OFFER).unwrap();
                assert!(!offer.actions[0].resolved);
            })
            .unwrap();
        state
    }

    fn answer_job_offer(state: &StateManager, answer: &str) -> Result<serde_json::Value, String> {
        crate::commands::messages::resolve_message_action_internal(
            state,
            ofm_core::state::Career::Token(2),
            JOB_OFFER,
            JOB_ACTION,
            Some(answer),
        )
    }

    /// Given an unanswered job offer while I watch a league match
    /// When I accept it from the inbox
    /// Then the refusal leaves the offer, game and open match unchanged.
    #[test]
    fn accepting_a_job_during_a_match_leaves_the_offer_and_match_unchanged() {
        let state = watching_with_a_job_offer();
        assert_job_refused_without_changes(&state, || {
            answer_job_offer(&state, "accept").unwrap_err()
        });
    }

    /// Given the inbox tool refused a job while a match was open
    /// When I finish the match and accept the same offer
    /// Then I take charge of the club and only the successful reply announces a change.
    #[cfg(feature = "mcp")]
    #[test]
    fn the_inbox_tool_can_accept_the_same_offer_after_match_finish() {
        use crate::mcp_server::tools_impl::{
            inbox::inbox_resolve_action, live_match::match_finish, testkit::McpTestApp,
        };

        let app = McpTestApp::new(watching_with_a_job_offer());
        let accept = || {
            inbox_resolve_action(
                app.ctx.clone(),
                JOB_OFFER.into(),
                JOB_ACTION.into(),
                Some("accept".into()),
            )
        };
        assert_eq!(accept().unwrap_err(), "be.error.liveMatch.inProgress");
        assert_eq!(app.changes_announced(), 0);

        match_finish(app.ctx.clone()).expect("finish the watched match");
        let changes = app.changes_announced();
        accept().expect("the same offer is still open");

        let game = app.game();
        assert_eq!(game.manager.team_id.as_deref(), Some("team1"));
        let offer = game.messages.iter().find(|m| m.id == JOB_OFFER).unwrap();
        assert!(offer.actions[0].resolved);
        assert_eq!(app.changes_announced(), changes + 1);
    }

    /// Given a job offer and an open match
    /// When I decline the offer
    /// Then the offer is answered and I keep watching without a club.
    #[test]
    fn declining_a_job_offer_still_works_during_a_match() {
        let state = watching_with_a_job_offer();

        let reply = answer_job_offer(&state, "decline").unwrap();

        assert_eq!(reply["effect_i18n_key"], "be.msg.jobOffer.effects.declined");
        state
            .get_game(|game| {
                assert!(game.manager.team_id.is_none());
                let offer = game.messages.iter().find(|m| m.id == JOB_OFFER).unwrap();
                assert!(offer.actions[0].resolved);
            })
            .unwrap();
        assert_eq!(state.take_live_match().unwrap().fixture_id, "fix2");
    }

    /// Given a job offer dated tomorrow and a match today
    /// When I try to accept it early
    /// Then the match refusal cannot reveal a hidden offer.
    #[test]
    fn a_future_job_offer_stays_hidden_during_a_match() {
        let state = watching_with_a_job_offer();
        state
            .update_game(|game| {
                let offer = game
                    .messages
                    .iter_mut()
                    .find(|m| m.id == JOB_OFFER)
                    .unwrap();
                offer.date = "2025-06-16".into();
            })
            .unwrap();

        let refused = answer_job_offer(&state, "accept");

        assert_eq!(refused.unwrap_err(), "be.error.actionNotFound");
    }

    /// Given a sponsor offer with the same accept option as a job
    /// When I accept it during a match
    /// Then my club signs the deal.
    #[test]
    fn a_sponsor_offer_can_still_be_accepted_during_a_match() {
        let state = waiting_match_of_a_natural_442();
        let mut offer = crate::commands::messages::tests::choice_message(
            "sponsor_2025-06-15",
            &["accept", "decline"],
        );
        offer.date = "2025-06-15".into();
        offer.i18n_params.insert("sponsor".into(), "Acme".into());
        state.update_game(|game| game.messages.push(offer)).unwrap();

        crate::commands::messages::resolve_message_action_internal(
            &state,
            ofm_core::state::Career::Active,
            "sponsor_2025-06-15",
            "action-sponsor_2025-06-15",
            Some("accept"),
        )
        .expect("sign the sponsor deal");

        state
            .get_game(|game| {
                let deal = game.teams[0].sponsorship.as_ref().unwrap();
                assert_eq!(deal.sponsor_name, "Acme");
            })
            .unwrap();
    }

    // Regression: MCP match_start called start_live_match directly, which
    // never simulated the day's other fixtures; match_finish then advanced
    // the clock, stranding them Scheduled in the past forever.
    #[test]
    fn start_live_match_simulates_other_same_day_fixtures() {
        let state = StateManager::new();
        state.set_game(make_game_with_round());

        super::start_live_match_internal(
            &state,
            ofm_core::state::Career::Active,
            0,
            "spectator",
            false,
            None,
            None,
        )
        .expect("start live match");

        let (user_fixture, other_fixture) = state
            .get_game(|g| {
                let league = g.league.as_ref().unwrap();
                (league.fixtures[0].clone(), league.fixtures[1].clone())
            })
            .unwrap();
        assert_eq!(
            user_fixture.status,
            FixtureStatus::Scheduled,
            "the user's own fixture must not be pre-simulated"
        );
        assert_eq!(
            other_fixture.status,
            FixtureStatus::Completed,
            "the same-day AI fixture must be simulated"
        );
        let first_result = other_fixture
            .result
            .expect("simulated fixture has a result");

        // The modern competitions list must receive the results too.
        let competition_fixture = state
            .get_game(|g| g.competitions[0].fixtures[1].clone())
            .unwrap();
        assert_eq!(competition_fixture.status, FixtureStatus::Completed);

        // Reconstructing a session requires that no live session exists.
        // Completed same-day fixtures must still not be re-simulated.
        state.take_live_match().expect("clear transient session");
        super::start_live_match_internal(
            &state,
            ofm_core::state::Career::Active,
            0,
            "spectator",
            false,
            None,
            None,
        )
        .expect("restore live match");
        let restored_result = state
            .get_game(|g| g.league.as_ref().unwrap().fixtures[1].result.clone())
            .unwrap()
            .expect("result still present");
        assert_eq!(restored_result.home_goals, first_result.home_goals);
        assert_eq!(restored_result.away_goals, first_result.away_goals);
    }

    #[test]
    fn live_match_refuses_mcp_style_replay_after_finish() {
        let state = StateManager::new();
        state.set_game(make_game_with_round());

        // MCP supplies only the raw fixture index, without team IDs.
        super::start_live_match_internal(
            &state,
            ofm_core::state::Career::Active,
            0,
            "instant",
            false,
            None,
            None,
        )
        .expect("first start");
        finish_live_match_internal(&state, ofm_core::state::Career::Active).expect("first finish");
        let before = state.get_game(|game| game.clone()).unwrap();

        let error = super::start_live_match_internal(
            &state,
            ofm_core::state::Career::Active,
            0,
            "instant",
            false,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(error, "be.error.liveMatch.fixtureNotScheduled");
        let after = state.get_game(|game| game.clone()).unwrap();
        assert_eq!(after.clock.now(), before.clock.now());
        assert_eq!(
            serde_json::to_value(&after.competitions[0].standings).unwrap(),
            serde_json::to_value(&before.competitions[0].standings).unwrap()
        );
        assert_eq!(
            serde_json::to_value(&after.competitions[0].fixtures[0].result).unwrap(),
            serde_json::to_value(&before.competitions[0].fixtures[0].result).unwrap()
        );
    }

    #[test]
    fn live_match_refuses_command_start_for_completed_fixture() {
        let state = StateManager::new();
        let mut game = make_game_with_round();
        game.league.as_mut().unwrap().fixtures[0].status = FixtureStatus::Completed;
        game.competitions[0].fixtures[0].status = FixtureStatus::Completed;
        state.set_game(game);

        // Command callers supply stable fixture identity on restore.
        let error = crate::application::live_match::start_live_match_with_identity(
            &state,
            ofm_core::state::Career::Active,
            0,
            "live",
            false,
            Some("league1"),
            Some("fix1"),
        )
        .unwrap_err();
        assert_eq!(error, "be.error.liveMatch.fixtureNotScheduled");
    }

    #[test]
    fn live_match_refuses_start_when_legacy_mirror_is_stale() {
        let state = StateManager::new();
        let mut game = make_game_with_round();
        game.competitions[0].fixtures[0].status = FixtureStatus::Completed;
        // The legacy mirror still says Scheduled. MCP passes no team IDs and
        // must not be allowed to replay a fixture completed in the source of truth.
        state.set_game(game);

        let error = super::start_live_match_internal(
            &state,
            ofm_core::state::Career::Active,
            0,
            "instant",
            false,
            None,
            None,
        )
        .expect_err("completed authoritative fixture must be rejected");
        assert_eq!(error, "be.error.liveMatch.fixtureNotScheduled");
    }

    #[test]
    fn live_match_refuses_fallback_to_another_scheduled_fixture() {
        let state = StateManager::new();
        let mut game = make_game_with_round();
        game.league.as_mut().unwrap().fixtures[0].status = FixtureStatus::Completed;
        game.competitions[0].fixtures[0].status = FixtureStatus::Completed;
        state.set_game(game);

        let error = super::start_live_match_internal(
            &state,
            ofm_core::state::Career::Active,
            1,
            "live",
            false,
            Some("team1"),
            Some("team2"),
        )
        .expect_err("team-identified command must not start another fixture by raw index");
        assert_eq!(error, "be.error.liveMatch.fixtureNotFound");
    }

    #[test]
    fn live_match_refuses_ambiguous_same_team_restore_without_fixture_identity() {
        let state = StateManager::new();
        let mut game = make_game_with_round();
        game.league.as_mut().unwrap().fixtures[0].status = FixtureStatus::Completed;
        game.competitions[0].fixtures[0].status = FixtureStatus::Completed;
        let mut cup = make_knockout_cup("2025-06-15");
        cup.fixtures[0].away_team_id = "team2".to_string();
        game.competitions.push(cup);
        state.set_game(game);

        // The requested domestic fixture is done, but a cup tie between the
        // same clubs is still Scheduled. Team IDs alone cannot restore it.
        let result = super::start_live_match_internal(
            &state,
            ofm_core::state::Career::Active,
            0,
            "live",
            false,
            Some("team1"),
            Some("team2"),
        );
        assert!(
            matches!(result, Err(ref error) if error == "be.error.liveMatch.fixtureNotFound"),
            "ambiguous restore must be rejected"
        );
    }

    #[test]
    fn live_match_restores_exact_cup_fixture_with_same_teams() {
        let state = StateManager::new();
        let mut game = make_game_with_round();
        let mut cup = make_knockout_cup("2025-06-15");
        cup.fixtures[0].away_team_id = "team2".to_string();
        game.competitions.push(cup);
        state.set_game(game);

        crate::application::live_match::start_live_match_with_identity(
            &state,
            ofm_core::state::Career::Active,
            0,
            "live",
            true,
            Some("cup1"),
            Some("cupfix1"),
        )
        .expect("cup fixture selected by stable identity");
        let session = state.take_live_match().expect("active cup session");
        assert_eq!(session.competition_id, "cup1");
        assert_eq!(session.fixture_id, "cupfix1");
    }

    /// Given an older session for next week's cup tie, when it is finished,
    /// then the session is released without a result and today's league match can still start.
    #[test]
    fn finishing_an_old_wrong_day_session_leaves_todays_match_available() {
        use crate::commands::game_json::active_game_json;
        use ofm_core::state::Career;

        let mut game = make_game_with_round();
        let cup = make_knockout_cup("2025-06-22");
        game.competitions.push(cup.clone());
        let domestic = game.league.replace(cup);
        let session =
            live_match_manager::create_live_match(&game, 0, MatchMode::Live, true).unwrap();
        game.league = domestic;
        let state = StateManager::new();
        state.set_game(game);
        state.set_live_match(session);
        let before = active_game_json(&state);

        let error = finish_live_match_internal(&state, Career::Active).unwrap_err();
        assert_eq!(error, "be.error.liveMatch.fixtureNotToday");
        assert_eq!(active_game_json(&state), before);
        assert_eq!(state.get_game(|game| game.day_start.is_none()), Some(true));
        assert!(state.get_stats_state(|_| ()).is_none());
        assert!(state.with_live_match(|_| ()).is_none());
        super::start_live_match_internal(&state, Career::Active, 0, "live", false, None, None)
            .expect("today's league match is still available");
    }

    #[test]
    fn live_match_refuses_finish_when_fixture_id_changes_under_session() {
        let state = StateManager::new();
        let mut game = make_game_with_round();
        let session = live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false)
            .expect("scheduled fixture creates session");
        game.competitions[0].fixtures[0].id = "replacement-fix1".to_string();
        game.league.as_mut().unwrap().fixtures[0].id = "replacement-fix1".to_string();
        state.set_game(game);
        state.set_live_match(session);
        let before = state.get_game(|game| game.clone()).unwrap();

        let error =
            finish_live_match_internal(&state, ofm_core::state::Career::Active).unwrap_err();
        assert_eq!(error, "be.error.liveMatch.fixtureNotFound");
        let after = state.get_game(|game| game.clone()).unwrap();
        assert_eq!(after.clock.now(), before.clock.now());
        assert_eq!(after.competitions[0].fixtures[0].id, "replacement-fix1");
        assert_eq!(
            after.competitions[0].fixtures[0].status,
            FixtureStatus::Scheduled
        );
    }

    #[test]
    fn live_match_refuses_finish_when_fixture_teams_change_under_session() {
        let state = StateManager::new();
        let mut game = make_game_with_round();
        let session = live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false)
            .expect("scheduled fixture creates a session");
        // Keep the same fixture ID and Scheduled status so only the team
        // identity check can reject this swapped authoritative fixture.
        game.competitions[0].fixtures[0].home_team_id = "team3".to_string();
        state.set_game(game);
        state.set_live_match(session);
        let before = state.get_game(|game| game.clone()).unwrap();

        let error =
            finish_live_match_internal(&state, ofm_core::state::Career::Active).unwrap_err();
        assert_eq!(error, "be.error.liveMatch.fixtureNotFound");
        let after = state.get_game(|game| game.clone()).unwrap();
        assert_eq!(after.clock.now(), before.clock.now());
        assert_eq!(after.competitions[0].fixtures[0].home_team_id, "team3");
        assert_eq!(
            after.competitions[0].fixtures[0].status,
            FixtureStatus::Scheduled
        );
        assert!(after.competitions[0].fixtures[0].result.is_none());
    }

    #[test]
    fn live_match_refuses_finish_when_fixture_was_completed_elsewhere() {
        let state = StateManager::new();
        let mut game = make_game_with_round();
        let session = live_match_manager::create_live_match(&game, 0, MatchMode::Instant, false)
            .expect("scheduled fixture creates a session");
        game.league.as_mut().unwrap().fixtures[0].status = FixtureStatus::Completed;
        game.competitions[0].fixtures[0].status = FixtureStatus::Completed;
        state.set_game(game);
        state.set_live_match(session);
        let before = state.get_game(|game| game.clone()).unwrap();

        let error =
            finish_live_match_internal(&state, ofm_core::state::Career::Active).unwrap_err();
        assert_eq!(error, "be.error.liveMatch.fixtureNotScheduled");
        let after = state.get_game(|game| game.clone()).unwrap();
        assert_eq!(after.clock.now(), before.clock.now());
        assert_eq!(
            serde_json::to_value(&after.competitions[0].standings).unwrap(),
            serde_json::to_value(&before.competitions[0].standings).unwrap()
        );
    }

    fn make_knockout_cup(fixture_date: &str) -> League {
        League {
            id: "cup1".to_string(),
            name: "Test Cup".to_string(),
            kind: CompetitionType::Cup,
            season: 1,
            rules: CompetitionRules {
                format: CompetitionFormat::Knockout,
                ..CompetitionRules::default()
            },
            fixtures: vec![Fixture {
                postponement: None,
                id: "cupfix1".to_string(),
                competition_id: "cup1".to_string(),
                matchday: 1,
                date: fixture_date.to_string(),
                home_team_id: "team1".to_string(),
                away_team_id: "team3".to_string(),
                competition: FixtureCompetition::Cup,
                status: FixtureStatus::Scheduled,
                result: None,
            }],
            standings: vec![],
            knockout_rounds: vec![KnockoutRoundState {
                id: "cup1-round-1".to_string(),
                name: "Final".to_string(),
                fixture_ids: vec!["cupfix1".to_string()],
                bye_team_ids: Vec::new(),
                completed: false,
            }],
            ..League::default()
        }
    }

    // Regression: finishing a live CUP match applied the report by raw index
    // into game.league — which sync_legacy_league had reset to the user's
    // domestic league — writing the cup result onto an unrelated league
    // fixture (or panicking on an out-of-range index) while the real cup
    // fixture stayed Scheduled and the bracket stalled.
    /// Given the watched cup tie and a separate league round with no shared clubs, When the
    /// live result is applied, Then each competition keeps its own results, table and digest.
    #[test]
    fn finish_live_match_applies_cup_result_to_the_cup_competition() {
        let state = StateManager::new();
        let mut game = make_game_with_round();
        // Keep the league's same-day digest coverage without asking the cup clubs to play twice.
        for (id, name, prefix) in [
            ("team5", "Fifth FC", "t5"),
            ("team6", "Sixth FC", "t6"),
            ("team7", "Seventh FC", "t7"),
            ("team8", "Eighth FC", "t8"),
        ] {
            game.teams.push(make_team(id, name));
            game.players.extend(make_squad(id, prefix));
            game.competitions[0]
                .standings
                .push(StandingEntry::new(id.to_string()));
        }
        game.competitions[0].participant_ids = game.teams.iter().map(|t| t.id.clone()).collect();
        for (fixture, (home, away)) in game.competitions[0]
            .fixtures
            .iter_mut()
            .zip([("team5", "team6"), ("team7", "team8")])
        {
            fixture.home_team_id = home.into();
            fixture.away_team_id = away.into();
        }
        let mut cup = make_knockout_cup("2025-06-15");
        // A cup round is numbered independently of the league's. Keeping them different is what
        // lets this test tell apart "the digest used the league's round context" from "it used
        // the cup session's" — with both on matchday 1 the two are indistinguishable.
        cup.fixtures[0].matchday = 2;
        cup.participant_ids = vec!["team1".to_string(), "team3".to_string()];
        game.competitions.push(cup.clone());

        // Mimic the GUI match-day flow: the cup is swapped into game.league,
        // the session is created against it…
        game.league = Some(cup);
        let mut session =
            live_match_manager::create_live_match(&game, 0, MatchMode::Instant, true).unwrap();
        session.run_to_completion().unwrap();
        assert_eq!(session.competition_id, "cup1");

        // …then the day-start code restores the legacy mirror to the user's
        // domestic league before finish_live_match runs.
        game.sync_legacy_league();
        assert_eq!(game.league.as_ref().unwrap().id, "league1");

        state.set_game(game);
        state.set_live_match(session);

        let response = finish_live_match_internal(&state, ofm_core::state::Career::Active)
            .expect("finish live match");

        let cup = response
            .game
            .competitions
            .iter()
            .find(|c| c.id == "cup1")
            .expect("cup competition");
        assert_eq!(cup.fixtures[0].status, FixtureStatus::Completed);
        assert!(
            cup.fixtures[0].result.is_some(),
            "cup fixture gets the result"
        );
        assert!(cup.knockout_rounds[0].completed, "cup bracket advances");

        // The separate league round must still play. The cup clubs have no league fixture here,
        // so their table rows also discriminate a cup report leaking into the league.
        let league = response
            .game
            .competitions
            .iter()
            .find(|c| c.id == "league1")
            .expect("league competition");
        assert_eq!(
            league.fixtures[0].status,
            FixtureStatus::Completed,
            "a league fixture due the same day must be played, not stranded"
        );
        assert!(
            league.fixtures[0].result.is_some(),
            "the league fixture gets its own result"
        );
        assert!(
            league.standings.iter().all(|entry| entry.played
                == u32::from(
                    ["team5", "team6", "team7", "team8"].contains(&entry.team_id.as_str())
                )),
            "only the four league-round clubs get one league appearance; the cup clubs get none"
        );

        // The summary is built after the day's sweep, so it describes the round the response is
        // actually carrying. Built before it, this came back `None` on exactly this shape — a cup
        // day with domestic fixtures also due — and the digest read "unavailable".
        let round_summary = response
            .round_summary
            .expect("the domestic round played today is summarised");
        assert!(
            round_summary.is_complete,
            "both of today's league fixtures were played, so the round is complete"
        );
        // Identity, not just presence. The session played a cup tie, and a knockout cup has no
        // table, so taking the cup's round here would compute the league's deltas against an empty
        // baseline. Both league fixtures are in this round, and neither is the cup tie.
        assert_eq!(
            round_summary.completed_results.len(),
            2,
            "the digest covers the league round, not the cup tie the user played"
        );
        assert!(
            round_summary
                .completed_results
                .iter()
                .all(|result| result.home_team_id != "team1" || result.away_team_id != "team3"),
            "the cup tie must not appear in the league round digest"
        );

        // The cup tie the user played comes back as the cup's own summary. The day finishing
        // advances the clock, so a summary dated by the clock after the sweep would be empty:
        // the date has to be read before it.
        assert_eq!(response.game.clock.today().to_iso(), "2025-06-16");
        let [cup_summary] = response.cup_round_summaries.as_slice() else {
            panic!("the user's cup tie is summarised");
        };
        assert_eq!(cup_summary.results.len(), 1);
        assert_eq!(cup_summary.results[0].result.home_team_id, "team1");
    }

    /// A cup tie of my club, level at the end of extra time and then settled on penalties, its
    /// session still open.
    fn a_cup_tie_settled_on_penalties() -> StateManager {
        let state = StateManager::new();
        let mut game = game_with_only_a_cup_tie_for_my_club_today();
        game.league = Some(game.competitions[1].clone());
        let mut session =
            live_match_manager::create_live_match(&game, 0, MatchMode::Instant, true).unwrap();
        session
            .match_state
            .test_set_phase(engine::MatchPhase::ExtraTimeEnd);
        session.run_to_completion().unwrap();
        game.sync_legacy_league();
        state.set_game(game);
        state.set_live_match(session);
        state
    }

    /// Whether the home side, which is my club, won the shootout of the finished cup tie.
    fn my_club_won_the_shootout(game: &Game) -> bool {
        let cup = game
            .competitions
            .iter()
            .find(|competition| competition.id == "cup1")
            .expect("cup competition");
        let tie = cup.fixtures[0].result.as_ref().expect("the tie's result");
        assert_eq!(tie.home_goals, tie.away_goals);
        let (own, other) = tie
            .home_penalties
            .zip(tie.away_penalties)
            .expect("the tie went to penalties");
        own > other
    }

    /// Given a cup tie of my club still level at the end of extra time, and its shootout played
    /// When the match is finished
    /// Then the response says my club won or lost it, as the shootout went, and never that it drew:
    ///      the post-match screen, the digest and the press conference all read this one answer
    #[test]
    fn a_tie_my_club_settled_on_penalties_is_won_or_lost() {
        let state = a_cup_tie_settled_on_penalties();

        let response = finish_live_match_internal(&state, ofm_core::state::Career::Active)
            .expect("finish live match");

        let settled = if my_club_won_the_shootout(&response.game) {
            MatchOutcome::Win
        } else {
            MatchOutcome::Loss
        };
        assert_eq!(response.user_result, Some(settled));
    }

    /// Given the same tie, finished by an agent
    /// When the tool answers
    /// Then the agent is told its club won or lost, as the screens tell a player
    #[cfg(feature = "mcp")]
    #[test]
    fn an_agent_is_told_it_won_or_lost_a_tie_settled_on_penalties() {
        use crate::mcp_server::tools_impl::{live_match::match_finish, testkit::McpTestApp};
        use mcp_results::time::Outcome;

        let app = McpTestApp::new(a_cup_tie_settled_on_penalties());

        let finished = match_finish(app.ctx.clone()).expect("finish the cup tie");

        let settled = if my_club_won_the_shootout(&app.game()) {
            Outcome::Won
        } else {
            Outcome::Lost
        };
        assert_eq!(finished.your_outcome, Some(settled));
    }

    /// Given a league match between two other clubs, watched by a manager without a club
    /// When it is finished
    /// Then the response names no outcome for the manager, rather than one of the two clubs'
    #[test]
    fn a_watched_match_between_two_other_clubs_has_no_result_of_mine() {
        let state = watching_a_league_match_without_a_club();

        let response = finish_live_match_internal(&state, ofm_core::state::Career::Token(2))
            .expect("finish the watched match");

        assert_eq!(response.user_result, None);
    }

    #[test]
    fn finish_live_match_errors_on_out_of_range_fixture_index() {
        // Legacy-shaped save: no competitions, game.league is the only truth.
        let state = StateManager::new();
        let mut game = make_game_with_round();
        game.competitions = Vec::new();
        let mut session =
            live_match_manager::create_live_match(&game, 1, MatchMode::Instant, false).unwrap();
        session.run_to_completion().unwrap();

        // The stored index no longer exists.
        game.league.as_mut().unwrap().fixtures.truncate(1);
        state.set_game(game);
        state.set_live_match(session);

        let result = finish_live_match_internal(&state, ofm_core::state::Career::Active);
        assert!(
            result.is_err(),
            "out-of-range fixture index must error, not panic"
        );
    }

    #[test]
    fn team_talk_reactions_vary_by_player_context() {
        let mut game = make_game_with_round();
        let composed = game
            .players
            .iter_mut()
            .find(|player| player.id == "t1_mid0")
            .unwrap();
        composed.attributes.composure = 90;
        composed.attributes.leadership = 90;
        composed.attributes.aggression = 20;
        composed.morale_core.manager_trust = 80;

        let volatile = game
            .players
            .iter_mut()
            .find(|player| player.id == "t1_fwd0")
            .unwrap();
        volatile.attributes.composure = 20;
        volatile.attributes.leadership = 20;
        volatile.attributes.aggression = 90;
        volatile.morale_core.manager_trust = 25;
        volatile.morale_core.unresolved_issue = Some(PlayerIssue {
            category: PlayerIssueCategory::Morale,
            severity: 70,
        });

        let results = apply_team_talk_internal(
            &mut game,
            TeamTalkTone::parse("aggressive").unwrap(),
            "winning",
            7,
        )
        .unwrap();

        assert!(delta_for(&results, "t1_mid0") > delta_for(&results, "t1_fwd0"));
    }

    #[test]
    fn repeating_same_team_talk_loses_effectiveness() {
        let mut game = make_game_with_round();
        let player = game
            .players
            .iter_mut()
            .find(|player| player.id == "t1_mid0")
            .unwrap();
        player.morale = 50;
        player.morale_core.manager_trust = 70;

        let first = apply_team_talk_internal(
            &mut game,
            TeamTalkTone::parse("motivational").unwrap(),
            "losing",
            13,
        )
        .unwrap();
        let second = apply_team_talk_internal(
            &mut game,
            TeamTalkTone::parse("motivational").unwrap(),
            "losing",
            13,
        )
        .unwrap();

        assert!(delta_for(&second, "t1_mid0") <= delta_for(&first, "t1_mid0"));
    }

    /// Sends a player out on a loan until `end_date`.
    fn send_on_loan(
        game: &mut Game,
        player_id: &str,
        loan_team_id: &str,
        (start_date, end_date): (&str, &str),
    ) {
        let player = game
            .players
            .iter_mut()
            .find(|player| player.id == player_id)
            .expect("the squad has him");
        let parent_team_id = player.team_id.replace(loan_team_id.to_string());
        player.active_loan = Some(domain::player::ActiveLoan {
            parent_team_id: parent_team_id.expect("he has a club"),
            loan_team_id: loan_team_id.to_string(),
            start_date: start_date.to_string(),
            end_date: end_date.to_string(),
            wage_contribution_pct: 100,
            buy_option_fee: None,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
    }

    /// `game` on the day before its match day, then advanced to that day by Continue.
    fn arrived_at_the_match_day(mut game: Game) -> StateManager {
        game.clock.advance_days(-1);
        let state = StateManager::new();
        state.set_game(game);
        state.set_stats_state(Default::default());
        press_continue(&state);
        state
    }

    fn press_continue(state: &StateManager) {
        use crate::application::time_advancement::advance_time_with_mode;
        advance_time_with_mode(state, ofm_core::state::Career::Active, "live").expect("advances");
    }

    fn player_now(state: &StateManager, player_id: &str) -> Player {
        state
            .get_game(|game| game.players.iter().find(|p| p.id == player_id).cloned())
            .flatten()
            .expect("he is in the game")
    }

    /// Given a borrowed and a lent-out player whose loans end on a match day, when Continue reaches
    /// that day, then both are at their own clubs before the match is started, and only the one who
    /// came back is in the squad that kicks off.
    #[test]
    fn loans_ending_on_a_match_day_are_over_before_its_match_is_prepared() {
        let mut game = make_game_with_round();
        send_on_loan(&mut game, "t2_fwd0", "team1", ("2025-01-01", "2025-06-15"));
        send_on_loan(&mut game, "t1_fwd0", "team3", ("2025-01-01", "2025-06-15"));

        let state = arrived_at_the_match_day(game);

        assert_eq!(
            player_now(&state, "t2_fwd0").team_id.as_deref(),
            Some("team2")
        );
        assert_eq!(
            player_now(&state, "t1_fwd0").team_id.as_deref(),
            Some("team1")
        );

        press_continue(&state);
        let snapshot = crate::application::live_match::get_match_snapshot(&state).expect("a match");
        let squad = [snapshot.home_team.players, snapshot.home_bench].concat();
        assert!(squad.iter().any(|player| player.id == "t1_fwd0"));
        assert!(squad.iter().all(|player| player.id != "t2_fwd0"));
    }

    /// Given a loan between two other clubs whose monthly report falls on a match day, when Continue
    /// reaches that day, then the report is made before the match is started, and it still counts
    /// only the football before the day once the match is finished.
    #[test]
    fn a_loan_report_due_on_a_match_day_leaves_out_that_days_football() {
        let mut game = make_game_with_round();
        send_on_loan(&mut game, "t4_gk", "team3", ("2025-05-16", "2026-06-30"));
        // His own club keeps a goalkeeper; the borrower has only him.
        for player in &mut game.players {
            match player.id.as_str() {
                "t4_gk" => player.stats.minutes_played = 500,
                "t3_gk" => player.team_id = Some("team4".to_string()),
                _ => {}
            }
        }
        let reported_minutes = |state: &StateManager| {
            let loan = player_now(state, "t4_gk").active_loan;
            loan.expect("still on loan").development_reported_minutes
        };
        let state = arrived_at_the_match_day(game);
        assert_eq!(reported_minutes(&state), 500);

        press_continue(&state);
        finish_live_match_internal(&state, ofm_core::state::Career::Active).expect("finish");

        let played = player_now(&state, "t4_gk").stats.minutes_played;
        assert!(played > 500, "he played");
        assert_eq!(reported_minutes(&state), 500);
    }
}

#[cfg(test)]
mod live_session_tests {
    use crate::{
        application::{live_match, time_advancement},
        commands::{season, time, util},
    };
    use domain::date::Day;
    use domain::league::{Fixture, FixtureCompetition, FixtureStatus};
    use domain::manager::Manager;
    use domain::player::{Player, PlayerAttributes, Position};
    use domain::team::Team;
    use ofm_core::{clock::GameClock, game::Game, state::StateManager};
    use serde_json::Value;

    const KEY: &str = "be.error.liveMatch.inProgress";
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
            handling: 60,
            reflexes: 60,
            aerial: 60,
        }
    }

    fn make_player(id: &str, name: &str, team_id: &str, position: Position) -> Player {
        let mut player = Player::new(
            id.to_string(),
            name.to_string(),
            name.to_string(),
            "2000-01-01".to_string(),
            "England".to_string(),
            position,
            default_attrs(),
        );
        player.team_id = Some(team_id.to_string());
        player
    }

    fn make_game(roster_size: usize) -> Game {
        let clock = GameClock::at(Day::from_ymd(2025, 6, 15).unwrap().noon());
        let mut manager = Manager::new(
            "mgr1".to_string(),
            "Alex".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team1".to_string());

        let players: Vec<Player> = (1..=roster_size)
            .map(|idx| {
                let position = if idx == 1 {
                    Position::Goalkeeper
                } else if idx <= 5 {
                    Position::Defender
                } else if idx <= 9 {
                    Position::Midfielder
                } else {
                    Position::Forward
                };

                make_player(
                    &format!("p{}", idx),
                    &format!("Player {}", idx),
                    "team1",
                    position,
                )
            })
            .collect();

        let mut team = Team::new(
            "team1".to_string(),
            "Test FC".to_string(),
            "TST".to_string(),
            "England".to_string(),
            "Testville".to_string(),
            "Test Ground".to_string(),
            20_000,
        );
        team.starting_xi_ids = players
            .iter()
            .take(11)
            .map(|player| player.id.clone())
            .collect();

        Game::new(clock, manager, vec![team], players, vec![], vec![])
    }

    fn make_game_with_matchday() -> Game {
        let mut game = make_game(22);
        let today = game.clock.today().to_iso();
        let mut opponent_team = Team::new(
            "team2".to_string(),
            "Rival FC".to_string(),
            "RIV".to_string(),
            "England".to_string(),
            "Rivaltown".to_string(),
            "Rival Ground".to_string(),
            21_000,
        );
        opponent_team.starting_xi_ids = game
            .players
            .iter()
            .skip(11)
            .take(11)
            .map(|p| p.id.clone())
            .collect();
        game.teams.push(opponent_team);

        for player in game.players.iter_mut().skip(11) {
            player.team_id = Some("team2".to_string());
        }

        game.teams[0].starting_xi_ids =
            game.players.iter().take(11).map(|p| p.id.clone()).collect();
        game.league = Some(domain::league::League {
            id: "league-1".to_string(),
            name: "League".to_string(),
            season: 2025,
            fixtures: vec![Fixture {
                postponement: None,
                id: "fixture-1".to_string(),
                competition_id: "league-1".to_string(),
                matchday: 1,
                date: today,
                home_team_id: "team1".to_string(),
                away_team_id: "team2".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Scheduled,
                result: None,
            }],
            standings: vec![
                domain::league::StandingEntry::new("team1".to_string()),
                domain::league::StandingEntry::new("team2".to_string()),
            ],
            transfer_log: vec![],
            transfer_rumours: vec![],
            ..domain::league::League::default()
        });
        game.competitions = game.league.iter().cloned().collect();
        game
    }

    /// Given the user's live match at minute 30, every one of the user's starters worn down to a
    /// condition the AI replaces at once, and five fresh players on the bench,
    /// When the match is finished early (MCP `match_finish`),
    /// Then the rest of it is played with the AI managing the user's side: substitutes come on,
    /// as they would in a delegated match (#1231).
    #[test]
    fn finishing_a_live_match_early_has_the_ai_manage_the_users_side() {
        let state = StateManager::new();
        let mut game = make_game_with_matchday();
        for player in game
            .players
            .iter_mut()
            .filter(|player| player.team_id.as_deref() == Some("team1"))
        {
            player.condition = 30;
        }
        // The fixture's team1 is exactly its eleven: give it a fresh bench to bring on.
        for (n, position) in [
            Position::Goalkeeper,
            Position::Defender,
            Position::Midfielder,
            Position::Midfielder,
            Position::Forward,
        ]
        .into_iter()
        .enumerate()
        {
            game.players.push(make_player(
                &format!("bench{n}"),
                &format!("Bench {n}"),
                "team1",
                position,
            ));
        }
        state.set_game(game);
        live_match::start_live_match_with_identity(
            &state,
            ofm_core::state::Career::Active,
            0,
            "live",
            false,
            None,
            None,
        )
        .unwrap();
        live_match::step_live_match(&state, ofm_core::state::Career::Active, 30).unwrap();

        live_match::finish_live_match(&state, ofm_core::state::Career::Active).unwrap();

        let played = state
            .get_game(|game| {
                game.players
                    .iter()
                    .filter(|player| {
                        player.team_id.as_deref() == Some("team1") && player.stats.appearances > 0
                    })
                    .count()
            })
            .unwrap();
        assert!(
            played > 11,
            "only {played} of the user's players appeared: nobody managed their side after the finish"
        );
    }

    fn state_at_minute_thirty() -> StateManager {
        let state = StateManager::new();
        state.set_game(make_game_with_matchday());
        live_match::start_live_match_with_identity(
            &state,
            ofm_core::state::Career::Active,
            0,
            "spectator",
            false,
            None,
            None,
        )
        .unwrap();
        live_match::step_live_match(&state, ofm_core::state::Career::Active, 30).unwrap();
        let minute = live_match::get_match_snapshot(&state)
            .unwrap()
            .current_minute;
        if minute < 30 {
            live_match::step_live_match(
                &state,
                ofm_core::state::Career::Active,
                u16::from(30 - minute),
            )
            .unwrap();
        }
        assert_eq!(
            live_match::get_match_snapshot(&state)
                .unwrap()
                .current_minute,
            30
        );
        state
    }

    /// Given a live match at minute 30 and a screen holding another career's token
    /// When the screen's step arrives through the command
    /// Then it is refused with the career-changed key and the match is still at minute 30.
    #[test]
    fn the_step_command_for_a_replaced_career_is_refused_and_the_match_stays() {
        use crate::commands::wrapper_testkit::WrapperApp;
        let app = WrapperApp::around(state_at_minute_thirty(), 0);

        let refused = super::step_live_match(app.state(), 10, 5);

        assert_eq!(refused.err(), Some("be.error.careerChanged".to_string()));
        assert_eq!(
            live_match::get_match_snapshot(&app.state())
                .unwrap()
                .current_minute,
            30
        );
    }

    /// Given a live match at minute 30 and a screen holding a token that is not its career's (5)
    /// When the screen's step, command and finish arrive
    /// Then each is refused with the career-changed key, the match is still at minute 30 and
    ///      still there to finish, and the game is untouched; the match's own career then
    ///      finishes it.
    #[test]
    fn live_match_writes_for_a_replaced_career_are_refused_and_leave_the_match_alone() {
        use ofm_core::state::Career;
        let state = state_at_minute_thirty();
        let before = checkpoint(&state);
        let stale = Career::Token(5);
        let key = Some("be.error.careerChanged".to_string());

        assert_eq!(live_match::step_live_match(&state, stale, 10).err(), key);
        assert_eq!(
            live_match::apply_match_command(
                &state,
                stale,
                engine::MatchCommand::ChangeFormation {
                    side: engine::Side::Home,
                    formation: "4-3-3".to_string(),
                }
            )
            .err(),
            key
        );
        assert_eq!(live_match::finish_live_match(&state, stale).err(), key);

        assert_eq!(checkpoint(&state), before);
        assert_eq!(
            live_match::get_match_snapshot(&state)
                .unwrap()
                .current_minute,
            30
        );
        assert!(live_match::finish_live_match(&state, Career::Active).is_ok());
    }

    /// Given a game in career 3 and a screen holding career 5's token
    /// When a team talk and a press conference arrive
    /// Then both are refused with the career-changed key and the game is untouched; the right
    ///      token is not refused for its career.
    #[test]
    fn a_team_talk_and_a_press_conference_for_a_replaced_career_are_refused() {
        use ofm_core::state::Career;
        let state = StateManager::new();
        let mut game = make_game_with_matchday();
        game.career_token = 3;
        state.set_game(game);
        let game_json = crate::commands::game_json::active_game_json;
        let before = game_json(&state);
        let key = Some("be.error.careerChanged".to_string());

        assert_eq!(
            super::apply_team_talk_on(&state, Career::Token(5), "calm").err(),
            key
        );
        assert_eq!(
            super::submit_press_conference_on(&state, Career::Token(5), &[]).err(),
            key
        );

        assert_eq!(game_json(&state), before);
        assert_ne!(
            super::apply_team_talk_on(&state, Career::Token(3), "calm").err(),
            key,
            "the right token reaches the team talk itself"
        );
        assert_ne!(
            super::submit_press_conference_on(&state, Career::Token(3), &[]).err(),
            key,
            "the right token reaches the press conference itself"
        );
    }

    /// Puts an outfielder in the user's goal when nobody is in it, as its manager has to.
    pub(super) fn fill_an_empty_goal(session: &mut ofm_core::live_match_manager::LiveMatchSession) {
        let order = session
            .user_side
            .and_then(|side| session.match_state.order_a_stand_in(side));
        if let Some(order) = order {
            session.apply_command(order).unwrap();
        }
    }

    /// Plays the user's live match on until it is `there`, as a manager who plays on after losing a
    /// player and puts an outfielder in an empty goal.
    fn play_on_until(state: &StateManager, there: impl Fn(&engine::MatchSnapshot) -> bool) {
        loop {
            state.with_live_match(fill_an_empty_goal).unwrap();
            let now = live_match::get_match_snapshot(state).unwrap();
            if there(&now) {
                return;
            }
            assert_ne!(
                now.phase,
                engine::MatchPhase::Finished,
                "the match ended at minute {} before it got there",
                now.current_minute
            );
            live_match::step_live_match(state, ofm_core::state::Career::Active, 1).unwrap();
        }
    }

    /// A live match the user plays, stepped on to half-time.
    fn state_at_half_time() -> StateManager {
        let state = StateManager::new();
        state.set_game(make_game_with_matchday());
        live_match::start_live_match_with_identity(
            &state,
            ofm_core::state::Career::Active,
            0,
            "live",
            false,
            None,
            None,
        )
        .unwrap();
        play_on_until(&state, |now| now.phase == engine::MatchPhase::HalfTime);
        let snapshot = live_match::get_match_snapshot(&state).unwrap();
        assert_eq!(
            format!("{:?}", snapshot.phase),
            "HalfTime",
            "the helper reached the interval"
        );
        state
    }

    fn squad_morale(state: &StateManager) -> Vec<(String, u8)> {
        state
            .get_game(|game| {
                game.players
                    .iter()
                    .map(|player| (player.id.clone(), player.morale))
                    .collect()
            })
            .unwrap()
    }

    /// Given a game with a match scheduled today but not begun
    /// When a team talk is given
    /// Then it is refused as not at a break, and no player's morale moves (#1194: an agent could
    ///      talk on any day with no match at all)
    #[test]
    fn a_team_talk_with_no_match_to_talk_about_is_refused_and_moves_no_morale() {
        let state = StateManager::new();
        state.set_game(make_game_with_matchday());
        let before = squad_morale(&state);

        let result = super::apply_team_talk_on(&state, ofm_core::state::Career::Active, "calm");

        assert_eq!(
            result.err().as_deref(),
            Some("be.error.teamTalk.notAtABreak")
        );
        assert_eq!(squad_morale(&state), before);
    }

    /// A live match the user plays, stepped thirty minutes into the first half.
    fn state_in_the_first_half_as_manager() -> StateManager {
        let state = StateManager::new();
        state.set_game(make_game_with_matchday());
        live_match::start_live_match_with_identity(
            &state,
            ofm_core::state::Career::Active,
            0,
            "live",
            false,
            None,
            None,
        )
        .unwrap();
        play_on_until(&state, |now| now.current_minute >= 30);
        let snapshot = live_match::get_match_snapshot(&state).unwrap();
        assert_eq!(format!("{:?}", snapshot.phase), "FirstHalf");
        assert!(state
            .with_live_match(|session| session.user_side)
            .unwrap()
            .is_some());
        state
    }

    /// Given a live match the user manages, in its first half
    /// When a screen that did not start the match asks which side the user manages
    /// Then it is told the side the user's club is on: the screen then offers the manager's controls.
    #[test]
    fn a_managed_match_answers_the_side_the_user_manages() {
        let state = state_in_the_first_half_as_manager();
        let snapshot = live_match::get_match_snapshot(&state).unwrap();
        let managed_club = state
            .get_game(|game| game.manager.team_id.clone())
            .unwrap()
            .unwrap();
        let the_users_side = if snapshot.home_team.id == managed_club {
            engine::Side::Home
        } else {
            engine::Side::Away
        };

        let answered = live_match::live_match_user_side(&state);

        assert_eq!(answered, Ok(Some(the_users_side)));
    }

    /// Given a live match of the user's own club that the user chose to watch, at minute 30
    /// When a screen that did not start the match asks which side the user manages
    /// Then it is told none: the session refuses every command, so the screen must not offer any.
    #[test]
    fn a_watched_match_answers_that_the_user_manages_no_side() {
        let state = state_at_minute_thirty();

        let answered = live_match::live_match_user_side(&state);

        assert_eq!(answered, Ok(None));
    }

    /// Given a game with no live match in progress
    /// When a screen asks which side the user manages
    /// Then it is refused with the no-live-match key, as the snapshot is.
    #[test]
    fn asking_the_users_side_with_no_match_in_progress_is_refused() {
        let state = StateManager::new();
        state.set_game(make_game_with_matchday());

        let answered = live_match::live_match_user_side(&state);

        assert_eq!(answered, Err("be.error.noActiveLiveMatch".to_string()));
    }

    /// The two clubs of the live match in progress, home then away, as a screen reads them from
    /// its snapshot.
    fn clubs_of_the_match_in_progress(state: &StateManager) -> (String, String) {
        let snapshot = live_match::get_match_snapshot(state).unwrap();
        (snapshot.home_team.id, snapshot.away_team.id)
    }

    /// Given a live match at minute 30
    /// When a screen asks to finish the match between the two clubs it saw, which are this
    ///      match's
    /// Then the match is finished and none is left in progress.
    #[test]
    fn a_finish_for_the_match_the_screen_saw_finishes_it() {
        let state = state_at_minute_thirty();
        let (home, away) = clubs_of_the_match_in_progress(&state);

        let finished = live_match::finish_observed_live_match(
            &state,
            ofm_core::state::Career::Active,
            Some(live_match::ObservedMatch {
                home_team_id: &home,
                away_team_id: &away,
            }),
        );

        assert!(finished.is_ok(), "refused: {:?}", finished.err());
        assert_eq!(
            live_match::get_match_snapshot(&state).err(),
            Some("be.error.noActiveLiveMatch".to_string())
        );
    }

    /// Given a live match at minute 30, and a screen that saw a match between two other clubs
    ///       (the one it saw was finished and this one started in its place)
    /// When that screen asks to finish the match it saw
    /// Then it is refused with the no-live-match key, and the match in progress is still at
    ///      minute 30 with the game untouched: a finish never ends a match its screen did not see.
    #[test]
    fn a_finish_for_another_match_is_refused_and_leaves_the_one_in_progress_alone() {
        let state = state_at_minute_thirty();
        let before = checkpoint(&state);

        let refused = live_match::finish_observed_live_match(
            &state,
            ofm_core::state::Career::Active,
            Some(live_match::ObservedMatch {
                home_team_id: "another-home",
                away_team_id: "another-away",
            }),
        );

        assert_eq!(
            refused.err(),
            Some("be.error.noActiveLiveMatch".to_string())
        );
        assert_eq!(checkpoint(&state), before);
    }

    /// Given a live match at minute 30, and a screen that names its two clubs the wrong way
    ///       round: the return fixture, not this one
    /// When that screen asks to finish the match it saw
    /// Then it is refused and the match in progress is left alone: home and away each count.
    #[test]
    fn a_finish_for_the_return_fixture_is_refused() {
        let state = state_at_minute_thirty();
        let (home, away) = clubs_of_the_match_in_progress(&state);
        let before = checkpoint(&state);

        let refused = live_match::finish_observed_live_match(
            &state,
            ofm_core::state::Career::Active,
            Some(live_match::ObservedMatch {
                home_team_id: &away,
                away_team_id: &home,
            }),
        );

        assert_eq!(
            refused.err(),
            Some("be.error.noActiveLiveMatch".to_string())
        );
        assert_eq!(checkpoint(&state), before);
    }

    /// Given a live match at minute 30
    /// When the screen's own command asks to finish a match between two other clubs, and then
    ///      the match between this one's clubs
    /// Then the first is refused as the shared service refuses it and the match stays; the second
    ///      finishes it.
    #[test]
    fn the_finish_command_names_the_match_as_the_service_does() {
        use crate::commands::wrapper_testkit::WrapperApp;
        let app = WrapperApp::around(state_at_minute_thirty(), 0);
        let (home, away) = clubs_of_the_match_in_progress(&app.state());

        let refused = super::finish_live_match(
            app.state(),
            0,
            Some("another-home".to_string()),
            Some("another-away".to_string()),
        );
        assert_eq!(
            refused.err(),
            Some("be.error.noActiveLiveMatch".to_string())
        );
        assert_eq!(
            live_match::get_match_snapshot(&app.state())
                .unwrap()
                .current_minute,
            30
        );

        let finished = super::finish_live_match(app.state(), 0, Some(home), Some(away));
        assert!(finished.is_ok(), "refused: {:?}", finished.err());
    }

    /// Given a live match at minute 30
    /// When the screen's own command asks to finish with no clubs named
    /// Then whichever match is in progress is finished, and none is left: a caller that names
    ///      no match gets the unchecked finish, as the MCP tool does.
    #[test]
    fn a_finish_that_names_no_clubs_finishes_the_match_in_progress() {
        use crate::commands::wrapper_testkit::WrapperApp;
        let app = WrapperApp::around(state_at_minute_thirty(), 0);

        let finished = super::finish_live_match(app.state(), 0, None, None);

        assert!(finished.is_ok(), "refused: {:?}", finished.err());
        assert_eq!(
            live_match::get_match_snapshot(&app.state()).err(),
            Some("be.error.noActiveLiveMatch".to_string())
        );
    }

    /// Given a live match at minute 30, twice over
    /// When the screen's own command asks to finish naming only a home club, and then only an
    ///      away club, neither of them a club of the match in progress
    /// Then each finishes the match in progress: a finish is checked only when both clubs are
    ///      named, and a half-named one is the unchecked finish, whatever the one name is.
    #[test]
    fn a_finish_that_names_only_one_club_is_not_checked() {
        use crate::commands::wrapper_testkit::WrapperApp;
        let home_only = WrapperApp::around(state_at_minute_thirty(), 0);
        let away_only = WrapperApp::around(state_at_minute_thirty(), 0);

        let named_home =
            super::finish_live_match(home_only.state(), 0, Some("another-home".to_string()), None);
        let named_away =
            super::finish_live_match(away_only.state(), 0, None, Some("another-away".to_string()));

        assert!(named_home.is_ok(), "refused: {:?}", named_home.err());
        assert!(named_away.is_ok(), "refused: {:?}", named_away.err());
        for app in [&home_only, &away_only] {
            assert_eq!(
                live_match::get_match_snapshot(&app.state()).err(),
                Some("be.error.noActiveLiveMatch".to_string())
            );
        }
    }

    /// Given a live match the user manages, and then one the user only watches
    /// When the screen's own command asks which side the user manages
    /// Then it answers what the shared service answers for each: a side, and none.
    #[test]
    fn the_users_side_command_answers_as_the_service_does() {
        use crate::commands::wrapper_testkit::WrapperApp;
        let managed = WrapperApp::around(state_in_the_first_half_as_manager(), 0);
        let watched = WrapperApp::around(state_at_minute_thirty(), 0);

        let side_of_managed = super::get_live_match_user_side(managed.state());
        let side_of_watched = super::get_live_match_user_side(watched.state());

        assert_eq!(
            side_of_managed,
            live_match::live_match_user_side(&managed.state())
        );
        assert!(matches!(side_of_managed, Ok(Some(_))));
        assert_eq!(side_of_watched, Ok(None));
    }

    /// Given a live match the user manages, in its first half
    /// When a team talk is given
    /// Then it is refused as not at a break (the phase decides, not who is watching) and no morale
    ///      moves: the screen offers none until half-time
    #[test]
    fn a_team_talk_mid_half_is_refused_and_moves_no_morale() {
        let state = state_in_the_first_half_as_manager();
        let before = squad_morale(&state);

        let result = super::apply_team_talk_on(&state, ofm_core::state::Career::Active, "calm");

        assert_eq!(
            result.err().as_deref(),
            Some("be.error.teamTalk.notAtABreak")
        );
        assert_eq!(squad_morale(&state), before);
    }

    /// Given a match the user is only watching, at minute thirty
    /// When a team talk is given
    /// Then it is refused: there is no side to talk to, and no morale moves
    #[test]
    fn a_team_talk_while_spectating_is_refused_and_moves_no_morale() {
        let state = state_at_minute_thirty();
        let before = squad_morale(&state);

        let result = super::apply_team_talk_on(&state, ofm_core::state::Career::Active, "calm");

        assert_eq!(
            result.err().as_deref(),
            Some("be.error.teamTalk.notAtABreak")
        );
        assert_eq!(squad_morale(&state), before);
    }

    /// Given half-time, when the tone is unknown, then the squad and the chance to talk are untouched.
    #[test]
    fn an_unknown_tone_does_not_spend_the_half_time_talk() {
        let state = state_at_half_time();
        let career = ofm_core::state::Career::Active;
        let before = squad_morale(&state);
        let revision = state.get_game(|game| game.revision);
        for tone in ["motivatinal", "Calm", ""] {
            let result = super::apply_team_talk_on(&state, career, tone);
            assert_eq!(
                result.err().as_deref(),
                Some("be.error.teamTalk.unknownTone")
            );
            assert_eq!(state.get_game(|game| game.revision), revision);
            assert_eq!(squad_morale(&state), before);
        }
        assert!(super::apply_team_talk_on(&state, career, "calm").is_ok());
    }

    /// Given a match at half-time and every player's morale at 50, clear of both ends of the scale
    /// When a talk is given through the shared seam
    /// Then the reactions are listed and each is the morale the game now holds, and some moved
    #[test]
    fn an_accepted_team_talk_moves_morale_and_reports_what_it_moved() {
        let state = state_at_half_time();
        state
            .update_game(|game| {
                game.players
                    .iter_mut()
                    .for_each(|player| player.morale = 50)
            })
            .unwrap();
        let before = squad_morale(&state);

        let expected_context = context_for_the_score(&state);
        let talk =
            super::apply_team_talk_on(&state, ofm_core::state::Career::Active, "motivational")
                .unwrap();

        let after = squad_morale(&state);
        assert!(!talk.changes.is_empty(), "no reactions were reported");
        assert_ne!(after, before, "no player's morale moved");
        for change in &talk.changes {
            let id = change["player_id"].as_str().unwrap();
            let now = after.iter().find(|(player, _)| player == id).unwrap().1;
            assert_eq!(change["new_morale"].as_u64(), Some(u64::from(now)));
        }
        // Each squad member remembers the talk under the context the score gave, so a wrong
        // context argument would be remembered as another talk.
        let remembered: Vec<String> = state
            .get_game(|game| {
                game.players
                    .iter()
                    .filter(|player| player.team_id.as_deref() == Some("team1"))
                    .filter_map(|player| player.morale_core.recent_treatment.clone())
                    .map(|memory| memory.action_key)
                    .collect()
            })
            .unwrap();
        assert!(!remembered.is_empty(), "no squad member remembers the talk");
        assert!(
            remembered
                .iter()
                .all(|key| *key == format!("team_talk:motivational:{expected_context}")),
            "{remembered:?} does not match the context {expected_context}"
        );
    }

    /// Given the moment read for one career, and another career installed before the talk is
    ///       given (the screen can start a new game between the two)
    /// When the talk is given at the moment read
    /// Then it is refused as a changed career, and the new career's morale does not move
    #[test]
    fn a_career_swapped_in_before_the_talk_is_given_is_refused() {
        let state = state_at_half_time();
        let (moment, career) =
            super::team_talk_moment_of(&state, ofm_core::state::Career::Active).unwrap();
        let mut other = make_game_with_matchday();
        other.career_token = 9;
        state.set_game(other);
        let before = squad_morale(&state);

        let result = super::give_team_talk_at(&state, career, &moment, "motivational");

        assert_eq!(result.err().as_deref(), Some("be.error.careerChanged"));
        assert_eq!(squad_morale(&state), before);
    }

    /// Given a match at half-time
    /// When the manager gives a talk, then another with a different tone (as an agent could, to
    ///      get round the damping a repeated talk gets)
    /// Then the first is applied and the second refused as already given, with every player's
    ///      morale as the first left it
    #[test]
    fn a_second_team_talk_in_the_same_half_time_is_refused() {
        let state = state_at_half_time();
        let career = ofm_core::state::Career::Active;

        let first = super::apply_team_talk_on(&state, career, "motivational");
        let after_first = squad_morale(&state);
        let second = super::apply_team_talk_on(&state, career, "aggressive");

        assert!(first.is_ok(), "{:?}", first.err());
        assert_eq!(
            second.err().as_deref(),
            Some("be.error.teamTalk.alreadyGiven")
        );
        assert_eq!(squad_morale(&state), after_first);
    }

    /// How the half-time score stands for the user's side, worked out here and not by the code
    /// under test.
    fn context_for_the_score(state: &StateManager) -> &'static str {
        let snapshot = live_match::get_match_snapshot(state).unwrap();
        let side = state
            .with_live_match(|session| session.user_side)
            .unwrap()
            .unwrap();
        let (mine, theirs) = if side == engine::Side::Home {
            (snapshot.home_score, snapshot.away_score)
        } else {
            (snapshot.away_score, snapshot.home_score)
        };
        match mine.cmp(&theirs) {
            std::cmp::Ordering::Greater => "winning",
            std::cmp::Ordering::Less => "losing",
            std::cmp::Ordering::Equal => "drawing",
        }
    }

    /// Given a match at half-time, with whatever score it has
    /// When a team talk is given
    /// Then its context is the user's side's view of that score: the caller no longer chooses it
    #[test]
    fn the_team_talk_context_comes_from_the_score() {
        let state = state_at_half_time();
        let expected = context_for_the_score(&state);

        let talk =
            super::apply_team_talk_on(&state, ofm_core::state::Career::Active, "calm").unwrap();

        assert_eq!(talk.context, expected);
    }

    /// Given a match whose half-time talk was given, and which is then finished (the screen's
    ///       post-match tab comes after the match is cleared)
    /// When a post-match talk is given, then another
    /// Then the first is allowed (a different moment from half-time) and the second refused
    #[test]
    fn the_post_match_team_talk_is_allowed_once_after_the_half_time_one() {
        let state = state_at_half_time();
        let career = ofm_core::state::Career::Active;
        super::apply_team_talk_on(&state, career, "calm").unwrap();
        live_match::step_live_match(&state, career, 120).unwrap();
        live_match::finish_live_match(&state, career).unwrap();

        let post_match = super::apply_team_talk_on(&state, career, "praise");
        let again = super::apply_team_talk_on(&state, career, "praise");

        assert!(post_match.is_ok(), "{:?}", post_match.err());
        assert_eq!(
            again.err().as_deref(),
            Some("be.error.teamTalk.alreadyGiven")
        );
    }

    /// Given a game in career 3 with no match under way and a screen holding career 5's token
    /// When the screen asks to start a match
    /// Then it is refused with the career-changed key and no match begins.
    #[test]
    fn starting_a_match_for_a_replaced_career_is_refused() {
        use ofm_core::state::Career;
        let state = StateManager::new();
        let mut game = make_game_with_matchday();
        game.career_token = 3;
        state.set_game(game);

        let result = live_match::start_live_match_with_identity(
            &state,
            Career::Token(5),
            0,
            "spectator",
            false,
            None,
            None,
        );

        assert_eq!(result.err(), Some("be.error.careerChanged".to_string()));
        assert!(state.take_live_match().is_none());
    }

    fn checkpoint(state: &StateManager) -> Value {
        serde_json::json!({
            "game": state.get_game(crate::commands::game_json::game_json),
            "stats": state.get_stats_state(|stats| serde_json::to_value(stats).unwrap()),
            "snapshot": live_match::get_match_snapshot(state).unwrap(),
            "identity": state.with_live_match(|session| (session.competition_id.clone(), session.fixture_id.clone(), session.fixture_index)),
            "save_id": state.get_save_id(),
        })
    }

    macro_rules! refused_advance {
        ($name:ident, $operation:expr) => {
            /// Given a live session at minute 30, when this date route is requested,
            /// then the live-match key is returned and game, stats and session are unchanged.
            #[test]
            fn $name() {
                let state = state_at_minute_thirty();
                let before = checkpoint(&state);
                assert_eq!(($operation)(&state).err().as_deref(), Some(KEY));
                assert_eq!(checkpoint(&state), before);
            }
        };
    }
    refused_advance!(plain_advancing_during_a_live_match_is_refused, |s| {
        time::advance_time_internal(s, ofm_core::state::Career::Active)
    });
    refused_advance!(mode_advancing_during_a_live_match_is_refused, |s| {
        time_advancement::advance_time_with_mode(s, ofm_core::state::Career::Active, "delegate")
    });
    refused_advance!(live_mode_advancing_during_a_live_match_is_refused, |s| {
        time_advancement::advance_time_with_mode(s, ofm_core::state::Career::Active, "live")
    });
    refused_advance!(skipping_during_a_live_match_is_refused, |s| {
        time::skip_to_match_day_internal(s, ofm_core::state::Career::Active)
    });
    refused_advance!(one_day_advancing_during_a_live_match_is_refused, |s| {
        time::advance_one_day_internal(s, ofm_core::state::Career::Active)
    });
    refused_advance!(event_advancing_during_a_live_match_is_refused, |s| {
        time::advance_to_next_event_internal(s, ofm_core::state::Career::Active)
    });
    refused_advance!(season_advancing_during_a_live_match_is_refused, |s| {
        season::advance_to_next_season_internal(s, ofm_core::state::Career::Active)
    });

    /// Given a live session, when another match is started, then the first session is unchanged.
    #[test]
    fn starting_a_second_match_is_refused() {
        let state = state_at_minute_thirty();
        let before = checkpoint(&state);
        assert_eq!(
            live_match::start_live_match_with_identity(
                &state,
                ofm_core::state::Career::Active,
                0,
                "live",
                false,
                None,
                None
            )
            .err()
            .as_deref(),
            Some(KEY)
        );
        assert_eq!(checkpoint(&state), before);
    }

    fn save_directory() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("ofm-live-save-")
            .tempdir()
            .unwrap()
    }

    fn file_bytes(
        path: &std::path::Path,
    ) -> std::collections::BTreeMap<std::path::PathBuf, Vec<u8>> {
        let mut files = std::collections::BTreeMap::new();
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files.extend(file_bytes(&path));
            } else {
                files.insert(path.clone(), std::fs::read(path).unwrap());
            }
        }
        files
    }

    /// Given a live session at minute 30, when save is requested, then no file changes and the session continues.
    #[test]
    fn saving_during_a_live_match_is_refused() {
        let state = state_at_minute_thirty();
        let directory = save_directory();
        let path = directory.path();
        let mut saves = db::save_manager::SaveManager::init(path).unwrap();
        let id = saves
            .create_save(&state.get_game(Clone::clone).unwrap(), "Live refusal")
            .unwrap();
        state.set_save_id(id);
        state.update_game(|game| game.teams[0].finance += 1234);
        let before = checkpoint(&state);
        let files = file_bytes(path);
        let result = util::persist_active_game(&state, &mut saves, ofm_core::state::Career::Active);
        assert_eq!(result.err().as_deref(), Some(KEY));
        assert_eq!(file_bytes(path), files);
        assert_eq!(checkpoint(&state), before);
        assert!(live_match::step_live_match(&state, ofm_core::state::Career::Active, 1).is_ok());
        drop(saves);
    }

    /// Given a session completed through finish, when saving, then the persisted fixture holds the full result.
    #[test]
    fn saving_after_the_match_finishes_works() {
        let state = state_at_minute_thirty();
        let directory = save_directory();
        let path = directory.path();
        let mut saves = db::save_manager::SaveManager::init(path).unwrap();
        let id = saves
            .create_save(&state.get_game(Clone::clone).unwrap(), "Finished match")
            .unwrap();
        state.set_save_id(id.clone());
        live_match::finish_live_match(&state, ofm_core::state::Career::Active).unwrap();
        let expected = state
            .get_game(|game| {
                serde_json::to_value(&game.league.as_ref().unwrap().fixtures[0]).unwrap()
            })
            .unwrap();
        util::persist_active_game(&state, &mut saves, ofm_core::state::Career::Active).unwrap();
        let game = saves.load_game(&id).unwrap();
        let fixture = &game.league.unwrap().fixtures[0];
        assert_eq!(fixture.status, FixtureStatus::Completed);
        assert_eq!(serde_json::to_value(fixture).unwrap(), expected);
        assert!(
            fixture
                .result
                .as_ref()
                .unwrap()
                .report
                .as_ref()
                .unwrap()
                .total_minutes
                >= 90
        );
        assert!(state.with_live_match(|_| ()).is_none());
        drop(saves);
    }

    /// Given a match started in career A, when a saved career B replaces A and is saved,
    /// then saving succeeds and A's session cannot finish or alter B's fixtures.
    #[test]
    fn loading_another_career_during_a_match_allows_saving() {
        let state = state_at_minute_thirty();
        let old_stats = domain::stats::StatsState::from_records(
            vec![],
            vec![domain::stats::TeamMatchStatsRecord {
                fixture_id: "previous-a".to_string(),
                season: 2025,
                matchday: 0,
                date: "2025-06-14".to_string(),
                competition: FixtureCompetition::League,
                team_id: "team1".to_string(),
                opponent_team_id: "team2".to_string(),
                home_team_id: "team1".to_string(),
                away_team_id: "team2".to_string(),
                goals_for: 1,
                goals_against: 0,
                possession_pct: 55,
                shots: 8,
                shots_on_target: 4,
                passes_completed: 300,
                passes_attempted: 350,
                tackles_won: 9,
                interceptions: 5,
                fouls_committed: 3,
                yellow_cards: 1,
                red_cards: 0,
            }],
        );
        let mut team = old_stats.team_matches().next().unwrap().into_owned();
        team.fixture_id = "previous-b".to_string();
        team.goals_for = 4;
        let other_stats = domain::stats::StatsState::from_records(vec![], vec![team]);
        state.set_stats_state(old_stats);
        let directory = save_directory();
        let path = directory.path();
        let mut saves = db::save_manager::SaveManager::init(path).unwrap();
        let mut other = make_game_with_matchday();
        other.manager.id = "career-b".to_string();
        other.manager_id = other.manager.id.clone();
        let id = saves
            .create_save_with_stats(&other, &other_stats, "Career B")
            .unwrap();
        let loaded = saves.load_game(&id).unwrap();
        crate::application::career::install_career(
            &state,
            loaded,
            saves.load_stats_state(&id).unwrap(),
            Some(id.clone()),
        );
        state.update_game(|game| game.teams[0].finance += 1234);
        util::persist_active_game(&state, &mut saves, ofm_core::state::Career::Active).unwrap();
        let expected = crate::commands::game_json::active_game_json(&state);
        assert_eq!(
            live_match::finish_live_match(&state, ofm_core::state::Career::Active)
                .err()
                .as_deref(),
            Some("be.error.noActiveLiveMatch")
        );
        assert_eq!(
            crate::commands::game_json::active_game_json(&state),
            expected
        );
        drop(saves);
        let mut reader = db::save_manager::SaveManager::init(path).unwrap();
        let restored = reader.load_game(&id).unwrap();
        assert_eq!(
            reader
                .load_stats_state(&id)
                .unwrap()
                .team_matches()
                .collect::<Vec<_>>(),
            other_stats.team_matches().collect::<Vec<_>>()
        );
        assert_eq!(restored.manager.id, "career-b");
        assert_eq!(restored.teams[0].finance, other.teams[0].finance + 1234);
        assert_eq!(
            restored.league.unwrap().fixtures[0].status,
            FixtureStatus::Scheduled
        );
        drop(reader);
    }

    /// Given a live match and an old save identity, when a new unsaved career is installed,
    /// then both the old session and save identity are discarded.
    #[test]
    fn creating_an_unsaved_career_discards_the_previous_session() {
        let state = state_at_minute_thirty();
        state.set_save_id("previous-save".to_string());
        crate::application::career::install_career(
            &state,
            make_game_with_matchday(),
            Default::default(),
            None,
        );
        assert!(state.with_live_match(|_| ()).is_none());
        assert!(state.get_save_id().is_none());
        assert_eq!(
            live_match::finish_live_match(&state, ofm_core::state::Career::Active)
                .err()
                .as_deref(),
            Some("be.error.noActiveLiveMatch")
        );
    }

    /// Given an in-flight lifecycle operation, when another caller replaces the career,
    /// then replacement queues until the operation releases the shared lock.
    #[test]
    fn career_replacement_waits_for_an_in_flight_operation() {
        let state = std::sync::Arc::new(state_at_minute_thirty());
        let operation = crate::application::live_session::operation();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let other = state.clone();
        let handle = std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            crate::application::career::install_career(
                &other,
                make_game_with_matchday(),
                Default::default(),
                None,
            );
            done_tx.send(()).unwrap();
        });
        started_rx.recv().unwrap();
        let queued = matches!(
            done_rx.recv_timeout(std::time::Duration::from_secs(1)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        );
        drop(operation);
        handle.join().unwrap();
        assert!(
            queued,
            "career replacement must wait for the current start/finish/save/advance operation"
        );
    }
    /// Given a career install in progress (it holds the lifecycle lock, and has replaced the game
    ///       by the time it lets go)
    /// When a team talk is asked for at the old career's half-time meanwhile
    /// Then the talk is seen reaching the lock and does not return while it is held, and once the
    ///      install lands it reads the new career, so it can neither give the old career's moment
    ///      nor move any morale: the moment, its claim and the morale write are one step under the
    ///      lock, not interleaved with a replacement
    #[test]
    fn a_team_talk_waits_for_a_career_install_in_progress() {
        let state = std::sync::Arc::new(state_at_half_time());
        let install = crate::application::live_session::operation();
        let (attempt_tx, attempt_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let asker = state.clone();
        let handle = std::thread::spawn(move || {
            crate::application::live_session::GATE_ATTEMPT
                .with(|hook| *hook.borrow_mut() = Some(attempt_tx));
            let result =
                super::apply_team_talk_on(&asker, ofm_core::state::Career::Active, "motivational");
            done_tx.send(result.map(|_| ())).unwrap();
        });
        let reached_the_lock = attempt_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .is_ok();
        let returned_while_held = done_rx
            .recv_timeout(std::time::Duration::from_millis(300))
            .is_ok();
        // The install lands: the live match goes, the new career is set.
        drop(state.take_live_match());
        let mut other = make_game_with_matchday();
        other.career_token = 9;
        state.set_game(other);
        let new_career_morale = squad_morale(&state);
        drop(install);
        let result = done_rx.recv_timeout(std::time::Duration::from_secs(5));
        handle.join().unwrap();

        assert!(reached_the_lock, "the talk never took the lifecycle lock");
        assert!(
            !returned_while_held,
            "the talk returned while an install held the lock"
        );
        assert_eq!(
            result.unwrap().err().as_deref(),
            Some("be.error.teamTalk.notAtABreak")
        );
        assert_eq!(squad_morale(&state), new_career_morale);
    }

    /// A step out of the interval `interval` is asked for while the lifecycle lock is held, as it is
    /// by a team talk in flight (which reads the moment, writes the morale and hands it to the match
    /// under that lock): the step is seen reaching the lock, does not return while it is held, leaves
    /// the match in the interval, and once the lock is let go starts the next half (#1213).
    fn assert_a_step_out_of_an_interval_waits_for_the_lock(interval: engine::MatchPhase) {
        let state = std::sync::Arc::new(state_at_half_time());
        if interval != engine::MatchPhase::HalfTime {
            state
                .with_live_match(|session| session.match_state.test_set_phase(interval))
                .unwrap();
        }
        let talk = crate::application::live_session::operation();
        let (attempt_tx, attempt_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let stepper = state.clone();
        let handle = std::thread::spawn(move || {
            crate::application::live_session::GATE_ATTEMPT
                .with(|hook| *hook.borrow_mut() = Some(attempt_tx));
            let result = live_match::step_live_match(&stepper, ofm_core::state::Career::Active, 1);
            done_tx.send(result.map(|_| ())).unwrap();
        });
        let reached_the_lock = attempt_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .is_ok();
        let returned_while_held = done_rx
            .recv_timeout(std::time::Duration::from_millis(300))
            .is_ok();
        let phase_while_held = state
            .with_live_match(|session| session.match_state.phase())
            .unwrap();
        drop(talk);
        let result = done_rx.recv_timeout(std::time::Duration::from_secs(5));
        handle.join().unwrap();
        let phase_after = state
            .with_live_match(|session| session.match_state.phase())
            .unwrap();

        assert!(reached_the_lock, "the step never took the lifecycle lock");
        assert!(
            !returned_while_held,
            "the step returned while a talk held the lock"
        );
        assert_eq!(phase_while_held, interval);
        assert!(result.unwrap().is_ok());
        assert_ne!(phase_after, interval, "the step ran after the lock");
    }

    /// Given a match at half-time and the lifecycle lock held (a team talk in flight)
    /// When a step that would start the second half is asked for meanwhile
    /// Then it waits for the lock and the match stays at half-time until it is let go
    #[test]
    fn a_step_out_of_half_time_waits_for_a_team_talk_in_flight() {
        assert_a_step_out_of_an_interval_waits_for_the_lock(engine::MatchPhase::HalfTime);
    }

    /// Given a match at the extra-time interval and the lifecycle lock held (a team talk in flight)
    /// When a step that would start the second half of extra time is asked for meanwhile
    /// Then it waits for the lock and the match stays at the interval until it is let go
    #[test]
    fn a_step_out_of_the_extra_time_interval_waits_for_a_team_talk_in_flight() {
        assert_a_step_out_of_an_interval_waits_for_the_lock(engine::MatchPhase::ExtraTimeHalfTime);
    }

    /// Given an idle saved career with changed finances, when returning to the menu,
    /// then the changes reach a fresh save reader before the active state is cleared.
    #[test]
    fn exiting_saves_before_clearing_the_career() {
        let state = StateManager::new();
        let game = make_game_with_matchday();
        let expected = game.teams[0].finance + 4321;
        let directory = save_directory();
        let path = directory.path();
        let mut saves = db::save_manager::SaveManager::init(path).unwrap();
        let id = saves.create_save(&game, "Exit career").unwrap();
        state.set_game(game);
        state.set_stats_state(Default::default());
        state.set_save_id(id.clone());
        state.update_game(|game| game.teams[0].finance = expected);
        assert!(crate::application::saving::exit_to_menu(&state, &mut saves).unwrap());
        assert!(state.get_game(|_| ()).is_none());
        assert!(state.get_stats_state(|_| ()).is_none());
        assert!(state.get_save_id().is_none());
        drop(saves);
        let mut reader = db::save_manager::SaveManager::init(path).unwrap();
        assert_eq!(reader.load_game(&id).unwrap().teams[0].finance, expected);
        drop(reader);
    }

    /// Given a career whose save cannot be written, when returning to the menu,
    /// then the error leaves the career and its save identity intact.
    #[test]
    fn a_failed_exit_keeps_the_career() {
        let state = StateManager::new();
        state.set_game(make_game_with_matchday());
        state.set_save_id("missing-save".to_string());
        let expected = crate::commands::game_json::active_game_json(&state);
        let directory = save_directory();
        let path = directory.path();
        let mut saves = db::save_manager::SaveManager::init(path).unwrap();
        assert!(crate::application::saving::exit_to_menu(&state, &mut saves).is_err());
        assert_eq!(
            crate::commands::game_json::active_game_json(&state),
            expected
        );
        assert_eq!(state.get_save_id().as_deref(), Some("missing-save"));
        drop(saves);
    }

    /// Given an unsaved live career, when returning to the menu,
    /// then the same live-session gate refuses and retains the career and session.
    #[test]
    fn exiting_an_unsaved_live_career_is_refused() {
        let state = state_at_minute_thirty();
        let before = checkpoint(&state);
        let directory = save_directory();
        let path = directory.path();
        let mut saves = db::save_manager::SaveManager::init(path).unwrap();
        assert_eq!(
            crate::application::saving::exit_to_menu(&state, &mut saves)
                .err()
                .as_deref(),
            Some("be.error.liveMatch.inProgress")
        );
        assert_eq!(checkpoint(&state), before);
        drop(saves);
    }

    /// Given an exit blocked while clearing stats, when a match starts concurrently,
    /// then start queues until the entire exit has cleared the career.
    #[test]
    fn exiting_holds_the_operation_until_the_career_is_cleared() {
        let state = std::sync::Arc::new(StateManager::new());
        state.set_game(make_game_with_matchday());
        state.set_stats_state(Default::default());
        let (locked_tx, locked_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let stats_state = state.clone();
        let stats_lock = std::thread::spawn(move || {
            stats_state.get_stats_state(|_| {
                locked_tx.send(()).unwrap();
                release_rx.recv().unwrap();
            });
        });
        locked_rx.recv().unwrap();
        let exit_state = state.clone();
        let exit = std::thread::spawn(move || {
            let directory = save_directory();
            let path = directory.path();
            let mut saves = db::save_manager::SaveManager::init(path).unwrap();
            let result = crate::application::saving::exit_to_menu(&exit_state, &mut saves);
            drop(saves);
            result
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while state.get_game(|_| ()).is_some() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let clearing = state.get_game(|_| ()).is_none();
        let start_state = state.clone();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let start = std::thread::spawn(move || {
            started_tx.send(()).unwrap();
            let result = live_match::start_live_match_with_identity(
                &start_state,
                ofm_core::state::Career::Active,
                0,
                "spectator",
                false,
                None,
                None,
            );
            done_tx.send(()).unwrap();
            result
        });
        started_rx.recv().unwrap();
        let queued = matches!(
            done_rx.recv_timeout(std::time::Duration::from_secs(1)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        );
        release_tx.send(()).unwrap();
        stats_lock.join().unwrap();
        assert!(!exit.join().unwrap().unwrap());
        assert_eq!(
            start.join().unwrap().err().as_deref(),
            Some("be.error.noActiveGameSession")
        );
        assert!(clearing, "exit must reach the blocked clear");
        assert!(queued, "start must wait until exit finishes clearing stats");
    }

    /// Given one scheduled fixture and two callers released together, when both start,
    /// then exactly one starts and the other is refused without replacing the session.
    #[test]
    fn concurrent_match_starts_keep_the_first_session() {
        let state = std::sync::Arc::new(StateManager::new());
        state.set_game(make_game_with_matchday());
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let state = state.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    live_match::start_live_match_with_identity(
                        &state,
                        ofm_core::state::Career::Active,
                        0,
                        "spectator",
                        false,
                        None,
                        None,
                    )
                })
            })
            .collect();
        barrier.wait();
        let outcomes: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        assert_eq!(outcomes.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(
            outcomes
                .iter()
                .find_map(|result| result.as_ref().err())
                .unwrap(),
            KEY
        );
        assert_eq!(
            live_match::get_match_snapshot(&state)
                .unwrap()
                .current_minute,
            0
        );
    }

    /// Given a full-time snapshot whose result has not yet been applied, when advancing,
    /// then the session still blocks the clock until finish is called.
    #[test]
    fn a_finished_snapshot_still_blocks_advancement_until_finish() {
        let state = state_at_minute_thirty();
        state
            .with_live_match(|session| session.run_to_completion().unwrap())
            .unwrap();
        let before = checkpoint(&state);
        assert_eq!(
            time::advance_time_internal(&state, ofm_core::state::Career::Active)
                .err()
                .as_deref(),
            Some(KEY)
        );
        assert_eq!(checkpoint(&state), before);
    }

    /// Each player's morale factor in the match (the engine's copy, not the game's), by id.
    type SideFactors = Vec<(String, f64)>;

    /// The match's morale factors for the user's side and for the opponent's.
    fn match_morale_factors(state: &StateManager) -> (SideFactors, SideFactors) {
        state
            .with_live_match(|session| {
                let factors = |side| {
                    session
                        .match_state
                        .team(side)
                        .players
                        .iter()
                        .map(|player| (player.id.clone(), player.morale_factor))
                        .collect::<Vec<_>>()
                };
                let user = session.user_side.expect("the user manages this match");
                let other = match user {
                    engine::Side::Home => engine::Side::Away,
                    engine::Side::Away => engine::Side::Home,
                };
                (factors(user), factors(other))
            })
            .expect("a live match")
    }

    /// A live match the user plays at half-time, every player of every club at morale 50 from
    /// kick-off, so each starts it at exactly the neutral factor.
    fn state_at_half_time_with_every_player_at_morale_fifty() -> StateManager {
        let state = StateManager::new();
        let mut game = make_game_with_matchday();
        game.players
            .iter_mut()
            .for_each(|player| player.morale = 50);
        state.set_game(game);
        live_match::start_live_match_with_identity(
            &state,
            ofm_core::state::Career::Active,
            0,
            "live",
            false,
            None,
            None,
        )
        .unwrap();
        play_on_until(&state, |now| now.phase == engine::MatchPhase::HalfTime);
        let snapshot = live_match::get_match_snapshot(&state).unwrap();
        assert_eq!(format!("{:?}", snapshot.phase), "HalfTime");
        state
    }

    /// Given a match at half-time that every player began at morale 50 (the neutral factor, 1)
    /// When a half-time talk is given through the shared seam (the command and the MCP tool)
    /// Then each of the user's players in the match plays the second half at exactly the factor
    ///      his new morale gives (the approved table), the morales the talk left them at are not all
    ///      one value, and the opponent's players are untouched (#1213)
    #[test]
    fn a_half_time_talk_reaches_the_second_half() {
        let state = state_at_half_time_with_every_player_at_morale_fifty();
        let (before, _) = match_morale_factors(&state);
        assert!(
            before.iter().all(|(_, factor)| *factor == 1.0),
            "the match began neutral"
        );
        let (_, opponent_before) = match_morale_factors(&state);

        let talk =
            super::apply_team_talk_on(&state, ofm_core::state::Career::Active, "motivational")
                .unwrap();

        let (user, opponent_after) = match_morale_factors(&state);
        assert_eq!(
            opponent_after, opponent_before,
            "the opponent heard nothing"
        );
        let mut checked = 0;
        let mut distinct_morales = std::collections::BTreeSet::new();
        for change in &talk.changes {
            let id = change["player_id"].as_str().unwrap();
            let now = change["new_morale"].as_u64().unwrap();
            let Some((_, factor)) = user.iter().find(|(player, _)| player == id) else {
                continue; // a squad member who is not in the match
            };
            checked += 1;
            distinct_morales.insert(now);
            // The approved table, written out here as the oracle: 1 + 0.03 * (morale - 50) / 50.
            let expected = 1.0 + 0.03 * (now as f64 - 50.0) / 50.0;
            assert!(
                (*factor - expected).abs() < 1e-12,
                "{id}: morale {now} should give {expected}, the match has {factor}"
            );
        }
        assert!(
            checked >= 11,
            "only {checked} of the match's players were checked"
        );
        assert!(
            distinct_morales.len() >= 2,
            "the talk left every player at one morale ({distinct_morales:?}), so a hand-over that \
             wrote the same value for all would pass"
        );
        assert!(
            user.iter().any(|(_, factor)| *factor != 1.0),
            "the talk moved no factor in the match"
        );
    }

    /// A live match from the matchday game. The user's club (`team1`) has a bench of three, its
    /// eleven at condition 76 (just Fresh, so a few minutes' play tires them into the next band)
    /// and every player at morale 70; the rival's players are at morale 20, so the two clubs'
    /// figures cannot be mistaken for one another. With `user_is_home` false the fixture is
    /// turned round: the user plays away.
    fn state_with_live_match(mode: &str, user_is_home: bool) -> StateManager {
        let state = StateManager::new();
        let mut game = make_game_with_matchday();
        for idx in 23..=25 {
            let mut substitute = make_player(
                &format!("p{idx}"),
                &format!("Player {idx}"),
                "team1",
                Position::Midfielder,
            );
            substitute.condition = 100;
            game.players.push(substitute);
        }
        for player in &mut game.players {
            let users = player.team_id.as_deref() == Some("team1");
            player.morale = if users { 70 } else { 20 };
            if users && game.teams[0].starting_xi_ids.contains(&player.id) {
                player.condition = 76;
            }
        }
        if !user_is_home {
            for league in game.league.iter_mut().chain(game.competitions.iter_mut()) {
                for fixture in &mut league.fixtures {
                    std::mem::swap(&mut fixture.home_team_id, &mut fixture.away_team_id);
                }
            }
        }
        state.set_game(game);
        live_match::start_live_match_with_identity(
            &state,
            ofm_core::state::Career::Active,
            0,
            mode,
            false,
            None,
            None,
        )
        .expect("start live match");
        state
    }

    /// The user's side in the live match and every player of his the match knows (the eleven and
    /// the bench), each with the condition the match has for him now.
    fn users_players_in_match(state: &StateManager) -> (engine::Side, Vec<(String, u8)>) {
        state
            .with_live_match(|session| {
                let side = session.user_side.expect("the user plays in this match");
                let snapshot = session.snapshot();
                let (team, bench) = match side {
                    engine::Side::Home => (snapshot.home_team, snapshot.home_bench),
                    engine::Side::Away => (snapshot.away_team, snapshot.away_bench),
                };
                let players = [team.players, bench]
                    .concat()
                    .into_iter()
                    .map(|player| (player.id, player.condition))
                    .collect();
                (side, players)
            })
            .expect("a live match")
    }

    fn users_player_ids(state: &StateManager) -> Vec<String> {
        let mut ids: Vec<String> = state
            .get_game(|game| {
                game.players
                    .iter()
                    .filter(|player| player.team_id.as_deref() == Some("team1"))
                    .map(|player| player.id.clone())
                    .collect()
            })
            .expect("a game");
        ids.sort();
        ids
    }

    fn covered_ids(status: &ofm_core::live_player_status::LiveClubStatus) -> Vec<String> {
        let mut covered: Vec<String> = status.players.keys().cloned().collect();
        covered.sort();
        covered
    }

    /// Given the user's club at home with a bench of three, its players at morale 70 in the club's
    ///       books and the rival's at 20,
    /// When the live player status is asked,
    /// Then it covers the user's eleven and bench and nobody else, each with the club's morale.
    #[test]
    fn the_live_status_covers_the_users_players_with_the_clubs_morale() {
        let state = state_with_live_match("live", true);

        let status = crate::application::live_match::live_player_status(&state).expect("status");

        assert_eq!(covered_ids(&status), users_player_ids(&state));
        assert_eq!(
            status.players.len(),
            14,
            "the eleven and the bench of three"
        );
        assert!(status.players.values().all(|player| player.morale == 70));
    }

    /// Given the user playing away (his club is the fixture's second named side),
    /// When the live player status is asked,
    /// Then it covers his own club, not the home side's.
    #[test]
    fn the_live_status_of_a_user_playing_away_is_his_own_clubs() {
        let state = state_with_live_match("live", false);

        let status = crate::application::live_match::live_player_status(&state).expect("status");

        let (side, _) = users_players_in_match(&state);
        assert_eq!(side, engine::Side::Away);
        assert_eq!(covered_ids(&status), users_player_ids(&state));
        assert!(status.players.values().all(|player| player.morale == 70));
    }

    /// Given a match played on for thirty minutes by a side that started at condition 76,
    /// When the live player status is asked,
    /// Then each player's band is the one `condition_status` gives the number the match has for
    ///      him now, and the tired starters have left the band they began in.
    #[test]
    fn the_live_status_reads_each_players_condition_from_the_match() {
        let state = state_with_live_match("live", true);
        play_on_until(&state, |now| now.current_minute >= 30);
        let (_, players) = users_players_in_match(&state);

        let status = crate::application::live_match::live_player_status(&state).expect("status");

        for (id, condition) in &players {
            assert_eq!(
                status.players[id].condition,
                ofm_core::training::condition_status(*condition),
                "{id} is at {condition} in the match"
            );
        }
        let fresh_at_kick_off = ofm_core::training::condition_status(76);
        assert!(
            players
                .iter()
                .any(|(id, _)| status.players[id].condition != fresh_at_kick_off),
            "thirty minutes tired nobody out of Fresh: {players:?}"
        );
    }

    /// Given a starter who has tired to a lower band in the match and is substituted off,
    /// When the live player status is asked,
    /// Then he reads the band he left the pitch in, not the one he began in.
    #[test]
    fn a_player_substituted_off_keeps_the_band_he_left_the_pitch_in() {
        let state = state_with_live_match("live", true);
        play_on_until(&state, |now| now.current_minute >= 30);
        let (side, players) = users_players_in_match(&state);
        // The goalkeeper (p1) is left out: a midfielder taking his place is a different question.
        let (tired_id, tired_condition) = players
            .iter()
            .take(11)
            .filter(|(id, _)| id != "p1")
            .min_by_key(|(_, condition)| *condition)
            .cloned()
            .expect("an eleven");
        live_match::apply_match_command(
            &state,
            ofm_core::state::Career::Active,
            engine::MatchCommand::Substitute {
                side,
                player_off_id: tired_id.clone(),
                player_on_id: "p23".to_string(),
            },
        )
        .expect("the substitution is legal");

        let status = crate::application::live_match::live_player_status(&state).expect("status");

        assert_eq!(
            status.players[&tired_id].condition,
            ofm_core::training::condition_status(tired_condition)
        );
        assert_ne!(
            status.players[&tired_id].condition,
            ofm_core::training::condition_status(76),
            "he was still Fresh after thirty minutes ({tired_condition}), so this proves nothing"
        );
    }

    fn swap(off: &str, on: &str) -> crate::application::live_match::StagedSwap {
        crate::application::live_match::StagedSwap {
            player_off_id: off.to_string(),
            player_on_id: on.to_string(),
        }
    }

    /// Given the payload the screen sends (the same literal its service test asserts),
    /// When it is read as the command's swaps,
    /// Then both ids arrive: a field the command did not read would fail every request.
    #[test]
    fn the_swaps_arrive_as_the_screen_sends_them() {
        let sent = r#"[{"playerOffId":"off1","playerOnId":"on1"},{"playerOffId":"off2","playerOnId":"on2"}]"#;

        let swaps: Vec<crate::application::live_match::StagedSwap> =
            serde_json::from_str(sent).expect("the screen's payload is the command's swaps");

        assert_eq!(swaps.len(), 2);
        assert_eq!(
            (
                swaps[1].player_off_id.as_str(),
                swaps[1].player_on_id.as_str()
            ),
            ("off2", "on2")
        );
    }

    /// Given a swap whose bench player is missing from the payload,
    /// When it is read and the roles are asked,
    /// Then it reaches the command as an empty id and gets the substitution's own refusal (no
    /// role), not a request that fails to deserialize.
    #[test]
    fn a_swap_missing_a_field_gets_the_substitutions_own_refusal() {
        let swaps: Vec<crate::application::live_match::StagedSwap> =
            serde_json::from_str(r#"[{"playerOffId":"p2"}]"#).expect("a missing field defaults");
        let state = state_with_live_match("live", true);

        let roles = crate::application::live_match::live_roles_after_substitutions(&state, &swaps);

        assert_eq!(swaps[0].player_on_id, "");
        assert_eq!(roles, Ok(vec![None]));
    }

    /// Given the user's starter and a substitute on his bench,
    /// When the role after the swap is asked,
    /// Then the session answers a role and the match is left as it was.
    #[test]
    fn the_role_after_a_swap_is_asked_of_the_session_and_changes_nothing() {
        let state = state_with_live_match("live", true);
        let (side, before) = users_players_in_match(&state);

        let roles = crate::application::live_match::live_roles_after_substitutions(
            &state,
            &[swap("p2", "p23")],
        );

        assert_eq!(roles, Ok(vec![Some(engine::PlayerRole::Standard)]));
        let (_, after) = users_players_in_match(&state);
        assert_eq!(after, before, "nothing was substituted on {side:?}");
    }

    /// Given a plan whose first swap names a starter the user does not have and whose second is
    /// fine,
    /// When the roles after the plan are asked,
    /// Then neither has a role: the first would be refused, and a plan stops at its refusal.
    #[test]
    fn a_plan_with_a_refused_swap_has_no_role_from_it_on() {
        let state = state_with_live_match("live", true);

        assert_eq!(
            crate::application::live_match::live_roles_after_substitutions(
                &state,
                &[swap("nobody", "p23"), swap("p2", "p23")]
            ),
            Ok(vec![None, None])
        );
    }

    /// Given a match the user only watches,
    /// When the role after a swap is asked,
    /// Then there is no club of his: the no-live-match key.
    #[test]
    fn a_spectator_has_no_role_after_a_swap() {
        let state = state_with_live_match("spectator", true);

        assert_eq!(
            crate::application::live_match::live_roles_after_substitutions(
                &state,
                &[swap("p2", "p23")]
            ),
            Err("be.error.noActiveLiveMatch".to_string())
        );
    }

    /// Given a match the user only watches,
    /// When the live player status is asked,
    /// Then it is empty: there is no club of his in it.
    #[test]
    fn a_spectator_has_no_live_status() {
        let state = state_with_live_match("spectator", true);

        let status = crate::application::live_match::live_player_status(&state).expect("status");

        assert!(status.players.is_empty());
    }

    /// Given no live match,
    /// When the live player status is asked,
    /// Then the error is the translation key for "no active live match".
    #[test]
    fn the_live_status_without_a_match_is_refused() {
        let state = StateManager::new();
        state.set_game(make_game_with_matchday());

        assert_eq!(
            crate::application::live_match::live_player_status(&state),
            Err("be.error.noActiveLiveMatch".to_string())
        );
    }
}
