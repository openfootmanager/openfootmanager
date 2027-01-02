//! Carrying out a transfer or a loan once its terms are agreed.
//!
//! The negotiation that reaches those terms is still in the parent module. By
//! the time anything here runs the deal is settled, and these functions only
//! move the player, the money and the paperwork.

use super::*;

pub(super) fn round_transfer_fee(value: u64) -> u64 {
    if value == 0 {
        return 0;
    }

    value.div_ceil(50_000) * 50_000
}

pub(super) fn build_transfer_feedback(
    headline_key: &str,
    detail_key: &str,
    mood: NegotiationMood,
    tension: u8,
    patience: u8,
    round: u8,
    params: &[(&str, String)],
) -> NegotiationFeedback {
    NegotiationFeedback {
        mood,
        headline_key: headline_key.to_string(),
        detail_key: Some(detail_key.to_string()),
        tension,
        patience,
        round,
        params: params
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect(),
    }
}

// The eight parameters are the agreed loan terms, and every caller has them as
// separate values already — validated field by field during negotiation, or
// read off a `LoanOffer`. Bundling them into a terms struct here would only
// move the assembly to the call sites. It becomes worth doing if `LoanOffer`
// ever grows a shared terms type the negotiation code can pass straight
// through.
#[allow(clippy::too_many_arguments)]
pub(super) fn execute_loan(
    game: &mut Game,
    player_id: &str,
    parent_team_id: &str,
    loan_team_id: &str,
    start_date: &str,
    end_date: &str,
    wage_contribution_pct: u8,
    buy_option_fee: Option<u64>,
) -> Result<(), String> {
    if parent_team_id == loan_team_id {
        return Err(ERR_CANNOT_BID_ON_OWN_PLAYER.into());
    }
    // First, before anything moves: an agreement struck while the club had
    // players to spare can fall due after it has lost some.
    crate::squad_floor::ensure_departure_keeps_floor(game, player_id)?;

    let player_snapshot = game
        .players
        .iter()
        .find(|player| player.id == player_id)
        .cloned()
        .ok_or("be.error.playerNotFound")?;
    if player_snapshot.active_loan.is_some() {
        return Err(ERR_PLAYER_ALREADY_LOANED.into());
    }

    let parent_team_name = game.team_name_or_id(parent_team_id);
    let loan_team_name = game.team_name_or_id(loan_team_id);

    let resolved_jersey_number = game
        .teams
        .iter()
        .find(|team| team.id == loan_team_id)
        .and_then(|team| crate::roster::resolve_jersey_for(game, &player_snapshot, team));

    for team in &mut game.teams {
        team.remove_player_references(player_id);
    }

    let player = game
        .players
        .iter_mut()
        .find(|player| player.id == player_id)
        .ok_or("be.error.playerNotFound")?;

    player.team_id = Some(loan_team_id.to_string());
    player.jersey_number = resolved_jersey_number;
    player.transfer_listed = false;
    player.loan_listed = false;
    player.active_loan = Some(ActiveLoan {
        parent_team_id: parent_team_id.to_string(),
        loan_team_id: loan_team_id.to_string(),
        start_date: start_date.to_string(),
        end_date: end_date.to_string(),
        wage_contribution_pct,
        buy_option_fee,
        previous_seasons_minutes: 0,
        previous_seasons_appearances: 0,
        loan_start_minutes: player.stats.minutes_played,
        loan_start_appearances: player.stats.appearances,
        development_reported_minutes: player.stats.minutes_played,
        development_reported_appearances: player.stats.appearances,
    });
    // A loan is a movement, not a contract: he stays on his parent club's agreement.
    record_movement(
        player,
        PlayerMovementEntry {
            from_team_id: Some(parent_team_id.to_string()),
            from_team_name: Some(parent_team_name.clone()),
            to_team_id: Some(loan_team_id.to_string()),
            to_team_name: Some(loan_team_name.clone()),
            loan_end_date: Some(end_date.to_string()),
            ..PlayerMovementEntry::new(start_date, PlayerMovementKind::LoanStart)
        },
    );

    close_open_offers_after_loan(player, &game.clock.today().to_iso());

    let article_id = format!(
        "loan_news_{}_{}_{}_{}",
        player_id, parent_team_id, loan_team_id, start_date
    );
    if !game.news.iter().any(|article| article.id == article_id) {
        game.news.push(crate::news::loan_move_article(
            &article_id,
            player_id,
            &player_snapshot.full_name,
            parent_team_id,
            &parent_team_name,
            loan_team_id,
            &loan_team_name,
            end_date,
            start_date,
        ));
    }

    Ok(())
}

fn close_open_offers_after_loan(player: &mut Player, today: &str) {
    withdraw_pending_transfer_offers(player, today);
    for offer in &mut player.loan_offers {
        if matches!(
            offer.status,
            LoanOfferStatus::Pending | LoanOfferStatus::PendingRegistration
        ) {
            close_loan_offer(offer, LoanOfferStatus::Withdrawn, today);
        }
    }
}

pub(super) fn reserve_player_for_pending_loan(
    game: &mut Game,
    player_id: &str,
    accepted_offer_id: &str,
) -> Result<(), String> {
    let closed_on = game.clock.today().to_iso();
    let player = game
        .players
        .iter_mut()
        .find(|player| player.id == player_id)
        .ok_or("be.error.playerNotFound")?;

    if player.active_loan.is_some() {
        return Err(ERR_PLAYER_ALREADY_LOANED.into());
    }

    player.transfer_listed = false;
    player.loan_listed = false;
    withdraw_pending_transfer_offers(player, &closed_on);
    for offer in &mut player.loan_offers {
        if offer.id != accepted_offer_id && offer.status == LoanOfferStatus::Pending {
            super::close_loan_offer(offer, LoanOfferStatus::Withdrawn, &closed_on);
        }
    }

    Ok(())
}

pub(super) fn reserve_player_for_pending_transfer(
    game: &mut Game,
    player_id: &str,
    _accepted_offer_id: &str,
) -> Result<(), String> {
    let player = game
        .players
        .iter_mut()
        .find(|player| player.id == player_id)
        .ok_or("be.error.playerNotFound")?;

    if player_has_active_or_pending_loan(player) {
        return Err(ERR_PLAYER_ALREADY_LOANED.into());
    }

    Ok(())
}

pub(super) fn transfer_buyer_can_register(game: &Game, buyer_team_id: &str, fee: u64) -> bool {
    game.teams
        .iter()
        .find(|team| team.id == buyer_team_id)
        .is_some_and(|team| {
            can_afford_fee(team, fee, 0, settled_transfer_spend(game, buyer_team_id))
        })
}

pub(super) fn ensure_transfer_cash_postable(
    game: &Game,
    buyer_id: &str,
    seller_id: &str,
    fee: u64,
) -> Result<(), String> {
    let fee_i64 = i64::try_from(fee).map_err(|_| "be.error.finance.amountOverflow".to_string())?;
    let date = game.clock.today();
    crate::finances::validate_posts(
        game,
        &[
            crate::finances::PostRequest::new(
                buyer_id,
                -fee_i64,
                crate::finances::CashKind::TransferFeeOut,
                date,
            ),
            crate::finances::PostRequest::new(
                seller_id,
                fee_i64,
                crate::finances::CashKind::TransferFeeIn,
                date,
            ),
        ],
    )
}

/// The contract a club would give a player it buys: the buying club, his wage and the
/// day it ends. Its standard terms, the ones a renewal is judged by. The board has not
/// been asked: [`buyers_contract_terms`] asks it.
pub(super) fn buyers_standard_terms(
    game: &Game,
    player: &Player,
    buyer_team_id: &str,
    offered_wage: u32,
) -> Result<(Team, u32, Day), String> {
    let buyer = game
        .teams
        .iter()
        .find(|team| team.id == buyer_team_id)
        .cloned()
        .ok_or("be.error.teamNotFound")?;
    // A bid that named a wage keeps it; a bid that named none (0) gets the wage
    // the player would expect from this club on the day the terms are asked.
    let (wage, end) = standard_contract_terms(player, &buyer, game.clock.today(), offered_wage)
        .ok_or(ERR_UNABLE_TO_CALCULATE_CONTRACT_END_DATE)?;
    Ok((buyer, wage, end))
}

/// The wage an agreement with `buyer_team_id` should freeze: the buyer's standard
/// terms on the day talks close. Zero if those terms cannot be worked out.
pub(super) fn purchase_agreement_wage(game: &Game, player_id: &str, buyer_team_id: &str) -> u32 {
    game.players
        .iter()
        .find(|player| player.id == player_id)
        .and_then(|player| buyers_standard_terms(game, player, buyer_team_id, 0).ok())
        .map(|(_, wage, _)| wage)
        .unwrap_or(0)
}

/// Freeze `wage` onto an agreed offer so delayed registration does not recompute
/// it. A non-zero wage already on the offer is left alone.
pub(super) fn stamp_offer_wage(offer: &mut domain::player::TransferOffer, wage: u32) {
    if offer.wage_offered == 0 {
        offer.wage_offered = wage;
    }
}

pub(super) fn wage_on_offer(game: &Game, player_id: &str, offer_id: &str) -> u32 {
    game.players
        .iter()
        .find(|player| player.id == player_id)
        .and_then(|player| {
            player
                .transfer_offers
                .iter()
                .find(|offer| offer.id == offer_id)
        })
        .map(|offer| offer.wage_offered)
        .unwrap_or(0)
}

/// Whether the board would let `buyer` pay `player` his standard wage, for the sweep
/// that asks it of many players for one buyer: the buyer's bill and senior counts come
/// in already worked out, so nothing here scans the world.
pub(super) fn buyer_can_pay_standard_wage(
    player: &Player,
    buyer: &Team,
    facts: &BuyerWageFacts,
    today: Day,
) -> bool {
    standard_contract_terms(player, buyer, today, 0)
        .is_some_and(|(wage, _)| facts.purchase_verdict(buyer, player, wage).permits())
}

/// [`buyers_standard_terms`], if the board lets the buyer pay them, through the one
/// wage rule. `Err` is the board's refusal, in the same words a renewal gets.
pub(super) fn buyers_contract_terms(
    game: &Game,
    player: &Player,
    buyer_team_id: &str,
    offered_wage: u32,
) -> Result<(Team, u32, Day), String> {
    let (buyer, wage, end) = buyers_standard_terms(game, player, buyer_team_id, offered_wage)?;
    if !purchase_wage_policy_verdict(game, &buyer, player, wage).permits() {
        return Err(renewal_wage_policy_error_message(&buyer));
    }
    Ok((buyer, wage, end))
}

/// Whether `buyer_team_id` could be given the contract it would need to buy this
/// player. For the checks made before a deal is agreed, so that refusing afterwards
/// cannot leave one agreed with the player still at his club.
pub(super) fn ensure_buyer_can_pay_standard_wage(
    game: &Game,
    player_id: &str,
    buyer_team_id: &str,
) -> Result<(), String> {
    let player = game
        .players
        .iter()
        .find(|player| player.id == player_id)
        .ok_or("be.error.playerNotFound")?;
    buyers_contract_terms(game, player, buyer_team_id, 0).map(|_| ())
}

/// Transfer a player between teams, adjusting finances.
/// `offered_wage` is the executing agreement's wage; 0 means standard terms on this day.
pub(super) fn execute_transfer(
    game: &mut Game,
    player_id: &str,
    to_team_id: &str,
    from_team_id: &str,
    fee: u64,
    offered_wage: u32,
) -> Result<(), String> {
    // First, before anything moves: an agreement struck while the club had
    // players to spare can fall due after it has lost some.
    crate::squad_floor::ensure_departure_keeps_floor(game, player_id)?;
    let player_snapshot = game
        .players
        .iter()
        .find(|player| player.id == player_id)
        .cloned()
        .ok_or("be.error.playerNotFound")?;

    if player_has_active_or_pending_loan(&player_snapshot) {
        return Err(ERR_PLAYER_ALREADY_LOANED.into());
    }

    let from_team_name = game.team_name_or_id(from_team_id);
    let to_team_name = game.team_name_or_id(to_team_id);
    let today = game.clock.today().to_iso();
    let departing_starter_ids: Vec<String> = game
        .teams
        .iter()
        .find(|team| team.id == from_team_id)
        .filter(|team| team.starting_xi_ids.iter().any(|id| id == player_id))
        .map(|team| {
            team.starting_xi_ids
                .iter()
                .filter(|id| id.as_str() != player_id)
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    let resolved_jersey_number = game
        .teams
        .iter()
        .find(|team| team.id == to_team_id)
        .and_then(|team| crate::roster::resolve_jersey_for(game, &player_snapshot, team));

    // The buyer's terms, and the board's say on them, settled before any money moves so
    // that a refusal here cannot leave a half-done transfer.
    let (buying_team, new_wage, new_contract_end) =
        buyers_contract_terms(game, &player_snapshot, to_team_id, offered_wage)?;

    let fee_i64 = i64::try_from(fee).map_err(|_| "be.error.finance.amountOverflow".to_string())?;
    let date = game.clock.today();
    // Cash only. The season limit stays put: spent is these TransferFee posts.
    crate::finances::post_all(
        game,
        &[
            crate::finances::PostRequest::new(
                to_team_id,
                -fee_i64,
                crate::finances::CashKind::TransferFeeOut,
                date,
            ),
            crate::finances::PostRequest::new(
                from_team_id,
                fee_i64,
                crate::finances::CashKind::TransferFeeIn,
                date,
            ),
        ],
    )?;

    // Move player
    if let Some(p) = game.players.iter_mut().find(|p| p.id == player_id) {
        p.team_id = Some(to_team_id.to_string());
        p.jersey_number = resolved_jersey_number;
        p.transfer_listed = false;
        p.loan_listed = false;
        // Joining a club is signing with it: a new contract on the buyer's terms from
        // the day the move happens. Nothing of the seller's contract is carried over.
        record_movement(
            p,
            PlayerMovementEntry {
                from_team_id: Some(from_team_id.to_string()),
                from_team_name: Some(from_team_name.clone()),
                fee: Some(fee),
                ..contract_entry(
                    PlayerMovementKind::PermanentTransfer,
                    date,
                    &buying_team,
                    contract_record(date, new_contract_end, new_wage, ContractSource::Transfer),
                )
            },
        );
    }

    if !departing_starter_ids.is_empty() {
        for player in &mut game.players {
            if player.team_id.as_deref() == Some(from_team_id)
                && departing_starter_ids.iter().any(|id| id == &player.id)
            {
                player.morale = (i16::from(player.morale) - 4).clamp(0, 100) as u8;
            }
        }
    }

    if let Some(t) = game.teams.iter_mut().find(|t| t.id == to_team_id)
        && let Some(pos) = t.starting_xi_ids.iter().position(|id| id == player_id)
    {
        t.starting_xi_ids.remove(pos);
    }

    if let Some(t) = game.teams.iter_mut().find(|t| t.id == from_team_id) {
        // A departing player gives up every role, not just his place in the XI. Trimming the XI by
        // hand here used to leave him as the old club's captain and penalty taker.
        t.remove_player_references(player_id);
    }

    if should_generate_major_transfer_news(&player_snapshot, fee) {
        let article_id = format!(
            "transfer_news_{}_{}_{}_{}",
            player_id, from_team_id, to_team_id, today
        );
        if !game.news.iter().any(|article| article.id == article_id) {
            game.news.push(crate::news::major_transfer_article(
                &article_id,
                player_id,
                &player_snapshot.full_name,
                from_team_id,
                &from_team_name,
                to_team_id,
                &to_team_name,
                fee,
                &today,
            ));
        }
    }

    // Route through the competition log rather than writing straight to `game.league`.
    // `Game::sync_legacy_league` replaces that field with a clone of a competition, so a record
    // written only there is discarded the next time it runs, not merely misfiled. The loan
    // buy-option path has always gone through here.
    log_completed_transfer(
        game,
        CompletedTransfer {
            date: today,
            from_team_id: from_team_id.to_string(),
            to_team_id: to_team_id.to_string(),
            player_id: player_id.to_string(),
            fee,
        },
    );

    Ok(())
}

/// Closes the talks still open on a player who has just been sold: every other pending bid and
/// every pending loan request, whoever made them, are withdrawn today. Every sale goes through
/// here, the AI market's as well as the user's (#1251): left open, they went on with the old club
/// over a player who is no longer theirs. `accepted_offer_id` is the bid the sale came from, when
/// it came from one.
///
/// When that ends talks the user had opened (a bid, or a loan request) and another club is the
/// buyer, the user gets one letter for the sale naming that club and its fee (#1256). A sale's fee
/// is public: it is in the transfer log the news reads. The user's own purchase sends none.
pub(super) fn close_open_offers_after_sale(
    game: &mut Game,
    player_id: &str,
    buyer_team_id: &str,
    fee: u64,
    accepted_offer_id: Option<&str>,
) -> Result<(), String> {
    let today = game.clock.today().to_iso();
    let user_club_id = game.manager.team_id.clone();
    let made_by_the_user = |team_id: &str| user_club_id.as_deref() == Some(team_id);
    let buyer_name = game.team_name_or_id(buyer_team_id);
    let player = game
        .players
        .iter_mut()
        .find(|player| player.id == player_id)
        .ok_or("be.error.playerNotFound")?;

    let mut user_talks_ended = false;
    for offer in &mut player.transfer_offers {
        if Some(offer.id.as_str()) != accepted_offer_id
            && offer.status == TransferOfferStatus::Pending
        {
            user_talks_ended |= made_by_the_user(&offer.from_team_id);
            close_transfer_offer(offer, TransferOfferStatus::Withdrawn, &today);
        }
    }

    for offer in &mut player.loan_offers {
        if offer.status == LoanOfferStatus::Pending {
            user_talks_ended |= made_by_the_user(&offer.from_team_id);
            close_loan_offer(offer, LoanOfferStatus::Withdrawn, &today);
        }
    }

    if user_talks_ended && !made_by_the_user(buyer_team_id) {
        let letter = crate::messages::talks_closed_by_sale_message(
            player,
            buyer_team_id,
            &buyer_name,
            fee,
            &today,
        );
        crate::inbox::emit(game, letter);
    }

    Ok(())
}
pub(super) fn competition_contains_team(
    competition: &domain::league::League,
    team_id: &str,
) -> bool {
    competition
        .participant_ids
        .iter()
        .any(|participant_id| participant_id == team_id)
        || competition
            .standings
            .iter()
            .any(|entry| entry.team_id == team_id)
}
/// Files a completed move in exactly one competition's transfer log, which is what the save and
/// the transfer screens read. `game.league` is a mirror rebuilt from `game.competitions`, so it is
/// the last resort and only serves a legacy save that has no competitions yet.
pub(super) fn log_completed_transfer(game: &mut Game, transfer: CompletedTransfer) {
    // A deal the user's club is part of goes in the user's own competition, because that is the one
    // `sync_legacy_league` copies into `game.league` — the only transfer log the news roundup and
    // the world transfer tab read. Picking by club order instead lets the two disagree: a sale to
    // another division files under the buyer, and a club playing a cup listed before its league
    // files under the cup. Either way the record exists and nothing ever shows it.
    let user_is_involved =
        game.manager.team_id.as_deref().is_some_and(|team_id| {
            team_id == transfer.from_team_id || team_id == transfer.to_team_id
        });

    let target_competition_index = user_is_involved
        .then(|| game.user_competition_index())
        .flatten()
        .or_else(|| {
            game.competitions.iter().position(|competition| {
                competition_contains_team(competition, &transfer.to_team_id)
            })
        })
        .or_else(|| {
            game.competitions.iter().position(|competition| {
                competition_contains_team(competition, &transfer.from_team_id)
            })
        })
        // Neither club plays anywhere the world knows about. Any competition keeps the record;
        // `game.league` does not, so reaching for it here would lose the move on the next sync.
        .or_else(|| (!game.competitions.is_empty()).then_some(0));

    if let Some(index) = target_competition_index {
        game.competitions[index].transfer_log.push(transfer);
        game.sync_legacy_league();
    } else if let Some(league) = &mut game.league {
        league.transfer_log.push(transfer);
    }
}
pub(super) fn should_generate_major_transfer_news(
    player: &domain::player::Player,
    fee: u64,
) -> bool {
    fee >= 1_000_000 || player.market_value >= 1_000_000
}
type DueTransferRegistration = (String, String, String, u64, u32);

fn due_transfer_registrations(
    game: &Game,
    current_date: Day,
    window_is_open: bool,
) -> Vec<DueTransferRegistration> {
    game.players
        .iter()
        .flat_map(|player| {
            player.transfer_offers.iter().filter_map(|offer| {
                if offer.status != TransferOfferStatus::PendingRegistration {
                    return None;
                }

                let registration_date = offer.registration_date.as_deref()?;
                let registration_date = Day::parse_lenient(registration_date)?;
                if registration_date > current_date
                    || (!window_is_open && registration_date == current_date)
                {
                    return None;
                }

                Some((
                    player.id.clone(),
                    offer.id.clone(),
                    offer.from_team_id.clone(),
                    offer.fee,
                    offer.wage_offered,
                ))
            })
        })
        .collect()
}
pub fn process_pending_transfer_registrations(game: &mut Game) {
    let window_is_open = transfer_window_is_open(game);
    let current_date = game.clock.today();
    let today = current_date.to_iso();
    let user_team_id = game.manager.team_id.clone();
    let due_registrations = due_transfer_registrations(game, current_date, window_is_open);

    for (player_id, offer_id, buyer_team_id, fee, offered_wage) in due_registrations {
        let player_snapshot = game
            .players
            .iter()
            .find(|player| player.id == player_id)
            .cloned();
        let from_team_id = player_snapshot.as_ref().and_then(|player| {
            player
                .team_id
                .as_deref()
                .filter(|team_id| *team_id != buyer_team_id)
                .map(str::to_string)
        });
        use domain::player::TransferRegistrationFailureReason as Failure;
        let registration_result = (|| {
            // A missed window is a registration failure too: it must carry the same saved
            // reason and user notice as other failures, not silently release the commitment.
            if !window_is_open {
                return Err(Failure::RegistrationBlocked);
            }

            let player = player_snapshot.as_ref().ok_or(Failure::PlayerUnavailable)?;
            if player_has_active_or_pending_loan(player) {
                return Err(Failure::LoanConflict);
            }
            let from_team_id = from_team_id.as_deref().ok_or(Failure::PlayerUnavailable)?;
            // The fee is already committed: paying it reduces the gross budget and the
            // reservation equally, so it must not be subtracted a second time here.
            if !transfer_buyer_can_register(game, &buyer_team_id, fee) {
                return Err(Failure::InsufficientFunds);
            }
            execute_transfer(
                game,
                &player_id,
                &buyer_team_id,
                from_team_id,
                fee,
                offered_wage,
            )
            .map_err(|_| Failure::RegistrationBlocked)?;
            close_open_offers_after_sale(game, &player_id, &buyer_team_id, fee, Some(&offer_id))
                .map_err(|_| Failure::RegistrationBlocked)
        })();
        let failure_reason = registration_result.err();
        let executed = failure_reason.is_none();

        if let Some(player) = game
            .players
            .iter_mut()
            .find(|player| player.id == player_id)
            && let Some(offer) = player
                .transfer_offers
                .iter_mut()
                .find(|offer| offer.id == offer_id)
        {
            if executed {
                offer.status = TransferOfferStatus::Accepted;
                offer.registration_date = Some(today.clone());
                offer.registration_failure_reason = None;
                offer.suggested_counter_fee = None;
            } else {
                // The agreement lapsed months after it was struck, so retention has to run from
                // the withdrawal rather than from an arrival date already outside the window.
                close_transfer_offer(offer, TransferOfferStatus::Withdrawn, &today);
                offer.registration_failure_reason = failure_reason;
            }
        }
        if executed && let Some(seller_team_id) = from_team_id.as_deref() {
            notify_transfer_agreement(game, &player_id, &offer_id, seller_team_id);
        }

        if let Some(reason) = failure_reason
            && let Some(player) = player_snapshot.as_ref()
            && let Some(offer) = player
                .transfer_offers
                .iter()
                .find(|offer| offer.id == offer_id)
            && let Some(user_club_id) = user_team_id.as_deref()
            && (user_club_id == buyer_team_id || Some(user_club_id) == player.contract_club_id())
        {
            let message = crate::messages::transfer_registration_failed_message(
                offer,
                player,
                user_club_id,
                &game.team_name_or_id(&buyer_team_id),
                reason,
                &today,
                &today,
            );
            crate::inbox::emit(game, message);
        }
    }
}

/// When an agreed loan starts, then the player, the offer, the lender, the borrower, the last day, the
/// borrower's share of the wage and the fee of the option to buy.
type DueLoanRegistration = (Day, String, String, String, String, String, u8, Option<u64>);

/// The agreed loans that have started, the earliest first and those of one day by the player's id:
/// where a borrower can pay only one of two, the order decides which it gets.
fn due_loan_registrations(game: &Game, current_date: Day) -> Vec<DueLoanRegistration> {
    let mut due: Vec<DueLoanRegistration> = game
        .players
        .iter()
        .flat_map(|player| {
            player.loan_offers.iter().filter_map(|offer| {
                if offer.status != LoanOfferStatus::PendingRegistration {
                    return None;
                }

                let start_date = Day::parse_lenient(&offer.start_date)?;
                if start_date > current_date {
                    return None;
                }

                Some((
                    start_date,
                    player.id.clone(),
                    offer.id.clone(),
                    offer.parent_team_id.clone(),
                    offer.from_team_id.clone(),
                    offer.end_date.clone(),
                    offer.wage_contribution_pct,
                    offer.buy_option_fee,
                ))
            })
        })
        .collect();
    due.sort_unstable();
    due
}

pub fn process_pending_loan_registrations(game: &mut Game) {
    if !transfer_window_is_open(game) {
        return;
    }

    let current_date = game.clock.today();
    let today = current_date.to_iso();

    for (
        _,
        player_id,
        offer_id,
        parent_team_id,
        loan_team_id,
        end_date,
        wage_contribution_pct,
        buy_option_fee,
    ) in due_loan_registrations(game, current_date)
    {
        let agreement_is_valid = game
            .players
            .iter()
            .find(|player| player.id == player_id)
            .is_some_and(|player| {
                // Every borrower, not only the user's club, as `transfer_buyer_can_register`
                // does for permanent moves: finances can sink between agreement and window.
                let borrower_can_register = validate_loan_borrower_affordability(
                    game,
                    &loan_team_id,
                    player,
                    wage_contribution_pct,
                )
                .is_ok();

                player.team_id.as_deref() == Some(&parent_team_id)
                    && player.active_loan.is_none()
                    && borrower_can_register
                    && Day::parse_lenient(&end_date).is_some_and(|loan_end_date| {
                        loan_end_date > current_date
                            && validate_loan_end_before_contract(player, loan_end_date).is_ok()
                    })
            });

        let executed = agreement_is_valid
            && execute_loan(
                game,
                &player_id,
                &parent_team_id,
                &loan_team_id,
                &today,
                &end_date,
                wage_contribution_pct,
                buy_option_fee,
            )
            .is_ok();

        if let Some(player) = game
            .players
            .iter_mut()
            .find(|player| player.id == player_id)
            && let Some(offer) = player
                .loan_offers
                .iter_mut()
                .find(|offer| offer.id == offer_id)
        {
            if executed {
                offer.status = LoanOfferStatus::Accepted;
                offer.start_date = today.clone();
                // `execute_loan` withdraws every live loan offer on the player, including this
                // one, so the agreement arrives here carrying a closure stamp it did not earn.
                offer.closed_on = None;
            } else {
                // See the permanent path above: retention runs from the withdrawal.
                close_loan_offer(offer, LoanOfferStatus::Withdrawn, &today);
            }
        }
        if !executed
            && let Some(letter) =
                failed_loan_registration_letter(game, &player_id, &offer_id, &today)
        {
            crate::inbox::emit(game, letter);
        }
    }
}

/// The letter for an agreed loan withdrawn on its start day, when the user lent or borrowed: the
/// permanent path's registration day tells the user, and a loan did not (#1251). Loans between two
/// other clubs are theirs.
fn failed_loan_registration_letter(
    game: &Game,
    player_id: &str,
    offer_id: &str,
    today: &str,
) -> Option<domain::message::InboxMessage> {
    let user_club_id = game.manager.team_id.as_deref()?;
    let player = game.players.iter().find(|player| player.id == player_id)?;
    let offer = player
        .loan_offers
        .iter()
        .find(|offer| offer.id == offer_id)?;
    offer.involves(user_club_id).then(|| {
        crate::messages::loan_registration_failed_message(
            offer,
            player,
            user_club_id,
            &game.team_name_or_id(&offer.parent_team_id),
            &game.team_name_or_id(&offer.from_team_id),
            crate::messages::LoanCancellation::RequirementNoLongerMet,
            today,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfers::tests::{make_game, sample_attributes};
    use domain::date::Day;
    use domain::message::InboxMessage;
    use domain::player::PlayerSeasonStats;

    fn pending_transfer_game(user_is_seller: bool) -> Game {
        pending_transfer_game_with(user_is_seller, None, "2026-01-12")
    }

    /// Given an agreed sale with two distinct league stints, when registration completes,
    /// then the transfer preserves both competitions' statistics unchanged.
    #[test]
    fn registering_a_transfer_preserves_both_league_stints() {
        let mut game = pending_transfer_game(true);
        game.clock.current_date = Day::from_ymd(2026, 1, 12).unwrap().noon();
        let expected = serde_json::json!({
            "division-a": PlayerSeasonStats { goals: 10, clean_sheets: 2, appearances: 12, ..Default::default() },
            "division-b": PlayerSeasonStats { goals: 2, appearances: 4, ..Default::default() }
        });
        let mut value = serde_json::to_value(&game.players[0]).unwrap();
        value["league_stats_by_competition"] = expected.clone();
        game.players[0] = serde_json::from_value(value).unwrap();

        process_pending_transfer_registrations(&mut game);

        assert_eq!(game.players[0].team_id.as_deref(), Some("team2"));
        assert_eq!(
            serde_json::to_value(&game.players[0]).unwrap()["league_stats_by_competition"],
            expected
        );
    }

    /// Given an agreed sale of a player with 12 appearances, 3 goals and 1 assist at the seller
    /// When registration completes
    /// Then the seller's stint holds those 12, 3 and 1: the season so far is the seller's, not the
    ///      buyer's.
    #[test]
    fn a_completed_sale_closes_the_sellers_stint() {
        let mut game = pending_transfer_game(true);
        game.clock.current_date = Day::from_ymd(2026, 1, 12).unwrap().noon();
        game.players[0].stats.appearances = 12;
        game.players[0].stats.goals = 3;
        game.players[0].stats.assists = 1;

        process_pending_transfer_registrations(&mut game);

        let stints = &game.players[0].season_stints;
        assert_eq!(stints.closed.len(), 1);
        assert_eq!(stints.closed[0].team_id, "team1");
        assert_eq!(
            (
                stints.closed[0].tally.appearances,
                stints.closed[0].tally.goals,
                stints.closed[0].tally.assists
            ),
            (12, 3, 1)
        );
        assert_eq!(stints.stats_at_arrival.appearances, 12);
    }

    /// An agreed transfer of `game.players[0]` awaiting registration on `registration_date`,
    /// his contract ending on `contract_end` when given.
    fn pending_transfer_game_with(
        user_is_seller: bool,
        contract_end: Option<&str>,
        registration_date: &str,
    ) -> Game {
        let mut game = make_game();
        let seller = if user_is_seller { "team1" } else { "team2" };
        let buyer = if user_is_seller { "team2" } else { "team1" };
        game.players[0].team_id = Some(seller.to_string());
        if let Some(end) = contract_end {
            game.players[0].stage_contract_end(Some(end.to_string()));
        }
        game.players[0].adopt_legacy_contract();
        game.players[0].transfer_offers.push(
            serde_json::from_value(serde_json::json!({
                "id": "registration-offer", "from_team_id": buyer, "fee": 800_000,
                "wage_offered": 0, "status": "PendingRegistration", "date": "2025-12-01",
                "registration_date": registration_date
            }))
            .unwrap(),
        );
        for (position, count) in [
            (Position::Goalkeeper, 3),
            (Position::Defender, 5),
            (Position::Midfielder, 5),
            (Position::Forward, 3),
        ] {
            for index in 0..count {
                let id = format!("depth-{position:?}-{index}");
                let mut player = Player::new(
                    id.clone(),
                    id.clone(),
                    id,
                    "1998-01-01".to_string(),
                    "England".to_string(),
                    position.clone(),
                    sample_attributes(),
                );
                player.team_id = Some(seller.to_string());
                game.players.push(player);
            }
        }
        game
    }

    fn assert_registration_failure(game: &Game, reason: &str) {
        let offer = &game.players[0].transfer_offers[0];
        assert_eq!(offer.status, TransferOfferStatus::Withdrawn);
        assert_eq!(offer.closed_on.as_deref(), Some("2026-01-12"));
        assert_eq!(
            serde_json::to_value(offer).unwrap()["registration_failure_reason"],
            reason
        );
        let messages: Vec<_> = game
            .messages
            .iter()
            .filter(|message| {
                message.subject_key.as_deref() == Some("be.msg.transferRegistrationFailed.subject")
            })
            .collect();
        assert_eq!(messages.len(), 1);
        assert_eq!(
            messages[0].context.player_id.as_deref(),
            Some("player-award")
        );
        assert_eq!(
            messages[0].context.team_id.as_deref(),
            game.manager.team_id.as_deref()
        );
        assert_eq!(messages[0].i18n_params["player"], "Golden Boot");
        assert_eq!(
            messages[0].i18n_params.get("start").map(String::as_str),
            Some("2026-01-12")
        );
        assert_eq!(
            messages[0].i18n_params["buyer"],
            game.team_name_or_id(&offer.from_team_id)
        );
        assert!(messages[0].body_key.as_deref().unwrap().ends_with(reason));
    }

    fn registration_failures(game: &Game) -> Vec<&InboxMessage> {
        game.messages
            .iter()
            .filter(|message| {
                message.subject_key.as_deref() == Some("be.msg.transferRegistrationFailed.subject")
            })
            .collect()
    }

    /// The day an agreed transfer's player is released before its registration day, and the
    /// registration day after it.
    fn release_before_registration(user_is_seller: bool) -> Game {
        let mut game = pending_transfer_game_with(user_is_seller, Some("2026-01-12"), "2026-01-20");
        crate::contracts::process_contract_expiries(&mut game);
        game
    }

    /// Given the user's agreed purchase of an AI club's player, waiting for the window, whose
    /// contract runs out first; when the contract expires; then the user is told the transfer
    /// cannot be registered because the player is no longer available (#1202: the agreement
    /// vanished with the contract and the user heard nothing).
    #[test]
    fn an_agreed_purchase_released_before_registration_is_reported_to_the_buyer() {
        let game = release_before_registration(false);

        let failures = registration_failures(&game);
        assert_eq!(failures.len(), 1);
        assert!(
            failures[0]
                .body_key
                .as_deref()
                .unwrap()
                .ends_with("PlayerUnavailable")
        );
        assert_eq!(
            failures[0].context.player_id.as_deref(),
            Some("player-award")
        );
        assert_eq!(failures[0].context.team_id.as_deref(), Some("team1"));
        // The day the transfer was due to be registered, not the day of the release.
        assert_eq!(failures[0].i18n_params["start"], "2026-01-20");
    }

    /// Given the user's agreed sale of his own player, waiting for the window, whose contract
    /// runs out first; when the contract expires; then the user is told the sale cannot go
    /// through, beside the contract-expired letter.
    #[test]
    fn an_agreed_sale_released_before_registration_is_reported_to_the_seller() {
        let game = release_before_registration(true);

        let failures = registration_failures(&game);
        assert_eq!(failures.len(), 1);
        assert!(
            failures[0]
                .body_key
                .as_deref()
                .unwrap()
                .ends_with("PlayerUnavailable")
        );
        assert_eq!(failures[0].context.team_id.as_deref(), Some("team1"));
    }

    /// Given an agreement between two AI clubs, waiting for the window, whose player's contract
    /// runs out first; when the contract expires; then the user is told nothing: it is not his deal.
    #[test]
    fn an_agreement_between_two_other_clubs_lapses_without_a_letter_to_the_user() {
        let mut game = pending_transfer_game_with(false, Some("2026-01-12"), "2026-01-20");
        let mut third = game.teams[1].clone();
        third.id = "team3".to_string();
        third.name = "Third Club".to_string();
        game.teams.push(third);
        game.players[0].transfer_offers[0].from_team_id = "team3".to_string();

        crate::contracts::process_contract_expiries(&mut game);

        assert!(registration_failures(&game).is_empty());
    }

    /// Given the user's agreed sale of his own player, waiting for the window, and the player
    /// old enough to retire at the season's end; when the season's ageing retires him; then the
    /// user is told the sale cannot go through, as a release would tell him.
    #[test]
    fn an_agreed_sale_whose_player_retires_before_registration_is_reported_to_the_seller() {
        let mut game = pending_transfer_game_with(true, None, "2026-01-20");
        game.players[0].date_of_birth = "1980-01-01".to_string();

        let today = game.clock.today();
        crate::aging::apply_seasonal_aging(
            &mut game,
            today,
            2025,
            crate::end_of_season::RunAt::SeasonEnd,
        );

        let failures = registration_failures(&game);
        assert_eq!(failures.len(), 1);
        assert!(
            failures[0]
                .body_key
                .as_deref()
                .unwrap()
                .ends_with("PlayerUnavailable")
        );
        assert!(
            game.retired_players
                .iter()
                .any(|retiree| retiree.id == "player-award")
        );
    }

    fn loan_cancellations(game: &Game) -> Vec<&InboxMessage> {
        game.messages
            .iter()
            .filter(|message| {
                message.subject_key.as_deref() == Some("be.msg.loanRegistrationFailed.subject")
            })
            .collect()
    }

    /// `game.players[0]`, under contract to `lender` until 12 January 2026, with a loan to
    /// `borrower` agreed and waiting to start on 20 January.
    fn pending_loan_game(lender: &str, borrower: &str) -> Game {
        pending_loan_game_with(lender, borrower, "2026-01-12")
    }

    /// The same, his contract with `lender` ending on `contract_end`.
    fn pending_loan_game_with(lender: &str, borrower: &str, contract_end: &str) -> Game {
        // The fixture contracts the player to team1 (the user) or team2; only those lend here.
        assert!(lender == "team1" || lender == "team2");
        let mut game =
            pending_transfer_game_with(lender == "team1", Some(contract_end), "2026-01-20");
        game.players[0].transfer_offers.clear();
        game.players[0].loan_offers.push(
            serde_json::from_value(serde_json::json!({
                "id": "agreed-loan", "from_team_id": borrower, "parent_team_id": lender,
                "start_date": "2026-01-20", "end_date": "2026-06-30",
                "wage_contribution_pct": 60, "status": "PendingRegistration", "date": "2026-01-05"
            }))
            .unwrap(),
        );
        game
    }

    fn with_third_club(mut game: Game) -> Game {
        let mut third = game.teams[1].clone();
        third.id = "team3".to_string();
        third.name = "Third Club".to_string();
        game.teams.push(third);
        game
    }

    /// Given the user's player loaned out to an AI club, agreed and waiting for the window, whose
    /// contract runs out first; when it expires; then the user, as lender, is told the loan cannot
    /// start, naming both clubs and the day it was due (#1242: it vanished without a word).
    #[test]
    fn an_agreed_loan_out_whose_player_is_released_is_reported_to_the_lender() {
        let mut game = pending_loan_game("team1", "team2");

        crate::contracts::process_contract_expiries(&mut game);

        let letters = loan_cancellations(&game);
        assert_eq!(letters.len(), 1);
        assert_eq!(letters[0].i18n_params["start"], "2026-01-20");
        assert_eq!(
            letters[0].i18n_params["parent"],
            game.team_name_or_id("team1")
        );
        assert_eq!(
            letters[0].i18n_params["borrower"],
            game.team_name_or_id("team2")
        );
        assert_eq!(
            letters[0].context.player_id.as_deref(),
            Some("player-award")
        );
        assert!(game.players[0].loan_offers.is_empty());
    }

    /// Given an AI club's player loaned to the user, agreed and waiting; when his contract expires;
    /// then the user, as borrower, is told the loan cannot start.
    #[test]
    fn an_agreed_loan_in_whose_player_is_released_is_reported_to_the_borrower() {
        let mut game = pending_loan_game("team2", "team1");

        crate::contracts::process_contract_expiries(&mut game);

        assert_eq!(loan_cancellations(&game).len(), 1);
    }

    /// Given a loan agreed between two AI clubs; when the player's contract expires; then the user
    /// is told nothing: it is not his deal.
    #[test]
    fn a_loan_between_two_other_clubs_lapses_without_a_letter_to_the_user() {
        let mut game = with_third_club(pending_loan_game("team2", "team3"));

        crate::contracts::process_contract_expiries(&mut game);

        assert!(loan_cancellations(&game).is_empty());
    }

    /// Given the user's player loaned out and agreed, and old enough to retire at the season's end;
    /// when the season's ageing retires him; then the user is told the loan cannot start.
    #[test]
    fn an_agreed_loan_whose_player_retires_is_reported_to_the_lender() {
        let mut game = pending_loan_game("team1", "team2");
        game.players[0].date_of_birth = "1980-01-01".to_string();

        let today = game.clock.today();
        crate::aging::apply_seasonal_aging(
            &mut game,
            today,
            2025,
            crate::end_of_season::RunAt::SeasonEnd,
        );

        assert_eq!(loan_cancellations(&game).len(), 1);
    }

    /// The loan agreed in `pending_loan_game_with` on its start day, 20 January, the player still
    /// under contract to `lender` for two more seasons, and `borrower` with no room left for his
    /// share of the wage: the one requirement of the registration day that no longer holds.
    fn loan_due_with_a_borrower_out_of_wage_room(lender: &str, borrower: &str) -> Game {
        let mut game = with_third_club(pending_loan_game_with(lender, borrower, "2028-06-30"));
        game.clock = crate::clock::GameClock::new(Day::from_ymd(2026, 1, 20).unwrap().noon());
        game.teams
            .iter_mut()
            .find(|team| team.id == borrower)
            .unwrap()
            .wage_budget = 0;
        game
    }

    fn loan_status(game: &Game) -> &LoanOfferStatus {
        &game.players[0].loan_offers[0].status
    }

    /// Given an AI club's player loaned to the user, agreed and due to start today, and the user's
    /// wage bill no longer able to take his share; when the day's registrations run; then the loan
    /// is withdrawn and the user, as borrower, is told it could not start, why, and on which day
    /// (#1251: it was withdrawn without a word).
    #[test]
    fn a_loan_in_that_fails_on_its_registration_day_is_reported_to_the_borrower() {
        let mut game = loan_due_with_a_borrower_out_of_wage_room("team2", "team1");

        process_pending_loan_registrations(&mut game);

        assert_eq!(loan_status(&game), &LoanOfferStatus::Withdrawn);
        let letters = loan_cancellations(&game);
        assert_eq!(letters.len(), 1);
        assert_eq!(
            letters[0].body_key.as_deref(),
            Some("be.msg.loanRegistrationFailed.bodyRequirementNotMet")
        );
        assert_eq!(letters[0].i18n_params["start"], "2026-01-20");
        assert_eq!(
            letters[0].i18n_params["parent"],
            game.team_name_or_id("team2")
        );
        assert_eq!(
            letters[0].i18n_params["borrower"],
            game.team_name_or_id("team1")
        );
        assert_eq!(
            letters[0].context.player_id.as_deref(),
            Some("player-award")
        );
    }

    /// The players who join a borrower in debt with room for one of two agreed loans, "another" and
    /// "player-award", each due since his day in `starts`, with the players listed one way and the other.
    fn who_joins_when_one_loan_fits(starts: [&str; 2]) -> [Vec<String>; 2] {
        let mut game = crate::transfers::tests::acceptance_game("team1", false);
        let mut paid = game.players[1].clone();
        paid.id = "paid".into();
        paid.team_id = Some("team2".into());
        paid.stage_wage(90_000);
        game.players[0].stage_wage(10_000);
        let mut another = game.players[0].clone();
        another.id = "another".into();
        game.players.extend([paid, another]);
        for (id, start) in ["another", "player-award"].into_iter().zip(starts) {
            let player = game.players.iter_mut().find(|player| player.id == id);
            player.unwrap().loan_offers.push(
                serde_json::from_value(serde_json::json!({
                    "id": format!("loan-{id}"), "from_team_id": "team2", "parent_team_id": "team1",
                    "start_date": start, "end_date": "2026-06-30", "wage_contribution_pct": 100,
                    "status": "PendingRegistration", "date": "2026-01-05"
                }))
                .unwrap(),
            );
        }
        game.teams[1].finance = -1;
        game.teams[1].wage_budget = 100_000;
        let mut reversed = game.clone();
        reversed.players.reverse();
        [game, reversed].map(|mut game| {
            process_pending_loan_registrations(&mut game);
            let borrowed = game
                .players
                .iter()
                .filter(|player| player.active_loan.is_some());
            borrowed.map(|player| player.id.clone()).collect()
        })
    }

    /// Given a borrower with room for one of two loans that start on one day,
    /// when they are registered, then the lower id joins, however the players are listed.
    #[test]
    fn of_two_loans_due_on_one_day_the_lower_id_is_registered_first() {
        let joined = who_joins_when_one_loan_fits(["2026-01-12", "2026-01-12"]);

        assert_eq!(joined, [["another"], ["another"]]);
    }

    /// Given a borrower with room for one of two loans, the one of the higher id agreed to start earlier,
    /// when both are registered, then that one joins, however the players are listed.
    #[test]
    fn the_loan_that_was_due_first_is_registered_first() {
        let joined = who_joins_when_one_loan_fits(["2026-01-12", "2026-01-10"]);

        assert_eq!(joined, [["player-award"], ["player-award"]]);
    }

    /// Given the user's player loaned out to an AI club whose wage bill can no longer take him;
    /// when the loan's registration day comes; then the user, as lender, is told it did not start.
    #[test]
    fn a_loan_out_that_fails_on_its_registration_day_is_reported_to_the_lender() {
        let mut game = loan_due_with_a_borrower_out_of_wage_room("team1", "team2");

        process_pending_loan_registrations(&mut game);

        assert_eq!(loan_status(&game), &LoanOfferStatus::Withdrawn);
        assert_eq!(game.players[0].team_id.as_deref(), Some("team1"));
        assert_eq!(loan_cancellations(&game).len(), 1);
    }

    /// Given a loan between two AI clubs that fails on its registration day; when it is withdrawn;
    /// then the user is told nothing: it is not the user's deal.
    #[test]
    fn a_loan_between_two_other_clubs_fails_without_a_letter_to_the_user() {
        let mut game = loan_due_with_a_borrower_out_of_wage_room("team2", "team3");

        process_pending_loan_registrations(&mut game);

        assert_eq!(loan_status(&game), &LoanOfferStatus::Withdrawn);
        assert!(loan_cancellations(&game).is_empty());
    }

    /// Given a loan that lapsed with the player's contract; when the letter is written; then it
    /// says the lender no longer holds him, not the registration-day wording.
    #[test]
    fn a_loan_lapsed_with_the_contract_keeps_its_own_explanation() {
        let mut game = pending_loan_game("team1", "team2");

        crate::contracts::process_contract_expiries(&mut game);

        assert_eq!(
            loan_cancellations(&game)[0].body_key.as_deref(),
            Some("be.msg.loanRegistrationFailed.body")
        );
    }

    /// Given an agreement already reported as lapsed at the release; when its registration day
    /// comes; then nothing more is sent and nothing is registered.
    #[test]
    fn a_lapsed_agreement_is_reported_once() {
        let mut game = release_before_registration(false);
        game.clock = crate::clock::GameClock::new(Day::from_ymd(2026, 1, 20).unwrap().noon());

        process_pending_transfer_registrations(&mut game);

        assert_eq!(registration_failures(&game).len(), 1);
        assert_eq!(game.players[0].team_id, None);
    }

    /// Given an agreed transfer and reduced cash, when registration is due, then the buyer gets a funds explanation without being charged.
    #[test]
    fn a_buyer_with_insufficient_cash_is_told_why_registration_failed() {
        let mut game = pending_transfer_game(false);
        game.teams[0].finance = 799_999;
        process_pending_transfer_registrations(&mut game);
        assert_registration_failure(&game, "InsufficientFunds");
        assert_eq!(game.players[0].team_id.as_deref(), Some("team2"));
        assert_eq!(game.teams[0].finance, 799_999);
        assert_eq!(game.teams[0].transfer_budget, 5_000_000);
    }

    /// Given an agreed transfer and reduced transfer budget, when registration is due, then the buyer gets a funds explanation.
    #[test]
    fn a_buyer_with_insufficient_budget_is_told_why_registration_failed() {
        let mut game = pending_transfer_game(false);
        game.teams[0].transfer_budget = 799_999;
        process_pending_transfer_registrations(&mut game);
        assert_registration_failure(&game, "InsufficientFunds");
        assert_eq!(game.teams[0].finance, 5_000_000);
        assert_eq!(game.teams[0].transfer_budget, 799_999);
    }

    /// Given competing due agreements, when the first consumes the remaining budget, then the second fails with an explicit funds reason.
    #[test]
    fn competing_registrations_explain_the_deal_that_cannot_be_funded() {
        let mut game = pending_transfer_game(false);
        let mut other = game.players[0].clone();
        other.id = "second-player".to_string();
        other.transfer_offers[0].id = "second-offer".to_string();
        game.players.push(other);
        game.teams[0].transfer_budget = 1_000_000;
        process_pending_transfer_registrations(&mut game);
        assert_eq!(
            game.players[0].transfer_offers[0].status,
            TransferOfferStatus::Accepted
        );
        assert_eq!(game.teams[0].transfer_budget, 1_000_000);
        assert_eq!(settled_transfer_spend(&game, "team1"), 800_000);
        let failed = game.players.last().unwrap();
        assert_eq!(failed.team_id.as_deref(), Some("team2"));
        assert_eq!(
            serde_json::to_value(&failed.transfer_offers[0]).unwrap()["registration_failure_reason"],
            "InsufficientFunds"
        );
        assert_eq!(
            game.messages
                .iter()
                .filter(|m| m.subject_key.as_deref()
                    == Some("be.msg.transferRegistrationFailed.subject"))
                .count(),
            1
        );
    }

    /// Given an agreed transfer and an active loan, when registration is due, then the manager gets a loan-conflict explanation.
    #[test]
    fn an_active_loan_explains_a_failed_transfer_registration() {
        let mut game = pending_transfer_game(false);
        game.players[0].active_loan = Some(ActiveLoan {
            parent_team_id: "team2".to_string(),
            loan_team_id: "team1".to_string(),
            start_date: "2026-01-01".to_string(),
            end_date: "2026-05-01".to_string(),
            wage_contribution_pct: 50,
            buy_option_fee: None,
            previous_seasons_minutes: 0,
            previous_seasons_appearances: 0,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
        game.players[0].team_id = Some("team1".to_string());
        process_pending_transfer_registrations(&mut game);
        assert_registration_failure(&game, "LoanConflict");
        assert!(game.players[0].active_loan.is_some());
    }

    /// Given an agreed transfer and a pending loan, when registration is due, then the manager gets a loan-conflict explanation.
    #[test]
    fn a_pending_loan_explains_a_failed_transfer_registration() {
        let mut game = pending_transfer_game(false);
        game.players[0].loan_offers.push(
            serde_json::from_value(serde_json::json!({
                "id":"pending-loan", "from_team_id":"team1", "parent_team_id":"team2",
                "start_date":"2026-01-12", "end_date":"2026-05-01", "wage_contribution_pct":50,
                "status":"PendingRegistration", "date":"2025-12-01"
            }))
            .unwrap(),
        );
        process_pending_transfer_registrations(&mut game);
        assert_registration_failure(&game, "LoanConflict");
    }

    /// Given a player no longer at a selling club, when registration is due, then the manager gets an availability explanation.
    #[test]
    fn an_unavailable_player_explains_a_failed_transfer_registration() {
        let mut game = pending_transfer_game(false);
        game.players[0].team_id = None;
        process_pending_transfer_registrations(&mut game);
        assert_registration_failure(&game, "PlayerUnavailable");
        assert!(game.players[0].team_id.is_none());
    }

    /// Given a seller whose squad can no longer spare the player, when execution refuses registration, then the manager is notified without a debit.
    #[test]
    fn a_final_registration_refusal_is_not_silent() {
        let mut game = pending_transfer_game(false);
        game.players.truncate(1);
        process_pending_transfer_registrations(&mut game);
        assert_registration_failure(&game, "RegistrationBlocked");
        assert_eq!(game.players[0].team_id.as_deref(), Some("team2"));
        assert_eq!(game.teams[0].finance, 5_000_000);
    }

    /// Given the user's agreed sale to an unaffordable AI buyer, when registration is due, then the seller also receives the failure explanation.
    #[test]
    fn the_user_selling_club_is_told_why_registration_failed() {
        let mut game = pending_transfer_game(true);
        game.teams[1].transfer_budget = 0;
        process_pending_transfer_registrations(&mut game);
        assert_registration_failure(&game, "InsufficientFunds");
    }

    /// Given an AI-to-AI agreement, when registration cannot be funded, then the reason is retained without messaging an unrelated manager.
    #[test]
    fn an_ai_registration_failure_keeps_its_reason_without_an_unrelated_message() {
        let mut game = pending_transfer_game(false);
        let mut unrelated_team = game.teams[0].clone();
        unrelated_team.id = "team3".to_string();
        game.teams.push(unrelated_team);
        game.manager.team_id = Some("team3".to_string());
        game.teams[0].finance = 0;
        process_pending_transfer_registrations(&mut game);
        assert_eq!(
            serde_json::to_value(&game.players[0].transfer_offers[0]).unwrap()["registration_failure_reason"],
            "InsufficientFunds"
        );
        assert!(game.messages.is_empty());
    }

    /// Given a failed agreement saved and reloaded, when registration runs again after its inbox message is deleted, then its reason survives and no duplicate is emitted.
    #[test]
    fn a_failed_registration_survives_reload_without_duplicate_notifications() {
        let mut game = pending_transfer_game(false);
        game.teams[0].finance = 0;
        process_pending_transfer_registrations(&mut game);
        assert_registration_failure(&game, "InsufficientFunds");
        game.messages.clear();
        let mut loaded: Game =
            serde_json::from_value(crate::wire::truthful_value(&game).unwrap()).unwrap();
        process_pending_transfer_registrations(&mut loaded);
        assert!(loaded.messages.is_empty());
        assert_eq!(
            serde_json::to_value(&loaded.players[0].transfer_offers[0]).unwrap()["registration_failure_reason"],
            "InsufficientFunds"
        );
    }

    /// Given an affordable agreement read from JSON without the new reason field, when registration succeeds, then no failure reason or failure notification is added.
    #[test]
    fn a_successful_registration_has_no_failure_reason() {
        let mut game = pending_transfer_game(false);
        process_pending_transfer_registrations(&mut game);
        assert_eq!(
            game.players[0].transfer_offers[0].status,
            TransferOfferStatus::Accepted
        );
        assert!(serde_json::to_value(&game.players[0].transfer_offers[0]).unwrap()["registration_failure_reason"].is_null());
        assert_eq!(game.teams[0].finance, 4_200_000);
        assert_eq!(game.messages.len(), 1);
        assert_eq!(
            game.messages[0].subject_key.as_deref(),
            Some("be.msg.transferComplete.subject")
        );
    }

    /// Given a future registration date, when today's registration sweep runs, then the agreement stays pending and no failure is reported.
    #[test]
    fn a_future_agreement_is_not_reported_as_a_registration_failure() {
        let mut game = pending_transfer_game(false);
        game.players[0].transfer_offers[0].registration_date = Some("2026-01-13".to_string());
        game.teams[0].finance = 0;
        process_pending_transfer_registrations(&mut game);
        assert_eq!(
            game.players[0].transfer_offers[0].status,
            TransferOfferStatus::PendingRegistration
        );
        assert!(game.messages.is_empty());
    }

    /// Given a closed window, when the registration sweep runs, then the agreement stays pending without a failure notice.
    #[test]
    fn a_closed_window_does_not_report_a_registration_failure() {
        let mut game = pending_transfer_game(false);
        game.season_context.transfer_window.status = TransferWindowStatus::Closed;
        game.teams[0].finance = 0;
        process_pending_transfer_registrations(&mut game);
        assert_eq!(
            game.players[0].transfer_offers[0].status,
            TransferOfferStatus::PendingRegistration
        );
        assert!(game.messages.is_empty());
    }
}

#[cfg(test)]
mod acceptance_tests {
    use super::super::tests::{acceptance_game, assert_acceptance_notice};
    use super::*;
    use domain::date::Day;
    fn due_game(user_buys: bool) -> Game {
        let mut game = acceptance_game(if user_buys { "team2" } else { "team1" }, false);
        let buyer = if user_buys { "team1" } else { "team2" };
        super::super::bids::upsert_transfer_offer(
            &mut game.players[0],
            buyer,
            600_001,
            TransferOfferStatus::PendingRegistration,
            "2025-12-12",
            None,
            1,
            None,
            Some("2026-01-12".into()),
        );
        game
    }
    fn completes(user_buys: bool) {
        let mut game = due_game(user_buys);
        process_pending_transfer_registrations(&mut game);
        let message = assert_acceptance_notice(
            &game,
            if user_buys {
                "be.msg.transferComplete.body"
            } else {
                "be.msg.transferComplete.bodySold"
            },
            "",
        );
        assert_eq!(message.i18n_params["fee"], "600001");
        assert_eq!(
            game.players[0].transfer_offers[0].status,
            TransferOfferStatus::Accepted
        );
    }
    /// Given a due purchase, when registered, then the user buyer receives one completion notice.
    #[test]
    fn a_registered_purchase_notifies_the_buyer() {
        completes(true);
    }
    /// Given a due sale, when registered, then the user seller receives one departure notice.
    #[test]
    fn a_registered_sale_notifies_the_seller() {
        completes(false);
    }
    /// Given an unaffordable due transfer, when registration fails, then no completion notice is sent.
    #[test]
    fn a_failed_registration_sends_no_completion_notice() {
        let mut game = due_game(true);
        game.teams[0].finance = 0;
        process_pending_transfer_registrations(&mut game);
        assert!(
            !game
                .messages
                .iter()
                .any(|m| m.subject_key.as_deref() == Some("be.msg.transferComplete.subject"))
        );
    }
    /// Given a due AI-to-AI transfer, when registered, then an unrelated manager receives no notice.
    #[test]
    fn an_unrelated_manager_receives_no_completion_notice() {
        let mut game = due_game(true);
        game.manager.team_id = Some("unrelated".into());
        process_pending_transfer_registrations(&mut game);
        assert!(game.messages.is_empty());
    }
    /// Given a completed transfer whose notice was deleted, when the save reloads and processing repeats, then the ledger prevents a duplicate.
    #[test]
    fn a_deleted_completion_notice_stays_deleted_after_reload() {
        let mut game = due_game(true);
        process_pending_transfer_registrations(&mut game);
        assert_acceptance_notice(&game, "be.msg.transferComplete.body", "");
        let id = game.messages[0].id.clone();
        game.messages.clear();
        let mut loaded: Game =
            serde_json::from_value(crate::wire::truthful_value(&game).unwrap()).unwrap();
        process_pending_transfer_registrations(&mut loaded);
        assert!(loaded.messages.is_empty());
        assert!(loaded.emitted_events.contains(&id));
    }
    /// Given a deferred purchase and its agreement notice, when registration falls due, then a distinct completion notice is sent.
    #[test]
    fn a_deferred_agreement_gets_a_separate_completion_notice() {
        let mut game = acceptance_game("team2", true);
        make_transfer_bid(&mut game, "player-award", 2_000_001).unwrap();
        assert_acceptance_notice(&game, "be.msg.transferAgreed.body", "2026-07-02");
        let id = game.messages[0].id.clone();
        game.clock.current_date = Day::from_ymd(2026, 7, 2).unwrap().noon();
        game.season_context.transfer_window.status = TransferWindowStatus::Open;
        process_pending_transfer_registrations(&mut game);
        assert_eq!(game.messages.len(), 2);
        assert_ne!(game.messages[1].id, id);
        assert_eq!(
            game.messages[1].body_key.as_deref(),
            Some("be.msg.transferComplete.body")
        );
    }
}
