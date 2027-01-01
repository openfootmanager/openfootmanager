use domain::date::Day;
use log::info;
use serde::Serialize;
use std::sync::Arc;
use tauri::State;
use ts_rs::TS;

use crate::application::auto_save;
use crate::application::dismissal::JobAtStart;
use crate::application::time_advancement::advance_time_with_mode as advance_time_with_mode_service;
pub use crate::application::time_advancement::AdvanceTimeWithModeResponse;
use crate::application::time_blockers::{stopping_blockers, TimeBlocker};
use ofm_core::advance_results::{collect_advance_results, AdvanceMatchResult};
use ofm_core::game::Game;
use ofm_core::state::{Career, StateManager};

/// How one day ended.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum OneDayOutcome {
    /// The user has a match to play that day, which did not pass.
    MatchDay { date: String },
    /// Something has to be settled first, and the day did not pass.
    Blocked {
        date: String,
        blockers: Vec<TimeBlocker>,
    },
    /// The board sacked the manager that day.
    Fired { date: String },
    /// The day passed.
    Advanced { date: String },
}

/// What advancing one day answers: how it ended and the game as it then stood.
#[derive(Debug, Clone, Serialize, TS)]
pub struct OneDayResponse {
    #[serde(flatten)]
    pub outcome: OneDayOutcome,
    pub results: Vec<AdvanceMatchResult>,
    /// Set when a weekly auto-save was due and could not be written (#1181): a key the screen shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub auto_save_error: Option<String>,
    // Written straight to the reply's text, here and in `SkipResponse`: built as a JSON tree first
    // it took some 400 MB with every match played.
    pub game: Game,
}

impl OneDayResponse {
    fn of(game: &Game, outcome: OneDayOutcome, results: Vec<AdvanceMatchResult>) -> Self {
        Self {
            outcome,
            results,
            auto_save_error: None,
            game: game.clone(),
        }
    }
}

/// How the days a skip passed ended.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum SkipOutcome {
    /// Something has to be settled before another day passes.
    Blocked {
        blockers: Vec<TimeBlocker>,
        days_skipped: u32,
    },
    /// The board sacked the manager on the way.
    Fired { days_skipped: u32 },
    /// The skip came to what it was looking for, or ran out of days.
    Arrived {
        /// The day a skip to the match day stopped on. A Continue to the next event leaves it out.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        date: Option<String>,
        days_skipped: u32,
        /// Whether a skip to the match day stopped on one, not out of days. A Continue to the next
        /// event leaves it out.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        reached_match_day: Option<bool>,
    },
}

/// What a skip answers: how it ended and the game as it then stood.
#[derive(Debug, Clone, Serialize, TS)]
pub struct SkipResponse {
    #[serde(flatten)]
    pub outcome: SkipOutcome,
    pub results: Vec<AdvanceMatchResult>,
    /// Set when a weekly auto-save was due and could not be written (#1181): a key the screen shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub auto_save_error: Option<String>,
    pub game: Game,
}

impl SkipResponse {
    /// `game` as the skip leaves it, with the matches played since `start_date`.
    fn of(game: Game, outcome: SkipOutcome, start_date: Day) -> Self {
        Self {
            outcome,
            results: collect_advance_results(&game, &start_date.to_iso()),
            auto_save_error: None,
            game,
        }
    }
}

pub fn advance_time_internal(state: &StateManager, career: Career) -> Result<Game, String> {
    let _operation = crate::application::live_session::idle_operation(state)?;
    // Process the day in place (no upfront clone of the whole world) and clone
    // only once for the response. Captures are appended after the game lock is
    // released to avoid holding two state locks at once.
    let mut captures = Vec::new();
    let advanced = state.update_game_for(career, |game| {
        info!("[cmd] advance_time: date={}", game.clock.today().to_iso());
        ofm_core::turn::process_day_with_capture(game, &mut |capture| {
            captures.push(capture);
        });
        game.clone()
    })?;

    for capture in captures {
        state.append_stats_state(capture);
    }

    Ok(advanced)
}

pub fn advance_time_with_mode_internal(
    state: &StateManager,
    career: Career,
    mode: &str,
) -> Result<AdvanceTimeWithModeResponse, String> {
    advance_time_with_mode_service(state, career, mode)
}

/// Advance time with a specific match mode.
/// mode: "live" | "spectator" | "delegate" | "instant"
/// If mode is "live" or "spectator" and there's a user match today,
/// it sets up the live match session instead of auto-simulating.
///
/// Runs on a blocking worker so the day's simulation never freezes the webview.
#[tauri::command]
pub async fn advance_time_with_mode<R: tauri::Runtime>(
    state: State<'_, Arc<StateManager>>,
    saves: State<'_, Arc<crate::SaveManagerState>>,
    app_handle: tauri::AppHandle<R>,
    mode: String,
    career_token: u64,
) -> Result<AdvanceTimeWithModeResponse, String> {
    let state = state.inner().clone();
    let saves = saves.inner().clone();
    run_off_thread(move || {
        let career = Career::Token(career_token);
        let before = auto_save::game_date(&state);
        let mut response = advance_time_with_mode_internal(&state, career, &mode)?;
        let enabled = || crate::commands::settings::auto_save_enabled(&app_handle);
        response.auto_save_error =
            auto_save::save_if_a_new_week(&state, &saves.0, enabled, before, career).error();
        Ok(response)
    })
    .await
}

#[tauri::command]
pub async fn advance_time(
    state: State<'_, Arc<StateManager>>,
    career_token: u64,
) -> Result<Game, String> {
    let state = state.inner().clone();
    run_off_thread(move || advance_time_internal(&state, Career::Token(career_token))).await
}

/// Run blocking simulation work on Tauri's blocking thread pool so the webview
/// (main) thread stays responsive while a turn is processed.
async fn run_off_thread<T, F>(work: F) -> Result<T, String>
where
    F: FnOnce() -> Result<T, String> + Send + 'static,
    T: Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|err| {
            log::error!("Simulation worker failed: {err}");
            "be.error.taskJoinFailed".to_string()
        })?
}

#[tauri::command]
pub fn check_blocking_actions(
    state: State<'_, Arc<StateManager>>,
) -> Result<Vec<TimeBlocker>, String> {
    check_blocking_actions_internal(&state)
}

/// What would stop an advance today. Read in place: the dashboard asks after every change of the
/// game, and a copy of the whole world each time would be far dearer than the answer.
pub fn check_blocking_actions_internal(state: &StateManager) -> Result<Vec<TimeBlocker>, String> {
    log::debug!("[cmd] check_blocking_actions");
    state
        .get_game(stopping_blockers)
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())
}

#[tauri::command]
pub async fn skip_to_match_day<R: tauri::Runtime>(
    state: State<'_, Arc<StateManager>>,
    saves: State<'_, Arc<crate::SaveManagerState>>,
    app_handle: tauri::AppHandle<R>,
    career_token: u64,
) -> Result<SkipResponse, String> {
    let state = state.inner().clone();
    let saves = saves.inner().clone();
    run_off_thread(move || {
        let career = Career::Token(career_token);
        let before = auto_save::game_date(&state);
        let mut response = skip_to_match_day_internal(&state, career)?;
        let enabled = || crate::commands::settings::auto_save_enabled(&app_handle);
        response.auto_save_error =
            auto_save::save_if_a_new_week(&state, &saves.0, enabled, before, career).error();
        Ok(response)
    })
    .await
}

// Both skips need the first day for the recap and a club at entry to detect a later sacking.
fn skip_start(state: &StateManager) -> Result<(String, Day), String> {
    let (team, day) = state
        .get_game(|game| (game.manager.team_id.clone(), game.clock.today()))
        .ok_or("be.error.noActiveGameSession")?;
    Ok((team.ok_or("be.error.noTeamAssigned")?, day))
}

pub fn skip_to_match_day_internal(
    state: &StateManager,
    career: Career,
) -> Result<SkipResponse, String> {
    let _operation = crate::application::live_session::idle_operation(state)?;
    let (user_team_id, start_date) = skip_start(state)?;
    info!(
        "[cmd] skip_to_match_day: start_date={}, user_team_id={}",
        start_date.to_iso(),
        user_team_id
    );

    let mut days_skipped = 0;
    for day in 0..60 {
        match skip_match_day_step(state, career, start_date, day)? {
            MatchDaySkipStep::MatchDay => break,
            MatchDaySkipStep::Terminal(response) => return Ok(*response),
            MatchDaySkipStep::Advanced => days_skipped = day + 1,
        }
    }

    let game = state
        .get_game(|g| g.clone())
        .ok_or("be.error.noActiveGameSession")?;
    info!(
        "[cmd] skip_to_match_day: arrived_after_days={}, final_date={}",
        days_skipped,
        game.clock.today().to_iso()
    );
    let outcome = SkipOutcome::Arrived {
        date: Some(game.clock.today().to_iso()),
        days_skipped,
        reached_match_day: Some(arrived_on_the_match_day(&game)),
    };
    Ok(SkipResponse::of(game, outcome, start_date))
}

enum MatchDaySkipStep {
    MatchDay,
    Terminal(Box<SkipResponse>),
    Advanced,
}

/// Process one day under the game lock so each iteration sees intervening writes.
fn skip_match_day_step(
    state: &StateManager,
    career: Career,
    start_date: Day,
    days_skipped: u32,
) -> Result<MatchDaySkipStep, String> {
    let blocked = |game: &Game, days_skipped| {
        let blockers = stopping_blockers(game);
        if blockers.is_empty() {
            return None;
        }
        info!(
            "[cmd] skip_to_match_day: blocked_after_days={}, date={}, blocker_count={}",
            days_skipped,
            game.clock.today().to_iso(),
            blockers.len()
        );
        Some(MatchDaySkipStep::Terminal(Box::new(SkipResponse::of(
            game.clone(),
            SkipOutcome::Blocked {
                blockers,
                days_skipped,
            },
            start_date,
        ))))
    };
    let mut captures = Vec::new();
    let step = state.update_game_for(career, |game| {
        let today = game.clock.today().to_iso();
        if game.user_has_scheduled_match_on(&today) {
            info!("[cmd] skip_to_match_day: found match_day={today}, days_skipped={days_skipped}");
            return MatchDaySkipStep::MatchDay;
        }

        // The player can confirm a warning before the first day. Later days
        // must respect blockers from writes that land between game locks.
        if days_skipped > 0 {
            if let Some(step) = blocked(game, days_skipped) {
                return step;
            }
        }

        ofm_core::turn::process_day_with_capture(game, &mut |capture| {
            captures.push(capture);
        });

        let advanced = days_skipped + 1;
        if game.manager.team_id.is_none() {
            info!("[cmd] skip_to_match_day: manager fired after {advanced} days");
            return MatchDaySkipStep::Terminal(Box::new(SkipResponse::of(
                game.clone(),
                SkipOutcome::Fired {
                    days_skipped: advanced,
                },
                start_date,
            )));
        }
        blocked(game, advanced).unwrap_or(MatchDaySkipStep::Advanced)
    })?;
    for capture in captures {
        state.append_stats_state(capture);
    }
    Ok(step)
}

/// Whether the skip ended on the user's match day, rather than out of days (the 60-day limit). Read
/// from the game the skip ends on, under its idle operation, never from the loop's own flag: the
/// 60th day can be the match day, and the loop stops on the limit before it checks it.
fn arrived_on_the_match_day(game: &Game) -> bool {
    let today = game.clock.today().to_iso();
    game.user_has_scheduled_match_on(&today)
}

/// Advance exactly one day, surfacing what happened so the frontend can build a
/// per-day digest feed instead of a silent batch spinner.
///
/// Stop conditions are checked **before** advancing so the user can never
/// auto-simulate their own match or skip past an unresolved blocker:
///   - `match_day`  — user has a scheduled fixture today; game state unchanged
///   - `blocked`    — action-required blocker exists; game state unchanged
///   - `fired`      — manager was dismissed during today's processing
///   - `advanced`   — quiet day processed successfully; game state updated
pub fn advance_one_day_internal(
    state: &StateManager,
    career: Career,
) -> Result<OneDayResponse, String> {
    let _operation = crate::application::live_session::idle_operation(state)?;
    // The whole check-process-respond sequence runs under the game lock
    // (update_game) so a concurrent GUI/MCP write is never clobbered by a
    // stale clone written back afterwards.
    let mut captures = Vec::new();
    let response = state.update_game_for(career, |game| {
        let today = game.clock.today().to_iso();
        info!("[cmd] advance_one_day: date={}", today);

        if game.user_has_scheduled_match_on(&today) {
            info!("[cmd] advance_one_day: match_day={}", today);
            return OneDayResponse::of(game, OneDayOutcome::MatchDay { date: today }, Vec::new());
        }

        let blockers = stopping_blockers(game);
        if !blockers.is_empty() {
            info!(
                "[cmd] advance_one_day: blocked date={} count={}",
                today,
                blockers.len()
            );
            return OneDayResponse::of(
                game,
                OneDayOutcome::Blocked {
                    date: today,
                    blockers,
                },
                Vec::new(),
            );
        }

        // Unlike the multi-day handlers there is no employment guard at
        // entry — this is the unemployed manager's only way to advance
        // time — so "fired" must mean a transition during today's
        // processing, not a dismissal from an earlier day.
        let job = JobAtStart::of(game);
        ofm_core::turn::process_day_with_capture(game, &mut |capture| {
            captures.push(capture);
        });

        if job.was_lost(game) {
            info!("[cmd] advance_one_day: manager fired on date={}", today);
            let results = collect_advance_results(game, &today);
            return OneDayResponse::of(game, OneDayOutcome::Fired { date: today }, results);
        }

        let results = collect_advance_results(game, &today);
        info!(
            "[cmd] advance_one_day: advanced from={} to={}",
            today,
            game.clock.today().to_iso()
        );
        OneDayResponse::of(game, OneDayOutcome::Advanced { date: today }, results)
    })?;
    for capture in captures {
        state.append_stats_state(capture);
    }
    Ok(response)
}

#[tauri::command]
pub async fn advance_one_day<R: tauri::Runtime>(
    state: State<'_, Arc<StateManager>>,
    saves: State<'_, Arc<crate::SaveManagerState>>,
    app_handle: tauri::AppHandle<R>,
    career_token: u64,
) -> Result<OneDayResponse, String> {
    let state = state.inner().clone();
    let saves = saves.inner().clone();
    run_off_thread(move || {
        let career = Career::Token(career_token);
        let before = auto_save::game_date(&state);
        let mut response = advance_one_day_internal(&state, career)?;
        let enabled = || crate::commands::settings::auto_save_enabled(&app_handle);
        response.auto_save_error =
            auto_save::save_if_a_new_week(&state, &saves.0, enabled, before, career).error();
        Ok(response)
    })
    .await
}

fn messages_needing_attention(game: &Game) -> std::collections::HashSet<(String, bool)> {
    game.messages
        .iter()
        .filter(|message| message.priority.needs_attention())
        .map(|message| (message.id.clone(), message.read))
        .collect()
}

/// Whether the day just processed produced something the user should pause on:
/// a transfer deadline, the window opening, or a fresh High or Urgent inbox item.
/// (Match days and blockers are handled separately in the loop.)
fn continue_reached_attention_event(
    transfer_status: &domain::season::TransferWindowStatus,
    opens_on: Option<&str>,
    today: Day,
    attention_before: &std::collections::HashSet<(String, bool)>,
    attention_after: &std::collections::HashSet<(String, bool)>,
) -> bool {
    *transfer_status == domain::season::TransferWindowStatus::DeadlineDay
        || opens_on.is_some_and(|opening| opening == today.to_iso())
        || attention_after.iter().any(|(id, read)| {
            !attention_before.contains(&(id.clone(), *read))
                && (!read || !attention_before.contains(&(id.clone(), false)))
        })
}

#[tauri::command]
pub async fn advance_to_next_event(
    state: State<'_, Arc<StateManager>>,
    career_token: u64,
) -> Result<SkipResponse, String> {
    let state = state.inner().clone();
    run_off_thread(move || advance_to_next_event_internal(&state, Career::Token(career_token)))
        .await
}

/// Roll the clock forward day by day until the next thing the user should see:
/// their next match, an action-required blocker, a transfer deadline / window
/// opening, or a new high-priority inbox item (capped at 60 days). Mirrors
/// `skip_to_match_day` but with the broader stop conditions of an opt-in
/// "smart Continue".
pub fn advance_to_next_event_internal(
    state: &StateManager,
    career: Career,
) -> Result<SkipResponse, String> {
    let _operation = crate::application::live_session::idle_operation(state)?;
    info!("[cmd] advance_to_next_event");
    let (_, start_date) = skip_start(state)?;

    // Per-day atomic steps under the game lock — see skip_to_match_day for why.
    enum Step {
        /// Stop before processing: it's the user's match day.
        MatchDay,
        /// The skip ends here with this response (fired / blocked).
        Terminal(Box<SkipResponse>),
        /// Day processed and it produced an attention event: stop after it.
        AdvancedThenStop,
        /// Quiet day processed; keep going.
        Advanced,
    }

    let mut days_skipped = 0u32;
    loop {
        if days_skipped >= 60 {
            break;
        }

        let mut captures = Vec::new();
        let step = state.update_game_for(career, |game| {
            let today = game.clock.today().to_iso();

            // Stop *on* the user's match day so it can be played interactively
            // rather than auto-simulated — detected across the user's competitions.
            if game.user_has_scheduled_match_on(&today) {
                return Step::MatchDay;
            }

            let attention_before = messages_needing_attention(game);

            ofm_core::turn::process_day_with_capture(game, &mut |capture| {
                captures.push(capture);
            });

            if game.manager.team_id.is_none() {
                return Step::Terminal(Box::new(SkipResponse::of(
                    game.clone(),
                    SkipOutcome::Fired {
                        days_skipped: days_skipped + 1,
                    },
                    start_date,
                )));
            }

            let blockers = stopping_blockers(game);
            if !blockers.is_empty() {
                return Step::Terminal(Box::new(SkipResponse::of(
                    game.clone(),
                    SkipOutcome::Blocked {
                        blockers,
                        days_skipped: days_skipped + 1,
                    },
                    start_date,
                )));
            }

            if continue_reached_attention_event(
                &game.season_context.transfer_window.status,
                game.season_context.transfer_window.opens_on.as_deref(),
                game.clock.today(),
                &attention_before,
                &messages_needing_attention(game),
            ) {
                return Step::AdvancedThenStop;
            }

            Step::Advanced
        })?;
        for capture in captures {
            state.append_stats_state(capture);
        }

        match step {
            Step::MatchDay => break,
            Step::Terminal(response) => return Ok(*response),
            Step::AdvancedThenStop => {
                days_skipped += 1;
                break;
            }
            Step::Advanced => days_skipped += 1,
        }
    }

    event_skip_recap(state, start_date, days_skipped)
}

fn event_skip_recap(
    state: &StateManager,
    start_date: Day,
    days_skipped: u32,
) -> Result<SkipResponse, String> {
    let game = state
        .get_game(|g| g.clone())
        .ok_or("be.error.noActiveGameSession")?;
    info!(
        "[cmd] advance_to_next_event: stopped_after_days={}, final_date={}",
        days_skipped,
        game.clock.today().to_iso()
    );
    let outcome = SkipOutcome::Arrived {
        date: None,
        days_skipped,
        reached_match_day: None,
    };
    Ok(SkipResponse::of(game, outcome, start_date))
}

#[cfg(test)]
mod tests {
    use super::{
        advance_time_with_mode_internal, continue_reached_attention_event, OneDayOutcome,
        SkipOutcome,
    };
    use crate::application::time_advancement::ModeAdvanceOutcome;
    use domain::date::{Day, Moment};
    use domain::league::{Fixture, FixtureCompetition, FixtureStatus};
    use domain::manager::Manager;
    use domain::message::{InboxMessage, MessagePriority};
    use domain::player::{
        ContractExitIntent, ContractRenewalState, Injury, Player, PlayerAttributes, Position,
        RenewalSessionStatus,
    };
    use domain::season::TransferWindowStatus;
    use domain::stats::StatsState;
    use domain::team::Team;
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;
    use ofm_core::state::StateManager;
    use serde_json::Value;

    /// Given a window with an unpadded opening date, when Continue checks the day, then the text differs.
    #[test]
    fn an_unpadded_opening_does_not_stop_continue() {
        assert!(!continue_reached_attention_event(
            &TransferWindowStatus::Open,
            Some("2026-7-1"),
            Day::from_ymd(2026, 7, 1).unwrap(),
            &Default::default(),
            &Default::default(),
        ));
    }

    /// Given a simulation worker that panics, when it is joined, then the error is a translation key.
    #[test]
    fn panicking_simulation_returns_a_translation_key() {
        let result =
            tauri::async_runtime::block_on(super::run_off_thread(|| -> Result<(), String> {
                panic!("simulation failed")
            }));
        assert_eq!(result, Err("be.error.taskJoinFailed".to_string()));
        let english: Value =
            serde_json::from_str(include_str!("../../../src/i18n/locales/en.json"))
                .expect("English locale is valid JSON");
        assert!(english["be"]["error"]["taskJoinFailed"].is_string());
    }

    /// An advance, answering with the text its reply is sent as.
    type Advance = fn(&StateManager, ofm_core::state::Career) -> Result<String, String>;

    fn one_day(state: &StateManager, career: ofm_core::state::Career) -> Result<String, String> {
        super::advance_one_day_internal(state, career).map(sent_text)
    }

    fn skip(state: &StateManager, career: ofm_core::state::Career) -> Result<String, String> {
        super::skip_to_match_day_internal(state, career).map(sent_text)
    }

    fn next_event(state: &StateManager, career: ofm_core::state::Career) -> Result<String, String> {
        super::advance_to_next_event_internal(state, career).map(sent_text)
    }

    /// A reply as the text that is sent, fields in the order they are sent in.
    fn sent_text(reply: impl serde::Serialize) -> String {
        serde_json::to_string(&reply).expect("a reply serializes")
    }

    /// A reply as the screen receives it.
    fn as_sent(reply: impl serde::Serialize) -> Value {
        serde_json::to_value(reply).expect("a reply serializes")
    }

    /// Every blocker of `game`, the ones that only inform included, as the screen would receive it.
    fn blockers_as_sent(game: &Game) -> Vec<Value> {
        crate::application::time_blockers::compute_blocking_actions(game)
            .into_iter()
            .map(as_sent)
            .collect()
    }

    /// Runs `advance` on `game`, and gives the text of its reply.
    fn text_of(advance: Advance, game: Game) -> String {
        let state = StateManager::new();
        state.set_game(game);
        advance(&state, ofm_core::state::Career::Active).expect("the advance answers")
    }

    /// Runs `advance` on `game`, and gives its reply as the screen reads it.
    fn reply_of(advance: Advance, game: Game) -> Value {
        serde_json::from_str(&text_of(advance, game)).expect("a reply is JSON")
    }

    /// The text of a reply up to the game, which these replies end with.
    fn before_the_game(text: &str) -> &str {
        text.split_once(r#","game":{"#)
            .expect("the reply ends with the game")
            .0
    }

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
        game
    }

    /// Like `make_game_with_matchday` but stores the fixture in `game.competitions`
    /// (the source of truth for `user_has_scheduled_match_on`).
    fn make_game_with_competition_matchday() -> Game {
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

        game.competitions = vec![domain::league::League {
            id: "comp-1".to_string(),
            name: "League".to_string(),
            season: 2025,
            fixtures: vec![Fixture {
                postponement: None,
                id: "fx-1".to_string(),
                competition_id: "comp-1".to_string(),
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
            ..domain::league::League::default()
        }];
        game.league = None;
        game
    }

    #[test]
    fn user_match_day_is_detected_from_competitions_not_legacy_league() {
        let mut game = make_game(2);
        let today = game.clock.today().to_iso();
        // The user's fixture lives in a competition; the legacy mirror is empty,
        // so the old game.league check would have missed this match day and the
        // skip/continue loops would have auto-simulated the user's match.
        game.league = None;
        game.competitions = vec![domain::league::League {
            id: "comp-1".to_string(),
            name: "League".to_string(),
            season: 2025,
            fixtures: vec![Fixture {
                postponement: None,
                id: "fx-1".to_string(),
                competition_id: "comp-1".to_string(),
                matchday: 2,
                date: today.clone(),
                home_team_id: "team1".to_string(),
                away_team_id: "team2".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Scheduled,
                result: None,
            }],
            ..domain::league::League::default()
        }];

        assert!(
            game.user_has_scheduled_match_on(&today),
            "a match day held only in a competition must be detected"
        );
        assert!(!game.user_has_scheduled_match_on("2099-01-01"));
    }

    fn make_message(id: &str, priority: MessagePriority, read: bool) -> InboxMessage {
        let mut message = InboxMessage::new(
            id.to_string(),
            "Subject".to_string(),
            "Body".to_string(),
            "Board".to_string(),
            "2025-06-15".to_string(),
        )
        .with_priority(priority);
        message.read = read;
        message
    }

    /// Given a read transfer digest, when a second club's offer replaces it,
    /// then Continue stops for the reopened digest even though its ID is unchanged.
    #[test]
    fn continue_stops_when_a_transfer_digest_is_reopened_by_another_offer() {
        let mut game = make_game(11);
        let digest = ofm_core::messages::transfer_interest_digest_message;
        let mut first = digest("player", "Player", 1, "First club", 100, "2025-06-15");
        first.read = true;
        game.messages = vec![first];
        let before = super::messages_needing_attention(&game);
        game.messages[0] = digest("player", "Player", 2, "Second club", 200, "2025-06-16");
        assert!(!game.messages[0].read);
        assert!(continue_reached_attention_event(
            &TransferWindowStatus::Closed,
            None,
            Day::from_ymd(2025, 6, 16).unwrap(),
            &before,
            &super::messages_needing_attention(&game),
        ));
    }

    /// Given an unread high-priority offer, when it is resolved and marked read,
    /// then Continue does not stop for that already-seen offer.
    #[test]
    fn continue_does_not_stop_when_an_unread_offer_is_marked_read() {
        let mut game = make_game(11);
        game.messages = vec![make_message("job-offer", MessagePriority::High, false)];
        let before = super::messages_needing_attention(&game);
        game.messages[0].read = true;
        assert!(!continue_reached_attention_event(
            &TransferWindowStatus::Closed,
            None,
            Day::from_ymd(2025, 6, 16).unwrap(),
            &before,
            &super::messages_needing_attention(&game),
        ));
    }

    /// Given old attention mail and an exhausted squad on the first, when Continue processes
    /// the day, then it stops for the new urgent warning even though old mail is archived.
    #[test]
    fn continue_stops_for_new_urgent_mail_when_old_attention_mail_is_archived() {
        let mut game = make_game(22);
        game.seed = 1;
        game.clock = GameClock::at(Day::from_ymd(2025, 10, 1).unwrap().noon());
        for player in game.players.iter_mut().skip(11) {
            player.condition = 1;
        }
        let mut high = make_message("old-high", MessagePriority::High, true);
        high.date = "2025-01-01".to_string();
        let mut urgent = make_message("old-urgent", MessagePriority::Urgent, true);
        urgent.date = "2025-01-01".to_string();
        game.messages = vec![high, urgent];
        for index in 0..50 {
            let mut old = make_message(&format!("old-{index}"), MessagePriority::High, true);
            old.date = "2025-01-01".to_string();
            game.messages.push(old);
        }
        let state = StateManager::new();
        state.set_game(game);
        state.set_stats_state(StatsState::default());

        let result =
            super::advance_to_next_event_internal(&state, ofm_core::state::Career::Active).unwrap();
        let result = as_sent(result);
        state
            .get_game(|game| {
                assert!(game.archived_messages.iter().any(|m| m.id == "old-high"));
                assert!(game.archived_messages.iter().any(|m| m.id == "old-urgent"));
                assert!(game
                    .messages
                    .iter()
                    .any(|m| m.id == "fitness_warn_2025-10-01"
                        && m.priority == MessagePriority::Urgent));
            })
            .unwrap();
        assert_eq!(result["days_skipped"], 1);
        assert_eq!(result["action"], "arrived", "{}", result["blockers"]);
    }

    fn blocker_by_id<'a>(blockers: &'a [Value], id: &str) -> Option<&'a Value> {
        blockers
            .iter()
            .find(|blocker| blocker.get("id").and_then(Value::as_str) == Some(id))
    }

    fn mark_player_let_expire(game: &mut Game, player_id: &str) {
        game.players
            .iter_mut()
            .find(|player| player.id == player_id)
            .unwrap()
            .stage_contract_end(Some("2025-08-01".into()));
        ofm_core::contracts::set_contract_exit_intent(game, player_id, None).unwrap();
    }

    #[test]
    fn continue_stops_on_deadline_open_day_or_new_high_priority_mail() {
        // Deadline day always stops.
        assert!(continue_reached_attention_event(
            &TransferWindowStatus::DeadlineDay,
            None,
            Day::from_ymd(2026, 8, 31).unwrap(),
            &Default::default(),
            &Default::default(),
        ));
        // The window's opening day stops.
        assert!(continue_reached_attention_event(
            &TransferWindowStatus::Open,
            Some("2026-07-01"),
            Day::from_ymd(2026, 7, 1).unwrap(),
            &Default::default(),
            &Default::default(),
        ));
        // A freshly arrived high-priority message stops.
        assert!(continue_reached_attention_event(
            &TransferWindowStatus::Closed,
            None,
            Day::from_ymd(2026, 7, 5).unwrap(),
            &[("old".to_string(), false)].into_iter().collect(),
            &[("old".to_string(), false), ("new".to_string(), false)]
                .into_iter()
                .collect(),
        ));
        // A quiet day mid-window with no new mail keeps rolling.
        assert!(!continue_reached_attention_event(
            &TransferWindowStatus::Open,
            Some("2026-07-01"),
            Day::from_ymd(2026, 7, 10).unwrap(),
            &[("old".to_string(), false)].into_iter().collect(),
            &[("old".to_string(), false)].into_iter().collect(),
        ));
    }

    /// Whether a continue stops after a quiet day on which one unread message of `priority`
    /// arrived, compared by ID before and after the day.
    fn continue_stops_for_new_mail_of(priority: MessagePriority) -> bool {
        let mut game = make_game(11);
        game.messages.clear();
        let before = super::messages_needing_attention(&game);
        game.messages
            .push(make_message("arrived-today", priority, false));
        continue_reached_attention_event(
            &TransferWindowStatus::Closed,
            None,
            Day::from_ymd(2025, 6, 16).unwrap(),
            &before,
            &super::messages_needing_attention(&game),
        )
    }

    /// Given a continue rolling through quiet days
    /// When an Urgent message arrives, as a High one would
    /// Then the continue stops after that day, as it does for High: Urgent is the more pressing
    ///      of the two, and it used to roll straight past it (maintainer ruling: High or Urgent).
    #[test]
    fn urgent_mail_stops_a_continue_as_high_mail_does() {
        assert!(continue_stops_for_new_mail_of(MessagePriority::High));
        assert!(continue_stops_for_new_mail_of(MessagePriority::Urgent));
    }

    /// Given the same
    /// When a Normal or a Low message arrives
    /// Then the continue keeps rolling.
    #[test]
    fn normal_and_low_mail_do_not_stop_a_continue() {
        assert!(!continue_stops_for_new_mail_of(MessagePriority::Normal));
        assert!(!continue_stops_for_new_mail_of(MessagePriority::Low));
    }

    #[test]
    fn advance_time_records_match_history_in_active_stats_state() {
        let state = StateManager::new();
        state.set_game(make_game_with_matchday());
        state.set_stats_state(StatsState::default());

        let advanced =
            super::advance_time_internal(&state, ofm_core::state::Career::Active).unwrap();
        let stats = state.get_stats_state(|current| current.clone()).unwrap();

        assert_eq!(advanced.clock.today(), Day::from_ymd(2025, 6, 16).unwrap());
        assert!(
            stats.player_matches().next().is_some(),
            "expected player match history to be recorded"
        );
        assert_eq!(stats.team_matches().len(), 2);
        assert_eq!(
            stats.player_matches().next().unwrap().fixture_id,
            "fixture-1"
        );
    }

    /// Given career B is active and a screen still holds career A's token
    /// When the screen's Continue arrives through the command
    /// Then it is refused with the career-changed key and the date has not moved.
    #[test]
    fn the_continue_command_for_a_replaced_career_is_refused_and_the_date_stays() {
        use crate::commands::wrapper_testkit::WrapperApp;
        let app = WrapperApp::new(make_game(11), false);
        let date = |app: &WrapperApp| app.state().get_game(|g| g.clock.now()).unwrap();
        let before = date(&app);

        let refused = tauri::async_runtime::block_on(super::advance_one_day(
            app.state(),
            app.saves(),
            app.handle(),
            app.token + 1,
        ));

        assert_eq!(refused.err().as_deref(), Some("be.error.careerChanged"));
        assert_eq!(date(&app), before);
    }

    /// The saved career's date after the screen's Continue goes through `command` on a saved
    /// career that opens on Sunday 15 June 2025, with Auto-Save at its default (on).
    fn saved_date_after_a_continue(command: &str) -> Day {
        use crate::commands::wrapper_testkit::WrapperApp;
        let app = WrapperApp::new(make_game(11), true);
        let outcome = match command {
            "advance_one_day" => tauri::async_runtime::block_on(super::advance_one_day(
                app.state(),
                app.saves(),
                app.handle(),
                app.token,
            ))
            .map(|_| ()),
            _ => tauri::async_runtime::block_on(super::advance_time_with_mode(
                app.state(),
                app.saves(),
                app.handle(),
                "delegate".to_string(),
                app.token,
            ))
            .map(|_| ()),
        };
        assert_eq!(outcome, Ok(()), "{command}");
        app.saved_game().clock.today()
    }

    /// Given a saved career on a Sunday with Auto-Save on
    /// When the screen's day-by-day Continue (advance_one_day) brings Monday
    /// Then the save on disk reads Monday: the command saved the week it crossed (#1181).
    #[test]
    fn the_day_by_day_continue_saves_the_week_it_crosses() {
        assert_eq!(
            saved_date_after_a_continue("advance_one_day"),
            Day::from_ymd(2025, 6, 16).unwrap()
        );
    }

    /// Given the same
    /// When the screen's Continue goes through advance_time_with_mode
    /// Then the save on disk reads Monday too.
    #[test]
    fn the_mode_continue_saves_the_week_it_crosses() {
        assert_eq!(
            saved_date_after_a_continue("advance_time_with_mode"),
            Day::from_ymd(2025, 6, 16).unwrap()
        );
    }

    /// A saved career on a Sunday whose save has since been deleted.
    fn app_whose_save_is_gone() -> crate::commands::wrapper_testkit::WrapperApp {
        let app = crate::commands::wrapper_testkit::WrapperApp::new(make_game(11), true);
        let save_id = app.save_id.clone().expect("built with a save");
        app.saves()
            .0
            .lock()
            .expect("save manager")
            .delete_save(&save_id)
            .expect("delete the save");
        app
    }

    /// Given a saved career on a Sunday whose save has since been deleted
    /// When the screen's Continue goes through advance_time_with_mode and brings Monday
    /// Then the reply's text ends with the auto-save error the screen shows.
    #[test]
    fn the_mode_continue_reports_a_week_it_could_not_save() {
        let app = app_whose_save_is_gone();

        let response = tauri::async_runtime::block_on(super::advance_time_with_mode(
            app.state(),
            app.saves(),
            app.handle(),
            "delegate".to_string(),
            app.token,
        ))
        .expect("the day advances");

        assert!(sent_text(response)
            .ends_with(r#","results":[],"auto_save_error":"be.error.autoSave.failed"}"#));
    }

    /// Given a saved career on a Sunday whose save has since been deleted
    /// When the screen's day-by-day Continue brings Monday
    /// Then the day still advances, and the response carries the auto-save error the screen shows,
    ///      between the results and the game.
    #[test]
    fn the_day_by_day_continue_reports_a_week_it_could_not_save() {
        let app = app_whose_save_is_gone();

        let response = tauri::async_runtime::block_on(super::advance_one_day(
            app.state(),
            app.saves(),
            app.handle(),
            app.token,
        ))
        .expect("the day advances");

        assert_eq!(
            before_the_game(&sent_text(response)),
            r#"{"action":"advanced","date":"2025-06-15","results":[],"auto_save_error":"be.error.autoSave.failed""#
        );
        assert_eq!(
            app.state().get_game(|game| game.clock.today()).unwrap(),
            Day::from_ymd(2025, 6, 16).unwrap()
        );
    }

    /// Given an auto-saving career with its next fixture on Monday
    /// When the player skips from Sunday to match day
    /// Then the skip counts one day and saves the career at Monday.
    #[test]
    fn the_skip_to_match_day_saves_the_week_it_crosses() {
        use crate::commands::wrapper_testkit::WrapperApp;
        let (state, sunday) = state_with_a_cup_tie_in(1);
        let monday = sunday.add_days(1);
        let app = WrapperApp::new(state.get_game(Clone::clone).unwrap(), true);

        let outcome = tauri::async_runtime::block_on(super::skip_to_match_day(
            app.state(),
            app.saves(),
            app.handle(),
            app.token,
        ))
        .expect("the skip runs");

        assert!(
            matches!(
                outcome.outcome,
                SkipOutcome::Arrived {
                    days_skipped: 1,
                    ..
                }
            ),
            "{:?}",
            outcome.outcome
        );
        assert_eq!(app.saved_game().clock.now(), monday);
    }

    /// Given a healthy team with no fixtures
    /// When the player skips to match day
    /// Then the game advances exactly sixty days and reports no match reached.
    #[test]
    fn the_skip_caps_at_sixty_days_without_a_match() {
        let mut game = make_game(30);
        game.teams[0].starting_xi_ids.clear();
        let end = game.clock.now().add_days(60);
        let state = StateManager::new();
        state.set_game(game);
        let outcome =
            super::skip_to_match_day_internal(&state, ofm_core::state::Career::Active).unwrap();
        assert!(
            matches!(
                outcome.outcome,
                SkipOutcome::Arrived {
                    days_skipped: 60,
                    reached_match_day: Some(false),
                    ..
                }
            ),
            "{:?}",
            outcome.outcome
        );
        assert_eq!(state.get_game(|game| game.clock.now()), Some(end));
    }

    /// Given a game with nobody injured, and one where two starters are injured
    /// When the user skips to their next match day, and when they continue to the next event
    /// Then the injured game stops after a day with the injured-XI blocker listed (days_skipped 1),
    ///      and whatever stops the healthy game over the days, it is never an informational blocker:
    ///      the unread-urgent-mail blocker does not stop time.
    #[test]
    fn skipping_and_continuing_stop_on_a_blocker_and_only_then() {
        let blocked_game = || {
            let mut game = make_game(11);
            for player_id in ["p2", "p5"] {
                let player = game.players.iter_mut().find(|p| p.id == player_id).unwrap();
                player.injury = Some(Injury {
                    name: "Hamstring".to_string(),
                    days_remaining: 7,
                });
            }
            game
        };

        for advance in [skip as Advance, next_event] {
            let blocked = reply_of(advance, blocked_game());
            assert_eq!(blocked["action"], "blocked", "{blocked}");
            assert_eq!(blocked["days_skipped"], 1, "{blocked}");
            assert!(
                blocker_by_id(blocked["blockers"].as_array().unwrap(), "injured_xi").is_some(),
                "{blocked}"
            );

            // The healthy game meets real blockers within days (injuries, a thin XI); whatever
            // stops it, it is never the informational mail.
            let healthy = reply_of(advance, make_game(11));
            assert!(
                healthy["blockers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .all(|blocker| blocker["severity"] != "info"),
                "an informational blocker stopped time: {healthy}"
            );
        }
    }

    /// Given a skip in progress
    /// When an intervening contract decision makes the next day's squad unsafe
    /// Then the skip reports that blocker before advancing another day.
    #[test]
    fn skip_checks_a_contract_blocker_added_between_days() {
        use ofm_core::state::Career;

        let mut game = make_game(11);
        game.players[10].stage_contract_end(Some("2025-08-01".into()));
        let start = game.clock.now();
        let start_date = start.day();
        let state = StateManager::new();
        state.set_game(game);
        let career = Career::Active;
        assert!(matches!(
            super::skip_match_day_step(&state, career, start_date, 0).unwrap(),
            super::MatchDaySkipStep::Advanced
        ));
        crate::commands::contracts::set_contract_exit_intent_internal(&state, career, "p11", None)
            .unwrap();
        let super::MatchDaySkipStep::Terminal(result) =
            super::skip_match_day_step(&state, career, start_date, 1).unwrap()
        else {
            panic!("the skip should stop on the contract blocker");
        };
        let result = as_sent(result);
        assert_eq!(result["action"], "blocked");
        assert_eq!(result["days_skipped"], 1);
        assert!(blocker_by_id(
            result["blockers"].as_array().unwrap(),
            "planned_contract_exit_crisis",
        )
        .is_some());
        assert_eq!(
            state.get_game(|game| game.clock.now()),
            Some(start.add_days(1))
        );
    }

    /// Given a healthy game whose only blocker is unread urgent mail, which is informational
    /// When the blocker check runs, the user continues one day, skips, or continues to the next event
    /// Then the check lists nothing, the single day is advanced, and neither multi-day advance is
    ///      ever stopped by the mail (a real blocker may stop them later, but never an "info" one).
    #[test]
    fn unread_urgent_mail_alone_never_stops_time() {
        use crate::commands::wrapper_testkit::WrapperApp;
        use ofm_core::state::Career;
        let mail_only = || {
            let mut game = make_game(11);
            game.messages = vec![make_message("urgent-1", MessagePriority::Urgent, false)];
            game
        };
        assert!(
            blocker_by_id(&blockers_as_sent(&mail_only()), "urgent_messages").is_some(),
            "the fixture should have the informational blocker"
        );

        let app = WrapperApp::new(mail_only(), false);
        let listed = super::check_blocking_actions(app.state()).expect("the check answers");
        assert!(listed.is_empty(), "{listed:?}");

        let state = StateManager::new();
        state.set_game(mail_only());
        let one_day = super::advance_one_day_internal(&state, Career::Active).expect("one day");
        let one_day = as_sent(one_day);
        assert_eq!(one_day["action"], "advanced", "{one_day}");

        for advance in [skip as Advance, next_event] {
            let outcome = reply_of(advance, mail_only());
            for blocker in outcome["blockers"].as_array().into_iter().flatten() {
                assert_ne!(blocker["severity"], "info", "{outcome}");
            }
        }
    }

    /// Given a game with an injured pair of starters and unread urgent mail
    /// When the UI's blocker check and the MCP blocker tool read it
    /// Then both list the same blockers with the same severities and tabs (the injured XI, and no
    ///      informational mail), and the MCP flags a live match on its own.
    #[cfg(feature = "mcp")]
    #[test]
    fn the_mcp_blockers_are_the_ones_the_ui_gets() {
        use crate::commands::wrapper_testkit::WrapperApp;
        use crate::mcp_server::tools_impl::time::blockers_of;
        let mut game = make_game(11);
        for player_id in ["p2", "p5"] {
            let player = game.players.iter_mut().find(|p| p.id == player_id).unwrap();
            player.injury = Some(Injury {
                name: "Hamstring".to_string(),
                days_remaining: 7,
            });
        }
        game.messages = vec![make_message("urgent-1", MessagePriority::Urgent, false)];
        let app = WrapperApp::new(game.clone(), false);
        let ui = super::check_blocking_actions(app.state()).expect("the check answers");
        let ui: Vec<(String, String, String)> = ui
            .into_iter()
            .map(as_sent)
            .map(|b| {
                let field = |name: &str| b[name].as_str().unwrap().to_string();
                (field("id"), field("severity"), field("tab"))
            })
            .collect();

        let mcp = blockers_of(&game, false);
        let mcp_list: Vec<(String, String, String)> = mcp
            .blockers
            .iter()
            .map(|b| (b.id.clone(), b.severity.clone(), b.tab.clone()))
            .collect();

        assert!(!ui.is_empty(), "the fixture should have a real blocker");
        assert!(ui.iter().any(|(id, ..)| id == "injured_xi"), "{ui:?}");
        assert!(
            ui.iter().all(|(_, severity, _)| severity != "info"),
            "{ui:?}"
        );
        assert_eq!(mcp_list, ui);
        assert!(!mcp.live_match_in_progress);
        assert!(blockers_of(&game, true).live_match_in_progress);
    }

    /// Given an injured pair of starters, and a game with only unread urgent mail
    /// When the MCP advance gate is asked, and the MCP skip is run on the injured game
    /// Then the gate refuses the injured game naming `injured_xi` and lets the mail-only game
    ///      through, and the skip returns Blocked with `injured_xi` before it advances a day.
    #[cfg(feature = "mcp")]
    #[test]
    fn the_mcp_advance_and_skip_stop_on_a_real_blocker_and_not_on_mail() {
        use crate::mcp_server::tools_impl::time::{advance_gate, skip_to_match_day_in};
        use mcp_results::time::SkipToMatchDay;
        let injured = || {
            let mut game = make_game(11);
            for player_id in ["p2", "p5"] {
                let player = game.players.iter_mut().find(|p| p.id == player_id).unwrap();
                player.injury = Some(Injury {
                    name: "Hamstring".to_string(),
                    days_remaining: 7,
                });
            }
            game
        };
        let mut mail_only = make_game(11);
        mail_only.messages = vec![make_message("urgent-1", MessagePriority::Urgent, false)];

        let refused = advance_gate(&injured()).expect_err("an injured XI stops time");
        let state = StateManager::new();
        let before = injured();
        let date = before.clock.now();
        state.set_game(before);
        let skipped = skip_to_match_day_in(&state).expect("the skip answers");

        assert!(refused.contains("injured_xi"), "{refused}");
        assert!(advance_gate(&mail_only).is_ok());
        match skipped {
            SkipToMatchDay::Blocked {
                days_advanced,
                blockers,
            } => {
                assert_eq!(days_advanced, 0);
                assert!(
                    blockers.iter().any(|b| b.id == "injured_xi"),
                    "{blockers:?}"
                );
            }
            other => panic!("expected the skip to be blocked, got {other:?}"),
        }
        assert_eq!(state.get_game(|g| g.clock.now()), Some(date));
    }

    /// A match day of the user's club with two of its starters injured, which stops time with a
    /// warning and still leaves a side to put out.
    #[cfg(feature = "mcp")]
    fn match_day_with_injured_starters() -> Game {
        let mut game = make_game_with_matchday();
        for player_id in ["p2", "p5"] {
            let player = game.players.iter_mut().find(|p| p.id == player_id).unwrap();
            player.injury = Some(Injury {
                name: "Hamstring".to_string(),
                days_remaining: 7,
            });
        }
        game
    }

    /// Given a match day with two injured starters
    /// When an agent calls `time_advance` without asking to continue
    /// Then it is refused, the refusal lists the warning and names `continue_anyway`, nothing in
    ///      the game changes and the screens are told nothing.
    #[cfg(feature = "mcp")]
    #[test]
    fn an_agent_is_refused_on_a_warning_and_told_it_may_continue() {
        use crate::mcp_server::tools_impl::testkit::McpTestApp;
        use crate::mcp_server::tools_impl::time::time_advance;
        let app = McpTestApp::with_game(match_day_with_injured_starters());
        let before = serde_json::to_value(app.game()).unwrap();

        let refused = time_advance(app.ctx.clone(), false).expect_err("a warning stops time");

        assert!(refused.contains("injured_xi"), "{refused}");
        assert!(refused.contains("continue_anyway"), "{refused}");
        assert_eq!(serde_json::to_value(app.game()).unwrap(), before);
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given the same match day, its warning standing
    /// When the agent asks to continue anyway
    /// Then the match is played, the date moves one day and the screens are told.
    #[cfg(feature = "mcp")]
    #[test]
    fn an_agent_that_asks_to_continue_goes_past_the_warning() {
        use crate::mcp_server::tools_impl::testkit::McpTestApp;
        use crate::mcp_server::tools_impl::time::time_advance;
        let app = McpTestApp::with_game(match_day_with_injured_starters());
        let match_day = app.game().clock.now();

        time_advance(app.ctx.clone(), true).expect("the agent asked to continue");

        let game = app.game();
        assert_eq!(game.clock.now(), match_day.add_days(1));
        assert_eq!(
            game.league.unwrap().fixtures[0].status,
            FixtureStatus::Completed
        );
        assert_eq!(app.changes_announced(), 1);
    }

    /// Given a match day of a club with no players, in a world with nobody to sign
    /// When the agent asks to continue anyway
    /// Then the match is forfeited 3-0, the agent reads the defeat in the answer, the inbox tells of
    ///      it, the date moves one day and the screens are told.
    #[cfg(feature = "mcp")]
    #[test]
    fn continuing_anyway_forfeits_a_match_the_club_has_nobody_for() {
        use crate::mcp_server::tools_impl::testkit::McpTestApp;
        use crate::mcp_server::tools_impl::time::time_advance;
        let mut game = make_game_with_matchday();
        game.players
            .retain(|player| player.team_id.as_deref() != Some("team1"));
        let match_day = game.clock.now();
        let app = McpTestApp::with_game(game);

        let day = time_advance(app.ctx.clone(), true).expect("the day goes on");

        let your_match = day.your_match.expect("the agent's match of the day");
        assert_eq!((your_match.your_goals, your_match.their_goals), (0, 3));
        let game = app.game();
        assert_eq!(game.clock.now(), match_day.add_days(1));
        assert!(game
            .messages
            .iter()
            .any(|message| message.id == "forfeit_fixture-1"));
        assert_eq!(app.changes_announced(), 1);
    }

    /// Given a live match in progress on that match day
    /// When the agent asks to continue anyway
    /// Then it is refused with the live-match key and the date stays: the match comes first.
    #[cfg(feature = "mcp")]
    #[test]
    fn continuing_anyway_does_not_leave_a_live_match() {
        use crate::mcp_server::tools_impl::testkit::McpTestApp;
        use crate::mcp_server::tools_impl::time::time_advance;
        let app = McpTestApp::with_game(match_day_with_injured_starters());
        let match_day = app.game().clock.now();
        advance_time_with_mode_internal(
            &app.ctx.state_manager,
            ofm_core::state::Career::Active,
            "live",
        )
        .expect("the live match starts");

        let refused = time_advance(app.ctx.clone(), true);

        assert_eq!(refused, Err("be.error.liveMatch.inProgress".to_string()));
        assert_eq!(app.game().clock.now(), match_day);
        assert_eq!(app.changes_announced(), 0);
    }

    /// Given a clean game whose next match is thirty days away, in a world whose dice bring a
    ///       blocker inside that month (the day's training injury at the user's club, which empties
    ///       a spot of his eleven: found over a few seeds, because which day it falls on is the
    ///       dice's business, not this test's)
    /// When the MCP skip runs
    /// Then it stops after the first day that brings a real blocker, with that blocker listed,
    ///      having advanced exactly that many days: the screen's skip loop stops there too.
    #[cfg(feature = "mcp")]
    #[test]
    fn the_mcp_skip_stops_after_the_day_that_brings_a_blocker() {
        use crate::application::time_blockers::stopping_blockers;
        use crate::mcp_server::tools_impl::time::skip_to_match_day_in;
        use mcp_results::time::SkipToMatchDay;

        let skip_in_world = |seed: u64| {
            let mut game = make_game_with_matchday();
            game.seed = seed;
            let start = game.clock.now();
            move_league_match_thirty_days_ahead(&mut game);
            assert!(
                stopping_blockers(&game).is_empty(),
                "the game should start clean"
            );
            let state = StateManager::new();
            state.set_game(game);
            let outcome = skip_to_match_day_in(&state).expect("the skip answers");
            let moved = state
                .get_game(|g| g.clock.now().whole_days_since(start))
                .unwrap();
            (outcome, moved)
        };
        let (outcome, moved) = (0..50)
            .map(skip_in_world)
            .find(|(outcome, _)| {
                matches!(outcome, SkipToMatchDay::Blocked { days_advanced, .. } if (1..30).contains(days_advanced))
            })
            .expect("no seed of fifty brought a blocker inside the month");

        let SkipToMatchDay::Blocked {
            days_advanced,
            blockers,
        } = outcome
        else {
            panic!("a blocker should have stopped the skip");
        };
        assert!(!blockers.is_empty());
        assert!(
            blockers.iter().all(|b| b.severity != "info"),
            "{blockers:?}"
        );
        assert_eq!(moved, i64::from(days_advanced));
    }

    fn move_league_match_thirty_days_ahead(game: &mut Game) {
        game.league.as_mut().unwrap().fixtures[0].date = game.clock.today().add_days(30).to_iso();
    }

    /// A manager on a warning whose board stands at 5, and his next match thirty days away: the
    /// board sacks him on the first day.
    fn make_game_about_to_sack_the_manager() -> Game {
        let mut game = make_game_with_matchday();
        move_league_match_thirty_days_ahead(&mut game);
        game.manager.satisfaction = 5;
        game.manager.warning_stage = 1;
        game
    }

    /// A squad with two injured starters, which stops every advance.
    fn make_game_with_an_injured_starter_pair() -> Game {
        let mut game = make_game(11);
        for player_id in ["p2", "p5"] {
            let player = game.players.iter_mut().find(|p| p.id == player_id).unwrap();
            player.injury = Some(Injury {
                name: "Hamstring".to_string(),
                days_remaining: 7,
            });
        }
        game
    }

    fn make_game_with_a_cup_tie_today() -> Game {
        state_with_a_cup_tie_in(0).0.get_game(Clone::clone).unwrap()
    }

    /// The reply holds `action` and exactly `fields`, besides the three every reply has.
    fn assert_the_reply_holds(advance: Advance, game: Game, action: &str, fields: &[&str]) {
        let reply = reply_of(advance, game);

        let mut sent: Vec<&str> = reply
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        sent.sort_unstable();
        let mut expected = [&["action", "game", "results"][..], fields].concat();
        expected.sort_unstable();
        assert_eq!((reply["action"].as_str(), sent), (Some(action), expected));
    }

    /// Given a game that makes the advance end in one way
    /// When the reply is sent
    /// Then it holds the fields the screen reads for that ending, and no other
    macro_rules! each_ending_sends_its_own_fields {
        ($($test:ident: $advance:path, $game:expr => $action:literal, $fields:expr;)+) => {$(
            #[test]
            fn $test() {
                assert_the_reply_holds($advance, $game, $action, &$fields);
            }
        )+};
    }

    each_ending_sends_its_own_fields! {
        a_day_that_passes_sends_its_date: one_day,
            make_game(11) => "advanced", ["date"];
        a_day_with_the_users_match_sends_its_date: one_day,
            make_game_with_a_cup_tie_today() => "match_day", ["date"];
        a_blocked_day_sends_its_date_and_blockers: one_day,
            make_game_with_an_injured_starter_pair() => "blocked", ["date", "blockers"];
        a_day_that_sacks_the_manager_sends_its_date: one_day,
            make_game_about_to_sack_the_manager() => "fired", ["date"];
        a_skip_that_arrives_says_whether_it_is_match_day: skip,
            make_game_with_a_cup_tie_today()
                => "arrived", ["date", "days_skipped", "reached_match_day"];
        a_blocked_skip_sends_its_blockers_and_days: skip,
            make_game_with_an_injured_starter_pair() => "blocked", ["blockers", "days_skipped"];
        a_skip_that_sacks_the_manager_sends_its_days: skip,
            make_game_about_to_sack_the_manager() => "fired", ["days_skipped"];
        a_continue_that_arrives_sends_its_days: next_event,
            make_game_with_a_cup_tie_today() => "arrived", ["days_skipped"];
        a_blocked_continue_sends_its_blockers_and_days: next_event,
            make_game_with_an_injured_starter_pair() => "blocked", ["blockers", "days_skipped"];
        a_continue_that_sacks_the_manager_sends_its_days: next_event,
            make_game_about_to_sack_the_manager() => "fired", ["days_skipped"];
    }

    /// Given a game that makes the advance end in one way
    /// When the reply is sent
    /// Then its text, up to the game, is exactly this: the fields, their values and their order
    macro_rules! each_ending_is_sent_as_this_text {
        ($($test:ident: $advance:path, $game:expr => $text:literal;)+) => {$(
            #[test]
            fn $test() {
                assert_eq!(before_the_game(&text_of($advance, $game)), $text);
            }
        )+};
    }

    each_ending_is_sent_as_this_text! {
        the_text_of_a_day_that_passes: one_day, make_game(11)
            => r#"{"action":"advanced","date":"2025-06-15","results":[]"#;
        the_text_of_a_day_with_the_users_match: one_day, make_game_with_a_cup_tie_today()
            => r#"{"action":"match_day","date":"2025-06-15","results":[]"#;
        the_text_of_a_blocked_day: one_day, make_game_with_an_injured_starter_pair()
            => r#"{"action":"blocked","date":"2025-06-15","blockers":[{"id":"injured_xi","severity":"warn","tab":"Squad","text_key":"notifications.blockers.injuredXi","text_params":{"count":"2","players":"Player 2, Player 5"}},{"id":"incomplete_xi","severity":"warn","tab":"Squad","text_key":"notifications.blockers.incompleteXi","text_params":{"count":"9"}}],"results":[]"#;
        the_text_of_a_day_that_sacks_the_manager: one_day, make_game_about_to_sack_the_manager()
            => r#"{"action":"fired","date":"2025-06-15","results":[]"#;
        the_text_of_a_skip_that_arrives: skip, make_game_with_a_cup_tie_today()
            => r#"{"action":"arrived","date":"2025-06-15","days_skipped":0,"reached_match_day":true,"results":[]"#;
        the_text_of_a_skip_that_sacks_the_manager: skip, make_game_about_to_sack_the_manager()
            => r#"{"action":"fired","days_skipped":1,"results":[]"#;
        the_text_of_a_continue_that_arrives: next_event, make_game_with_a_cup_tie_today()
            => r#"{"action":"arrived","days_skipped":0,"results":[]"#;
    }

    /// Given two injured starters, who block time after the first day
    /// When the reply of a skip is sent
    /// Then the blockers come right after the action, and the days right after the blockers
    #[test]
    fn the_text_of_a_blocked_skip() {
        let text = text_of(skip, make_game_with_an_injured_starter_pair());

        let sent = before_the_game(&text);
        assert!(
            sent.starts_with(r#"{"action":"blocked","blockers":[{"id":"injured_xi","severity":"#),
            "{sent}"
        );
        assert!(
            sent.ends_with(r#"}],"days_skipped":1,"results":[]"#),
            "{sent}"
        );
    }

    /// Given a player who is to leave at the end of his contract, and a squad too small without him
    /// When the blockers are sent
    /// Then the blocker's fields and its params are in alphabetical order
    #[test]
    fn the_text_of_a_blocker_with_several_params() {
        let mut game = make_game(11);
        mark_player_let_expire(&mut game, "p11");

        let text = sent_text(crate::application::time_blockers::compute_blocking_actions(
            &game,
        ));

        let blocker = r#"{"id":"planned_contract_exit_crisis","severity":"warn","tab":"Squad","text_key":"notifications.blockers.plannedContractExitCrisis","text_params":{"goalkeepers":"1","healthyPlayers":"10","players":"Player 11"}}"#;
        assert!(text.contains(blocker), "{text}");
    }

    /// The text of the reply when `game` is advanced in `mode`.
    fn text_in_mode(mode: &str, game: Game) -> String {
        let state = StateManager::new();
        state.set_game(game);
        let reply = advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, mode);
        sent_text(reply.expect("the advance answers"))
    }

    /// Given a day with no match
    /// When the user continues, and the reply is sent
    /// Then it has the game, and a null for everything only a live match has
    #[test]
    fn the_text_of_a_day_advanced_in_a_mode() {
        let text = text_in_mode("delegate", make_game(11));

        assert!(text.starts_with(r#"{"action":"advanced","game":{"#));
        let (_, after_the_game) = text
            .rsplit_once(r#"},"snapshot":"#)
            .expect("the snapshot follows the game");
        assert_eq!(
            after_the_game,
            r#"null,"fixture_index":null,"competition_id":null,"fixture_id":null,"mode":null,"round_summary":null,"cup_round_summaries":[],"results":[]}"#
        );
    }

    /// Given a manager the board sacks today
    /// When he continues, and the reply is sent
    /// Then it says so, with the game he is out of work in and the nulls of a day that passed
    #[test]
    fn the_text_of_a_day_in_a_mode_that_sacks_the_manager() {
        let text = text_in_mode("live", make_game_about_to_sack_the_manager());

        assert!(text.starts_with(r#"{"action":"fired","game":{"#));
        let (_, after_the_game) = text
            .rsplit_once(r#"},"snapshot":"#)
            .expect("the snapshot follows the game");
        assert!(
            after_the_game.starts_with(
                r#"null,"fixture_index":null,"competition_id":null,"fixture_id":null,"mode":null,"round_summary":"#
            ),
            "{after_the_game}"
        );
        let reply: Value = serde_json::from_str(&text).expect("a reply is JSON");
        assert!(reply["game"]["manager"]["team_id"].is_null());
    }

    /// Given a manager who left his club on an earlier day, sacked or by his own choice
    /// When he continues without one
    /// Then the day just passes: it did not sack him
    #[test]
    fn a_manager_out_of_work_is_not_sacked_again_by_a_continue() {
        let mut game = make_game_about_to_sack_the_manager();
        game.manager.fire("2025-06-10");

        let text = text_in_mode("delegate", game);

        assert!(text.starts_with(r#"{"action":"advanced","game":{"#));
    }

    /// Given the user's match today
    /// When he opens it live, and the reply is sent
    /// Then it has the match, and a null for the game
    #[test]
    fn the_text_of_a_live_match_opened_in_a_mode() {
        let text = text_in_mode("live", make_round_summary_game());

        assert!(text.starts_with(r#"{"action":"live_match","game":null,"snapshot":{"phase":"#));
        let (_, after_the_snapshot) = text
            .rsplit_once(r#"},"fixture_index":"#)
            .expect("the fixture follows the snapshot");
        assert!(
            after_the_snapshot.starts_with(
                r#"0,"competition_id":"league1","fixture_id":"fix1","mode":"live","round_summary":{"matchday":1,"#
            ),
            "{after_the_snapshot}"
        );
        assert!(
            after_the_snapshot.ends_with(r#"},"cup_round_summaries":[],"results":[]}"#),
            "{after_the_snapshot}"
        );
    }

    /// Given a manager on a warning whose board stands at 5, and his next match thirty days away
    /// When the MCP skip runs
    /// Then the board sacks him on the first day and the skip ends there, fired after one day,
    ///      the manager out of work
    #[cfg(feature = "mcp")]
    #[test]
    fn the_mcp_skip_reports_a_sacking_on_the_way() {
        use crate::mcp_server::tools_impl::time::skip_to_match_day_in;
        use mcp_results::time::SkipToMatchDay;
        let state = StateManager::new();
        state.set_game(make_game_about_to_sack_the_manager());

        let outcome = skip_to_match_day_in(&state).expect("the skip answers");

        assert_eq!(outcome, SkipToMatchDay::Fired { days_advanced: 1 });
        let employed = state.get_game(|g| g.manager.team_id.clone()).unwrap();
        assert_eq!(employed, None);
    }

    /// A game whose user's club has a cup tie `cup_in_days` from today, in `game.competitions` only
    /// (the `game.league` mirror never holds a cup), and its next league match twenty days away.
    fn state_with_a_cup_tie_in(cup_in_days: i64) -> (StateManager, Moment) {
        let mut game = make_game_with_matchday();
        let start = game.clock.now();
        let date_in = |days: i64| start.day().add_days(days).to_iso();
        let mut league = game.league.clone().expect("the game has a league");
        league.fixtures[0].date = date_in(20);
        let mut cup = league.clone();
        cup.id = "cup-1".to_string();
        cup.fixtures[0].id = "cup-tie".to_string();
        cup.fixtures[0].competition_id = "cup-1".to_string();
        cup.fixtures[0].competition = FixtureCompetition::Cup;
        cup.fixtures[0].date = date_in(cup_in_days);
        game.league = Some(league.clone());
        game.competitions = vec![league, cup];
        let state = StateManager::new();
        state.set_game(game);
        (state, start)
    }

    /// The game's date and the cup tie's status.
    #[cfg(feature = "mcp")]
    fn clock_and_cup_tie(state: &StateManager) -> (Moment, FixtureStatus) {
        state
            .get_game(|g| (g.clock.now(), g.competitions[1].fixtures[0].status.clone()))
            .expect("a game")
    }

    /// Given a cup tie for the user's club today, and his next league match twenty days away
    /// When the MCP skip runs
    /// Then it stops at once on the match day, as the screen's skip does, and the cup tie is still
    ///      to be played (#1193: it aimed at the league match in the mirror and simulated the cup
    ///      tie on the way)
    #[cfg(feature = "mcp")]
    #[test]
    fn the_mcp_skip_stops_on_a_cup_tie_instead_of_playing_it() {
        use crate::mcp_server::tools_impl::time::skip_to_match_day_in;
        use mcp_results::time::SkipToMatchDay;
        let (state, start) = state_with_a_cup_tie_in(0);

        let outcome = skip_to_match_day_in(&state).expect("the skip answers");

        assert_eq!(outcome, SkipToMatchDay::MatchDayToday {});
        assert_eq!(clock_and_cup_tie(&state), (start, FixtureStatus::Scheduled));
    }

    /// Given a match day and a day without a match
    /// When the skip recap checks arrival
    /// Then only the match day counts as reaching the fixture.
    #[test]
    fn a_skip_ending_on_the_users_match_day_arrived_on_it_whichever_day_it_is() {
        let mut game = make_game_with_matchday();
        let today = game.clock.today().to_iso();
        game.league.as_mut().unwrap().fixtures[0].date = today;
        game.competitions = vec![game.league.clone().unwrap()];
        assert!(super::arrived_on_the_match_day(&game));

        game.clock.advance_days(1);
        assert!(!super::arrived_on_the_match_day(&game));
    }

    /// Given a cup tie for the user's club tomorrow, and his next league match twenty days away
    /// When the MCP skip runs
    /// Then it skips one day and stops on the cup tie's day with the tie still to be played (#1193:
    ///      it aimed at the league match in the mirror and played the cup tie on the way)
    #[cfg(feature = "mcp")]
    #[test]
    fn the_mcp_skip_stops_on_the_day_of_a_cup_tie_before_the_league_match() {
        use crate::mcp_server::tools_impl::time::skip_to_match_day_in;
        use mcp_results::time::SkipToMatchDay;
        let (state, start) = state_with_a_cup_tie_in(1);
        let tomorrow = start.add_days(1);

        let outcome = skip_to_match_day_in(&state).expect("the skip answers");

        assert_eq!(
            outcome,
            SkipToMatchDay::Skipped {
                days_advanced: 1,
                target_date: tomorrow.day().to_iso(),
            }
        );
        assert_eq!(
            clock_and_cup_tie(&state),
            (tomorrow, FixtureStatus::Scheduled)
        );
    }

    /// Given career B is active (token 2) and a screen still holds career A's token (1)
    /// When each way of advancing time arrives with A's token
    /// Then each is refused with the career-changed key and career B's clock, messages and stats
    ///      are untouched; with B's own token (or Active) the same call advances.
    #[test]
    fn an_advance_meant_for_a_replaced_career_writes_nothing_to_the_new_one() {
        use ofm_core::state::Career;
        let state = StateManager::new();
        let mut career_b = make_game_with_matchday();
        career_b.career_token = 2;
        let started = career_b.clock.now();
        state.set_game(career_b);
        state.set_stats_state(StatsState::default());
        let stale = Career::Token(1);
        let refused = |result: Result<(), String>| {
            assert_eq!(result, Err("be.error.careerChanged".to_string()));
        };

        refused(super::advance_time_internal(&state, stale).map(|_| ()));
        refused(super::advance_time_with_mode_internal(&state, stale, "delegate").map(|_| ()));
        refused(super::advance_time_with_mode_internal(&state, stale, "live").map(|_| ()));
        refused(super::skip_to_match_day_internal(&state, stale).map(|_| ()));
        refused(super::advance_one_day_internal(&state, stale).map(|_| ()));
        refused(super::advance_to_next_event_internal(&state, stale).map(|_| ()));

        assert_eq!(state.get_game(|game| game.clock.now()), Some(started));
        let stats = state.get_stats_state(|current| current.clone()).unwrap();
        assert!(stats.player_matches().next().is_none() && stats.team_matches().next().is_none());
        assert!(state.take_live_match().is_none());
        let advanced = super::advance_time_internal(&state, Career::Token(2)).unwrap();
        assert!(advanced.clock.now() > started);
    }

    #[test]
    fn healthy_squad_with_no_urgent_messages_has_no_blockers() {
        let game = make_game(11);

        let blockers = blockers_as_sent(&game);

        assert!(blockers.is_empty());
    }

    #[test]
    fn injured_starters_trigger_injury_and_incomplete_xi_blockers() {
        let mut game = make_game(11);
        for player_id in ["p2", "p5"] {
            let player = game
                .players
                .iter_mut()
                .find(|player| player.id == player_id)
                .unwrap();
            player.injury = Some(Injury {
                name: "Hamstring".to_string(),
                days_remaining: 7,
            });
        }

        let blockers = blockers_as_sent(&game);

        let injured = blocker_by_id(&blockers, "injured_xi").unwrap();
        assert_eq!(
            injured.get("severity").and_then(Value::as_str),
            Some("warn")
        );
        assert_eq!(injured.get("tab").and_then(Value::as_str), Some("Squad"));
        assert_eq!(
            injured.get("text_key").and_then(Value::as_str),
            Some("notifications.blockers.injuredXi")
        );
        assert_eq!(
            injured
                .get("text_params")
                .and_then(|params| params.get("count"))
                .and_then(Value::as_str),
            Some("2")
        );
        assert_eq!(
            injured
                .get("text_params")
                .and_then(|params| params.get("players"))
                .and_then(Value::as_str),
            Some("Player 2, Player 5")
        );

        let incomplete = blocker_by_id(&blockers, "incomplete_xi").unwrap();
        assert_eq!(
            incomplete.get("severity").and_then(Value::as_str),
            Some("warn")
        );
        assert_eq!(incomplete.get("tab").and_then(Value::as_str), Some("Squad"));
        assert_eq!(
            incomplete.get("text_key").and_then(Value::as_str),
            Some("notifications.blockers.incompleteXi")
        );
        assert_eq!(
            incomplete
                .get("text_params")
                .and_then(|params| params.get("count"))
                .and_then(Value::as_str),
            Some("9")
        );
    }

    fn injure(game: &mut Game, player_id: &str) {
        let player = game.players.iter_mut().find(|p| p.id == player_id).unwrap();
        player.injury = Some(Injury {
            name: "Hamstring".to_string(),
            days_remaining: 7,
        });
    }

    /// Given a squad of twelve with ten healthy, one of the two injured a saved starter
    /// When the blocker check runs
    /// Then it names both problems, the injured starter and the eleven that cannot be filled, each
    ///      with its own count
    #[test]
    fn one_injured_starter_in_a_squad_of_ten_healthy_gives_both_blockers() {
        let mut game = make_game(12);
        injure(&mut game, "p2");
        injure(&mut game, "p12");
        let state = StateManager::new();
        state.set_game(game);

        let blockers = super::check_blocking_actions_internal(&state).expect("the check answers");

        let told: Vec<(&str, &str)> = blockers
            .iter()
            .map(|blocker| (blocker.id, blocker.text_params["count"].as_str()))
            .collect();
        assert_eq!(told, [("injured_xi", "1"), ("incomplete_xi", "10")]);
    }

    /// Given a club that has saved no eleven, with ten healthy players out of eleven
    /// When the blocker check runs
    /// Then it says the eleven cannot be filled: having saved none does not hide it
    #[test]
    fn a_club_with_no_saved_eleven_is_still_told_it_cannot_field_one() {
        let mut game = make_game(11);
        game.teams[0].starting_xi_ids.clear();
        injure(&mut game, "p2");
        let state = StateManager::new();
        state.set_game(game);

        let blockers = super::check_blocking_actions_internal(&state).expect("the check answers");

        let ids: Vec<&str> = blockers.iter().map(|blocker| blocker.id).collect();
        assert_eq!(ids, ["incomplete_xi"]);
    }

    /// Given no active game
    /// When the blocker check runs
    /// Then it is an error and not an empty list, which would read as nothing to settle
    #[test]
    fn the_blocker_check_without_a_game_is_an_error() {
        let answer = super::check_blocking_actions_internal(&StateManager::new());

        assert_eq!(answer, Err("be.error.noActiveGameSession".to_string()));
    }

    #[test]
    fn incomplete_xi_is_not_reported_when_roster_has_fewer_than_eleven_players() {
        let mut game = make_game(10);
        let player = game
            .players
            .iter_mut()
            .find(|player| player.id == "p3")
            .unwrap();
        player.injury = Some(Injury {
            name: "Knee".to_string(),
            days_remaining: 14,
        });

        let blockers = blockers_as_sent(&game);

        assert!(blocker_by_id(&blockers, "injured_xi").is_some());
        assert!(blocker_by_id(&blockers, "incomplete_xi").is_none());
        assert!(blocker_by_id(&blockers, "squad_size_crisis").is_some());
    }

    #[test]
    fn unsafe_planned_contract_exits_trigger_squad_crisis_blocker() {
        let mut game = make_game(11);
        mark_player_let_expire(&mut game, "p11");

        let blockers = blockers_as_sent(&game);

        let planned_exit = blocker_by_id(&blockers, "planned_contract_exit_crisis").unwrap();
        assert_eq!(
            planned_exit.get("severity").and_then(Value::as_str),
            Some("warn")
        );
        assert_eq!(
            planned_exit.get("tab").and_then(Value::as_str),
            Some("Squad")
        );
        assert_eq!(
            planned_exit.get("text_key").and_then(Value::as_str),
            Some("notifications.blockers.plannedContractExitCrisis")
        );
        assert_eq!(
            planned_exit
                .get("text_params")
                .and_then(|params| params.get("healthyPlayers"))
                .and_then(Value::as_str),
            Some("10")
        );
        assert_eq!(
            planned_exit
                .get("text_params")
                .and_then(|params| params.get("players"))
                .and_then(Value::as_str),
            Some("Player 11")
        );
    }

    #[test]
    fn safe_planned_contract_exits_do_not_trigger_squad_crisis_blocker() {
        let mut game = make_game(12);
        mark_player_let_expire(&mut game, "p12");

        let blockers = blockers_as_sent(&game);

        assert!(blocker_by_id(&blockers, "planned_contract_exit_crisis").is_none());
    }

    #[test]
    fn incomplete_xi_is_not_reported_when_a_partial_saved_lineup_can_be_filled_by_healthy_players()
    {
        let mut game = make_game(11);
        game.teams[0].starting_xi_ids = vec![
            "p1".to_string(),
            "p2".to_string(),
            "p3".to_string(),
            "p4".to_string(),
            "p5".to_string(),
            "p6".to_string(),
            "p7".to_string(),
            "p8".to_string(),
        ];

        let blockers = blockers_as_sent(&game);

        assert!(blocker_by_id(&blockers, "injured_xi").is_none());
        assert!(blocker_by_id(&blockers, "incomplete_xi").is_none());
    }

    #[test]
    fn only_unread_urgent_messages_produce_message_blockers() {
        let mut game = make_game(11);
        game.messages = vec![
            make_message("urgent-1", MessagePriority::Urgent, false),
            make_message("urgent-2", MessagePriority::Urgent, false),
            make_message("urgent-read", MessagePriority::Urgent, true),
            make_message("high", MessagePriority::High, false),
        ];

        let blockers = blockers_as_sent(&game);

        assert_eq!(blockers.len(), 1);
        let urgent = blocker_by_id(&blockers, "urgent_messages").unwrap();
        assert_eq!(urgent.get("severity").and_then(Value::as_str), Some("info"));
        assert_eq!(urgent.get("tab").and_then(Value::as_str), Some("Inbox"));
        assert_eq!(
            urgent.get("text_key").and_then(Value::as_str),
            Some("notifications.blockers.urgentMessages")
        );
        assert_eq!(
            urgent
                .get("text_params")
                .and_then(|params| params.get("count"))
                .and_then(Value::as_str),
            Some("2")
        );
    }

    /// Given an unread urgent message dated tomorrow, which the inbox does not show yet
    /// When the blockers are worked out
    /// Then none is about mail: there is nothing in the inbox to read
    #[test]
    fn urgent_mail_dated_ahead_of_the_clock_produces_no_blocker() {
        let mut game = make_game(11);
        let mut tomorrow = make_message("urgent-1", MessagePriority::Urgent, false);
        tomorrow.date = "2025-06-16".to_string();
        game.messages = vec![tomorrow];

        assert!(blocker_by_id(&blockers_as_sent(&game), "urgent_messages").is_none());
    }

    #[test]
    fn key_player_contract_risk_triggers_squad_blocker() {
        let mut game = make_game(11);

        let first_key_player = game
            .players
            .iter_mut()
            .find(|player| player.id == "p10")
            .unwrap();
        first_key_player.stage_contract_end(Some("2025-08-01".to_string()));
        first_key_player.stage_wage(35_000);
        first_key_player.attributes.pace = 92;
        first_key_player.attributes.shooting = 94;
        first_key_player.attributes.dribbling = 90;

        let second_key_player = game
            .players
            .iter_mut()
            .find(|player| player.id == "p11")
            .unwrap();
        second_key_player.stage_contract_end(Some("2025-09-01".to_string()));
        second_key_player.stage_wage(25_000);
        second_key_player.attributes.pace = 90;
        second_key_player.attributes.shooting = 91;
        second_key_player.attributes.dribbling = 89;

        let blockers = blockers_as_sent(&game);

        let contract_blocker = blocker_by_id(&blockers, "key_contract_risk").unwrap();
        assert_eq!(
            contract_blocker.get("severity").and_then(Value::as_str),
            Some("warn")
        );
        assert_eq!(
            contract_blocker.get("tab").and_then(Value::as_str),
            Some("Squad")
        );

        assert_eq!(
            contract_blocker.get("text_key").and_then(Value::as_str),
            Some("notifications.blockers.keyContractRisk")
        );
        assert_eq!(
            contract_blocker
                .get("text_params")
                .and_then(|params| params.get("players"))
                .and_then(Value::as_str),
            Some("Player 10, Player 11")
        );
    }

    /// Given a club with no saved eleven whose manager moved both central-midfield slots of its
    ///       4-4-2 to defensive midfield, with an expiring natural centre midfielder and an expiring
    ///       natural defensive midfielder (and one more of each, not expiring)
    /// When the blockers are computed
    /// Then the key-contract risk names the defensive midfielder the match selects, and not the
    ///      centre midfielder it benches: it reads the eleven the match picks from the club's slots.
    #[test]
    fn the_contract_risk_reads_the_eleven_the_match_picks_from_the_slots_the_manager_moved() {
        let mut game = make_game(11);
        let slots = ofm_core::player_rating::formation_slots("4-4-2");
        // The four competitors first, so the stable sort by rating keeps them at the front.
        let mut roster = vec![
            make_player(
                "dm_exp",
                "DM Expiring",
                "team1",
                Position::DefensiveMidfielder,
            ),
            make_player(
                "cm_exp",
                "CM Expiring",
                "team1",
                Position::CentralMidfielder,
            ),
            make_player("dm_b", "DM Other", "team1", Position::DefensiveMidfielder),
            make_player("cm_b", "CM Other", "team1", Position::CentralMidfielder),
        ];
        for (index, slot) in slots.iter().enumerate() {
            if index != 6 && index != 7 {
                roster.push(make_player(
                    &format!("n{index}"),
                    &format!("Natural {index}"),
                    "team1",
                    slot.clone(),
                ));
            }
        }
        for player in &mut roster {
            player.natural_position = player.position.clone();
        }
        for id in ["dm_exp", "cm_exp"] {
            let player = roster.iter_mut().find(|player| player.id == id).unwrap();
            player.stage_contract_end(Some("2025-08-01".to_string()));
        }
        game.players = roster;
        let mut moved = slots;
        moved[6] = Position::DefensiveMidfielder;
        moved[7] = Position::DefensiveMidfielder;
        let team = &mut game.teams[0];
        team.formation = "4-4-2".to_string();
        team.starting_xi_ids.clear();
        team.slot_positions = moved;

        let blockers = blockers_as_sent(&game);

        let risk =
            blocker_by_id(&blockers, "key_contract_risk").expect("a selected player expires");
        assert_eq!(
            risk.get("text_params")
                .and_then(|params| params.get("players"))
                .and_then(Value::as_str),
            Some("DM Expiring")
        );
    }

    #[test]
    fn large_at_risk_wage_share_triggers_finance_blocker() {
        let mut game = make_game(11);
        game.teams[0].wage_budget = 50_000;

        let first_risk = game
            .players
            .iter_mut()
            .find(|player| player.id == "p10")
            .unwrap();
        first_risk.stage_contract_end(Some("2025-08-01".to_string()));
        first_risk.stage_wage(35_000);

        let second_risk = game
            .players
            .iter_mut()
            .find(|player| player.id == "p11")
            .unwrap();
        second_risk.stage_contract_end(Some("2025-09-01".to_string()));
        second_risk.stage_wage(25_000);

        let blockers = blockers_as_sent(&game);

        let finance_blocker = blocker_by_id(&blockers, "contract_wage_risk").unwrap();
        assert_eq!(
            finance_blocker.get("severity").and_then(Value::as_str),
            Some("warn")
        );
        assert_eq!(
            finance_blocker.get("tab").and_then(Value::as_str),
            Some("Finances")
        );

        assert_eq!(
            finance_blocker.get("text_key").and_then(Value::as_str),
            Some("notifications.blockers.contractWageRisk")
        );
        assert_eq!(
            finance_blocker
                .get("text_params")
                .and_then(|params| params.get("amount"))
                .and_then(Value::as_str),
            Some("60000")
        );
    }

    #[test]
    fn let_expire_intent_suppresses_contract_pressure_blockers() {
        let mut game = make_game(12);
        game.teams[0].wage_budget = 50_000;

        let first_key_player = game
            .players
            .iter_mut()
            .find(|player| player.id == "p10")
            .unwrap();
        first_key_player.stage_contract_end(Some("2025-08-01".to_string()));
        first_key_player.stage_wage(35_000);
        first_key_player.attributes.pace = 92;
        first_key_player.attributes.shooting = 94;
        first_key_player.attributes.dribbling = 90;
        first_key_player.morale_core.renewal_state = Some(ContractRenewalState {
            status: RenewalSessionStatus::Blocked,
            manager_blocked_until: None,
            last_attempt_date: Some("2025-06-15".to_string()),
            last_assistant_attempt_date: None,
            last_outcome: None,
            conversation_round: 0,
            exit_intent: Some(ContractExitIntent::LetExpire {
                set_on: "2025-06-15".to_string(),
                reason: Some("test".to_string()),
            }),
        });

        let second_key_player = game
            .players
            .iter_mut()
            .find(|player| player.id == "p11")
            .unwrap();
        second_key_player.stage_contract_end(Some("2025-09-01".to_string()));
        second_key_player.stage_wage(25_000);
        second_key_player.attributes.pace = 90;
        second_key_player.attributes.shooting = 91;
        second_key_player.attributes.dribbling = 89;
        second_key_player.morale_core.renewal_state = Some(ContractRenewalState {
            status: RenewalSessionStatus::Blocked,
            manager_blocked_until: None,
            last_attempt_date: Some("2025-06-15".to_string()),
            last_assistant_attempt_date: None,
            last_outcome: None,
            conversation_round: 0,
            exit_intent: Some(ContractExitIntent::LetExpire {
                set_on: "2025-06-15".to_string(),
                reason: Some("test".to_string()),
            }),
        });

        let blockers = blockers_as_sent(&game);

        assert!(blocker_by_id(&blockers, "key_contract_risk").is_none());
        assert!(blocker_by_id(&blockers, "contract_wage_risk").is_none());
        assert!(blocker_by_id(&blockers, "planned_contract_exit_crisis").is_some());
    }

    fn make_round_summary_game() -> Game {
        let clock = GameClock::at(Day::from_ymd(2025, 6, 15).unwrap().noon());
        let mut manager = Manager::new(
            "mgr1".to_string(),
            "Alex".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team1".to_string());

        let teams = vec![
            Team::new(
                "team1".to_string(),
                "Test FC".to_string(),
                "TST".to_string(),
                "England".to_string(),
                "Testville".to_string(),
                "Test Ground".to_string(),
                20_000,
            ),
            Team::new(
                "team2".to_string(),
                "Rival FC".to_string(),
                "RIV".to_string(),
                "England".to_string(),
                "Rivaltown".to_string(),
                "Rival Ground".to_string(),
                20_000,
            ),
            Team::new(
                "team3".to_string(),
                "Third FC".to_string(),
                "THI".to_string(),
                "England".to_string(),
                "Thirdtown".to_string(),
                "Third Ground".to_string(),
                20_000,
            ),
            Team::new(
                "team4".to_string(),
                "Fourth FC".to_string(),
                "FOU".to_string(),
                "England".to_string(),
                "Fourthtown".to_string(),
                "Fourth Ground".to_string(),
                20_000,
            ),
        ];

        let mut players = Vec::new();
        for (team_id, prefix) in [
            ("team1", "a"),
            ("team2", "b"),
            ("team3", "c"),
            ("team4", "d"),
        ] {
            players.push(make_player(
                &format!("{}-gk", prefix),
                &format!("{} GK", prefix),
                team_id,
                Position::Goalkeeper,
            ));
            for idx in 0..4 {
                players.push(make_player(
                    &format!("{}-def{}", prefix, idx),
                    &format!("{} Def{}", prefix, idx),
                    team_id,
                    Position::Defender,
                ));
            }
            for idx in 0..4 {
                players.push(make_player(
                    &format!("{}-mid{}", prefix, idx),
                    &format!("{} Mid{}", prefix, idx),
                    team_id,
                    Position::Midfielder,
                ));
            }
            for idx in 0..2 {
                players.push(make_player(
                    &format!("{}-fwd{}", prefix, idx),
                    &format!("{} Fwd{}", prefix, idx),
                    team_id,
                    Position::Forward,
                ));
            }
        }

        let league = domain::league::League {
            id: "league1".to_string(),
            name: "Test League".to_string(),
            season: 1,
            fixtures: vec![
                domain::league::Fixture {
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
                    status: domain::league::FixtureStatus::Scheduled,
                    result: None,
                },
            ],
            standings: vec![
                domain::league::StandingEntry::new("team1".to_string()),
                domain::league::StandingEntry::new("team2".to_string()),
                domain::league::StandingEntry::new("team3".to_string()),
                domain::league::StandingEntry::new("team4".to_string()),
            ],
            transfer_log: vec![],
            transfer_rumours: vec![],
            ..domain::league::League::default()
        };

        let mut game = Game::new(clock, manager, teams, players, vec![], vec![]);
        game.league = Some(league);
        game
    }

    /// The league of `make_round_summary_game` on 15 June: "fix2", between two other clubs, is
    /// today, the user's own match is three days away, and a match of the week before has been
    /// played. The user has reserves enough that no injury on the way leaves him short of eleven.
    fn make_game_with_another_clubs_match_today() -> Game {
        let mut game = make_round_summary_game();
        let mut league = game.league.take().expect("the game has a league");
        league.fixtures[0].date = "2025-06-18".to_string();
        let mut last_week = league.fixtures[1].clone();
        last_week.id = "fix0".to_string();
        last_week.date = "2025-06-07".to_string();
        last_week.status = FixtureStatus::Completed;
        last_week.result = Some(domain::league::MatchResult {
            home_goals: 9,
            away_goals: 8,
            ..Default::default()
        });
        league.fixtures.push(last_week);
        game.league = Some(league.clone());
        game.competitions = vec![league];
        game.players.extend((0..19).map(|idx| {
            let id = format!("reserve{idx}");
            make_player(&id, &id, "team1", Position::Midfielder)
        }));
        game
    }

    /// Advances `make_game_with_another_clubs_match_today`, and checks that the reply's recap is
    /// "fix2" alone, with the score the game in the same reply has for it.
    fn assert_the_recap_is_the_other_clubs_match(advance: Advance) -> Value {
        let reply = reply_of(advance, make_game_with_another_clubs_match_today());

        let played = &reply["game"]["competitions"][0]["fixtures"][1];
        assert_eq!(played["id"], "fix2");
        assert_eq!(
            reply["results"],
            serde_json::json!([{
                "date": "2025-06-15",
                "competition": "Test League",
                "international": false,
                "home_team": "Third FC",
                "away_team": "Fourth FC",
                "home_goals": played["result"]["home_goals"],
                "away_goals": played["result"]["away_goals"],
                "home_penalties": null,
                "away_penalties": null,
                "involves_user": false,
            }])
        );
        reply
    }

    /// Given a match of the user's league between two other clubs today, and one played last week
    /// When the user continues by one day
    /// Then the reply's recap is today's match alone, with its score
    #[test]
    fn a_continue_by_one_day_recaps_the_matches_of_that_day() {
        assert_the_recap_is_the_other_clubs_match(one_day);
    }

    /// Given a match of the user's league between two other clubs today, one played last week, and
    ///       the user's own match three days away
    /// When the user skips to his match day
    /// Then the skip passes three days, and its recap still has the match of the first
    #[test]
    fn a_skip_recaps_the_matches_from_its_first_day() {
        let reply = assert_the_recap_is_the_other_clubs_match(skip);

        assert_eq!(reply["action"], "arrived");
        assert_eq!(reply["days_skipped"], 3);
    }

    /// Given a match of the user's league between two other clubs today, and one played last week
    /// When the user continues to the next event
    /// Then wherever that is, the recap has the match of the first day
    #[test]
    fn a_continue_to_the_next_event_recaps_the_matches_from_its_first_day() {
        assert_the_recap_is_the_other_clubs_match(next_event);
    }

    /// Given a match today, when the advance mode is unknown, then the day stays unplayed.
    #[test]
    fn an_unknown_match_mode_cannot_advance_the_day() {
        let state = StateManager::new();
        let game = make_round_summary_game();
        let today = game.clock.now();
        state.set_game(game);

        let result =
            advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, "liv");

        assert_eq!(result.err().as_deref(), Some("be.error.unknownMatchMode"));
        assert_eq!(state.get_game(|game| game.clock.now()), Some(today));
        assert_eq!(state.get_game(|game| game.revision), Some(0));
        assert!(state.with_live_match(|_| ()).is_none());
    }

    /// Given a match today, when the caller chooses instant, then the day still advances.
    #[test]
    fn instant_remains_a_valid_way_to_advance_the_day() {
        let state = StateManager::new();
        let game = make_round_summary_game();
        let today = game.clock.now();
        state.set_game(game);

        let response =
            advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, "instant")
                .unwrap();

        assert!(matches!(
            response.outcome,
            ModeAdvanceOutcome::Advanced { .. }
        ));
        assert!(state.get_game(|game| game.clock.now()).unwrap() > today);
        assert!(state.with_live_match(|_| ()).is_none());
    }

    #[test]
    fn advance_time_with_mode_live_returns_partial_round_summary() {
        let state = StateManager::new();
        state.set_game(make_round_summary_game());

        let response =
            advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, "live")
                .expect("live advance response");

        let ModeAdvanceOutcome::LiveMatch {
            competition_id,
            fixture_id,
            ..
        } = response.outcome
        else {
            panic!("the match is opened");
        };
        assert_eq!(competition_id, "league1");
        assert_eq!(fixture_id, "fix1");
        let round_summary = response.round_summary.expect("round summary");
        assert!(!round_summary.is_complete);
        assert_eq!(round_summary.pending_fixture_count, 1);
        assert_eq!(round_summary.completed_results.len(), 1);
    }

    #[test]
    fn advance_time_with_mode_delegate_returns_completed_round_summary() {
        let state = StateManager::new();
        state.set_game(make_round_summary_game());

        let response =
            advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, "delegate")
                .expect("delegate advance response");

        assert!(matches!(
            response.outcome,
            ModeAdvanceOutcome::Advanced { .. }
        ));
        let round_summary = response.round_summary.expect("round summary");
        assert!(round_summary.is_complete);
        assert_eq!(round_summary.pending_fixture_count, 0);
        assert_eq!(round_summary.completed_results.len(), 2);
    }

    /// Given the user's match day, reached a day at a time, and an opponent with nobody to field
    /// When the day is asked for again, and then the match is started live
    /// Then the first stops on the match and leaves it to be played, and the second settles it as a
    ///      forfeit and moves on to the next day.
    #[test]
    fn a_match_day_reached_day_by_day_ends_in_a_forfeit_when_the_opponent_has_nobody() {
        let mut game = make_game_with_competition_matchday();
        game.players
            .retain(|player| player.team_id.as_deref() != Some("team2"));
        let match_day = game.clock.now();
        let state = StateManager::new();
        state.set_game(game);

        let stopped = super::advance_one_day_internal(&state, ofm_core::state::Career::Active)
            .expect("advance_one_day result");
        assert!(
            matches!(stopped.outcome, OneDayOutcome::MatchDay { .. }),
            "{:?}",
            stopped.outcome
        );
        let played =
            advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, "live")
                .expect("the day goes on");

        let ModeAdvanceOutcome::Advanced { game, .. } = played.outcome else {
            panic!("a day that is over hands back the game");
        };
        assert_eq!(game.clock.now(), match_day.add_days(1));
        let result = game.competitions[0].fixtures[0].result.as_ref();
        assert_eq!(
            result.map(|result| (result.home_goals, result.away_goals)),
            Some((3, 0))
        );
    }

    #[test]
    fn advance_one_day_stops_on_match_day_without_advancing() {
        let state = StateManager::new();
        // Must use a competition-based fixture because user_has_scheduled_match_on
        // checks game.competitions, not the legacy game.league mirror.
        state.set_game(make_game_with_competition_matchday());

        let result = super::advance_one_day_internal(&state, ofm_core::state::Career::Active)
            .expect("advance_one_day result");
        let result = as_sent(result);

        assert_eq!(
            result.get("action").and_then(Value::as_str),
            Some("match_day")
        );
        // Clock must not have advanced — the match should be played interactively.
        // The response's game is a reader's copy, which does not read back as a game: the date is
        // read from the live game, which is where the day moved (or did not).
        let game_date = state.get_game(|game| game.clock.today().to_iso()).unwrap();
        assert!(
            result["game"]["clock"]["current_date"]
                .as_str()
                .is_some_and(|date| date.starts_with(&game_date)),
            "the response the screens read carries the same day"
        );
        assert_eq!(
            game_date, "2025-06-15",
            "clock must not advance on a match day stop"
        );
    }

    #[test]
    fn advance_one_day_stops_on_blocker_without_advancing() {
        let state = StateManager::new();
        let mut game = make_game(11);
        // Inject two injured starters to trigger the injured_xi blocker.
        for player_id in ["p2", "p5"] {
            let player = game.players.iter_mut().find(|p| p.id == player_id).unwrap();
            player.injury = Some(Injury {
                name: "Hamstring".to_string(),
                days_remaining: 7,
            });
        }
        state.set_game(game);

        let result = super::advance_one_day_internal(&state, ofm_core::state::Career::Active)
            .expect("advance_one_day result");
        let result = as_sent(result);

        assert_eq!(
            result.get("action").and_then(Value::as_str),
            Some("blocked")
        );
        let blockers = result.get("blockers").and_then(Value::as_array).unwrap();
        assert!(!blockers.is_empty(), "blockers array must be populated");
    }

    #[test]
    fn advance_one_day_advances_quiet_day_and_returns_date() {
        let state = StateManager::new();
        // No match today, no blockers.
        state.set_game(make_game(11));

        let result = super::advance_one_day_internal(&state, ofm_core::state::Career::Active)
            .expect("advance_one_day result");
        let result = as_sent(result);

        assert_eq!(
            result.get("action").and_then(Value::as_str),
            Some("advanced")
        );
        assert_eq!(
            result.get("date").and_then(Value::as_str),
            Some("2025-06-15"),
            "returned date must be the day that was processed"
        );
        // Game clock should now be 2025-06-16.
        // The response's game is a reader's copy, which does not read back as a game: the date is
        // read from the live game, which is where the day moved (or did not).
        let game_date = state.get_game(|game| game.clock.today().to_iso()).unwrap();
        assert!(
            result["game"]["clock"]["current_date"]
                .as_str()
                .is_some_and(|date| date.starts_with(&game_date)),
            "the response the screens read carries the same day"
        );
        assert_eq!(game_date, "2025-06-16");
    }

    #[test]
    fn advance_one_day_while_unemployed_advances_instead_of_refiring() {
        let state = StateManager::new();
        let mut game = make_game(11);
        // Manager sacked on an earlier day; the digest keeps calling
        // advance_one_day while job hunting, and each quiet day must advance
        // rather than re-report the old dismissal as a fresh "fired" stop.
        game.manager.fire("2025-06-10");
        state.set_game(game);

        let result = super::advance_one_day_internal(&state, ofm_core::state::Career::Active)
            .expect("advance_one_day result");
        let result = as_sent(result);

        assert_eq!(
            result.get("action").and_then(Value::as_str),
            Some("advanced")
        );
        // The response's game is a reader's copy, which does not read back as a game: the date is
        // read from the live game, which is where the day moved (or did not).
        let game_date = state.get_game(|game| game.clock.today().to_iso()).unwrap();
        assert!(
            result["game"]["clock"]["current_date"]
                .as_str()
                .is_some_and(|date| date.starts_with(&game_date)),
            "the response the screens read carries the same day"
        );
        assert_eq!(game_date, "2025-06-16");
    }

    // -----------------------------------------------------------------------
    // A dial saved before kick-off reaches the match waiting to be played
    // -----------------------------------------------------------------------

    /// The user's side as the live session holds it (the engine's own copy of the team, which
    /// is what the match is played with), and the match's phase.
    fn user_side_and_phase(state: &StateManager) -> (engine::MatchPhase, engine::TeamData) {
        let snapshot = state
            .with_live_match(|session| session.snapshot())
            .expect("a live match session exists after a live advance");
        let side = [snapshot.home_team, snapshot.away_team]
            .into_iter()
            .find(|team| team.id == "team1")
            .expect("the user's club is one of the two sides");
        (snapshot.phase, side)
    }

    /// The user's side while the match still waits at kick-off.
    fn user_side_before_kick_off(state: &StateManager) -> engine::TeamData {
        let (phase, side) = user_side_and_phase(state);
        assert_eq!(phase, engine::MatchPhase::PreKickOff);
        side
    }

    /// The round-summary game with the user's fixture turned round, so team1 plays away.
    fn make_round_summary_game_away() -> Game {
        let mut game = make_round_summary_game();
        for league in game.league.iter_mut().chain(game.competitions.iter_mut()) {
            for fixture in league.fixtures.iter_mut().filter(|f| f.id == "fix1") {
                std::mem::swap(&mut fixture.home_team_id, &mut fixture.away_team_id);
            }
        }
        game
    }

    /// What the pre-match screen does when the user raises the defensive line.
    fn set_defensive_line_high(state: &StateManager) {
        crate::commands::squad::set_tactics_phase_internal(
            state,
            ofm_core::state::Career::Active,
            crate::commands::squad::TacticsPhasePatch {
                defensive_line: Some("High".to_string()),
                ..Default::default()
            },
        )
        .expect("the dial is stored on the user's team");
    }

    /// Given an active career whose user team has a live match waiting at kick-off (built by
    /// the live advance, as on match day),
    /// When the user raises the defensive line to High on the pre-match screen,
    /// Then the match about to be played uses a high defensive line.
    #[test]
    fn a_dial_changed_before_kick_off_reaches_the_match() {
        let state = StateManager::new();
        state.set_game(make_round_summary_game());
        advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, "live")
            .expect("live advance response");
        assert_ne!(
            user_side_before_kick_off(&state).tactics.defensive_line,
            engine::DefensiveLine::High,
            "the fixture must start from a different line, or the test proves nothing"
        );

        set_defensive_line_high(&state);

        let stored_line = state
            .get_game(|game| game.teams[0].tactics_phase.defensive_line.clone())
            .expect("active game");
        assert_eq!(stored_line, domain::team::DefensiveLine::High);
        assert_eq!(
            user_side_before_kick_off(&state).tactics.defensive_line,
            engine::DefensiveLine::High,
            "the live session must play with the defensive line set before kick-off"
        );
    }

    /// Given an active career whose user team plays away, with the match waiting at kick-off,
    /// When the user raises the defensive line on the pre-match screen,
    /// Then the away side of the match plays with the high line.
    #[test]
    fn a_dial_changed_before_kick_off_reaches_an_away_match() {
        let state = StateManager::new();
        state.set_game(make_round_summary_game_away());
        advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, "live")
            .expect("live advance response");
        let away_id = state
            .with_live_match(|session| session.snapshot().away_team.id)
            .expect("a live match session exists");
        assert_eq!(
            away_id, "team1",
            "the fixture must put the user's club away"
        );
        assert_ne!(
            user_side_before_kick_off(&state).tactics.defensive_line,
            engine::DefensiveLine::High
        );

        set_defensive_line_high(&state);

        assert_eq!(
            user_side_before_kick_off(&state).tactics.defensive_line,
            engine::DefensiveLine::High
        );
    }

    /// Given an active career whose user team already has a high defensive line on the eve of
    /// match day,
    /// When the live advance builds the match session,
    /// Then the session carries it: so a failure in the tests above is the missing hand-over to
    /// a session already built, not the domain-to-engine mapping of the dial.
    #[test]
    fn a_dial_set_before_the_session_is_built_reaches_the_match() {
        let state = StateManager::new();
        state.set_game(make_round_summary_game());
        set_defensive_line_high(&state);

        advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, "live")
            .expect("live advance response");

        assert_eq!(
            user_side_before_kick_off(&state).tactics.defensive_line,
            engine::DefensiveLine::High
        );
    }

    /// Given a user team whose live match has already kicked off,
    /// When the user saves a high defensive line on the team,
    /// Then the match in play keeps its line: once it has started, only the live commands
    /// change it.
    #[test]
    fn a_dial_saved_after_kick_off_leaves_the_match_alone() {
        let state = StateManager::new();
        state.set_game(make_round_summary_game());
        advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, "live")
            .expect("live advance response");
        crate::application::live_match::step_live_match(&state, ofm_core::state::Career::Active, 1)
            .expect("the match kicks off");
        let (phase, side) = user_side_and_phase(&state);
        assert_ne!(
            phase,
            engine::MatchPhase::PreKickOff,
            "the match must have started"
        );
        let line_at_kick_off = side.tactics.defensive_line;
        assert_ne!(line_at_kick_off, engine::DefensiveLine::High);

        set_defensive_line_high(&state);

        let (_, side) = user_side_and_phase(&state);
        assert_eq!(side.tactics.defensive_line, line_at_kick_off);
    }

    // -----------------------------------------------------------------------
    // A role saved before kick-off reaches the match waiting to be played
    // -----------------------------------------------------------------------

    fn user_goalkeeper_role_before_kick_off(state: &StateManager) -> engine::PlayerRole {
        user_side_before_kick_off(state)
            .players
            .into_iter()
            .find(|player| player.id == "a-gk")
            .expect("the user's goalkeeper starts")
            .role
    }

    fn set_goalkeeper_role(state: &StateManager, role: Option<&str>) {
        crate::commands::squad::set_player_role_internal(
            state,
            ofm_core::state::Career::Active,
            "a-gk".to_string(),
            role.map(str::to_string),
        )
        .expect("a goalkeeper may take a keeper's role, or none");
    }

    /// Given an active career whose user team has a live match waiting at kick-off,
    /// When the user makes the goalkeeper a Sweeper Keeper on the pre-match screen, through the
    /// function the `set_player_role` command calls,
    /// Then the match about to be played has him as a Sweeper Keeper.
    #[test]
    fn a_role_changed_before_kick_off_reaches_the_match() {
        let state = StateManager::new();
        state.set_game(make_round_summary_game());
        advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, "live")
            .expect("live advance response");
        assert_ne!(
            user_goalkeeper_role_before_kick_off(&state),
            engine::PlayerRole::SweeperKeeper,
            "the fixture must start from a different role, or the test proves nothing"
        );

        set_goalkeeper_role(&state, Some("SweeperKeeper"));

        let stored_role = state
            .get_game(|game| game.teams[0].player_roles.get("a-gk").cloned())
            .expect("active game");
        assert_eq!(stored_role, Some(domain::team::PlayerRole::SweeperKeeper));
        assert_eq!(
            user_goalkeeper_role_before_kick_off(&state),
            engine::PlayerRole::SweeperKeeper,
            "the live session must play with the role set before kick-off"
        );
    }

    /// Given a match waiting at kick-off whose goalkeeper was made a Sweeper Keeper on the
    /// pre-match screen,
    /// When the user clears his role,
    /// Then he goes into the match on the Standard role.
    #[test]
    fn a_role_cleared_before_kick_off_leaves_the_match_on_standard() {
        let state = StateManager::new();
        state.set_game(make_round_summary_game());
        advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, "live")
            .expect("live advance response");
        set_goalkeeper_role(&state, Some("SweeperKeeper"));
        assert_eq!(
            user_goalkeeper_role_before_kick_off(&state),
            engine::PlayerRole::SweeperKeeper
        );

        set_goalkeeper_role(&state, None);

        assert_eq!(
            user_goalkeeper_role_before_kick_off(&state),
            engine::PlayerRole::Standard
        );
    }

    /// A live match waiting at kick-off in which a spare forward, benched in the saved team, has
    /// been swapped into the left-back slot on the pre-match screen. Returns his id.
    fn forward_swapped_into_left_back(state: &StateManager) -> String {
        let mut game = make_round_summary_game();
        game.players.push(make_player(
            "a-fwd-spare",
            "a Fwd Spare",
            "team1",
            Position::Forward,
        ));
        state.set_game(game);
        advance_time_with_mode_internal(state, ofm_core::state::Career::Active, "live")
            .expect("live advance response");
        let (forward_on_bench, left_back) = state
            .with_live_match(|session| {
                let snapshot = session.snapshot();
                let bench_forward = snapshot
                    .home_bench
                    .iter()
                    .find(|player| player.position == engine::Position::Forward)
                    .map(|player| player.id.clone())
                    .expect("a forward waits on the bench");
                // 4-4-2: the goalkeeper, then the left-back.
                (bench_forward, snapshot.home_team.players[1].id.clone())
            })
            .expect("a live match session exists");
        crate::application::live_match::apply_match_command(
            state,
            ofm_core::state::Career::Active,
            engine::MatchCommand::PreMatchSwap {
                side: engine::Side::Home,
                player_off_id: left_back,
                player_on_id: forward_on_bench.clone(),
            },
        )
        .expect("the swap is made before kick-off");
        forward_on_bench
    }

    fn role_in_the_waiting_match(state: &StateManager, player_id: &str) -> engine::PlayerRole {
        user_side_before_kick_off(state)
            .players
            .iter()
            .find(|player| player.id == player_id)
            .expect("he starts")
            .role
    }

    /// Given a match waiting at kick-off where a spare forward, benched in the saved team, has
    /// been swapped into the left-back slot on the pre-match screen (his live picker offers him
    /// the full-back roles),
    /// When the user saves him as an Attacking Full-Back,
    /// Then the save succeeds and he plays the left-back slot as one: the role is judged by the
    /// slot he fills in the match, not by the saved team's bench.
    #[test]
    fn a_role_his_new_slot_admits_is_saved_after_a_swap() {
        let state = StateManager::new();
        let swapped_in = forward_swapped_into_left_back(&state);

        crate::commands::squad::set_player_role_internal(
            &state,
            ofm_core::state::Career::Active,
            swapped_in.clone(),
            Some("AttackingFB".to_string()),
        )
        .expect("the left-back slot admits an Attacking Full-Back");

        assert_eq!(
            role_in_the_waiting_match(&state, &swapped_in),
            engine::PlayerRole::AttackingFB
        );
    }

    /// Given the same swapped-in forward,
    /// When the user saves him as a Poacher, which a left-back slot does not admit,
    /// Then the save is refused: the picker for the slot he fills would not have offered it,
    /// and he plays on the Standard role.
    #[test]
    fn a_role_his_new_slot_refuses_is_refused_after_a_swap() {
        let state = StateManager::new();
        let swapped_in = forward_swapped_into_left_back(&state);

        let refused = crate::commands::squad::set_player_role_internal(
            &state,
            ofm_core::state::Career::Active,
            swapped_in.clone(),
            Some("Poacher".to_string()),
        );

        assert_eq!(
            refused.err().as_deref(),
            Some("be.error.roleNotValidForPosition")
        );
        assert_eq!(
            role_in_the_waiting_match(&state, &swapped_in),
            engine::PlayerRole::Standard
        );
    }

    fn forward_waiting_on_bench_but_saved_at_left_back() -> (StateManager, String) {
        let state = StateManager::new();
        let forward = forward_swapped_into_left_back(&state);
        let left_back = state
            .with_live_match(|session| {
                session
                    .snapshot()
                    .home_bench
                    .iter()
                    .find(|p| p.position == engine::Position::Defender)
                    .unwrap()
                    .id
                    .clone()
            })
            .unwrap();
        state
            .update_game(|game| {
                game.teams[0].starting_xi_ids.resize(11, String::new());
                game.teams[0].starting_xi_ids[1] = forward.clone();
            })
            .unwrap();
        crate::application::live_match::apply_match_command(
            &state,
            ofm_core::state::Career::Active,
            engine::MatchCommand::PreMatchSwap {
                side: engine::Side::Home,
                player_off_id: forward.clone(),
                player_on_id: left_back,
            },
        )
        .unwrap();
        (state, forward)
    }

    /// Given a forward saved at left-back but on the waiting bench, when Poacher is saved,
    /// then his natural position admits it and the saved and waiting roles both change.
    #[test]
    fn a_waiting_bench_players_natural_role_can_be_saved() {
        let (state, forward) = forward_waiting_on_bench_but_saved_at_left_back();
        crate::commands::squad::set_player_role_internal(
            &state,
            ofm_core::state::Career::Active,
            forward.clone(),
            Some("Poacher".into()),
        )
        .unwrap();
        assert_eq!(
            state
                .get_game(|game| game.teams[0].player_roles.get(&forward).cloned())
                .unwrap(),
            Some(domain::team::PlayerRole::Poacher)
        );
        assert_eq!(
            state
                .with_live_match(|session| session
                    .snapshot()
                    .home_bench
                    .iter()
                    .find(|p| p.id == forward)
                    .unwrap()
                    .role)
                .unwrap(),
            engine::PlayerRole::Poacher
        );
    }

    /// Given a benched forward who is saved at left-back and plays Poacher, when AttackingFB is
    /// saved, then it is refused and both the saved and waiting roles remain Poacher.
    #[test]
    fn a_waiting_bench_player_refuses_a_role_his_natural_position_rejects() {
        let (state, forward) = forward_waiting_on_bench_but_saved_at_left_back();
        crate::commands::squad::set_player_role_internal(
            &state,
            ofm_core::state::Career::Active,
            forward.clone(),
            Some("Poacher".into()),
        )
        .unwrap();
        let refused = crate::commands::squad::set_player_role_internal(
            &state,
            ofm_core::state::Career::Active,
            forward.clone(),
            Some("AttackingFB".into()),
        );
        assert_eq!(
            refused.err().as_deref(),
            Some("be.error.roleNotValidForPosition")
        );
        assert_eq!(
            state
                .get_game(|game| game.teams[0].player_roles.get(&forward).cloned())
                .unwrap(),
            Some(domain::team::PlayerRole::Poacher)
        );
        assert_eq!(
            state
                .with_live_match(|session| session
                    .snapshot()
                    .home_bench
                    .iter()
                    .find(|p| p.id == forward)
                    .unwrap()
                    .role)
                .unwrap(),
            engine::PlayerRole::Poacher
        );
    }

    /// Given the same swapped-in forward, in a match that belongs to another career than the
    /// game now open (the game was swapped for another while the match waited),
    /// When the user saves him as an Attacking Full-Back,
    /// Then the role is judged by the saved team, where he is a benched forward, and refused:
    /// another career's match says nothing about this game's slots.
    #[test]
    fn a_role_is_judged_by_the_saved_team_when_the_waiting_match_is_another_careers() {
        let state = StateManager::new();
        let swapped_in = forward_swapped_into_left_back(&state);
        state
            .update_game(|game| game.career_token += 1)
            .expect("a game is open");

        let refused = crate::commands::squad::set_player_role_internal(
            &state,
            ofm_core::state::Career::Active,
            swapped_in,
            Some("AttackingFB".to_string()),
        );

        assert_eq!(
            refused.err().as_deref(),
            Some("be.error.roleNotValidForPosition")
        );
    }

    // -----------------------------------------------------------------------
    // A saved role the team drops, and the gate a role save and a swap pass through
    // -----------------------------------------------------------------------

    /// A live match waiting at kick-off whose team holds an Attacking Full-Back for a benched
    /// forward whose natural position, made centre-back in the game, refuses it (as a
    /// stale save can carry), and that the match has been told about. Returns his id.
    fn benched_centre_back_holding_a_role_his_position_refuses(state: &StateManager) -> String {
        // The spare forward is how `forward_swapped_into_left_back` gets a player onto the bench.
        let mut game = make_round_summary_game();
        game.players.push(make_player(
            "a-fwd-spare",
            "a Fwd Spare",
            "team1",
            Position::Forward,
        ));
        state.set_game(game);
        advance_time_with_mode_internal(state, ofm_core::state::Career::Active, "live")
            .expect("live advance response");
        let benched_forward = state
            .with_live_match(|session| {
                session
                    .snapshot()
                    .home_bench
                    .iter()
                    .find(|player| player.position == engine::Position::Forward)
                    .map(|player| player.id.clone())
            })
            .flatten()
            .expect("a forward waits on the bench");
        let game = state
            .update_game(|game| {
                game.players
                    .iter_mut()
                    .find(|player| player.id == benched_forward)
                    .expect("he is on the user's team")
                    .natural_position = Position::CenterBack;
                game.teams
                    .iter_mut()
                    .find(|team| team.id == "team1")
                    .expect("the user's team")
                    .player_roles
                    .insert(
                        benched_forward.clone(),
                        domain::team::PlayerRole::AttackingFB,
                    );
                game.clone()
            })
            .expect("a game is open");
        crate::application::live_match::follow_saved_role_before_kick_off(
            state,
            &game,
            &benched_forward,
        )
        .expect("the match is told");
        benched_forward
    }

    fn swap_into_left_back(state: &StateManager, player_on_id: &str) {
        let left_back = state
            .with_live_match(|session| session.snapshot().home_team.players[1].id.clone())
            .expect("a live match session exists");
        crate::application::live_match::apply_match_command(
            state,
            ofm_core::state::Career::Active,
            engine::MatchCommand::PreMatchSwap {
                side: engine::Side::Home,
                player_off_id: left_back,
                player_on_id: player_on_id.to_string(),
            },
        )
        .expect("the swap is made before kick-off");
    }

    /// Given a team that holds a role for a benched centre-back his position refuses,
    /// When `change` rewrites the team's roles (it reconciles them and drops that one) and the
    /// manager then swaps him into the left-back slot,
    /// Then he plays the slot on Standard: the match was told the role is gone, not left holding it.
    fn assert_a_dropped_role_is_not_restored_by_a_swap(change: impl FnOnce(&StateManager)) {
        let state = StateManager::new();
        let spare = benched_centre_back_holding_a_role_his_position_refuses(&state);
        change(&state);

        swap_into_left_back(&state, &spare);

        assert_eq!(
            role_in_the_waiting_match(&state, &spare),
            engine::PlayerRole::Standard
        );
    }

    /// Given a saved role on a waiting bench player, when his contract is terminated and he is
    /// swapped into a compatible slot, then the removed role is not restored in the session.
    #[test]
    fn a_terminated_players_saved_role_is_removed_from_the_waiting_match() {
        let mut game = make_round_summary_game();
        game.teams[0].starting_xi_ids = game
            .players
            .iter()
            .filter(|p| p.team_id.as_deref() == Some("team1"))
            .map(|p| p.id.clone())
            .collect();
        for (id, position) in [
            ("spare-gk", Position::Goalkeeper),
            ("spare-def", Position::Defender),
            ("spare-def2", Position::Defender),
            ("spare-mid", Position::Midfielder),
            ("spare-mid2", Position::Midfielder),
            ("spare-fwd", Position::Forward),
        ] {
            game.players.push(make_player(id, id, "team1", position));
        }
        let target = game
            .players
            .iter_mut()
            .find(|p| p.id == "spare-def")
            .unwrap();
        target.stage_contract_end(Some("2027-06-15".into()));
        target.stage_wage(1000);
        game.teams[0]
            .player_roles
            .insert("spare-def".into(), domain::team::PlayerRole::AttackingFB);
        let state = StateManager::new();
        state.set_game(game);
        advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, "live").unwrap();
        let bench_role = state
            .with_live_match(|session| {
                session
                    .snapshot()
                    .home_bench
                    .iter()
                    .find(|p| p.id == "spare-def")
                    .unwrap()
                    .role
            })
            .unwrap();
        assert_eq!(bench_role, engine::PlayerRole::AttackingFB);
        crate::commands::contracts::terminate_contract_now_internal(
            &state,
            ofm_core::state::Career::Active,
            "spare-def",
        )
        .unwrap();
        assert!(!state
            .get_game(|game| game.teams[0].player_roles.contains_key("spare-def"))
            .unwrap());
        assert_eq!(
            waiting_bench_role(&state, "spare-def", engine::Side::Home),
            engine::PlayerRole::Standard
        );
        swap_into_left_back(&state, "spare-def");
        assert_eq!(
            role_in_the_waiting_match(&state, "spare-def"),
            engine::PlayerRole::Standard
        );
    }

    fn waiting_match_with_transfer_targets() -> StateManager {
        let mut game = make_round_summary_game();
        for team_id in ["team1", "team2"] {
            let team = game.teams.iter_mut().find(|t| t.id == team_id).unwrap();
            team.starting_xi_ids = game
                .players
                .iter()
                .filter(|p| p.team_id.as_deref() == Some(team_id))
                .map(|p| p.id.clone())
                .collect();
            team.finance = 20_000_000;
            team.transfer_budget = 20_000_000;
            team.reputation = if team_id == "team1" { 700 } else { 350 };
            for (suffix, position) in [
                ("gk", Position::Goalkeeper),
                ("def", Position::Defender),
                ("def2", Position::Defender),
                ("mid", Position::Midfielder),
                ("mid2", Position::Midfielder),
                ("fwd", Position::Forward),
            ] {
                let id = format!("spare-{team_id}-{suffix}");
                let mut player = make_player(&id, &id, team_id, position);
                player.stage_contract_end(Some("2028-06-30".into()));
                player.stage_wage(1_000);
                player.market_value = 1_000_000;
                player.morale = 35;
                player.stats.appearances = 1;
                if suffix == "def" {
                    team.player_roles
                        .insert(id.clone(), domain::team::PlayerRole::AttackingFB);
                    if team_id == "team1" {
                        player.transfer_offers.push(domain::player::TransferOffer {
                            id: "offer-1".into(),
                            from_team_id: "team2".into(),
                            fee: 1_050_000,
                            wage_offered: 0,
                            last_manager_fee: None,
                            negotiation_round: 1,
                            suggested_counter_fee: None,
                            status: domain::player::TransferOfferStatus::Pending,
                            date: "2025-06-15".into(),
                            registration_date: None,
                            closed_on: None,
                            registration_failure_reason: None,
                            club_mood: None,
                        });
                    }
                }
                game.players.push(player);
            }
        }
        let state = StateManager::new();
        state.set_game(game);
        advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, "live").unwrap();
        state
            .update_game(|game| {
                game.season_context.transfer_window.status =
                    domain::season::TransferWindowStatus::Open
            })
            .unwrap();
        state
    }

    fn waiting_bench_role(
        state: &StateManager,
        player_id: &str,
        side: engine::Side,
    ) -> engine::PlayerRole {
        state
            .with_live_match(|session| {
                let snapshot = session.snapshot();
                let bench = if side == engine::Side::Home {
                    snapshot.home_bench
                } else {
                    snapshot.away_bench
                };
                bench
                    .iter()
                    .find(|player| player.id == player_id)
                    .unwrap()
                    .role
            })
            .unwrap()
    }

    /// Given an opponent's saved bench role, when the player is bought immediately, then both copies are cleared.
    #[test]
    fn purchasing_an_opponents_bench_player_clears_his_waiting_role() {
        let state = waiting_match_with_transfer_targets();
        let id = "spare-team2-def";
        assert_eq!(
            waiting_bench_role(&state, id, engine::Side::Away),
            engine::PlayerRole::AttackingFB
        );
        crate::application::live_session::ROLE_INITIAL_SNAPSHOTS.with(|count| count.set(0));
        crate::application::live_session::ROLE_HANDOFF_PROJECTIONS.with(|count| count.set(0));
        let result = crate::commands::transfers::make_transfer_bid_internal(
            &state,
            ofm_core::state::Career::Active,
            id,
            1_050_000,
        )
        .unwrap();
        crate::application::live_session::ROLE_INITIAL_SNAPSHOTS
            .with(|count| assert_eq!(count.get(), 1));
        crate::application::live_session::ROLE_HANDOFF_PROJECTIONS
            .with(|count| assert_eq!(count.get(), 1));
        assert_eq!(
            result.decision,
            ofm_core::transfers::TransferNegotiationDecision::Accepted
        );
        assert!(!result.game.teams[1].player_roles.contains_key(id));
        assert_eq!(
            waiting_bench_role(&state, id, engine::Side::Away),
            engine::PlayerRole::Standard
        );
    }

    /// Given the user's saved bench role, when his sale is accepted, then both copies are cleared.
    #[test]
    fn selling_a_user_bench_player_clears_his_waiting_role() {
        let state = waiting_match_with_transfer_targets();
        let id = "spare-team1-def";
        assert_eq!(
            waiting_bench_role(&state, id, engine::Side::Home),
            engine::PlayerRole::AttackingFB
        );
        let game = crate::commands::transfers::respond_to_offer_internal(
            &state,
            ofm_core::state::Career::Active,
            id,
            "offer-1",
            true,
        )
        .unwrap();
        assert!(!game.teams[0].player_roles.contains_key(id));
        assert_eq!(
            waiting_bench_role(&state, id, engine::Side::Home),
            engine::PlayerRole::Standard
        );
    }

    /// Given a session-only role, when another player is sold, then the session choice survives.
    #[test]
    fn selling_a_bench_player_preserves_an_unrelated_session_choice() {
        let state = waiting_match_with_transfer_targets();
        let id = state
            .with_live_match(|session| {
                session
                    .snapshot()
                    .home_team
                    .players
                    .last()
                    .unwrap()
                    .id
                    .clone()
            })
            .unwrap();
        crate::application::live_match::apply_match_command(
            &state,
            ofm_core::state::Career::Active,
            engine::MatchCommand::ChangePlayerRole {
                side: engine::Side::Home,
                player_id: id.clone(),
                role: engine::PlayerRole::Poacher,
            },
        )
        .unwrap();
        crate::commands::transfers::respond_to_offer_internal(
            &state,
            ofm_core::state::Career::Active,
            "spare-team1-def",
            "offer-1",
            true,
        )
        .unwrap();
        assert_eq!(
            role_in_the_waiting_match(&state, &id),
            engine::PlayerRole::Poacher
        );
    }

    /// Given a session-only role on a bench player, when his contract ends, then the waiting
    /// session drops the role immediately and does not restore it on a later swap.
    #[test]
    fn terminating_a_player_clears_his_session_only_role() {
        let state = waiting_match_with_transfer_targets();
        let target = "spare-team1-def2";
        let left_back = state
            .with_live_match(|session| session.snapshot().home_team.players[1].id.clone())
            .unwrap();
        swap_into_left_back(&state, target);
        crate::application::live_match::apply_match_command(
            &state,
            ofm_core::state::Career::Active,
            engine::MatchCommand::ChangePlayerRole {
                side: engine::Side::Home,
                player_id: target.into(),
                role: engine::PlayerRole::AttackingFB,
            },
        )
        .unwrap();
        swap_into_left_back(&state, &left_back);
        assert_eq!(
            waiting_bench_role(&state, target, engine::Side::Home),
            engine::PlayerRole::AttackingFB
        );
        assert!(!state
            .get_game(|game| game.teams[0].player_roles.contains_key(target))
            .unwrap());
        crate::commands::contracts::terminate_contract_now_internal(
            &state,
            ofm_core::state::Career::Active,
            target,
        )
        .unwrap();
        assert_eq!(
            waiting_bench_role(&state, target, engine::Side::Home),
            engine::PlayerRole::Standard
        );
        swap_into_left_back(&state, target);
        assert_eq!(
            role_in_the_waiting_match(&state, target),
            engine::PlayerRole::Standard
        );
    }

    /// Given a saved tactic with a Standard role, when a session-only role is chosen and the
    /// tactic is applied, then the tactic restores Standard for that player.
    #[test]
    fn a_saved_tactics_standard_role_replaces_a_session_only_choice() {
        let state = waiting_match_with_transfer_targets();
        let target = state
            .with_live_match(|session| session.snapshot().home_team.players[1].id.clone())
            .unwrap();
        let tactic = domain::custom_tactic::CustomTactic {
            id: "standard".into(),
            name: "Standard".into(),
            description: String::new(),
            formation: "4-4-2".into(),
            play_style: "Balanced".into(),
            source_preset_name: None,
            contents: None,
        };
        crate::commands::custom_tactics::save_current_tactic_internal(
            &state,
            &tactic,
            ofm_core::state::Career::Active,
        )
        .unwrap();
        crate::application::live_match::apply_match_command(
            &state,
            ofm_core::state::Career::Active,
            engine::MatchCommand::ChangePlayerRole {
                side: engine::Side::Home,
                player_id: target.clone(),
                role: engine::PlayerRole::AttackingFB,
            },
        )
        .unwrap();
        crate::commands::custom_tactics::apply_custom_tactic_internal(
            &state,
            "standard",
            ofm_core::state::Career::Active,
        )
        .unwrap();
        assert_eq!(
            role_in_the_waiting_match(&state, &target),
            engine::PlayerRole::Standard
        );
        swap_into_left_back(&state, "spare-team1-def2");
        swap_into_left_back(&state, &target);
        assert_eq!(
            role_in_the_waiting_match(&state, &target),
            engine::PlayerRole::Standard
        );
    }

    fn save_standard_tactic_with_session_role() -> (StateManager, String) {
        let state = waiting_match_with_transfer_targets();
        let target = state
            .with_live_match(|session| session.snapshot().home_team.players[1].id.clone())
            .unwrap();
        let tactic = domain::custom_tactic::CustomTactic {
            id: "standard".into(),
            name: "Standard".into(),
            description: String::new(),
            formation: "4-4-2".into(),
            play_style: "Balanced".into(),
            source_preset_name: None,
            contents: None,
        };
        crate::commands::custom_tactics::save_current_tactic_internal(
            &state,
            &tactic,
            ofm_core::state::Career::Active,
        )
        .unwrap();
        crate::application::live_match::apply_match_command(
            &state,
            ofm_core::state::Career::Active,
            engine::MatchCommand::ChangePlayerRole {
                side: engine::Side::Home,
                player_id: target.clone(),
                role: engine::PlayerRole::AttackingFB,
            },
        )
        .unwrap();
        (state, target)
    }

    /// Given a Standard saved tactic and a session role, when its id has spaces, then the
    /// hand-off finds the same tactic that the save applies.
    #[test]
    fn a_tactic_id_with_spaces_still_hands_off_its_standard_role() {
        let (state, target) = save_standard_tactic_with_session_role();
        crate::commands::custom_tactics::apply_custom_tactic_internal(
            &state,
            " standard ",
            ofm_core::state::Career::Active,
        )
        .unwrap();
        assert_eq!(
            role_in_the_waiting_match(&state, &target),
            engine::PlayerRole::Standard
        );
    }

    /// Given a tactic with an invalid duplicate lineup, when it is applied, then a session role
    /// on the unchanged lineup is not overwritten by the rejected saved slots.
    #[test]
    fn a_rejected_saved_lineup_does_not_overwrite_a_session_role() {
        let (state, target) = save_standard_tactic_with_session_role();
        state
            .update_game(|game| {
                let slots = &mut game.custom_tactics[0].contents.as_mut().unwrap().slots;
                slots[2].player_id = slots[1].player_id.clone();
            })
            .unwrap();
        crate::commands::custom_tactics::apply_custom_tactic_internal(
            &state,
            "standard",
            ofm_core::state::Career::Active,
        )
        .unwrap();
        assert_eq!(
            role_in_the_waiting_match(&state, &target),
            engine::PlayerRole::AttackingFB
        );
    }

    /// The eleven the waiting match starts, which is a valid eleven to save.
    fn current_eleven(state: &StateManager) -> Vec<String> {
        state
            .with_live_match(|session| {
                session
                    .snapshot()
                    .home_team
                    .players
                    .iter()
                    .map(|player| player.id.clone())
                    .collect()
            })
            .expect("a live match session exists")
    }

    /// Given the scenario above, changed by saving the same starting eleven.
    #[test]
    fn a_role_the_starting_eleven_save_drops_is_not_restored_by_a_swap() {
        assert_a_dropped_role_is_not_restored_by_a_swap(|state| {
            let eleven = current_eleven(state);
            crate::commands::squad::set_starting_xi_internal(
                state,
                ofm_core::state::Career::Active,
                eleven,
            )
            .expect("the eleven is saved");
        });
    }

    /// Given the scenario above, changed by saving a formation.
    #[test]
    fn a_role_the_formation_save_drops_is_not_restored_by_a_swap() {
        assert_a_dropped_role_is_not_restored_by_a_swap(|state| {
            crate::commands::squad::set_formation_internal(
                state,
                ofm_core::state::Career::Active,
                "4-4-2",
            )
            .expect("the formation is saved");
        });
    }

    /// Given the scenario above, changed by applying a tactic preset.
    #[test]
    fn a_role_the_tactic_preset_drops_is_not_restored_by_a_swap() {
        assert_a_dropped_role_is_not_restored_by_a_swap(|state| {
            crate::commands::squad::apply_tactic_preset_internal(
                state,
                ofm_core::state::Career::Active,
                "4-4-2",
                "Balanced",
                false,
            )
            .expect("the preset is applied");
        });
    }

    /// Given the scenario above, changed by applying a saved custom tactic.
    #[test]
    fn a_role_the_custom_tactic_drops_is_not_restored_by_a_swap() {
        assert_a_dropped_role_is_not_restored_by_a_swap(|state| {
            let tactic = domain::custom_tactic::CustomTactic {
                id: "mine".to_string(),
                name: "Mine".to_string(),
                description: String::new(),
                formation: "4-4-2".to_string(),
                play_style: "Balanced".to_string(),
                source_preset_name: None,
                contents: None,
            };
            crate::commands::custom_tactics::save_current_tactic_internal(
                state,
                &tactic,
                ofm_core::state::Career::Active,
            )
            .expect("the tactic is saved");
            crate::commands::custom_tactics::apply_custom_tactic_internal(
                state,
                "mine",
                ofm_core::state::Career::Active,
            )
            .expect("the tactic is applied");
        });
    }

    /// Runs `call` on another thread while this one holds the lifecycle gate, and reports whether
    /// it finished before and after the gate was released.
    fn finishes_only_after_the_gate_is_released<F>(
        state: std::sync::Arc<StateManager>,
        call: F,
    ) -> (bool, bool)
    where
        F: FnOnce(&StateManager) + Send + 'static,
    {
        let operation = crate::application::live_session::operation();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            call(&state);
            done_tx.send(()).unwrap();
        });
        let finished_while_held = done_rx
            .recv_timeout(std::time::Duration::from_millis(300))
            .is_ok();
        drop(operation);
        let finished_after_release = done_rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .is_ok();
        handle.join().unwrap();
        (finished_while_held, finished_after_release)
    }

    /// Given a lifecycle operation in flight,
    /// When a role is saved for a player of the waiting match,
    /// Then the save queues behind the operation, and completes once it is released: the read of
    /// his slot, the save and the hand-off to the match are one step against a kick-off or a swap.
    #[test]
    fn a_role_save_waits_for_a_lifecycle_operation_in_flight() {
        let state = std::sync::Arc::new(StateManager::new());
        let swapped_in = forward_swapped_into_left_back(&state);

        let (while_held, after_release) =
            finishes_only_after_the_gate_is_released(state, move |state| {
                crate::commands::squad::set_player_role_internal(
                    state,
                    ofm_core::state::Career::Active,
                    swapped_in,
                    Some("AttackingFB".to_string()),
                )
                .expect("the role is saved");
            });

        assert!(!while_held, "the save ran inside a held operation");
        assert!(after_release, "the save never completed once released");
    }

    /// Given a lifecycle operation in flight,
    /// When a pre-match swap is made,
    /// Then the swap queues behind the operation and completes once it is released.
    #[test]
    fn a_pre_match_swap_waits_for_a_lifecycle_operation_in_flight() {
        let state = std::sync::Arc::new(StateManager::new());
        let spare = benched_centre_back_holding_a_role_his_position_refuses(&state);

        let (while_held, after_release) =
            finishes_only_after_the_gate_is_released(state, move |state| {
                swap_into_left_back(state, &spare);
            });

        assert!(!while_held, "the swap ran inside a held operation");
        assert!(after_release, "the swap never completed once released");
    }

    /// Runs `call` against a game at rest (after `setup`) while a lifecycle operation is held.
    /// It must not have finished, nor changed what `observe` reads, while the gate is held; once
    /// the gate is released it completes and `observe` reads something different.
    fn assert_a_bulk_role_write_waits_for_the_gate<F>(
        setup: fn(&StateManager),
        call: F,
        observe: fn(&StateManager) -> String,
    ) where
        F: FnOnce(&StateManager) + Send + 'static,
    {
        let state = std::sync::Arc::new(StateManager::new());
        state.set_game(make_round_summary_game());
        setup(&state);
        let before = observe(&state);
        let worker_state = state.clone();
        let operation = crate::application::live_session::operation();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            call(&worker_state);
            done_tx.send(()).unwrap();
        });

        let finished_while_held = done_rx
            .recv_timeout(std::time::Duration::from_millis(300))
            .is_ok();
        let seen_while_held = observe(&state);
        drop(operation);
        let finished_after_release = done_rx
            .recv_timeout(std::time::Duration::from_secs(30))
            .is_ok();
        handle.join().unwrap();

        assert!(
            !finished_while_held,
            "the write ran inside a held operation"
        );
        assert_eq!(seen_while_held, before, "the write landed before the gate");
        assert!(
            finished_after_release,
            "the write never completed once released"
        );
        assert_ne!(observe(&state), before, "the write changed nothing");
    }

    fn no_setup(_: &StateManager) {}

    fn formation_of_the_user_team(state: &StateManager) -> String {
        state
            .get_game(|game| {
                game.teams
                    .iter()
                    .find(|team| team.id == "team1")
                    .map(|team| format!("{}/{:?}", team.formation, team.play_style))
                    .unwrap_or_default()
            })
            .unwrap_or_default()
    }

    fn starting_eleven_of_the_user_team(state: &StateManager) -> String {
        state
            .get_game(|game| {
                game.teams
                    .iter()
                    .find(|team| team.id == "team1")
                    .map(|team| team.starting_xi_ids.join(","))
                    .unwrap_or_default()
            })
            .unwrap_or_default()
    }

    /// Given a lifecycle operation in flight, when the formation is saved,
    /// then the save queues behind it: commit and hand-off to the waiting match are one step
    /// against a role save.
    #[test]
    fn a_formation_save_waits_for_a_lifecycle_operation_in_flight() {
        assert_a_bulk_role_write_waits_for_the_gate(
            no_setup,
            |state| {
                crate::commands::squad::set_formation_internal(
                    state,
                    ofm_core::state::Career::Active,
                    "3-5-2",
                )
                .expect("the formation is saved");
            },
            formation_of_the_user_team,
        );
    }

    /// The same for a tactic preset.
    #[test]
    fn a_tactic_preset_waits_for_a_lifecycle_operation_in_flight() {
        assert_a_bulk_role_write_waits_for_the_gate(
            no_setup,
            |state| {
                crate::commands::squad::apply_tactic_preset_internal(
                    state,
                    ofm_core::state::Career::Active,
                    "3-5-2",
                    "Defensive",
                    false,
                )
                .expect("the preset is applied");
            },
            formation_of_the_user_team,
        );
    }

    /// The same for a starting eleven.
    #[test]
    fn a_starting_eleven_save_waits_for_a_lifecycle_operation_in_flight() {
        // The club's eleven healthy seniors, in an order no fixture starts from.
        assert_a_bulk_role_write_waits_for_the_gate(
            no_setup,
            |state| {
                let eleven = [
                    "a-gk", "a-fwd1", "a-fwd0", "a-mid3", "a-mid2", "a-mid1", "a-mid0", "a-def3",
                    "a-def2", "a-def1", "a-def0",
                ]
                .map(String::from)
                .to_vec();
                crate::commands::squad::set_starting_xi_internal(
                    state,
                    ofm_core::state::Career::Active,
                    eleven,
                )
                .expect("the eleven is saved");
            },
            starting_eleven_of_the_user_team,
        );
    }

    /// The same for applying a saved custom tactic.
    #[test]
    fn a_custom_tactic_applied_waits_for_a_lifecycle_operation_in_flight() {
        // A tactic saved with a 3-5-2 team, then the team put back to 4-4-2: applying it changes
        // the formation again.
        fn save_a_three_five_two_tactic(state: &StateManager) {
            let career = ofm_core::state::Career::Active;
            crate::commands::squad::set_formation_internal(state, career, "3-5-2")
                .expect("the formation is saved");
            let tactic = domain::custom_tactic::CustomTactic {
                id: "mine".to_string(),
                name: "Mine".to_string(),
                description: String::new(),
                formation: "3-5-2".to_string(),
                play_style: "Balanced".to_string(),
                source_preset_name: None,
                contents: None,
            };
            crate::commands::custom_tactics::save_current_tactic_internal(state, &tactic, career)
                .expect("the tactic is saved");
            crate::commands::squad::set_formation_internal(state, career, "4-4-2")
                .expect("the formation is put back");
        }
        assert_a_bulk_role_write_waits_for_the_gate(
            save_a_three_five_two_tactic,
            |state| {
                crate::commands::custom_tactics::apply_custom_tactic_internal(
                    state,
                    "mine",
                    ofm_core::state::Career::Active,
                )
                .expect("the tactic is applied");
            },
            formation_of_the_user_team,
        );
    }

    fn waiting_match_state() -> std::sync::Arc<StateManager> {
        let state = std::sync::Arc::new(StateManager::new());
        state.set_game(make_round_summary_game());
        advance_time_with_mode_internal(&state, ofm_core::state::Career::Active, "live")
            .expect("live advance response");
        state
    }

    /// Given a live match waiting at kick-off and a lifecycle operation in flight,
    /// When the match is stepped (the kick-off),
    /// Then the step queues behind the operation and the match kicks off once it is released: a
    /// role saved while the gate was held is in the match when it starts.
    #[test]
    fn the_kick_off_waits_for_a_lifecycle_operation_in_flight() {
        let state = waiting_match_state();
        let watcher = state.clone();

        let (while_held, after_release) =
            finishes_only_after_the_gate_is_released(state, |state| {
                crate::application::live_match::step_live_match(
                    state,
                    ofm_core::state::Career::Active,
                    1,
                )
                .expect("the match kicks off");
            });

        assert!(!while_held, "the kick-off ran inside a held operation");
        assert!(after_release, "the kick-off never completed once released");
        let (phase, _) = user_side_and_phase(&watcher);
        assert_ne!(
            phase,
            engine::MatchPhase::PreKickOff,
            "the match kicked off"
        );
    }

    /// Given a live match waiting at kick-off and a lifecycle operation in flight,
    /// When the formation is changed on the pre-match screen,
    /// Then the change queues behind the operation and completes once it is released.
    #[test]
    fn a_pre_match_formation_change_waits_for_a_lifecycle_operation_in_flight() {
        let state = waiting_match_state();

        let (while_held, after_release) =
            finishes_only_after_the_gate_is_released(state, |state| {
                crate::application::live_match::apply_match_command(
                    state,
                    ofm_core::state::Career::Active,
                    engine::MatchCommand::ChangeFormation {
                        side: engine::Side::Home,
                        formation: "3-5-2".to_string(),
                    },
                )
                .expect("the shape is changed before kick-off");
            });

        assert!(!while_held, "the change ran inside a held operation");
        assert!(after_release, "the change never completed once released");
    }

    /// Given a match already under way and a lifecycle operation in flight,
    /// When the match is stepped,
    /// Then the step does not wait: only the kick-off needs the gate, and a step in play is
    /// neither a role save's nor a swap's concern.
    #[test]
    fn a_step_in_play_does_not_wait_for_a_lifecycle_operation() {
        let state = waiting_match_state();
        crate::application::live_match::step_live_match(&state, ofm_core::state::Career::Active, 1)
            .expect("the match kicks off");

        // The helper reads the completion once while the gate is held, so a call that finishes
        // then has nothing left to report after the release: only the first figure counts here.
        let (while_held, _) = finishes_only_after_the_gate_is_released(state, |state| {
            crate::application::live_match::step_live_match(
                state,
                ofm_core::state::Career::Active,
                1,
            )
            .expect("the match plays a minute");
        });

        assert!(while_held, "a step in play was held up by the operation");
    }
}
