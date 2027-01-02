//! How a player's grievance over playing time ends: with the minutes he is given (or a promise
//! kept), and how long a promise of playing time stands.

use super::*;

fn forward(game: &Game) -> &Player {
    game.players.iter().find(|p| p.id == "t1_fwd0").unwrap()
}

/// His club's next match, won 1-0. `minutes` is how long t1_fwd0 played, `None` when he was left
/// out. The one fixture of `make_game_with_match` is put back to be played each time: a report for
/// a match already completed is ignored.
fn win_with_forward_playing(game: &mut Game, minutes: Option<u8>) {
    let fixture = &mut game.league.as_mut().unwrap().fixtures[0];
    fixture.status = FixtureStatus::Scheduled;
    fixture.result = None;

    let mut report = empty_report(1, 0);
    if let Some(minutes_played) = minutes {
        report.player_stats.insert(
            "t1_fwd0".to_string(),
            PlayerMatchStats {
                minutes_played,
                ..Default::default()
            },
        );
    }
    turn::apply_match_report(game, 0, "team1", "team2", &report);
}

/// t1_fwd0 at morale 23 with a grievance of `severity` over `category`, and no promise.
fn aggrieved(category: PlayerIssueCategory, severity: u8) -> Game {
    let mut game = make_game_with_match();
    let player = game.players.iter_mut().find(|p| p.id == "t1_fwd0").unwrap();
    player.morale = 23;
    player.morale_core.unresolved_issue = Some(PlayerIssue { category, severity });
    game
}

fn severity(game: &Game) -> Option<u8> {
    forward(game)
        .morale_core
        .unresolved_issue
        .as_ref()
        .map(|issue| issue.severity)
}

/// Given a player with a grievance of 75 over playing time, left by a broken promise
/// When he plays half of each of the next three matches
/// Then the grievance goes from 75 to 50, to 25, and is over
#[test]
fn three_matches_with_a_half_played_end_a_playing_time_grievance() {
    let mut game = aggrieved(PlayerIssueCategory::PlayingTime, 75);

    let after_each: Vec<Option<u8>> = (0..3)
        .map(|_| {
            win_with_forward_playing(&mut game, Some(45));
            severity(&game)
        })
        .collect();

    assert_eq!(after_each, vec![Some(50), Some(25), None]);
}

/// Given the same player, whose grievance of 75 blocks any gain of morale
/// When he plays half of a match his club wins
/// Then his morale rises: the minutes count before the result does
#[test]
fn playing_lifts_the_morale_a_playing_time_grievance_was_holding_down() {
    let mut game = aggrieved(PlayerIssueCategory::PlayingTime, 75);

    win_with_forward_playing(&mut game, Some(45));

    assert!(forward(&game).morale > 23, "{}", forward(&game).morale);
}

/// Given a player with a grievance of 75 over playing time
/// When he comes on for the last minutes, one short of a half
/// Then the grievance eases, by less than half a match would ease it
#[test]
fn a_short_appearance_eases_a_playing_time_grievance_by_less() {
    let mut game = aggrieved(PlayerIssueCategory::PlayingTime, 75);

    win_with_forward_playing(&mut game, Some(44));

    assert_eq!(severity(&game), Some(65));
}

/// Given a player with a grievance of 75 over playing time
/// When his club wins without him
/// Then the grievance stays as it was, and so does his morale
#[test]
fn a_match_watched_from_the_bench_does_not_ease_a_playing_time_grievance() {
    let mut game = aggrieved(PlayerIssueCategory::PlayingTime, 75);

    win_with_forward_playing(&mut game, None);

    assert_eq!(severity(&game), Some(75));
    assert_eq!(forward(&game).morale, 23);
}

/// Given a player with a grievance of 75 over his contract
/// When he plays a whole match
/// Then the grievance stays as it was: minutes are not what he asked for
#[test]
fn playing_does_not_ease_a_contract_grievance() {
    let mut game = aggrieved(PlayerIssueCategory::Contract, 75);

    win_with_forward_playing(&mut game, Some(90));

    assert_eq!(severity(&game), Some(75));
}

/// Given a player the manager has just promised playing time, in answer to his complaint
/// When he is left out of the next two matches and plays in the third
/// Then the promise is kept: he has no grievance, and trusts the manager more than before
#[test]
fn a_promise_of_playing_time_can_be_kept_in_the_third_match() {
    let mut game = promised_playing_time();
    let trust_before = forward(&game).morale_core.manager_trust;

    win_with_forward_playing(&mut game, None);
    win_with_forward_playing(&mut game, None);
    win_with_forward_playing(&mut game, Some(20));

    let core = &forward(&game).morale_core;
    assert_eq!(core.pending_promise, None);
    assert_eq!(core.unresolved_issue, None);
    assert!(core.manager_trust > trust_before);
}

/// Given a player the manager has just promised playing time, in answer to his complaint
/// When he is left out of the next three matches
/// Then the promise is broken: he has a grievance over playing time and trusts the manager less
#[test]
fn a_promise_of_playing_time_is_broken_by_the_third_match_without_him() {
    let mut game = promised_playing_time();
    let trust_before = forward(&game).morale_core.manager_trust;

    for _ in 0..3 {
        win_with_forward_playing(&mut game, None);
    }

    let core = &forward(&game).morale_core;
    assert_eq!(core.pending_promise, None);
    assert_eq!(severity(&game), Some(75));
    assert!(core.manager_trust < trust_before);
}

/// t1_fwd0 complained of his place on the bench and was promised a chance.
fn promised_playing_time() -> Game {
    let mut game = make_game_with_match();
    let mut complaint = domain::message::InboxMessage::new(
        "bench_complaint_t1_fwd0".to_string(),
        String::new(),
        String::new(),
        String::new(),
        "2025-06-15".to_string(),
    );
    complaint.context.player_id = Some("t1_fwd0".to_string());
    complaint.actions.push(domain::message::MessageAction {
        id: "respond".to_string(),
        label: String::new(),
        action_type: domain::message::ActionType::ChooseOption { options: vec![] },
        resolved: false,
        label_key: None,
    });
    game.messages.push(complaint);
    ofm_core::player_events::apply_player_response(
        &mut game,
        "bench_complaint_t1_fwd0",
        "respond",
        "promise_chance",
    )
    .expect("the complaint can be answered");
    game
}
