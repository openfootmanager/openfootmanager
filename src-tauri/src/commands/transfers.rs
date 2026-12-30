use domain::negotiation::NegotiationFeedback;
use domain::player::Position;
use log::info;
use std::sync::Arc;
use tauri::State;

use ofm_core::game::Game;
use ofm_core::game::{YouthScoutingObjective, YouthScoutingRegion};
use ofm_core::state::{Career, StateManager};
use ofm_core::transfers::{
    BidNegotiationStatus, LoanOfferDecision, LoanOfferOutcome, TransferBidFinancialProjection,
    TransferNegotiationDecision, TransferNegotiationOutcome,
};

use crate::commands::util::mutate_active_game_for;

const INVALID_YOUTH_SCOUTING_REGION_ERROR: &str = "be.error.transfers.invalidYouthScoutingRegion";
const INVALID_YOUTH_SCOUTING_OBJECTIVE_ERROR: &str =
    "be.error.transfers.invalidYouthScoutingObjective";
const INVALID_YOUTH_SCOUTING_TARGET_POSITION_ERROR: &str =
    "be.error.transfers.invalidYouthScoutingTargetPosition";

#[derive(Debug, Clone, serde::Serialize)]
pub struct TransferNegotiationCommandResponse {
    pub decision: TransferNegotiationDecision,
    pub suggested_fee: Option<u64>,
    pub is_terminal: bool,
    pub registration_date: Option<String>,
    pub feedback: NegotiationFeedback,
    pub game: Game,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TransferBidFinancialProjectionCommandResponse {
    pub projection: TransferBidFinancialProjection,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct LoanOfferCommandResponse {
    pub decision: LoanOfferDecision,
    pub offer_id: String,
    pub suggested_wage_contribution_pct: Option<u8>,
    pub suggested_end_date: Option<String>,
    pub suggested_buy_option_fee: Option<u64>,
    pub is_terminal: bool,
    pub game: Game,
}

#[tauri::command]
pub fn toggle_transfer_list(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    career_token: u64,
) -> Result<Game, String> {
    toggle_transfer_list_internal(&state, Career::Token(career_token), &player_id)
}

pub fn toggle_transfer_list_internal(
    state: &StateManager,
    career: Career,
    player_id: &str,
) -> Result<Game, String> {
    info!("[cmd] toggle_transfer_list: player_id={}", player_id);
    mutate_active_game_for(state, career, |game| {
        ofm_core::transfers::toggle_listing(game, player_id, ofm_core::transfers::Listing::Transfer)
    })
}

#[tauri::command]
pub fn toggle_loan_list(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    career_token: u64,
) -> Result<Game, String> {
    toggle_loan_list_internal(&state, Career::Token(career_token), &player_id)
}

pub fn toggle_loan_list_internal(
    state: &StateManager,
    career: Career,
    player_id: &str,
) -> Result<Game, String> {
    info!("[cmd] toggle_loan_list: player_id={}", player_id);
    mutate_active_game_for(state, career, |game| {
        ofm_core::transfers::toggle_listing(game, player_id, ofm_core::transfers::Listing::Loan)
    })
}

#[tauri::command]
pub fn make_transfer_bid(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    fee: u64,
    career_token: u64,
) -> Result<TransferNegotiationCommandResponse, String> {
    make_transfer_bid_internal(&state, Career::Token(career_token), &player_id, fee)
}

#[tauri::command]
pub fn preview_transfer_bid_financial_impact(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    fee: u64,
) -> Result<TransferBidFinancialProjectionCommandResponse, String> {
    preview_transfer_bid_financial_impact_internal(&state, &player_id, fee)
}

#[tauri::command]
pub fn get_resumed_transfer_feedback(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    offer_id: String,
) -> Result<NegotiationFeedback, String> {
    resumed_feedback_for_active_game(&state, &player_id, &offer_id)
}

pub(crate) fn resumed_feedback_for_active_game(
    state: &StateManager,
    player_id: &str,
    offer_id: &str,
) -> Result<NegotiationFeedback, String> {
    state
        .get_game(|game| get_resumed_transfer_feedback_internal(game, player_id, offer_id))
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())?
}

/// MCP checks which offers the manager may see on this same snapshot.
pub(crate) fn get_resumed_transfer_feedback_internal(
    game: &Game,
    player_id: &str,
    offer_id: &str,
) -> Result<NegotiationFeedback, String> {
    info!(
        "[cmd] get_resumed_transfer_feedback: player_id={}, offer_id={}",
        player_id, offer_id
    );
    ofm_core::transfers::resumed_transfer_feedback(game, player_id, offer_id)
}

#[tauri::command]
pub fn get_bid_negotiation_status(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
) -> Result<BidNegotiationStatus, String> {
    get_bid_negotiation_status_internal(&state, &player_id)
}

pub fn get_bid_negotiation_status_internal(
    state: &StateManager,
    player_id: &str,
) -> Result<BidNegotiationStatus, String> {
    info!("[cmd] get_bid_negotiation_status: player_id={}", player_id);
    state
        .get_game(|game| ofm_core::transfers::bid_negotiation_status(game, player_id))
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())?
}

pub fn make_transfer_bid_internal(
    state: &StateManager,
    career: Career,
    player_id: &str,
    fee: u64,
) -> Result<TransferNegotiationCommandResponse, String> {
    crate::application::live_session::player_role_operation(state, player_id, || {
        info!(
            "[cmd] make_transfer_bid: player_id={}, fee={}",
            player_id, fee
        );
        // make_transfer_bid validates (window/player/funds) before executing; its
        // only post-mutation error path (player-not-found in execute_transfer) is
        // unreachable here, so in-place mutation is safe.
        state
            .update_game_for(career, |game| {
                let result = ofm_core::transfers::make_transfer_bid(game, player_id, fee)?;
                Ok(map_transfer_negotiation_response(result, game.clone()))
            })
            .and_then(|response| response)
    })
}

#[tauri::command]
pub fn make_loan_offer(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    end_date: String,
    wage_contribution_pct: u8,
    buy_option_fee: Option<u64>,
    career_token: u64,
) -> Result<LoanOfferCommandResponse, String> {
    make_loan_offer_internal(
        &state,
        Career::Token(career_token),
        &player_id,
        &end_date,
        wage_contribution_pct,
        buy_option_fee,
    )
}

pub fn make_loan_offer_internal(
    state: &StateManager,
    career: Career,
    player_id: &str,
    end_date: &str,
    wage_contribution_pct: u8,
    buy_option_fee: Option<u64>,
) -> Result<LoanOfferCommandResponse, String> {
    crate::application::live_session::player_role_operation(state, player_id, || {
        info!(
        "[cmd] make_loan_offer: player_id={}, end_date={}, wage_contribution_pct={}, buy_option_fee={:?}",
        player_id, end_date, wage_contribution_pct, buy_option_fee
    );
        // Worked on a copy and swapped in whole, under the lock and after the career check, so a
        // refusal part way through leaves the live game as it was.
        state
            .update_game_for(career, |live| {
                let mut game = live.clone();
                let result = ofm_core::transfers::make_loan_offer(
                    &mut game,
                    player_id,
                    end_date,
                    wage_contribution_pct,
                    buy_option_fee,
                )?;
                *live = game.clone();
                Ok(map_loan_offer_response(result, game))
            })
            .and_then(|response| response)
    })
}

#[tauri::command]
pub fn exercise_loan_buy_option(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    career_token: u64,
) -> Result<Game, String> {
    exercise_loan_buy_option_internal(&state, Career::Token(career_token), &player_id)
}

pub fn exercise_loan_buy_option_internal(
    state: &StateManager,
    career: Career,
    player_id: &str,
) -> Result<Game, String> {
    crate::application::live_session::player_role_operation(state, player_id, || {
        info!("[cmd] exercise_loan_buy_option: player_id={}", player_id);
        // Worked on a copy and swapped in whole, under the lock and after the career check.
        state
            .update_game_for(career, |live| {
                let mut game = live.clone();
                ofm_core::transfers::exercise_loan_buy_option(&mut game, player_id)?;
                *live = game.clone();
                Ok(game)
            })
            .and_then(|response| response)
    })
}

pub fn preview_transfer_bid_financial_impact_internal(
    state: &StateManager,
    player_id: &str,
    fee: u64,
) -> Result<TransferBidFinancialProjectionCommandResponse, String> {
    info!(
        "[cmd] preview_transfer_bid_financial_impact: player_id={}, fee={}",
        player_id, fee
    );

    let projection = state
        .get_game(|game| {
            ofm_core::transfers::project_transfer_bid_financial_impact(game, player_id, fee)
        })
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())??;

    Ok(TransferBidFinancialProjectionCommandResponse { projection })
}

#[tauri::command]
pub fn respond_to_offer(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    offer_id: String,
    accept: bool,
    career_token: u64,
) -> Result<Game, String> {
    respond_to_offer_internal(
        &state,
        Career::Token(career_token),
        &player_id,
        &offer_id,
        accept,
    )
}

pub fn respond_to_offer_internal(
    state: &StateManager,
    career: Career,
    player_id: &str,
    offer_id: &str,
    accept: bool,
) -> Result<Game, String> {
    crate::application::live_session::player_role_operation(state, player_id, || {
        info!(
            "[cmd] respond_to_offer: player_id={}, offer_id={}, accept={}",
            player_id, offer_id, accept
        );
        // Validates (player owned / offer pending) before mutating; the post-accept
        // execute_transfer error is unreachable once the player is validated.
        mutate_active_game_for(state, career, |game| {
            ofm_core::transfers::respond_to_offer(game, player_id, offer_id, accept)
        })
    })
}

#[tauri::command]
pub fn respond_to_loan_offer(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    offer_id: String,
    accept: bool,
    career_token: u64,
) -> Result<Game, String> {
    respond_to_loan_offer_internal(
        &state,
        Career::Token(career_token),
        &player_id,
        &offer_id,
        accept,
    )
}

pub fn respond_to_loan_offer_internal(
    state: &StateManager,
    career: Career,
    player_id: &str,
    offer_id: &str,
    accept: bool,
) -> Result<Game, String> {
    crate::application::live_session::player_role_operation(state, player_id, || {
        info!(
            "[cmd] respond_to_loan_offer: player_id={}, offer_id={}, accept={}",
            player_id, offer_id, accept
        );
        mutate_active_game_for(state, career, |game| {
            ofm_core::transfers::respond_to_loan_offer(game, player_id, offer_id, accept)
        })
    })
}

#[tauri::command]
pub fn counter_loan_offer(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    offer_id: String,
    end_date: String,
    wage_contribution_pct: u8,
    buy_option_fee: Option<u64>,
    career_token: u64,
) -> Result<LoanOfferCommandResponse, String> {
    counter_loan_offer_internal(
        &state,
        Career::Token(career_token),
        &player_id,
        &offer_id,
        &end_date,
        wage_contribution_pct,
        buy_option_fee,
    )
}

pub fn counter_loan_offer_internal(
    state: &StateManager,
    career: Career,
    player_id: &str,
    offer_id: &str,
    end_date: &str,
    wage_contribution_pct: u8,
    buy_option_fee: Option<u64>,
) -> Result<LoanOfferCommandResponse, String> {
    crate::application::live_session::player_role_operation(state, player_id, || {
        info!(
        "[cmd] counter_loan_offer: player_id={}, offer_id={}, end_date={}, wage_contribution_pct={}, buy_option_fee={:?}",
        player_id, offer_id, end_date, wage_contribution_pct, buy_option_fee
    );
        let mut outcome = None;
        let game = mutate_active_game_for(state, career, |game| {
            outcome = Some(ofm_core::transfers::counter_loan_offer(
                game,
                player_id,
                offer_id,
                end_date,
                wage_contribution_pct,
                buy_option_fee,
            )?);
            Ok(())
        })?;
        let outcome = outcome.ok_or("be.error.noActiveGameSession".to_string())?;

        Ok(map_loan_offer_response(outcome, game))
    })
}

#[tauri::command]
pub fn counter_offer(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    offer_id: String,
    requested_fee: u64,
    career_token: u64,
) -> Result<TransferNegotiationCommandResponse, String> {
    counter_offer_internal(
        &state,
        Career::Token(career_token),
        &player_id,
        &offer_id,
        requested_fee,
    )
}

pub fn counter_offer_internal(
    state: &StateManager,
    career: Career,
    player_id: &str,
    offer_id: &str,
    requested_fee: u64,
) -> Result<TransferNegotiationCommandResponse, String> {
    crate::application::live_session::player_role_operation(state, player_id, || {
        info!(
            "[cmd] counter_offer: player_id={}, offer_id={}, requested_fee={}",
            player_id, offer_id, requested_fee
        );
        // Same shape as make_transfer_bid: full validation precedes mutation.
        state
            .update_game_for(career, |game| {
                let result =
                    ofm_core::transfers::counter_offer(game, player_id, offer_id, requested_fee)?;
                Ok(map_transfer_negotiation_response(result, game.clone()))
            })
            .and_then(|response| response)
    })
}

fn map_transfer_negotiation_response(
    outcome: TransferNegotiationOutcome,
    game: Game,
) -> TransferNegotiationCommandResponse {
    TransferNegotiationCommandResponse {
        decision: outcome.decision,
        suggested_fee: outcome.suggested_fee,
        is_terminal: outcome.is_terminal,
        registration_date: outcome.registration_date,
        feedback: outcome.feedback,
        game,
    }
}

fn map_loan_offer_response(outcome: LoanOfferOutcome, game: Game) -> LoanOfferCommandResponse {
    LoanOfferCommandResponse {
        decision: outcome.decision,
        offer_id: outcome.offer_id,
        suggested_wage_contribution_pct: outcome.suggested_wage_contribution_pct,
        suggested_end_date: outcome.suggested_end_date,
        suggested_buy_option_fee: outcome.suggested_buy_option_fee,
        is_terminal: outcome.is_terminal,
        game,
    }
}

#[tauri::command]
pub fn send_scout(
    state: State<'_, Arc<StateManager>>,
    scout_id: String,
    player_id: String,
    career_token: u64,
) -> Result<Game, String> {
    info!(
        "[cmd] send_scout: scout_id={}, player_id={}",
        scout_id, player_id
    );
    send_scout_internal(&state, Career::Token(career_token), &scout_id, &player_id)
}

/// Sends a scout to watch a player in the career `career` names; refused if another career is
/// active. `send_scout` checks everything before its one write, so a refusal changes nothing.
pub fn send_scout_internal(
    state: &StateManager,
    career: Career,
    scout_id: &str,
    player_id: &str,
) -> Result<Game, String> {
    mutate_active_game_for(state, career, |game| {
        ofm_core::scouting::send_scout(game, scout_id, player_id)
    })
}

#[tauri::command]
pub fn start_youth_scouting(
    state: State<'_, Arc<StateManager>>,
    scout_id: String,
    region: Option<String>,
    objective: Option<String>,
    target_position: Option<String>,
    career_token: u64,
) -> Result<Game, String> {
    info!(
        "[cmd] start_youth_scouting: scout_id={}, region={:?}, objective={:?}, target_position={:?}",
        scout_id, region, objective, target_position
    );
    start_youth_scouting_internal(
        &state,
        Career::Token(career_token),
        &scout_id,
        region.as_deref(),
        objective.as_deref(),
        target_position.as_deref(),
        Game::clone,
    )
}

/// Sends a scout on a youth search in the career `career` names; refused if another career is
/// active. An option left out, or empty, is the screen's default: a domestic, balanced search for
/// any position. `project` takes what the caller answers with, before the lock is
/// released: the screen a copy of the game, a tool nothing.
pub fn start_youth_scouting_internal<R>(
    state: &StateManager,
    career: Career,
    scout_id: &str,
    region: Option<&str>,
    objective: Option<&str>,
    target_position: Option<&str>,
    project: impl FnOnce(&Game) -> R,
) -> Result<R, String> {
    let region = parse_youth_region(region)?;
    let objective = parse_youth_objective(objective)?;
    let target_position = parse_youth_target_position(target_position)?;
    state.update_game_for(career, |game| {
        ofm_core::scouting::start_youth_scouting(
            game,
            scout_id,
            region,
            objective,
            target_position,
        )?;
        Ok(project(game))
    })?
}

#[tauri::command]
pub fn cancel_youth_scouting(
    state: State<'_, Arc<StateManager>>,
    assignment_id: String,
    career_token: u64,
) -> Result<Game, String> {
    info!(
        "[cmd] cancel_youth_scouting: assignment_id={}",
        assignment_id
    );
    cancel_youth_scouting_internal(
        &state,
        Career::Token(career_token),
        &assignment_id,
        Game::clone,
    )
}

/// Ends a youth search in the career `career` names; refused if another career is active. An
/// unknown search removes nothing before it is refused.
pub fn cancel_youth_scouting_internal<R>(
    state: &StateManager,
    career: Career,
    assignment_id: &str,
    project: impl FnOnce(&Game) -> R,
) -> Result<R, String> {
    state.update_game_for(career, |game| {
        ofm_core::scouting::cancel_youth_scouting(game, assignment_id)?;
        Ok(project(game))
    })?
}

#[tauri::command]
pub fn reassign_youth_scouting(
    state: State<'_, Arc<StateManager>>,
    assignment_id: String,
    scout_id: String,
    career_token: u64,
) -> Result<Game, String> {
    info!(
        "[cmd] reassign_youth_scouting: assignment_id={}, scout_id={}",
        assignment_id, scout_id
    );
    reassign_youth_scouting_internal(
        &state,
        Career::Token(career_token),
        &assignment_id,
        &scout_id,
        Game::clone,
    )
}

/// Hands a youth search to another scout in the career `career` names; refused if another career
/// is active. Everything is checked before the one field it writes.
pub fn reassign_youth_scouting_internal<R>(
    state: &StateManager,
    career: Career,
    assignment_id: &str,
    scout_id: &str,
    project: impl FnOnce(&Game) -> R,
) -> Result<R, String> {
    state.update_game_for(career, |game| {
        ofm_core::scouting::reassign_youth_scouting(game, assignment_id, scout_id)?;
        Ok(project(game))
    })?
}

fn parse_youth_region(value: Option<&str>) -> Result<YouthScoutingRegion, String> {
    match value {
        None | Some("") | Some("Domestic") => Ok(YouthScoutingRegion::Domestic),
        Some("International") => Ok(YouthScoutingRegion::International),
        Some(_) => Err(INVALID_YOUTH_SCOUTING_REGION_ERROR.to_string()),
    }
}

fn parse_youth_objective(value: Option<&str>) -> Result<YouthScoutingObjective, String> {
    match value {
        None | Some("") | Some("Balanced") => Ok(YouthScoutingObjective::Balanced),
        Some("HighPotential" | "Potential") => Ok(YouthScoutingObjective::HighPotential),
        Some("ReadySoon" | "Immediate") => Ok(YouthScoutingObjective::ReadySoon),
        Some(_) => Err(INVALID_YOUTH_SCOUTING_OBJECTIVE_ERROR.to_string()),
    }
}

/// The position group a youth search looks for. The screen sends the group's name; an agent may
/// also send a position code, in any case.
fn parse_youth_target_position(value: Option<&str>) -> Result<Option<Position>, String> {
    let Some(value) = value.filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let position = match value.to_uppercase().as_str() {
        "GK" | "GOALKEEPER" => Position::Goalkeeper,
        "DF" | "DEFENDER" | "CB" | "LCB" | "RCB" | "LB" | "RB" | "LWB" | "RWB" => {
            Position::Defender
        }
        "MF" | "MIDFIELDER" | "DM" | "CDM" | "CM" | "LCM" | "RCM" | "AM" | "CAM" | "LM" | "RM" => {
            Position::Midfielder
        }
        "FW" | "FORWARD" | "ST" | "CF" | "LS" | "RS" | "LW" | "RW" | "LF" | "RF" => {
            Position::Forward
        }
        _ => return Err(INVALID_YOUTH_SCOUTING_TARGET_POSITION_ERROR.to_string()),
    };
    Ok(Some(position))
}

#[cfg(test)]
mod tests {
    use super::{
        counter_loan_offer_internal, counter_offer_internal, exercise_loan_buy_option_internal,
        make_loan_offer_internal, make_transfer_bid_internal,
        preview_transfer_bid_financial_impact_internal, respond_to_loan_offer_internal,
        respond_to_offer_internal, resumed_feedback_for_active_game, toggle_loan_list_internal,
        toggle_transfer_list_internal,
    };
    use chrono::{TimeZone, Utc};
    use domain::manager::Manager;
    use domain::negotiation::{ClubMood, NegotiationMood};
    use domain::player::{
        ActiveLoan, LoanOffer, LoanOfferStatus, Player, PlayerAttributes, Position, TransferOffer,
        TransferOfferStatus,
    };
    use domain::season::TransferWindowStatus;
    use domain::team::Team;
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;
    use ofm_core::state::Career;
    use ofm_core::state::StateManager;
    use ofm_core::transfers::{LoanOfferDecision, TransferNegotiationDecision};

    /// Given a lifecycle operation, when any player-move command runs, then it waits at the gate.
    #[test]
    fn every_player_move_command_waits_for_the_lifecycle_gate() {
        type MoveCommand = fn(&StateManager);
        let commands: [(&str, MoveCommand); 8] = [
            ("termination", |state| {
                let _ = crate::commands::contracts::terminate_contract_now_internal(
                    state,
                    Career::Active,
                    "missing",
                );
            }),
            ("bid", |state| {
                let _ = make_transfer_bid_internal(state, Career::Active, "missing", 1);
            }),
            ("respond transfer", |state| {
                let _ =
                    respond_to_offer_internal(state, Career::Active, "missing", "missing", true);
            }),
            ("counter transfer", |state| {
                let _ = counter_offer_internal(state, Career::Active, "missing", "missing", 1);
            }),
            ("loan", |state| {
                let _ = make_loan_offer_internal(
                    state,
                    Career::Active,
                    "missing",
                    "2027-01-01",
                    50,
                    None,
                );
            }),
            ("respond loan", |state| {
                let _ = respond_to_loan_offer_internal(
                    state,
                    Career::Active,
                    "missing",
                    "missing",
                    true,
                );
            }),
            ("counter loan", |state| {
                let _ = counter_loan_offer_internal(
                    state,
                    Career::Active,
                    "missing",
                    "missing",
                    "2027-01-01",
                    50,
                    None,
                );
            }),
            ("buy option", |state| {
                let _ = exercise_loan_buy_option_internal(state, Career::Active, "missing");
            }),
        ];
        for (name, command) in commands {
            let state = std::sync::Arc::new(StateManager::new());
            let gate = crate::application::live_session::operation();
            let (started_tx, started_rx) = std::sync::mpsc::channel();
            let (done_tx, done_rx) = std::sync::mpsc::channel();
            let handle = std::thread::spawn(move || {
                started_tx.send(()).unwrap();
                command(&state);
                done_tx.send(()).unwrap();
            });
            started_rx.recv().unwrap();
            let while_held = done_rx
                .recv_timeout(std::time::Duration::from_millis(300))
                .ok();
            drop(gate);
            if while_held.is_none() {
                done_rx
                    .recv_timeout(std::time::Duration::from_secs(30))
                    .unwrap();
            }
            handle.join().unwrap();
            assert_eq!(while_held, None, "{name} must wait for the lifecycle gate");
        }
    }

    /// Given a gate held during a valid purchase or loan, when the command starts, then the
    /// player's club changes only after the gate is released.
    #[test]
    fn successful_player_moves_write_only_after_the_gate_is_released() {
        for is_loan in [false, true] {
            let mut game = make_bid_game();
            game.players[0].loan_listed = true;
            let state = std::sync::Arc::new(StateManager::new());
            state.set_game(game);
            let gate = crate::application::live_session::operation();
            let (started_tx, started_rx) = std::sync::mpsc::channel();
            let worker = state.clone();
            let handle = std::thread::spawn(move || {
                crate::application::live_session::GATE_ATTEMPT
                    .with(|hook| *hook.borrow_mut() = Some(started_tx));
                if is_loan {
                    make_loan_offer_internal(
                        &worker,
                        Career::Active,
                        "player-2",
                        "2027-01-01",
                        100,
                        None,
                    )
                    .map(|_| ())
                } else {
                    make_transfer_bid_internal(&worker, Career::Active, "player-2", 1_050_000)
                        .map(|_| ())
                }
            });
            let reached_gate = started_rx
                .recv_timeout(std::time::Duration::from_secs(2))
                .is_ok();
            std::thread::sleep(std::time::Duration::from_millis(300));
            let before_release = state
                .get_game(|game| game.players[0].team_id.clone())
                .unwrap();
            drop(gate);
            handle.join().unwrap().unwrap();
            assert!(reached_gate, "player move must attempt the lifecycle gate");
            assert_eq!(before_release.as_deref(), Some("team-2"));
            assert_eq!(
                state
                    .get_game(|game| game.players[0].team_id.clone())
                    .unwrap()
                    .as_deref(),
                Some("team-1")
            );
        }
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
            handling: 30,
            reflexes: 30,
            aerial: 60,
        }
    }

    fn make_user_team() -> Team {
        let mut team = Team::new(
            "team-1".to_string(),
            "User FC".to_string(),
            "USR".to_string(),
            "England".to_string(),
            "London".to_string(),
            "User Ground".to_string(),
            25_000,
        );
        team.finance = 5_000_000;
        team.transfer_budget = 2_000_000;
        team.manager_id = Some("manager-1".to_string());
        team
    }

    fn make_buyer_team() -> Team {
        let mut team = Team::new(
            "team-2".to_string(),
            "Buyer FC".to_string(),
            "BUY".to_string(),
            "England".to_string(),
            "Liverpool".to_string(),
            "Buyer Ground".to_string(),
            28_000,
        );
        team.finance = 6_000_000;
        team.transfer_budget = 3_000_000;
        team
    }

    fn make_player_with_offer() -> Player {
        let mut player = Player::new(
            "player-1".to_string(),
            "P. One".to_string(),
            "Player One".to_string(),
            "2000-01-01".to_string(),
            "England".to_string(),
            Position::Forward,
            default_attrs(),
        );
        player.team_id = Some("team-1".to_string());
        player.stage_contract_end(Some("2028-06-30".to_string()));
        player.market_value = 1_000_000;
        player.transfer_offers.push(TransferOffer {
            id: "offer-1".to_string(),
            from_team_id: "team-2".to_string(),
            fee: 900_000,
            wage_offered: 0,
            last_manager_fee: None,
            negotiation_round: 1,
            suggested_counter_fee: None,
            status: TransferOfferStatus::Pending,
            date: "2026-08-01".to_string(),
            registration_date: None,
            closed_on: None,
            registration_failure_reason: None,
            club_mood: None,
        });
        player
    }

    /// Squad depth for both clubs, so one player leaving never takes either
    /// below the squad floor — these tests are about the command, not the
    /// floor. Inert: no wage and no market value, so no budget moves for it.
    fn give_both_clubs_squad_depth(game: &mut Game) {
        for team_id in ["team-1", "team-2"] {
            // One more than the minimum in every group, sixteen in all.
            let depth = [3, 5, 5, 3];
            for ((group, _), count) in ofm_core::squad_floor::MIN_PLAYERS_PER_GROUP
                .into_iter()
                .zip(depth)
            {
                for index in 0..count {
                    let mut player = Player::new(
                        format!("depth-{team_id}-{group:?}-{index}"),
                        format!("Depth {index}"),
                        format!("Depth {group:?} {index}"),
                        "1996-01-01".to_string(),
                        "England".to_string(),
                        group.clone(),
                        default_attrs(),
                    );
                    player.team_id = Some(team_id.to_string());
                    player.stage_contract_end(Some("2031-06-30".to_string()));
                    player.market_value = 0;
                    game.players.push(player);
                }
            }
        }
    }

    fn make_game() -> Game {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2026, 8, 1, 12, 0, 0).unwrap());
        let mut manager = Manager::new(
            "manager-1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team-1".to_string());

        let mut game = Game::new(
            clock,
            manager,
            vec![make_user_team(), make_buyer_team()],
            vec![make_player_with_offer()],
            vec![],
            vec![],
        );
        game.season_context.transfer_window.status = TransferWindowStatus::Open;
        give_both_clubs_squad_depth(&mut game);
        game
    }

    fn make_bid_target_player() -> Player {
        let mut player = Player::new(
            "player-2".to_string(),
            "P. Two".to_string(),
            "Player Two".to_string(),
            "2000-01-01".to_string(),
            "England".to_string(),
            Position::Forward,
            default_attrs(),
        );
        player.team_id = Some("team-2".to_string());
        player.stage_contract_end(Some("2028-06-30".to_string()));
        player.market_value = 1_000_000;
        // Rated 50: the buyer's standard wage for him is about 10,000, not the 1,000 he earns.
        player.ovr = 50;
        player.stage_wage(1_000);
        player.morale = 35;
        player.stats.appearances = 1;
        player
    }

    fn make_bid_game() -> Game {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2026, 8, 1, 12, 0, 0).unwrap());
        let mut manager = Manager::new(
            "manager-1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team-1".to_string());

        let mut game = Game::new(
            clock,
            manager,
            vec![make_user_team(), make_buyer_team()],
            vec![make_bid_target_player()],
            vec![],
            vec![],
        );
        game.season_context.transfer_window.status = TransferWindowStatus::Open;
        game.teams[0].reputation = 700;
        game.teams[1].reputation = 350;
        give_both_clubs_squad_depth(&mut game);
        game
    }

    /// Given career B is active (token 2) and a screen still holds career A's token (1)
    /// When a bid, a counter, a loan offer, a loan buy option and a transfer-list toggle arrive
    ///      with A's token
    /// Then each is refused with the career-changed key and career B's players and clubs are
    ///      untouched; the same bid with B's own token goes through.
    #[test]
    fn transfer_writes_for_a_replaced_career_are_refused_and_change_nothing() {
        let state = StateManager::new();
        let mut game = make_bid_game();
        game.career_token = 2;
        state.set_game(game);
        let before = state.get_game(|game| game.clone()).unwrap();
        let stale = Career::Token(1);

        let refusals = [
            make_transfer_bid_internal(&state, stale, "player-2", 900_000).map(|_| ()),
            counter_offer_internal(&state, stale, "player-2", "offer-1", 900_000).map(|_| ()),
            make_loan_offer_internal(&state, stale, "player-2", "2027-01-01", 100, None)
                .map(|_| ()),
            exercise_loan_buy_option_internal(&state, stale, "player-2").map(|_| ()),
            toggle_transfer_list_internal(&state, stale, "player-1").map(|_| ()),
        ];

        for refusal in refusals {
            assert_eq!(refusal, Err("be.error.careerChanged".to_string()));
        }
        let after = state.get_game(|game| game.clone()).unwrap();
        assert_eq!(
            crate::commands::game_json::game_json(&after),
            crate::commands::game_json::game_json(&before)
        );
        assert!(make_transfer_bid_internal(&state, Career::Token(2), "player-2", 900_000).is_ok());
    }

    /// Given an offer whose club was left guarded, with numbers no round's rule gives
    /// When the talks over it are reopened
    /// Then they show what the offer holds.
    #[test]
    fn reopened_talks_show_what_the_offer_holds() {
        let state = StateManager::new();
        let mut game = make_game();
        game.players[0].transfer_offers[0].club_mood = Some(ClubMood {
            mood: NegotiationMood::Guarded,
            tension: 61,
            patience: 23,
        });
        state.set_game(game);

        let shown = resumed_feedback_for_active_game(&state, "player-1", "offer-1").unwrap();

        assert_eq!(
            (shown.mood, shown.tension, shown.patience),
            (NegotiationMood::Guarded, 61, 23)
        );
    }

    /// Given a player with no offer of that id
    /// When talks over it are asked for
    /// Then the request is refused.
    #[test]
    fn talks_over_an_offer_that_is_not_there_are_refused() {
        let state = StateManager::new();
        state.set_game(make_game());

        let refused = resumed_feedback_for_active_game(&state, "player-1", "offer-gone");

        assert_eq!(
            refused.map(|_| ()),
            Err("be.error.transfers.offerNotPending".to_string())
        );
    }

    #[test]
    fn counter_offer_internal_returns_payload_and_updates_state() {
        let state = StateManager::new();
        state.set_game(make_game());

        let response =
            counter_offer_internal(&state, Career::Active, "player-1", "offer-1", 1_050_000)
                .expect("response");

        assert_eq!(response.decision, TransferNegotiationDecision::Accepted);
        assert_eq!(response.game.players[0].team_id.as_deref(), Some("team-2"));
        assert_eq!(
            response.game.players[0].transfer_offers[0].status,
            TransferOfferStatus::Accepted
        );

        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        assert_eq!(
            stored_game
                .players
                .iter()
                .find(|player| player.id == "player-1")
                .and_then(|player| player.team_id.clone())
                .as_deref(),
            Some("team-2")
        );
    }

    #[test]
    fn make_transfer_bid_internal_returns_payload_and_updates_state() {
        let state = StateManager::new();
        state.set_game(make_bid_game());

        let response = make_transfer_bid_internal(&state, Career::Active, "player-2", 1_050_000)
            .expect("response");

        assert_eq!(response.decision, TransferNegotiationDecision::Accepted);
        assert_eq!(response.game.players[0].team_id.as_deref(), Some("team-1"));
        assert_eq!(
            response.game.players[0].transfer_offers[0].status,
            TransferOfferStatus::Accepted
        );

        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        assert_eq!(
            stored_game
                .players
                .iter()
                .find(|player| player.id == "player-2")
                .and_then(|player| player.team_id.clone())
                .as_deref(),
            Some("team-1")
        );
    }

    #[test]
    fn make_transfer_bid_internal_preserves_scheduled_registration_date() {
        let state = StateManager::new();
        let mut game = make_bid_game();
        game.clock.current_date = Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap();
        game.season_context.transfer_window.status = TransferWindowStatus::Closed;
        game.season_context.transfer_window.opens_on = Some("2027-01-01".to_string());
        state.set_game(game);

        let response = make_transfer_bid_internal(&state, Career::Active, "player-2", 1_050_000)
            .expect("response");

        assert_eq!(response.decision, TransferNegotiationDecision::Accepted);
        assert_eq!(response.registration_date.as_deref(), Some("2027-01-01"));
        assert_eq!(response.game.players[0].team_id.as_deref(), Some("team-2"));
        assert_eq!(
            response.game.players[0].transfer_offers[0].status,
            TransferOfferStatus::PendingRegistration
        );
        assert_eq!(
            response.game.players[0].transfer_offers[0]
                .registration_date
                .as_deref(),
            Some("2027-01-01")
        );
    }

    #[test]
    fn make_loan_offer_internal_returns_payload_and_updates_state() {
        let state = StateManager::new();
        let mut game = make_bid_game();
        game.players[0].loan_listed = true;
        state.set_game(game);

        let response =
            make_loan_offer_internal(&state, Career::Active, "player-2", "2027-01-01", 100, None)
                .expect("response");

        assert_eq!(response.decision, LoanOfferDecision::Accepted);
        assert_eq!(response.game.players[0].team_id.as_deref(), Some("team-1"));
        assert!(response.game.players[0].active_loan.is_some());
        assert_eq!(
            response.game.players[0].loan_offers[0].status,
            LoanOfferStatus::Accepted
        );

        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        assert_eq!(
            stored_game
                .players
                .iter()
                .find(|player| player.id == "player-2")
                .and_then(|player| player.active_loan.as_ref())
                .map(|loan| loan.parent_team_id.as_str()),
            Some("team-2")
        );
    }

    #[test]
    fn exercise_loan_buy_option_internal_updates_state() {
        let state = StateManager::new();
        let mut game = make_bid_game();
        game.players[0].loan_listed = true;
        state.set_game(game);

        make_loan_offer_internal(
            &state,
            Career::Active,
            "player-2",
            "2027-01-01",
            100,
            Some(1_000_000),
        )
        .expect("loan-to-buy offer");
        let response = exercise_loan_buy_option_internal(&state, Career::Active, "player-2")
            .expect("exercise option");

        let player = response
            .players
            .iter()
            .find(|player| player.id == "player-2")
            .expect("player should exist");
        assert_eq!(player.team_id.as_deref(), Some("team-1"));
        assert!(player.active_loan.is_none());

        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        assert_eq!(
            stored_game
                .players
                .iter()
                .find(|player| player.id == "player-2")
                .and_then(|player| player.active_loan.as_ref()),
            None
        );
    }

    #[test]
    fn make_transfer_bid_internal_can_return_counter_offer_feedback() {
        let state = StateManager::new();
        state.set_game(make_bid_game());

        let response = make_transfer_bid_internal(&state, Career::Active, "player-2", 900_000)
            .expect("response");

        assert_eq!(response.decision, TransferNegotiationDecision::CounterOffer);
        assert_eq!(response.suggested_fee, Some(950_000));
        assert!(!response.is_terminal);
        assert_eq!(response.feedback.round, 1);

        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        assert_eq!(
            stored_game
                .players
                .iter()
                .find(|player| player.id == "player-2")
                .and_then(|player| player.team_id.clone())
                .as_deref(),
            Some("team-2")
        );
    }

    #[test]
    fn make_transfer_bid_internal_uses_existing_negotiation_round_on_follow_up_bid() {
        let state = StateManager::new();
        state.set_game(make_bid_game());

        let first = make_transfer_bid_internal(&state, Career::Active, "player-2", 900_000)
            .expect("first bid");
        assert_eq!(first.decision, TransferNegotiationDecision::CounterOffer);
        assert_eq!(first.feedback.round, 1);

        let second = make_transfer_bid_internal(&state, Career::Active, "player-2", 950_000)
            .expect("second bid");

        assert_eq!(second.decision, TransferNegotiationDecision::Accepted);
        assert_eq!(second.feedback.round, 2);
        assert_eq!(second.game.players[0].team_id.as_deref(), Some("team-1"));
    }

    #[test]
    fn respond_to_offer_internal_returns_game_and_updates_state() {
        let state = StateManager::new();
        state.set_game(make_game());

        let response =
            respond_to_offer_internal(&state, Career::Active, "player-1", "offer-1", false)
                .expect("response");

        let player = response
            .players
            .iter()
            .find(|player| player.id == "player-1")
            .expect("player should exist");
        assert_eq!(player.team_id.as_deref(), Some("team-1"));
        assert_eq!(
            player.transfer_offers[0].status,
            TransferOfferStatus::Rejected
        );

        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        let stored_player = stored_game
            .players
            .iter()
            .find(|player| player.id == "player-1")
            .expect("stored player should exist");
        assert_eq!(stored_player.team_id.as_deref(), Some("team-1"));
        assert_eq!(
            stored_player.transfer_offers[0].status,
            TransferOfferStatus::Rejected
        );
    }

    #[test]
    fn respond_to_loan_offer_internal_returns_game_and_updates_state() {
        let state = StateManager::new();
        let mut game = make_game();
        game.players[0].loan_listed = true;
        game.players[0].loan_offers.push(LoanOffer {
            id: "loan-offer-1".to_string(),
            from_team_id: "team-2".to_string(),
            parent_team_id: "team-1".to_string(),
            start_date: "2026-08-01".to_string(),
            end_date: "2027-01-01".to_string(),
            wage_contribution_pct: 75,
            buy_option_fee: None,
            last_manager_wage_contribution_pct: None,
            last_manager_end_date: None,
            last_manager_buy_option_fee: None,
            negotiation_round: 1,
            suggested_wage_contribution_pct: None,
            suggested_end_date: None,
            suggested_buy_option_fee: None,
            status: LoanOfferStatus::Pending,
            date: "2026-08-01".to_string(),
            closed_on: None,
        });
        state.set_game(game);

        let response = respond_to_loan_offer_internal(
            &state,
            Career::Active,
            "player-1",
            "loan-offer-1",
            true,
        )
        .expect("response");

        let player = response
            .players
            .iter()
            .find(|player| player.id == "player-1")
            .expect("player should exist");
        assert_eq!(player.team_id.as_deref(), Some("team-2"));
        assert_eq!(player.loan_offers[0].status, LoanOfferStatus::Accepted);
        assert!(player.active_loan.is_some());

        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        let stored_player = stored_game
            .players
            .iter()
            .find(|player| player.id == "player-1")
            .expect("stored player should exist");
        assert_eq!(stored_player.team_id.as_deref(), Some("team-2"));
        assert!(stored_player.active_loan.is_some());
    }

    /// Given an affordable AI borrower, when its accepted counter passes through the command adapter, then the payload and stored game reflect the agreed loan.
    #[test]
    fn counter_loan_offer_internal_returns_payload_and_updates_state() {
        let state = StateManager::new();
        let mut game = make_game();
        game.teams[1].wage_budget = 500_000;
        game.players[0].loan_listed = true;
        game.players[0].stage_wage(520_000);
        game.players[0].ovr = 68;
        game.players[0].potential = 78;
        game.teams[1].finance = 6_000_000;
        game.players[0].loan_offers.push(LoanOffer {
            id: "loan-offer-counter".to_string(),
            from_team_id: "team-2".to_string(),
            parent_team_id: "team-1".to_string(),
            start_date: "2026-08-01".to_string(),
            end_date: "2027-01-01".to_string(),
            wage_contribution_pct: 65,
            buy_option_fee: None,
            last_manager_wage_contribution_pct: None,
            last_manager_end_date: None,
            last_manager_buy_option_fee: None,
            negotiation_round: 1,
            suggested_wage_contribution_pct: None,
            suggested_end_date: None,
            suggested_buy_option_fee: None,
            status: LoanOfferStatus::Pending,
            date: "2026-08-01".to_string(),
            closed_on: None,
        });
        state.set_game(game);

        let response = counter_loan_offer_internal(
            &state,
            Career::Active,
            "player-1",
            "loan-offer-counter",
            "2027-01-01",
            85,
            None,
        )
        .expect("response");

        assert_eq!(response.decision, LoanOfferDecision::Accepted);
        assert_eq!(response.game.players[0].team_id.as_deref(), Some("team-2"));
        assert_eq!(
            response.game.players[0].loan_offers[0].last_manager_wage_contribution_pct,
            Some(85)
        );

        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        let stored_player = stored_game
            .players
            .iter()
            .find(|player| player.id == "player-1")
            .expect("stored player should exist");
        assert_eq!(stored_player.team_id.as_deref(), Some("team-2"));
        assert!(stored_player.active_loan.is_some());
    }

    #[test]
    fn toggle_transfer_list_internal_updates_state() {
        let state = StateManager::new();
        state.set_game(make_game());

        let response =
            toggle_transfer_list_internal(&state, Career::Active, "player-1").expect("response");

        let player = response
            .players
            .iter()
            .find(|player| player.id == "player-1")
            .expect("player should exist");
        assert!(player.transfer_listed);

        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        let stored_player = stored_game
            .players
            .iter()
            .find(|player| player.id == "player-1")
            .expect("stored player should exist");
        assert!(stored_player.transfer_listed);
    }

    #[test]
    fn toggle_loan_list_internal_updates_state() {
        let state = StateManager::new();
        state.set_game(make_game());

        let response =
            toggle_loan_list_internal(&state, Career::Active, "player-1").expect("response");

        let player = response
            .players
            .iter()
            .find(|player| player.id == "player-1")
            .expect("player should exist");
        assert!(player.loan_listed);

        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        let stored_player = stored_game
            .players
            .iter()
            .find(|player| player.id == "player-1")
            .expect("stored player should exist");
        assert!(stored_player.loan_listed);
    }

    /// Given a player at another club
    /// When the user (or an agent) tries to put him on the transfer list
    /// Then it is refused as not his player, and the player stays off the list: listing lowers
    ///      the fee his club accepts (#1206)
    #[test]
    fn toggle_transfer_list_internal_rejects_other_club_player() {
        let state = StateManager::new();
        state.set_game(make_bid_game());

        let error = toggle_transfer_list_internal(&state, Career::Active, "player-2")
            .expect_err("transfer listing another club's player should fail");

        assert_eq!(error, "be.error.transfers.playerNotOwnedByUser");
        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        let stored_player = stored_game
            .players
            .iter()
            .find(|player| player.id == "player-2")
            .expect("stored player should exist");
        assert!(!stored_player.transfer_listed);
    }

    /// Given one of the user's players out on loan
    /// When the user tries to put him on the transfer list
    /// Then it is refused, as listing him for a loan already is
    #[test]
    fn toggle_transfer_list_internal_rejects_active_loan_player() {
        let state = StateManager::new();
        let mut game = make_game();
        game.players[0].active_loan = Some(ActiveLoan {
            parent_team_id: "team-1".to_string(),
            loan_team_id: "team-2".to_string(),
            start_date: "2026-08-01".to_string(),
            end_date: "2027-01-01".to_string(),
            wage_contribution_pct: 75,
            buy_option_fee: None,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
        state.set_game(game);

        let error = toggle_transfer_list_internal(&state, Career::Active, "player-1")
            .expect_err("a player out on loan should not be transfer-listed");

        assert_eq!(error, "be.error.transfers.playerAlreadyLoaned");
        let stored = state
            .get_game(|game| game.players[0].transfer_listed)
            .expect("stored game");
        assert!(!stored);
    }

    /// Given one of the user's players on the transfer and loan lists, whose loan to another club is
    ///      agreed and waiting for the window to register (he is still at the user's club)
    /// When the user takes him off each list
    /// Then both succeed: a loan stops a listing being made, never one being undone
    #[test]
    fn a_player_out_on_loan_can_still_be_taken_off_a_list() {
        let state = StateManager::new();
        let mut game = make_game();
        game.players[0].transfer_listed = true;
        game.players[0].loan_listed = true;
        game.players[0].loan_offers.push(LoanOffer {
            id: "pending-loan-registration".to_string(),
            from_team_id: "team-2".to_string(),
            parent_team_id: "team-1".to_string(),
            start_date: "2026-09-01".to_string(),
            end_date: "2027-01-01".to_string(),
            wage_contribution_pct: 75,
            buy_option_fee: None,
            last_manager_wage_contribution_pct: None,
            last_manager_end_date: None,
            last_manager_buy_option_fee: None,
            negotiation_round: 1,
            suggested_wage_contribution_pct: None,
            suggested_end_date: None,
            suggested_buy_option_fee: None,
            status: LoanOfferStatus::PendingRegistration,
            date: "2026-08-01".to_string(),
            closed_on: None,
        });
        state.set_game(game);

        toggle_transfer_list_internal(&state, Career::Active, "player-1")
            .expect("taking him off the transfer list");
        toggle_loan_list_internal(&state, Career::Active, "player-1")
            .expect("taking him off the loan list");

        let listed = state
            .get_game(|game| (game.players[0].transfer_listed, game.players[0].loan_listed))
            .expect("stored game");
        assert_eq!(listed, (false, false));
    }

    #[test]
    fn toggle_loan_list_internal_rejects_other_club_player() {
        let state = StateManager::new();
        state.set_game(make_bid_game());

        let error = toggle_loan_list_internal(&state, Career::Active, "player-2")
            .expect_err("loan listing another club's player should fail");

        assert_eq!(error, "be.error.transfers.playerNotOwnedByUser");
        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        let stored_player = stored_game
            .players
            .iter()
            .find(|player| player.id == "player-2")
            .expect("stored player should exist");
        assert!(!stored_player.loan_listed);
    }

    #[test]
    fn toggle_loan_list_internal_rejects_active_loan_player() {
        let state = StateManager::new();
        let mut game = make_game();
        game.players[0].active_loan = Some(ActiveLoan {
            parent_team_id: "team-1".to_string(),
            loan_team_id: "team-2".to_string(),
            start_date: "2026-08-01".to_string(),
            end_date: "2027-01-01".to_string(),
            wage_contribution_pct: 75,
            buy_option_fee: None,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
        state.set_game(game);

        let error = toggle_loan_list_internal(&state, Career::Active, "player-1")
            .expect_err("active loan player should not be loan-listed");

        assert_eq!(error, "be.error.transfers.playerAlreadyLoaned");
        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        let stored_player = stored_game
            .players
            .iter()
            .find(|player| player.id == "player-1")
            .expect("stored player should exist");
        assert!(!stored_player.loan_listed);
    }

    #[test]
    fn toggle_loan_list_internal_rejects_pending_loan_registration_player() {
        let state = StateManager::new();
        let mut game = make_game();
        game.players[0].loan_offers.push(LoanOffer {
            id: "pending-loan-registration".to_string(),
            from_team_id: "team-2".to_string(),
            parent_team_id: "team-1".to_string(),
            start_date: "2026-09-01".to_string(),
            end_date: "2027-01-01".to_string(),
            wage_contribution_pct: 75,
            buy_option_fee: None,
            last_manager_wage_contribution_pct: None,
            last_manager_end_date: None,
            last_manager_buy_option_fee: None,
            negotiation_round: 1,
            suggested_wage_contribution_pct: None,
            suggested_end_date: None,
            suggested_buy_option_fee: None,
            status: LoanOfferStatus::PendingRegistration,
            date: "2026-08-01".to_string(),
            closed_on: None,
        });
        state.set_game(game);

        let error = toggle_loan_list_internal(&state, Career::Active, "player-1")
            .expect_err("pending loan registration player should not be loan-listed");

        assert_eq!(error, "be.error.transfers.playerAlreadyLoaned");
        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        let stored_player = stored_game
            .players
            .iter()
            .find(|player| player.id == "player-1")
            .expect("stored player should exist");
        assert!(!stored_player.loan_listed);
    }

    #[test]
    fn preview_transfer_bid_financial_impact_internal_returns_projection() {
        let state = StateManager::new();
        state.set_game(make_bid_game());

        let response =
            preview_transfer_bid_financial_impact_internal(&state, "player-2", 1_000_000)
                .expect("response");

        assert_eq!(response.projection.transfer_budget_before, 2_000_000);
        assert_eq!(response.projection.transfer_budget_after, 1_000_000);
        assert_eq!(response.projection.finance_before, 5_000_000);
        assert_eq!(response.projection.finance_after, 4_000_000);
        assert!(!response.projection.exceeds_transfer_budget);
        assert!(!response.projection.exceeds_finance);
        // Window is open in the fixture — the debit fires today, no deferred
        // registration date to surface.
        assert!(response.projection.pending_registration_date.is_none());
        assert_eq!(
            response.projection.current_weekly_wage_spend,
            response.projection.annual_wage_bill_before
        );
        assert_eq!(
            response.projection.projected_weekly_wage_spend,
            response.projection.annual_wage_bill_after
        );
        assert_eq!(
            response.projection.weekly_wage_budget,
            response.projection.annual_wage_budget
        );
        // He is shown at the wage the buyer would pay (its standard terms, rounded up to
        // the thousand), not the 1,000 he earns at his club.
        assert_ne!(response.projection.incoming_player_weekly_wage, 1_000);
        assert_eq!(
            response.projection.incoming_player_weekly_wage,
            response.projection.annual_wage_bill_after
                - response.projection.annual_wage_bill_before
        );
    }

    #[test]
    fn preview_transfer_bid_financial_impact_reports_pending_registration_date_when_window_closed()
    {
        let state = StateManager::new();
        let mut game = make_bid_game();
        game.clock.current_date = Utc.with_ymd_and_hms(2026, 12, 20, 12, 0, 0).unwrap();
        game.season_context.transfer_window.status = TransferWindowStatus::Closed;
        game.season_context.transfer_window.opens_on = Some("2027-01-02".to_string());
        state.set_game(game);

        let response =
            preview_transfer_bid_financial_impact_internal(&state, "player-2", 1_000_000)
                .expect("response");

        assert_eq!(
            response.projection.pending_registration_date.as_deref(),
            Some("2027-01-02"),
        );
    }

    #[test]
    fn parse_youth_region_returns_backend_key_when_value_is_unsupported() {
        let result = super::parse_youth_region(Some("Intergalactic"));

        assert_eq!(
            result.unwrap_err(),
            super::INVALID_YOUTH_SCOUTING_REGION_ERROR
        );
    }

    #[test]
    fn parse_youth_objective_returns_backend_key_when_value_is_unsupported() {
        let result = super::parse_youth_objective(Some("WonderkidOnly"));

        assert_eq!(
            result.unwrap_err(),
            super::INVALID_YOUTH_SCOUTING_OBJECTIVE_ERROR
        );
    }

    #[test]
    fn parse_youth_target_position_returns_backend_key_when_value_is_unsupported() {
        let result = super::parse_youth_target_position(Some("Sweeper"));

        assert_eq!(
            result.unwrap_err(),
            super::INVALID_YOUTH_SCOUTING_TARGET_POSITION_ERROR
        );
    }

    /// Given the shorthands an agent may send
    /// When they are read by the parser the screen uses too
    /// Then each names the option it always did
    #[test]
    fn the_shorthands_an_agent_sends_name_the_same_options() {
        assert_eq!(
            super::parse_youth_objective(Some("Potential")),
            Ok(super::YouthScoutingObjective::HighPotential)
        );
        assert_eq!(
            super::parse_youth_objective(Some("Immediate")),
            Ok(super::YouthScoutingObjective::ReadySoon)
        );
        for (code, position) in [
            ("gk", Position::Goalkeeper),
            ("LWB", Position::Defender),
            ("cam", Position::Midfielder),
            ("ST", Position::Forward),
        ] {
            assert_eq!(
                super::parse_youth_target_position(Some(code)),
                Ok(Some(position)),
                "{code}"
            );
        }
    }

    #[test]
    fn parse_youth_target_position_accepts_goalkeeper() {
        let result = super::parse_youth_target_position(Some("Goalkeeper"));

        assert_eq!(result.unwrap(), Some(Position::Goalkeeper));
    }
}
