//! Contract renewals: evaluating and proposing new terms to the manager's own
//! players, the AI-delegated bulk renewal path, and the negotiation-state helpers
//! (rounds, cooling, manager blocks, relationship gating, feedback) behind them.
//! Byte-faithful extraction from the original contracts.rs.

use super::*;

pub(crate) fn renewal_outcome(
    decision: RenewalDecision,
    suggested_wage: Option<u32>,
    suggested_years: Option<u32>,
    session_status: RenewalSessionStatus,
    is_terminal: bool,
    cooled_off: bool,
    feedback: Option<NegotiationFeedback>,
) -> RenewalOutcome {
    RenewalOutcome {
        decision,
        suggested_wage,
        suggested_years,
        session_status,
        is_terminal,
        cooled_off,
        feedback,
    }
}

pub fn project_renewal_financial_impact(
    game: &Game,
    player_id: &str,
    offered_wage: u32,
) -> Result<RenewalFinancialProjection, String> {
    owned_player(game, player_id)?;
    project_renewal_financial_impact_service(game, player_id, offered_wage)
}

pub fn evaluate_renewal_offer(
    player: &Player,
    team: &Team,
    current_date: Day,
    offer: &RenewalOffer,
) -> RenewalOutcome {
    let round = next_renewal_round(player, None);
    let expected_wage = renewal_ask(player, team, current_date);
    let expected_years = expected_renewal_years(player, current_date);
    let minimum_wage = minimum_acceptable_wage(player.wage()).min(expected_wage);

    if offer.contract_years == 0 || offer.contract_years > MAX_CONTRACT_YEARS {
        let feedback = build_renewal_feedback(
            player,
            current_date,
            RenewalDecision::Rejected,
            RenewalSessionStatus::Stalled,
            round,
            expected_wage,
            false,
        );
        return renewal_outcome(
            RenewalDecision::Rejected,
            None,
            None,
            RenewalSessionStatus::Stalled,
            false,
            false,
            Some(feedback),
        );
    }

    if let Some(outcome) = non_extending_renewal_outcome(player, team, current_date, offer) {
        return outcome;
    }

    if is_insulting_wage_offer(expected_wage, offer.weekly_wage) {
        let feedback = build_renewal_feedback(
            player,
            current_date,
            RenewalDecision::Rejected,
            RenewalSessionStatus::Blocked,
            round,
            expected_wage,
            false,
        );
        return renewal_outcome(
            RenewalDecision::Rejected,
            None,
            None,
            RenewalSessionStatus::Blocked,
            true,
            false,
            Some(feedback),
        );
    }

    if offer.weekly_wage < minimum_wage {
        let feedback = build_renewal_feedback(
            player,
            current_date,
            RenewalDecision::Rejected,
            RenewalSessionStatus::Stalled,
            round,
            expected_wage,
            false,
        );
        return renewal_outcome(
            RenewalDecision::Rejected,
            None,
            None,
            RenewalSessionStatus::Stalled,
            false,
            false,
            Some(feedback),
        );
    }

    if offer.weekly_wage >= expected_wage
        && expected_years.is_some_and(|years| offer.contract_years >= years)
    {
        let feedback = build_renewal_feedback(
            player,
            current_date,
            RenewalDecision::Accepted,
            RenewalSessionStatus::Agreed,
            round,
            expected_wage,
            false,
        );
        return renewal_outcome(
            RenewalDecision::Accepted,
            None,
            None,
            RenewalSessionStatus::Agreed,
            true,
            false,
            Some(feedback),
        );
    }

    let feedback = build_renewal_feedback(
        player,
        current_date,
        RenewalDecision::CounterOffer,
        RenewalSessionStatus::Open,
        round,
        expected_wage,
        false,
    );

    renewal_outcome(
        RenewalDecision::CounterOffer,
        Some(expected_wage),
        expected_years,
        RenewalSessionStatus::Open,
        false,
        false,
        Some(feedback),
    )
}

/// Invalid lengths do not consume a negotiation round or alter the contract.
fn non_extending_renewal_outcome(
    player: &Player,
    team: &Team,
    current_date: Day,
    offer: &RenewalOffer,
) -> Option<RenewalOutcome> {
    let minimum = minimum_renewal_years(current_date, player.contract_end());
    if minimum.is_some_and(|years| offer.contract_years >= years) {
        return None;
    }
    let round = next_renewal_round(player, None);
    let mut feedback = build_renewal_feedback(
        player,
        current_date,
        RenewalDecision::Rejected,
        RenewalSessionStatus::Stalled,
        round,
        renewal_ask(player, team, current_date),
        false,
    );
    feedback.mood = NegotiationMood::Firm;
    feedback.headline_key = ERR_RENEWAL_DOES_NOT_EXTEND.to_string();
    feedback.detail_key = minimum.map(|_| RENEWAL_MINIMUM_YEARS_KEY.to_string());
    if let Some(years) = minimum {
        feedback
            .params
            .insert("years".to_string(), years.to_string());
    }
    Some(renewal_outcome(
        RenewalDecision::Rejected,
        None,
        minimum,
        RenewalSessionStatus::Stalled,
        false,
        false,
        Some(feedback),
    ))
}

/// Blocked talks and a deal already agreed today retain their existing response
/// before validation of a new offer, without cooling or recording an attempt.
fn settled_renewal_outcome(player: &Player, current_date: Day) -> Option<RenewalOutcome> {
    let today = current_date.to_iso();
    let round = next_renewal_round(player, Some(today.as_str()));
    if has_active_manager_block(player, current_date) {
        return Some(renewal_outcome(
            RenewalDecision::Rejected,
            None,
            None,
            RenewalSessionStatus::Blocked,
            true,
            false,
            Some(build_renewal_feedback(
                player,
                current_date,
                RenewalDecision::Rejected,
                RenewalSessionStatus::Blocked,
                round,
                0,
                false,
            )),
        ));
    }

    if let Some(state) = player.morale_core.renewal_state.as_ref()
        && state.status == RenewalSessionStatus::Agreed
        && state.last_attempt_date.as_deref() == Some(today.as_str())
    {
        return Some(renewal_outcome(
            RenewalDecision::Rejected,
            None,
            None,
            RenewalSessionStatus::Agreed,
            true,
            false,
            Some(build_renewal_feedback(
                player,
                current_date,
                RenewalDecision::Accepted,
                RenewalSessionStatus::Agreed,
                round,
                player.wage(),
                false,
            )),
        ));
    }

    None
}

pub fn propose_renewal(
    game: &mut Game,
    player_id: &str,
    offer: RenewalOffer,
) -> Result<RenewalOutcome, String> {
    let team = managed_team(game)?.clone();

    let player_index = game
        .players
        .iter()
        .position(|candidate| candidate.id == player_id)
        .ok_or(ERR_PLAYER_NOT_FOUND.to_string())?;

    if game.players[player_index].contract_club_id() != Some(team.id.as_str()) {
        return Err(ERR_PLAYER_NOT_OWNED_BY_CLUB.to_string());
    }

    if offer.contract_years == 0 || offer.contract_years > MAX_CONTRACT_YEARS {
        let current_date = game.clock.today();
        let round = next_renewal_round(&game.players[player_index], None);
        let expected_wage = renewal_ask(&game.players[player_index], &team, current_date);
        return Ok(renewal_outcome(
            RenewalDecision::Rejected,
            None,
            None,
            RenewalSessionStatus::Stalled,
            false,
            false,
            Some(build_renewal_feedback(
                &game.players[player_index],
                current_date,
                RenewalDecision::Rejected,
                RenewalSessionStatus::Stalled,
                round,
                expected_wage,
                false,
            )),
        ));
    }

    let current_date = game.clock.today();
    if let Some(outcome) = settled_renewal_outcome(&game.players[player_index], current_date) {
        return Ok(outcome);
    }
    if let Some(outcome) =
        non_extending_renewal_outcome(&game.players[player_index], &team, current_date, &offer)
    {
        return Ok(outcome);
    }
    let cooled_off = cool_stale_renewal_session(&mut game.players[player_index], current_date);
    let today = current_date.to_iso();
    let round = next_renewal_round(&game.players[player_index], Some(today.as_str()));

    let expected_wage = renewal_ask(&game.players[player_index], &team, current_date);
    let mut outcome =
        evaluate_renewal_offer(&game.players[player_index], &team, current_date, &offer);
    outcome.cooled_off = cooled_off;
    let relationship_blocked = outcome.session_status != RenewalSessionStatus::Blocked
        && should_manual_renewal_fail_on_relationship(
            &game.players[player_index],
            expected_wage,
            offer.weekly_wage,
        );

    if relationship_blocked {
        outcome = renewal_outcome(
            RenewalDecision::Rejected,
            None,
            None,
            RenewalSessionStatus::Stalled,
            false,
            cooled_off,
            Some(build_renewal_feedback(
                &game.players[player_index],
                current_date,
                RenewalDecision::Rejected,
                RenewalSessionStatus::Stalled,
                round,
                expected_wage,
                true,
            )),
        );
    }

    if outcome.decision == RenewalDecision::Accepted {
        let player = game.players[player_index].clone();
        let verdict = wage_policy_verdict(game, &team, &player, offer.weekly_wage);
        if !verdict.permits() {
            return Err(renewal_wage_policy_error_message(&team));
        }

        apply_agreed_renewal(
            &mut game.players[player_index],
            &team,
            offer.weekly_wage,
            offer.contract_years,
            current_date,
            RenewalAgreedBy::Manager { round },
        )?;
        let player = &game.players[player_index];
        return Ok(renewal_outcome(
            RenewalDecision::Accepted,
            None,
            None,
            RenewalSessionStatus::Agreed,
            true,
            cooled_off,
            Some(with_wage_policy_waiver(
                build_renewal_feedback(
                    player,
                    current_date,
                    RenewalDecision::Accepted,
                    RenewalSessionStatus::Agreed,
                    round,
                    expected_wage,
                    false,
                ),
                verdict,
            )),
        ));
    }

    let player = &mut game.players[player_index];
    let state = player
        .morale_core
        .renewal_state
        .get_or_insert_with(ContractRenewalState::default);
    state.last_attempt_date = Some(today);
    state.conversation_round = round;

    match outcome.decision {
        RenewalDecision::Rejected => {
            state.status = outcome.session_status.clone();
            if outcome.session_status == RenewalSessionStatus::Blocked {
                state.manager_blocked_until = renewal_blocked_until(current_date);
                state.last_outcome = Some(RenewalSessionOutcome::BlockedByManager);
            } else {
                state.manager_blocked_until = None;
                state.last_outcome = Some(RenewalSessionOutcome::RejectedByPlayer);
            }
        }
        RenewalDecision::CounterOffer => {
            state.status = RenewalSessionStatus::Open;
            state.manager_blocked_until = None;
            state.last_outcome = Some(RenewalSessionOutcome::Stalled);
        }
        RenewalDecision::Accepted => {}
    }

    if outcome.feedback.is_none() {
        outcome.feedback = Some(build_renewal_feedback(
            player,
            current_date,
            outcome.decision.clone(),
            outcome.session_status.clone(),
            round,
            expected_wage,
            relationship_blocked,
        ));
    }

    Ok(outcome)
}

pub fn delegate_renewals(
    game: &mut Game,
    options: DelegatedRenewalOptions,
) -> Result<DelegatedRenewalReport, String> {
    delegate_renewals_service(game, options)
}

pub(crate) fn renewal_blocked_until(current_date: Day) -> Option<String> {
    current_date
        .checked_add_days(INSULTING_RENEWAL_BLOCK_DAYS)
        .map(Day::to_iso)
}

pub(crate) fn next_renewal_round(player: &Player, today: Option<&str>) -> u8 {
    let Some(state) = player.morale_core.renewal_state.as_ref() else {
        return 1;
    };

    if let Some(today) = today
        && state.last_attempt_date.as_deref() != Some(today)
    {
        return 1;
    }

    state.conversation_round.saturating_add(1).max(1)
}

pub(crate) fn cool_stale_renewal_session(player: &mut Player, current_date: Day) -> bool {
    let Some(state) = player.morale_core.renewal_state.as_mut() else {
        return false;
    };

    if matches!(
        state.status,
        RenewalSessionStatus::Blocked | RenewalSessionStatus::Agreed | RenewalSessionStatus::Idle
    ) {
        return false;
    }

    let Some(last_attempt_date) = state.last_attempt_date.as_deref() else {
        return false;
    };

    let Some(last_attempt) = Day::parse_lenient(last_attempt_date) else {
        return false;
    };

    if current_date.days_since(last_attempt) < RENEWAL_SESSION_STALE_DAYS {
        return false;
    }

    state.status = RenewalSessionStatus::Idle;
    state.last_outcome = None;
    state.conversation_round = 0;
    true
}

/// `feedback`, telling the manager when the board let a deal through over its
/// wage policy because the squad would otherwise be below the floor.
pub(crate) fn with_wage_policy_waiver(
    mut feedback: NegotiationFeedback,
    verdict: WagePolicyVerdict,
) -> NegotiationFeedback {
    if let Some(detail_key) = verdict.waiver_feedback_detail_key() {
        feedback.detail_key = Some(detail_key.to_string());
    }
    feedback
}

pub(crate) fn build_renewal_feedback(
    player: &Player,
    current_date: Day,
    decision: RenewalDecision,
    session_status: RenewalSessionStatus,
    round: u8,
    expected_wage: u32,
    relationship_blocked: bool,
) -> NegotiationFeedback {
    let trust = player.morale_core.manager_trust;
    let remaining_days = remaining_contract_days(player, current_date);
    let urgency_pressure = if remaining_days <= 90 {
        24
    } else if remaining_days <= 180 {
        16
    } else if remaining_days <= 365 {
        8
    } else {
        2
    };
    let morale_pressure = if player.morale <= 40 {
        24
    } else if player.morale <= 60 {
        12
    } else {
        0
    };
    let trust_pressure = if trust <= 25 {
        26
    } else if trust <= 40 {
        12
    } else {
        0
    };
    let value_pressure = if player.market_value >= 2_000_000 {
        12
    } else if player.market_value >= 750_000 {
        6
    } else {
        0
    };
    let tension = (22 + urgency_pressure + morale_pressure + trust_pressure + value_pressure)
        .clamp(10, 92) as u8;
    let patience = (100_i32 - i32::from(round.saturating_sub(1)) * 18 - i32::from(tension) / 3)
        .clamp(18, 92) as u8;

    let (mood, headline_key, detail_key) = if session_status == RenewalSessionStatus::Blocked {
        (
            NegotiationMood::Guarded,
            "playerProfile.renewalFeedbackBlockedHeadline",
            Some("playerProfile.renewalFeedbackBlockedDetail"),
        )
    } else if decision == RenewalDecision::Accepted && round >= 2 {
        (
            NegotiationMood::Positive,
            "playerProfile.renewalFeedbackAcceptedLateHeadline",
            Some("playerProfile.renewalFeedbackAcceptedLateDetail"),
        )
    } else if decision == RenewalDecision::Accepted {
        (
            NegotiationMood::Positive,
            "playerProfile.renewalFeedbackAcceptedHeadline",
            Some("playerProfile.renewalFeedbackAcceptedDetail"),
        )
    } else if relationship_blocked || tension >= 70 {
        (
            NegotiationMood::Tense,
            "playerProfile.renewalFeedbackTenseHeadline",
            Some("playerProfile.renewalFeedbackTenseDetail"),
        )
    } else if expected_wage > player.wage() || round >= 2 {
        (
            NegotiationMood::Firm,
            "playerProfile.renewalFeedbackFirmHeadline",
            Some("playerProfile.renewalFeedbackFirmDetail"),
        )
    } else {
        (
            NegotiationMood::Calm,
            "playerProfile.renewalFeedbackCalmHeadline",
            Some("playerProfile.renewalFeedbackCalmDetail"),
        )
    };

    NegotiationFeedback {
        mood,
        headline_key: headline_key.to_string(),
        detail_key: detail_key.map(str::to_string),
        tension,
        patience,
        round,
        params: HashMap::new(),
    }
}

pub(crate) fn should_manual_renewal_fail_on_relationship(
    player: &Player,
    expected_wage: u32,
    offered_wage: u32,
) -> bool {
    let trust = player.morale_core.manager_trust;
    let relationship_margin = if trust <= 20 {
        2_000
    } else if trust <= 30 {
        1_000
    } else {
        0
    };

    relationship_margin > 0 && offered_wage < expected_wage.saturating_add(relationship_margin)
}

pub(crate) fn has_active_manager_block(player: &Player, current_date: Day) -> bool {
    let Some(state) = player.morale_core.renewal_state.as_ref() else {
        return false;
    };

    if state.status != RenewalSessionStatus::Blocked {
        return false;
    }

    let Some(blocked_until) = state.manager_blocked_until.as_deref() else {
        return true;
    };

    Day::parse_lenient(blocked_until)
        .map(|blocked_until| blocked_until >= current_date)
        .unwrap_or(true)
}

/// Put an agreed renewal into effect: the new wage, the new end date, and the
/// renewal session closed as agreed. The one way a renewal is applied — the
/// player's own negotiation and an AI club renewing its players both come
/// through here. Whether the terms are acceptable (`evaluate_renewal_offer`)
/// and affordable (the wage policy) is the caller's question.
/// Who shook hands on a renewal: the club's manager — the player's, or an AI
/// club's — in the round the talks reached, or the player's assistant on the
/// manager's behalf. The session records each in its own fields, so the
/// assistant's deal does not count as the manager having talked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RenewalAgreedBy {
    Manager { round: u8 },
    Assistant,
}

pub(crate) fn apply_agreed_renewal(
    player: &mut Player,
    club: &Team,
    weekly_wage: u32,
    contract_years: u32,
    current_date: Day,
    agreed_by: RenewalAgreedBy,
) -> Result<(), String> {
    let new_contract_end = contract_end_after(current_date, contract_years)
        .ok_or(ERR_UNABLE_TO_CALCULATE_CONTRACT_END_DATE.to_string())?;
    if !extends_contract(player.contract_end(), new_contract_end) {
        return Err(ERR_RENEWAL_DOES_NOT_EXTEND.to_string());
    }
    let today = current_date.to_iso();

    record_movement(
        player,
        contract_entry(
            PlayerMovementKind::Renewal,
            current_date,
            club,
            contract_record(
                current_date,
                new_contract_end,
                weekly_wage,
                ContractSource::Renewal,
            ),
        ),
    );
    let state = player
        .morale_core
        .renewal_state
        .get_or_insert_with(ContractRenewalState::default);
    state.status = RenewalSessionStatus::Agreed;
    state.manager_blocked_until = None;
    state.exit_intent = None;
    match agreed_by {
        RenewalAgreedBy::Manager { round } => {
            state.last_attempt_date = Some(today);
            state.last_outcome = Some(RenewalSessionOutcome::AcceptedByManager);
            state.conversation_round = round;
        }
        RenewalAgreedBy::Assistant => {
            state.last_assistant_attempt_date = Some(today);
            state.last_outcome = Some(RenewalSessionOutcome::AcceptedByAssistant);
            state.conversation_round = 0;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given a refusal in January, when the block lasts thirty days, then it includes leap day.
    #[test]
    fn a_thirty_day_block_from_january_30_ends_on_leap_day() {
        let start = Day::from_ymd(2024, 1, 30).unwrap();
        assert_eq!(renewal_blocked_until(start).as_deref(), Some("2024-02-29"));
    }

    /// Given a refusal at the calendar limit, when the block is set, then it has no end date.
    #[test]
    fn a_renewal_block_beyond_the_calendar_has_no_end() {
        assert_eq!(renewal_blocked_until(Day::MAX), None);
    }
}
