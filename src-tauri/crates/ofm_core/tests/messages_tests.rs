use ofm_core::messages;

// ---------------------------------------------------------------------------
// pre_match_message
// ---------------------------------------------------------------------------

#[test]
fn pre_match_message_home() {
    let msg = messages::pre_match_message(
        "f1",
        "Rival FC",
        "team2",
        true,
        5,
        "2025-09-15",
        "2025-09-12",
    );
    assert_eq!(msg.id, "prematch_f1");
    assert!(msg.subject.is_empty());
    assert!(msg.body.is_empty());
    assert_eq!(msg.subject_key.as_deref(), Some("be.msg.preMatch.subject"));
    assert!(matches!(
        msg.body_key.as_deref(),
        Some("be.msg.preMatch.body0Home" | "be.msg.preMatch.body1Home")
    ));
    assert_eq!(
        msg.i18n_params.get("opponent").map(String::as_str),
        Some("Rival FC")
    );
    assert_eq!(msg.i18n_params.get("venue").map(String::as_str), Some("H"));
}

#[test]
fn pre_match_message_away() {
    let msg = messages::pre_match_message(
        "f2",
        "Rival FC",
        "team2",
        false,
        6,
        "2025-09-22",
        "2025-09-19",
    );
    assert!(msg.subject.is_empty());
    assert!(msg.body.is_empty());
    assert!(matches!(
        msg.body_key.as_deref(),
        Some("be.msg.preMatch.body0Away" | "be.msg.preMatch.body1Away")
    ));
    assert_eq!(msg.i18n_params.get("venue").map(String::as_str), Some("A"));
}

#[test]
fn pre_match_has_tactics_action() {
    let msg = messages::pre_match_message(
        "f1",
        "Rival FC",
        "team2",
        true,
        5,
        "2025-09-15",
        "2025-09-12",
    );
    let has_tactics = msg.actions.iter().any(|a| a.id == "set_tactics");
    let has_scout = msg.actions.iter().any(|a| a.id == "view_opponent");
    assert!(has_tactics, "Should have set tactics action");
    assert!(has_scout, "Should have scout opponent action");
}

#[test]
fn pre_match_context_has_fixture_id() {
    let msg = messages::pre_match_message(
        "f1",
        "Rival FC",
        "team2",
        true,
        5,
        "2025-09-15",
        "2025-09-12",
    );
    assert_eq!(msg.context.fixture_id.as_deref(), Some("f1"));
}

// ---------------------------------------------------------------------------
// match_result_message
// ---------------------------------------------------------------------------

#[test]
fn match_result_victory() {
    let msg = messages::match_result_message(
        "f1",
        "Test FC",
        "Rival FC",
        3,
        1,
        "team1",
        "team2",
        "team1",
        10,
        "2025-10-01",
    );
    assert_eq!(msg.id, "result_f1");
    assert!(msg.subject.is_empty());
    assert!(msg.body.is_empty());
    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.matchResult.subject.victory")
    );
    assert!(matches!(
        msg.body_key.as_deref(),
        Some("be.msg.matchResult.body.victory0" | "be.msg.matchResult.body.victory1")
    ));
    assert_eq!(
        msg.i18n_params.get("homeGoals").map(String::as_str),
        Some("3")
    );
    assert_eq!(
        msg.i18n_params.get("awayGoals").map(String::as_str),
        Some("1")
    );
}

#[test]
fn match_result_defeat() {
    let msg = messages::match_result_message(
        "f2",
        "Test FC",
        "Rival FC",
        0,
        2,
        "team1",
        "team2",
        "team1",
        11,
        "2025-10-08",
    );
    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.matchResult.subject.defeat")
    );
    assert!(matches!(
        msg.body_key.as_deref(),
        Some("be.msg.matchResult.body.defeat0" | "be.msg.matchResult.body.defeat1")
    ));
}

#[test]
fn match_result_draw() {
    let msg = messages::match_result_message(
        "f3",
        "Test FC",
        "Rival FC",
        1,
        1,
        "team1",
        "team2",
        "team1",
        12,
        "2025-10-15",
    );
    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.matchResult.subject.draw")
    );
    assert_eq!(
        msg.body_key.as_deref(),
        Some("be.msg.matchResult.body.draw")
    );
}

#[test]
fn match_result_away_perspective() {
    // User is team2 (away), and they won 0-2
    let msg = messages::match_result_message(
        "f4",
        "Home FC",
        "Test FC",
        0,
        2,
        "team1",
        "team2",
        "team2",
        13,
        "2025-10-22",
    );
    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.matchResult.subject.victory")
    );
}

#[test]
fn match_result_has_context_with_score() {
    let msg = messages::match_result_message(
        "f1",
        "Test FC",
        "Rival FC",
        3,
        1,
        "team1",
        "team2",
        "team1",
        10,
        "2025-10-01",
    );
    assert_eq!(msg.context.fixture_id.as_deref(), Some("f1"));
    let result = msg.context.match_result.as_ref().unwrap();
    assert_eq!(result.home_goals, 3);
    assert_eq!(result.away_goals, 1);
}

#[test]
fn victory_has_normal_priority() {
    let msg =
        messages::match_result_message("f1", "A", "B", 2, 0, "t1", "t2", "t1", 1, "2025-01-01");
    assert_eq!(msg.priority, domain::message::MessagePriority::Normal);
}

#[test]
fn defeat_has_high_priority() {
    let msg =
        messages::match_result_message("f1", "A", "B", 0, 2, "t1", "t2", "t1", 1, "2025-01-01");
    assert_eq!(msg.priority, domain::message::MessagePriority::High);
}

// ---------------------------------------------------------------------------
// staff_advice_message
// ---------------------------------------------------------------------------

#[test]
fn staff_advice_message_fields() {
    let msg = messages::staff_advice_message("Test FC", "team1", "2025-06-01");
    assert_eq!(msg.id, "staff_advice_1");
    assert!(msg.subject.is_empty());
    assert!(msg.body.is_empty());
    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.staffAdvice.subject")
    );
    assert_eq!(msg.body_key.as_deref(), Some("be.msg.staffAdvice.body"));
    assert_eq!(
        msg.sender_role_key.as_deref(),
        Some("be.role.assistantManager")
    );
}

#[test]
fn staff_advice_has_view_action() {
    let msg = messages::staff_advice_message("Test FC", "team1", "2025-06-01");
    let has_view = msg.actions.iter().any(|a| a.id == "view_staff");
    assert!(has_view, "Should have view staff action");
}

// ---------------------------------------------------------------------------
// board_expectations_message
// ---------------------------------------------------------------------------

#[test]
fn board_expectations_message_fields() {
    let msg = messages::board_expectations_message("Test FC", "team1", "2025-06-01");
    assert_eq!(msg.id, "board_expect_1");
    assert!(msg.subject.is_empty());
    assert!(msg.body.is_empty());
    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.boardExpect.subject")
    );
    assert_eq!(msg.body_key.as_deref(), Some("be.msg.boardExpect.body"));
    assert_eq!(
        msg.i18n_params.get("team").map(String::as_str),
        Some("Test FC")
    );
    assert_eq!(msg.sender_role_key.as_deref(), Some("be.role.chairman"));
}

#[test]
fn board_expectations_has_ack_action() {
    let msg = messages::board_expectations_message("Test FC", "team1", "2025-06-01");
    let has_ack = msg.actions.iter().any(|a| a.id == "ack_objectives");
    assert!(has_ack, "Should have acknowledge action");
}

// ---------------------------------------------------------------------------
// transfer_complete_message
// ---------------------------------------------------------------------------

#[test]
fn transfer_message_millions() {
    let msg = messages::transfer_complete_message("John Star", 5_500_000, "2025-08-01");
    assert!(msg.subject.is_empty());
    assert!(msg.body.is_empty());
    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.transferComplete.subject")
    );
    assert_eq!(
        msg.body_key.as_deref(),
        Some("be.msg.transferComplete.body")
    );
    assert_eq!(
        msg.i18n_params.get("player").map(String::as_str),
        Some("John Star")
    );
    assert_eq!(
        msg.i18n_params.get("fee").map(String::as_str),
        Some("5500000")
    );
    assert_eq!(
        msg.sender_key.as_deref(),
        Some("be.sender.transferCommittee")
    );
    assert_eq!(
        msg.sender_role_key.as_deref(),
        Some("be.role.directorOfFootball")
    );
}

#[test]
fn transfer_message_thousands() {
    let msg = messages::transfer_complete_message("Young Player", 250_000, "2025-08-01");
    assert_eq!(
        msg.i18n_params.get("fee").map(String::as_str),
        Some("250000")
    );
}

#[test]
fn transfer_message_small_fee() {
    let msg = messages::transfer_complete_message("Free Agent", 500, "2025-08-01");
    assert_eq!(msg.i18n_params.get("fee").map(String::as_str), Some("500"));
}

#[test]
fn transfer_message_has_unique_id() {
    let msg1 = messages::transfer_complete_message("A", 1000, "2025-08-01");
    let msg2 = messages::transfer_complete_message("B", 2000, "2025-08-01");
    assert_ne!(msg1.id, msg2.id, "Transfer messages should have unique IDs");
}

#[test]
fn incoming_transfer_offer_message_uses_i18n_keys_and_params() {
    let msg = messages::incoming_transfer_offer_message(
        "offer-1",
        "player-1",
        "John Star",
        "Rival FC",
        1_250_000,
        "2025-08-01",
    );

    assert_eq!(msg.id, "transfer_offer_offer-1");
    assert!(msg.subject.is_empty());
    assert!(msg.body.is_empty());
    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.transferOffer.subject")
    );
    assert_eq!(msg.body_key.as_deref(), Some("be.msg.transferOffer.body"));
    assert_eq!(
        msg.i18n_params.get("player").map(String::as_str),
        Some("John Star")
    );
    assert_eq!(
        msg.i18n_params.get("team").map(String::as_str),
        Some("Rival FC")
    );
    assert_eq!(
        msg.i18n_params.get("fee").map(String::as_str),
        Some("1250000")
    );
    assert_eq!(
        msg.sender_key.as_deref(),
        Some("be.sender.directorOfFootball")
    );
    assert_eq!(
        msg.sender_role_key.as_deref(),
        Some("be.role.directorOfFootball")
    );
    assert!(msg.actions.iter().any(|action| {
        action.id == "view_transfers"
            && action.label.is_empty()
            && action.label_key.as_deref() == Some("be.msg.transferOffer.actionReview")
    }));
}

#[test]
fn transfer_interest_digest_message_uses_i18n_keys_and_stable_id() {
    let msg = messages::transfer_interest_digest_message(
        "player-1",
        "John Star",
        3,
        "Rival FC",
        1_250_000,
        "2025-08-01",
    );

    assert_eq!(msg.id, "transfer_interest_player-1");
    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.transferInterest.subject")
    );
    assert_eq!(
        msg.body_key.as_deref(),
        Some("be.msg.transferInterest.body")
    );
    assert_eq!(
        msg.context.player_id.as_deref(),
        Some("player-1"),
        "digest carries the player id so callers can upsert it"
    );
    assert_eq!(
        msg.i18n_params.get("player").map(String::as_str),
        Some("John Star")
    );
    assert_eq!(msg.i18n_params.get("n").map(String::as_str), Some("3"));
    assert_eq!(
        msg.i18n_params.get("team").map(String::as_str),
        Some("Rival FC")
    );
    assert_eq!(
        msg.i18n_params.get("fee").map(String::as_str),
        Some("1250000")
    );
    assert!(msg.actions.iter().any(|action| {
        action.id == "view_transfers"
            && action.label_key.as_deref() == Some("be.msg.transferInterest.actionReview")
    }));
}

#[test]
fn incoming_loan_offer_message_uses_i18n_keys_and_params() {
    let msg = messages::incoming_loan_offer_message(
        "loan-offer-1",
        "player-1",
        "John Star",
        "Rival FC",
        75,
        Some(1_200_000),
        "2026-12-31",
        "2025-08-01",
    );

    assert_eq!(msg.id, "loan_offer_loan-offer-1");
    assert!(msg.subject.is_empty());
    assert!(msg.body.is_empty());
    assert_eq!(msg.subject_key.as_deref(), Some("be.msg.loanOffer.subject"));
    assert_eq!(msg.body_key.as_deref(), Some("be.msg.loanOffer.body"));
    assert_eq!(
        msg.i18n_params.get("player").map(String::as_str),
        Some("John Star")
    );
    assert_eq!(
        msg.i18n_params.get("team").map(String::as_str),
        Some("Rival FC")
    );
    assert_eq!(
        msg.i18n_params.get("wageContribution").map(String::as_str),
        Some("75")
    );
    assert_eq!(
        msg.i18n_params.get("endDate").map(String::as_str),
        Some("2026-12-31")
    );
    assert_eq!(
        msg.i18n_params.get("buyOption").map(String::as_str),
        Some("1200000")
    );
    assert!(msg.actions.iter().any(|action| {
        action.id == "view_transfers"
            && action.label.is_empty()
            && action.label_key.as_deref() == Some("be.msg.loanOffer.actionReview")
    }));
}

#[test]
fn loan_development_report_message_uses_i18n_keys_and_params() {
    let msg = messages::loan_development_report_message(
        "loan_development_player-1_2025-09-01",
        "player-1",
        "John Star",
        "Rival FC",
        30,
        62,
        63,
        3,
        false,
        "2025-09-01",
    );

    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.loanDevelopmentReport.subject")
    );
    assert_eq!(
        msg.body_key.as_deref(),
        Some("be.msg.loanDevelopmentReport.body")
    );
    assert_eq!(msg.category, domain::message::MessageCategory::Training);
    assert_eq!(msg.context.player_id.as_deref(), Some("player-1"));
    assert_eq!(
        msg.i18n_params.get("attributeGains").map(String::as_str),
        Some("3")
    );
}

#[test]
fn loan_buy_option_exercised_message_uses_i18n_keys_and_params() {
    let msg = messages::loan_buy_option_exercised_message(
        "player-1",
        "John Star",
        1_200_000,
        "2025-09-01",
    );

    assert_eq!(msg.id, "loan_buy_option_player-1_2025-09-01");
    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.loanBuyOptionExercised.subject")
    );
    assert_eq!(
        msg.body_key.as_deref(),
        Some("be.msg.loanBuyOptionExercised.body")
    );
    assert_eq!(msg.context.player_id.as_deref(), Some("player-1"));
    assert_eq!(
        msg.i18n_params.get("fee").map(String::as_str),
        Some("1200000")
    );
}

// ---------------------------------------------------------------------------
// match_abandoned_message
// ---------------------------------------------------------------------------

/// The message about "Test FC" (team1) at home to "Rival FC" (team2), abandoned in minute 63 with
/// these sides short, as the manager of `user_team_id` reads it.
fn abandoned_in_minute_63(
    home_fell_short: bool,
    away_fell_short: bool,
    user_team_id: &str,
) -> domain::message::InboxMessage {
    messages::match_abandoned_message(
        "f1",
        domain::message::ContextMatchResult {
            home_team_id: "team1".to_string(),
            away_team_id: "team2".to_string(),
            home_team_name: "Test FC".to_string(),
            away_team_name: "Rival FC".to_string(),
            home_goals: 0,
            away_goals: 3,
        },
        domain::league::Abandonment {
            minute: 63,
            home_fell_short,
            away_fell_short,
        },
        user_team_id,
        "2025-10-01",
    )
}

/// Given a match abandoned because of its home side, its away side, or both,
/// When the message is written for the home manager and for the away manager,
/// Then it says whose players ran out from the reader's side, and in which minute
#[test]
fn an_abandoned_match_message_says_who_fell_short_and_when() {
    for (home_short, away_short, reader, who) in [
        (true, false, "team1", "us"),
        (true, false, "team2", "opponent"),
        (false, true, "team1", "opponent"),
        (false, true, "team2", "us"),
        (true, true, "team1", "both"),
        (true, true, "team2", "both"),
    ] {
        let message = abandoned_in_minute_63(home_short, away_short, reader);
        let case = format!("home short {home_short}, away short {away_short}, read by {reader}");

        let expected = format!("be.msg.matchAbandoned.body.{who}");
        assert_eq!(message.body_key, Some(expected), "{case}");
        let text = |name: &str| message.i18n_params.get(name).map(String::as_str);
        assert_eq!(text("minute"), Some("63"), "{case}");
        let rival = if reader == "team1" {
            "Rival FC"
        } else {
            "Test FC"
        };
        assert_eq!(text("opponent"), Some(rival), "{case}");
    }
}

// ---------------------------------------------------------------------------
// match_forfeited_message
// ---------------------------------------------------------------------------

/// The message about "Test FC" (the player's club, team1) at home to "Rival FC" (team2), awarded
/// with this score.
fn forfeited_at_home(home_goals: u8, away_goals: u8) -> domain::message::InboxMessage {
    messages::match_forfeited_message(
        "f1",
        domain::message::ContextMatchResult {
            home_team_id: "team1".to_string(),
            away_team_id: "team2".to_string(),
            home_team_name: "Test FC".to_string(),
            away_team_name: "Rival FC".to_string(),
            home_goals,
            away_goals,
        },
        "team1",
        "2025-10-01",
    )
}

/// The subject and the body of the message about that score name the `short` side.
fn assert_says_who_was_short(home_goals: u8, away_goals: u8, short: &str) {
    let message = forfeited_at_home(home_goals, away_goals);

    let keys = (message.subject_key, message.body_key);
    let expected = |part: &str| Some(format!("be.msg.matchForfeited.{part}.{short}"));
    assert_eq!(keys, (expected("subject"), expected("body")));
}

/// Given a match of the player's club awarded to the opponent
/// When the message is written
/// Then the subject and the body say the club had nobody to field
#[test]
fn a_forfeit_message_says_the_players_club_was_short() {
    assert_says_who_was_short(0, 3, "us");
}

/// Given a match awarded to the player's club
/// When the message is written
/// Then the subject and the body say the opponent had nobody to field
#[test]
fn a_forfeit_message_says_the_opponent_was_short() {
    assert_says_who_was_short(3, 0, "opponent");
}

/// Given a match of the player's club awarded to neither side
/// When the message is written
/// Then the subject and the body say neither side could play
#[test]
fn a_forfeit_message_says_neither_side_could_play() {
    assert_says_who_was_short(0, 0, "neither");
}

/// Given a match the player's club was awarded
/// When the message is written
/// Then it names the opponent and the score, carries the card of the match, and leads to the
///      schedule
#[test]
fn a_forfeit_message_carries_the_match_and_the_score() {
    let message = forfeited_at_home(3, 0);

    let text = |name: &str| message.i18n_params.get(name).map(String::as_str);
    assert_eq!(
        [text("opponent"), text("homeGoals"), text("awayGoals")],
        [Some("Rival FC"), Some("3"), Some("0")]
    );
    assert_eq!(message.context.fixture_id.as_deref(), Some("f1"));
    let card = message.context.match_result.expect("the card of the match");
    assert_eq!((card.home_goals, card.away_goals), (3, 0));
    assert_eq!(message.actions.len(), 1);
}
