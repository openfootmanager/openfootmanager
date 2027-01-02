//! MCP tool implementations: live match and match interaction tools.

use std::sync::Arc;

use crate::application::live_session::match_is_open;
use crate::application::press_conference::{hold_press_conference, PressConferenceAnswer};
use mcp_results::live_match::{
    CommandApplied, LiveMatchStarted, MatchAdvanced, MatchEventLine, MatchFinished, MatchSnapshot,
    MoraleChange, PlayerChoice, PlayerOff, PlayersLost, PressConferenceComplete, RoundScore,
    ShootoutKicker, ShootoutOrder, TeamTalkApplied,
};
use mcp_results::time::Outcome;
use ofm_core::match_outcome::MatchOutcome;

use crate::mcp_server::context::McpContext;

/// A side as the agent reads it, and as a `MatchCommand` names it.
fn side_name(side: engine::Side) -> String {
    match side {
        engine::Side::Home => "Home",
        engine::Side::Away => "Away",
    }
    .to_string()
}

fn event_line(event: &engine::MatchEvent) -> MatchEventLine {
    MatchEventLine {
        minute: event.minute,
        side: side_name(event.side),
        event: format!("{:?}", event.event_type),
        player_id: event.player_id.clone(),
    }
}

/// Start today's match by index or by competition and fixture ID.
/// mode: "live" | "spectator" | "instant"
pub fn match_start<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    fixture_index: u32,
    mode: String,
    allows_extra_time: Option<bool>,
    competition_id: Option<String>,
    fixture_id: Option<String>,
) -> Result<LiveMatchStarted, String> {
    let fixture_idx = fixture_index as usize;
    let allows_et = allows_extra_time.unwrap_or(false);

    let snapshot = crate::commands::live_match::start_live_match_internal(
        &ctx.state_manager,
        ofm_core::state::Career::Active,
        fixture_idx,
        &mode,
        allows_et,
        competition_id.as_deref(),
        fixture_id.as_deref(),
    )?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    let fixture_label = match (competition_id.as_deref(), fixture_id.as_deref()) {
        (Some(competition), Some(fixture)) => format!("{competition}/{fixture}"),
        _ => format!("Index {fixture_index}"),
    };

    Ok(LiveMatchStarted {
        fixture: fixture_label,
        mode,
        minute: snapshot.current_minute,
        home_score: snapshot.home_score,
        away_score: snapshot.away_score,
    })
}

/// Step the live match forward by N minutes.
pub fn match_step<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    minutes: u16,
) -> Result<MatchAdvanced, String> {
    let results = crate::application::live_match::step_live_match(
        &ctx.state_manager,
        ofm_core::state::Career::Active,
        minutes,
    )?;

    let events: Vec<MatchEventLine> = results
        .iter()
        .flat_map(|result| &result.events)
        .map(event_line)
        .collect();

    // Get the latest snapshot for score
    let (snapshot, own_side) =
        crate::application::live_match::snapshot_with_user_side(&ctx.state_manager)?;
    // A step ends at the minute that costs the side a player, so only the last can report one.
    let incidents = results
        .last()
        .map(|last| last.incidents.as_slice())
        .unwrap_or_default();

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    // No minute count in the header. It reported the *requested* minutes, which a step that stops
    // early at half time or full time does not deliver; counting the returned results is no better,
    // because a MinuteResult is also produced for phase transitions that play no minute (kick-off,
    // the restart after an interval). Both numbers contradicted the `Minute:` line directly below.
    //
    // The snapshot's own minute is the truth an agent needs, and the phase tells it why the step
    // stopped — which is the actionable part, since a stop means the match is waiting on a decision.
    Ok(MatchAdvanced {
        minute: snapshot.current_minute,
        phase: format!("{:?}", snapshot.phase),
        home_score: snapshot.home_score,
        away_score: snapshot.away_score,
        events,
        stopped_for: stopped_for(&snapshot, own_side, incidents),
    })
}

/// Apply a match command (substitution, tactic change, set piece taker, etc.)
pub fn match_command<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    command_json: String,
) -> Result<CommandApplied, String> {
    let command: engine::MatchCommand = serde_json::from_str(&command_json)
        .map_err(|e| format!("Invalid match command JSON: {}", e))?;

    let snapshot = crate::application::live_match::apply_match_command(
        &ctx.state_manager,
        ofm_core::state::Career::Active,
        command,
    )?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(CommandApplied {
        minute: snapshot.current_minute,
        home_score: snapshot.home_score,
        away_score: snapshot.away_score,
    })
}

/// Get current match snapshot without advancing time.
pub fn match_snapshot<R: tauri::Runtime>(ctx: Arc<McpContext<R>>) -> Result<MatchSnapshot, String> {
    let (snapshot, own_side) =
        crate::application::live_match::snapshot_with_user_side(&ctx.state_manager)?;
    Ok(snapshot_view(&snapshot, own_side))
}

/// Set the order the agent's own side takes its shootout kicks in. The agent never names a
/// side, so it can only ever set its own.
pub fn match_set_shootout_order<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    player_ids: Vec<String>,
) -> Result<MatchSnapshot, String> {
    let (snapshot, own_side) = crate::application::live_match::set_own_shootout_order(
        &ctx.state_manager,
        ofm_core::state::Career::Active,
        player_ids,
    )?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(snapshot_view(&snapshot, own_side))
}

/// Both sides' players who have left the pitch, while nobody has replaced them.
fn players_off(snapshot: &engine::MatchSnapshot) -> Vec<PlayerOff> {
    let mut off = Vec::new();
    for (side, team) in [
        (engine::Side::Home, &snapshot.home_team),
        (engine::Side::Away, &snapshot.away_team),
    ] {
        for player in &team.players {
            let reason = if snapshot.sent_off.contains(&player.id) {
                "sent off"
            } else if snapshot.injured_off.contains(&player.id) {
                "injured"
            } else {
                continue;
            };
            off.push(PlayerOff {
                side: side_name(side),
                player_id: player.id.clone(),
                name: player.name.clone(),
                reason: reason.to_string(),
            });
        }
    }
    off
}

fn choice(player: &engine::PlayerData) -> PlayerChoice {
    PlayerChoice {
        player_id: player.id.clone(),
        name: player.name.clone(),
        position: format!("{:?}", player.position),
    }
}

/// What `side`, the agent's own, can do about the players it has `lost`. The engine says who may
/// come on and whether the match waits for a goalkeeper.
fn players_lost(
    snapshot: &engine::MatchSnapshot,
    side: engine::Side,
    lost: Vec<PlayerOff>,
) -> PlayersLost {
    let (team, bench, can_come_on, needs_keeper) = match side {
        engine::Side::Home => (
            &snapshot.home_team,
            &snapshot.home_bench,
            &snapshot.home_can_come_on,
            snapshot.home_needs_keeper,
        ),
        engine::Side::Away => (
            &snapshot.away_team,
            &snapshot.away_bench,
            &snapshot.away_can_come_on,
            snapshot.away_needs_keeper,
        ),
    };
    let on_the_pitch: Vec<PlayerChoice> = team
        .players
        .iter()
        .filter(|player| {
            !snapshot.sent_off.contains(&player.id) && !snapshot.injured_off.contains(&player.id)
        })
        .map(choice)
        .collect();
    PlayersLost {
        lost,
        side: side_name(side),
        needs_keeper,
        faces_penalty: needs_keeper && snapshot.penalty_to_take == Some(side.opposite()),
        on_the_pitch: on_the_pitch.len(),
        can_come_on: bench
            .iter()
            .filter(|player| can_come_on.contains(&player.id))
            .map(choice)
            .collect(),
        can_go_in_goal: if needs_keeper {
            on_the_pitch
        } else {
            Vec::new()
        },
    }
}

/// Why a step ended early, when it did because the agent's own side lost the players of
/// `incidents`.
fn stopped_for(
    snapshot: &engine::MatchSnapshot,
    own_side: Option<engine::Side>,
    incidents: &[engine::MatchIncident],
) -> Option<PlayersLost> {
    let side = own_side.filter(|_| !incidents.is_empty())?;
    let lost = players_off(snapshot)
        .into_iter()
        .filter(|off| {
            incidents
                .iter()
                .any(|incident| incident.player_id == off.player_id)
        })
        .collect();
    Some(players_lost(snapshot, side, lost))
}

fn snapshot_view(
    snapshot: &engine::MatchSnapshot,
    own_side: Option<engine::Side>,
) -> MatchSnapshot {
    let off_the_pitch = players_off(snapshot);
    let empty_goal = own_side
        .map(|side| {
            let own = side_name(side);
            let lost = off_the_pitch
                .iter()
                .filter(|off| off.side == own)
                .cloned()
                .collect();
            players_lost(snapshot, side, lost)
        })
        .filter(|lost| lost.needs_keeper);
    MatchSnapshot {
        minute: snapshot.current_minute,
        home_score: snapshot.home_score,
        away_score: snapshot.away_score,
        phase: format!("{:?}", snapshot.phase),
        // The engine counts possession in percent; the agent's view, and its Display, in shares.
        home_possession: snapshot.home_possession_pct / 100.0,
        away_possession: snapshot.away_possession_pct / 100.0,
        shootout_order: own_shootout_order(snapshot),
        off_the_pitch,
        empty_goal,
    }
}

/// The agent's own shootout order, with names. The session fills in only the user's side, so
/// whichever side carries an order is the agent's.
fn own_shootout_order(snapshot: &engine::MatchSnapshot) -> Option<ShootoutOrder> {
    let shootout = snapshot.penalty_shootout.as_ref()?;
    let (order, team) = match (&shootout.home_order, &shootout.away_order) {
        (Some(order), _) => (order, &snapshot.home_team),
        (None, Some(order)) => (order, &snapshot.away_team),
        (None, None) => return None,
    };
    let players = order
        .player_ids
        .iter()
        .map(|id| ShootoutKicker {
            player_id: id.clone(),
            name: team
                .players
                .iter()
                .find(|player| player.id == *id)
                .map(|player| player.name.clone())
                .unwrap_or_default(),
        })
        .collect();
    Some(ShootoutOrder {
        players,
        kickers: order.kickers,
        // The home side kicks first, so no home kick means no kick at all.
        changeable: shootout.home_taken == 0,
    })
}

/// Finish the live match: generate report, update game state, clean up.
pub fn match_finish<R: tauri::Runtime>(ctx: Arc<McpContext<R>>) -> Result<MatchFinished, String> {
    let was_open = match_is_open(&ctx.state_manager);
    let finished = crate::application::live_match::finish_live_match(
        &ctx.state_manager,
        ofm_core::state::Career::Active,
    );
    // A refused result can still close the match, and the screens must hear of that too.
    if finished.is_ok() || (was_open && !match_is_open(&ctx.state_manager)) {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }
    let response = finished?;

    Ok(MatchFinished {
        date: response.game.clock.today().to_english_padded(),
        your_outcome: response.user_result.map(|result| match result {
            MatchOutcome::Win => Outcome::Won,
            MatchOutcome::Draw => Outcome::Drew,
            MatchOutcome::Loss => Outcome::Lost,
        }),
        round_results: response.round_summary.as_ref().map(|summary| {
            summary
                .completed_results
                .iter()
                .map(|r| RoundScore {
                    home_team: r.home_team_name.clone(),
                    home_goals: r.home_goals,
                    away_goals: r.away_goals,
                    away_team: r.away_team_name.clone(),
                })
                .collect()
        }),
    })
}

/// Give a team talk at half-time (or half-time of extra time) of a live match, or once after the
/// user's match has finished (after `match_finish`). One talk per moment, and the game says how the
/// match stands from the score: the agent chooses only the tone.
/// tone: "calm" | "motivational" | "assertive" | "aggressive" | "praise" | "disappointed"
pub fn match_team_talk<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    tone: String,
) -> Result<TeamTalkApplied, String> {
    // Resolves the manager's team before the loop that adjusts morale, so an
    // error path never leaves a half-applied team talk behind.
    let talk = crate::commands::live_match::apply_team_talk_on(
        &ctx.state_manager,
        ofm_core::state::Career::Active,
        &tone,
    )?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(TeamTalkApplied {
        tone,
        context: talk.context.to_string(),
        reactions: talk
            .changes
            .iter()
            .map(|result| MoraleChange {
                player_id: result["player_id"].as_str().unwrap_or("?").to_string(),
                delta: result["delta"].as_i64().unwrap_or(0),
            })
            .collect(),
    })
}

/// The most answers one press conference may carry.
///
/// The screen asks five questions. The ceiling is not about that — it is about the loops these
/// answers drive running with the game mutex held, so a caller that posts a million answers would
/// otherwise stall every other game operation while they are copied, and persist the whole pile
/// into the article's player list.
const MAX_PRESS_CONFERENCE_ANSWERS: usize = 32;

/// The longest quote that can be attributed to the manager. Real responses are a sentence.
const MAX_RESPONSE_TEXT_CHARS: usize = 500;

/// Rejects a request too large to walk while holding the game mutex.
///
/// Called before `press_conference_on`, deliberately: the loop it guards runs with the mutex
/// held, so the point is to refuse an oversized request *without* having taken the lock.
fn check_answer_limits(answers: &[PressConferenceAnswer]) -> Result<(), String> {
    if answers.len() > MAX_PRESS_CONFERENCE_ANSWERS {
        return Err(format!(
            "Too many answers: {} submitted, at most {} accepted.",
            answers.len(),
            MAX_PRESS_CONFERENCE_ANSWERS
        ));
    }

    if let Some(answer) = answers
        .iter()
        .find(|answer| answer.response_text.chars().count() > MAX_RESPONSE_TEXT_CHARS)
    {
        return Err(format!(
            "Answer to `{}` is too long: {} characters, at most {} accepted.",
            answer.question_id,
            answer.response_text.chars().count(),
            MAX_RESPONSE_TEXT_CHARS
        ));
    }

    Ok(())
}

/// Reads what an agent submitted, and refuses more than one press conference may carry.
///
/// A quote's translation key and its params are the screen's: they say which of its own answers was
/// picked. An agent's quote is only its text, so both are dropped, or they would carry past the
/// limits a text the player reads in place of the quote that was checked.
fn agent_answers(answers_json: &str) -> Result<Vec<PressConferenceAnswer>, String> {
    let mut answers: Vec<PressConferenceAnswer> =
        serde_json::from_str(answers_json).map_err(|e| format!("Invalid answers JSON: {}", e))?;
    for answer in &mut answers {
        answer.response_text_key = String::new();
        answer.response_text_params = Default::default();
    }
    check_answer_limits(&answers)?;
    Ok(answers)
}

/// Runs a press conference against the active game, as the screen's command does.
///
/// Split from the tool wrapper so a test reaches it with only a `StateManager`.
fn press_conference_on(
    state: &ofm_core::state::StateManager,
    answers: &[PressConferenceAnswer],
) -> Result<PressConferenceComplete, String> {
    hold_press_conference(
        state,
        ofm_core::state::Career::Active,
        answers,
        |_, outcome| PressConferenceComplete {
            squad_morale_delta: outcome.morale_delta,
            squad_players_moved: outcome.squad_players_moved,
            squad_size: outcome.squad_size,
            home_team_name: outcome.home_team_name,
            away_team_name: outcome.away_team_name,
            home_score: outcome.home_score,
            away_score: outcome.away_score,
        },
    )
}

/// Submit press conference answers after a match.
/// Derives team names, scores, and user team from the current game state
/// to prevent fabrication of match results.
pub fn match_press_conference<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    answers_json: String,
) -> Result<PressConferenceComplete, String> {
    let answers = agent_answers(&answers_json)?;
    let outcome = press_conference_on(&ctx.state_manager, &answers)?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::press_conference::apply_press_conference;
    use crate::mcp_server::tools_impl::testkit::McpTestApp;
    use domain::date::Day;

    fn attributes() -> domain::player::PlayerAttributes {
        domain::player::PlayerAttributes {
            pace: 70,
            stamina: 72,
            strength: 65,
            agility: 68,
            passing: 74,
            shooting: 61,
            tackling: 58,
            dribbling: 69,
            defending: 56,
            positioning: 67,
            vision: 73,
            decisions: 71,
            composure: 66,
            aggression: 54,
            teamwork: 76,
            leadership: 49,
            handling: 20,
            reflexes: 24,
            aerial: 44,
        }
    }

    fn player(id: &str, team_id: &str) -> domain::player::Player {
        let mut p = domain::player::Player::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "1998-04-02".to_string(),
            "England".to_string(),
            domain::player::Position::Midfielder,
            attributes(),
        );
        p.team_id = Some(team_id.to_string());
        p.morale = 50;
        p
    }

    fn team(id: &str, name: &str) -> domain::team::Team {
        domain::team::Team::new(
            id.to_string(),
            name.to_string(),
            name.to_string(),
            "England".to_string(),
            "Somewhere".to_string(),
            "The Ground".to_string(),
            10_000,
        )
    }

    /// A game whose user team has just played — the precondition every press conference needs.
    fn game_after_a_match() -> ofm_core::game::Game {
        let clock = ofm_core::clock::GameClock::new(Day::from_ymd(2026, 3, 14).unwrap().noon());
        let mut manager = domain::manager::Manager::new(
            "mgr1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team1".to_string());

        let players = vec![
            player("p1", "team1"),
            player("p2", "team1"),
            player("p3", "team2"),
        ];

        let fixture = domain::league::Fixture {
            id: "fix1".to_string(),
            matchday: 1,
            date: "2026-03-13".to_string(),
            home_team_id: "team1".to_string(),
            away_team_id: "team2".to_string(),
            competition: domain::league::FixtureCompetition::League,
            status: domain::league::FixtureStatus::Completed,
            result: Some(domain::league::MatchResult {
                home_goals: 2,
                away_goals: 1,
                ..Default::default()
            }),
            ..Default::default()
        };

        let league = domain::league::League {
            id: "league1".to_string(),
            name: "Test League".to_string(),
            season: 1,
            fixtures: vec![fixture],
            ..Default::default()
        };

        let mut game = ofm_core::game::Game::new(
            clock,
            manager,
            vec![team("team1", "Test FC"), team("team2", "Rival FC")],
            players,
            vec![],
            vec![],
        );
        game.competitions.push(league);
        // What every load path does (`db::game_persistence`), so the fixture reaches the state
        // production actually reaches: `competitions` is the source of truth, `league` its mirror.
        game.promote_legacy_league();
        game
    }

    /// Given a final score, when an agent invents a tone, then it neither writes nor announces a talk.
    #[test]
    fn an_unknown_post_match_tone_never_announces_success() {
        let app = McpTestApp::with_game(game_after_a_match());
        let revision = app.game().revision;
        let result = match_team_talk(app.ctx.clone(), "happy".into());
        assert_eq!(
            result.err().as_deref(),
            Some("be.error.teamTalk.unknownTone")
        );
        assert_eq!(app.game().revision, revision);
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given a completed match, when the agent invents a squad answer, then no news or event is sent.
    #[test]
    fn an_unknown_press_answer_never_announces_success() {
        let app = McpTestApp::with_game(game_after_a_match());
        let before = app.game();
        let answers = r#"[{"question_id":"mood","response_id":"fine","response_text":"Fine."}]"#;
        let result = match_press_conference(app.ctx.clone(), answers.into());
        assert_eq!(
            result.err().as_deref(),
            Some("be.error.liveMatch.unknownPressAnswer")
        );
        assert_eq!(app.game().revision, before.revision);
        assert_eq!(app.game().news.len(), before.news.len());
        assert_eq!(app.changes_announced(), 0);
    }

    fn answer(question_id: &str, response_id: &str, player_id: &str) -> PressConferenceAnswer {
        PressConferenceAnswer {
            question_id: question_id.to_string(),
            response_id: response_id.to_string(),
            response_text: "We go again.".to_string(),
            response_text_key: String::new(),
            response_text_params: Default::default(),
            player_id: player_id.to_string(),
        }
    }

    /// Given the same career on the same day, over twenty seeds
    /// When an agent and the screen give the same answers: one praising a player, one curt
    /// Then every player ends on the same morale and the same article is filed, headline and quotes
    ///      included
    #[test]
    fn the_tool_holds_the_conference_the_screen_would() {
        let answers = || {
            vec![
                answer("player_focus", "praise", "p1"),
                answer("mood", "curt", ""),
            ]
        };
        for seed in 0..20 {
            let mut game = game_after_a_match();
            game.seed = seed;
            let by_tool = ofm_core::state::StateManager::new();
            by_tool.set_game(game.clone());
            let on_screen = ofm_core::state::StateManager::new();
            on_screen.set_game(game);

            press_conference_on(&by_tool, &answers()).expect("the tool's conference");
            crate::commands::live_match::submit_press_conference_on(
                &on_screen,
                ofm_core::state::Career::Active,
                &answers(),
            )
            .expect("the screen's conference");

            let left = |state: &ofm_core::state::StateManager| {
                state
                    .get_game(|game| {
                        let morale: Vec<u8> = game.players.iter().map(|p| p.morale).collect();
                        (morale, game.news.clone())
                    })
                    .expect("a game")
            };
            assert_eq!(left(&by_tool), left(&on_screen), "seed {seed}");
        }
    }

    /// Given answers as an agent writes them, without the texts only the screen sends
    /// When the tool reads them
    /// Then they are accepted
    #[test]
    fn an_answer_needs_only_what_the_tool_describes() {
        let answers = agent_answers(
            r#"[{"question_id":"mood","response_id":"humble","response_text":"We go again."}]"#,
        )
        .expect("the tool's own description of an answer");

        assert_eq!(answers[0].response_id, "humble");
        assert_eq!(answers[0].player_id, "");
    }

    /// The regression this module exists for: morale used to be applied to a clone of the game
    /// that was then thrown away, so only the news article survived the tool call.
    #[test]
    fn squad_morale_survives_the_press_conference() {
        let mut game = game_after_a_match();

        let outcome = apply_press_conference(&mut game, &[answer("mood", "confident", "")])
            .expect("the user team has a completed fixture");

        let lift = squad_lift(outcome.morale_delta);
        let moved: Vec<u8> = game
            .players
            .iter()
            .filter(|p| p.team_id.as_deref() == Some("team1"))
            .map(|p| p.morale)
            .collect();
        assert_eq!(
            moved,
            vec![50 + lift, 50 + lift],
            "every player in the user's squad should carry the morale change"
        );
    }

    #[test]
    fn only_the_user_squad_takes_the_morale_change() {
        let mut game = game_after_a_match();

        apply_press_conference(&mut game, &[answer("mood", "confident", "")]).unwrap();

        let rival = game.players.iter().find(|p| p.id == "p3").unwrap();
        assert_eq!(rival.morale, 50, "the opposition hears no team talk");
    }

    /// A `player_focus` answer moves that player on top of the squad-wide change.
    #[test]
    fn naming_a_player_moves_that_player_further() {
        let mut game = game_after_a_match();

        let outcome =
            apply_press_conference(&mut game, &[answer("player_focus", "praise", "p1")]).unwrap();

        let named = game.players.iter().find(|p| p.id == "p1").unwrap();
        let unnamed = game.players.iter().find(|p| p.id == "p2").unwrap();
        assert!((3..=6).contains(&outcome.morale_delta));
        assert_eq!(i16::from(unnamed.morale), 50 + outcome.morale_delta);
        let individual = named.morale - unnamed.morale;
        assert!((4..=8).contains(&individual), "got {individual}");
    }

    #[test]
    fn the_conference_files_one_news_article() {
        let mut game = game_after_a_match();

        apply_press_conference(&mut game, &[answer("mood", "confident", "")]).unwrap();

        assert_eq!(game.news.len(), 1);
        assert_eq!(game.news[0].id, "press_conf_team1_fix1");
    }

    /// Nothing may be half-applied: `update_game` cannot roll back, so a rejected conference has
    /// to leave the game exactly as it found it.
    #[test]
    fn a_manager_without_a_team_changes_nothing() {
        let mut game = game_after_a_match();
        game.manager.team_id = None;

        let result = apply_press_conference(&mut game, &[answer("mood", "confident", "")]);

        assert!(result.is_err());
        assert!(game.players.iter().all(|p| p.morale == 50));
        assert!(game.news.is_empty());
    }

    #[test]
    fn a_team_that_has_not_played_changes_nothing() {
        let mut game = game_after_a_match();
        game.competitions[0].fixtures[0].result = None;

        let result = apply_press_conference(&mut game, &[answer("mood", "confident", "")]);

        assert!(result.is_err());
        assert!(game.players.iter().all(|p| p.morale == 50));
        assert!(game.news.is_empty());
    }

    /// The answer list arrives from an agent and is unbounded. `i16` accumulation overflows after
    /// roughly 10,900 positive answers, and this runs while the game mutex is held — an overflow
    /// panic would poison it and end the session, after some morale had already moved.
    #[test]
    fn an_absurd_number_of_answers_saturates_instead_of_overflowing() {
        let mut game = game_after_a_match();
        let answers: Vec<PressConferenceAnswer> = (0..20_000)
            .map(|question| answer(&format!("q{question}"), "confident", ""))
            .collect();

        let outcome = apply_press_conference(&mut game, &answers)
            .expect("a long answer list is still a valid conference");

        assert_eq!(outcome.morale_delta, 8, "clamped, not wrapped negative");
        assert!(game.players.iter().all(|p| p.morale <= 100));
    }

    /// A second conference on the same day would file an article sharing the first one's id — the
    /// id the news list keys on — and re-apply the squad delta.
    #[test]
    fn a_second_conference_on_the_same_day_is_rejected() {
        let mut game = game_after_a_match();
        let first = apply_press_conference(&mut game, &[answer("mood", "confident", "")]).unwrap();
        let after_the_first = 50 + squad_lift(first.morale_delta);

        let result = apply_press_conference(&mut game, &[answer("mood", "confident", "")]);

        assert!(result.is_err());
        assert_eq!(game.news.len(), 1, "no second article");
        assert!(
            game.players
                .iter()
                .filter(|p| p.team_id.as_deref() == Some("team1"))
                .all(|p| p.morale == after_the_first),
            "morale must not stack on a rejected repeat"
        );
    }

    /// Given an agent that has spoken about its club's latest match
    /// When a day passes without a match and it submits the same answers again
    /// Then the tool refuses, files no article and moves no morale
    #[test]
    fn the_tool_holds_one_conference_about_a_match_whatever_the_day() {
        let state = ofm_core::state::StateManager::new();
        state.set_game(game_after_a_match());
        let answers = [answer("mood", "confident", "")];
        press_conference_on(&state, &answers).expect("the first conference");
        state.update_game(|game| game.clock.advance_days(1));
        let left = || {
            state
                .get_game(|game| {
                    let morale: Vec<u8> = game.players.iter().map(|p| p.morale).collect();
                    (morale, game.news.len())
                })
                .expect("a game")
        };
        let before = left();

        let refused = press_conference_on(&state, &answers).map(|_| ());

        assert_eq!(
            refused,
            Err("be.error.liveMatch.pressConferenceAlreadyHeld".to_string())
        );
        assert_eq!(left(), before);
    }

    /// Covers the write-back, not just the arithmetic. Every other test here drives
    /// `apply_press_conference` against a game it owns, which cannot tell whether the tool
    /// persists anything — the exact thing that regressed. This one goes through a real
    /// `StateManager` and reads the stored game back out.
    #[test]
    fn the_conference_reaches_the_stored_game() {
        let state = ofm_core::state::StateManager::new();
        state.set_game(game_after_a_match());

        let outcome = press_conference_on(&state, &[answer("mood", "confident", "")])
            .expect("the stored game has a completed fixture");

        let lift = squad_lift(outcome.squad_morale_delta);
        let (morale, articles) = state
            .get_game(|g| {
                (
                    g.players
                        .iter()
                        .filter(|p| p.team_id.as_deref() == Some("team1"))
                        .map(|p| p.morale)
                        .collect::<Vec<u8>>(),
                    g.news.len(),
                )
            })
            .expect("a game is active");

        assert_eq!(
            morale,
            vec![50 + lift, 50 + lift],
            "morale must survive in the stored game"
        );
        assert_eq!(articles, 1, "the article must survive in the stored game");
    }

    #[test]
    fn a_conference_without_an_active_game_is_rejected() {
        let state = ofm_core::state::StateManager::new();

        let result = press_conference_on(&state, &[answer("mood", "confident", "")]);

        assert_eq!(result.unwrap_err(), "be.error.noActiveGameSession");
    }

    /// The squad's gain from one "confident" answer, which is worth 2 to 5.
    fn squad_lift(morale_delta: i16) -> u8 {
        assert!((2..=5).contains(&morale_delta), "got {morale_delta}");
        morale_delta as u8
    }

    fn quoted(text: &str) -> PressConferenceAnswer {
        PressConferenceAnswer {
            question_id: "mood".to_string(),
            response_id: "confident".to_string(),
            response_text: text.to_string(),
            response_text_key: String::new(),
            response_text_params: Default::default(),
            player_id: String::new(),
        }
    }

    /// One answer to each of as many questions, with these texts.
    fn quotes(texts: &[&str]) -> Vec<PressConferenceAnswer> {
        (0..)
            .zip(texts)
            .map(|(question, text)| PressConferenceAnswer {
                question_id: format!("q{question}"),
                ..quoted(text)
            })
            .collect()
    }

    fn body_key_of(game: &ofm_core::game::Game) -> String {
        game.news[0]
            .body_key
            .clone()
            .expect("the article carries an i18n body key")
    }

    /// Given a short quote sent with a translation key and a param of its own
    /// When the tool reads it
    /// Then only the quote is kept: the article cannot show a text the limits never saw
    #[test]
    fn an_agents_quote_carries_no_text_but_its_own() {
        let answers = agent_answers(
            r#"[{"question_id":"mood","response_id":"humble","response_text":"We go again.",
                 "response_text_key":"match.press.other","response_text_params":{"team":"Alpha"}}]"#,
        )
        .expect("a readable answer");

        assert_eq!(answers[0].response_text, "We go again.");
        assert_eq!(answers[0].response_text_key, "");
        assert!(answers[0].response_text_params.is_empty());
    }

    /// Given an answer whose quote is over the limit
    /// When the tool reads what the agent submitted
    /// Then it is refused there, before any game is touched
    #[test]
    fn reading_the_answers_applies_the_limits() {
        let long = "x".repeat(MAX_RESPONSE_TEXT_CHARS + 1);
        let submitted = serde_json::json!([
            { "question_id": "mood", "response_id": "humble", "response_text": long }
        ]);

        let refused = agent_answers(&submitted.to_string()).unwrap_err();

        assert!(refused.contains("too long"), "got: {refused}");
    }

    #[test]
    fn too_many_answers_are_refused_before_the_lock() {
        let answers: Vec<PressConferenceAnswer> = (0..MAX_PRESS_CONFERENCE_ANSWERS + 1)
            .map(|_| answer("mood", "confident", ""))
            .collect();

        let err = check_answer_limits(&answers).unwrap_err();

        assert!(err.contains("Too many answers"), "got: {err}");
        assert!(check_answer_limits(&answers[..MAX_PRESS_CONFERENCE_ANSWERS]).is_ok());
    }

    #[test]
    fn an_overlong_answer_is_refused_before_the_lock() {
        let long = "x".repeat(MAX_RESPONSE_TEXT_CHARS + 1);

        let err = check_answer_limits(&[quoted(&long)]).unwrap_err();

        assert!(err.contains("too long"), "got: {err}");
        assert!(check_answer_limits(&[quoted(&"x".repeat(MAX_RESPONSE_TEXT_CHARS))]).is_ok());
    }

    /// The limit counts characters, not bytes, so a multi-byte quote is not penalised for its
    /// encoding — and `chars().count()` on a `String` cannot panic mid-character the way slicing
    /// would.
    #[test]
    fn the_answer_limit_counts_characters_not_bytes() {
        let accented = "é".repeat(MAX_RESPONSE_TEXT_CHARS);

        assert!(check_answer_limits(&[quoted(&accented)]).is_ok());
    }

    /// Given one confident answer, in a hundred careers that differ only by their seed
    /// When the conference is held in each
    /// Then the squad's change is drawn from 2 to 5, every value of it, not one fixed step, and
    ///      both headlines a quote can have are used
    #[test]
    fn a_confident_answer_draws_its_effect_and_its_headline() {
        let mut deltas = std::collections::BTreeSet::new();
        let mut headlines = std::collections::BTreeSet::new();
        for seed in 0..100 {
            let mut game = game_after_a_match();
            game.seed = seed;
            let outcome = apply_press_conference(&mut game, &[quoted("We go again.")]).unwrap();
            deltas.insert(outcome.morale_delta);
            headlines.insert(game.news[0].headline_key.clone().expect("a headline key"));
        }

        assert_eq!(deltas.into_iter().collect::<Vec<_>>(), [2, 3, 4, 5]);
        assert_eq!(
            headlines.into_iter().collect::<Vec<_>>(),
            [
                "be.news.pressConference.headlineManagerQuote",
                "be.news.pressConference.headlinePressConf"
            ]
        );
    }

    /// Given two answers with a quote and one without
    /// When the conference is held
    /// Then the article keeps both quotes, in the order given: the screen lists them all
    #[test]
    fn the_article_keeps_every_quote_given() {
        let mut game = game_after_a_match();

        apply_press_conference(&mut game, &quotes(&["First.", "", "Second."])).unwrap();

        let stored = &game.news[0].i18n_params["quotesData"];
        let quotes: serde_json::Value = serde_json::from_str(stored).expect("a list of quotes");
        assert_eq!(
            quotes,
            serde_json::json!([{ "fallback": "First." }, { "fallback": "Second." }])
        );
    }

    /// The first quote alone is the article's `quote`; the number of them picks the wording.
    #[test]
    fn the_article_wording_follows_the_number_of_quotes() {
        let mut none = game_after_a_match();
        apply_press_conference(&mut none, &[quoted("")]).unwrap();
        assert_eq!(body_key_of(&none), "be.news.pressConference.bodyNone");

        let mut one = game_after_a_match();
        apply_press_conference(&mut one, &[quoted("We go again.")]).unwrap();
        assert_eq!(body_key_of(&one), "be.news.pressConference.bodySingle");

        let mut many = game_after_a_match();
        apply_press_conference(&mut many, &quotes(&["First.", "Second."])).unwrap();
        assert_eq!(body_key_of(&many), "be.news.pressConference.bodyMultiple");
    }

    #[test]
    fn the_article_quotes_the_first_answer_given() {
        let mut game = game_after_a_match();

        apply_press_conference(&mut game, &quotes(&["First.", "Second."])).unwrap();

        assert_eq!(
            game.news[0].i18n_params.get("quote").map(String::as_str),
            Some("First.")
        );
    }

    #[test]
    fn the_outcome_reports_the_match_it_covered() {
        let mut game = game_after_a_match();

        let outcome =
            apply_press_conference(&mut game, &[answer("mood", "confident", "")]).unwrap();

        assert_eq!(outcome.home_team_name, "Test FC");
        assert_eq!(outcome.away_team_name, "Rival FC");
        assert_eq!(outcome.home_score, 2);
        assert_eq!(outcome.away_score, 1);
    }

    /// A cup tie is a match the manager is asked about. It lives in its own `League` entry, so a
    /// lookup that reads only the legacy `game.league` mirror reports the previous *league* game
    /// instead — the wrong scoreline, filed into a news article the player reads.
    #[test]
    fn the_conference_covers_the_last_match_played_not_the_last_league_match() {
        let mut game = game_after_a_match();
        let cup_tie = domain::league::Fixture {
            id: "cup1".to_string(),
            matchday: 1,
            // The day after the league fixture in `game_after_a_match`.
            date: "2026-03-14".to_string(),
            home_team_id: "team2".to_string(),
            away_team_id: "team1".to_string(),
            competition: domain::league::FixtureCompetition::Cup,
            status: domain::league::FixtureStatus::Completed,
            result: Some(domain::league::MatchResult {
                home_goals: 0,
                away_goals: 3,
                ..Default::default()
            }),
            ..Default::default()
        };
        game.competitions.push(domain::league::League {
            id: "cup".to_string(),
            name: "Test Cup".to_string(),
            season: 1,
            kind: domain::league::CompetitionType::Cup,
            fixtures: vec![cup_tie],
            ..Default::default()
        });

        let outcome =
            apply_press_conference(&mut game, &[answer("mood", "confident", "")]).unwrap();

        assert_eq!(outcome.home_team_name, "Rival FC");
        assert_eq!(outcome.away_team_name, "Test FC");
        assert_eq!(outcome.home_score, 0);
        assert_eq!(outcome.away_score, 3);
    }

    /// A `player_focus` answer used to resolve its id against every player in the world, so
    /// praising the striker who had just knocked you out lifted *his* morale by five.
    #[test]
    fn praising_a_player_from_another_club_is_rejected() {
        let mut game = game_after_a_match();

        let result = apply_press_conference(&mut game, &[answer("player_focus", "praise", "p3")]);

        assert_eq!(result.unwrap_err(), "be.error.playerNotInSquad");
        assert!(game.players.iter().all(|p| p.morale == 50));
        assert!(game.news.is_empty());
    }

    /// The same rule for an id that only decorates the article: a player the user does not manage
    /// has no business in the conference's player list either.
    #[test]
    fn mentioning_a_player_from_another_club_is_rejected() {
        let mut game = game_after_a_match();

        let result = apply_press_conference(&mut game, &[answer("mood", "confident", "p3")]);

        assert_eq!(result.unwrap_err(), "be.error.playerNotInSquad");
        assert!(game.players.iter().all(|p| p.morale == 50));
        assert!(game.news.is_empty());
    }

    #[test]
    fn an_unknown_player_id_is_rejected() {
        let mut game = game_after_a_match();

        let result =
            apply_press_conference(&mut game, &[answer("player_focus", "praise", "nobody")]);

        assert_eq!(result.unwrap_err(), "be.error.playerNotInSquad");
        assert!(game.news.is_empty());
    }

    #[test]
    fn the_outcome_counts_the_players_that_moved() {
        let mut game = game_after_a_match();

        let outcome =
            apply_press_conference(&mut game, &[answer("mood", "confident", "")]).unwrap();

        squad_lift(outcome.morale_delta);
        assert_eq!(outcome.squad_players_moved, 2);
        assert_eq!(outcome.squad_size, 2);
    }

    /// Morale clamps at 100. A squad already there absorbs the whole delta, and the old report
    /// still announced "+3" — telling the caller its praise had worked when nobody had moved.
    #[test]
    fn a_squad_already_at_maximum_morale_reports_nobody_moved() {
        let mut game = game_after_a_match();
        for player in game.players.iter_mut() {
            if player.team_id.as_deref() == Some("team1") {
                player.morale = 100;
            }
        }

        let outcome =
            apply_press_conference(&mut game, &[answer("mood", "confident", "")]).unwrap();

        squad_lift(outcome.morale_delta);
        assert_eq!(outcome.squad_players_moved, 0);
        assert_eq!(outcome.squad_size, 2);
    }

    /// The mirror of the case above: `deflect` on a player question can leave the squad where it
    /// was and still move the named player, so "no change" would be just as wrong.
    #[test]
    fn a_zero_squad_delta_still_reports_the_player_that_moved() {
        let (outcome, morale) = (0..500)
            .map(|seed| {
                let mut game = game_after_a_match();
                game.seed = seed;
                let outcome =
                    apply_press_conference(&mut game, &[answer("player_focus", "deflect", "p1")])
                        .unwrap();
                let p1 = game.players.iter().find(|p| p.id == "p1").unwrap();
                (outcome, p1.morale)
            })
            .find(|(outcome, morale)| outcome.morale_delta == 0 && *morale != 50)
            .expect("a third of the draws leave the squad alone");

        assert_eq!(outcome.squad_players_moved, 1, "morale {morale}");
    }

    fn outcome_with(
        squad_morale_delta: i16,
        squad_players_moved: usize,
    ) -> PressConferenceComplete {
        PressConferenceComplete {
            squad_morale_delta,
            squad_players_moved,
            squad_size: 24,
            home_team_name: "Test FC".to_string(),
            away_team_name: "Rival FC".to_string(),
            home_score: 2,
            away_score: 1,
        }
    }

    #[test]
    fn the_report_never_claims_a_change_that_did_not_happen() {
        assert!(outcome_with(3, 18)
            .to_string()
            .contains("📈 Squad morale +3: 18 of 24"));
        assert!(outcome_with(-2, 24)
            .to_string()
            .contains("📉 Squad morale -2: 24 of 24"));
        // A delta the squad absorbed whole must not read as a rise.
        assert!(outcome_with(3, 0)
            .to_string()
            .contains("➡️ Squad morale +3: 0 of 24"));
        // And a flat squad delta must not read as nothing happening.
        assert!(outcome_with(0, 1)
            .to_string()
            .contains("➡️ Squad morale +0: 1 of 24"));
    }

    /// A league fixture today between team1 (home) and team2, sixteen a side, with the user
    /// managing `user_team` if it names one.
    fn game_before_a_match(user_team: Option<&str>) -> ofm_core::game::Game {
        let clock = ofm_core::clock::GameClock::new(Day::from_ymd(2026, 3, 14).unwrap().noon());
        let mut manager = domain::manager::Manager::new(
            "mgr1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        if let Some(team_id) = user_team {
            manager.hire(team_id.to_string());
        }
        let players = ["team1", "team2"]
            .into_iter()
            .flat_map(|team_id| {
                (0..16).map(move |index| player(&format!("{team_id}_p{index}"), team_id))
            })
            .collect();
        let fixture = domain::league::Fixture {
            id: "fix1".to_string(),
            matchday: 1,
            date: "2026-03-14".to_string(),
            home_team_id: "team1".to_string(),
            away_team_id: "team2".to_string(),
            competition: domain::league::FixtureCompetition::League,
            status: domain::league::FixtureStatus::Scheduled,
            ..Default::default()
        };
        let league = domain::league::League {
            id: "league1".to_string(),
            name: "Test League".to_string(),
            season: 1,
            fixtures: vec![fixture],
            ..Default::default()
        };
        let mut game = ofm_core::game::Game::new(
            clock,
            manager,
            vec![team("team1", "Test FC"), team("team2", "Rival FC")],
            players,
            vec![],
            vec![],
        );
        game.competitions.push(league);
        game.promote_legacy_league();
        game
    }

    fn assert_next_weeks_match_is_refused(competition: Option<String>, fixture: Option<String>) {
        use crate::commands::game_json::active_game_json;

        let mut game = game_before_a_match(Some("team1"));
        game.competitions[0].fixtures[0].date = "2026-03-21".into();
        game.sync_legacy_league();
        let app = McpTestApp::with_game(game);
        let state = &app.ctx.state_manager;
        let before = active_game_json(state);
        let stats = app.stats();
        // There is no fixture 1. With IDs, using the raw index would give a different error.
        let index = if fixture.is_some() { 1 } else { 0 };
        let result = match_start(
            Arc::clone(&app.ctx),
            index,
            "spectator".into(),
            None,
            competition,
            fixture,
        );
        let error = result.expect_err("next week's fixture must be refused");
        assert_eq!(error, "be.error.liveMatch.fixtureNotToday");
        assert_eq!(active_game_json(state), before);
        assert_eq!(state.get_game(|game| game.day_start.is_none()), Some(true));
        assert_eq!(app.stats(), stats);
        assert!(state.with_live_match(|_| ()).is_none());
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given a match a week away, when the agent selects its index, then nothing starts or changes.
    #[test]
    fn an_agent_cannot_start_next_weeks_match_by_index() {
        assert_next_weeks_match_is_refused(None, None);
    }

    /// Given a match a week away, when the agent names both IDs, then nothing starts or changes.
    #[test]
    fn an_agent_cannot_start_next_weeks_match_by_id() {
        assert_next_weeks_match_is_refused(Some("league1".into()), Some("fix1".into()));
    }

    fn assert_another_clubs_match_is_refused(competition: Option<String>, fixture: Option<String>) {
        use crate::commands::game_json::active_game_json;

        let mut game = game_before_a_match(Some("team1"));
        let mut other = game.competitions[0].fixtures[0].clone();
        other.id = "fix2".into();
        other.home_team_id = "team3".into();
        other.away_team_id = "team4".into();
        game.competitions[0].fixtures.push(other);
        game.sync_legacy_league();
        let app = McpTestApp::with_game(game);
        let state = &app.ctx.state_manager;
        let before = active_game_json(state);
        let stats = app.stats();
        // With IDs the index points at my own match, so only the IDs can cause the refusal.
        let index = if fixture.is_some() { 0 } else { 1 };
        let result = match_start(
            Arc::clone(&app.ctx),
            index,
            "spectator".into(),
            None,
            competition,
            fixture,
        );
        let error = result.expect_err("another club's fixture must be refused");
        assert_eq!(error, "be.error.liveMatch.notYourMatch");
        assert_eq!(active_game_json(state), before);
        assert_eq!(app.stats(), stats);
        assert!(state.with_live_match(|_| ()).is_none());
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given my club's match today, when the agent picks another club's index, then nothing starts or changes.
    #[test]
    fn an_agent_cannot_start_another_clubs_match_by_index() {
        assert_another_clubs_match_is_refused(None, None);
    }

    /// Given my club's match today, when the agent names another club's IDs, then nothing starts or changes.
    #[test]
    fn an_agent_cannot_start_another_clubs_match_by_id() {
        assert_another_clubs_match_is_refused(Some("league1".into()), Some("fix2".into()));
    }

    /// Given an open match that turns out not to be today's, when the agent finishes it,
    /// then the result is refused, the match is closed and the screens are told once.
    #[test]
    fn closing_a_wrong_day_match_is_announced_although_its_result_is_refused() {
        let app = McpTestApp::with_game(game_before_a_match(Some("team1")));
        let state = &app.ctx.state_manager;
        match_start(Arc::clone(&app.ctx), 0, "instant".into(), None, None, None)
            .expect("today's fixture starts");
        state.update_game(|game| {
            game.competitions[0].fixtures[0].date = "2026-03-21".into();
            game.sync_legacy_league();
        });
        let announced = app.changes_announced();

        let error = match_finish(Arc::clone(&app.ctx)).err();
        assert_eq!(error.as_deref(), Some("be.error.liveMatch.fixtureNotToday"));
        assert!(state.with_live_match(|_| ()).is_none());
        assert_eq!(app.changes_announced(), announced + 1);
    }

    /// Given a day already begun, when an agent starts today's fixture in any mode,
    /// then the selected match opens in that mode.
    #[test]
    fn an_agent_can_start_todays_match_in_every_mode_after_the_day_begins() {
        use ofm_core::live_match_manager::MatchMode;

        for (mode, expected) in [
            ("live", MatchMode::Live),
            ("spectator", MatchMode::Spectator),
            ("instant", MatchMode::Instant),
        ] {
            let mut game = game_before_a_match(Some("team1"));
            ofm_core::turn::begin_day(&mut game);
            let app = McpTestApp::with_game(game);
            let started = match_start(Arc::clone(&app.ctx), 0, mode.into(), None, None, None)
                .expect("today's fixture starts");
            assert_eq!(started.mode, mode);
            let session = app.ctx.state_manager.take_live_match().expect("open match");
            assert_eq!(session.fixture_id, "fix1");
            assert_eq!(session.mode, expected);
        }
    }

    /// The match as the user sees it at the start of its shootout, before the first kick.
    fn snapshot_at_the_shootout(user_team: Option<&str>) -> engine::MatchSnapshot {
        session_at_the_shootout(user_team).snapshot()
    }

    /// The match itself at the start of its shootout, before the first kick.
    fn session_at_the_shootout(
        user_team: Option<&str>,
    ) -> ofm_core::live_match_manager::LiveMatchSession {
        let game = game_before_a_match(user_team);
        let mut session = ofm_core::live_match_manager::create_live_match(
            &game,
            0,
            ofm_core::live_match_manager::MatchMode::Live,
            true,
        )
        .expect("the fixture starts");
        while session.match_state.phase() != engine::MatchPhase::PenaltyShootout {
            assert!(!session.is_finished(), "the match ended with no shootout");
            if matches!(
                session.match_state.phase(),
                engine::MatchPhase::FullTime | engine::MatchPhase::ExtraTimeEnd
            ) {
                session.match_state.test_set_score(0, 0);
            }
            let order = session
                .user_side
                .and_then(|side| session.match_state.order_a_stand_in(side));
            if let Some(order) = order {
                session.apply_command(order).unwrap();
            }
            session.step().unwrap();
        }
        session
    }

    /// Given the agent's club at the start of a shootout,
    /// When the agent reads the match snapshot,
    /// Then it lists the agent's own players in their kicking order, by name, and how many
    /// of them kick.
    #[test]
    fn an_agents_snapshot_lists_its_own_shootout_order() {
        let snapshot = snapshot_at_the_shootout(Some("team1"));
        let engine_order = snapshot
            .penalty_shootout
            .as_ref()
            .and_then(|shootout| shootout.home_order.clone())
            .expect("the session shows the user's own order");

        let order = snapshot_view(&snapshot, Some(engine::Side::Home))
            .shootout_order
            .expect("the agent sees its own order");

        let listed: Vec<&str> = order
            .players
            .iter()
            .map(|kicker| kicker.player_id.as_str())
            .collect();
        let expected: Vec<&str> = engine_order.player_ids.iter().map(String::as_str).collect();
        assert_eq!(listed, expected);
        assert!(
            order
                .players
                .iter()
                .all(|kicker| kicker.player_id.starts_with("team1_")
                    && kicker.name == kicker.player_id),
            "only the agent's own players, each by name: {:?}",
            order.players
        );
        assert_eq!(order.kickers, engine_order.kickers);
    }

    /// Given the agent's club at the start of a shootout,
    /// When the agent reads the match snapshot,
    /// Then possession is given as shares that add up to one, and its order can still be
    /// changed.
    #[test]
    fn an_agents_snapshot_gives_possession_as_shares_and_a_changeable_order() {
        let view = snapshot_view(
            &snapshot_at_the_shootout(Some("team1")),
            Some(engine::Side::Home),
        );
        assert!(
            (0.0..=1.0).contains(&view.home_possession),
            "{}",
            view.home_possession
        );
        assert!((view.home_possession + view.away_possession - 1.0).abs() < 1e-9);
        assert!(
            view.shootout_order
                .expect("the agent's own order")
                .changeable
        );
    }

    /// Given a match between two clubs the agent does not manage, at the start of its shootout,
    /// When the agent reads the match snapshot,
    /// Then it shows no shootout order at all.
    #[test]
    fn an_agent_watching_two_other_clubs_sees_no_shootout_order() {
        let snapshot = snapshot_at_the_shootout(None);
        assert_eq!(snapshot_view(&snapshot, None).shootout_order, None);
    }

    /// The agent's club at home in a live match under way.
    fn app_in_a_live_match() -> McpTestApp {
        let app = McpTestApp::with_game(game_before_a_match(Some("team1")));
        match_start(Arc::clone(&app.ctx), 0, "live".into(), None, None, None)
            .expect("today's fixture starts");
        match_step(Arc::clone(&app.ctx), 1).expect("the match kicks off");
        app
    }

    /// Sends the goalkeeper of the agent's side off: his id.
    fn send_off_the_agents_goalkeeper(app: &McpTestApp) -> String {
        app.ctx
            .state_manager
            .with_live_match(|session| {
                let players = &session.match_state.team(engine::Side::Home).players;
                let keeper = players
                    .iter()
                    .find(|player| player.position == engine::Position::Goalkeeper)
                    .expect("the side has a goalkeeper")
                    .id
                    .clone();
                session.match_state.test_send_off(&keeper);
                keeper
            })
            .expect("a live match")
    }

    /// Given the agent's goalkeeper sent off in a live match,
    /// When the agent steps the match, reads the snapshot, puts one of the players it lists in
    ///      goal and steps again,
    /// Then the first step is refused, the snapshot says the goal is empty, and the match goes on.
    #[test]
    fn an_agent_fills_its_empty_goal_and_plays_on() {
        let app = app_in_a_live_match();
        let keeper = send_off_the_agents_goalkeeper(&app);

        let refused = match_step(Arc::clone(&app.ctx), 5).err();
        assert_eq!(refused.as_deref(), Some("be.error.liveMatch.noKeeper"));
        let empty = match_snapshot(Arc::clone(&app.ctx))
            .expect("a match is on")
            .empty_goal
            .expect("the goal is empty");
        assert_eq!(empty.on_the_pitch, 10);
        assert_eq!(empty.lost[0].player_id, keeper);
        let stand_in = &empty.can_go_in_goal[0].player_id;
        let order = format!(
            r#"{{"PutInGoal":{{"side":"{}","player_id":"{stand_in}"}}}}"#,
            empty.side
        );
        match_command(Arc::clone(&app.ctx), order).expect("he goes in goal");

        assert!(match_step(Arc::clone(&app.ctx), 1).is_ok());
        let after = match_snapshot(Arc::clone(&app.ctx)).expect("a match is on");
        assert_eq!(after.empty_goal, None);
    }

    /// Given the agent's goal empty after its goalkeeper was sent off, and a penalty waiting for
    ///       the other side, for the agent's own or for nobody,
    /// When the agent is told of the step that ended with it, and reads the match snapshot,
    /// Then both say that whoever goes in goal faces a penalty, only when the other side takes it.
    #[test]
    fn an_agent_is_told_of_a_penalty_waiting_for_its_empty_goal() {
        use engine::Side;
        let app = app_in_a_live_match();
        let keeper = send_off_the_agents_goalkeeper(&app);
        let mut snapshot = app
            .ctx
            .state_manager
            .with_live_match(|session| session.snapshot())
            .expect("a live match");
        let incidents = [engine::MatchIncident {
            kind: engine::IncidentKind::SentOff,
            player_id: keeper,
        }];

        for (kicker, faces_it) in [
            (Some(Side::Away), true),
            (Some(Side::Home), false),
            (None, false),
        ] {
            snapshot.penalty_to_take = kicker;
            let told = stopped_for(&snapshot, Some(Side::Home), &incidents)
                .expect("the step stopped for the goalkeeper");
            let read = snapshot_view(&snapshot, Some(Side::Home))
                .empty_goal
                .expect("the goal is empty");

            assert_eq!(told.faces_penalty, faces_it, "{kicker:?}");
            assert_eq!(read.faces_penalty, faces_it, "{kicker:?}");
        }
    }

    /// Given a player of each side off the pitch, one sent off and one injured,
    /// When the agent reads the snapshot,
    /// Then it lists both with their side and the reason, and nobody else.
    #[test]
    fn an_agents_snapshot_lists_who_is_off_the_pitch() {
        let app = app_in_a_live_match();
        let (sent_off, injured) = app
            .ctx
            .state_manager
            .with_live_match(|session| {
                let last_of = |side| {
                    let players = &session.match_state.team(side).players;
                    players.last().expect("a full side").id.clone()
                };
                let (home, away) = (last_of(engine::Side::Home), last_of(engine::Side::Away));
                session.match_state.test_send_off(&home);
                session
                    .match_state
                    .take_off_injured(engine::Side::Away, &away);
                (home, away)
            })
            .expect("a live match");

        let off = match_snapshot(Arc::clone(&app.ctx))
            .expect("a match is on")
            .off_the_pitch;

        let listed: Vec<(&str, &str, &str)> = off
            .iter()
            .map(|off| {
                (
                    off.side.as_str(),
                    off.player_id.as_str(),
                    off.reason.as_str(),
                )
            })
            .collect();
        assert_eq!(
            listed,
            [
                ("Home", sent_off.as_str(), "sent off"),
                ("Away", injured.as_str(), "injured"),
            ]
        );
    }

    /// Given a step that ended with one of the agent's players injured, in a match where another
    ///       of its players was sent off before,
    /// When the step is reported to the agent, and to one who only watches,
    /// Then the agent hears of the injured player alone and can play on, and the watcher of nobody.
    #[test]
    fn a_step_reports_whom_it_cost_the_agents_side() {
        let app = app_in_a_live_match();
        let (snapshot, injured) = app
            .ctx
            .state_manager
            .with_live_match(|session| {
                let players = &session.match_state.team(engine::Side::Home).players;
                let (before, now) = (players[9].id.clone(), players[10].id.clone());
                session.match_state.test_send_off(&before);
                session
                    .match_state
                    .take_off_injured(engine::Side::Home, &now);
                (session.snapshot(), now)
            })
            .expect("a live match");
        let incidents = [engine::MatchIncident {
            kind: engine::IncidentKind::SeriousInjury,
            player_id: injured.clone(),
        }];

        let told = stopped_for(&snapshot, Some(engine::Side::Home), &incidents)
            .expect("the step stopped for him");

        assert_eq!(told.lost.len(), 1);
        assert_eq!(told.lost[0].player_id, injured);
        assert!(!told.needs_keeper);
        assert!(told.can_go_in_goal.is_empty());
        assert_eq!(told.on_the_pitch, 9);
        assert!(!told.can_come_on.is_empty());
        assert_eq!(stopped_for(&snapshot, None, &incidents), None);
        assert_eq!(stopped_for(&snapshot, Some(engine::Side::Home), &[]), None);
    }

    /// A server whose agent manages `user_team` in a match at the start of its shootout.
    fn app_at_the_shootout(user_team: Option<&str>) -> McpTestApp {
        let app = McpTestApp::with_game(game_before_a_match(user_team));
        app.ctx
            .state_manager
            .set_live_match(session_at_the_shootout(user_team));
        app
    }

    fn own_order_in_play(app: &McpTestApp) -> Vec<String> {
        app.ctx
            .state_manager
            .with_live_match(|session| own_shootout_order(&session.snapshot()))
            .expect("a live match")
            .expect("the agent's own order")
            .players
            .into_iter()
            .map(|kicker| kicker.player_id)
            .collect()
    }

    /// Given the agent's club at the start of a shootout
    /// When the agent sends its order reversed
    /// Then the reply and the match in play both hold the reversed order, and the screens are told
    ///      once.
    #[test]
    fn an_agent_sets_its_own_shootout_order() {
        let app = app_at_the_shootout(Some("team1"));
        let mut reversed = own_order_in_play(&app);
        reversed.reverse();

        let snapshot = match_set_shootout_order(Arc::clone(&app.ctx), reversed.clone())
            .expect("the order is taken");

        let replied: Vec<String> = snapshot
            .shootout_order
            .expect("the agent's own order")
            .players
            .into_iter()
            .map(|kicker| kicker.player_id)
            .collect();
        assert_eq!(replied, reversed);
        assert_eq!(own_order_in_play(&app), reversed);
        assert_eq!(app.changes_announced(), 1);
    }

    /// Given the agent's club at the start of a shootout
    /// When the agent sends an order that leaves a player out
    /// Then it is refused, the order in play stays and the screens are not told.
    #[test]
    fn a_shootout_order_missing_a_player_is_refused() {
        let app = app_at_the_shootout(Some("team1"));
        let before = own_order_in_play(&app);

        let refused = match_set_shootout_order(Arc::clone(&app.ctx), before[1..].to_vec());

        assert_eq!(
            refused.err().as_deref(),
            Some("be.error.liveMatch.shootoutOrderNotEligible")
        );
        assert_eq!(own_order_in_play(&app), before);
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given an agent watching two other clubs' shootout
    /// When it sends an order
    /// Then it is refused: no side is its own.
    #[test]
    fn an_agent_watching_cannot_set_a_shootout_order() {
        let app = app_at_the_shootout(None);

        let refused = match_set_shootout_order(Arc::clone(&app.ctx), vec!["team1_p0".to_string()]);

        assert_eq!(
            refused.err().as_deref(),
            Some("be.error.liveMatch.shootoutOrderNotYourSide")
        );
    }

    /// Given no live match
    /// When an agent sends a shootout order
    /// Then it is told no match is in progress.
    #[test]
    fn a_shootout_order_needs_a_live_match() {
        let app = McpTestApp::with_game(game_before_a_match(Some("team1")));

        let refused = match_set_shootout_order(Arc::clone(&app.ctx), vec![]);

        assert_eq!(refused.err().as_deref(), Some("be.error.noActiveLiveMatch"));
    }
}
