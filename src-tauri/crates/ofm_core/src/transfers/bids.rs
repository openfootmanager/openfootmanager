//! Permanent transfers: bidding out, answering bids in, and the counter-offer rounds.
//!
//! Both directions share the negotiation machinery — the ceilings, the round counter and the
//! feedback the manager reads — so they sit together rather than being split by who started
//! the conversation.

use super::*;
use domain::player::TransferOffer;

pub(crate) fn incoming_interest_score(current_date: Day, player: &domain::player::Player) -> i32 {
    let mut score = 0;

    if player.transfer_listed {
        score += 30;
    }

    if let Some(days_remaining) = contract_days_remaining(player.contract_end(), current_date) {
        if days_remaining <= 60 {
            score += 40;
        } else if days_remaining <= 180 {
            score += 25;
        } else if days_remaining <= 365 {
            score += 10;
        }
    }

    if player.market_value >= 1_000_000 {
        score += 20;
    } else if player.market_value >= 500_000 {
        score += 10;
    }

    if player.morale <= 45 {
        score += 10;
    }

    score
}
pub(crate) fn suggested_incoming_fee(current_date: Day, player: &domain::player::Player) -> u64 {
    let mut multiplier: f64 = if player.transfer_listed { 0.9 } else { 1.0 };

    if let Some(days_remaining) = contract_days_remaining(player.contract_end(), current_date) {
        if days_remaining <= 60 {
            multiplier -= 0.15;
        } else if days_remaining <= 180 {
            multiplier -= 0.1;
        }
    }

    if player.morale <= 45 {
        multiplier -= 0.05;
    }

    let multiplier = multiplier.clamp(0.7, 1.05);
    ((player.market_value as f64) * multiplier).round() as u64
}
pub(crate) fn find_open_offer_from_club<'a>(
    player: &'a domain::player::Player,
    club_id: &str,
) -> Option<&'a domain::player::TransferOffer> {
    player
        .transfer_offers
        .iter()
        .find(|offer| offer.from_team_id == club_id && offer.status == TransferOfferStatus::Pending)
}
/// The negotiation `club_id` is in over this player: its live offer, or the one the owner refused
/// within [`REBID_COOLDOWN_DAYS`], which the next bid continues rather than starts over. The
/// incoming side's cooldown reads the same closed offers, so there is one rule.
pub(crate) fn latest_negotiation_with_club<'a>(
    player: &'a domain::player::Player,
    club_id: &str,
    today: Day,
) -> Option<&'a domain::player::TransferOffer> {
    if let Some(open) = find_open_offer_from_club(player, club_id) {
        return Some(open);
    }
    player
        .transfer_offers
        .iter()
        .filter(|offer| {
            offer.from_team_id == club_id
                && offer.status == TransferOfferStatus::Rejected
                && closed_within_cooldown(player, offer, today)
        })
        .max_by_key(|offer| {
            offer
                .closed_on
                .clone()
                .unwrap_or_else(|| offer.date.clone())
        })
}

/// What the bid panel shows of the user's negotiation over a player, from the same rule the next
/// bid is judged by ([`latest_negotiation_with_club`], [`talks_are_broken_off`]): the screen presents
/// this and holds no copy of the cooldown.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BidNegotiationStatus {
    /// The offer the next bid continues, or the broken-off talks; none when the next bid starts
    /// over at round one.
    pub offer_id: Option<String>,
    /// Whether the next bid continues that negotiation. False for broken-off talks (the owner
    /// refuses to talk) and when there is no negotiation.
    pub continues_talks: bool,
    /// For broken-off talks: the day the owner will talk again.
    #[serde(default)]
    pub talks_resume_on: Option<String>,
}

pub fn bid_negotiation_status(
    game: &Game,
    player_id: &str,
) -> Result<BidNegotiationStatus, String> {
    let user_team_id = game
        .manager
        .team_id
        .as_deref()
        .ok_or_else(|| "be.error.noTeamAssigned".to_string())?;
    let player = game
        .players
        .iter()
        .find(|player| player.id == player_id)
        .ok_or_else(|| "be.error.playerNotFound".to_string())?;
    let today = game.clock.today();

    let offer = latest_negotiation_with_club(player, user_team_id, today);
    let broken_off = talks_are_broken_off(offer);
    let talks_resume_on = offer.filter(|_| broken_off).and_then(|offer| {
        let closed = offer.closed_on.as_deref().unwrap_or(&offer.date);
        Day::parse_lenient(closed).map(|day| day.add_days(REBID_COOLDOWN_DAYS).to_iso())
    });

    Ok(BidNegotiationStatus {
        offer_id: offer.map(|offer| offer.id.clone()),
        continues_talks: offer.is_some() && !broken_off,
        talks_resume_on,
    })
}

/// Keeps what the other club showed on the offer it was said about.
fn remember_club_mood(offer: &mut TransferOffer, feedback: &NegotiationFeedback) {
    offer.club_mood = Some(ClubMood {
        mood: feedback.mood.clone(),
        tension: feedback.tension,
        patience: feedback.patience,
    });
}

/// What reopening a negotiation shows: what the other club showed after the last exchange, or,
/// where none is recorded, the rule for the offer's round.
pub fn resumed_transfer_feedback(
    game: &Game,
    player_id: &str,
    offer_id: &str,
) -> Result<NegotiationFeedback, String> {
    let player = game
        .players
        .iter()
        .find(|player| player.id == player_id)
        .ok_or_else(|| "be.error.playerNotFound".to_string())?;
    let offer = player
        .transfer_offers
        .iter()
        .find(|offer| offer.id == offer_id)
        .ok_or_else(|| ERR_OFFER_NOT_PENDING.to_string())?;

    let round = offer.negotiation_round.max(1);
    let shown = offer.club_mood.clone().unwrap_or_else(|| {
        let (tension, patience) = transfer_negotiation_metrics(round, false, false);
        let mood = if round >= 3 {
            NegotiationMood::Tense
        } else {
            NegotiationMood::Firm
        };
        ClubMood {
            mood,
            tension,
            patience,
        }
    });
    // A refused negotiation is not one waiting for the next move.
    let (headline_key, detail_key) = if offer.status == TransferOfferStatus::Rejected {
        (
            "transfers.resumeRefusedHeadline",
            "transfers.resumeRefusedDetail",
        )
    } else {
        (
            "transfers.resumeNegotiationHeadline",
            "transfers.resumeNegotiationDetail",
        )
    };

    Ok(build_transfer_feedback(
        headline_key,
        detail_key,
        shown.mood,
        shown.tension,
        shown.patience,
        round,
        &[(
            "fee",
            offer.suggested_counter_fee.unwrap_or(offer.fee).to_string(),
        )],
    ))
}

fn closed_within_cooldown(
    player: &domain::player::Player,
    offer: &domain::player::TransferOffer,
    today: Day,
) -> bool {
    within_rebid_cooldown(offer.closed_on.as_deref(), &offer.date, today)
        && heard_by_current_owner(player, offer.closed_on.as_deref().unwrap_or(&offer.date))
}

/// Whether the owner has walked away from this buyer and the cooldown still holds.
fn talks_are_broken_off(offer: Option<&domain::player::TransferOffer>) -> bool {
    offer.is_some_and(|offer| {
        offer.status == TransferOfferStatus::Rejected
            && offer.negotiation_round >= NEGOTIATION_BREAK_OFF_ROUND
    })
}

pub(crate) fn negotiation_round_from_offer(offer: Option<&domain::player::TransferOffer>) -> u8 {
    offer
        .map(|offer| offer.negotiation_round.max(1).saturating_add(1))
        .unwrap_or(1)
}
pub(crate) fn transfer_negotiation_metrics(
    round: u8,
    stalled: bool,
    respected_signal: bool,
) -> (u8, u8) {
    let mut tension = 34_i16 + (i16::from(round.saturating_sub(1)) * 16);
    let mut patience = 82_i16 - (i16::from(round.saturating_sub(1)) * 18);

    if stalled {
        tension += 12;
        patience -= 12;
    }

    if respected_signal {
        tension -= 8;
        patience += 8;
    }

    (tension.clamp(20, 90) as u8, patience.clamp(18, 86) as u8)
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn upsert_transfer_offer<'a>(
    player: &'a mut domain::player::Player,
    from_team_id: &str,
    fee: u64,
    status: TransferOfferStatus,
    date: &str,
    last_manager_fee: Option<u64>,
    negotiation_round: u8,
    suggested_counter_fee: Option<u64>,
    registration_date: Option<String>,
) -> &'a mut TransferOffer {
    // An outgoing bid can be rejected outright, so this helper has to honour the same rule as
    // `close_transfer_offer`: a closing status keeps the arrival date and records the ending.
    let closing = matches!(
        status,
        TransferOfferStatus::Rejected | TransferOfferStatus::Withdrawn
    );

    let reusable = latest_negotiation_with_club(player, from_team_id, negotiation_day(date))
        .and_then(|existing| {
            player
                .transfer_offers
                .iter()
                .position(|offer| offer.id == existing.id)
        });
    if let Some(index) = reusable {
        let offer = &mut player.transfer_offers[index];
        offer.fee = fee;
        offer.status = status;
        if closing {
            offer.closed_on = Some(date.to_string());
        } else {
            offer.date = date.to_string();
            offer.closed_on = None;
        }
        offer.last_manager_fee = last_manager_fee;
        offer.negotiation_round = negotiation_round;
        offer.suggested_counter_fee = suggested_counter_fee;
        offer.registration_date = registration_date;
        // Said about the offer as it stood; the caller records what is said about this one.
        offer.club_mood = None;
        return offer;
    }

    let index = player.transfer_offers.len();
    player.transfer_offers.push(TransferOffer {
        id: Uuid::new_v4().to_string(),
        from_team_id: from_team_id.to_string(),
        fee,
        wage_offered: 0,
        last_manager_fee,
        negotiation_round,
        suggested_counter_fee,
        status,
        date: date.to_string(),
        registration_date,
        closed_on: closing.then(|| date.to_string()),
        registration_failure_reason: None,
        club_mood: None,
    });
    &mut player.transfer_offers[index]
}
pub(crate) fn create_incoming_user_offer(
    game: &mut Game,
    candidate: &MarketCandidate,
    buyer_id: &str,
    buyer_name: &str,
    today: &str,
) {
    let (player_name, interested_clubs) = {
        let Some(player) = game
            .players
            .iter_mut()
            .find(|player| player.id == candidate.player_id)
        else {
            return;
        };

        player.transfer_offers.push(domain::player::TransferOffer {
            id: Uuid::new_v4().to_string(),
            from_team_id: buyer_id.to_string(),
            fee: candidate.fee,
            wage_offered: 0,
            last_manager_fee: None,
            negotiation_round: 1,
            suggested_counter_fee: None,
            status: TransferOfferStatus::Pending,
            date: today.to_string(),
            registration_date: None,
            closed_on: None,
            registration_failure_reason: None,
            club_mood: None,
        });

        // Distinct clubs currently holding a live bid — the figure the digest
        // reports ("N clubs interested").
        let interested_clubs = player
            .transfer_offers
            .iter()
            .filter(|offer| offer.status == TransferOfferStatus::Pending)
            .map(|offer| offer.from_team_id.clone())
            .collect::<HashSet<String>>()
            .len();

        (player.full_name.clone(), interested_clubs)
    };

    // One updating thread per player rather than a fresh message per club, so
    // repeat interest never floods the inbox.
    let message = crate::messages::transfer_interest_digest_message(
        &candidate.player_id,
        &player_name,
        interested_clubs,
        buyer_name,
        candidate.fee,
        today,
    );
    if let Some(existing) = game
        .messages
        .iter_mut()
        .find(|existing| existing.id == message.id)
    {
        *existing = message;
    } else {
        game.messages.push(message);
    }
}
/// Quotes must preserve this exact ceiling: rounding upward after the cash/reservation
/// cap can promise a fee the buyer cannot honor.
pub(crate) fn buyer_counter_offer_ceiling(
    game: &Game,
    current_date: Day,
    player: &domain::player::Player,
    current_offer_fee: u64,
    buyer_team: &domain::team::Team,
) -> u64 {
    let baseline_fee = suggested_incoming_fee(current_date, player).max(current_offer_fee);
    let ceiling = ((baseline_fee as f64) * 1.2).round() as u64;
    ceiling.min(transfer_fee_ceiling(
        buyer_team,
        committed_transfer_fees(game, &buyer_team.id),
        settled_transfer_spend(game, &buyer_team.id),
    ))
}
pub(crate) fn transfer_outcome(
    decision: TransferNegotiationDecision,
    suggested_fee: Option<u64>,
    is_terminal: bool,
    registration_date: Option<String>,
    feedback: NegotiationFeedback,
) -> TransferNegotiationOutcome {
    TransferNegotiationOutcome {
        decision,
        suggested_fee,
        is_terminal,
        registration_date,
        feedback,
    }
}
pub fn project_transfer_bid_financial_impact(
    game: &Game,
    player_id: &str,
    fee: u64,
) -> Result<TransferBidFinancialProjection, String> {
    let user_team_id = game
        .manager
        .team_id
        .clone()
        .ok_or_else(|| "be.error.noTeamAssigned".to_string())?;

    let player = game
        .players
        .iter()
        .find(|player| player.id == player_id)
        .ok_or_else(|| "be.error.playerNotFound".to_string())?;

    if player.team_id.as_deref() == Some(user_team_id.as_str()) {
        return Err(ERR_CANNOT_BID_ON_OWN_PLAYER.to_string());
    }

    if player_has_pending_registration(player) {
        return Err(ERR_PLAYER_ALREADY_LOANED.to_string());
    }

    let team = game
        .teams
        .iter()
        .find(|team| team.id == user_team_id)
        .ok_or_else(|| "be.error.managedTeamNotFound".to_string())?;

    // What he would ask of the buyer, never the seller's wage: the projected bill would reveal that.
    let asked = crate::contracts::visible_expected_wage(game, player, team);
    let annual_wage_bill_before = calc_wages(game, &team.id);
    let impact_at = |wage| wage_impact(game, team, player, annual_wage_bill_before, wage);
    let impact = impact_at(asked.from);
    let impact_at_top = asked.to.map(impact_at);

    let transfer_budget_before = available_transfer_budget(game, team);
    let transfer_budget_after =
        transfer_budget_before.saturating_sub(i64::try_from(fee).unwrap_or(i64::MAX));
    let finance_after = team.finance - fee as i64;

    // Same rule as make_transfer_bid uses when it decides Accepted vs
    // PendingRegistration: a registration date later than today means the
    // debit is deferred to the next window opening. Fall back to None if the
    // registration date is unresolvable (window closed with no future
    // opens_on) — the projection is purely informational, so it shouldn't
    // fail here.
    let current_date = game.clock.today();
    let pending_registration_date = transfer_registration_date(game)
        .ok()
        .filter(|date| *date != current_date)
        .map(Day::to_iso);

    Ok(TransferBidFinancialProjection {
        transfer_budget_before,
        transfer_budget_after,
        finance_before: team.finance,
        finance_after,
        annual_wage_bill_before,
        annual_wage_bill_after: impact.bill_after,
        annual_wage_budget: team.wage_budget,
        current_weekly_wage_spend: annual_wage_bill_before,
        projected_weekly_wage_spend: impact.bill_after,
        projected_weekly_wage_spend_to: impact_at_top.as_ref().map(|top| top.bill_after),
        weekly_wage_budget: team.wage_budget,
        incoming_player_weekly_wage: i64::from(asked.from),
        incoming_player_weekly_wage_to: asked.to.map(i64::from),
        projected_wage_budget_usage_pct: impact.budget_usage_pct,
        projected_wage_budget_usage_pct_to: impact_at_top.as_ref().map(|top| top.budget_usage_pct),
        exceeds_transfer_budget: transfer_budget_after < 0,
        exceeds_finance: finance_after < 0,
        blocked_by_wage_policy: impact.refused_by_board,
        may_be_blocked_by_wage_policy: !impact.refused_by_board
            && impact_at_top.is_some_and(|top| top.refused_by_board),
        pending_registration_date,
    })
}

/// What paying a bought player one wage would do to the buyer.
struct WageImpact {
    bill_after: i64,
    budget_usage_pct: i64,
    refused_by_board: bool,
}

fn wage_impact(
    game: &Game,
    buyer: &Team,
    player: &Player,
    bill_before: i64,
    wage: u32,
) -> WageImpact {
    let bill_after = bill_before + i64::from(wage);
    let budget_usage_pct = if buyer.wage_budget > 0 {
        ((bill_after as f64 / buyer.wage_budget as f64) * 100.0).round() as i64
    } else {
        0
    };
    WageImpact {
        bill_after,
        budget_usage_pct,
        refused_by_board: !purchase_wage_policy_verdict(game, buyer, player, wage).permits(),
    }
}

/// Submit a transfer bid from user's team for a player.
/// The AI evaluates the bid and can accept, reject, or counter based on club context.
pub fn make_transfer_bid(
    game: &mut Game,
    player_id: &str,
    fee: u64,
) -> Result<TransferNegotiationOutcome, String> {
    expire_stale_transfer_offers(game);
    let context = prepare_outgoing_bid(game, player_id, fee)?;
    if fee >= context.adjusted_threshold {
        agree_outgoing_transfer(game, player_id, fee, context)
    } else if fee >= context.counter_floor && context.round < NEGOTIATION_BREAK_OFF_ROUND {
        record_outgoing_counter(game, player_id, fee, context)
    } else {
        record_outgoing_rejection(game, player_id, fee, context)
    }
}
struct OutgoingBidContext {
    user_team_id: String,
    owner_team_id: String,
    register_immediately: bool,
    registration_date_string: String,
    date: String,
    round: u8,
    tension: u8,
    patience: u8,
    openness_score: i32,
    adjusted_threshold: u64,
    counter_floor: u64,
}
struct OutgoingBidTerms {
    round: u8,
    tension: u8,
    patience: u8,
    adjusted_threshold: u64,
    counter_floor: u64,
}
fn outgoing_bid_terms(
    existing_offer: Option<&domain::player::TransferOffer>,
    fee: u64,
    threshold: u64,
) -> OutgoingBidTerms {
    let previous_fee = existing_offer.map(|offer| offer.fee);
    let previous_counter_fee = existing_offer.and_then(|offer| offer.suggested_counter_fee);
    let round = negotiation_round_from_offer(existing_offer);
    let respected_signal = previous_counter_fee
        .map(|counter| fee >= counter.saturating_mul(95) / 100)
        .unwrap_or(false);
    let stalled = previous_fee
        .map(|previous| fee <= previous.saturating_add(50_000))
        .unwrap_or(false);
    let concession = if respected_signal {
        ((threshold as f64) * 0.04).round() as u64
    } else if round >= 3 && !stalled {
        ((threshold as f64) * 0.02).round() as u64
    } else {
        0
    };
    let adjusted_threshold = threshold.saturating_sub(concession);
    let counter_floor_ratio = if round >= 2 && stalled {
        0.94
    } else if round >= 3 {
        0.92
    } else {
        0.88
    };
    let counter_floor = ((adjusted_threshold as f64) * counter_floor_ratio).round() as u64;
    let (tension, patience) = transfer_negotiation_metrics(round, stalled, respected_signal);
    OutgoingBidTerms {
        round,
        tension,
        patience,
        adjusted_threshold,
        counter_floor,
    }
}
fn prepare_outgoing_bid(
    game: &Game,
    player_id: &str,
    fee: u64,
) -> Result<OutgoingBidContext, String> {
    let current_date = game.clock.today();
    let registration_date = transfer_registration_date(game)?;
    let register_immediately = registration_date == current_date;
    let registration_date_string = registration_date.to_iso();

    let user_team_id = game
        .manager
        .team_id
        .clone()
        .ok_or("be.error.noTeamAssigned")?;

    let player = game
        .players
        .iter()
        .find(|p| p.id == player_id)
        .ok_or("be.error.playerNotFound")?;

    if player.team_id.as_deref() == Some(&user_team_id) {
        return Err(ERR_CANNOT_BID_ON_OWN_PLAYER.into());
    }

    if player_has_active_or_pending_loan(player) {
        return Err(ERR_PLAYER_ALREADY_LOANED.into());
    }

    if has_pending_transfer_registration(player) {
        return Err(ERR_OFFER_NOT_PENDING.into());
    }

    let owner_team_id = player.team_id.clone().ok_or(ERR_PLAYER_HAS_NO_TEAM)?;

    let my_team = game
        .teams
        .iter()
        .find(|t| t.id == user_team_id)
        .ok_or("be.error.managedTeamNotFound")?;

    fee_block(
        my_team,
        fee,
        committed_transfer_fees(game, &my_team.id),
        settled_transfer_spend(game, &my_team.id),
    )
    .map_err(|block| block.error_key().to_string())?;

    let owner_team = game
        .teams
        .iter()
        .find(|t| t.id == owner_team_id)
        .ok_or("be.error.teamNotFound")?;

    let buyer_team = my_team;

    let threshold = minimum_acceptable_fee(current_date, player, owner_team, buyer_team);
    let date = game.clock.today().to_iso();
    let existing_offer = latest_negotiation_with_club(player, &user_team_id, current_date);
    if talks_are_broken_off(existing_offer) {
        return Err(ERR_TALKS_BROKEN_OFF.into());
    }
    let OutgoingBidTerms {
        round,
        tension,
        patience,
        adjusted_threshold,
        counter_floor,
    } = outgoing_bid_terms(existing_offer, fee, threshold);
    let openness_score = player_move_openness_score(current_date, player, owner_team, buyer_team);

    Ok(OutgoingBidContext {
        user_team_id,
        owner_team_id,
        register_immediately,
        registration_date_string,
        date,
        round,
        tension,
        patience,
        openness_score,
        adjusted_threshold,
        counter_floor,
    })
}
fn agree_outgoing_transfer(
    game: &mut Game,
    player_id: &str,
    fee: u64,
    context: OutgoingBidContext,
) -> Result<TransferNegotiationOutcome, String> {
    let OutgoingBidContext {
        user_team_id,
        owner_team_id,
        register_immediately,
        registration_date_string,
        date,
        round,
        tension,
        patience,
        ..
    } = context;

    // Before the offer is marked agreed: refusing after would leave it agreed
    // with the player still at his club.
    crate::squad_floor::ensure_departure_keeps_floor(game, player_id)?;
    ensure_buyer_can_pay_standard_wage(game, player_id, &user_team_id)?;
    if register_immediately {
        ensure_transfer_cash_postable(game, &user_team_id, &owner_team_id, fee)?;
    }
    let status = if register_immediately {
        TransferOfferStatus::Accepted
    } else {
        TransferOfferStatus::PendingRegistration
    };
    let registration_date = (!register_immediately).then_some(registration_date_string.clone());
    let agreed_wage = purchase_agreement_wage(game, player_id, &user_team_id);
    let offer_id = if let Some(p) = game.players.iter_mut().find(|p| p.id == player_id) {
        let offer = upsert_transfer_offer(
            p,
            &user_team_id,
            fee,
            status,
            &date,
            Some(fee),
            round,
            None,
            registration_date,
        );
        stamp_offer_wage(offer, agreed_wage);
        offer.id.clone()
    } else {
        return Err("be.error.playerNotFound".into());
    };

    if register_immediately {
        execute_transfer(
            game,
            player_id,
            &user_team_id,
            &owner_team_id,
            fee,
            agreed_wage,
        )?;
        close_open_offers_after_sale(game, player_id, &user_team_id, fee, Some(&offer_id))?;
    } else {
        reserve_player_for_pending_transfer(game, player_id, &offer_id)?;
    }
    notify_transfer_agreement(game, player_id, &offer_id, &owner_team_id);

    Ok(transfer_outcome(
        TransferNegotiationDecision::Accepted,
        None,
        true,
        (!register_immediately).then_some(registration_date_string.clone()),
        build_transfer_feedback(
            if register_immediately {
                "transfers.transferFeedbackAcceptedHeadline"
            } else {
                "transfers.transferFeedbackScheduledHeadline"
            },
            if register_immediately {
                "transfers.transferFeedbackAcceptedDetail"
            } else {
                "transfers.transferFeedbackScheduledDetail"
            },
            NegotiationMood::Positive,
            tension.saturating_sub(8),
            patience.saturating_add(6).min(90),
            round,
            &[("fee", fee.to_string()), ("date", registration_date_string)],
        ),
    ))
}
fn record_outgoing_counter(
    game: &mut Game,
    player_id: &str,
    fee: u64,
    context: OutgoingBidContext,
) -> Result<TransferNegotiationOutcome, String> {
    let OutgoingBidContext {
        user_team_id,
        date,
        round,
        tension,
        patience,
        openness_score,
        adjusted_threshold,
        ..
    } = context;

    let suggested_fee = round_transfer_fee(adjusted_threshold);
    let player = game
        .players
        .iter_mut()
        .find(|p| p.id == player_id)
        .ok_or("be.error.playerNotFound")?;
    let offer = upsert_transfer_offer(
        player,
        &user_team_id,
        fee,
        TransferOfferStatus::Pending,
        &date,
        Some(fee),
        round,
        Some(suggested_fee),
        None,
    );

    let outcome = transfer_outcome(
        TransferNegotiationDecision::CounterOffer,
        Some(suggested_fee),
        false,
        None,
        build_transfer_feedback(
            "transfers.transferFeedbackCounterHeadline",
            "transfers.transferFeedbackCounterDetail",
            if openness_score >= 45 {
                NegotiationMood::Firm
            } else {
                NegotiationMood::Tense
            },
            if openness_score >= 45 {
                tension.saturating_sub(6)
            } else {
                tension.saturating_add(6).min(90)
            },
            if openness_score >= 45 {
                patience.saturating_add(4).min(90)
            } else {
                patience.saturating_sub(4)
            },
            round,
            &[("fee", suggested_fee.to_string())],
        ),
    );
    remember_club_mood(offer, &outcome.feedback);
    Ok(outcome)
}
fn record_outgoing_rejection(
    game: &mut Game,
    player_id: &str,
    fee: u64,
    context: OutgoingBidContext,
) -> Result<TransferNegotiationOutcome, String> {
    let OutgoingBidContext {
        user_team_id,
        date,
        round,
        tension,
        patience,
        adjusted_threshold,
        ..
    } = context;
    let broke_off = round >= NEGOTIATION_BREAK_OFF_ROUND;

    let player = game
        .players
        .iter_mut()
        .find(|p| p.id == player_id)
        .ok_or("be.error.playerNotFound")?;
    let offer = upsert_transfer_offer(
        player,
        &user_team_id,
        fee,
        TransferOfferStatus::Rejected,
        &date,
        Some(fee),
        round,
        None,
        None,
    );

    let outcome = transfer_outcome(
        TransferNegotiationDecision::Rejected,
        None,
        true,
        None,
        build_transfer_feedback(
            if broke_off {
                "transfers.transferFeedbackBrokeOffHeadline"
            } else {
                "transfers.transferFeedbackRejectedHeadline"
            },
            if broke_off {
                "transfers.transferFeedbackBrokeOffDetail"
            } else {
                "transfers.transferFeedbackRejectedDetail"
            },
            NegotiationMood::Guarded,
            tension.saturating_add(10).min(92),
            patience.saturating_sub(14),
            round,
            &[("fee", round_transfer_fee(adjusted_threshold).to_string())],
        ),
    );
    remember_club_mood(offer, &outcome.feedback);
    Ok(outcome)
}
/// Respond to an incoming transfer offer on one of user's players.
pub fn respond_to_offer(
    game: &mut Game,
    player_id: &str,
    offer_id: &str,
    accept: bool,
) -> Result<(), String> {
    expire_stale_transfer_offers(game);
    let IncomingTransferResponse {
        user_team_id,
        from_team_id,
        fee,
        current_date,
        register_immediately,
        registration_date_string,
        openness_score,
    } = prepare_incoming_response(game, player_id, offer_id, accept)?;
    let agreed_wage = accept.then(|| purchase_agreement_wage(game, player_id, &from_team_id));
    // Update offer status
    if let Some(p) = game.players.iter_mut().find(|p| p.id == player_id)
        && let Some(o) = p.transfer_offers.iter_mut().find(|o| o.id == offer_id)
    {
        if let Some(wage) = agreed_wage {
            stamp_offer_wage(o, wage);
            o.status = if register_immediately {
                TransferOfferStatus::Accepted
            } else {
                TransferOfferStatus::PendingRegistration
            };
        } else {
            close_transfer_offer(o, TransferOfferStatus::Rejected, &current_date.to_iso());
        }
        o.registration_date = if accept && !register_immediately {
            Some(registration_date_string.clone())
        } else {
            None
        };
    }

    if accept {
        if register_immediately {
            execute_transfer(
                game,
                player_id,
                &from_team_id,
                &user_team_id,
                fee,
                agreed_wage.unwrap_or(0),
            )?;
            close_open_offers_after_sale(game, player_id, &from_team_id, fee, Some(offer_id))?;
        } else {
            reserve_player_for_pending_transfer(game, player_id, offer_id)?;
        }
        notify_transfer_agreement(game, player_id, offer_id, &user_team_id);
    } else if let Some(player) = game
        .players
        .iter_mut()
        .find(|player| player.id == player_id)
    {
        apply_blocked_move_consequences(player, openness_score);
    }

    Ok(())
}
struct IncomingTransferResponse {
    user_team_id: String,
    from_team_id: String,
    fee: u64,
    current_date: Day,
    register_immediately: bool,
    registration_date_string: String,
    openness_score: i32,
}
fn prepare_incoming_response(
    game: &Game,
    player_id: &str,
    offer_id: &str,
    accept: bool,
) -> Result<IncomingTransferResponse, String> {
    let user_team_id = game
        .manager
        .team_id
        .clone()
        .ok_or("be.error.noTeamAssigned")?;

    let player = game
        .players
        .iter()
        .find(|p| p.id == player_id && p.team_id.as_deref() == Some(&user_team_id))
        .ok_or(ERR_PLAYER_NOT_OWNED_BY_USER)?;

    if accept && player_has_active_or_pending_loan(player) {
        return Err(ERR_PLAYER_ALREADY_LOANED.into());
    }

    if accept && has_pending_transfer_registration(player) {
        return Err(ERR_OFFER_NOT_PENDING.into());
    }

    let offer = player
        .transfer_offers
        .iter()
        .find(|o| o.id == offer_id && o.status == TransferOfferStatus::Pending)
        .ok_or(ERR_OFFER_NOT_PENDING)?;

    let from_team_id = offer.from_team_id.clone();
    let fee = offer.fee;
    let current_date = game.clock.today();
    let registration_date = if accept {
        transfer_registration_date(game)?
    } else {
        current_date
    };
    let register_immediately = registration_date == current_date;
    let registration_date_string = registration_date.to_iso();
    let owner_team = game
        .teams
        .iter()
        .find(|team| team.id == user_team_id)
        .ok_or("be.error.managedTeamNotFound")?;
    let buyer_team = game
        .teams
        .iter()
        .find(|team| team.id == from_team_id)
        .ok_or("be.error.teamNotFound")?;
    let openness_score = player_move_openness_score(current_date, player, owner_team, buyer_team);

    if accept {
        // Before the offer is marked agreed: refusing after would leave it agreed
        // with the player still at his club.
        crate::squad_floor::ensure_departure_keeps_floor(game, player_id)?;
        ensure_buyer_can_pay_standard_wage(game, player_id, &from_team_id)?;
    }
    if accept {
        fee_block(
            buyer_team,
            fee,
            committed_transfer_fees(game, &buyer_team.id),
            settled_transfer_spend(game, &buyer_team.id),
        )
        .map_err(|block| {
            if register_immediately
                && block != super::affordability::FeeBlock::TransferBudgetCommitted
            {
                "be.error.transfers.buyerCannotAffordFee".to_string()
            } else {
                block.error_key().to_string()
            }
        })?;
    }
    if accept && register_immediately {
        ensure_transfer_cash_postable(game, &from_team_id, &user_team_id, fee)?;
    }

    Ok(IncomingTransferResponse {
        user_team_id,
        from_team_id,
        fee,
        current_date,
        register_immediately,
        registration_date_string,
        openness_score,
    })
}
pub fn counter_offer(
    game: &mut Game,
    player_id: &str,
    offer_id: &str,
    requested_fee: u64,
) -> Result<TransferNegotiationOutcome, String> {
    expire_stale_transfer_offers(game);
    let context = prepare_incoming_counter(game, player_id, offer_id, requested_fee)?;
    let agreed_wage = context
        .accepted
        .then(|| purchase_agreement_wage(game, player_id, &context.buyer_team_id));
    let offer = game
        .players
        .iter_mut()
        .find(|player| player.id == player_id)
        .and_then(|player| {
            player
                .transfer_offers
                .iter_mut()
                .find(|offer| offer.id == offer_id)
        })
        .ok_or(ERR_OFFER_NOT_PENDING)?;
    offer.last_manager_fee = Some(requested_fee);
    offer.negotiation_round = context.round;
    offer.registration_date = None;
    if let Some(wage) = agreed_wage {
        stamp_offer_wage(offer, wage);
        offer.fee = requested_fee;
        offer.suggested_counter_fee = None;
        offer.status = if context.register_immediately {
            TransferOfferStatus::Accepted
        } else {
            offer.registration_date = Some(context.registration_date_string.clone());
            TransferOfferStatus::PendingRegistration
        };
        complete_incoming_counter(game, player_id, offer_id, requested_fee, context)
    } else if requested_fee <= context.counter_window {
        Ok(continue_incoming_counter(offer, context))
    } else {
        close_transfer_offer(offer, TransferOfferStatus::Rejected, &context.date);
        let outcome = incoming_counter_rejection(context);
        remember_club_mood(offer, &outcome.feedback);
        Ok(outcome)
    }
}
struct IncomingCounterContext {
    user_team_id: String,
    buyer_team_id: String,
    register_immediately: bool,
    registration_date_string: String,
    round: u8,
    tension: u8,
    patience: u8,
    counter_ceiling: u64,
    accepted: bool,
    counter_window: u64,
    date: String,
}
fn prepare_incoming_counter(
    game: &Game,
    player_id: &str,
    offer_id: &str,
    requested_fee: u64,
) -> Result<IncomingCounterContext, String> {
    let user_team_id = game
        .manager
        .team_id
        .clone()
        .ok_or("be.error.noTeamAssigned")?;

    let player = game
        .players
        .iter()
        .find(|p| p.id == player_id && p.team_id.as_deref() == Some(&user_team_id))
        .ok_or(ERR_PLAYER_NOT_OWNED_BY_USER)?;

    if player_has_active_or_pending_loan(player) {
        return Err(ERR_PLAYER_ALREADY_LOANED.into());
    }

    if has_pending_transfer_registration(player) {
        return Err(ERR_OFFER_NOT_PENDING.into());
    }

    let offer = player
        .transfer_offers
        .iter()
        .find(|offer| offer.id == offer_id && offer.status == TransferOfferStatus::Pending)
        .ok_or(ERR_OFFER_NOT_PENDING)?;

    if requested_fee <= offer.fee {
        return Err(ERR_COUNTER_OFFER_MUST_EXCEED_CURRENT.into());
    }

    let buyer_team = game
        .teams
        .iter()
        .find(|team| team.id == offer.from_team_id)
        .ok_or("be.error.teamNotFound")?;

    let buyer_team_id = buyer_team.id.clone();
    let current_date = game.clock.today();
    let registration_date = transfer_registration_date(game)?;
    let register_immediately = registration_date == current_date;
    let registration_date_string = registration_date.to_iso();
    let round = offer.negotiation_round.max(1).saturating_add(1);
    let respected_signal = offer
        .suggested_counter_fee
        .map(|suggested| requested_fee <= suggested.saturating_add(50_000))
        .unwrap_or(false);
    let stalled = requested_fee > offer.fee.saturating_add(175_000);
    let (tension, patience) = transfer_negotiation_metrics(round, stalled, respected_signal);
    let counter_ceiling =
        buyer_counter_offer_ceiling(game, current_date, player, offer.fee, buyer_team);
    let budget_cap = transfer_fee_ceiling(
        buyer_team,
        committed_transfer_fees(game, &buyer_team.id),
        settled_transfer_spend(game, &buyer_team.id),
    );
    let goodwill_margin = if respected_signal { 50_000 } else { 0 };
    let accepted = requested_fee
        <= counter_ceiling
            .saturating_add(goodwill_margin)
            .min(budget_cap);
    let counter_window =
        ((counter_ceiling as f64) * if round >= 3 && stalled { 1.03 } else { 1.08 }).round() as u64;
    let date = game.clock.today().to_iso();

    if accepted {
        // Before the offer is marked agreed: refusing after would leave it agreed
        // with the player still at his club.
        crate::squad_floor::ensure_departure_keeps_floor(game, player_id)?;
        ensure_buyer_can_pay_standard_wage(game, player_id, &buyer_team_id)?;
    }
    if accepted && register_immediately {
        ensure_transfer_cash_postable(game, &buyer_team_id, &user_team_id, requested_fee)?;
    }

    Ok(IncomingCounterContext {
        user_team_id,
        buyer_team_id,
        register_immediately,
        registration_date_string,
        round,
        tension,
        patience,
        counter_ceiling,
        accepted,
        counter_window,
        date,
    })
}
fn complete_incoming_counter(
    game: &mut Game,
    player_id: &str,
    offer_id: &str,
    requested_fee: u64,
    context: IncomingCounterContext,
) -> Result<TransferNegotiationOutcome, String> {
    let IncomingCounterContext {
        user_team_id,
        buyer_team_id,
        register_immediately,
        registration_date_string,
        round,
        tension,
        patience,
        ..
    } = context;

    if register_immediately {
        execute_transfer(
            game,
            player_id,
            &buyer_team_id,
            &user_team_id,
            requested_fee,
            wage_on_offer(game, player_id, offer_id),
        )?;
        close_open_offers_after_sale(
            game,
            player_id,
            &buyer_team_id,
            requested_fee,
            Some(offer_id),
        )?;
    } else {
        reserve_player_for_pending_transfer(game, player_id, offer_id)?;
    }
    notify_transfer_agreement(game, player_id, offer_id, &user_team_id);
    Ok(transfer_outcome(
        TransferNegotiationDecision::Accepted,
        None,
        true,
        (!register_immediately).then_some(registration_date_string.clone()),
        build_transfer_feedback(
            if register_immediately {
                "transfers.transferFeedbackAcceptedHeadline"
            } else {
                "transfers.transferFeedbackScheduledHeadline"
            },
            if register_immediately {
                "transfers.transferFeedbackAcceptedDetail"
            } else {
                "transfers.transferFeedbackScheduledDetail"
            },
            NegotiationMood::Positive,
            tension.saturating_sub(8),
            patience.saturating_add(8).min(92),
            round,
            &[
                ("fee", requested_fee.to_string()),
                ("date", registration_date_string),
            ],
        ),
    ))
}
fn continue_incoming_counter(
    offer: &mut TransferOffer,
    context: IncomingCounterContext,
) -> TransferNegotiationOutcome {
    let IncomingCounterContext {
        round,
        tension,
        patience,
        counter_ceiling,
        date,
        ..
    } = context;

    let suggested_fee = counter_ceiling;
    offer.fee = suggested_fee;
    offer.status = TransferOfferStatus::Pending;
    // Talks are live again, so any earlier closure stamp no longer applies.
    offer.closed_on = None;
    offer.suggested_counter_fee = Some(suggested_fee);
    offer.date = date;

    let outcome = transfer_outcome(
        TransferNegotiationDecision::CounterOffer,
        Some(suggested_fee),
        false,
        None,
        build_transfer_feedback(
            "transfers.transferFeedbackCounterHeadline",
            "transfers.transferFeedbackCounterDetail",
            NegotiationMood::Firm,
            tension,
            patience,
            round,
            &[("fee", suggested_fee.to_string())],
        ),
    );
    remember_club_mood(offer, &outcome.feedback);
    outcome
}
fn incoming_counter_rejection(context: IncomingCounterContext) -> TransferNegotiationOutcome {
    let IncomingCounterContext {
        tension,
        patience,
        round,
        counter_ceiling,
        ..
    } = context;
    transfer_outcome(
        TransferNegotiationDecision::Rejected,
        None,
        true,
        None,
        build_transfer_feedback(
            "transfers.transferFeedbackRejectedHeadline",
            "transfers.transferFeedbackRejectedDetail",
            NegotiationMood::Tense,
            tension.saturating_add(10).min(92),
            patience.saturating_sub(12),
            round,
            &[("fee", counter_ceiling.to_string())],
        ),
    )
}
#[cfg(test)]
mod acceptance_tests {
    use super::super::tests::{acceptance_game, assert_acceptance_notice, incoming_transfer};
    use super::*;

    /// Given a report of 74 and a forward now rated 76, when his buyer previews a bid,
    /// then the reported request fits the budget but the board refuses his actual terms.
    #[test]
    fn the_bid_preview_uses_the_report_but_the_buyers_terms_use_his_own_rating() {
        use crate::test_support::{squad_of_fifteen, uniform_attributes};

        let mut game = acceptance_game("team2", false);
        game.players.extend(squad_of_fifteen("team1"));
        game.teams[0].wage_budget = 16_000;
        game.players[0].stage_wage(7_777);
        game.players[0].ovr = 76;
        game.players[0].attributes = uniform_attributes(76);
        game.scouted_players.push(crate::game::ScoutedPlayer {
            player_id: "player-award".into(),
            scouted_on: "2026-01-01".into(),
            attributes: uniform_attributes(74),
            potential: None,
            scout_name: None,
        });

        let preview =
            project_transfer_bid_financial_impact(&game, "player-award", 600_000).unwrap();

        assert_eq!(preview.incoming_player_weekly_wage, 17_000);
        assert_eq!(preview.incoming_player_weekly_wage_to, None);
        assert_eq!(preview.projected_weekly_wage_spend, 17_000);
        assert_eq!(preview.annual_wage_bill_after, 17_000);
        assert_eq!(preview.projected_wage_budget_usage_pct, 106);
        assert!(!preview.blocked_by_wage_policy);
        assert!(!preview.may_be_blocked_by_wage_policy);
        let (buyer, wage, _) = buyers_standard_terms(&game, &game.players[0], "team1", 0).unwrap();
        assert_eq!(wage, 18_000);
        assert_eq!(
            ensure_buyer_can_pay_standard_wage(&game, "player-award", "team1"),
            Err(renewal_wage_policy_error_message(&buyer))
        );
    }

    /// Given a date too late for a new end date, when the buyer previews a bid,
    /// then changing only the seller's private wage cannot change any of the figures.
    #[test]
    fn an_unrepresentable_contract_end_never_exposes_the_sellers_wage() {
        let mut game = acceptance_game("team2", false);
        game.clock.current_date = Day::MAX.noon().into();
        let preview = |game: &Game| {
            project_transfer_bid_financial_impact(game, "player-award", 600_000).unwrap()
        };
        assert!(buyers_standard_terms(&game, &game.players[0], "team1", 0).is_err());

        let before = preview(&game);
        game.players[0].stage_wage(73_451);
        let after = preview(&game);

        assert_eq!(before, after);
        assert!(after.incoming_player_weekly_wage > 0);
        assert_ne!(after.incoming_player_weekly_wage, 73_451);
    }

    fn bid(deferred: bool) {
        let mut game = acceptance_game("team2", deferred);
        let outcome = make_transfer_bid(&mut game, "player-award", 2_000_001).unwrap();
        assert_eq!(outcome.decision, TransferNegotiationDecision::Accepted);
        let message = assert_acceptance_notice(
            &game,
            if deferred {
                "be.msg.transferAgreed.body"
            } else {
                "be.msg.transferComplete.body"
            },
            if deferred { "2026-07-02" } else { "" },
        );
        assert_eq!(message.i18n_params["fee"], "2000001");
        assert_eq!(
            game.players[0].team_id.as_deref(),
            Some(if deferred { "team2" } else { "team1" })
        );
    }
    /// Given an open window, when a bid is accepted, then the buyer receives one completed-transfer notice.
    #[test]
    fn an_immediate_bid_notifies_the_buyer() {
        bid(false);
    }
    /// Given a closed window, when a bid is accepted, then the buyer receives the registration date.
    #[test]
    fn a_deferred_bid_notifies_the_buyer_of_registration() {
        bid(true);
    }

    /// Given the user owns the player, with a bid from another club open besides the one the user
    ///      accepts, When the user sells him, Then the other bid is withdrawn and no "talks ended
    ///      by a purchase" letter is sent: the user is the seller, and the withdrawn bid was not
    ///      the user's (#1256).
    #[test]
    fn the_user_selling_a_player_gets_no_talks_closed_letter() {
        let mut game = acceptance_game("team1", false);
        let accepted = incoming_transfer(&mut game);
        game.players[0].transfer_offers.push(
            serde_json::from_value(serde_json::json!({
                "id": "rival-bid", "from_team_id": "team3", "fee": 500_000,
                "wage_offered": 0, "status": "Pending", "date": "2026-01-10"
            }))
            .unwrap(),
        );

        respond_to_offer(&mut game, "player-award", &accepted, true).unwrap();

        assert_eq!(game.players[0].team_id.as_deref(), Some("team2"));
        let rival = game.players[0]
            .transfer_offers
            .iter()
            .find(|offer| offer.id == "rival-bid")
            .unwrap();
        assert_eq!(rival.status, TransferOfferStatus::Withdrawn);
        assert!(!game.messages.iter().any(|message| {
            message.subject_key.as_deref() == Some("be.msg.talksClosedBySale.subject")
        }));
    }

    /// Given the user has an open loan request for team2's player, When the user then buys him
    ///      outright, Then the request is withdrawn and no "talks ended by a purchase" letter is
    ///      sent: it was the user's own purchase that ended them (#1256).
    #[test]
    fn the_users_own_purchase_ends_their_loan_request_without_a_letter() {
        let mut game = acceptance_game("team2", false);
        game.players[0].loan_offers.push(
            serde_json::from_value(serde_json::json!({
                "id": "own-loan-request", "from_team_id": "team1", "parent_team_id": "team2",
                "start_date": "2026-01-12", "end_date": "2026-06-30",
                "wage_contribution_pct": 50, "status": "Pending", "date": "2026-01-10"
            }))
            .unwrap(),
        );

        let outcome = make_transfer_bid(&mut game, "player-award", 2_000_001).unwrap();

        assert_eq!(outcome.decision, TransferNegotiationDecision::Accepted);
        assert_eq!(game.players[0].team_id.as_deref(), Some("team1"));
        assert_eq!(
            game.players[0].loan_offers[0].status,
            domain::player::LoanOfferStatus::Withdrawn
        );
        assert!(!game.messages.iter().any(|message| {
            message.subject_key.as_deref() == Some("be.msg.talksClosedBySale.subject")
        }));
    }

    fn incoming(deferred: bool, counter: bool) {
        let mut game = acceptance_game("team1", deferred);
        let id = incoming_transfer(&mut game);
        if counter {
            assert_eq!(
                counter_offer(&mut game, "player-award", &id, 650_001)
                    .unwrap()
                    .decision,
                TransferNegotiationDecision::Accepted
            );
        } else {
            respond_to_offer(&mut game, "player-award", &id, true).unwrap();
        }
        let message = assert_acceptance_notice(
            &game,
            if deferred {
                "be.msg.transferAgreed.body"
            } else {
                "be.msg.transferComplete.bodySold"
            },
            if deferred { "2026-07-02" } else { "" },
        );
        assert_eq!(
            message.i18n_params["fee"],
            if counter { "650001" } else { "600000" }
        );
        assert_eq!(message.i18n_params["buyer"], "Beta FC");
    }
    /// Given an incoming bid in an open window, when accepted, then the seller is told the player left.
    #[test]
    fn accepting_an_immediate_sale_notifies_the_seller() {
        incoming(false, false);
    }
    /// Given an incoming bid in a closed window, when accepted, then the seller receives the registration date.
    #[test]
    fn accepting_a_deferred_sale_notifies_the_seller() {
        incoming(true, false);
    }
    /// Given an incoming bid, when an immediate counter is accepted, then the seller receives the final fee.
    #[test]
    fn an_accepted_immediate_counter_notifies_the_seller() {
        incoming(false, true);
    }
    /// Given a closed window, when a counter is accepted, then the seller receives the final fee and date.
    #[test]
    fn an_accepted_deferred_counter_notifies_the_seller() {
        incoming(true, true);
    }

    /// Given a closed window, when the buyer accepts the seller's counter,
    /// then that offer keeps the wage the buyer would pay today.
    #[test]
    fn a_deferred_counter_keeps_the_buyers_wage() {
        let mut game = acceptance_game("team1", true);
        let id = incoming_transfer(&mut game);
        let expected =
            crate::contracts::expected_wage(&game.players[0], &game.teams[1], game.clock.today());
        assert!(expected > 0);

        counter_offer(&mut game, "player-award", &id, 650_001).unwrap();

        let offer = game.players[0]
            .transfer_offers
            .iter()
            .find(|offer| offer.id == id)
            .unwrap();
        assert_eq!(offer.status, TransferOfferStatus::PendingRegistration);
        assert_eq!(offer.wage_offered, expected);
    }

    /// The user's accepting an AI bid of 600,000 while the window is open, after the bidder's
    /// money has dropped: `cash` and `budget` are what team2 holds now. The state before, the
    /// call's result, and the state after.
    fn accept_after_the_buyer_can_no_longer_pay(
        cash: i64,
        budget: i64,
    ) -> (Game, Result<(), String>, Game) {
        let mut game = acceptance_game("team1", false);
        let id = incoming_transfer(&mut game);
        let buyer = game
            .teams
            .iter_mut()
            .find(|team| team.id == "team2")
            .unwrap();
        buyer.finance = cash;
        buyer.transfer_budget = budget;
        let before = game.clone();
        let result = respond_to_offer(&mut game, "player-award", &id, true);
        (before, result, game)
    }

    fn assert_nothing_moved(before: &Game, after: &Game) {
        let team = |game: &Game, id: &str| {
            let team = game.teams.iter().find(|team| team.id == id).unwrap();
            (team.finance, team.transfer_budget)
        };
        assert_eq!(after.players[0].team_id.as_deref(), Some("team1"));
        assert_eq!(
            after.players[0].transfer_offers[0].status,
            TransferOfferStatus::Pending
        );
        assert_eq!(team(after, "team1"), team(before, "team1"));
        assert_eq!(team(after, "team2"), team(before, "team2"));
        assert!(after.messages.is_empty());
    }

    /// Given an AI club's bid on the user's player in an open window, and the club's cash since
    /// fallen below the fee; when the user accepts; then the acceptance is refused and nothing
    /// moves (#1203: the buyer was debited into negative cash, and the user paid in money that
    /// did not exist).
    #[test]
    fn accepting_a_bid_the_buyer_has_no_cash_for_is_refused() {
        let (before, result, after) = accept_after_the_buyer_can_no_longer_pay(500_000, 5_000_000);

        assert_eq!(
            result,
            Err("be.error.transfers.buyerCannotAffordFee".to_string())
        );
        assert_nothing_moved(&before, &after);
    }

    /// Given the same bid, the club's cash ample but its transfer budget since spent below the
    /// fee; when the user accepts; then the acceptance is refused and nothing moves.
    #[test]
    fn accepting_a_bid_the_buyer_has_no_budget_for_is_refused() {
        let (before, result, after) = accept_after_the_buyer_can_no_longer_pay(5_000_000, 500_000);

        assert_eq!(
            result,
            Err("be.error.transfers.buyerCannotAffordFee".to_string())
        );
        assert_nothing_moved(&before, &after);
    }

    /// Given an incoming bid, when declined, then no agreement notice is sent.
    #[test]
    fn a_declined_transfer_sends_no_agreement_notice() {
        let mut game = acceptance_game("team1", false);
        let id = incoming_transfer(&mut game);
        respond_to_offer(&mut game, "player-award", &id, false).unwrap();
        assert!(game.messages.is_empty());
    }
    /// Given an unaffordable bid, when submitted, then no agreement notice is sent.
    #[test]
    fn a_failed_transfer_sends_no_agreement_notice() {
        let mut game = acceptance_game("team2", false);
        assert!(make_transfer_bid(&mut game, "player-award", 6_000_000).is_err());
        assert!(game.messages.is_empty());
    }
    /// Given a counter within the negotiation window, when talks continue, then no agreement notice is sent.
    #[test]
    fn a_transfer_counter_that_keeps_talking_sends_no_agreement_notice() {
        let mut game = acceptance_game("team1", false);
        let id = incoming_transfer(&mut game);
        assert_eq!(
            counter_offer(&mut game, "player-award", &id, 750_000)
                .unwrap()
                .decision,
            TransferNegotiationDecision::CounterOffer
        );
        assert!(game.messages.is_empty());
    }

    /// Given an offer above the buyer's ceiling, when rejected, then no agreement notice is sent.
    #[test]
    fn a_rejected_transfer_counter_sends_no_agreement_notice() {
        let mut game = acceptance_game("team1", false);
        let id = incoming_transfer(&mut game);
        assert_eq!(
            counter_offer(&mut game, "player-award", &id, 4_000_000)
                .unwrap()
                .decision,
            TransferNegotiationDecision::Rejected
        );
        assert!(game.messages.is_empty());
    }
}

#[cfg(test)]
mod resumed_talks_tests {
    use super::super::tests::{acceptance_game, incoming_transfer};
    use super::*;

    const PLAYER: &str = "player-award";

    fn shown(feedback: &NegotiationFeedback) -> (NegotiationMood, u8, u8, u8) {
        (
            feedback.mood.clone(),
            feedback.tension,
            feedback.patience,
            feedback.round,
        )
    }

    /// The fee the selling club would accept for the user's approach.
    fn asking_fee(game: &Game) -> u64 {
        let user = game.manager.team_id.clone().unwrap();
        let player = &game.players[0];
        let team = |id: &str| game.teams.iter().find(|team| team.id == id).unwrap();
        minimum_acceptable_fee(
            game.clock.today(),
            player,
            team(player.team_id.as_deref().unwrap()),
            team(&user),
        )
    }

    /// Bids `percent` of the asking fee and reopens the talks that leaves behind.
    fn bid_then_reopen(percent: u64) -> (TransferNegotiationOutcome, NegotiationFeedback) {
        let mut game = acceptance_game("team2", false);
        let fee = asking_fee(&game) * percent / 100;
        let outcome = make_transfer_bid(&mut game, PLAYER, fee).unwrap();
        let offer_id = game.players[0].transfer_offers[0].id.clone();
        let reopened = resumed_transfer_feedback(&game, PLAYER, &offer_id).unwrap();
        (outcome, reopened)
    }

    /// Given a bid the club answered with a counter, When the talks are reopened, Then they show
    /// the mood, tension and patience the answer showed.
    #[test]
    fn reopening_a_countered_bid_shows_what_the_answer_showed() {
        let (outcome, reopened) = bid_then_reopen(95);

        assert_eq!(outcome.decision, TransferNegotiationDecision::CounterOffer);
        assert_eq!(shown(&reopened), shown(&outcome.feedback));
        assert_eq!(reopened.headline_key, "transfers.resumeNegotiationHeadline");
    }

    /// Given a bid the club refused, When the talks are reopened, Then they show what the refusal
    /// showed, and say the club said no.
    #[test]
    fn reopening_a_refused_bid_shows_the_refusal() {
        let (outcome, reopened) = bid_then_reopen(40);

        assert_eq!(outcome.decision, TransferNegotiationDecision::Rejected);
        assert_eq!(shown(&reopened), shown(&outcome.feedback));
        assert_eq!(reopened.headline_key, "transfers.resumeRefusedHeadline");
    }

    /// Given another club's bid that the user countered and the club kept talking about, When the
    /// talks are reopened, Then they show what the answer showed.
    #[test]
    fn reopening_a_countered_incoming_bid_shows_what_the_answer_showed() {
        let mut game = acceptance_game("team1", false);
        let offer_id = incoming_transfer(&mut game);
        // Far enough into the talks that the rule for the round (tense) is not what a kept-open
        // counter says (firm): only the recorded answer can match.
        game.players[0].transfer_offers[0].negotiation_round = 2;
        let buyer = game.teams.iter().find(|team| team.id == "team2").unwrap();
        let ceiling = buyer_counter_offer_ceiling(
            &game,
            game.clock.today(),
            &game.players[0],
            600_000,
            buyer,
        );

        let outcome = counter_offer(&mut game, PLAYER, &offer_id, ceiling * 105 / 100).unwrap();
        let reopened = resumed_transfer_feedback(&game, PLAYER, &offer_id).unwrap();

        assert_eq!(outcome.decision, TransferNegotiationDecision::CounterOffer);
        assert_eq!(shown(&reopened), shown(&outcome.feedback));
    }

    /// Given a fresh incoming bid, when the buyer rejects an excessive counter in round two,
    /// then reopening shows the buyer's refusal, including its tension and patience.
    #[test]
    fn reopening_a_rejected_incoming_counter_shows_the_buyers_refusal() {
        let mut game = acceptance_game("team1", false);
        let offer_id = incoming_transfer(&mut game);

        let outcome = counter_offer(&mut game, PLAYER, &offer_id, 4_000_000).unwrap();
        let reopened = resumed_transfer_feedback(&game, PLAYER, &offer_id).unwrap();

        assert_eq!(outcome.decision, TransferNegotiationDecision::Rejected);
        assert_eq!(outcome.feedback.round, 2);
        assert_eq!(outcome.feedback.mood, NegotiationMood::Tense);
        assert_eq!(shown(&reopened), shown(&outcome.feedback));
        assert_eq!(reopened.headline_key, "transfers.resumeRefusedHeadline");
    }

    /// Given an offer with no answer recorded on it, as a fresh approach or an older save has,
    /// When the talks are opened, Then the rule for its round speaks.
    #[test]
    fn an_offer_with_no_recorded_answer_is_read_from_its_round() {
        let mut game = acceptance_game("team1", false);
        game.players[0].transfer_offers.push(
            serde_json::from_value(serde_json::json!({
                "id": "old-bid", "from_team_id": "team2", "fee": 500_000, "wage_offered": 0,
                "negotiation_round": 3, "status": "Pending", "date": "2026-01-10"
            }))
            .unwrap(),
        );

        let opened = resumed_transfer_feedback(&game, PLAYER, "old-bid").unwrap();

        let (tension, patience) = transfer_negotiation_metrics(3, false, false);
        assert_eq!(
            shown(&opened),
            (NegotiationMood::Tense, tension, patience, 3)
        );
        assert_eq!(opened.params["fee"], "500000");
    }
}
