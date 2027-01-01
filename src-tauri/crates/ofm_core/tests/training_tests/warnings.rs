//! The staff's fitness warning: when the squad's average is low enough to send it, whose training
//! schedule it describes, and who signs it. Each scenario puts another club, or another club's
//! staff, first in the list, so a lookup that matched the wrong club would show.

use super::*;
use domain::message::{InboxMessage, MessagePriority};
use training::FitnessWarning;

/// Every player of the user's squad at `condition`, then the day's fitness check: the message it
/// sent, if any.
fn warning_with_squad_at(game: &mut Game, condition: u8) -> Option<InboxMessage> {
    for player in game.players.iter_mut() {
        player.condition = condition;
    }
    training::check_squad_fitness_warnings(game);
    game.messages
        .iter()
        .find(|message| message.id.starts_with("fitness_warn_"))
        .cloned()
}

/// Given a squad averaging exactly 50, with nobody below 40
/// When the staff's fitness check runs
/// Then no warning is sent: only an average below 50 is a warning
#[test]
fn a_squad_averaging_exactly_fifty_gets_no_warning() {
    let mut game = make_game();

    let warning = warning_with_squad_at(&mut game, 50);

    assert_eq!(warning.map(|message| message.id), None);
}

/// What the summary the training screen reads says about a squad on `conditions`, and the priority
/// of the message the staff then send, if any.
fn told_and_sent(conditions: &[u8]) -> (Option<FitnessWarning>, Option<MessagePriority>) {
    let mut game = make_game();
    let player = game.players[0].clone();
    game.players = conditions
        .iter()
        .enumerate()
        .map(|(index, condition)| {
            let mut player = player.clone();
            player.id = format!("squad-{index}");
            player.condition = *condition;
            player
        })
        .collect();
    let told = training::squad_fitness(&game, "team1").warning;
    training::check_squad_fitness_warnings(&mut game);
    let sent = game
        .messages
        .iter()
        .find(|message| message.id.starts_with("fitness_warn_"))
        .map(|message| message.priority.clone());
    (told, sent)
}

/// Given squads on either side of each limit: an average of 49.6, which the screens round to 50, and
///       one of exactly 50; four exhausted players and three; three critical players and two
/// When the summary is read and the staff's daily check runs
/// Then the summary warns exactly when the inbox does, and as loudly
#[test]
fn the_summary_warns_when_the_inbox_does() {
    let warning = (Some(FitnessWarning::Warning), Some(MessagePriority::High));
    let critical = (
        Some(FitnessWarning::Critical),
        Some(MessagePriority::Urgent),
    );

    assert_eq!(told_and_sent(&[50, 50, 50, 50, 48]), warning);
    assert_eq!(told_and_sent(&[50, 50, 50, 50, 50]), (None, None));
    assert_eq!(told_and_sent(&[39, 39, 39, 39, 100, 100, 100]), warning);
    assert_eq!(told_and_sent(&[39, 39, 39, 100, 100, 100]), (None, None));
    assert_eq!(told_and_sent(&[24, 24, 24, 100, 100, 100]), critical);
    assert_eq!(told_and_sent(&[24, 24, 100, 100, 100]), (None, None));
}

/// Given the user's club on the intense schedule, and another club on the light one listed first
/// When a squad averaging 40 gets its warning
/// Then the warning describes the intense schedule, in its body and in its parameters
#[test]
fn the_warning_describes_the_users_own_training_schedule() {
    let mut game = make_game();
    game.teams[0].training_schedule = TrainingSchedule::Intense;
    let mut other = make_team("team0", "Other Town");
    other.training_schedule = TrainingSchedule::Light;
    game.teams.insert(0, other);

    let warning = warning_with_squad_at(&mut game, 40).expect("an average of 40 is a warning");

    assert_eq!(
        (
            warning.body_key.as_deref(),
            warning.i18n_params.get("schedule").map(String::as_str)
        ),
        (Some("be.msg.fitness.warning.body.intense"), Some("intense"))
    );
}

/// Given the user's club with a coach and an assistant manager but no physio, and another club's
///       physio
/// When a squad averaging 40 gets its warning
/// Then the user's assistant manager signs it: only the user's own physio would
#[test]
fn another_clubs_physio_does_not_sign_the_users_warning() {
    let mut game = make_game();
    game.staff.retain(|member| member.role != StaffRole::Physio);
    game.staff.push(make_staff(
        "assistant",
        "team1",
        StaffRole::AssistantManager,
        60,
        30,
    ));
    game.staff.insert(
        0,
        make_staff("their-physio", "team0", StaffRole::Physio, 30, 80),
    );

    let warning = warning_with_squad_at(&mut game, 40).expect("an average of 40 is a warning");

    assert_eq!(
        (warning.sender_role_key.as_deref(), warning.sender.as_str()),
        (Some("be.role.assistantManager"), "Staff assistant")
    );
}

/// Given the user's club with no physio, a coach and an assistant manager, and another club's
///       assistant manager listed before all of them
/// When a squad averaging 40 gets its warning
/// Then it carries the name of the user's own assistant manager
#[test]
fn the_warning_carries_the_users_own_assistant_managers_name() {
    let mut game = make_game();
    game.staff.retain(|member| member.role != StaffRole::Physio);
    game.staff.push(make_staff(
        "assistant",
        "team1",
        StaffRole::AssistantManager,
        60,
        30,
    ));
    game.staff.insert(
        0,
        make_staff(
            "their-assistant",
            "team0",
            StaffRole::AssistantManager,
            60,
            30,
        ),
    );

    let warning = warning_with_squad_at(&mut game, 40).expect("an average of 40 is a warning");

    assert_eq!(warning.sender, "Staff assistant");
}

/// Given the user's club with its own physio, and another club's physio listed before him
/// When a squad averaging 40 gets its warning
/// Then it carries the name of the user's own physio
#[test]
fn the_warning_carries_the_users_own_physios_name() {
    let mut game = make_game();
    game.staff.insert(
        0,
        make_staff("their-physio", "team0", StaffRole::Physio, 30, 80),
    );

    let warning = warning_with_squad_at(&mut game, 40).expect("an average of 40 is a warning");

    assert_eq!(warning.sender, "Staff physio1");
}

/// Given every player of the user's squad at condition 20, so the warning is the critical one
/// When it is sent
/// Then its parameters are exactly the ones its text interpolates: criticalCount, players,
///      avgCondition and schedule
#[test]
fn the_critical_warning_carries_only_the_parameters_its_text_reads() {
    let mut game = make_game();

    let warning = warning_with_squad_at(&mut game, 20).expect("a squad at 20 is critical");

    let mut keys: Vec<&str> = warning.i18n_params.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec!["avgCondition", "criticalCount", "players", "schedule"]
    );
}
