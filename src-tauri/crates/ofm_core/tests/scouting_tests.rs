#[path = "scouting_tests/timing.rs"]
mod timing;

use domain::date::Day;
use domain::manager::Manager;
use domain::message::*;
use domain::player::{Player, PlayerAttributes, Position};
use domain::staff::{Staff, StaffAttributes, StaffRole};
use domain::team::Team;
use ofm_core::clock::GameClock;
use ofm_core::game::{Game, YouthScoutingObjective, YouthScoutingRegion};
use ofm_core::scouting::{
    apply_youth_recruitment_response, process_scouting, send_scout, start_youth_scouting,
};

// ---------------------------------------------------------------------------
// Test helpers
// ---------------------------------------------------------------------------

fn default_attrs() -> PlayerAttributes {
    PlayerAttributes {
        pace: 70,
        stamina: 65,
        strength: 60,
        agility: 68,
        passing: 72,
        shooting: 66,
        tackling: 58,
        dribbling: 74,
        defending: 55,
        positioning: 62,
        vision: 70,
        decisions: 64,
        composure: 60,
        aggression: 50,
        teamwork: 66,
        leadership: 55,
        handling: 30,
        reflexes: 30,
        aerial: 58,
    }
}

fn make_player(id: &str, name: &str, team_id: &str) -> Player {
    let mut p = Player::new(
        id.to_string(),
        name.to_string(),
        name.to_string(),
        "1998-03-15".to_string(),
        "BR".to_string(),
        Position::Midfielder,
        default_attrs(),
    );
    p.team_id = Some(team_id.to_string());
    p.morale = 75;
    p.condition = 90;
    p
}

fn make_team(id: &str, name: &str) -> Team {
    Team::new(
        id.to_string(),
        name.to_string(),
        name[..3].to_string(),
        "England".to_string(),
        "London".to_string(),
        "Stadium".to_string(),
        40_000,
    )
}

fn make_scout(id: &str, team_id: &str, judging_ability: u8, judging_potential: u8) -> Staff {
    let mut s = Staff::new(
        id.to_string(),
        "Scout".to_string(),
        format!("Nr{}", id),
        "1985-01-01".to_string(),
        StaffRole::Scout,
        StaffAttributes {
            coaching: 30,
            judging_ability,
            judging_potential,
            physiotherapy: 20,
        },
    );
    s.team_id = Some(team_id.to_string());
    s
}

fn make_game() -> Game {
    let clock = GameClock::new(Day::from_ymd(2025, 6, 15).unwrap().noon());
    let mut manager = Manager::new(
        "mgr1".to_string(),
        "Test".to_string(),
        "Manager".to_string(),
        "1980-01-01".to_string(),
        "England".to_string(),
    );
    manager.hire("team1".to_string());

    let team1 = make_team("team1", "Test FC");
    let team2 = make_team("team2", "Rival FC");
    let players = vec![
        make_player("p1", "Own Player", "team1"),
        make_player("p2", "Target Player", "team2"),
        make_player("p3", "Another Target", "team2"),
    ];
    let scout = make_scout("scout1", "team1", 80, 75);

    Game::new(
        clock,
        manager,
        vec![team1, team2],
        players,
        vec![scout],
        vec![],
    )
}

// ---------------------------------------------------------------------------
// send_scout
// ---------------------------------------------------------------------------

#[test]
fn send_scout_creates_assignment() {
    let mut game = make_game();
    let result = send_scout(&mut game, "scout1", "p2");
    assert!(result.is_ok());
    assert_eq!(game.scouting_assignments.len(), 1);
    assert_eq!(game.scouting_assignments[0].player_id, "p2");
    assert_eq!(game.scouting_assignments[0].scout_id, "scout1");
}

#[test]
fn send_scout_rejects_own_player() {
    let mut game = make_game();
    let result = send_scout(&mut game, "scout1", "p1");
    assert!(result.is_err());
    assert_eq!(
        result.unwrap_err(),
        "be.error.scouting.cannotScoutOwnPlayer"
    );
}

#[test]
fn send_scout_rejects_unknown_player() {
    let mut game = make_game();
    let result = send_scout(&mut game, "scout1", "nonexistent");
    assert_eq!(result.unwrap_err(), "be.error.playerNotFound");
}

#[test]
fn send_scout_rejects_duplicate_assignment() {
    let mut game = make_game();
    send_scout(&mut game, "scout1", "p2").unwrap();
    game.staff.push(make_scout("scout2", "team1", 70, 70));
    let result = send_scout(&mut game, "scout2", "p2");
    assert_eq!(
        result.unwrap_err(),
        "be.error.scouting.playerAlreadyScouted"
    );
}

#[test]
fn send_scout_rejects_non_scout_staff() {
    let mut game = make_game();
    // Replace scout with a coach
    game.staff[0].role = StaffRole::Coach;
    let result = send_scout(&mut game, "scout1", "p2");
    assert_eq!(result.unwrap_err(), "be.error.scouting.staffMemberNotScout");
}

#[test]
fn start_youth_scouting_creates_assignment() {
    let mut game = make_game();

    start_youth_scouting(
        &mut game,
        "scout1",
        YouthScoutingRegion::Domestic,
        YouthScoutingObjective::Balanced,
        Some(Position::Defender),
    )
    .unwrap();

    assert_eq!(game.youth_scouting_assignments.len(), 1);
    assert_eq!(game.youth_scouting_assignments[0].scout_id, "scout1");
    assert_eq!(
        game.youth_scouting_assignments[0].region,
        YouthScoutingRegion::Domestic
    );
    assert_eq!(
        game.youth_scouting_assignments[0].objective,
        YouthScoutingObjective::Balanced
    );
    assert_eq!(
        game.youth_scouting_assignments[0].target_position,
        Some(Position::Defender)
    );
}

#[test]
fn start_youth_scouting_respects_shared_scout_capacity() {
    let mut game = make_game();
    send_scout(&mut game, "scout1", "p2").unwrap();
    let result = start_youth_scouting(
        &mut game,
        "scout1",
        YouthScoutingRegion::Domestic,
        YouthScoutingObjective::Balanced,
        Some(Position::Forward),
    );

    assert_eq!(
        result.unwrap_err(),
        "be.error.scouting.scoutAssignmentFull?currentCount=1&maxSlots=1"
    );
}

#[test]
fn send_scout_rejects_when_scout_has_youth_assignment() {
    let mut game = make_game();
    start_youth_scouting(
        &mut game,
        "scout1",
        YouthScoutingRegion::Domestic,
        YouthScoutingObjective::Balanced,
        Some(Position::Forward),
    )
    .unwrap();

    let result = send_scout(&mut game, "scout1", "p2");

    assert_eq!(
        result.unwrap_err(),
        "be.error.scouting.scoutAssignmentFull?currentCount=1&maxSlots=1"
    );
}

#[test]
fn start_youth_scouting_rejects_duplicate_search_profile() {
    let mut game = make_game();
    game.staff.push(make_scout("scout2", "team1", 70, 70));

    start_youth_scouting(
        &mut game,
        "scout1",
        YouthScoutingRegion::Domestic,
        YouthScoutingObjective::Balanced,
        Some(Position::Defender),
    )
    .unwrap();

    let result = start_youth_scouting(
        &mut game,
        "scout2",
        YouthScoutingRegion::Domestic,
        YouthScoutingObjective::Balanced,
        Some(Position::Defender),
    );

    assert_eq!(
        result.unwrap_err(),
        "be.error.scouting.youthSearchAlreadyActive"
    );
}

// ---------------------------------------------------------------------------
// process_scouting — report generation
// ---------------------------------------------------------------------------

fn complete_scouting(game: &mut Game) {
    // Advance enough days for the assignment to complete
    for _ in 0..10 {
        process_scouting(game);
        game.clock.advance_days(1);
    }
}

/// The letters about cancelled scouting, by body key.
fn cancellation_letters(game: &Game) -> Vec<&InboxMessage> {
    game.messages
        .iter()
        .filter(|message| {
            message.subject_key.as_deref() == Some("be.msg.scoutingCancelled.subject")
        })
        .collect()
}

fn scout_reports(game: &Game) -> usize {
    game.messages
        .iter()
        .filter(|message| message.subject_key.as_deref() == Some("be.msg.scoutReport.subject"))
        .count()
}

/// Given a scout sent to watch a player; when he leaves the club before the report is due and
/// the days run out; then no report arrives from him, and the user is told the assignment was
/// cancelled (#476: a released scout still reported, and one gone from the game left the
/// assignment to end in silence).
#[test]
fn a_scout_who_left_the_club_cancels_his_report_with_a_letter() {
    let mut game = make_game();
    send_scout(&mut game, "scout1", "p2").unwrap();
    game.staff[0].team_id = None;

    complete_scouting(&mut game);

    assert_eq!(scout_reports(&game), 0);
    let letters = cancellation_letters(&game);
    assert_eq!(letters.len(), 1);
    assert_eq!(
        letters[0].body_key.as_deref(),
        Some("be.msg.scoutingCancelled.body")
    );
    assert_eq!(letters[0].i18n_params["player"], "Target Player");
    // The letter carries the player, so the inbox shows his card.
    assert_eq!(letters[0].context.player_id.as_deref(), Some("p2"));
    assert!(game.scouting_assignments.is_empty());
}

/// Given a scout sent to watch a player; when the scout leaves and the player is gone from the
/// game too before the report is due; then the user still gets the letter, worded without the
/// player's name.
#[test]
fn a_scout_who_left_after_a_player_who_is_gone_still_cancels_with_a_letter() {
    let mut game = make_game();
    send_scout(&mut game, "scout1", "p2").unwrap();
    game.staff[0].team_id = None;
    game.players.retain(|player| player.id != "p2");

    complete_scouting(&mut game);

    let letters = cancellation_letters(&game);
    assert_eq!(letters.len(), 1);
    assert_eq!(
        letters[0].body_key.as_deref(),
        Some("be.msg.scoutingCancelled.bodyWithoutPlayer")
    );
    assert!(game.scouting_assignments.is_empty());
}

/// Given a scout sent to watch a player; when the scout is gone from the game altogether before
/// the report is due; then the user is told the assignment was cancelled.
#[test]
fn a_scout_gone_from_the_game_cancels_his_report_with_a_letter() {
    let mut game = make_game();
    send_scout(&mut game, "scout1", "p2").unwrap();
    game.staff.clear();

    complete_scouting(&mut game);

    assert_eq!(scout_reports(&game), 0);
    assert_eq!(cancellation_letters(&game).len(), 1);
}

/// Given a scout on a youth search; when he leaves the club before it ends; then no youth report
/// or recruits arrive, and the user is told the search was called off.
#[test]
fn a_scout_who_left_the_club_calls_off_his_youth_search_with_a_letter() {
    let mut game = make_game();
    let players_before = game.players.len();
    start_youth_scouting(
        &mut game,
        "scout1",
        YouthScoutingRegion::Domestic,
        YouthScoutingObjective::Balanced,
        Some(Position::Defender),
    )
    .unwrap();
    game.staff[0].team_id = Some("team2".to_string());

    complete_scouting(&mut game);

    assert!(game.messages.iter().all(|message| {
        message.subject_key.as_deref() != Some("be.msg.youthRecruitmentReport.subject")
    }));
    assert_eq!(game.players.len(), players_before);
    let letters = cancellation_letters(&game);
    assert_eq!(letters.len(), 1);
    assert_eq!(
        letters[0].body_key.as_deref(),
        Some("be.msg.scoutingCancelled.youthBody")
    );
    assert!(game.youth_scouting_assignments.is_empty());
}

#[test]
fn process_scouting_generates_report_message() {
    let mut game = make_game();
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);

    let scout_msgs: Vec<&InboxMessage> = game
        .messages
        .iter()
        .filter(|m| m.category == MessageCategory::ScoutReport)
        .collect();
    assert_eq!(
        scout_msgs.len(),
        1,
        "Should produce exactly one scout report"
    );
}

#[test]
fn report_has_scout_report_data() {
    let mut game = make_game();
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);

    let msg = game
        .messages
        .iter()
        .find(|m| m.category == MessageCategory::ScoutReport)
        .expect("Should have a scout report");

    let report = msg
        .context
        .scout_report
        .as_ref()
        .expect("Should have scout_report data in context");

    assert_eq!(report.player_id, "p2");
    assert_eq!(report.player_name, "Target Player");
    assert_eq!(report.nationality, "BR");
    assert!(report.team_name.is_some(), "Should have team name");
    assert_eq!(report.team_name.as_deref(), Some("Rival FC"));
}

/// Given a scouted player whose position is the coarse Defender group but who is a left back
/// When the scout's report is built
/// Then it names the left back: the card shows the natural position, not the group.
#[test]
fn the_report_carries_the_natural_position_not_the_coarse_group() {
    let mut game = make_game();
    let target = game.players.iter_mut().find(|p| p.id == "p2").unwrap();
    target.position = Position::Defender;
    target.natural_position = Position::LeftBack;
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);

    let report = game
        .messages
        .iter()
        .find(|m| m.category == MessageCategory::ScoutReport)
        .and_then(|m| m.context.scout_report.as_ref())
        .expect("a scout report");

    assert_eq!(report.position, "LeftBack");
}

#[test]
fn process_scouting_completes_youth_recruitment_report() {
    let mut game = make_game();
    let initial_player_count = game.players.len();

    start_youth_scouting(
        &mut game,
        "scout1",
        YouthScoutingRegion::Domestic,
        YouthScoutingObjective::Balanced,
        Some(Position::Defender),
    )
    .unwrap();
    complete_scouting(&mut game);

    assert_eq!(game.players.len(), initial_player_count);
    assert!(game.youth_scouting_assignments.is_empty());

    let msg = game
        .messages
        .iter()
        .find(|message| {
            message.subject_key.as_deref() == Some("be.msg.youthRecruitmentReport.subject")
        })
        .expect("expected a youth recruitment report");
    assert_eq!(msg.category, MessageCategory::ScoutReport);
    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.youthRecruitmentReport.subject")
    );
    assert!(matches!(
        msg.body_key.as_deref(),
        Some("be.msg.youthRecruitmentReport.bodyTargeted")
    ));
    assert!(msg.context.player_id.is_none());
    assert_eq!(
        msg.context.youth_target_position.as_deref(),
        Some("Defender")
    );
    assert_eq!(msg.context.youth_search_region.as_deref(), Some("Domestic"));
    assert_eq!(
        msg.context.youth_search_objective.as_deref(),
        Some("Balanced")
    );
    assert_eq!(msg.sender_role_key.as_deref(), Some("be.role.scout"));
    assert_eq!(
        msg.i18n_params.get("regionLabel"),
        Some(&"scouting.regionDomestic".to_string())
    );
    assert_eq!(
        msg.i18n_params.get("objectiveLabel"),
        Some(&"scouting.objectiveBalanced".to_string())
    );
    let prospects = msg
        .context
        .youth_prospects
        .as_ref()
        .expect("expected youth prospects in message context");
    assert_eq!(prospects.len(), 3);
    assert!(prospects.iter().all(|prospect| prospect.team_id.is_none()));
    assert!(
        prospects
            .iter()
            .all(|prospect| prospect.position.to_group_position() == Position::Defender)
    );
    assert_eq!(msg.actions.len(), 3);
    assert!(
        msg.actions
            .iter()
            .all(|action| matches!(action.action_type, ActionType::ChooseOption { .. }))
    );
}

#[test]
fn youth_recruitment_response_signs_selected_prospect() {
    let mut game = make_game();
    start_youth_scouting(
        &mut game,
        "scout1",
        YouthScoutingRegion::Domestic,
        YouthScoutingObjective::Balanced,
        Some(Position::Defender),
    )
    .unwrap();
    complete_scouting(&mut game);

    let message = game
        .messages
        .iter()
        .find(|candidate| {
            candidate.subject_key.as_deref() == Some("be.msg.youthRecruitmentReport.subject")
        })
        .expect("expected youth recruitment report")
        .clone();
    let action_id = message.actions[0].id.clone();
    let prospect_id = action_id.trim_start_matches("prospect:").to_string();

    let effect = apply_youth_recruitment_response(&mut game, &message.id, &action_id, "sign")
        .expect("expected sign effect");

    assert_eq!(effect.message, "");
    assert_eq!(effect.i18n_key, "be.msg.youthRecruitment.effect.sign");
    let signed_player = game
        .players
        .iter()
        .find(|player| player.id == prospect_id)
        .expect("expected signed player in game state");
    assert_eq!(signed_player.team_id.as_deref(), Some("team1"));
    assert_eq!(signed_player.squad_role, domain::player::SquadRole::Youth);
    let updated_message = game
        .messages
        .iter()
        .find(|candidate| candidate.id == message.id)
        .expect("expected updated report message");
    assert!(updated_message.actions[0].resolved);
    assert!(!updated_message.actions[1].resolved);
    let updated_prospects = updated_message
        .context
        .youth_prospects
        .as_ref()
        .expect("expected remaining prospects in report");
    let signed_prospect = updated_prospects
        .iter()
        .find(|player| player.id == prospect_id)
        .expect("expected signed prospect to remain visible");
    assert_eq!(signed_prospect.team_id.as_deref(), Some("team1"));
}

fn youth_report_with_a_prospect() -> (Game, String, String, String) {
    let mut game = make_game();
    start_youth_scouting(
        &mut game,
        "scout1",
        YouthScoutingRegion::Domestic,
        YouthScoutingObjective::Balanced,
        Some(Position::Defender),
    )
    .unwrap();
    complete_scouting(&mut game);
    let message = game
        .messages
        .iter()
        .find(|candidate| {
            candidate.subject_key.as_deref() == Some("be.msg.youthRecruitmentReport.subject")
        })
        .expect("expected youth recruitment report")
        .clone();
    let action_id = message.actions[0].id.clone();
    let prospect_id = action_id.trim_start_matches("prospect:").to_string();
    (game, message.id, action_id, prospect_id)
}

/// Given a recruit who later moves to another club, when his original report is read,
/// then it still quotes the proposed terms and never receives the new club's contract.
#[test]
fn a_youth_report_keeps_the_offer_without_tracking_later_pay() {
    use domain::contract_ledger::{ContractRecord, ContractSource};
    use domain::player::{PlayerMovementEntry, PlayerMovementKind};

    fn by_id<'a>(rows: &'a serde_json::Value, id: &str) -> &'a serde_json::Value {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .unwrap()
    }

    let (mut game, message_id, action_id, prospect_id) = youth_report_with_a_prospect();
    let offer = message(&game, &message_id)
        .context
        .youth_prospects
        .as_ref()
        .unwrap()
        .iter()
        .find(|p| p.id == prospect_id)
        .unwrap()
        .wage();
    assert!(offer > 0);
    apply_youth_recruitment_response(&mut game, &message_id, &action_id, "sign").unwrap();
    let player = game
        .players
        .iter_mut()
        .find(|p| p.id == prospect_id)
        .unwrap();
    player.team_id = Some("team2".into());
    player
        .record_movement(PlayerMovementEntry {
            from_team_id: Some("team1".into()),
            to_team_id: Some("team2".into()),
            contract: Some(ContractRecord {
                start: Some("2025-07-01".into()),
                end: Some("2028-06-30".into()),
                weekly_wage: 37_951,
                source: ContractSource::Transfer,
            }),
            ..PlayerMovementEntry::new("2025-07-01", PlayerMovementKind::PermanentTransfer)
        })
        .unwrap();

    let copy = serde_json::to_value(&game).unwrap();
    let report = by_id(&copy["messages"], &message_id);
    let quoted = by_id(&report["context"]["youth_prospects"], &prospect_id);
    let now = by_id(&copy["players"], &prospect_id);

    assert_eq!(quoted["wage"], offer);
    assert_eq!(quoted["movement_history"], serde_json::json!([]));
    assert!(now["wage"].is_null());
    let transfer = &now["movement_history"][1];
    assert_eq!(transfer["to_team_id"], "team2");
    assert_eq!(transfer["contract"]["source"], "transfer");
    assert!(transfer["contract"].get("weekly_wage").is_none());
}

/// Given a youth report whose prospect was signed and has since retired into the archive,
/// when the report's sign action is replayed, then the archived person is not admitted again.
#[test]
fn replaying_a_sign_action_cannot_bring_back_an_archived_player() {
    let (mut game, message_id, action_id, prospect_id) = youth_report_with_a_prospect();
    apply_youth_recruitment_response(&mut game, &message_id, &action_id, "sign")
        .expect("the first signing works");
    let index = game
        .players
        .iter()
        .position(|player| player.id == prospect_id)
        .expect("he was signed");
    let mut retired = game.players.remove(index);
    retired.retired = true;
    game.retired_players
        .push(domain::retired_player::RetiredPlayer::from_player(
            &retired,
            "2040-06-30",
            2040,
        ));
    game.messages
        .iter_mut()
        .find(|message| message.id == message_id)
        .unwrap()
        .actions[0]
        .resolved = false;

    let replay = apply_youth_recruitment_response(&mut game, &message_id, &action_id, "sign");

    assert!(replay.is_none());
    assert!(game.players.iter().all(|player| player.id != prospect_id));
}

/// Given a sign action that is already resolved, when it is replayed, then nobody is signed twice
/// and the roster is unchanged.
#[test]
fn replaying_a_resolved_sign_action_signs_nobody() {
    let (mut game, message_id, action_id, prospect_id) = youth_report_with_a_prospect();
    apply_youth_recruitment_response(&mut game, &message_id, &action_id, "sign")
        .expect("the first signing works");
    game.players.retain(|player| player.id != prospect_id);

    let replay = apply_youth_recruitment_response(&mut game, &message_id, &action_id, "sign");

    assert!(replay.is_none());
    assert!(game.players.iter().all(|player| player.id != prospect_id));
}

#[test]
fn youth_recruitment_response_shortlists_selected_prospect() {
    let mut game = make_game();
    start_youth_scouting(
        &mut game,
        "scout1",
        YouthScoutingRegion::International,
        YouthScoutingObjective::HighPotential,
        Some(Position::Forward),
    )
    .unwrap();
    complete_scouting(&mut game);

    let message = game
        .messages
        .iter()
        .find(|candidate| {
            candidate.subject_key.as_deref() == Some("be.msg.youthRecruitmentReport.subject")
        })
        .expect("expected youth recruitment report")
        .clone();
    let action_id = message.actions[1].id.clone();

    let effect = apply_youth_recruitment_response(&mut game, &message.id, &action_id, "shortlist")
        .expect("expected shortlist effect");

    assert_eq!(effect.message, "");
    assert_eq!(
        effect.i18n_key,
        "be.msg.youthRecruitment.effect.shortlist".to_string()
    );
    assert!(game.messages.iter().any(|candidate| {
        candidate.subject_key.as_deref() == Some("be.msg.youthRecruitmentShortlist.subject")
    }));
    let updated_message = game
        .messages
        .iter()
        .find(|candidate| candidate.id == message.id)
        .expect("expected updated original report message");
    assert_eq!(
        updated_message
            .context
            .youth_prospects
            .as_ref()
            .expect("expected remaining prospects")
            .len(),
        2
    );
}

#[test]
fn youth_recruitment_response_discard_removes_only_selected_prospect() {
    let mut game = make_game();
    start_youth_scouting(
        &mut game,
        "scout1",
        YouthScoutingRegion::Domestic,
        YouthScoutingObjective::ReadySoon,
        Some(Position::Midfielder),
    )
    .unwrap();
    complete_scouting(&mut game);

    let message = game
        .messages
        .iter()
        .find(|candidate| {
            candidate.subject_key.as_deref() == Some("be.msg.youthRecruitmentReport.subject")
        })
        .expect("expected youth recruitment report")
        .clone();
    let action_id = message.actions[0].id.clone();

    apply_youth_recruitment_response(&mut game, &message.id, &action_id, "discard")
        .expect("expected discard effect");

    let updated_message = game
        .messages
        .iter()
        .find(|candidate| candidate.id == message.id)
        .expect("expected updated report message");
    assert_eq!(updated_message.actions.len(), 2);
    assert_eq!(
        updated_message
            .context
            .youth_prospects
            .as_ref()
            .expect("expected remaining prospects")
            .len(),
        2
    );
}

#[test]
fn report_has_i18n_keys() {
    let mut game = make_game();
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);

    let msg = game
        .messages
        .iter()
        .find(|m| m.category == MessageCategory::ScoutReport)
        .unwrap();

    assert!(msg.subject_key.is_some());
    assert!(msg.body_key.is_some());
    assert!(msg.sender_key.is_some());
    assert!(msg.sender_role_key.is_some());

    let report = msg.context.scout_report.as_ref().unwrap();
    assert!(
        report.rating_key.starts_with("common.scoutRatings."),
        "rating_key should be an i18n key: {}",
        report.rating_key
    );
    assert!(
        report.potential_key.starts_with("common.scoutPotential."),
        "potential_key should be an i18n key: {}",
        report.potential_key
    );
    assert!(
        report.confidence_key.starts_with("common.scoutConfidence."),
        "confidence_key should be an i18n key: {}",
        report.confidence_key
    );
}

// ---------------------------------------------------------------------------
// Discovery mechanic — attribute reveal count
// ---------------------------------------------------------------------------

fn count_revealed(report: &ScoutReportData) -> usize {
    [
        report.pace,
        report.shooting,
        report.passing,
        report.dribbling,
        report.defending,
        report.physical,
    ]
    .iter()
    .filter(|a| a.is_some())
    .count()
}

#[test]
fn high_ability_scout_reveals_all_attrs() {
    let mut game = make_game();
    // Scout already has judging_ability = 80
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);

    let report = game
        .messages
        .iter()
        .find(|m| m.category == MessageCategory::ScoutReport)
        .unwrap()
        .context
        .scout_report
        .as_ref()
        .unwrap();

    assert_eq!(
        count_revealed(report),
        6,
        "High ability scout should reveal all 6 attrs"
    );
    assert!(
        report.condition.is_some(),
        "High ability should reveal condition"
    );
    assert!(report.morale.is_some(), "High ability should reveal morale");
    assert_eq!(report.confidence_key, "common.scoutConfidence.high");
}

#[test]
fn medium_ability_scout_reveals_5_attrs() {
    let mut game = make_game();
    game.staff[0].attributes.judging_ability = 65;
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);

    let report = game
        .messages
        .iter()
        .find(|m| m.category == MessageCategory::ScoutReport)
        .unwrap()
        .context
        .scout_report
        .as_ref()
        .unwrap();

    assert_eq!(
        count_revealed(report),
        5,
        "Medium ability scout should reveal 5 attrs"
    );
    assert!(
        report.condition.is_some(),
        "Medium ability should reveal condition"
    );
    assert!(
        report.morale.is_none(),
        "Medium ability should NOT reveal morale"
    );
    assert_eq!(report.confidence_key, "common.scoutConfidence.moderate");
}

#[test]
fn low_ability_scout_reveals_3_attrs() {
    let mut game = make_game();
    game.staff[0].attributes.judging_ability = 45;
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);

    let report = game
        .messages
        .iter()
        .find(|m| m.category == MessageCategory::ScoutReport)
        .unwrap()
        .context
        .scout_report
        .as_ref()
        .unwrap();

    assert_eq!(
        count_revealed(report),
        3,
        "Low ability scout should reveal 3 attrs"
    );
    assert!(
        report.condition.is_none(),
        "Low ability should NOT reveal condition"
    );
    assert!(
        report.morale.is_none(),
        "Low ability should NOT reveal morale"
    );
    assert_eq!(report.confidence_key, "common.scoutConfidence.low");
}

#[test]
fn very_low_ability_scout_reveals_2_attrs() {
    let mut game = make_game();
    game.staff[0].attributes.judging_ability = 25;
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);

    let report = game
        .messages
        .iter()
        .find(|m| m.category == MessageCategory::ScoutReport)
        .unwrap()
        .context
        .scout_report
        .as_ref()
        .unwrap();

    assert_eq!(
        count_revealed(report),
        2,
        "Very low ability scout should reveal 2 attrs"
    );
    assert_eq!(report.confidence_key, "common.scoutConfidence.low");
}

// ---------------------------------------------------------------------------
// Fuzzed attribute accuracy
// ---------------------------------------------------------------------------

#[test]
fn high_ability_scout_attrs_are_close_to_real() {
    // With judging_ability 80+, noise range is ±2
    // Run multiple times to check range statistically
    for _ in 0..10 {
        let mut game = make_game();
        send_scout(&mut game, "scout1", "p2").unwrap();
        complete_scouting(&mut game);

        let report = game
            .messages
            .iter()
            .find(|m| m.category == MessageCategory::ScoutReport)
            .unwrap()
            .context
            .scout_report
            .as_ref()
            .unwrap();

        // Real pace is 70, with noise ±2 → should be in [68, 72]
        if let Some(pace) = report.pace {
            assert!(
                (65..=75).contains(&pace),
                "High-ability fuzzed pace {} should be close to real value 70",
                pace
            );
        }
    }
}

#[test]
fn low_ability_scout_attrs_have_more_noise() {
    // With judging_ability 25, noise range is ±12
    let mut game = make_game();
    game.staff[0].attributes.judging_ability = 25;
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);

    let report = game
        .messages
        .iter()
        .find(|m| m.category == MessageCategory::ScoutReport)
        .unwrap()
        .context
        .scout_report
        .as_ref()
        .unwrap();

    // Just verify values are in valid range (1-99)
    for v in [
        report.pace,
        report.shooting,
        report.passing,
        report.dribbling,
        report.defending,
        report.physical,
    ]
    .into_iter()
    .flatten()
    {
        assert!(
            (1..=99).contains(&v),
            "Fuzzed value {} should be in [1, 99]",
            v
        );
    }
}

// ---------------------------------------------------------------------------
// Potential assessment depends on judging_potential
// ---------------------------------------------------------------------------

#[test]
fn high_judging_potential_gives_specific_assessment() {
    let mut game = make_game();
    game.staff[0].attributes.judging_potential = 75;
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);

    let report = game
        .messages
        .iter()
        .find(|m| m.category == MessageCategory::ScoutReport)
        .unwrap()
        .context
        .scout_report
        .as_ref()
        .unwrap();

    // With high judging_potential (>=70), should get a specific potential key
    assert!(
        report.potential_key != "common.scoutPotential.unclear",
        "High judging_potential should give a specific assessment, got: {}",
        report.potential_key
    );
}

#[test]
fn low_judging_potential_gives_unclear_assessment() {
    let mut game = make_game();
    game.staff[0].attributes.judging_potential = 40;
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);

    let report = game
        .messages
        .iter()
        .find(|m| m.category == MessageCategory::ScoutReport)
        .unwrap()
        .context
        .scout_report
        .as_ref()
        .unwrap();

    assert_eq!(
        report.potential_key, "common.scoutPotential.unclear",
        "Low judging_potential should give unclear assessment"
    );
}

// ---------------------------------------------------------------------------
// Assignment removal after completion
// ---------------------------------------------------------------------------

#[test]
fn completed_assignment_is_removed() {
    let mut game = make_game();
    send_scout(&mut game, "scout1", "p2").unwrap();
    assert_eq!(game.scouting_assignments.len(), 1);
    complete_scouting(&mut game);
    assert_eq!(
        game.scouting_assignments.len(),
        0,
        "Completed assignments should be removed"
    );
}

/// Signing a scouted youth is a contract made in the middle of a career. It has to
/// be in his history like any other signing, or he carries a wage and an end date
/// that nothing in his ledger explains.
#[test]
fn signing_a_scouted_youth_records_a_free_agent_contract() {
    let mut game = make_game();
    start_youth_scouting(
        &mut game,
        "scout1",
        YouthScoutingRegion::Domestic,
        YouthScoutingObjective::Balanced,
        Some(Position::Defender),
    )
    .unwrap();
    complete_scouting(&mut game);
    let message = game
        .messages
        .iter()
        .find(|candidate| {
            candidate.subject_key.as_deref() == Some("be.msg.youthRecruitmentReport.subject")
        })
        .expect("expected youth recruitment report")
        .clone();
    let action_id = message.actions[0].id.clone();
    let prospect_id = action_id.trim_start_matches("prospect:").to_string();
    let today = game.clock.today().to_iso();

    apply_youth_recruitment_response(&mut game, &message.id, &action_id, "sign")
        .expect("expected sign effect");

    let signed = game
        .players
        .iter()
        .find(|player| player.id == prospect_id)
        .expect("expected signed player in game state");
    let entry = signed
        .movement_history
        .last()
        .expect("the signing is in his history");
    assert_eq!(
        entry.kind,
        domain::player::PlayerMovementKind::FreeAgentSigning
    );
    assert_eq!(entry.to_team_id.as_deref(), Some("team1"));
    let record = entry
        .contract
        .as_ref()
        .expect("the entry carries the contract");
    assert_eq!(
        record.source,
        domain::contract_ledger::ContractSource::FreeAgent
    );
    assert_eq!(record.start.as_deref(), Some(today.as_str()));
    assert!(
        record
            .end
            .as_deref()
            .is_some_and(|end| end > today.as_str()),
        "a youth contract ends after it starts: {:?}",
        record.end
    );
    assert!(record.weekly_wage > 0);
    assert_eq!(signed.wage(), record.weekly_wage);
    assert_eq!(signed.contract_start(), Some(today.as_str()));
}

// ---------------------------------------------------------------------------
// A youth scout's prospects come from the game's seed
// ---------------------------------------------------------------------------

/// A save with a scout already sent abroad. Built once and cloned, because the assignment's
/// id is minted when it starts and two starts are two different saves.
fn game_with_a_scout_abroad() -> Game {
    let mut game = make_game();
    start_youth_scouting(
        &mut game,
        "scout1",
        YouthScoutingRegion::International,
        YouthScoutingObjective::HighPotential,
        None,
    )
    .unwrap();
    game
}

fn youth_report_after_scouting(save: &Game, seed: u64) -> String {
    let mut game = save.clone();
    game.seed = seed;
    complete_scouting(&mut game);
    game.messages
        .iter()
        .filter(|message| {
            message.subject_key.as_deref() == Some("be.msg.youthRecruitmentReport.subject")
        })
        .map(|message| serde_json::to_value(message).unwrap().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Given a scout sent to find young talent abroad,
/// When the assignment is played out twice from the same seed, and once from another,
/// Then the same prospects come back, and others from another seed.
#[test]
fn a_youth_scouts_prospects_are_the_same_from_the_same_seed() {
    let save = game_with_a_scout_abroad();
    let report = youth_report_after_scouting(&save, 7);

    assert!(!report.is_empty(), "the scout must have reported");
    assert_eq!(report, youth_report_after_scouting(&save, 7));
    assert_ne!(report, youth_report_after_scouting(&save, 8));
}

/// Given a scout who would report a youngster with the surname of a player of the club
/// When he comes back
/// Then the youngster in his report has another surname.
#[test]
fn a_youth_report_has_no_youngster_with_a_team_mates_surname() {
    let surnames = |save: &Game| -> Vec<String> {
        let mut game = save.clone();
        complete_scouting(&mut game);
        let prospects = game
            .messages
            .iter()
            .find_map(|message| message.context.youth_prospects.as_ref());
        prospects
            .expect("a youth report")
            .iter()
            .map(|prospect| prospect.match_name.clone())
            .collect()
    };
    let mut save = game_with_a_scout_abroad();
    let taken = surnames(&save)[0].clone();
    let team_mate = save
        .players
        .iter_mut()
        .find(|player| player.team_id.as_deref() == Some("team1"));
    team_mate.expect("a player of the club").match_name = taken.clone();

    assert!(!surnames(&save).contains(&taken));
}

/// Given the same save and the same order to a scout, given twice,
/// When the assignment is created,
/// Then it has the same id both times — what the scout later finds is keyed by it, and a
///      replay starts from the same save, not from the same minted ids.
#[test]
fn a_scouting_assignment_has_an_id_made_from_what_it_is() {
    let youth_id = || {
        game_with_a_scout_abroad()
            .youth_scouting_assignments
            .first()
            .expect("an assignment")
            .id
            .clone()
    };
    let player_id = || {
        let mut game = make_game();
        send_scout(&mut game, "scout1", "p2").unwrap();
        game.scouting_assignments[0].id.clone()
    };

    assert_eq!(youth_id(), youth_id());
    assert_eq!(player_id(), player_id());
    let mut other = make_game();
    start_youth_scouting(
        &mut other,
        "scout1",
        YouthScoutingRegion::Domestic,
        YouthScoutingObjective::HighPotential,
        None,
    )
    .unwrap();
    assert_ne!(youth_id(), other.youth_scouting_assignments[0].id);
}

// ---------------------------------------------------------------------------
// process_scouting — scouted-player snapshots (#338)
// ---------------------------------------------------------------------------

/// Given a scout sent to a player at another club
/// When the assignment completes
/// Then the game records that player as scouted, dated, with the attributes the scout saw
#[test]
fn a_completed_assignment_records_the_scouted_player() {
    let mut game = make_game();
    let seen = game
        .players
        .iter()
        .find(|p| p.id == "p2")
        .unwrap()
        .attributes
        .clone();
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);

    assert_eq!(game.scouted_players.len(), 1);
    let scouted = &game.scouted_players[0];
    assert_eq!(scouted.player_id, "p2");
    assert!(scouted.scouted_on.as_str() >= "2025-06-15");
    assert_eq!(scouted.attributes.pace, seen.pace);
    assert_eq!(scouted.attributes.passing, seen.passing);
}

/// Given a player scouted earlier
/// When his attributes change afterwards
/// Then the record keeps what the scout saw
#[test]
fn a_scouted_snapshot_does_not_follow_later_attribute_changes() {
    let mut game = make_game();
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);
    let pace_seen = game.scouted_players[0].attributes.pace;

    game.players
        .iter_mut()
        .find(|p| p.id == "p2")
        .unwrap()
        .attributes
        .pace = pace_seen + 5;

    assert_eq!(game.scouted_players[0].attributes.pace, pace_seen);
}

/// Given a player whose true potential is 70, and a scout with an eye for potential of 75
/// When the scout's assignment on him completes
/// Then the report keeps the scout's name and his opinion of the potential: a range 8 points wide
///      (his band) that holds the true 70, the same range his eye always gives that player
#[test]
fn a_finished_scouting_job_stores_the_scouts_opinion_and_name() {
    let mut game = make_game();
    game.players
        .iter_mut()
        .find(|p| p.id == "p2")
        .unwrap()
        .potential = 70;
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);

    let report = &game.scouted_players[0];
    let range = report.potential.expect("the scout gives a range");
    assert_eq!(report.scout_name.as_deref(), Some("Scout Nrscout1"));
    assert_eq!(range.high - range.low, 8);
    assert!(range.low <= 70 && 70 <= range.high, "{range:?}");
    assert_eq!(
        range,
        ofm_core::potential_opinion::judged_range("p2", "scout1", 70, 75)
    );
}

/// Given a player already scouted
/// When a second assignment on him completes later
/// Then there is still one record, with the newer date and attributes
#[test]
fn scouting_a_player_again_replaces_the_record() {
    let mut game = make_game();
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);
    let first_scouted_on = game.scouted_players[0].scouted_on.clone();
    game.players
        .iter_mut()
        .find(|p| p.id == "p2")
        .unwrap()
        .attributes
        .pace = 99;
    send_scout(&mut game, "scout1", "p2").unwrap();
    complete_scouting(&mut game);

    assert_eq!(game.scouted_players.len(), 1);
    assert_eq!(game.scouted_players[0].attributes.pace, 99);
    assert!(game.scouted_players[0].scouted_on.as_str() > first_scouted_on.as_str());
}

// ---------------------------------------------------------------------------
// The youth report's opinion of each prospect's potential (B3d)
// ---------------------------------------------------------------------------

/// The opinion the youth report `message_id` gives of `prospect_id`, as its screen reads it.
fn report_opinion_of(
    game: &Game,
    message_id: &str,
    prospect_id: &str,
) -> Option<ofm_core::potential_opinion::PotentialOpinion> {
    ofm_core::player_knowledge::youth_prospect_opinions(game, message_id).remove(prospect_id)
}

fn message<'a>(game: &'a Game, message_id: &str) -> &'a InboxMessage {
    game.messages
        .iter()
        .find(|message| message.id == message_id)
        .expect("the message")
}

/// Given a youth scouting assignment for scout1 (Scout Nrscout1, an eye of 75)
/// When the report arrives
/// Then it gives his opinion of every prospect: a fairly sure range of 8 that holds the prospect's
///      potential, in his name, dated the report's day, and current
#[test]
fn a_youth_report_gives_the_scouts_opinion_of_each_prospect() {
    let (game, message_id, _, _) = youth_report_with_a_prospect();
    let report = message(&game, &message_id);
    let prospects = report.context.youth_prospects.as_ref().unwrap();

    for prospect in prospects {
        let opinion = report_opinion_of(&game, &message_id, &prospect.id).expect("an opinion");
        assert!(
            opinion.low <= prospect.potential && prospect.potential <= opinion.high,
            "{opinion:?} holds {}",
            prospect.potential
        );
        assert_eq!(opinion.high - opinion.low, 8);
        assert_eq!(
            opinion.source,
            ofm_core::potential_opinion::OpinionSource::Scout {
                scout_name: Some("Scout Nrscout1".to_string()),
                scouted_on: report.date.clone(),
                current: true,
            }
        );
    }
}

/// Given a youth report's prospect and the scout's opinion of him
/// When he is signed
/// Then his profile shows the same opinion: the same range, scout and day, now from his scout
///      report, as his coaches have not yet watched him for six weeks
#[test]
fn signing_a_prospect_hands_the_scouts_opinion_to_his_profile() {
    let (mut game, message_id, action_id, prospect_id) = youth_report_with_a_prospect();
    let before = report_opinion_of(&game, &message_id, &prospect_id).expect("an opinion");

    apply_youth_recruitment_response(&mut game, &message_id, &action_id, "sign").unwrap();

    let signed = game
        .players
        .iter()
        .find(|player| player.id == prospect_id)
        .unwrap();
    assert_eq!(
        ofm_core::player_knowledge::potential_opinion(&game, signed),
        Some(before)
    );
}

/// Given a youth report's prospect
/// When he is shortlisted
/// Then the shortlist message gives the same opinion of him as the report did
#[test]
fn shortlisting_a_prospect_keeps_the_scouts_opinion() {
    let (mut game, message_id, action_id, prospect_id) = youth_report_with_a_prospect();
    let before = report_opinion_of(&game, &message_id, &prospect_id).expect("an opinion");

    apply_youth_recruitment_response(&mut game, &message_id, &action_id, "shortlist").unwrap();

    let shortlist_id = format!("youth-shortlist-{prospect_id}");
    assert_eq!(
        report_opinion_of(&game, &shortlist_id, &prospect_id),
        Some(before)
    );
}

/// Given a youngster signed from his report, who then moves to a club that pays him 37,951
/// When the report's wages are asked
/// Then his is still the range of the offer in the report, and his value is as he is now
#[test]
fn a_youngster_who_moved_on_does_not_tell_his_new_clubs_pay() {
    use domain::contract_ledger::{ContractRecord, ContractSource};
    use domain::player::{PlayerMovementEntry, PlayerMovementKind};
    use ofm_core::player_knowledge::{youth_prospect_values, youth_prospect_wages};
    let (mut game, message_id, action_id, prospect_id) = youth_report_with_a_prospect();
    let offer = youth_prospect_wages(&game, &message_id)[&prospect_id];
    apply_youth_recruitment_response(&mut game, &message_id, &action_id, "sign").unwrap();
    let player = game.players.iter_mut().find(|one| one.id == prospect_id);
    let player = player.expect("he signed");
    player.team_id = Some("team2".into());
    player.market_value = 2_380_517;
    player
        .record_movement(PlayerMovementEntry {
            from_team_id: Some("team1".into()),
            to_team_id: Some("team2".into()),
            contract: Some(ContractRecord {
                start: Some("2025-07-01".into()),
                end: Some("2028-06-30".into()),
                weekly_wage: 37_951,
                source: ContractSource::Transfer,
            }),
            ..PlayerMovementEntry::new("2025-07-01", PlayerMovementKind::PermanentTransfer)
        })
        .unwrap();

    assert_eq!(
        youth_prospect_wages(&game, &message_id)[&prospect_id],
        offer
    );
    let value = youth_prospect_values(&game, &message_id)[&prospect_id];
    assert_eq!(value.from, 2_380_517);
}

/// Given a youth report's prospect, put on the shortlist
/// When the shortlist's wages are asked, and he is then signed from it
/// Then the range holds the wage he signs on, and his entry is answered
#[test]
fn a_shortlisted_prospects_wage_range_holds_what_he_signs_on() {
    let (mut game, message_id, action_id, prospect_id) = youth_report_with_a_prospect();
    apply_youth_recruitment_response(&mut game, &message_id, &action_id, "shortlist").unwrap();
    let shortlist_id = format!("youth-shortlist-{prospect_id}");
    let wage = ofm_core::player_knowledge::youth_prospect_wages(&game, &shortlist_id)[&prospect_id];

    apply_youth_recruitment_response(&mut game, &shortlist_id, &action_id, "sign").unwrap();

    let signed = game.players.iter().find(|player| player.id == prospect_id);
    let agreed = signed.expect("he signed").wage();
    assert!(agreed > 0);
    assert!(wage.from <= agreed && wage.to.is_some_and(|top| agreed < top));
    assert!(
        message(&game, &shortlist_id)
            .actions
            .iter()
            .all(|action| action.resolved)
    );
}

/// Given a shortlisted prospect whose own offer has run out, and was far under his worth
/// When the shortlist's wages are asked, and he is then signed
/// Then the range holds the club's standard wage he signs on, not the offer that ran out
#[test]
fn a_prospect_signed_late_is_on_a_wage_inside_his_range() {
    let (mut game, message_id, action_id, prospect_id) = youth_report_with_a_prospect();
    apply_youth_recruitment_response(&mut game, &message_id, &action_id, "shortlist").unwrap();
    let shortlist_id = format!("youth-shortlist-{prospect_id}");
    let letter = game.messages.iter_mut().find(|one| one.id == shortlist_id);
    let prospects = letter.unwrap().context.youth_prospects.as_mut().unwrap();
    prospects[0].stage_wage(20);
    prospects[0].stage_contract_end(Some("2020-06-30".to_string()));
    let wage = ofm_core::player_knowledge::youth_prospect_wages(&game, &shortlist_id)[&prospect_id];

    apply_youth_recruitment_response(&mut game, &shortlist_id, &action_id, "sign").unwrap();

    let signed = game.players.iter().find(|player| player.id == prospect_id);
    let agreed = signed.expect("he signed").wage();
    assert!(agreed > 20, "he signed on standard terms: {agreed}");
    assert!(wage.from <= agreed && wage.to.is_some_and(|top| agreed < top));
}

/// Given a youth report written before reports carried an opinion (its context has none)
/// When its prospects' opinions are read, and one of them is signed
/// Then it gives no opinion of any of them, and signing works and writes no scout report
#[test]
fn an_old_youth_report_gives_no_opinion_and_still_signs() {
    let (mut game, message_id, action_id, prospect_id) = youth_report_with_a_prospect();
    game.messages
        .iter_mut()
        .find(|message| message.id == message_id)
        .unwrap()
        .context
        .youth_prospect_opinions = None;

    assert!(ofm_core::player_knowledge::youth_prospect_opinions(&game, &message_id).is_empty());
    apply_youth_recruitment_response(&mut game, &message_id, &action_id, "sign").expect("he signs");
    assert!(game.players.iter().any(|player| player.id == prospect_id));
    assert!(
        game.scouted_players
            .iter()
            .all(|report| report.player_id != prospect_id)
    );
}

/// Given a youth report's context saved before reports carried opinions (no such key in its JSON)
/// When it is read back
/// Then it reads, with no opinions
#[test]
fn a_youth_report_saved_before_opinions_still_reads() {
    let context: MessageContext = serde_json::from_value(serde_json::json!({
        "team_id": "team1",
        "player_id": null,
        "fixture_id": null,
        "match_result": null,
        "youth_prospects": []
    }))
    .expect("an old context reads");

    assert!(context.youth_prospect_opinions.is_none());
}

/// Given a youth report's prospect, his true potential stored with the report
/// When the game is copied for a reader, and then he is signed
/// Then the copy shows his potential as 0, and the signed player has his true potential
#[test]
fn signing_a_prospect_keeps_his_true_potential_though_no_reader_sees_it() {
    let (mut game, message_id, action_id, prospect_id) = youth_report_with_a_prospect();
    let truth = message(&game, &message_id)
        .context
        .youth_prospects
        .as_ref()
        .unwrap()
        .iter()
        .find(|prospect| prospect.id == prospect_id)
        .unwrap()
        .potential;
    assert!(truth > 0, "the prospect has a potential");

    let copy = serde_json::to_value(&game).unwrap();
    let report = copy["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["id"] == message_id.as_str())
        .unwrap();
    assert!(
        report["context"]["youth_prospects"]
            .as_array()
            .unwrap()
            .iter()
            .all(|prospect| prospect["potential"] == 0)
    );

    apply_youth_recruitment_response(&mut game, &message_id, &action_id, "sign").unwrap();

    let signed = game
        .players
        .iter()
        .find(|player| player.id == prospect_id)
        .unwrap();
    assert_eq!(signed.potential, truth);
}
