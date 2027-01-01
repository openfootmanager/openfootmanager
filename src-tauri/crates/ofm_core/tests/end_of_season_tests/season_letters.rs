//! The letters the user is sent when a season ends: which one, its keys and its date.

use super::*;
use domain::board::{EditionReview, MandateKind, ReviewVerdict, SeasonMandate};

// ---------------------------------------------------------------------------
// process_end_of_season — board message variations
// ---------------------------------------------------------------------------

#[test]
fn champion_gets_congratulatory_message() {
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);

    let msg = game
        .messages
        .iter()
        .find(|m| m.id == "season_end_1")
        .unwrap();
    assert_eq!(msg.body, "");
    assert_eq!(
        msg.body_key.as_deref(),
        Some("be.msg.seasonReview.body.champion")
    );
}

#[test]
fn mid_table_gets_appropriate_message() {
    let mut game = make_completed_season_game();
    // Ten clubs, the user fifth: past the top four but still in the upper half.
    for i in 3..=10 {
        game.teams
            .push(make_team(&format!("team{i}"), &format!("Team{i} FC")));
    }
    if let Some(league) = &mut game.league {
        // Wins give the points; the user's six wins sit fifth, between five-wins and seven-wins
        // clubs, so the order is real rather than the insertion order.
        let mut standings = Vec::new();
        for (i, wins) in [(2, 10), (3, 9), (4, 8), (5, 7)] {
            standings.push(make_standing(&format!("team{i}"), wins, 0, 0, 20, 10));
        }
        standings.push(make_standing("team1", 6, 0, 0, 18, 12));
        for (i, wins) in [(6, 5), (7, 4), (8, 3), (9, 2), (10, 1)] {
            standings.push(make_standing(&format!("team{i}"), wins, 0, 0, 20, 10));
        }
        league.standings = standings;
    }

    let summary = process_end_of_season(&mut game);
    assert_eq!(summary.user_position, 5);

    let msg = game
        .messages
        .iter()
        .find(|m| m.id == "season_end_1")
        .expect("the board sends its season review");
    assert_eq!(
        msg.body_key.as_deref(),
        Some("be.msg.seasonReview.body.midTable"),
        "fifth of ten should use the midTable body key"
    );
}

#[test]
fn bottom_half_gets_concerned_message() {
    let mut game = make_completed_season_game();
    // Add enough teams so that finishing last (10th of 10) triggers the disappointed branch
    // (user_position > 4 AND user_position > total_teams / 2)
    for i in 3..=10 {
        let tid = format!("team{}", i);
        game.teams.push(make_team(&tid, &format!("Team{} FC", i)));
    }
    if let Some(league) = &mut game.league {
        let mut standings = Vec::new();
        for i in 2..=10 {
            standings.push(make_standing(&format!("team{}", i), 10, 2, 6, 20, 15));
        }
        // team1 (user) finishes dead last
        standings.push(make_standing("team1", 0, 0, 18, 2, 40));
        league.standings = standings;
    }

    process_end_of_season(&mut game);

    let msg = game
        .messages
        .iter()
        .find(|m| m.id == "season_end_1")
        .unwrap();
    assert_eq!(msg.body, "");
    assert_eq!(
        msg.body_key.as_deref(),
        Some("be.msg.seasonReview.body.lowerHalf")
    );
}

/// The user's season at "team1" as the board reviewed it: `verdict` on the league edition, under
/// the club's mandate for the whole edition or, when `took_over`, the user's own for the matches
/// left.
fn reviewed_by_the_board(game: &mut Game, verdict: ReviewVerdict, took_over: bool) {
    let league = game.league.as_ref().unwrap();
    let (competition_id, season) = (league.id.clone(), league.season);
    game.board.stints.push(Stint {
        id: 1,
        manager_id: "mgr1".into(),
        club_id: "team1".into(),
        started_on: "2025-07-01".into(),
        reviews: vec![EditionReview {
            competition_id: competition_id.clone(),
            season,
            verdict,
            reviewed_on: "2026-05-20".into(),
            ..EditionReview::default()
        }],
        ..Stint::default()
    });
    game.board.mandates.push(SeasonMandate {
        club_id: "team1".into(),
        competition_id,
        season,
        kind: if took_over {
            MandateKind::Remaining
        } else {
            MandateKind::FullEdition
        },
        stint_id: took_over.then_some(1),
        ..SeasonMandate::default()
    });
}

/// The user's club last of ten.
fn finished_last_of_ten(game: &mut Game) {
    for i in 3..=10 {
        game.teams
            .push(make_team(&format!("team{i}"), &format!("Team{i} FC")));
    }
    if let Some(league) = &mut game.league {
        let mut standings: Vec<_> = (2..=10)
            .map(|i| make_standing(&format!("team{i}"), 10, 2, 6, 20, 15))
            .collect();
        standings.push(make_standing("team1", 0, 0, 18, 2, 40));
        league.standings = standings;
    }
}

fn season_letter_body(game: &Game) -> Option<String> {
    game.messages
        .iter()
        .find(|m| m.id == "season_end_1")
        .and_then(|m| m.body_key.clone())
}

/// Given the user's club last of ten, which the board reviewed as having met its mandate
/// When the season ends
/// Then the board's letter says the target was met, not that the season fell below expectations
///      (#1512)
#[test]
fn a_met_mandate_in_the_lower_half_gets_the_met_letter() {
    let mut game = make_completed_season_game();
    finished_last_of_ten(&mut game);
    reviewed_by_the_board(&mut game, ReviewVerdict::Met, false);

    process_end_of_season(&mut game);

    assert_eq!(
        season_letter_body(&game).as_deref(),
        Some("be.msg.seasonReview.body.met")
    );
}

/// Given the same, reviewed as a near miss
/// When the season ends
/// Then the letter says the target was only just missed
#[test]
fn a_near_miss_gets_the_near_miss_letter() {
    let mut game = make_completed_season_game();
    finished_last_of_ten(&mut game);
    reviewed_by_the_board(&mut game, ReviewVerdict::NearMiss, false);

    process_end_of_season(&mut game);

    assert_eq!(
        season_letter_body(&game).as_deref(),
        Some("be.msg.seasonReview.body.nearMiss")
    );
}

/// Given the same, reviewed as missed
/// When the season ends
/// Then the letter says the board's target was missed
#[test]
fn a_missed_mandate_gets_the_missed_letter() {
    let mut game = make_completed_season_game();
    finished_last_of_ten(&mut game);
    reviewed_by_the_board(&mut game, ReviewVerdict::Missed, false);

    process_end_of_season(&mut game);

    assert_eq!(
        season_letter_body(&game).as_deref(),
        Some("be.msg.seasonReview.body.missed")
    );
}

/// Given the user took over mid-season and answered for the matches left, which the board
///       reviewed as met
/// When the season ends
/// Then the letter speaks of the matches since the user took charge
#[test]
fn a_met_contract_for_the_matches_left_gets_the_takeover_letter() {
    let mut game = make_completed_season_game();
    finished_last_of_ten(&mut game);
    reviewed_by_the_board(&mut game, ReviewVerdict::Met, true);

    process_end_of_season(&mut game);

    assert_eq!(
        season_letter_body(&game).as_deref(),
        Some("be.msg.seasonReview.body.metSinceTakeover")
    );
}

/// Given the same contract, reviewed as missed
/// When the season ends
/// Then the letter speaks of the points missed since the user took charge
#[test]
fn a_missed_contract_for_the_matches_left_gets_the_takeover_letter() {
    let mut game = make_completed_season_game();
    finished_last_of_ten(&mut game);
    reviewed_by_the_board(&mut game, ReviewVerdict::Missed, true);

    process_end_of_season(&mut game);

    assert_eq!(
        season_letter_body(&game).as_deref(),
        Some("be.msg.seasonReview.body.missedSinceTakeover")
    );
}

// ---------------------------------------------------------------------------
// process_end_of_season — message dates
// ---------------------------------------------------------------------------

#[test]
fn season_end_messages_dated_on_last_fixture_date() {
    // make_completed_season_game() sets the clock to 2026-05-20 but both league
    // fixtures are dated 2025-06-01 (see make_completed_fixture).
    // End-of-season messages must be dated on the last completed fixture date
    // (2025-06-01), not on the clock date (2026-05-20).
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);

    let board_msg = game
        .messages
        .iter()
        .find(|m| m.id == "season_end_1")
        .expect("season_end_1 message must be present");
    assert_eq!(
        board_msg.date, "2025-06-01",
        "Board review must be dated on the last fixture date, not the clock date"
    );

    let payout_msg = game
        .messages
        .iter()
        .find(|m| m.id == "season_payout_1")
        .expect("season_payout_1 message must be present");
    assert_eq!(
        payout_msg.date, "2025-06-01",
        "Prize money message must be dated on the last fixture date"
    );

    let schedule_msg = game
        .messages
        .iter()
        .find(|m| m.id == "new_season_2")
        .expect("new_season_2 message must be present");
    assert_eq!(
        schedule_msg.date, "2025-06-01",
        "New season schedule message must be dated on the last fixture date"
    );
}

// ---------------------------------------------------------------------------
// process_end_of_season — i18n on end-of-season messages
// ---------------------------------------------------------------------------

#[test]
fn season_end_board_message_has_i18n_keys() {
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);

    let msg = game
        .messages
        .iter()
        .find(|m| m.id == "season_end_1")
        .expect("season_end_1 message must be present");

    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.seasonReview.subject"),
        "Board review subject must have i18n key"
    );
    assert!(
        msg.body_key.is_some(),
        "Board review body must have an i18n key"
    );
    assert!(
        msg.body_key
            .as_deref()
            .unwrap_or("")
            .starts_with("be.msg.seasonReview.body."),
        "Board review body key must be under be.msg.seasonReview.body, got: {:?}",
        msg.body_key
    );
    assert!(
        msg.i18n_params.contains_key("season"),
        "Board review i18n params must contain 'season'"
    );
    assert!(
        msg.i18n_params.contains_key("team"),
        "Board review i18n params must contain 'team'"
    );
    assert!(
        msg.i18n_params.contains_key("points"),
        "Board review i18n params must contain 'points'"
    );
}

#[test]
fn season_end_board_message_has_sender_i18n() {
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);

    let msg = game
        .messages
        .iter()
        .find(|m| m.id == "season_end_1")
        .expect("season_end_1 message must be present");

    assert_eq!(
        msg.sender_key.as_deref(),
        Some("be.sender.boardOfDirectors"),
        "Board review sender must have i18n key"
    );
    assert_eq!(
        msg.sender_role_key.as_deref(),
        Some("be.role.chairman"),
        "Board review sender role must have i18n key"
    );
    assert_eq!(msg.sender, "");
    assert_eq!(msg.sender_role, "");
}

#[test]
fn season_end_new_schedule_message_has_i18n_keys() {
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);

    let msg = game
        .messages
        .iter()
        .find(|m| m.id == "new_season_2")
        .expect("new_season_2 message must be present");

    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.newSeasonSchedule.subject"),
        "New season schedule subject must have i18n key"
    );
    assert_eq!(
        msg.body_key.as_deref(),
        Some("be.msg.newSeasonSchedule.body"),
        "New season schedule body must have i18n key"
    );
    assert_eq!(
        msg.sender_key.as_deref(),
        Some("be.sender.leagueOffice"),
        "New season schedule sender must have i18n key"
    );
    assert_eq!(
        msg.sender_role_key.as_deref(),
        Some("be.role.competitionSecretary"),
        "New season schedule sender role must have i18n key"
    );
    assert!(
        msg.i18n_params.contains_key("season"),
        "New season schedule i18n params must contain 'season'"
    );
    assert_eq!(msg.body, "");
    assert_eq!(msg.sender, "");
    assert_eq!(msg.sender_role, "");
}

#[test]
fn season_end_payout_message_has_i18n_keys() {
    let mut game = make_completed_season_game();
    process_end_of_season(&mut game);

    let msg = game
        .messages
        .iter()
        .find(|m| m.id == "season_payout_1")
        .expect("season_payout_1 message must be present");

    assert_eq!(msg.subject, "");
    assert_eq!(msg.body, "");
    assert_eq!(msg.sender, "");
    assert_eq!(msg.sender_role, "");
    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.seasonPayout.subject")
    );
    assert_eq!(msg.body_key.as_deref(), Some("be.msg.seasonPayout.body"));
    assert_eq!(
        msg.sender_key.as_deref(),
        Some("be.sender.boardOfDirectors")
    );
    assert_eq!(msg.sender_role_key.as_deref(), Some("be.role.chairman"));
    assert_eq!(msg.i18n_params.get("season"), Some(&"1".to_string()));
    assert_eq!(msg.i18n_params.get("position"), Some(&"1".to_string()));
}

#[test]
fn season_end_board_message_top_four_uses_correct_body_key() {
    let mut game = make_completed_season_game();
    // Make team1 finish 2nd (top-4 branch)
    if let Some(league) = &mut game.league {
        league.standings = vec![
            make_standing("team2", 2, 0, 0, 3, 1),
            make_standing("team1", 0, 0, 2, 1, 3),
        ];
    }
    process_end_of_season(&mut game);

    let msg = game
        .messages
        .iter()
        .find(|m| m.id == "season_end_1")
        .unwrap();
    assert_eq!(
        msg.body_key.as_deref(),
        Some("be.msg.seasonReview.body.topFour"),
        "2nd-place finish should use topFour body key"
    );
    assert!(
        msg.i18n_params.get("position") == Some(&"2".to_string()),
        "topFour position must be the bare number 2"
    );
    // The place is a bare number: the frontend writes it as an ordinal in the player's language, so
    // no English suffix ("2nd", "21th") is sent from here.
    assert!(
        !msg.i18n_params.contains_key("suffix"),
        "topFour must not carry an English ordinal suffix"
    );
}
