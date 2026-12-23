//! MCP tool implementations: live match and match interaction tools.

use std::sync::Arc;

use ofm_core::morale::apply_morale_change;

use crate::application::press_conference::{
    first_player_outside_squad, last_completed_match, todays_article_id,
};
use mcp_results::live_match::{
    CommandApplied, LiveMatchStarted, MatchAdvanced, MatchEventLine, MatchFinished, MatchSnapshot,
    MoraleChange, PressConferenceComplete, RoundScore, ShootoutKicker, ShootoutOrder,
    TeamTalkApplied,
};

use crate::mcp_server::context::McpContext;

fn event_line(event: &engine::MatchEvent) -> MatchEventLine {
    MatchEventLine {
        minute: event.minute,
        side: match event.side {
            engine::Side::Home => "Home",
            engine::Side::Away => "Away",
        }
        .to_string(),
        event: format!("{:?}", event.event_type),
        player_id: event.player_id.clone(),
    }
}

/// Start a live match for a given fixture index.
/// mode: "live" | "spectator" | "instant"
pub fn match_start(
    ctx: Arc<McpContext>,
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
pub fn match_step(ctx: Arc<McpContext>, minutes: u16) -> Result<MatchAdvanced, String> {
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
    let snapshot = crate::application::live_match::get_match_snapshot(&ctx.state_manager)?;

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
    })
}

/// Apply a match command (substitution, tactic change, set piece taker, etc.)
pub fn match_command(ctx: Arc<McpContext>, command_json: String) -> Result<CommandApplied, String> {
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
pub fn match_snapshot(ctx: Arc<McpContext>) -> Result<MatchSnapshot, String> {
    let snapshot = crate::application::live_match::get_match_snapshot(&ctx.state_manager)?;
    Ok(snapshot_view(&snapshot))
}

/// Set the order the agent's own side takes its shootout kicks in. The agent never names a
/// side, so it can only ever set its own.
pub fn match_set_shootout_order<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    player_ids: Vec<String>,
) -> Result<MatchSnapshot, String> {
    let snapshot = ctx
        .state_manager
        .with_live_match(|session| {
            session.set_own_shootout_order(player_ids)?;
            Ok::<engine::MatchSnapshot, String>(session.snapshot())
        })
        .ok_or_else(|| "be.error.noActiveLiveMatch".to_string())??;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(snapshot_view(&snapshot))
}

fn snapshot_view(snapshot: &engine::MatchSnapshot) -> MatchSnapshot {
    MatchSnapshot {
        minute: snapshot.current_minute,
        home_score: snapshot.home_score,
        away_score: snapshot.away_score,
        phase: format!("{:?}", snapshot.phase),
        // The engine counts possession in percent; the agent's view, and its Display, in shares.
        home_possession: snapshot.home_possession_pct / 100.0,
        away_possession: snapshot.away_possession_pct / 100.0,
        shootout_order: own_shootout_order(snapshot),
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
pub fn match_finish(ctx: Arc<McpContext>) -> Result<MatchFinished, String> {
    let response = crate::application::live_match::finish_live_match(
        &ctx.state_manager,
        ofm_core::state::Career::Active,
    )?;

    {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }

    Ok(MatchFinished {
        date: response
            .game
            .clock
            .current_date
            .format("%d %B %Y")
            .to_string(),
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
pub fn match_team_talk(ctx: Arc<McpContext>, tone: String) -> Result<TeamTalkApplied, String> {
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

/// One press conference answer, as the agent submits it.
#[derive(serde::Deserialize)]
struct PressAnswer {
    question_id: String,
    response_id: String,
    response_text: String,
    #[serde(default)]
    player_id: String,
}

/// Applies a press conference to the game — individual morale, squad morale, and the news article.
///
/// Every failure is resolved before the first mutation. `update_game` cannot roll back a closure
/// that returns `Err`, so a check placed after a morale change would leave the squad's mood moved
/// with no article to explain it.
fn apply_press_conference(
    game: &mut ofm_core::game::Game,
    answers: &[PressAnswer],
) -> Result<PressConferenceComplete, String> {
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();

    // One conference per game day.
    let (article_id, already_held) = todays_article_id(game);
    if already_held {
        return Err("be.error.liveMatch.pressConferenceAlreadyHeld".to_string());
    }

    // Derive user team and last match result from game state
    let user_team_id = game
        .manager
        .team_id
        .clone()
        .ok_or("No team assigned to manager")?;
    let user_team_name = game
        .teams
        .iter()
        .find(|t| t.id == user_team_id)
        .map(|t| t.name.clone())
        .unwrap_or_else(|| user_team_id.clone());

    // Every named player must be one the user actually manages, checked before anything moves.
    let outsider = first_player_outside_squad(
        game,
        &user_team_id,
        answers.iter().map(|answer| answer.player_id.as_str()),
    );
    if let Some(id) = outsider {
        return Err(format!("Player {} is not in your squad.", id));
    }

    // The match the conference is about — the last one played in any competition, not the last
    // league match. Copied out of the borrow so the morale loops below can take `game` mutably.
    let (home_team_id, away_team_id, home_score, away_score) =
        last_completed_match(game, &user_team_id).ok_or("be.error.liveMatch.noCompletedMatch")?;

    let team_name = |id: &str| {
        game.teams
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let home_team_name = team_name(&home_team_id);
    let away_team_name = team_name(&away_team_id);

    // The squad's morale before anything moves, so the outcome can report what changed rather
    // than what was asked for. Both effects below clamp to 10..=100, so a squad already at the
    // ceiling absorbs a "+3" whole — reporting the nominal delta would tell the caller its praise
    // landed when not one player moved. Indices are stable: nothing here adds or removes players.
    let squad_before: Vec<(usize, u8)> = game
        .players
        .iter()
        .enumerate()
        .filter(|(_, p)| p.team_id.as_deref() == Some(&user_team_id))
        .map(|(index, p)| (index, p.morale))
        .collect();

    let mut morale_delta: i16 = 0;
    let mut mentioned_player_ids: Vec<String> = Vec::new();
    // Only the first quote is ever rendered; the rest only decide singular vs plural wording.
    let mut first_quote: Option<String> = None;
    let mut quote_count: usize = 0;

    // Past this point nothing returns `Err` — see the note above.
    for answer in answers {
        if !answer.response_text.is_empty() {
            quote_count += 1;
            first_quote.get_or_insert_with(|| answer.response_text.clone());
        }
        if !answer.player_id.is_empty() {
            mentioned_player_ids.push(answer.player_id.clone());
        }

        let rid = answer.response_id.as_str();
        // Saturating, because the answer list is agent-supplied and unbounded. Plain `+=` on an
        // i16 overflows after roughly 10,900 positive answers, and this loop runs while the game
        // mutex is held — a panic here would poison it and take the session down, after some
        // morale had already moved. The final clamp to ±8 puts the saturation point out of reach
        // for any input that is not already nonsense.
        match rid {
            "humble" | "fair" | "positive" | "focused" | "grateful" | "patience" | "appreciate"
            | "understand" => morale_delta = morale_delta.saturating_add(2),
            "confident" | "ambitious" | "shared" => morale_delta = morale_delta.saturating_add(3),
            // Deliberately neutral rather than unhandled.
            "defiant" | "frustrated" => {}
            "curt" | "evasive" => morale_delta = morale_delta.saturating_sub(1),
            "accept" | "detailed" | "apologize" => morale_delta = morale_delta.saturating_add(1),
            "deflect" => {}
            "praise" => morale_delta = morale_delta.saturating_add(4),
            "demanding" => morale_delta = morale_delta.saturating_add(1),
            _ => {}
        }

        if answer.question_id == "player_focus" && !answer.player_id.is_empty() {
            let player_delta: i16 = match rid {
                "praise" => 5,
                "demanding" => 0,
                "deflect" => -1,
                _ => 2,
            };
            if let Some(p) = game.players.iter_mut().find(|p| p.id == answer.player_id) {
                p.morale = apply_morale_change(p.morale, player_delta);
            }
        }
    }

    morale_delta = morale_delta.clamp(-8, 8);
    if morale_delta != 0 {
        for p in game.players.iter_mut() {
            if p.team_id.as_deref() == Some(&user_team_id) {
                p.morale = apply_morale_change(p.morale, morale_delta);
            }
        }
    }

    let squad_players_moved = squad_before
        .iter()
        .filter(|(index, before)| game.players[*index].morale != *before)
        .count();

    let result_str = format!(
        "{} {} - {} {}",
        home_team_name, home_score, away_score, away_team_name
    );
    let headline_key = if quote_count == 0 {
        "be.news.pressConference.headlinePostMatch"
    } else {
        "be.news.pressConference.headlineManagerQuote"
    };
    let body_key = if quote_count > 1 {
        "be.news.pressConference.bodyMultiple"
    } else if quote_count == 1 {
        "be.news.pressConference.bodySingle"
    } else {
        "be.news.pressConference.bodyNone"
    };

    let mut i18n_params = std::collections::HashMap::new();
    i18n_params.insert("team".to_string(), user_team_name);
    i18n_params.insert("result".to_string(), result_str);
    if let Some(quote) = first_quote {
        i18n_params.insert("quote".to_string(), quote.trim_matches('"').to_string());
    }

    let article = domain::news::NewsArticle::new(
        article_id,
        String::new(),
        String::new(),
        String::new(),
        today,
        domain::news::NewsCategory::MatchReport,
    )
    .with_teams(vec![user_team_id])
    .with_players(mentioned_player_ids)
    .with_i18n(headline_key, body_key, "be.source.sportsDaily", i18n_params);

    game.news.push(article);

    Ok(PressConferenceComplete {
        squad_morale_delta: morale_delta,
        squad_players_moved,
        squad_size: squad_before.len(),
        home_team_name,
        away_team_name,
        home_score,
        away_score,
    })
}

/// Rejects a request too large to walk while holding the game mutex.
///
/// Called before `press_conference_on`, deliberately: the loop it guards runs with the mutex
/// held, so the point is to refuse an oversized request *without* having taken the lock.
fn check_answer_limits(answers: &[PressAnswer]) -> Result<(), String> {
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

/// Runs a press conference against the active game.
///
/// The morale it moves and the article it files are one press conference, so they go in under a
/// single lock rather than being computed against a clone that only partly makes it back.
///
/// Split from the tool wrapper so the write-back itself is reachable from a test: the wrapper
/// needs a Tauri `AppHandle`, this needs only a `StateManager`. Testing `apply_press_conference`
/// alone leaves the persistence — the part that actually regressed — uncovered.
fn press_conference_on(
    state: &ofm_core::state::StateManager,
    answers: &[PressAnswer],
) -> Result<PressConferenceComplete, String> {
    state.update_game_for(ofm_core::state::Career::Active, |game| {
        apply_press_conference(game, answers)
    })?
}

/// Submit press conference answers after a match.
/// Derives team names, scores, and user team from the current game state
/// to prevent fabrication of match results.
pub fn match_press_conference(
    ctx: Arc<McpContext>,
    answers_json: String,
) -> Result<PressConferenceComplete, String> {
    let answers: Vec<PressAnswer> =
        serde_json::from_str(&answers_json).map_err(|e| format!("Invalid answers JSON: {}", e))?;

    check_answer_limits(&answers)?;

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
    use crate::mcp_server::tools_impl::testkit::McpTestApp;
    use chrono::TimeZone;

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
        let clock = ofm_core::clock::GameClock::new(
            chrono::Utc.with_ymd_and_hms(2026, 3, 14, 12, 0, 0).unwrap(),
        );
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

    fn answer(question_id: &str, response_id: &str, player_id: &str) -> PressAnswer {
        PressAnswer {
            question_id: question_id.to_string(),
            response_id: response_id.to_string(),
            response_text: "We go again.".to_string(),
            player_id: player_id.to_string(),
        }
    }

    /// The regression this module exists for: morale used to be applied to a clone of the game
    /// that was then thrown away, so only the news article survived the tool call.
    #[test]
    fn squad_morale_survives_the_press_conference() {
        let mut game = game_after_a_match();

        let outcome = apply_press_conference(&mut game, &[answer("mood", "confident", "")])
            .expect("the user team has a completed fixture");

        assert_eq!(outcome.squad_morale_delta, 3);
        let moved: Vec<u8> = game
            .players
            .iter()
            .filter(|p| p.team_id.as_deref() == Some("team1"))
            .map(|p| p.morale)
            .collect();
        assert_eq!(
            moved,
            vec![53, 53],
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

        apply_press_conference(&mut game, &[answer("player_focus", "praise", "p1")]).unwrap();

        let named = game.players.iter().find(|p| p.id == "p1").unwrap();
        let unnamed = game.players.iter().find(|p| p.id == "p2").unwrap();
        assert_eq!(named.morale, 59, "50 + 5 individual + 4 squad-wide");
        assert_eq!(unnamed.morale, 54, "50 + 4 squad-wide");
    }

    /// Given the user's squad at morale 3, below the floor of 10 that bad news stops at
    /// When a confident answer lifts the squad by 3
    /// Then each player ends at 6, not at 10
    #[test]
    fn good_press_lifts_a_very_unhappy_squad_by_what_it_is_worth() {
        let mut game = game_after_a_match();
        for player in game
            .players
            .iter_mut()
            .filter(|p| p.team_id.as_deref() == Some("team1"))
        {
            player.morale = 3;
        }

        apply_press_conference(&mut game, &[answer("mood", "confident", "")]).unwrap();

        let squad: Vec<u8> = game
            .players
            .iter()
            .filter(|p| p.team_id.as_deref() == Some("team1"))
            .map(|p| p.morale)
            .collect();
        assert_eq!(squad, vec![6, 6]);
    }

    /// Given a player at morale 3
    /// When the manager deflects a question about him, which costs him 1 and the squad nothing
    /// Then he stays at 3: the knock is no reason to lift him to 10
    #[test]
    fn deflecting_a_question_about_a_very_unhappy_player_never_lifts_him() {
        let mut game = game_after_a_match();
        game.players
            .iter_mut()
            .find(|p| p.id == "p1")
            .unwrap()
            .morale = 3;

        apply_press_conference(&mut game, &[answer("player_focus", "deflect", "p1")]).unwrap();

        assert_eq!(
            game.players.iter().find(|p| p.id == "p1").unwrap().morale,
            3
        );
    }

    #[test]
    fn the_conference_files_one_news_article() {
        let mut game = game_after_a_match();

        apply_press_conference(&mut game, &[answer("mood", "confident", "")]).unwrap();

        assert_eq!(game.news.len(), 1);
        assert_eq!(game.news[0].id, "press_conf_2026-03-14");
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
        let answers: Vec<PressAnswer> = (0..20_000)
            .map(|_| answer("mood", "confident", ""))
            .collect();

        let outcome = apply_press_conference(&mut game, &answers)
            .expect("a long answer list is still a valid conference");

        assert_eq!(
            outcome.squad_morale_delta, 8,
            "clamped, not wrapped negative"
        );
        assert!(game.players.iter().all(|p| p.morale <= 100));
    }

    /// A second conference on the same day would file an article sharing the first one's id — the
    /// id the news list keys on — and re-apply the squad delta.
    #[test]
    fn a_second_conference_on_the_same_day_is_rejected() {
        let mut game = game_after_a_match();
        apply_press_conference(&mut game, &[answer("mood", "confident", "")]).unwrap();

        let result = apply_press_conference(&mut game, &[answer("mood", "confident", "")]);

        assert!(result.is_err());
        assert_eq!(game.news.len(), 1, "no second article");
        assert!(
            game.players
                .iter()
                .filter(|p| p.team_id.as_deref() == Some("team1"))
                .all(|p| p.morale == 53),
            "morale must not stack on a rejected repeat"
        );
    }

    /// The guard is keyed on the game date, so advancing the clock allows another one.
    #[test]
    fn the_next_day_allows_another_conference() {
        let mut game = game_after_a_match();
        apply_press_conference(&mut game, &[answer("mood", "confident", "")]).unwrap();

        game.clock.current_date = chrono::Utc.with_ymd_and_hms(2026, 3, 15, 12, 0, 0).unwrap();
        apply_press_conference(&mut game, &[answer("mood", "confident", "")])
            .expect("a new day is a new conference");

        assert_eq!(game.news.len(), 2);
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

        assert_eq!(outcome.squad_morale_delta, 3);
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
            vec![53, 53],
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

    fn quoted(text: &str) -> PressAnswer {
        PressAnswer {
            question_id: "mood".to_string(),
            response_id: "confident".to_string(),
            response_text: text.to_string(),
            player_id: String::new(),
        }
    }

    fn body_key_of(game: &ofm_core::game::Game) -> String {
        game.news[0]
            .body_key
            .clone()
            .expect("the article carries an i18n body key")
    }

    #[test]
    fn too_many_answers_are_refused_before_the_lock() {
        let answers: Vec<PressAnswer> = (0..MAX_PRESS_CONFERENCE_ANSWERS + 1)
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

    /// Only the first quote reaches the article, but the number of them picks the wording.
    #[test]
    fn the_article_wording_follows_the_number_of_quotes() {
        let mut none = game_after_a_match();
        apply_press_conference(&mut none, &[quoted("")]).unwrap();
        assert_eq!(body_key_of(&none), "be.news.pressConference.bodyNone");

        let mut one = game_after_a_match();
        apply_press_conference(&mut one, &[quoted("We go again.")]).unwrap();
        assert_eq!(body_key_of(&one), "be.news.pressConference.bodySingle");

        let mut many = game_after_a_match();
        apply_press_conference(&mut many, &[quoted("First."), quoted("Second.")]).unwrap();
        assert_eq!(body_key_of(&many), "be.news.pressConference.bodyMultiple");
    }

    #[test]
    fn the_article_quotes_the_first_answer_given() {
        let mut game = game_after_a_match();

        apply_press_conference(&mut game, &[quoted("First."), quoted("Second.")]).unwrap();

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

        assert_eq!(result.unwrap_err(), "Player p3 is not in your squad.");
        assert!(game.players.iter().all(|p| p.morale == 50));
        assert!(game.news.is_empty());
    }

    /// The same rule for an id that only decorates the article: a player the user does not manage
    /// has no business in the conference's player list either.
    #[test]
    fn mentioning_a_player_from_another_club_is_rejected() {
        let mut game = game_after_a_match();

        let result = apply_press_conference(&mut game, &[answer("mood", "confident", "p3")]);

        assert_eq!(result.unwrap_err(), "Player p3 is not in your squad.");
        assert!(game.players.iter().all(|p| p.morale == 50));
        assert!(game.news.is_empty());
    }

    #[test]
    fn an_unknown_player_id_is_rejected() {
        let mut game = game_after_a_match();

        let result =
            apply_press_conference(&mut game, &[answer("player_focus", "praise", "nobody")]);

        assert_eq!(result.unwrap_err(), "Player nobody is not in your squad.");
        assert!(game.news.is_empty());
    }

    #[test]
    fn the_outcome_counts_the_players_that_moved() {
        let mut game = game_after_a_match();

        let outcome =
            apply_press_conference(&mut game, &[answer("mood", "confident", "")]).unwrap();

        assert_eq!(outcome.squad_morale_delta, 3);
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

        assert_eq!(outcome.squad_morale_delta, 3);
        assert_eq!(outcome.squad_players_moved, 0);
        assert_eq!(outcome.squad_size, 2);
    }

    /// The mirror of the case above: `deflect` on a player question leaves the squad-wide delta at
    /// zero but still costs the named player a point, so "no change" would be just as wrong.
    #[test]
    fn a_zero_squad_delta_still_reports_the_player_that_moved() {
        let mut game = game_after_a_match();

        let outcome =
            apply_press_conference(&mut game, &[answer("player_focus", "deflect", "p1")]).unwrap();

        assert_eq!(outcome.squad_morale_delta, 0);
        assert_eq!(outcome.squad_players_moved, 1);
        let p1 = game.players.iter().find(|p| p.id == "p1").unwrap();
        assert_eq!(p1.morale, 49);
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
        let clock = ofm_core::clock::GameClock::new(
            chrono::Utc.with_ymd_and_hms(2026, 3, 14, 12, 0, 0).unwrap(),
        );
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
            if matches!(
                session.match_state.phase(),
                engine::MatchPhase::FullTime | engine::MatchPhase::ExtraTimeEnd
            ) {
                session.match_state.test_set_score(0, 0);
            }
            session.step();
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

        let order = snapshot_view(&snapshot)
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
        let view = snapshot_view(&snapshot_at_the_shootout(Some("team1")));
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
        assert_eq!(snapshot_view(&snapshot).shootout_order, None);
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
