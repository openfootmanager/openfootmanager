//! Loans: opening talks, answering them, and everything that happens while one runs.
//!
//! A loan is a longer-lived thing than a transfer — it has a middle as well as a start and
//! an end, so the development reports, the return, and the buy option live here alongside
//! the negotiation itself.

use super::*;

mod incoming;
pub use incoming::{counter_loan_offer, respond_to_loan_offer};

pub(crate) fn loan_wage_share(player: &domain::player::Player, wage_contribution_pct: u8) -> i64 {
    (i64::from(player.wage()) * i64::from(wage_contribution_pct)) / 100
}
pub(crate) fn validate_loan_borrower_affordability(
    game: &Game,
    borrower_team_id: &str,
    player: &domain::player::Player,
    wage_contribution_pct: u8,
) -> Result<(), String> {
    let borrower_team = game
        .teams
        .iter()
        .find(|team| team.id == borrower_team_id)
        .ok_or("be.error.teamNotFound")?;
    let current_wage_bill = calc_wages(game, borrower_team_id);
    if !can_pay_loan_share(
        game,
        borrower_team,
        current_wage_bill,
        player,
        wage_contribution_pct,
    ) {
        return Err(loan_borrower_wage_policy_error_message(borrower_team));
    }

    Ok(())
}
/// Populate a small, deterministic opening loan market for AI clubs.
///
/// This is intended for one-time career setup/save migration, not daily market
/// maintenance. Existing listings are preserved and count toward each club's
/// target.
pub fn seed_opening_ai_loan_market(game: &mut Game) -> usize {
    let user_team_id = game.manager.team_id.as_deref();
    let current_date = game.clock.today();
    let ai_teams: Vec<(String, HashSet<String>)> = game
        .teams
        .iter()
        .filter(|team| Some(team.id.as_str()) != user_team_id)
        .map(|team| {
            (
                team.id.clone(),
                team.starting_xi_ids.iter().cloned().collect(),
            )
        })
        .collect();
    let mut seeded = 0;

    for (team_id, starting_xi_ids) in ai_teams {
        let existing_listings = game
            .players
            .iter()
            .filter(|player| {
                player.team_id.as_deref() == Some(team_id.as_str())
                    && player.loan_listed
                    && !player_has_pending_registration(player)
            })
            .count();
        let listings_needed = OPENING_LOAN_LISTINGS_PER_AI_TEAM.saturating_sub(existing_listings);

        if listings_needed == 0 {
            continue;
        }

        let mut candidates: Vec<usize> = game
            .players
            .iter()
            .enumerate()
            .filter(|(_, player)| {
                player.team_id.as_deref() == Some(team_id.as_str())
                    && !player.transfer_listed
                    && !player.loan_listed
                    && !player_has_pending_registration(player)
                    && !starting_xi_ids.contains(&player.id)
                    && player.contract_end().is_some_and(|contract_end| {
                        Day::parse_lenient(contract_end).is_some_and(|date| {
                            date >= current_date.add_days(MIN_OPENING_LOAN_CONTRACT_RUNWAY_DAYS)
                        })
                    })
            })
            .map(|(index, _)| index)
            .collect();

        candidates.sort_by(|left, right| {
            let left = &game.players[*left];
            let right = &game.players[*right];

            right
                .date_of_birth
                .cmp(&left.date_of_birth)
                .then_with(|| left.ovr.cmp(&right.ovr))
                .then_with(|| left.id.cmp(&right.id))
        });

        for player_index in candidates.into_iter().take(listings_needed) {
            game.players[player_index].loan_listed = true;
            seeded += 1;
        }
    }

    seeded
}

const PROSPECT_MAX_AGE: i32 = 20;
const RATED_PROSPECT_MAX_AGE: i32 = 21;
const RATED_PROSPECT_MIN_OVR: u8 = 65;
const DEVELOPING_MAX_AGE: i32 = 22;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoanOutlook {
    Prospect,
    Developing,
    Established,
}

/// Clubs judge the player on the day of talks, even if registration is months away.
/// The middle band earns only the smaller concession on the borrower's wage share.
pub fn loan_outlook(on: Day, date_of_birth: &str, rating: u8) -> LoanOutlook {
    let age = domain::age::age_on_or_unknown(on, date_of_birth);
    let max_age = if rating >= RATED_PROSPECT_MIN_OVR {
        RATED_PROSPECT_MAX_AGE
    } else {
        PROSPECT_MAX_AGE
    };
    if (0..=max_age).contains(&age) {
        LoanOutlook::Prospect
    } else if (0..=DEVELOPING_MAX_AGE).contains(&age) {
        LoanOutlook::Developing
    } else {
        LoanOutlook::Established
    }
}

pub(crate) fn incoming_loan_interest_score(player: &Player, outlook: LoanOutlook) -> i32 {
    let mut score = 45;

    if player.ovr >= 65 {
        score += 10;
    }

    if outlook == LoanOutlook::Prospect {
        score += 10;
    }

    if player.stats.appearances <= 5 {
        score += 10;
    }

    if player.morale <= 55 {
        score += 5;
    }

    score
}
pub(crate) fn suggested_loan_wage_contribution_pct(
    score: i32,
    player: &domain::player::Player,
) -> u8 {
    if score >= 70 || player.wage() <= 150_000 {
        100
    } else if score >= 60 {
        75
    } else {
        50
    }
}
fn suggested_loan_buy_option_fee(player: &Player, outlook: LoanOutlook) -> Option<u64> {
    if player.market_value == 0 {
        return None;
    }

    if outlook == LoanOutlook::Prospect && player.stats.appearances <= 3 {
        return None;
    }

    let multiplier = if player.loan_listed { 1.1 } else { 1.25 };
    Some(round_transfer_fee(
        ((player.market_value as f64) * multiplier).round() as u64,
    ))
}
fn default_loan_end_date(current_date: Day, player: &Player) -> Option<Day> {
    let minimum_end_date = current_date.add_days(MIN_LOAN_DAYS);
    let default_end_date = current_date.add_days(180);
    let end_date = match player.contract_end() {
        Some(contract_end) => {
            let latest_loan_end_date = Day::parse_lenient(contract_end)?;
            if latest_loan_end_date < minimum_end_date {
                return None;
            }
            std::cmp::min(default_end_date, latest_loan_end_date)
        }
        None => default_end_date,
    };

    Some(end_date)
}
/// The loan negotiation `club_id` is in over this player: its live offer, or the one the owner
/// refused within [`REBID_COOLDOWN_DAYS`], which the next approach continues. The same rule as
/// `latest_negotiation_with_club` for permanent bids, and the same cooldown.
pub(crate) fn latest_loan_negotiation_with_club<'a>(
    player: &'a domain::player::Player,
    club_id: &str,
    today: Day,
) -> Option<&'a domain::player::LoanOffer> {
    player
        .loan_offers
        .iter()
        .find(|offer| offer.from_team_id == club_id && offer.status == LoanOfferStatus::Pending)
        .or_else(|| {
            player
                .loan_offers
                .iter()
                .filter(|offer| {
                    offer.from_team_id == club_id
                        && offer.status == LoanOfferStatus::Rejected
                        && within_rebid_cooldown(offer.closed_on.as_deref(), &offer.date, today)
                        && loan_made_to_current_owner(player, offer)
                })
                .max_by_key(|offer| {
                    offer
                        .closed_on
                        .clone()
                        .unwrap_or_else(|| offer.date.clone())
                })
        })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn upsert_loan_offer(
    player: &mut domain::player::Player,
    from_team_id: &str,
    parent_team_id: &str,
    start_date: &str,
    end_date: &str,
    wage_contribution_pct: u8,
    buy_option_fee: Option<u64>,
    status: LoanOfferStatus,
    date: &str,
) -> String {
    // As in `upsert_transfer_offer`: an outgoing loan approach can be turned down outright, and a
    // closing status must keep the arrival date and record the ending.
    let closing = matches!(
        status,
        LoanOfferStatus::Rejected | LoanOfferStatus::Withdrawn
    );

    let reusable = latest_loan_negotiation_with_club(player, from_team_id, negotiation_day(date))
        .map(|offer| offer.id.clone());
    if let Some(offer) = player
        .loan_offers
        .iter_mut()
        .find(|offer| reusable.as_deref() == Some(offer.id.as_str()))
    {
        offer.parent_team_id = parent_team_id.to_string();
        offer.start_date = start_date.to_string();
        offer.end_date = end_date.to_string();
        offer.wage_contribution_pct = wage_contribution_pct;
        offer.buy_option_fee = buy_option_fee;
        offer.last_manager_wage_contribution_pct = None;
        offer.last_manager_end_date = None;
        offer.last_manager_buy_option_fee = None;
        offer.negotiation_round = 1;
        offer.suggested_wage_contribution_pct = None;
        offer.suggested_end_date = None;
        offer.suggested_buy_option_fee = None;
        offer.status = status;
        if closing {
            offer.closed_on = Some(date.to_string());
        } else {
            offer.date = date.to_string();
            offer.closed_on = None;
        }
        return offer.id.clone();
    }

    let offer_id = Uuid::new_v4().to_string();
    player.loan_offers.push(domain::player::LoanOffer {
        id: offer_id.clone(),
        from_team_id: from_team_id.to_string(),
        parent_team_id: parent_team_id.to_string(),
        start_date: start_date.to_string(),
        end_date: end_date.to_string(),
        wage_contribution_pct,
        buy_option_fee,
        last_manager_wage_contribution_pct: None,
        last_manager_end_date: None,
        last_manager_buy_option_fee: None,
        negotiation_round: 1,
        suggested_wage_contribution_pct: None,
        suggested_end_date: None,
        suggested_buy_option_fee: None,
        status,
        date: date.to_string(),
        closed_on: closing.then(|| date.to_string()),
    });
    offer_id
}
fn can_pay_loan_share(game: &Game, borrower: &Team, bill: i64, player: &Player, share: u8) -> bool {
    let projected = bill.saturating_add(loan_wage_share(player, share));
    WageLimit::of(game, borrower).allows(bill, projected)
}

fn loan_candidate(
    game: &Game,
    borrower: &Team,
    bill: i64,
    player: &Player,
    current_date: Day,
) -> Option<LoanMarketCandidate> {
    if !player.loan_listed || player_has_pending_registration(player) {
        return None;
    }
    default_loan_end_date(current_date, player)?;
    let outlook = loan_outlook(current_date, &player.date_of_birth, player.ovr);
    let score = incoming_loan_interest_score(player, outlook);
    let share = suggested_loan_wage_contribution_pct(score, player);
    if crate::contract_wage_policy::is_a_computer_club_in_debt(game, borrower)
        && !can_pay_loan_share(game, borrower, bill, player, share)
    {
        return None;
    }
    Some(LoanMarketCandidate {
        player_id: player.id.clone(),
        wage_contribution_pct: share,
        buy_option_fee: suggested_loan_buy_option_fee(player, outlook),
        score,
    })
}

pub(crate) fn create_incoming_user_loan_offer_if_any(
    game: &mut Game,
    user_team_id: &str,
    borrower: &Team,
    bill: i64,
    today: &str,
    current_date: Day,
    budget: IncomingOfferBudget<'_>,
) -> Option<String> {
    let buyer_id = borrower.id.as_str();
    let candidate = game
        .players
        .iter()
        .filter(|player| player.team_id.as_deref() == Some(user_team_id))
        .filter(|player| {
            budget.accepts(
                &player.id,
                buyer_id,
                MAX_NEW_INCOMING_OFFERS_PER_USER_PLAYER_PER_DAY,
            )
        })
        .filter_map(|player| loan_candidate(game, borrower, bill, player, current_date))
        .max_by(|left, right| {
            left.score
                .cmp(&right.score)
                .then_with(|| right.player_id.cmp(&left.player_id))
        });

    let candidate = candidate?;
    let candidate_player_id = candidate.player_id.clone();

    let player = game
        .players
        .iter_mut()
        .find(|player| player.id == candidate_player_id)?;
    let loan_end_date = default_loan_end_date(current_date, player)?.to_iso();

    let offer_id = upsert_loan_offer(
        player,
        buyer_id,
        user_team_id,
        today,
        &loan_end_date,
        candidate.wage_contribution_pct,
        candidate.buy_option_fee,
        LoanOfferStatus::Pending,
        today,
    );
    let player_name = player.full_name.clone();

    let message = crate::messages::incoming_loan_offer_message(
        &offer_id,
        &candidate_player_id,
        &player_name,
        &borrower.name,
        candidate.wage_contribution_pct,
        candidate.buy_option_fee,
        &loan_end_date,
        today,
    );
    game.messages.push(message);
    Some(candidate_player_id)
}
pub(crate) fn parse_valid_loan_end_date(current_date: Day, end_date: &str) -> Result<Day, String> {
    let end_date =
        Day::parse_lenient(end_date).ok_or_else(|| ERR_INVALID_LOAN_END_DATE.to_string())?;
    let loan_days = end_date.days_since(current_date);

    if !(MIN_LOAN_DAYS..=MAX_LOAN_DAYS).contains(&loan_days) {
        return Err(ERR_INVALID_LOAN_END_DATE.to_string());
    }

    Ok(end_date)
}
/// The last day a loan of `player` may end: his contract's own last day, or none when he has no
/// contract to outlast. An error when that day cannot be read.
pub(crate) fn latest_loan_end(player: &Player) -> Result<Option<Day>, String> {
    player
        .contract_end()
        .map(|end| Day::parse_lenient(end).ok_or_else(|| ERR_INVALID_LOAN_END_DATE.to_string()))
        .transpose()
}
pub(crate) fn validate_loan_end_before_contract(
    player: &Player,
    loan_end_date: Day,
) -> Result<(), String> {
    match latest_loan_end(player)? {
        Some(latest) if loan_end_date > latest => Err(ERR_INVALID_LOAN_END_DATE.to_string()),
        _ => Ok(()),
    }
}
fn minimum_loan_wage_contribution_pct(
    player: &Player,
    owner_team: &Team,
    outlook: LoanOutlook,
) -> u8 {
    if owner_team.starting_xi_ids.iter().any(|id| id == &player.id) {
        return 90;
    }

    if player.stats.appearances <= 5 || outlook == LoanOutlook::Prospect {
        50
    } else if player.ovr >= 72 {
        75
    } else {
        60
    }
}
fn minimum_loan_buy_option_fee(player: &Player, owner_team: &Team, outlook: LoanOutlook) -> u64 {
    let mut multiplier: f64 = if player.loan_listed { 1.0 } else { 1.2 };

    match infer_player_importance(player, owner_team) {
        PlayerImportance::Key => multiplier += 0.25,
        PlayerImportance::Regular => multiplier += 0.1,
        PlayerImportance::Fringe => multiplier -= 0.05,
    }

    if outlook == LoanOutlook::Prospect {
        multiplier += 0.2;
    }

    if player.stats.appearances <= 3 {
        multiplier -= 0.05;
    }

    round_transfer_fee(((player.market_value as f64) * multiplier.clamp(0.85, 1.65)).round() as u64)
}

fn owner_accepts_loan(
    player: &Player,
    owner_team: &Team,
    on: Day,
    wage_contribution_pct: u8,
    buy_option_fee: Option<u64>,
) -> bool {
    let outlook = loan_outlook(on, &player.date_of_birth, player.ovr);
    let minimum = minimum_loan_wage_contribution_pct(player, owner_team, outlook);
    match buy_option_fee {
        Some(fee) => {
            fee >= minimum_loan_buy_option_fee(player, owner_team, outlook)
                && wage_contribution_pct >= minimum.saturating_sub(10)
        }
        None => wage_contribution_pct >= minimum,
    }
}

fn loan_borrower_wage_ceiling(
    player: &Player,
    borrower_team: &Team,
    offer: &domain::player::LoanOffer,
    outlook: LoanOutlook,
) -> u8 {
    let mut ceiling = i16::from(offer.wage_contribution_pct);

    if outlook == LoanOutlook::Prospect {
        ceiling += 30;
    } else if player.ovr >= 72 {
        ceiling += 24;
    } else if outlook == LoanOutlook::Developing {
        ceiling += 20;
    } else {
        ceiling += 14;
    }

    if borrower_team.finance >= 5_000_000 {
        ceiling += 8;
    }

    if player.wage() <= 750_000 {
        ceiling += 6;
    }

    ceiling.clamp(i16::from(offer.wage_contribution_pct), 100) as u8
}
fn loan_borrower_buy_option_ceiling(player: &Player, outlook: LoanOutlook) -> u64 {
    let multiplier = if outlook == LoanOutlook::Prospect {
        1.4
    } else if player.ovr >= 72 {
        1.25
    } else {
        1.15
    };

    round_transfer_fee(((player.market_value as f64) * multiplier).round() as u64)
}
pub(crate) fn loan_offer_outcome(
    decision: LoanOfferDecision,
    offer_id: String,
    suggested_wage_contribution_pct: Option<u8>,
    suggested_end_date: Option<String>,
    suggested_buy_option_fee: Option<u64>,
    is_terminal: bool,
) -> LoanOfferOutcome {
    LoanOfferOutcome {
        decision,
        offer_id,
        suggested_wage_contribution_pct,
        suggested_end_date,
        suggested_buy_option_fee,
        is_terminal,
    }
}

struct LoanTerms {
    start_date: String,
    end_date: String,
    wage_contribution_pct: u8,
    buy_option_fee: Option<u64>,
}

struct LoanAgreement {
    parent_team_id: String,
    borrower_team_id: String,
    register_immediately: bool,
    terms: LoanTerms,
}

fn register_agreement(
    game: &mut Game,
    player_id: &str,
    offer_id: &str,
    agreement: &LoanAgreement,
) -> Result<(), String> {
    if agreement.register_immediately {
        execute_loan(
            game,
            player_id,
            &agreement.parent_team_id,
            &agreement.borrower_team_id,
            &agreement.terms.start_date,
            &agreement.terms.end_date,
            agreement.terms.wage_contribution_pct,
            agreement.terms.buy_option_fee,
        )?;
    } else {
        reserve_player_for_pending_loan(game, player_id, offer_id)?;
    }
    notify_loan_agreement(game, player_id, offer_id);
    Ok(())
}

fn agreed_status(register_immediately: bool) -> LoanOfferStatus {
    if register_immediately {
        LoanOfferStatus::Accepted
    } else {
        LoanOfferStatus::PendingRegistration
    }
}

fn loan_bid_round(
    player: &Player,
    user_team_id: &str,
    current_date: Day,
    end_date: Day,
) -> Result<u8, String> {
    if player.team_id.as_deref() == Some(user_team_id) {
        return Err(ERR_CANNOT_BID_ON_OWN_PLAYER.into());
    }

    ensure_no_move_in_hand(player)?;

    if !player.loan_listed {
        return Err(ERR_PLAYER_NOT_LOAN_LISTED.into());
    }

    validate_loan_end_before_contract(player, end_date)?;

    // An owner who has refused this club four times has stopped taking its calls.
    let earlier = latest_loan_negotiation_with_club(player, user_team_id, current_date);
    if earlier.is_some_and(|offer| {
        offer.status == LoanOfferStatus::Rejected
            && offer.negotiation_round >= NEGOTIATION_BREAK_OFF_ROUND
    }) {
        return Err(ERR_TALKS_BROKEN_OFF.into());
    }
    let round = earlier
        .map(|offer| offer.negotiation_round.max(1).saturating_add(1))
        .unwrap_or(1);

    Ok(round)
}

fn record_loan_bid(
    player: &mut Player,
    agreement: &LoanAgreement,
    accepted: bool,
    round: u8,
    today: &str,
) -> String {
    let status = if accepted {
        agreed_status(agreement.register_immediately)
    } else {
        LoanOfferStatus::Rejected
    };
    let offer_id = upsert_loan_offer(
        player,
        &agreement.borrower_team_id,
        &agreement.parent_team_id,
        &agreement.terms.start_date,
        &agreement.terms.end_date,
        agreement.terms.wage_contribution_pct,
        agreement.terms.buy_option_fee,
        status,
        today,
    );
    // Upserting resets a reused row to round one.
    if let Some(offer) = player
        .loan_offers
        .iter_mut()
        .find(|offer| offer.id == offer_id)
    {
        offer.negotiation_round = round;
    }
    offer_id
}

/// Submit a loan offer from the user's team for a loan-listed player.
pub fn make_loan_offer(
    game: &mut Game,
    player_id: &str,
    end_date: &str,
    wage_contribution_pct: u8,
    buy_option_fee: Option<u64>,
) -> Result<LoanOfferOutcome, String> {
    expire_stale_loan_offers(game);

    if wage_contribution_pct > 100 {
        return Err(ERR_INVALID_LOAN_WAGE_CONTRIBUTION.into());
    }

    if buy_option_fee == Some(0) {
        return Err(ERR_INVALID_LOAN_BUY_OPTION.into());
    }

    let current_date = game.clock.today();
    let registration_date = loan_registration_date(game)?;
    let register_immediately = registration_date == current_date;
    let end_date = parse_valid_loan_end_date(registration_date, end_date)?;
    let today = game.clock.today().to_iso();
    let start_date_string = registration_date.to_iso();
    let end_date_string = end_date.to_iso();

    let user_team_id = game
        .manager
        .team_id
        .clone()
        .ok_or("be.error.noTeamAssigned")?;

    let player = game
        .players
        .iter()
        .find(|player| player.id == player_id)
        .ok_or("be.error.playerNotFound")?;

    let round = loan_bid_round(player, &user_team_id, current_date, end_date)?;
    let owner_team_id = player.team_id.clone().ok_or(ERR_PLAYER_HAS_NO_TEAM)?;
    let owner_team = game
        .teams
        .iter()
        .find(|team| team.id == owner_team_id)
        .ok_or("be.error.teamNotFound")?;
    let accepted = owner_accepts_loan(
        player,
        owner_team,
        current_date,
        wage_contribution_pct,
        buy_option_fee,
    );

    if accepted {
        validate_loan_borrower_affordability(game, &user_team_id, player, wage_contribution_pct)?;
        // Before the offer is marked agreed, like every other refusal here.
        crate::squad_floor::ensure_departure_keeps_floor(game, player_id)?;
    }

    let agreement = LoanAgreement {
        parent_team_id: owner_team_id,
        borrower_team_id: user_team_id,
        register_immediately,
        terms: LoanTerms {
            start_date: start_date_string,
            end_date: end_date_string,
            wage_contribution_pct,
            buy_option_fee,
        },
    };
    let player = game
        .players
        .iter_mut()
        .find(|player| player.id == player_id)
        .ok_or("be.error.playerNotFound")?;
    let offer_id = record_loan_bid(player, &agreement, accepted, round, &today);
    if accepted {
        register_agreement(game, player_id, &offer_id, &agreement)?;
    }

    let decision = if accepted {
        LoanOfferDecision::Accepted
    } else {
        LoanOfferDecision::Rejected
    };
    Ok(loan_offer_outcome(
        decision, offer_id, None, None, None, true,
    ))
}

pub(crate) fn complete_loan_buy_option_transfer(
    game: &mut Game,
    player_id: &str,
    buying_team_id: &str,
    parent_team_id: &str,
    fee: u64,
    notify_user: bool,
) -> Result<(), String> {
    let terms = prepare_loan_purchase(game, player_id, buying_team_id, parent_team_id, fee)?;
    apply_loan_purchase(game, &terms)?;
    announce_loan_purchase(game, &terms, notify_user);
    Ok(())
}
struct LoanPurchaseTerms {
    player_id: String,
    buying_team_id: String,
    parent_team_id: String,
    fee: u64,
    player_snapshot: Player,
    loan: ActiveLoan,
    fee_i64: i64,
    from_team_name: String,
    to_team_name: String,
    today: String,
    date: Day,
    buying_club: Team,
    new_wage: u32,
    new_contract_end: Day,
}
fn prepare_loan_purchase(
    game: &Game,
    player_id: &str,
    buying_team_id: &str,
    parent_team_id: &str,
    fee: u64,
) -> Result<LoanPurchaseTerms, String> {
    if fee == 0 {
        return Err(ERR_INVALID_LOAN_BUY_OPTION.into());
    }

    let player_snapshot = game
        .players
        .iter()
        .find(|player| player.id == player_id)
        .cloned()
        .ok_or("be.error.playerNotFound")?;

    let loan = player_snapshot
        .active_loan
        .clone()
        .ok_or(ERR_LOAN_BUY_OPTION_NOT_AVAILABLE)?;

    if player_snapshot.team_id.as_deref() != Some(buying_team_id)
        || loan.loan_team_id != buying_team_id
        || loan.parent_team_id != parent_team_id
        || loan.buy_option_fee != Some(fee)
    {
        return Err(ERR_LOAN_BUY_OPTION_NOT_AVAILABLE.into());
    }

    let buying_team = game
        .teams
        .iter()
        .find(|team| team.id == buying_team_id)
        .ok_or("be.error.teamNotFound")?;
    let fee_i64 = i64::try_from(fee).map_err(|_| ERR_INSUFFICIENT_FUNDS.to_string())?;
    fee_block(
        buying_team,
        fee,
        committed_transfer_fees(game, buying_team_id),
        settled_transfer_spend(game, buying_team_id),
    )
    .map_err(|block| block.error_key().to_string())?;

    if !game.teams.iter().any(|team| team.id == parent_team_id) {
        return Err("be.error.teamNotFound".into());
    }

    let from_team_name = game
        .teams
        .iter()
        .find(|team| team.id == parent_team_id)
        .map(|team| team.name.clone())
        .unwrap_or_else(|| parent_team_id.to_string());
    let to_team_name = game
        .teams
        .iter()
        .find(|team| team.id == buying_team_id)
        .map(|team| team.name.clone())
        .unwrap_or_else(|| buying_team_id.to_string());
    let today = game.clock.today().to_iso();
    let date = game.clock.today();
    // The buyer's terms, and the board's say on them, settled before any money moves.
    // The option names a fee and nothing else.
    let (buying_club, new_wage, new_contract_end) =
        buyers_contract_terms(game, &player_snapshot, buying_team_id, 0)?;
    Ok(LoanPurchaseTerms {
        player_id: player_id.to_string(),
        buying_team_id: buying_team_id.to_string(),
        parent_team_id: parent_team_id.to_string(),
        fee,
        player_snapshot,
        loan,
        fee_i64,
        from_team_name,
        to_team_name,
        today,
        date,
        buying_club,
        new_wage,
        new_contract_end,
    })
}
fn apply_loan_purchase(game: &mut Game, terms: &LoanPurchaseTerms) -> Result<(), String> {
    crate::finances::post_all(
        game,
        &[
            crate::finances::PostRequest::new(
                terms.buying_team_id.as_str(),
                -terms.fee_i64,
                crate::finances::CashKind::TransferFeeOut,
                terms.date,
            ),
            crate::finances::PostRequest::new(
                terms.parent_team_id.as_str(),
                terms.fee_i64,
                crate::finances::CashKind::TransferFeeIn,
                terms.date,
            ),
        ],
    )?;

    // The season limit stays put: spent is the journal's TransferFeeOut/In, so
    // sale proceeds raise available room via negative net spend. The buying club
    // keeps the player; every other club drops him from roles and the XI.
    for team in &mut game.teams {
        if team.id != terms.buying_team_id.as_str() {
            team.remove_player_references(terms.player_id.as_str());
        }
    }

    if let Some(player) = game
        .players
        .iter_mut()
        .find(|player| player.id == terms.player_id.as_str())
    {
        player.team_id = Some(terms.buying_team_id.as_str().to_string());
        player.transfer_listed = false;
        player.loan_listed = false;
        player.active_loan = None;
        // Buying the player is a new contract on the buyer's terms from today. While on
        // loan the contract stayed the parent club's, so this is the moment it changes.
        record_movement(
            player,
            PlayerMovementEntry {
                from_team_id: Some(terms.parent_team_id.as_str().to_string()),
                from_team_name: Some(terms.from_team_name.clone()),
                fee: Some(terms.fee),
                loan_end_date: Some(terms.loan.end_date.clone()),
                ..contract_entry(
                    PlayerMovementKind::LoanToBuy,
                    terms.date,
                    &terms.buying_club,
                    contract_record(
                        terms.date,
                        terms.new_contract_end,
                        terms.new_wage,
                        ContractSource::Transfer,
                    ),
                )
            },
        );
    }

    Ok(())
}
fn announce_loan_purchase(game: &mut Game, terms: &LoanPurchaseTerms, notify_user: bool) {
    if should_generate_major_transfer_news(&terms.player_snapshot, terms.fee) {
        let article_id = format!(
            "transfer_news_{}_{}_{}_{}",
            terms.player_id.as_str(),
            terms.parent_team_id.as_str(),
            terms.buying_team_id.as_str(),
            terms.today
        );
        if !game.news.iter().any(|article| article.id == article_id) {
            game.news.push(crate::news::major_transfer_article(
                &article_id,
                terms.player_id.as_str(),
                &terms.player_snapshot.full_name,
                terms.parent_team_id.as_str(),
                &terms.from_team_name,
                terms.buying_team_id.as_str(),
                &terms.to_team_name,
                terms.fee,
                &terms.today,
            ));
        }
    }

    log_completed_transfer(
        game,
        CompletedTransfer {
            date: terms.today.clone(),
            from_team_id: terms.parent_team_id.as_str().to_string(),
            to_team_id: terms.buying_team_id.as_str().to_string(),
            player_id: terms.player_id.as_str().to_string(),
            fee: terms.fee,
        },
    );

    if notify_user {
        game.messages
            .push(crate::messages::loan_buy_option_exercised_message(
                terms.player_id.as_str(),
                &terms.player_snapshot.full_name,
                terms.fee,
                &terms.today,
            ));
    }
}
pub fn exercise_loan_buy_option(game: &mut Game, player_id: &str) -> Result<(), String> {
    expire_stale_loan_offers(game);

    if !transfer_window_is_open(game) {
        return Err(ERR_TRANSFER_WINDOW_CLOSED.into());
    }

    let user_team_id = game
        .manager
        .team_id
        .clone()
        .ok_or("be.error.noTeamAssigned")?;

    let player_snapshot = game
        .players
        .iter()
        .find(|player| player.id == player_id)
        .cloned()
        .ok_or("be.error.playerNotFound")?;

    let loan = player_snapshot
        .active_loan
        .clone()
        .ok_or(ERR_LOAN_BUY_OPTION_NOT_AVAILABLE)?;

    if player_snapshot.team_id.as_deref() != Some(user_team_id.as_str())
        || loan.loan_team_id != user_team_id
    {
        return Err(ERR_LOAN_BUY_OPTION_NOT_AVAILABLE.into());
    }

    if !game.teams.iter().any(|team| team.id == user_team_id) {
        return Err("be.error.managedTeamNotFound".into());
    }

    let fee = loan.buy_option_fee.ok_or(ERR_NO_LOAN_BUY_OPTION)?;
    complete_loan_buy_option_transfer(
        game,
        player_id,
        &user_team_id,
        &loan.parent_team_id,
        fee,
        true,
    )
}
pub(crate) fn ai_should_exercise_loan_buy_option(
    player: &domain::player::Player,
    loan_team: &domain::team::Team,
    fee: u64,
    loan_minutes: u32,
    loan_appearances: u32,
    committed: i64,
    spent: i64,
) -> bool {
    // A zero buy option is no option at all, so it is refused before the club's means are asked.
    if fee == 0 || !can_afford_fee(loan_team, fee, committed, spent) {
        return false;
    }

    let fair_option_ceiling = round_transfer_fee(((player.market_value as f64) * 1.1) as u64);
    let high_usage_ceiling = round_transfer_fee(((player.market_value as f64) * 1.25) as u64);
    let meaningful_loan_spell = loan_minutes >= 900 || loan_appearances >= 8;

    fee <= fair_option_ceiling || (meaningful_loan_spell && fee <= high_usage_ceiling)
}
pub(crate) fn maybe_exercise_ai_loan_buy_option(game: &mut Game, player_id: &str) -> bool {
    if !transfer_window_is_open(game) {
        return false;
    }

    let user_team_id = game.manager.team_id.as_deref();
    let Some(player_snapshot) = game
        .players
        .iter()
        .find(|player| player.id == player_id)
        .cloned()
    else {
        return false;
    };
    let Some(loan) = player_snapshot.active_loan.clone() else {
        return false;
    };
    if Some(loan.loan_team_id.as_str()) == user_team_id {
        return false;
    }
    let Some(fee) = loan.buy_option_fee else {
        return false;
    };
    let Some(loan_team) = game.teams.iter().find(|team| team.id == loan.loan_team_id) else {
        return false;
    };
    let (minutes, appearances) = loan.running_totals(&player_snapshot.stats);
    let loan_minutes = loan_development_delta(minutes, loan.loan_start_minutes);
    let loan_appearances = loan_development_delta(appearances, loan.loan_start_appearances);
    if !ai_should_exercise_loan_buy_option(
        &player_snapshot,
        loan_team,
        fee,
        loan_minutes,
        loan_appearances,
        committed_transfer_fees(game, &loan.loan_team_id),
        settled_transfer_spend(game, &loan.loan_team_id),
    ) {
        return false;
    }

    let notify_user = user_team_id == Some(loan.parent_team_id.as_str());
    complete_loan_buy_option_transfer(
        game,
        player_id,
        &loan.loan_team_id,
        &loan.parent_team_id,
        fee,
        notify_user,
    )
    .is_ok()
}
pub(crate) fn active_loan_days(loan: &ActiveLoan, current_date: Day) -> Option<i64> {
    let start_date = Day::parse_lenient(&loan.start_date)?;
    Some(current_date.days_since(start_date).max(0))
}
pub(crate) fn loan_development_report_id(
    player_id: &str,
    date: &str,
    final_report: bool,
) -> String {
    if final_report {
        format!("loan_return_report_{}_{}", player_id, date)
    } else {
        format!("loan_development_{}_{}", player_id, date)
    }
}
pub(crate) fn increase_attribute(value: &mut u8) -> u8 {
    if *value >= 99 {
        0
    } else {
        *value += 1;
        1
    }
}
pub(crate) fn improve_loan_player_attributes(player: &mut domain::player::Player) -> u8 {
    let attributes = &mut player.attributes;
    match player.natural_position.to_group_position() {
        Position::Goalkeeper => {
            increase_attribute(&mut attributes.handling)
                + increase_attribute(&mut attributes.reflexes)
                + increase_attribute(&mut attributes.aerial)
        }
        Position::Defender => {
            increase_attribute(&mut attributes.defending)
                + increase_attribute(&mut attributes.tackling)
                + increase_attribute(&mut attributes.positioning)
        }
        Position::Midfielder => {
            increase_attribute(&mut attributes.passing)
                + increase_attribute(&mut attributes.vision)
                + increase_attribute(&mut attributes.decisions)
        }
        Position::Forward => {
            increase_attribute(&mut attributes.shooting)
                + increase_attribute(&mut attributes.dribbling)
                + increase_attribute(&mut attributes.positioning)
        }
        _ => 0,
    }
}
pub(crate) fn apply_loan_development(
    player: &mut domain::player::Player,
    loan_team_reputation: u32,
    on: Day,
    loan_minutes: u32,
    loan_appearances: u32,
) -> (u8, u8, u8) {
    let ovr_before = player.ovr;
    let growth_room = player.potential.saturating_sub(player.ovr);
    if growth_room == 0 {
        return (ovr_before, player.ovr, 0);
    }

    let has_new_loan_football = loan_minutes > 0 || loan_appearances > 0;
    let mut development_cycles: u8 = if loan_minutes >= 900 || loan_appearances >= 8 {
        2
    } else if loan_minutes >= 180
        || loan_appearances >= 2
        || (has_new_loan_football && loan_team_reputation >= 650)
    {
        1
    } else {
        0
    };

    if player.injury.is_some() {
        development_cycles = development_cycles.saturating_sub(1);
    }

    let development_cycles = development_cycles.min(growth_room).min(2);
    let mut attribute_gains = 0;
    for _ in 0..development_cycles {
        attribute_gains += improve_loan_player_attributes(player);
    }

    if attribute_gains > 0 {
        crate::player_rating::refresh_player_derived(player, on);
    }

    (ovr_before, player.ovr, attribute_gains)
}
pub(crate) fn loan_development_delta(current_total: u32, reported_total: u32) -> u32 {
    // An old save may already have lost a season. If the saved figure is higher,
    // only the matches still in the running total are known.
    current_total
        .checked_sub(reported_total)
        .unwrap_or(current_total)
}
pub(crate) fn record_loan_development_report(game: &mut Game, player_id: &str, final_report: bool) {
    let current_date = game.clock.today();
    let today = game.clock.today().to_iso();
    let report_id = loan_development_report_id(player_id, &today, final_report);
    if crate::inbox::already_emitted(game, &report_id) {
        return;
    }

    let Some(player_index) = game
        .players
        .iter()
        .position(|player| player.id == player_id)
    else {
        return;
    };
    let Some(loan) = game.players[player_index].active_loan.clone() else {
        return;
    };
    let Some(days_on_loan) = active_loan_days(&loan, current_date) else {
        return;
    };

    let loan_team = game.teams.iter().find(|team| team.id == loan.loan_team_id);
    let loan_team_name = loan_team
        .map(|team| team.name.clone())
        .unwrap_or_else(|| loan.loan_team_id.clone());
    let loan_team_reputation = loan_team.map(|team| team.reputation).unwrap_or(0);

    let (player_name, ovr_before, ovr_after, attribute_gains) = {
        let player = &mut game.players[player_index];
        let player_name = player.full_name.clone();
        let reported_minutes = loan.development_reported_minutes;
        let reported_appearances = loan.development_reported_appearances;
        let (current_minutes, current_appearances) = loan.running_totals(&player.stats);
        let loan_minutes = loan_development_delta(current_minutes, reported_minutes);
        let loan_appearances = loan_development_delta(current_appearances, reported_appearances);
        let (ovr_before, ovr_after, attribute_gains) = apply_loan_development(
            player,
            loan_team_reputation,
            current_date,
            loan_minutes,
            loan_appearances,
        );
        if let Some(active_loan) = player.active_loan.as_mut() {
            active_loan.development_reported_minutes = current_minutes;
            active_loan.development_reported_appearances = current_appearances;
        }
        (player_name, ovr_before, ovr_after, attribute_gains)
    };

    if game.manager.team_id.as_deref() == Some(loan.parent_team_id.as_str()) {
        let report = crate::messages::loan_development_report_message(
            &report_id,
            player_id,
            &player_name,
            &loan_team_name,
            days_on_loan,
            ovr_before,
            ovr_after,
            attribute_gains,
            final_report,
            &today,
        );
        crate::inbox::emit(game, report);
    }
}
pub fn process_loan_development_reports(game: &mut Game) {
    let current_date = game.clock.today();
    let report_player_ids: Vec<String> = game
        .players
        .iter()
        .filter_map(|player| {
            let loan = player.active_loan.as_ref()?;
            let end_date = Day::parse_lenient(&loan.end_date)?;
            if end_date <= current_date {
                return None;
            }

            let days_on_loan = active_loan_days(loan, current_date)?;
            if days_on_loan > 0 && days_on_loan % LOAN_DEVELOPMENT_REPORT_INTERVAL_DAYS == 0 {
                Some(player.id.clone())
            } else {
                None
            }
        })
        .collect();

    for player_id in report_player_ids {
        record_loan_development_report(game, &player_id, false);
    }
}
/// The players whose loan ends today or should have ended before.
fn players_with_a_loan_due(game: &Game) -> Vec<String> {
    let current_date = game.clock.today();
    game.players
        .iter()
        .filter_map(|player| {
            let loan = player.active_loan.as_ref()?;
            let end_date = Day::parse_lenient(&loan.end_date)?;
            (end_date <= current_date).then(|| player.id.clone())
        })
        .collect()
}

/// Ends every loan that is due. The user's saved eleven keeps its slots: one held by a borrowed
/// player who leaves goes to the player the match-day side fields there.
pub fn process_loan_returns(game: &mut Game) {
    let returning_player_ids = players_with_a_loan_due(game);
    if returning_player_ids.is_empty() {
        return;
    }

    let users_eleven = game
        .teams
        .iter()
        .find(|team| Some(&team.id) == game.manager.team_id.as_ref())
        .map(|team| (team.id.clone(), team.starting_xi_ids.clone()));

    for player_id in returning_player_ids {
        record_loan_development_report(game, &player_id, true);
        if maybe_exercise_ai_loan_buy_option(game, &player_id) {
            continue;
        }

        let player_snapshot = game
            .players
            .iter()
            .find(|player| player.id == player_id)
            .cloned();
        let loan_snapshot = player_snapshot
            .as_ref()
            .and_then(|player| player.active_loan.clone());
        let movement_context = loan_snapshot.as_ref().map(|loan| {
            (
                loan.loan_team_id.clone(),
                game.team_name_or_id(&loan.loan_team_id),
                loan.parent_team_id.clone(),
                game.team_name_or_id(&loan.parent_team_id),
                loan.end_date.clone(),
            )
        });
        let resolved_jersey_number = match (&player_snapshot, &loan_snapshot) {
            (Some(snap), Some(loan)) => game
                .teams
                .iter()
                .find(|team| team.id == loan.parent_team_id)
                .and_then(|team| crate::roster::resolve_jersey_for(game, snap, team)),
            _ => None,
        };

        for team in &mut game.teams {
            team.remove_player_references(&player_id);
        }

        if let Some(player) = game
            .players
            .iter_mut()
            .find(|player| player.id == player_id)
            && let Some(loan) = player.active_loan.take()
        {
            player.team_id = Some(loan.parent_team_id);
            player.jersey_number = resolved_jersey_number;
            player.loan_listed = false;
            if let Some((
                loan_team_id,
                loan_team_name,
                parent_team_id,
                parent_team_name,
                loan_end_date,
            )) = movement_context
            {
                record_movement(
                    player,
                    PlayerMovementEntry {
                        from_team_id: Some(loan_team_id),
                        from_team_name: Some(loan_team_name),
                        to_team_id: Some(parent_team_id),
                        to_team_name: Some(parent_team_name),
                        loan_end_date: Some(loan_end_date),
                        ..PlayerMovementEntry::new(
                            game.clock.today().to_iso(),
                            PlayerMovementKind::LoanReturn,
                        )
                    },
                );
            }
        }
    }

    if let Some((team_id, saved)) = users_eleven {
        fill_the_slots_loanees_left(game, &team_id, saved);
    }
}

/// Gives each slot of `saved`, the user's eleven before the loans ended, that a player no longer at
/// the club held to the player the match-day side fields there.
fn fill_the_slots_loanees_left(game: &mut Game, team_id: &str, saved: Vec<String>) {
    let left: HashSet<String> = game
        .players
        .iter()
        .filter(|player| player.team_id.as_deref() != Some(team_id))
        .filter(|player| saved.contains(&player.id))
        .map(|player| player.id.clone())
        .collect();
    if !left.is_empty() {
        crate::turn::refill_saved_slots(game, team_id, saved, &left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfers::tests::{acceptance_game, incoming_loan, make_game, sample_attributes};
    use domain::date::Day;

    /// Given a computer owner and a proposed half share of 100,000,
    /// when a borrower in debt weighs the loan, then even one over budget rules it out.
    #[test]
    fn a_loan_from_a_computer_owner_uses_the_borrowers_share() {
        let mut game = acceptance_game("team1", false);
        game.manager.hire("team3".into());
        game.teams
            .push(crate::transfers::tests::make_team("team3", "Gamma FC", 700));
        game.teams[1].finance = -1;
        game.teams[1].wage_budget = 120_000;
        game.players[0].stage_wage(200_000);
        game.players[0].ovr = 60;
        let candidate = |bill| {
            loan_candidate(
                &game,
                &game.teams[1],
                bill,
                &game.players[0],
                game.clock.today(),
            )
        };
        assert_eq!(candidate(20_000).unwrap().wage_contribution_pct, 50);
        assert!(candidate(20_001).is_none());
    }

    /// Given three players born on the same day and one opening left,
    /// when their hidden potential changes, then the lowest rating and then ID still win.
    #[test]
    fn the_opening_loan_list_breaks_birth_date_ties_by_rating_then_id() {
        for ceilings in [[90, 80, 60], [61, 90, 60]] {
            let mut game = make_game();
            game.players[0].team_id = Some("team2".into());
            let candidate = game.players[0].clone();
            game.players[0].loan_listed = true;
            for ((id, rating), potential) in
                [("a", 61), ("c", 60), ("b", 60)].into_iter().zip(ceilings)
            {
                let mut player = candidate.clone();
                player.id = id.into();
                player.ovr = rating;
                player.potential = potential;
                game.players.push(player);
            }

            assert_eq!(seed_opening_ai_loan_market(&mut game), 1);
            assert!(
                game.players
                    .iter()
                    .any(|player| player.id == "b" && player.loan_listed)
            );
        }
    }

    fn loan_after_one_match_at_home() -> Game {
        let mut game = acceptance_game("team1", false);
        let player = &mut game.players[0];
        player.stats.appearances = 1;
        player.stats.minutes_played = 90;
        player.stats.goals = 0;
        player.potential = 99;
        player.market_value = 1_000_000;
        game.teams[1].reputation = 500;
        execute_loan(
            &mut game,
            "player-award",
            "team1",
            "team2",
            "2026-01-12",
            "2026-07-12",
            50,
            Some(1_200_000),
        )
        .unwrap();
        game
    }

    /// Given two matches after the last report, when the season ends before the next one,
    /// then both matches earn development even if he has yet to play again.
    #[test]
    fn the_first_report_after_rollover_counts_the_last_matches_of_the_old_season() {
        let mut game = loan_after_one_match_at_home();
        game.players[0].stats.minutes_played = 180;
        game.players[0].stats.appearances = 2;
        game.clock.advance_days(30);
        process_loan_development_reports(&mut game);
        let before = game.players[0].attributes.shooting;

        game.players[0].stats.minutes_played = 360;
        game.players[0].stats.appearances = 4;
        game.players[0].reset_season_totals();
        game.clock.advance_days(30);
        process_loan_development_reports(&mut game);

        assert_eq!(game.players[0].attributes.shooting, before + 1);
        let loan = game.players[0].active_loan.as_ref().unwrap();
        assert_eq!(loan.development_reported_minutes, 360);
        assert_eq!(loan.development_reported_appearances, 4);
    }

    /// Given a report just before rollover, when the new season reaches the same totals,
    /// then every new minute counts and the next quiet month earns no further gain.
    #[test]
    fn the_new_seasons_minutes_count_once_from_the_first_minute() {
        let mut game = loan_after_one_match_at_home();
        game.players[0].stats.minutes_played = 180;
        game.players[0].stats.appearances = 2;
        game.clock.advance_days(30);
        process_loan_development_reports(&mut game);
        let before = game.players[0].attributes.shooting;

        game.players[0].reset_season_totals();
        game.players[0].stats.minutes_played = 180;
        game.players[0].stats.appearances = 2;
        game.clock.advance_days(30);
        process_loan_development_reports(&mut game);

        assert_eq!(game.players[0].attributes.shooting, before + 1);
        let loan = game.players[0].active_loan.as_ref().unwrap();
        assert_eq!(loan.development_reported_minutes, 360);
        assert_eq!(loan.development_reported_appearances, 4);
        game.clock.advance_days(30);
        process_loan_development_reports(&mut game);
        assert_eq!(game.players[0].attributes.shooting, before + 1);
    }

    /// Given a loan between two computer clubs, reported on the morning the season ends,
    /// when the save is loaded that same day and its loans are settled again,
    /// then the loan is as it was: no inbox record stops the second report, the totals do.
    #[test]
    fn a_reload_on_the_day_the_season_ends_leaves_a_loan_as_it_was() {
        let mut game = loan_after_one_match_at_home();
        game.manager.team_id = None;
        game.players[0].stats.minutes_played = 180;
        game.players[0].stats.appearances = 2;
        game.clock.advance_days(30);
        process_loan_development_reports(&mut game);
        game.players[0].reset_season_totals();
        let loan = game.players[0].active_loan.clone();
        let attributes = game.players[0].attributes.clone();

        process_loan_development_reports(&mut game);

        assert_eq!(game.players[0].active_loan, loan);
        assert_eq!(game.players[0].attributes, attributes);
    }

    /// Given six appearances on loan before rollover and a fee above the usual limit,
    /// when he plays twice more, then the borrower pays the higher fee for eight appearances.
    #[test]
    fn the_borrower_counts_both_seasons_when_buying_the_player() {
        let mut game = loan_after_one_match_at_home();
        game.players[0].stats.minutes_played = 630;
        game.players[0].stats.appearances = 7;
        game.players[0].reset_season_totals();
        game.players[0].stats.minutes_played = 90;
        game.players[0].stats.appearances = 1;
        assert!(!maybe_exercise_ai_loan_buy_option(
            &mut game,
            "player-award"
        ));

        game.players[0].stats.minutes_played = 180;
        game.players[0].stats.appearances = 2;
        game.clock.current_date = Day::from_ymd(2026, 7, 12).unwrap().noon();
        process_loan_returns(&mut game);

        let player = &game.players[0];
        assert_eq!(player.team_id.as_deref(), Some("team2"));
        assert!(player.active_loan.is_none());
        assert_eq!(
            player.movement_history.last().unwrap().kind,
            PlayerMovementKind::LoanToBuy
        );
    }

    /// Given two resets and only minutes recorded during the loan,
    /// when the borrower weighs a higher fee, then the 900th loan minute earns it.
    #[test]
    fn the_buy_option_counts_minutes_across_every_reset() {
        let mut game = loan_after_one_match_at_home();
        let player = &mut game.players[0];
        player.stats.minutes_played = 540;
        player.reset_season_totals();
        player.stats.minutes_played = 360;
        player.reset_season_totals();
        player.stats.minutes_played = 89;
        game.clock.current_date = Day::from_ymd(2026, 7, 12).unwrap().noon();
        assert!(!maybe_exercise_ai_loan_buy_option(
            &mut game,
            "player-award"
        ));

        game.players[0].stats.minutes_played = 90;
        assert!(maybe_exercise_ai_loan_buy_option(&mut game, "player-award"));
    }

    /// Given an old save with a report above the current season's totals,
    /// when two reports span another reset, then each counts only the football still known.
    #[test]
    fn an_old_loan_counts_the_known_minutes_and_keeps_them_through_the_next_reset() {
        let mut game = make_game();
        let player = &mut game.players[0];
        player.team_id = Some("team2".into());
        player.potential = 99;
        let saved_loan = r#"{
            "parent_team_id":"team1", "loan_team_id":"team2",
            "start_date":"2025-11-13", "end_date":"2026-07-12",
            "wage_contribution_pct":50,
            "loan_start_minutes":360, "loan_start_appearances":4,
            "development_reported_minutes":900, "development_reported_appearances":10
        }"#;
        player.active_loan = Some(serde_json::from_str(saved_loan).unwrap());
        player.stats.minutes_played = 180;
        player.stats.appearances = 2;
        let before = player.attributes.shooting;
        process_loan_development_reports(&mut game);
        assert_eq!(game.players[0].attributes.shooting, before + 1);
        let loan = game.players[0].active_loan.as_ref().unwrap();
        assert_eq!(loan.development_reported_minutes, 180);
        assert_eq!(loan.development_reported_appearances, 2);

        game.players[0].stats.minutes_played = 270;
        game.players[0].stats.appearances = 3;
        game.players[0].reset_season_totals();
        game.clock.advance_days(30);
        process_loan_development_reports(&mut game);
        let loan = game.players[0].active_loan.as_ref().unwrap();
        assert_eq!(loan.development_reported_minutes, 270);
        assert_eq!(loan.development_reported_appearances, 3);
    }

    fn buy_option_candidate(market_value: u64) -> (Player, Team) {
        let mut player = Player::new(
            "p".to_string(),
            "P".to_string(),
            "P".to_string(),
            "2000-01-01".to_string(),
            "GB".to_string(),
            Position::Midfielder,
            sample_attributes(),
        );
        player.market_value = market_value;
        let mut club = Team::new(
            "club".to_string(),
            "Club".to_string(),
            "CLB".to_string(),
            "England".to_string(),
            "Town".to_string(),
            "Ground".to_string(),
            10_000,
        );
        club.finance = 10_000_000;
        club.transfer_budget = 10_000_000;
        (player, club)
    }

    /// Given a club that could pay anything, when the buy option's fee is zero, then the AI still
    /// declines: a zero buy option is no option at all.
    #[test]
    fn a_zero_buy_option_is_never_exercised() {
        let (player, club) = buy_option_candidate(1_000_000);

        assert!(!ai_should_exercise_loan_buy_option(
            &player, &club, 0, 2_000, 30, 0, 0
        ));
    }

    /// Given a fee within the fair ceiling, when the club has too little cash or too little
    /// transfer budget for it, then the AI declines.
    #[test]
    fn a_buy_option_the_club_cannot_pay_is_not_exercised() {
        let (player, mut club) = buy_option_candidate(1_000_000);
        club.finance = 100_000;
        assert!(!ai_should_exercise_loan_buy_option(
            &player, &club, 900_000, 2_000, 30, 0, 0
        ));

        let (player, mut club) = buy_option_candidate(1_000_000);
        club.transfer_budget = 100_000;
        assert!(!ai_should_exercise_loan_buy_option(
            &player, &club, 900_000, 2_000, 30, 0, 0
        ));
    }

    /// Given a fair fee the club can pay, when the AI weighs the buy option, then it exercises it.
    #[test]
    fn a_fair_buy_option_the_club_can_pay_is_exercised() {
        let (player, club) = buy_option_candidate(1_000_000);

        assert!(ai_should_exercise_loan_buy_option(
            &player, &club, 900_000, 2_000, 30, 0, 0
        ));
    }

    /// Given a 19-year-old midfielder with room to grow who plays a season on loan,
    /// When the loan's development is applied on a date,
    /// Then his attributes rise and his rating is recomputed from them, as of that date.
    #[test]
    fn loan_development_refreshes_the_rating_it_raised() {
        let mut player = Player::new(
            "loanee".to_string(),
            "Loanee".to_string(),
            "Loanee".to_string(),
            "2007-01-01".to_string(),
            "England".to_string(),
            Position::Midfielder,
            sample_attributes(),
        );
        player.potential = 99;
        let on = Day::from_ymd(2026, 3, 1).unwrap();
        crate::player_rating::refresh_player_derived(&mut player, on);
        player.potential = 99;

        let (ovr_before, ovr_after, gains) = apply_loan_development(&mut player, 500, on, 900, 10);

        assert_eq!(gains, 6, "two cycles of three attributes");
        assert!(ovr_after > ovr_before, "{ovr_before} -> {ovr_after}");
        assert_eq!(ovr_after, player.ovr);
        assert_eq!(
            player.ovr,
            crate::player_rating::natural_ovr(&player).round() as u8,
            "the stored rating is not the one the raised attributes give"
        );
    }

    /// Given a loan starting on 30 January, when the end is a short leap date, then thirty days qualify.
    #[test]
    fn a_loan_can_end_on_an_unpadded_leap_day() {
        let start = Day::from_ymd(2024, 1, 30).unwrap();
        let end = parse_valid_loan_end_date(start, "2024-2-29").unwrap();
        assert_eq!(end.to_iso(), "2024-02-29");
    }

    /// Given an impossible end, when a loan is proposed, then the original error key is returned.
    #[test]
    fn an_impossible_loan_end_is_refused() {
        let start = Day::from_ymd(2025, 1, 1).unwrap();
        assert_eq!(
            parse_valid_loan_end_date(start, "2025-02-29"),
            Err(ERR_INVALID_LOAN_END_DATE.to_string())
        );
    }

    /// Given room for thirty days but not 180, when pricing a default loan, then the full shift panics.
    #[test]
    fn a_default_loan_past_the_calendar_limit_panics() {
        let game = make_game();
        let player = &game.players[0];
        let start = Day::MAX.add_days(-30);
        assert!(std::panic::catch_unwind(|| default_loan_end_date(start, player)).is_err());
    }

    fn contract_end_loan_game(user_is_parent: bool) -> Game {
        let mut game = make_game();
        let player = &mut game.players[0];
        player.team_id = Some(if user_is_parent { "team1" } else { "team2" }.to_string());
        player.loan_listed = true;
        player.stage_contract_end(Some("2026-04-12".to_string()));
        player.stage_wage(1_000);
        player.adopt_legacy_contract();

        // These scenarios exercise the contract boundary; both clubs can spare a player.
        for team_id in ["team1", "team2"] {
            for (position, count) in [
                (Position::Goalkeeper, 3),
                (Position::Defender, 5),
                (Position::Midfielder, 5),
                (Position::Forward, 3),
            ] {
                for index in 0..count {
                    let id = format!("depth-{team_id}-{position:?}-{index}");
                    let mut player = Player::new(
                        id.clone(),
                        id.clone(),
                        id,
                        "1998-01-01".to_string(),
                        "England".to_string(),
                        position.clone(),
                        sample_attributes(),
                    );
                    player.team_id = Some(team_id.to_string());
                    game.players.push(player);
                }
            }
        }
        game
    }

    fn add_contract_end_loan_offer(game: &mut Game, end_date: &str) {
        game.players[0].loan_offers.push(domain::player::LoanOffer {
            id: "loan-contract-end".to_string(),
            from_team_id: "team2".to_string(),
            parent_team_id: "team1".to_string(),
            start_date: "2026-01-12".to_string(),
            end_date: end_date.to_string(),
            wage_contribution_pct: 50,
            buy_option_fee: None,
            last_manager_wage_contribution_pct: None,
            last_manager_end_date: None,
            last_manager_buy_option_fee: None,
            negotiation_round: 1,
            suggested_wage_contribution_pct: None,
            suggested_end_date: None,
            suggested_buy_option_fee: None,
            status: domain::player::LoanOfferStatus::Pending,
            date: "2026-01-12".to_string(),
            closed_on: None,
        });
    }

    /// Given a short contract, when the AI proposes a loan, then it can end on the contract date.
    #[test]
    fn an_ai_loan_default_can_end_on_the_contract_date() {
        let game = contract_end_loan_game(true);
        assert_eq!(
            super::default_loan_end_date(game.clock.today(), &game.players[0]),
            Day::from_ymd(2026, 4, 12),
        );
    }

    /// Given exactly thirty contract days left, when the AI proposes a loan, then the minimum term is available.
    #[test]
    fn an_ai_loan_default_allows_exactly_thirty_contract_days() {
        let mut game = make_game();
        game.players[0].stage_contract_end(Some("2026-02-11".to_string()));
        assert_eq!(
            super::default_loan_end_date(game.clock.today(), &game.players[0]),
            Day::from_ymd(2026, 2, 11),
        );
    }

    /// Given fewer than thirty contract days left, when the AI proposes a loan, then no term is available.
    #[test]
    fn an_ai_loan_default_refuses_fewer_than_thirty_contract_days() {
        let mut game = make_game();
        game.players[0].stage_contract_end(Some("2026-02-10".to_string()));
        assert_eq!(
            super::default_loan_end_date(game.clock.today(), &game.players[0]),
            None
        );
    }

    /// Given a loan that would start on 1 August 2026
    /// When its end date is checked at 29, 30, 370 and 371 days
    /// Then 30 and 370 days are allowed, and a day less or a day more is refused.
    #[test]
    fn a_loan_lasts_from_thirty_to_370_days() {
        let start = Day::from_ymd(2026, 8, 1).unwrap();
        let allowed = [29, 30, 370, 371].map(|days| {
            super::parse_valid_loan_end_date(start, &start.add_days(days).to_iso()).is_ok()
        });

        assert_eq!(allowed, [false, true, true, false]);
    }

    /// Given a listed player, when the user bids through the contract date, then the loan registers.
    #[test]
    fn an_outgoing_loan_can_end_on_the_contract_date() {
        let mut game = contract_end_loan_game(false);
        let outcome =
            super::make_loan_offer(&mut game, "player-award", "2026-04-12", 100, None).unwrap();
        assert_eq!(outcome.decision, super::LoanOfferDecision::Accepted);
        assert_eq!(
            game.players[0].active_loan.as_ref().unwrap().end_date,
            "2026-04-12"
        );
    }

    /// Given an incoming offer, when accepted through the contract date, then the AI borrower registers it.
    #[test]
    fn an_incoming_loan_can_end_on_the_contract_date() {
        let mut game = contract_end_loan_game(true);
        add_contract_end_loan_offer(&mut game, "2026-04-12");
        super::respond_to_loan_offer(&mut game, "player-award", "loan-contract-end", true).unwrap();
        assert_eq!(
            game.players[0].active_loan.as_ref().unwrap().end_date,
            "2026-04-12"
        );
    }

    /// Given an incoming offer, when countered through the contract date, then the accepted counter registers.
    #[test]
    fn a_countered_loan_can_end_on_the_contract_date() {
        let mut game = contract_end_loan_game(true);
        add_contract_end_loan_offer(&mut game, "2026-04-01");
        let outcome = super::counter_loan_offer(
            &mut game,
            "player-award",
            "loan-contract-end",
            "2026-04-12",
            60,
            None,
        )
        .unwrap();
        assert_eq!(outcome.decision, super::LoanOfferDecision::Accepted);
        assert_eq!(
            game.players[0].active_loan.as_ref().unwrap().end_date,
            "2026-04-12"
        );
    }

    /// Given a closed window, when a loan ending with the contract is agreed and reloaded,
    /// then it registers once when the window opens with the same end date.
    #[test]
    fn a_pending_contract_end_loan_registers_after_reload() {
        let mut game = contract_end_loan_game(false);
        game.season_context.transfer_window.status = TransferWindowStatus::Closed;
        game.season_context.transfer_window.opens_on = Some("2026-02-01".to_string());
        super::make_loan_offer(&mut game, "player-award", "2026-04-12", 100, None).unwrap();
        assert!(game.players[0].active_loan.is_none());
        let mut game: Game =
            serde_json::from_value(crate::wire::truthful_value(&game).unwrap()).unwrap();
        game.clock.current_date = Day::from_ymd(2026, 2, 1).unwrap().noon();
        game.season_context.transfer_window.status = TransferWindowStatus::Open;
        super::process_pending_loan_registrations(&mut game);
        super::process_pending_loan_registrations(&mut game);
        assert_eq!(game.players[0].team_id.as_deref(), Some("team1"));
        assert_eq!(
            game.players[0].active_loan.as_ref().unwrap().end_date,
            "2026-04-12"
        );
        assert_eq!(
            game.players[0].loan_offers[0].status,
            domain::player::LoanOfferStatus::Accepted
        );
        assert_eq!(
            game.players[0]
                .movement_history
                .iter()
                .filter(|entry| { entry.kind == domain::player::PlayerMovementKind::LoanStart })
                .count(),
            1,
        );
    }

    fn open_loan_window_and_register(game: &mut Game) {
        game.clock.current_date = Day::from_ymd(2026, 2, 1).unwrap().noon();
        game.season_context.transfer_window.status = TransferWindowStatus::Open;
        super::process_pending_loan_registrations(game);
        assert_eq!(game.players[0].team_id.as_deref(), Some("team2"));
        assert_eq!(
            game.players[0].active_loan.as_ref().unwrap().end_date,
            "2026-04-12"
        );
    }

    /// Given a closed window and an incoming loan ending with the contract,
    /// when accepted, then it waits for the window and registers with its agreed end.
    #[test]
    fn a_pending_incoming_loan_can_end_on_the_contract_date() {
        let mut game = contract_end_loan_game(true);
        add_contract_end_loan_offer(&mut game, "2026-04-12");
        game.season_context.transfer_window.status = TransferWindowStatus::Closed;
        game.season_context.transfer_window.opens_on = Some("2026-02-01".to_string());
        super::respond_to_loan_offer(&mut game, "player-award", "loan-contract-end", true).unwrap();
        assert!(game.players[0].active_loan.is_none());
        open_loan_window_and_register(&mut game);
    }

    /// Given a closed window and an incoming loan, when countered through the contract date,
    /// then the accepted counter waits for the window and registers with its agreed end.
    #[test]
    fn a_pending_countered_loan_can_end_on_the_contract_date() {
        let mut game = contract_end_loan_game(true);
        add_contract_end_loan_offer(&mut game, "2026-04-01");
        game.season_context.transfer_window.status = TransferWindowStatus::Closed;
        game.season_context.transfer_window.opens_on = Some("2026-02-01".to_string());
        let outcome = super::counter_loan_offer(
            &mut game,
            "player-award",
            "loan-contract-end",
            "2026-04-12",
            60,
            None,
        )
        .unwrap();
        assert_eq!(outcome.decision, super::LoanOfferDecision::Accepted);
        assert!(game.players[0].active_loan.is_none());
        open_loan_window_and_register(&mut game);
    }

    /// Given a saved pending loan ending beyond the contract, when registration runs,
    /// then the agreement is withdrawn and the player stays with the parent.
    #[test]
    fn a_pending_loan_cannot_outlive_the_contract() {
        let mut game = contract_end_loan_game(true);
        add_contract_end_loan_offer(&mut game, "2026-04-13");
        game.players[0].loan_offers[0].status =
            domain::player::LoanOfferStatus::PendingRegistration;
        game.players[0].loan_offers[0].start_date = "2026-02-01".to_string();
        game.clock.current_date = Day::from_ymd(2026, 2, 1).unwrap().noon();
        super::process_pending_loan_registrations(&mut game);
        assert_eq!(game.players[0].team_id.as_deref(), Some("team1"));
        assert!(game.players[0].active_loan.is_none());
        assert_eq!(
            game.players[0].loan_offers[0].status,
            domain::player::LoanOfferStatus::Withdrawn
        );
    }

    /// Given a loan running to the contract date, when the day's loan return precedes expiry,
    /// then the returned player is released from the parent club on the same date.
    #[test]
    fn a_contract_end_loan_returns_then_releases_the_player() {
        let mut game = contract_end_loan_game(false);
        super::make_loan_offer(&mut game, "player-award", "2026-04-12", 100, None).unwrap();
        game.clock.current_date = Day::from_ymd(2026, 4, 12).unwrap().noon();
        super::process_loan_returns(&mut game);
        crate::contracts::process_contract_expiries(&mut game);
        assert_eq!(
            game.players[0]
                .movement_history
                .iter()
                .filter(|entry| entry.kind == PlayerMovementKind::LoanReturn)
                .count(),
            1,
        );
        assert!(game.players[0].team_id.is_none());
        assert!(game.players[0].active_loan.is_none());
        assert!(game.players[0].contract_end().is_none());
    }

    /// Given a requested end after the contract, when bidding, then no offer or loan is created.
    #[test]
    fn an_outgoing_loan_cannot_outlive_the_contract() {
        let mut game = contract_end_loan_game(false);
        assert!(
            super::make_loan_offer(&mut game, "player-award", "2026-04-13", 100, None).is_err()
        );
        assert!(game.players[0].loan_offers.is_empty());
        assert!(game.players[0].active_loan.is_none());
    }

    /// Given an incoming offer ending after the contract, when accepted, then it remains pending.
    #[test]
    fn an_incoming_loan_cannot_outlive_the_contract() {
        let mut game = contract_end_loan_game(true);
        add_contract_end_loan_offer(&mut game, "2026-04-13");
        assert!(
            super::respond_to_loan_offer(&mut game, "player-award", "loan-contract-end", true)
                .is_err()
        );
        assert_eq!(
            game.players[0].loan_offers[0].status,
            domain::player::LoanOfferStatus::Pending
        );
        assert!(game.players[0].active_loan.is_none());
    }

    /// Given an incoming offer, when countered beyond the contract, then its terms remain unchanged.
    #[test]
    fn a_countered_loan_cannot_outlive_the_contract() {
        let mut game = contract_end_loan_game(true);
        add_contract_end_loan_offer(&mut game, "2026-04-01");
        assert!(
            super::counter_loan_offer(
                &mut game,
                "player-award",
                "loan-contract-end",
                "2026-04-13",
                60,
                None
            )
            .is_err()
        );
        assert_eq!(game.players[0].loan_offers[0].end_date, "2026-04-01");
        assert!(game.players[0].active_loan.is_none());
    }
    /// A 19-year-old midfielder with every attribute short of the top and room to grow, so each
    /// development cycle raises three attributes.
    fn loanee() -> Player {
        let mut player = Player::new(
            "loanee".to_string(),
            "Loanee".to_string(),
            "Loanee".to_string(),
            "2007-01-01".to_string(),
            "England".to_string(),
            Position::Midfielder,
            sample_attributes(),
        );
        player.potential = 99;
        player
    }

    fn loan_development_gains(
        loan_team_reputation: u32,
        loan_minutes: u32,
        loan_appearances: u32,
    ) -> u8 {
        let on = Day::from_ymd(2026, 3, 1).unwrap();
        let (_, _, gains) = apply_loan_development(
            &mut loanee(),
            loan_team_reputation,
            on,
            loan_minutes,
            loan_appearances,
        );
        gains
    }

    /// Given a loanee with eight appearances but only 400 minutes since his last report
    /// When his loan development is applied
    /// Then he gets two cycles (six attributes): eight appearances alone is a full spell.
    #[test]
    fn eight_loan_appearances_earn_two_development_cycles_whatever_the_minutes() {
        assert_eq!(loan_development_gains(500, 400, 8), 6);
    }

    /// Given a loanee with 360 minutes at a club of ordinary standing (reputation 500)
    /// When his loan development is applied
    /// Then he gets one cycle: 180 minutes are enough, whatever the loan club's standing.
    #[test]
    fn regular_loan_minutes_earn_a_development_cycle_at_an_ordinary_club() {
        assert_eq!(loan_development_gains(500, 360, 4), 3);
    }

    /// Given loanees at a club of ordinary standing with 180 minutes and no appearance on record,
    ///       with two appearances and no minutes, and with 179 minutes in one appearance
    /// When their loan development is applied
    /// Then the first two get a cycle each and the third none: either threshold alone is enough
    #[test]
    fn either_ordinary_threshold_alone_earns_a_development_cycle() {
        assert_eq!(
            [
                loan_development_gains(500, 180, 0),
                loan_development_gains(500, 0, 2),
                loan_development_gains(500, 179, 1),
            ],
            [3, 3, 0]
        );
    }

    /// Given loanees with exactly 900 minutes, and with 899, and no appearances on record
    /// When their loan development is applied
    /// Then 900 minutes earn two cycles and 899 one
    #[test]
    fn nine_hundred_loan_minutes_earn_two_development_cycles() {
        assert_eq!(
            [
                loan_development_gains(500, 900, 0),
                loan_development_gains(500, 899, 0)
            ],
            [6, 3]
        );
    }

    /// Given loanees with one appearance and no minutes at clubs of reputation 650 and 649
    /// When their loan development is applied
    /// Then the first gets a cycle and the second none: a little football counts only at a
    ///      reputable club, 650 and up
    #[test]
    fn a_little_loan_football_counts_from_a_reputation_of_650() {
        assert_eq!(
            [
                loan_development_gains(650, 0, 1),
                loan_development_gains(649, 0, 1)
            ],
            [3, 0]
        );
    }

    /// Given a loanee whose only football at a reputable club (700) is one appearance of 0 minutes
    /// When his loan development is applied
    /// Then he gets one cycle: an appearance is new football even without minutes.
    #[test]
    fn a_single_appearance_at_a_reputable_club_earns_a_development_cycle() {
        assert_eq!(loan_development_gains(700, 0, 1), 3);
    }

    /// Given a loanee whose only football at a reputable club (700) is 90 minutes without an
    ///       appearance on record
    /// When his loan development is applied
    /// Then he gets one cycle: minutes are new football even without an appearance.
    #[test]
    fn minutes_without_an_appearance_at_a_reputable_club_earn_a_development_cycle() {
        assert_eq!(loan_development_gains(700, 90, 0), 3);
    }

    /// Given an AI loan club that can pay a 1,200,000 buy option on a player valued 1,000,000,
    ///       over the fair 1,100,000 but within the 1,250,000 a heavily used loanee is worth
    /// When the loanee played 1,000 minutes in five appearances
    /// Then the club exercises the option: 900 minutes alone make a meaningful spell.
    #[test]
    fn a_buy_option_up_to_a_quarter_over_value_is_exercised_after_a_long_spell_in_minutes() {
        let (player, club) = buy_option_candidate(1_000_000);

        assert!(ai_should_exercise_loan_buy_option(
            &player, &club, 1_200_000, 1_000, 5, 0, 0
        ));
    }

    /// Given a 1,260,000 buy option on a player valued 1,000,000, just over the 1,250,000 a
    ///       heavily used loanee is worth
    /// When the loanee played 1,000 minutes in eight appearances
    /// Then the club does not exercise it
    #[test]
    fn a_buy_option_over_a_quarter_above_value_is_not_exercised_however_long_the_spell() {
        let (player, club) = buy_option_candidate(1_000_000);

        assert!(!ai_should_exercise_loan_buy_option(
            &player, &club, 1_260_000, 1_000, 8, 0, 0
        ));
    }

    /// Given the same 1,200,000 buy option on a player valued 1,000,000
    /// When the loanee played eight appearances in 300 minutes
    /// Then the club exercises the option: eight appearances alone make a meaningful spell.
    #[test]
    fn a_buy_option_up_to_a_quarter_over_value_is_exercised_after_a_long_spell_in_appearances() {
        let (player, club) = buy_option_candidate(1_000_000);

        assert!(ai_should_exercise_loan_buy_option(
            &player, &club, 1_200_000, 300, 8, 0, 0
        ));
    }

    fn incoming_offer(
        born: &str,
        rating: u8,
        potential: u8,
        appearances: u32,
    ) -> domain::player::LoanOffer {
        let mut game = make_game();
        let player = &mut game.players[0];
        player.loan_listed = true;
        player.date_of_birth = born.into();
        player.ovr = rating;
        player.potential = potential;
        player.market_value = 1_000_000;
        player.stage_wage(260_000);
        player.stats.appearances = appearances;

        generate_incoming_transfer_offers(&mut game);

        assert_eq!(game.players[0].loan_offers.len(), 1);
        game.players[0].loan_offers.pop().unwrap()
    }

    /// Given identical young players with different potential, when a club bids,
    /// then its interest earns the same wage share for both.
    #[test]
    fn hidden_potential_does_not_change_incoming_loan_interest() {
        for potential in [60, 90] {
            let offer = incoming_offer("2005-01-13", 60, potential, 3);
            assert_eq!(offer.wage_contribution_pct, 75);
        }
    }

    /// Given a 20-year-old with three appearances, when a borrower makes an offer,
    /// then it leaves out the option whatever his hidden potential.
    #[test]
    fn a_loan_offer_for_an_unproven_prospect_carries_no_buy_option() {
        for potential in [60, 90] {
            let offer = incoming_offer("2005-01-13", 60, potential, 3);
            assert_eq!(offer.buy_option_fee, None);
        }
    }

    /// Given a listed player worth a million with ten appearances, when a borrower bids,
    /// then the option costs ten percent over his value.
    #[test]
    fn a_loan_offer_carries_a_buy_option_ten_percent_over_value() {
        let offer = incoming_offer("2000-01-01", 60, 60, 10);
        assert_eq!(offer.buy_option_fee, Some(1_100_000));
    }

    /// Given two players rated 60, when only one has turned 21 today,
    /// then only the younger one gets prospect terms.
    #[test]
    fn a_player_rated_sixty_loses_prospect_terms_on_his_twenty_first_birthday() {
        let younger = incoming_offer("2005-01-13", 60, 90, 3);
        let older = incoming_offer("2005-01-12", 60, 90, 3);
        assert_eq!(younger.buy_option_fee, None);
        assert_eq!(older.buy_option_fee, Some(1_100_000));
        assert_eq!(older.wage_contribution_pct, 50);
    }

    /// Given two 21-year-olds, when one is rated 65 and one 64,
    /// then the higher rating earns one more year of prospect terms.
    #[test]
    fn a_rating_of_sixty_five_extends_prospect_terms_through_twenty_one() {
        assert_eq!(
            incoming_offer("2005-01-12", 64, 90, 3).buy_option_fee,
            Some(1_100_000)
        );
        assert_eq!(incoming_offer("2005-01-12", 65, 90, 3).buy_option_fee, None);
    }

    /// Given a player rated 65, when he turns 22, then the borrower offers an option again.
    #[test]
    fn a_high_rating_no_longer_extends_prospect_terms_at_twenty_two() {
        assert_eq!(
            incoming_offer("2004-01-12", 65, 90, 3).buy_option_fee,
            Some(1_100_000)
        );
    }

    /// Given a player without a usable birth date, when a borrower bids,
    /// then it has no grounds to treat him as a prospect.
    #[test]
    fn an_unknown_birthday_does_not_earn_prospect_terms() {
        let offer = incoming_offer("unknown", 65, 90, 3);
        assert_eq!(offer.buy_option_fee, Some(1_100_000));
    }

    fn loan_talks(owner: &str, potential: u8) -> Game {
        let mut game = acceptance_game(owner, true);
        let player = &mut game.players[0];
        player.date_of_birth = "2005-01-13".into();
        player.ovr = 60;
        player.potential = potential;
        player.market_value = 1_000_000;
        player.stats.appearances = 6;
        game
    }

    /// Given two prospects who turn 21 before registration, when we offer half the wage,
    /// then the owner accepts both on today's age even after six appearances.
    #[test]
    fn hidden_potential_does_not_change_the_owners_minimum_wage_share() {
        for potential in [60, 90] {
            let mut game = loan_talks("team2", potential);
            let answer =
                make_loan_offer(&mut game, "player-award", "2026-12-20", 50, None).unwrap();
            assert_eq!(answer.decision, LoanOfferDecision::Accepted);
        }
    }

    /// Given a prospect with six appearances, when we offer one point below half his wage,
    /// then his club refuses the loan.
    #[test]
    fn the_owner_refuses_less_than_half_a_prospects_wage_without_an_option() {
        let mut game = loan_talks("team2", 60);
        let answer = make_loan_offer(&mut game, "player-award", "2026-12-20", 49, None).unwrap();
        assert_eq!(answer.decision, LoanOfferDecision::Rejected);
    }

    /// Given identical fringe prospects worth a million, when the option falls one euro short,
    /// then the owner refuses both because it wants a premium.
    #[test]
    fn hidden_potential_does_not_change_the_owners_minimum_option_fee() {
        for potential in [60, 90] {
            let mut game = loan_talks("team2", potential);
            let answer = make_loan_offer(
                &mut game,
                "player-award",
                "2026-12-20",
                100,
                Some(1_149_999),
            )
            .unwrap();
            assert_eq!(answer.decision, LoanOfferDecision::Rejected);
        }
    }

    /// Given a fringe prospect worth a million, when the option meets his club's price,
    /// then the club accepts the reduced wage share.
    #[test]
    fn the_owner_accepts_a_prospects_option_at_the_exact_minimum() {
        let mut game = loan_talks("team2", 60);
        let answer =
            make_loan_offer(&mut game, "player-award", "2026-12-20", 40, Some(1_150_000)).unwrap();
        assert_eq!(answer.decision, LoanOfferDecision::Accepted);
    }

    /// Given identical prospects and a 60 percent offer, when we ask for full wages,
    /// then the borrower counters at the same limit for both.
    #[test]
    fn hidden_potential_does_not_change_the_borrowers_wage_limit() {
        for potential in [60, 90] {
            let mut game = loan_talks("team1", potential);
            game.teams[1].finance = 4_000_000;
            let id = incoming_loan(&mut game);
            let answer =
                counter_loan_offer(&mut game, "player-award", &id, "2026-12-20", 100, None)
                    .unwrap();
            assert_eq!(answer.decision, LoanOfferDecision::CounterOffer);
            assert_eq!(answer.suggested_wage_contribution_pct, Some(96));
        }
    }

    /// Given identical prospects worth a million, when we ask for a 1.5 million option,
    /// then the borrower counters at 1.4 million for both.
    #[test]
    fn hidden_potential_does_not_change_the_borrowers_option_limit() {
        for potential in [60, 90] {
            let mut game = loan_talks("team1", potential);
            let id = incoming_loan(&mut game);
            let answer = counter_loan_offer(
                &mut game,
                "player-award",
                &id,
                "2026-12-20",
                60,
                Some(1_500_000),
            )
            .unwrap();
            assert_eq!(answer.decision, LoanOfferDecision::CounterOffer);
            assert_eq!(answer.suggested_buy_option_fee, Some(1_400_000));
        }
    }

    /// Given otherwise identical loanees, when they play 900 minutes,
    /// then their true potential caps them at zero, one or two development cycles.
    #[test]
    fn true_potential_limits_the_number_of_loan_development_cycles() {
        let on = Day::from_ymd(2026, 3, 1).unwrap();
        let gains = [0, 1, 2].map(|room| {
            let mut player = loanee();
            player.ovr = crate::player_rating::natural_ovr(&player).round() as u8;
            player.potential = player.ovr + room;
            apply_loan_development(&mut player, 500, on, 900, 10).2
        });
        assert_eq!(gains, [0, 3, 6]);
    }
}

#[cfg(test)]
mod acceptance_tests {
    use super::super::tests::{
        acceptance_game, assert_acceptance_notice, incoming_loan, incoming_transfer,
    };
    use super::*;

    fn assert_loan(game: &Game, deferred: bool, option: Option<u64>, contribution: u8) {
        let message = assert_acceptance_notice(
            game,
            if option.is_some() {
                "be.msg.loanAgreed.bodyWithOption"
            } else {
                "be.msg.loanAgreed.bodyNoOption"
            },
            if deferred { "2026-07-02" } else { "2026-01-12" },
        );
        assert_eq!(message.i18n_params["end"], "2026-12-20");
        assert_eq!(
            message.i18n_params["contribution"],
            contribution.to_string()
        );
        if let Some(fee) = option {
            assert_eq!(message.i18n_params["fee"], fee.to_string());
        } else {
            assert!(!message.i18n_params.contains_key("fee"));
        }
        assert_eq!(game.players[0].active_loan.is_some(), !deferred);
    }
    fn bid(deferred: bool) {
        let mut game = acceptance_game("team2", deferred);
        assert_eq!(
            make_loan_offer(
                &mut game,
                "player-award",
                "2026-12-20",
                100,
                Some(2_000_001)
            )
            .unwrap()
            .decision,
            LoanOfferDecision::Accepted
        );
        assert_loan(&game, deferred, Some(2_000_001), 100);
    }
    /// Given a loan-listed player, when an immediate loan bid is accepted, then the buyer receives all agreed terms.
    #[test]
    fn an_immediate_loan_bid_notifies_the_borrower() {
        bid(false);
    }
    /// Given a closed window, when a loan bid is accepted, then the borrower receives the future start date.
    #[test]
    fn a_deferred_loan_bid_notifies_the_borrower() {
        bid(true);
    }
    /// Given the user's player with a transfer bid and a loan bid both open, the window closed;
    /// when the user agrees the sale and then accepts the loan; then the loan is refused and
    /// the sale stays agreed (#1205: the loan was agreed too, and on opening day it wiped out
    /// the sale).
    #[test]
    fn a_loan_cannot_be_accepted_on_a_player_already_sold_for_the_window() {
        let mut game = acceptance_game("team1", true);
        let sale = incoming_transfer(&mut game);
        let loan = incoming_loan(&mut game);
        crate::transfers::respond_to_offer(&mut game, "player-award", &sale, true).unwrap();

        let result = respond_to_loan_offer(&mut game, "player-award", &loan, true);

        assert_eq!(
            result,
            Err("be.error.transfers.playerAlreadySold".to_string())
        );
        let player = &game.players[0];
        assert_eq!(
            player.transfer_offers[0].status,
            domain::player::TransferOfferStatus::PendingRegistration
        );
        assert_eq!(
            player.loan_offers[0].status,
            domain::player::LoanOfferStatus::Pending
        );
    }

    /// Given the same agreed sale; when the user counters the loan bid instead; then the counter
    /// is refused the same way: the player has been sold.
    #[test]
    fn a_loan_counter_on_a_player_already_sold_is_refused() {
        let mut game = acceptance_game("team1", true);
        let sale = incoming_transfer(&mut game);
        let loan = incoming_loan(&mut game);
        crate::transfers::respond_to_offer(&mut game, "player-award", &sale, true).unwrap();

        let result = counter_loan_offer(&mut game, "player-award", &loan, "2026-12-20", 70, None);

        assert_eq!(
            result.map(|outcome| outcome.decision),
            Err("be.error.transfers.playerAlreadySold".to_string())
        );
    }

    /// Given another club's player whose sale to a third club is agreed for the window; when the
    /// user bids to borrow him; then the bid is refused: he has been sold.
    #[test]
    fn a_loan_bid_on_a_player_already_sold_elsewhere_is_refused() {
        let mut game = acceptance_game("team2", true);
        game.players[0].transfer_offers.push(
            serde_json::from_value(serde_json::json!({
                "id": "sold-elsewhere", "from_team_id": "team3", "fee": 800_000,
                "wage_offered": 0, "status": "PendingRegistration", "date": "2026-01-10",
                "registration_date": "2026-07-02"
            }))
            .unwrap(),
        );

        let result = make_loan_offer(&mut game, "player-award", "2026-12-20", 60, None);

        assert_eq!(
            result.map(|_| ()),
            Err("be.error.transfers.playerAlreadySold".to_string())
        );
    }

    fn incoming(deferred: bool, counter: bool) {
        let mut game = acceptance_game("team1", deferred);
        let id = incoming_loan(&mut game);
        if counter {
            assert_eq!(
                counter_loan_offer(&mut game, "player-award", &id, "2026-12-20", 70, None)
                    .unwrap()
                    .decision,
                LoanOfferDecision::Accepted
            );
        } else {
            respond_to_loan_offer(&mut game, "player-award", &id, true).unwrap();
        }
        assert_loan(
            &game,
            deferred,
            if counter { None } else { Some(600_000) },
            if counter { 70 } else { 60 },
        );
        assert_eq!(game.messages[0].i18n_params["borrower"], "Beta FC");
    }
    /// Given an incoming loan, when accepted immediately, then the parent club receives its terms.
    #[test]
    fn accepting_an_immediate_loan_notifies_the_parent() {
        incoming(false, false);
    }
    /// Given an incoming loan in a closed window, when accepted, then the parent receives the future start date.
    #[test]
    fn accepting_a_deferred_loan_notifies_the_parent() {
        incoming(true, false);
    }
    /// Given an incoming loan with an option, when an immediate counter drops it, then the notice says no option.
    #[test]
    fn an_immediate_loan_counter_reports_the_dropped_option() {
        incoming(false, true);
    }
    /// Given a closed window, when a loan counter drops the option, then the notice shows final terms and start date.
    #[test]
    fn a_deferred_loan_counter_reports_the_dropped_option() {
        incoming(true, true);
    }
    /// Given an incoming loan, when a counter changes the end date and option fee, then the notice uses those final terms.
    #[test]
    fn an_accepted_loan_counter_reports_the_final_end_date_and_option() {
        let mut game = acceptance_game("team1", true);
        let id = incoming_loan(&mut game);
        assert_eq!(
            counter_loan_offer(
                &mut game,
                "player-award",
                &id,
                "2026-11-20",
                70,
                Some(650_001)
            )
            .unwrap()
            .decision,
            LoanOfferDecision::Accepted
        );
        let message =
            assert_acceptance_notice(&game, "be.msg.loanAgreed.bodyWithOption", "2026-07-02");
        assert_eq!(message.i18n_params["end"], "2026-11-20");
        assert_eq!(message.i18n_params["contribution"], "70");
        assert_eq!(message.i18n_params["fee"], "650001");
    }

    /// Given an incoming loan, when declined, then no agreement notice is sent.
    #[test]
    fn a_declined_loan_sends_no_agreement_notice() {
        let mut game = acceptance_game("team1", false);
        let id = incoming_loan(&mut game);
        respond_to_loan_offer(&mut game, "player-award", &id, false).unwrap();
        assert!(game.messages.is_empty());
    }
    /// Given insufficient contribution, when a loan bid is rejected, then no agreement notice is sent.
    #[test]
    fn a_rejected_loan_bid_sends_no_agreement_notice() {
        let mut game = acceptance_game("team2", false);
        assert_eq!(
            make_loan_offer(&mut game, "player-award", "2026-12-20", 0, None)
                .unwrap()
                .decision,
            LoanOfferDecision::Rejected
        );
        assert!(game.messages.is_empty());
    }
    /// Given a counter above the accepted wage ceiling, when talks continue, then no agreement notice is sent.
    #[test]
    fn a_loan_counter_that_keeps_talking_sends_no_agreement_notice() {
        let mut game = acceptance_game("team1", false);
        game.players[0].ovr = 65;
        game.players[0].date_of_birth = "2000-01-01".into();
        let id = incoming_loan(&mut game);
        assert_eq!(
            counter_loan_offer(&mut game, "player-award", &id, "2026-12-20", 90, None)
                .unwrap()
                .decision,
            LoanOfferDecision::CounterOffer
        );
        assert!(game.messages.is_empty());
    }

    /// Given a buy option beyond the borrower ceiling, when the counter is rejected, then no agreement notice is sent.
    #[test]
    fn a_rejected_loan_counter_sends_no_agreement_notice() {
        let mut game = acceptance_game("team1", false);
        let id = incoming_loan(&mut game);
        assert_eq!(
            counter_loan_offer(
                &mut game,
                "player-award",
                &id,
                "2026-12-20",
                70,
                Some(10_000_000)
            )
            .unwrap()
            .decision,
            LoanOfferDecision::Rejected
        );
        assert!(game.messages.is_empty());
    }

    /// Given unchanged loan terms, when countered, then the refusal sends no agreement notice.
    #[test]
    fn an_invalid_loan_counter_sends_no_agreement_notice() {
        let mut game = acceptance_game("team1", false);
        let id = incoming_loan(&mut game);
        assert!(
            counter_loan_offer(
                &mut game,
                "player-award",
                &id,
                "2026-12-20",
                60,
                Some(600_000)
            )
            .is_err()
        );
        assert!(game.messages.is_empty());
    }
    /// Given accepted loan terms, when the route is called again, then the stale offer adds no second notice.
    #[test]
    fn accepting_a_loan_twice_sends_one_notice() {
        let mut game = acceptance_game("team1", false);
        let id = incoming_loan(&mut game);
        respond_to_loan_offer(&mut game, "player-award", &id, true).unwrap();
        assert!(respond_to_loan_offer(&mut game, "player-award", &id, true).is_err());
        assert_loan(&game, false, Some(600_000), 60);
    }
}
