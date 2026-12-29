mod match_messages;
pub use match_messages::{match_result_message, pre_match_message};

use domain::message::*;
use std::collections::HashMap;

/// Helper to build a HashMap<String, String> from key-value pairs.
fn params(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// The head physio's report of an injury picked up in a match, naming the injury and the expected
/// time out. `injury_name` is a `common.injuries.*` key the UI translates.
pub fn match_injury_message(
    msg_id: &str,
    player_id: &str,
    player_name: &str,
    injury_name: &str,
    days: u32,
    date: &str,
) -> InboxMessage {
    let variant = crate::seed::variant_for(msg_id, 2);

    InboxMessage::new(
        msg_id.to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::Injury)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_action(action(
        "ack",
        "",
        "be.msg.event.ack",
        ActionType::Acknowledge,
    ))
    .with_context(MessageContext {
        player_id: Some(player_id.to_string()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.matchInjury.subject",
        &format!("be.msg.matchInjury.body{variant}"),
        params(&[
            ("player", player_name),
            ("injury", injury_name),
            ("days", &days.to_string()),
        ]),
    )
    .with_sender_i18n("be.sender.headPhysio", "be.role.headPhysio")
}

/// The assistant manager's note that one of the club's players picked up a ban in a match, and
/// how many of the club's next competitive matches he must sit out.
pub fn match_suspension_message(
    msg_id: &str,
    player_id: &str,
    player_name: &str,
    matches: u32,
    date: &str,
) -> InboxMessage {
    let body_key = if matches == 1 {
        "be.msg.matchSuspension.body1"
    } else {
        "be.msg.matchSuspension.body2"
    };

    InboxMessage::new(
        msg_id.to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::MatchResult)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_action(action(
        "ack",
        "",
        "be.msg.event.ack",
        ActionType::Acknowledge,
    ))
    .with_context(MessageContext {
        player_id: Some(player_id.to_string()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.matchSuspension.subject",
        body_key,
        params(&[("player", player_name), ("matches", &matches.to_string())]),
    )
    .with_sender_i18n("be.sender.assistantManager", "be.role.assistantManager")
}

/// Helper to create a MessageAction with an i18n label key.
fn action(id: &str, label: &str, label_key: &str, action_type: ActionType) -> MessageAction {
    MessageAction {
        id: id.to_string(),
        label: label.to_string(),
        action_type,
        resolved: false,
        label_key: Some(label_key.to_string()),
    }
}

pub fn staff_advice_message(team_name: &str, team_id: &str, date: &str) -> InboxMessage {
    InboxMessage::new(
        "staff_advice_1".to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::Training)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_action(action(
        "view_staff",
        "",
        "be.msg.staffAdvice.actionView",
        ActionType::NavigateTo {
            route: "/dashboard?tab=Staff".to_string(),
        },
    ))
    .with_context(MessageContext {
        team_id: Some(team_id.to_string()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.staffAdvice.subject",
        "be.msg.staffAdvice.body",
        params(&[("team", team_name)]),
    )
    .with_sender_i18n("be.sender.assistantManager", "be.role.assistantManager")
}

pub fn board_expectations_message(team_name: &str, team_id: &str, date: &str) -> InboxMessage {
    InboxMessage::new(
        "board_expect_1".to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::BoardDirective)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_action(action(
        "ack_objectives",
        "",
        "be.msg.boardExpect.actionAccept",
        ActionType::Acknowledge,
    ))
    .with_context(MessageContext {
        team_id: Some(team_id.to_string()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.boardExpect.subject",
        "be.msg.boardExpect.body",
        params(&[("team", team_name)]),
    )
    .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman")
}

pub fn transfer_complete_message(player_name: &str, fee: u64, date: &str) -> InboxMessage {
    // Keep the exact base amount for the shared frontend currency formatter.
    let id = format!("transfer_{}", uuid::Uuid::new_v4());
    InboxMessage::new(
        id,
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::Transfer)
    .with_priority(MessagePriority::Normal)
    .with_sender_role("")
    .with_i18n(
        "be.msg.transferComplete.subject",
        "be.msg.transferComplete.body",
        HashMap::from([
            ("player".to_string(), player_name.to_string()),
            ("fee".to_string(), fee.to_string()),
        ]),
    )
    .with_sender_i18n("be.sender.transferCommittee", "be.role.directorOfFootball")
}

/// The letter for a player the user was negotiating for (a bid or a loan request) whom another
/// club has bought: the talks were withdrawn with the sale (#1256). `fee` is the raw amount, for
/// the shared frontend currency formatter.
pub(crate) fn talks_closed_by_sale_message(
    player: &domain::player::Player,
    buyer_team_id: &str,
    buyer_name: &str,
    fee: u64,
    date: &str,
) -> InboxMessage {
    InboxMessage::new(
        format!("talks_closed_by_sale_{}_{date}", player.id),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::Transfer)
    .with_priority(MessagePriority::Normal)
    // The club the letter names, so the card shows who signed him (not the user's own club).
    .with_context(MessageContext {
        team_id: Some(buyer_team_id.to_string()),
        team_name: Some(buyer_name.to_string()),
        player_id: Some(player.id.clone()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.talksClosedBySale.subject",
        "be.msg.talksClosedBySale.body",
        HashMap::from([
            ("player".to_string(), player.full_name.clone()),
            ("buyer".to_string(), buyer_name.to_string()),
            ("fee".to_string(), fee.to_string()),
        ]),
    )
    .with_sender_i18n("be.sender.transferCommittee", "be.role.directorOfFootball")
}

/// Why an agreed loan did not start, which picks the letter's explanation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LoanCancellation {
    /// The player is no longer under contract to the lending club: released, or retired, before
    /// the window opened (#1242).
    LenderNoLongerHoldsHim,
    /// On its start day, a requirement the agreement was struck under no longer held: the
    /// borrower's wage room, the loan ending within his contract, or his being free to go (#1251).
    RequirementNoLongerMet,
}

/// The letter for an agreed loan that can no longer start.
pub(crate) fn loan_registration_failed_message(
    offer: &domain::player::LoanOffer,
    player: &domain::player::Player,
    user_team_id: &str,
    parent_name: &str,
    borrower_name: &str,
    reason: LoanCancellation,
    date: &str,
) -> InboxMessage {
    let body_key = match reason {
        LoanCancellation::LenderNoLongerHoldsHim => "be.msg.loanRegistrationFailed.body",
        LoanCancellation::RequirementNoLongerMet => {
            "be.msg.loanRegistrationFailed.bodyRequirementNotMet"
        }
    };
    InboxMessage::new(
        format!("loan_registration_failed_{}", offer.id),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::Transfer)
    .with_priority(MessagePriority::High)
    .with_context(MessageContext {
        team_id: Some(user_team_id.to_string()),
        player_id: Some(player.id.clone()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.loanRegistrationFailed.subject",
        body_key,
        HashMap::from([
            ("player".to_string(), player.full_name.clone()),
            ("parent".to_string(), parent_name.to_string()),
            ("borrower".to_string(), borrower_name.to_string()),
            ("start".to_string(), offer.start_date.clone()),
        ]),
    )
    .with_sender_i18n("be.sender.transferCommittee", "be.role.directorOfFootball")
}

pub(crate) fn transfer_registration_failed_message(
    offer: &domain::player::TransferOffer,
    player: &domain::player::Player,
    user_team_id: &str,
    buyer_name: &str,
    reason: domain::player::TransferRegistrationFailureReason,
    date: &str,
    start: &str,
) -> InboxMessage {
    use domain::player::TransferRegistrationFailureReason as Failure;
    let body_key = match reason {
        Failure::InsufficientFunds => "be.msg.transferRegistrationFailed.InsufficientFunds",
        Failure::LoanConflict => "be.msg.transferRegistrationFailed.LoanConflict",
        Failure::PlayerUnavailable => "be.msg.transferRegistrationFailed.PlayerUnavailable",
        Failure::RegistrationBlocked => "be.msg.transferRegistrationFailed.RegistrationBlocked",
    };
    InboxMessage::new(
        format!("transfer_registration_failed_{}", offer.id),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::Transfer)
    .with_priority(MessagePriority::High)
    .with_context(MessageContext {
        team_id: Some(user_team_id.to_string()),
        player_id: Some(player.id.clone()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.transferRegistrationFailed.subject",
        body_key,
        HashMap::from([
            ("player".to_string(), player.full_name.clone()),
            ("buyer".to_string(), buyer_name.to_string()),
            ("fee".to_string(), offer.fee.to_string()),
            ("start".to_string(), start.to_string()),
        ]),
    )
    .with_sender_i18n("be.sender.transferCommittee", "be.role.directorOfFootball")
}

pub fn incoming_transfer_offer_message(
    offer_id: &str,
    player_id: &str,
    player_name: &str,
    buying_team_name: &str,
    fee: u64,
    date: &str,
) -> InboxMessage {
    let fee_display = fee.to_string();

    InboxMessage::new(
        format!("transfer_offer_{}", offer_id),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::Transfer)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_action(action(
        "view_transfers",
        "",
        "be.msg.transferOffer.actionReview",
        ActionType::NavigateTo {
            route: "/dashboard?tab=Transfers".to_string(),
        },
    ))
    .with_context(MessageContext {
        player_id: Some(player_id.to_string()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.transferOffer.subject",
        "be.msg.transferOffer.body",
        HashMap::from([
            ("player".to_string(), player_name.to_string()),
            ("team".to_string(), buying_team_name.to_string()),
            ("fee".to_string(), fee_display),
        ]),
    )
    .with_sender_i18n("be.sender.directorOfFootball", "be.role.directorOfFootball")
}

/// A single per-player inbox thread that collapses repeated incoming interest
/// into one updating digest instead of one message per club, capping spam.
/// The stable id (`transfer_interest_<player_id>`) lets callers upsert it.
pub fn transfer_interest_digest_message(
    player_id: &str,
    player_name: &str,
    interested_club_count: usize,
    latest_team_name: &str,
    latest_fee: u64,
    date: &str,
) -> InboxMessage {
    let fee_display = latest_fee.to_string();

    InboxMessage::new(
        format!("transfer_interest_{}", player_id),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::Transfer)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_action(action(
        "view_transfers",
        "",
        "be.msg.transferInterest.actionReview",
        ActionType::NavigateTo {
            route: "/dashboard?tab=Transfers".to_string(),
        },
    ))
    .with_context(MessageContext {
        player_id: Some(player_id.to_string()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.transferInterest.subject",
        "be.msg.transferInterest.body",
        HashMap::from([
            ("player".to_string(), player_name.to_string()),
            ("n".to_string(), interested_club_count.to_string()),
            ("team".to_string(), latest_team_name.to_string()),
            ("fee".to_string(), fee_display),
        ]),
    )
    .with_sender_i18n("be.sender.directorOfFootball", "be.role.directorOfFootball")
}

#[allow(clippy::too_many_arguments)]
pub fn incoming_loan_offer_message(
    offer_id: &str,
    player_id: &str,
    player_name: &str,
    borrowing_team_name: &str,
    wage_contribution_pct: u8,
    buy_option_fee: Option<u64>,
    end_date: &str,
    date: &str,
) -> InboxMessage {
    let buy_option_display = buy_option_fee
        .map(|fee| fee.to_string())
        .unwrap_or_else(|| "—".to_string());

    InboxMessage::new(
        format!("loan_offer_{}", offer_id),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::Transfer)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_action(action(
        "view_transfers",
        "",
        "be.msg.loanOffer.actionReview",
        ActionType::NavigateTo {
            route: "/dashboard?tab=Transfers".to_string(),
        },
    ))
    .with_context(MessageContext {
        player_id: Some(player_id.to_string()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.loanOffer.subject",
        "be.msg.loanOffer.body",
        HashMap::from([
            ("player".to_string(), player_name.to_string()),
            ("team".to_string(), borrowing_team_name.to_string()),
            (
                "wageContribution".to_string(),
                wage_contribution_pct.to_string(),
            ),
            ("endDate".to_string(), end_date.to_string()),
            ("buyOption".to_string(), buy_option_display),
        ]),
    )
    .with_sender_i18n("be.sender.directorOfFootball", "be.role.directorOfFootball")
}

#[allow(clippy::too_many_arguments)]
pub fn loan_development_report_message(
    message_id: &str,
    player_id: &str,
    player_name: &str,
    loan_team_name: &str,
    days_on_loan: i64,
    ovr_before: u8,
    ovr_after: u8,
    attribute_gains: u8,
    final_report: bool,
    date: &str,
) -> InboxMessage {
    InboxMessage::new(
        message_id.to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::Training)
    .with_priority(MessagePriority::Normal)
    .with_sender_role("")
    .with_context(MessageContext {
        player_id: Some(player_id.to_string()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.loanDevelopmentReport.subject",
        if final_report {
            "be.msg.loanDevelopmentReport.bodyFinal"
        } else {
            "be.msg.loanDevelopmentReport.body"
        },
        HashMap::from([
            ("player".to_string(), player_name.to_string()),
            ("team".to_string(), loan_team_name.to_string()),
            ("days".to_string(), days_on_loan.to_string()),
            ("ovrBefore".to_string(), ovr_before.to_string()),
            ("ovrAfter".to_string(), ovr_after.to_string()),
            ("attributeGains".to_string(), attribute_gains.to_string()),
        ]),
    )
    .with_sender_i18n("be.sender.assistantManager", "be.role.assistantManager")
}

pub fn loan_buy_option_exercised_message(
    player_id: &str,
    player_name: &str,
    fee: u64,
    date: &str,
) -> InboxMessage {
    let fee_display = fee.to_string();

    InboxMessage::new(
        format!("loan_buy_option_{}_{}", player_id, date),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::Transfer)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_context(MessageContext {
        player_id: Some(player_id.to_string()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.loanBuyOptionExercised.subject",
        "be.msg.loanBuyOptionExercised.body",
        HashMap::from([
            ("player".to_string(), player_name.to_string()),
            ("fee".to_string(), fee_display),
        ]),
    )
    .with_sender_i18n("be.sender.transferCommittee", "be.role.directorOfFootball")
}
