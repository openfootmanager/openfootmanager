use crate::game::{
    Game, ScoutedPlayer, ScoutingAssignment, YouthScoutingAssignment, YouthScoutingObjective,
    YouthScoutingRegion,
};
use domain::contract_ledger::ContractSource;
use domain::message::*;
use domain::player::{Player, PlayerMovementKind, Position, SquadRole};
use domain::staff::StaffRole;
use rand::RngExt;
use std::collections::HashMap;

const ERR_SCOUT_NOT_FOUND: &str = "be.error.scouting.scoutNotFound";
const ERR_STAFF_MEMBER_NOT_SCOUT: &str = "be.error.scouting.staffMemberNotScout";
const ERR_SCOUT_NOT_IN_TEAM: &str = "be.error.scouting.scoutNotInTeam";
const ERR_CANNOT_SCOUT_OWN_PLAYER: &str = "be.error.scouting.cannotScoutOwnPlayer";
const ERR_PLAYER_ALREADY_SCOUTED: &str = "be.error.scouting.playerAlreadyScouted";
const ERR_YOUTH_SEARCH_ALREADY_ACTIVE: &str = "be.error.scouting.youthSearchAlreadyActive";
const ERR_YOUTH_ASSIGNMENT_NOT_FOUND: &str = "be.error.scouting.youthAssignmentNotFound";
const ERR_SCOUT_ALREADY_ASSIGNED_TO_SEARCH: &str = "be.error.scouting.scoutAlreadyAssignedToSearch";

const INVALID_YOUTH_SCOUTING_REGION_ERROR: &str = "be.error.transfers.invalidYouthScoutingRegion";
const INVALID_YOUTH_SCOUTING_OBJECTIVE_ERROR: &str =
    "be.error.transfers.invalidYouthScoutingObjective";
const INVALID_YOUTH_SCOUTING_TARGET_POSITION_ERROR: &str =
    "be.error.transfers.invalidYouthScoutingTargetPosition";

/// A missing or empty region means `Domestic`. The only other accepted name is `International`.
pub fn parse_youth_region(value: Option<&str>) -> Result<YouthScoutingRegion, String> {
    match value {
        None | Some("") | Some("Domestic") => Ok(YouthScoutingRegion::Domestic),
        Some("International") => Ok(YouthScoutingRegion::International),
        Some(_) => Err(INVALID_YOUTH_SCOUTING_REGION_ERROR.to_string()),
    }
}

/// A missing or empty objective means `Balanced`. Agents may send `Potential` for
/// `HighPotential` or `Immediate` for `ReadySoon`.
pub fn parse_youth_objective(value: Option<&str>) -> Result<YouthScoutingObjective, String> {
    match value {
        None | Some("") | Some("Balanced") => Ok(YouthScoutingObjective::Balanced),
        Some("HighPotential" | "Potential") => Ok(YouthScoutingObjective::HighPotential),
        Some("ReadySoon" | "Immediate") => Ok(YouthScoutingObjective::ReadySoon),
        Some(_) => Err(INVALID_YOUTH_SCOUTING_OBJECTIVE_ERROR.to_string()),
    }
}

/// The position group a youth search looks for. The screen sends the group's name; an agent may
/// also send a position code, in any case.
pub fn parse_youth_target_position(value: Option<&str>) -> Result<Option<Position>, String> {
    let Some(value) = value.filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let position = match value.to_uppercase().as_str() {
        "GK" | "GOALKEEPER" => Position::Goalkeeper,
        "DF" | "DEFENDER" | "CB" | "LCB" | "RCB" | "LB" | "RB" | "LWB" | "RWB" => {
            Position::Defender
        }
        "MF" | "MIDFIELDER" | "DM" | "CDM" | "CM" | "LCM" | "RCM" | "AM" | "CAM" | "LM" | "RM" => {
            Position::Midfielder
        }
        "FW" | "FORWARD" | "ST" | "CF" | "LS" | "RS" | "LW" | "RW" | "LF" | "RF" => {
            Position::Forward
        }
        _ => return Err(INVALID_YOUTH_SCOUTING_TARGET_POSITION_ERROR.to_string()),
    };
    Ok(Some(position))
}

fn scouting_error_with_params(key: &str, params: &[(&str, String)]) -> String {
    if params.is_empty() {
        return key.to_string();
    }

    let query = params
        .iter()
        .map(|(name, value)| format!("{}={}", name, value))
        .collect::<Vec<_>>()
        .join("&");

    format!("{}?{}", key, query)
}

fn params(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Scouts can only handle one assignment at a time across player and youth scouting.
pub fn scout_max_assignments(judging_ability: u8) -> usize {
    let _ = judging_ability;
    1
}

fn scout_assignment_count(game: &Game, scout_id: &str) -> usize {
    game.scouting_assignments
        .iter()
        .filter(|assignment| assignment.scout_id == scout_id)
        .count()
        + game
            .youth_scouting_assignments
            .iter()
            .filter(|assignment| assignment.scout_id == scout_id)
            .count()
}

fn resolve_user_scout<'a>(
    game: &'a Game,
    scout_id: &str,
) -> Result<&'a domain::staff::Staff, String> {
    let user_team_id = game
        .manager
        .team_id
        .as_ref()
        .ok_or("be.error.noTeamAssigned")?;

    let scout = game
        .staff
        .iter()
        .find(|staff_member| staff_member.id == scout_id)
        .ok_or(ERR_SCOUT_NOT_FOUND)?;
    if scout.role != StaffRole::Scout {
        return Err(ERR_STAFF_MEMBER_NOT_SCOUT.to_string());
    }
    if scout.team_id.as_ref() != Some(user_team_id) {
        return Err(ERR_SCOUT_NOT_IN_TEAM.to_string());
    }

    Ok(scout)
}

fn assignment_days_for_player_scouting(judging_ability: u8) -> u32 {
    if judging_ability >= 80 {
        2
    } else if judging_ability >= 60 {
        3
    } else if judging_ability >= 40 {
        4
    } else {
        5
    }
}

fn assignment_days_for_youth_scouting(
    judging_potential: u8,
    region: YouthScoutingRegion,
    objective: YouthScoutingObjective,
) -> u32 {
    let base = if judging_potential >= 80 {
        4
    } else if judging_potential >= 60 {
        5
    } else if judging_potential >= 40 {
        6
    } else {
        7
    };

    let region_modifier = match region {
        YouthScoutingRegion::Domestic => 0,
        YouthScoutingRegion::International => 1,
    };
    let objective_modifier = match objective {
        YouthScoutingObjective::Balanced => 0,
        YouthScoutingObjective::HighPotential => 1,
        YouthScoutingObjective::ReadySoon => 0,
    };

    base + region_modifier + objective_modifier
}

/// Send a scout to evaluate a player. Returns an error string if invalid.
pub fn send_scout(game: &mut Game, scout_id: &str, player_id: &str) -> Result<(), String> {
    let user_team_id = game
        .manager
        .team_id
        .as_ref()
        .ok_or("be.error.noTeamAssigned")?;
    let scout = resolve_user_scout(game, scout_id)?;

    // Validate player exists and is not on user's team
    let player = game
        .players
        .iter()
        .find(|p| p.id == player_id)
        .ok_or("be.error.playerNotFound")?;
    if player.team_id.as_deref() == Some(user_team_id.as_str()) {
        return Err(ERR_CANNOT_SCOUT_OWN_PLAYER.to_string());
    }

    // Check scout capacity across both player and youth scouting.
    let max_slots = scout_max_assignments(scout.attributes.judging_ability);
    let current_count = scout_assignment_count(game, scout_id);
    if current_count >= max_slots {
        return Err(scouting_error_with_params(
            "be.error.scouting.scoutAssignmentFull",
            &[
                ("currentCount", current_count.to_string()),
                ("maxSlots", max_slots.to_string()),
            ],
        ));
    }

    // Check if player is already being scouted
    if game
        .scouting_assignments
        .iter()
        .any(|a| a.player_id == player_id)
    {
        return Err(ERR_PLAYER_ALREADY_SCOUTED.to_string());
    }

    // Create assignment (2-5 days depending on scout quality)
    let days = assignment_days_for_player_scouting(scout.attributes.judging_ability);

    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    game.scouting_assignments.push(ScoutingAssignment {
        // Made from what the assignment is, so a replay of the save starts the same one.
        id: crate::seed::derived_id(&["scouting", scout_id, player_id, &today]),
        scout_id: scout_id.to_string(),
        player_id: player_id.to_string(),
        days_remaining: days,
    });

    Ok(())
}

pub fn start_youth_scouting(
    game: &mut Game,
    scout_id: &str,
    region: YouthScoutingRegion,
    objective: YouthScoutingObjective,
    target_position: Option<Position>,
) -> Result<(), String> {
    let scout = resolve_user_scout(game, scout_id)?;
    let max_slots = scout_max_assignments(scout.attributes.judging_ability);
    let current_count = scout_assignment_count(game, scout_id);
    if current_count >= max_slots {
        return Err(scouting_error_with_params(
            "be.error.scouting.scoutAssignmentFull",
            &[
                ("currentCount", current_count.to_string()),
                ("maxSlots", max_slots.to_string()),
            ],
        ));
    }

    let target_position = target_position.map(|position| position.to_group_position());
    if game.youth_scouting_assignments.iter().any(|assignment| {
        assignment.region == region
            && assignment.objective == objective
            && assignment.target_position == target_position
    }) {
        return Err(ERR_YOUTH_SEARCH_ALREADY_ACTIVE.to_string());
    }

    let days =
        assignment_days_for_youth_scouting(scout.attributes.judging_potential, region, objective);
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    let search = format!("{region:?}/{objective:?}/{target_position:?}");
    game.youth_scouting_assignments
        .push(YouthScoutingAssignment {
            id: crate::seed::derived_id(&["youth-scouting", scout_id, &search, &today]),
            scout_id: scout_id.to_string(),
            region,
            objective,
            target_position,
            days_remaining: days,
        });

    Ok(())
}

pub fn cancel_youth_scouting(game: &mut Game, assignment_id: &str) -> Result<(), String> {
    let original_len = game.youth_scouting_assignments.len();
    game.youth_scouting_assignments
        .retain(|assignment| assignment.id != assignment_id);

    if game.youth_scouting_assignments.len() == original_len {
        return Err(ERR_YOUTH_ASSIGNMENT_NOT_FOUND.to_string());
    }

    Ok(())
}

pub fn reassign_youth_scouting(
    game: &mut Game,
    assignment_id: &str,
    scout_id: &str,
) -> Result<(), String> {
    let assignment_index = game
        .youth_scouting_assignments
        .iter()
        .position(|assignment| assignment.id == assignment_id)
        .ok_or(ERR_YOUTH_ASSIGNMENT_NOT_FOUND)?;
    let current_scout_id = game.youth_scouting_assignments[assignment_index]
        .scout_id
        .clone();
    if current_scout_id == scout_id {
        return Err(ERR_SCOUT_ALREADY_ASSIGNED_TO_SEARCH.to_string());
    }

    let scout = resolve_user_scout(game, scout_id)?;
    let max_slots = scout_max_assignments(scout.attributes.judging_ability);
    let current_count = scout_assignment_count(game, scout_id);
    if current_count >= max_slots {
        return Err(scouting_error_with_params(
            "be.error.scouting.scoutAssignmentFull",
            &[
                ("currentCount", current_count.to_string()),
                ("maxSlots", max_slots.to_string()),
            ],
        ));
    }

    game.youth_scouting_assignments[assignment_index].scout_id = scout_id.to_string();
    Ok(())
}

/// Process scouting assignments daily. Called from process_day().
/// Decrements days, delivers reports when complete.
pub fn process_scouting(game: &mut Game) {
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    let mut completed: Vec<ScoutingAssignment> = Vec::new();
    let mut completed_youth: Vec<YouthScoutingAssignment> = Vec::new();

    for assignment in game.scouting_assignments.iter_mut() {
        if assignment.days_remaining > 0 {
            assignment.days_remaining -= 1;
        }
        if assignment.days_remaining == 0 {
            completed.push(assignment.clone());
        }
    }

    for assignment in game.youth_scouting_assignments.iter_mut() {
        if assignment.days_remaining > 0 {
            assignment.days_remaining -= 1;
        }
        if assignment.days_remaining == 0 {
            completed_youth.push(assignment.clone());
        }
    }

    // Remove completed assignments
    game.scouting_assignments.retain(|a| a.days_remaining > 0);
    game.youth_scouting_assignments
        .retain(|assignment| assignment.days_remaining > 0);

    // Generate reports for completed assignments
    for assignment in &completed {
        if !scout_still_at_club(game, &assignment.scout_id) {
            let name = game
                .players
                .iter()
                .find(|p| p.id == assignment.player_id)
                .map(|player| player.match_name.as_str());
            let target = ScoutingTarget::Player {
                id: &assignment.player_id,
                name,
            };
            let letter = scouting_cancelled_message(&assignment.id, target, &today);
            game.messages.push(letter);
            continue;
        }
        let scout = game.staff.iter().find(|s| s.id == assignment.scout_id);
        let player = game.players.iter().find(|p| p.id == assignment.player_id);

        if let (Some(scout), Some(player)) = (scout, player) {
            let scout_name = format!("{} {}", scout.first_name, scout.last_name);
            let scout_id = scout.id.clone();
            let judging_ability = scout.attributes.judging_ability;
            let judging_potential = scout.attributes.judging_potential;
            let team_name = player
                .team_id
                .as_ref()
                .and_then(|tid| game.teams.iter().find(|t| &t.id == tid))
                .map(|t| t.name.clone());

            let msg = build_scout_report(
                &assignment.id,
                &scout_name,
                &player.id,
                &player.match_name,
                &player.nationality,
                &player.date_of_birth,
                &format!("{:?}", player.natural_position),
                &player.attributes,
                player.morale,
                player.condition,
                player.ovr,
                player.potential,
                judging_ability,
                judging_potential,
                team_name.as_deref(),
                &today,
            );
            game.messages.push(msg);
            let judge = ReportWriter {
                id: scout_id,
                name: scout_name,
                judging_potential,
            };
            record_scouted_player(game, &assignment.player_id, &today, judge);
        }
    }

    for assignment in &completed_youth {
        complete_youth_scouting_assignment(game, assignment, &today);
    }
}

/// The scout who wrote a report: his name is kept with it, and his eye sets the width of the range
/// he gives the player's potential.
struct ReportWriter {
    id: String,
    name: String,
    judging_potential: u8,
}

fn record_scouted_player(game: &mut Game, player_id: &str, scouted_on: &str, scout: ReportWriter) {
    let Some(player) = game.players.iter().find(|p| p.id == player_id) else {
        return;
    };
    // The opinion describes him as he is today, like the attributes beside it; a player with no
    // stored potential gets none.
    let potential = (player.potential > 0).then(|| {
        crate::potential_opinion::judged_range(
            player_id,
            &scout.id,
            player.potential,
            scout.judging_potential,
        )
    });
    let scouted = ScoutedPlayer {
        player_id: player_id.to_string(),
        scouted_on: scouted_on.to_string(),
        attributes: player.attributes.clone(),
        potential,
        scout_name: Some(scout.name),
    };
    game.scouted_players.retain(|s| s.player_id != player_id);
    game.scouted_players.push(scouted);
}

/// Whether the scout on an assignment still works for the user's club. One who has left, by
/// release, sale or any other route, writes nothing for it: the assignment is called off with a
/// letter instead of ending in silence or reporting to a club he no longer serves (#476).
fn scout_still_at_club(game: &Game, scout_id: &str) -> bool {
    let Some(club_id) = game.manager.team_id.as_deref() else {
        return false;
    };
    game.staff.iter().any(|staff_member| {
        staff_member.id == scout_id && staff_member.team_id.as_deref() == Some(club_id)
    })
}

/// What a cancelled assignment was for: a player the scout was sent to watch (`name` is `None`
/// when that player is no longer in the game either), or a youth search.
enum ScoutingTarget<'a> {
    Player { id: &'a str, name: Option<&'a str> },
    YouthSearch,
}

/// The letter for an assignment whose scout left before it ended. A letter about a known player
/// carries him in its context, so the inbox shows his card.
fn scouting_cancelled_message(
    assignment_id: &str,
    target: ScoutingTarget,
    date: &str,
) -> InboxMessage {
    let (body_key, i18n_params, player_id) = match target {
        ScoutingTarget::Player {
            id,
            name: Some(name),
        } => (
            "be.msg.scoutingCancelled.body",
            params(&[("player", name)]),
            Some(id.to_string()),
        ),
        ScoutingTarget::Player { name: None, .. } => (
            "be.msg.scoutingCancelled.bodyWithoutPlayer",
            HashMap::new(),
            None,
        ),
        ScoutingTarget::YouthSearch => ("be.msg.scoutingCancelled.youthBody", HashMap::new(), None),
    };
    InboxMessage::new(
        format!("scouting_cancelled_{assignment_id}"),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::ScoutReport)
    .with_priority(MessagePriority::Normal)
    .with_sender_role("")
    .with_context(MessageContext {
        player_id,
        ..Default::default()
    })
    .with_i18n("be.msg.scoutingCancelled.subject", body_key, i18n_params)
    .with_sender_i18n("be.sender.assistantManager", "be.role.assistantManager")
}

fn complete_youth_scouting_assignment(
    game: &mut Game,
    assignment: &YouthScoutingAssignment,
    date: &str,
) {
    if !scout_still_at_club(game, &assignment.scout_id) {
        game.messages.push(scouting_cancelled_message(
            &assignment.id,
            ScoutingTarget::YouthSearch,
            date,
        ));
        return;
    }
    let Some(scout) = game
        .staff
        .iter()
        .find(|staff_member| staff_member.id == assignment.scout_id)
        .cloned()
    else {
        return;
    };
    let Some(user_team_id) = game.manager.team_id.clone() else {
        return;
    };
    let Some(team) = game
        .teams
        .iter()
        .find(|candidate| candidate.id == user_team_id)
        .cloned()
    else {
        return;
    };

    // Prospects are scouted mid-career, so they are aged against the running
    // clock rather than the year the world opened in.
    let current_year = chrono::Datelike::year(&game.clock.current_date) as u32;
    let mut rng = game.rng_today(&format!("youth-scouting/{}", assignment.id));
    let reputations = crate::generator::ReputationScale::of_clubs(&game.teams);
    let prospects = generate_youth_recruitment_candidates(
        &team,
        &reputations,
        assignment.region,
        assignment.objective,
        assignment.target_position.as_ref(),
        current_year,
        &mut rng,
    );
    if prospects.is_empty() {
        return;
    }

    let scout_name = format!("{} {}", scout.first_name, scout.last_name);
    let mut report = build_youth_recruitment_report(
        &assignment.id,
        &scout_name,
        &team.id,
        &team.name,
        &prospects,
        assignment.region,
        assignment.objective,
        assignment.target_position.as_ref(),
        date,
    );
    // The scout judges each prospect's potential as he judges any player's (`judged_range`), so
    // the report says what he thinks, never the number.
    let opinions = prospects
        .iter()
        .filter(|prospect| prospect.potential > 0)
        .map(|prospect| {
            let range = crate::potential_opinion::judged_range(
                &prospect.id,
                &scout.id,
                prospect.potential,
                scout.attributes.judging_potential,
            );
            ProspectOpinion {
                prospect_id: prospect.id.clone(),
                low: range.low,
                high: range.high,
                scout_name: scout_name.clone(),
                scouted_on: date.to_string(),
            }
        })
        .collect();
    report.context.youth_prospect_opinions = Some(opinions);
    game.messages.push(report);
}

/// The scout's opinion of `prospect_id` in a youth scouting report; none in a report written
/// before reports carried one.
fn stored_opinion<'a>(message: &'a InboxMessage, prospect_id: &str) -> Option<&'a ProspectOpinion> {
    message
        .context
        .youth_prospect_opinions
        .as_ref()?
        .iter()
        .find(|opinion| opinion.prospect_id == prospect_id)
}

/// The scout report a youth report's opinion of `prospect` amounts to: the scout's range, name and
/// day, beside the attributes he saw. The report's screen reads it before the prospect is signed
/// and his profile after, so the two show the same opinion.
pub(crate) fn prospect_report(prospect: &Player, opinion: &ProspectOpinion) -> ScoutedPlayer {
    ScoutedPlayer {
        player_id: prospect.id.clone(),
        scouted_on: opinion.scouted_on.clone(),
        attributes: prospect.attributes.clone(),
        potential: Some(crate::game::PotentialRange {
            low: opinion.low,
            high: opinion.high,
        }),
        scout_name: Some(opinion.scout_name.clone()),
    }
}

/// The stored name of a position: literal text, so a Rust rename cannot change saved messages.
fn stored_position(position: &Position) -> &'static str {
    match position {
        Position::Goalkeeper => "Goalkeeper",
        Position::Defender => "Defender",
        Position::RightBack => "RightBack",
        Position::CenterBack => "CenterBack",
        Position::LeftBack => "LeftBack",
        Position::RightWingBack => "RightWingBack",
        Position::LeftWingBack => "LeftWingBack",
        Position::Midfielder => "Midfielder",
        Position::DefensiveMidfielder => "DefensiveMidfielder",
        Position::CentralMidfielder => "CentralMidfielder",
        Position::AttackingMidfielder => "AttackingMidfielder",
        Position::RightMidfielder => "RightMidfielder",
        Position::LeftMidfielder => "LeftMidfielder",
        Position::Forward => "Forward",
        Position::RightWinger => "RightWinger",
        Position::LeftWinger => "LeftWinger",
        Position::Striker => "Striker",
    }
}

/// The stored name of a youth-search region, as messages have always held it.
///
/// This duplicates the `#590` stored-enum list at `db/src/game_persistence.rs:1026-1035`; `db`
/// depends on `ofm_core`, so the shared list cannot be reused from here yet. Keep the two spellings
/// in sync (tracked by epic #589).
fn stored_youth_region(region: YouthScoutingRegion) -> &'static str {
    match region {
        YouthScoutingRegion::Domestic => "Domestic",
        YouthScoutingRegion::International => "International",
    }
}

/// The stored name of a youth-search objective, as messages have always held it.
///
/// Duplicates the `#590` stored-enum list at `db/src/game_persistence.rs:1026-1035`; keep them in
/// sync (tracked by epic #589).
fn stored_youth_objective(objective: YouthScoutingObjective) -> &'static str {
    match objective {
        YouthScoutingObjective::Balanced => "Balanced",
        YouthScoutingObjective::HighPotential => "HighPotential",
        YouthScoutingObjective::ReadySoon => "ReadySoon",
    }
}

#[allow(clippy::too_many_arguments)]
fn build_youth_recruitment_report(
    assignment_id: &str,
    scout_name: &str,
    team_id: &str,
    team_name: &str,
    prospects: &[Player],
    region: YouthScoutingRegion,
    objective: YouthScoutingObjective,
    target_position: Option<&Position>,
    date: &str,
) -> InboxMessage {
    let target_position = target_position.map(|position| position.to_group_position());
    let message = InboxMessage::new(
        format!("youth-scout-{}", assignment_id),
        String::new(),
        String::new(),
        scout_name.to_string(),
        date.to_string(),
    )
    .with_category(MessageCategory::ScoutReport)
    .with_sender_role("");

    let message = prospects.iter().fold(message, |message, prospect| {
        message.with_action(MessageAction {
            id: format!("prospect:{}", prospect.id),
            label: prospect.full_name.clone(),
            action_type: ActionType::ChooseOption {
                options: youth_prospect_options(),
            },
            resolved: false,
            label_key: None,
        })
    });

    let message = message.with_context(MessageContext {
        team_id: Some(team_id.to_string()),
        youth_target_position: target_position
            .as_ref()
            .map(|position| stored_position(position).to_string()),
        youth_search_region: Some(stored_youth_region(region).to_string()),
        youth_search_objective: Some(stored_youth_objective(objective).to_string()),
        youth_prospects: Some(prospects.to_vec()),
        ..MessageContext::default()
    });

    let mut i18n_params = params(&[
        ("scout", scout_name),
        ("count", &prospects.len().to_string()),
        ("team", team_name),
        ("regionLabel", region_i18n_key(region)),
        ("objectiveLabel", objective_i18n_key(objective)),
    ]);
    let body_key = if let Some(target_position) = target_position.as_ref() {
        i18n_params.insert(
            "targetLabel".to_string(),
            youth_target_position_i18n_key(target_position).to_string(),
        );
        "be.msg.youthRecruitmentReport.bodyTargeted"
    } else {
        "be.msg.youthRecruitmentReport.bodyAny"
    };

    let mut message = message.with_i18n(
        "be.msg.youthRecruitmentReport.subject",
        body_key,
        i18n_params,
    );
    message.sender_role_key = Some("be.role.scout".to_string());
    message
}

fn youth_prospect_options() -> Vec<ActionOption> {
    vec![
        ActionOption {
            id: "sign".to_string(),
            label: String::new(),
            description: String::new(),
            label_key: Some("be.msg.youthRecruitment.option.sign.label".to_string()),
            description_key: Some("be.msg.youthRecruitment.option.sign.description".to_string()),
        },
        ActionOption {
            id: "shortlist".to_string(),
            label: String::new(),
            description: String::new(),
            label_key: Some("be.msg.youthRecruitment.option.shortlist.label".to_string()),
            description_key: Some(
                "be.msg.youthRecruitment.option.shortlist.description".to_string(),
            ),
        },
        ActionOption {
            id: "discard".to_string(),
            label: String::new(),
            description: String::new(),
            label_key: Some("be.msg.youthRecruitment.option.discard.label".to_string()),
            description_key: Some("be.msg.youthRecruitment.option.discard.description".to_string()),
        },
    ]
}

fn prospect_score(player: &Player, objective: YouthScoutingObjective) -> (u8, u8) {
    match objective {
        YouthScoutingObjective::Balanced => (
            player.ovr.saturating_add(player.potential / 2),
            player.potential,
        ),
        YouthScoutingObjective::HighPotential => (player.potential, player.ovr),
        YouthScoutingObjective::ReadySoon => (player.ovr, player.potential),
    }
}

fn generate_youth_recruitment_candidates(
    team: &domain::team::Team,
    reputations: &crate::generator::ReputationScale,
    region: YouthScoutingRegion,
    objective: YouthScoutingObjective,
    target_position: Option<&Position>,
    current_year: u32,
    rng: &mut impl rand::Rng,
) -> Vec<Player> {
    let pool_size = match objective {
        YouthScoutingObjective::Balanced => 4,
        YouthScoutingObjective::HighPotential => 6,
        YouthScoutingObjective::ReadySoon => 6,
    };
    let domestic_nationality = if team.football_nation.is_empty() {
        Some(team.country.as_str())
    } else {
        Some(team.football_nation.as_str())
    };

    let mut prospects: Vec<Player> = (0..pool_size)
        .map(|_| {
            let mut prospect = crate::generator::generate_youth_academy_recruit_with_nationality(
                team,
                reputations,
                target_position,
                match region {
                    YouthScoutingRegion::Domestic => domestic_nationality,
                    YouthScoutingRegion::International => None,
                },
                current_year,
                &mut *rng,
            );
            prospect.team_id = None;
            prospect.squad_role = SquadRole::Youth;
            prospect
        })
        .collect();

    prospects.sort_by(|left, right| {
        prospect_score(right, objective).cmp(&prospect_score(left, objective))
    });
    prospects.truncate(3);
    prospects
}

pub struct YouthRecruitmentEffect {
    pub message: String,
    pub i18n_key: String,
    pub i18n_params: HashMap<String, String>,
}

pub fn apply_youth_recruitment_response(
    game: &mut Game,
    message_id: &str,
    action_id: &str,
    option_id: &str,
) -> Option<YouthRecruitmentEffect> {
    let message_index = game
        .messages
        .iter()
        .position(|message| message.id == message_id)?;
    let action_index = game.messages[message_index]
        .actions
        .iter()
        .position(|action| action.id == action_id)?;
    let prospect_id = action_id.strip_prefix("prospect:")?;

    let prospects = game.messages[message_index]
        .context
        .youth_prospects
        .clone()?;
    let prospect_index = prospects
        .iter()
        .position(|prospect| prospect.id == prospect_id)?;
    let prospect = prospects[prospect_index].clone();

    match option_id {
        "discard" => {
            let mut remaining = prospects;
            remaining.remove(prospect_index);
            let message = &mut game.messages[message_index];
            message.context.youth_prospects = Some(remaining);
            message.actions.remove(action_index);

            Some(YouthRecruitmentEffect {
                message: String::new(),
                i18n_key: "be.msg.youthRecruitment.effect.discard".to_string(),
                i18n_params: params(&[("player", &prospect.full_name)]),
            })
        }
        "sign" => {
            // A prospect who was signed and has since retired is in the archive, not the roster:
            // replaying his report must not make him a live player again.
            let already_resolved = game.messages[message_index].actions[action_index].resolved;
            let known_person = game.players.iter().any(|player| player.id == prospect.id)
                || game
                    .retired_players
                    .iter()
                    .any(|retired| retired.id == prospect.id);
            if already_resolved || known_person {
                return None;
            }

            let mut signed_player = prospect;
            signed_player.team_id = game.manager.team_id.clone();
            signed_player.squad_role = SquadRole::Youth;
            if let Some(team_id) = signed_player.team_id.clone()
                && let Some(team) = game.teams.iter().find(|team| team.id == team_id)
            {
                signed_player.jersey_number =
                    crate::roster::resolve_jersey_for(game, &signed_player, team);
            }
            // Signing him is a contract made mid-career, so it goes in his history. He
            // signs on the terms he was generated with when those are still in the
            // future, and on the club's standard terms when they are not.
            let today = game.clock.current_date.date_naive();
            if let Some(team) = game
                .teams
                .iter()
                .find(|team| Some(&team.id) == game.manager.team_id.as_ref())
            {
                let own_terms = signed_player
                    .contract_end()
                    .and_then(crate::contracts::parse_contract_date)
                    .filter(|end| *end > today)
                    .map(|end| (signed_player.wage(), end))
                    .filter(|(wage, _)| *wage > 0);
                if let Some((wage, end)) = own_terms.or_else(|| {
                    crate::contracts::standard_contract_terms(&signed_player, team, today, 0)
                }) {
                    crate::contracts::record_movement(
                        &mut signed_player,
                        crate::contracts::contract_entry(
                            PlayerMovementKind::FreeAgentSigning,
                            today,
                            team,
                            crate::contracts::contract_record(
                                today,
                                end,
                                wage,
                                ContractSource::FreeAgent,
                            ),
                        ),
                    );
                }
            }
            let player_id = signed_player.id.clone();
            let player_name = signed_player.full_name.clone();
            let signed_jersey_number = signed_player.jersey_number;
            // The scout's opinion goes with him: until his coaches have watched him for six weeks,
            // his profile shows what the report said.
            let report = stored_opinion(&game.messages[message_index], prospect_id)
                .map(|opinion| prospect_report(&signed_player, opinion));
            game.players.push(signed_player);
            if let Some(report) = report {
                game.scouted_players
                    .retain(|scouted| scouted.player_id != report.player_id);
                game.scouted_players.push(report);
            }

            let message = &mut game.messages[message_index];
            message.context.player_id = Some(player_id);
            if let Some(prospects) = message.context.youth_prospects.as_mut()
                && let Some(updated_prospect) = prospects
                    .iter_mut()
                    .find(|candidate| candidate.id == prospect_id)
            {
                updated_prospect.team_id = game.manager.team_id.clone();
                updated_prospect.squad_role = SquadRole::Youth;
                updated_prospect.jersey_number = signed_jersey_number;
            }
            if let Some(action) = message.actions.get_mut(action_index) {
                action.resolved = true;
            }

            Some(YouthRecruitmentEffect {
                message: String::new(),
                i18n_key: "be.msg.youthRecruitment.effect.sign".to_string(),
                i18n_params: params(&[("player", &player_name)]),
            })
        }
        "shortlist" => {
            let sender = game.messages[message_index].sender.clone();
            let date = game.messages[message_index].date.clone();
            let team_id = game.messages[message_index].context.team_id.clone();
            let youth_target_position = game.messages[message_index]
                .context
                .youth_target_position
                .clone();
            let youth_search_region = game.messages[message_index]
                .context
                .youth_search_region
                .clone();
            let youth_search_objective = game.messages[message_index]
                .context
                .youth_search_objective
                .clone();
            let prospect_name = prospect.full_name.clone();
            let shortlist_options = youth_prospect_options();
            let opinion = stored_opinion(&game.messages[message_index], prospect_id).cloned();

            game.messages.push(
                InboxMessage::new(
                    format!("youth-shortlist-{}", prospect.id),
                    String::new(),
                    String::new(),
                    sender,
                    date,
                )
                .with_category(MessageCategory::ScoutReport)
                .with_sender_role("")
                .with_action(MessageAction {
                    id: format!("prospect:{}", prospect.id),
                    label: prospect.full_name.clone(),
                    action_type: ActionType::ChooseOption {
                        options: vec![shortlist_options[0].clone(), shortlist_options[2].clone()],
                    },
                    resolved: false,
                    label_key: None,
                })
                .with_context(MessageContext {
                    team_id,
                    youth_target_position,
                    youth_search_region,
                    youth_search_objective,
                    youth_prospects: Some(vec![prospect]),
                    youth_prospect_opinions: opinion.map(|opinion| vec![opinion]),
                    ..MessageContext::default()
                })
                .with_i18n(
                    "be.msg.youthRecruitmentShortlist.subject",
                    "be.msg.youthRecruitmentShortlist.body",
                    params(&[("player", &prospect_name)]),
                ),
            );

            if let Some(shortlist_message) = game.messages.last_mut() {
                shortlist_message.sender_role_key = Some("be.role.scout".to_string());
            }

            let message = &mut game.messages[message_index];
            if let Some(remaining) = message.context.youth_prospects.as_mut() {
                remaining.remove(prospect_index);
            }
            message.actions.remove(action_index);

            Some(YouthRecruitmentEffect {
                message: String::new(),
                i18n_key: "be.msg.youthRecruitment.effect.shortlist".to_string(),
                i18n_params: params(&[("player", &prospect_name)]),
            })
        }
        _ => None,
    }
}

fn region_i18n_key(region: YouthScoutingRegion) -> &'static str {
    match region {
        YouthScoutingRegion::Domestic => "scouting.regionDomestic",
        YouthScoutingRegion::International => "scouting.regionInternational",
    }
}

fn objective_i18n_key(objective: YouthScoutingObjective) -> &'static str {
    match objective {
        YouthScoutingObjective::Balanced => "scouting.objectiveBalanced",
        YouthScoutingObjective::HighPotential => "scouting.objectiveHighPotential",
        YouthScoutingObjective::ReadySoon => "scouting.objectiveReadySoon",
    }
}

fn youth_target_position_i18n_key(position: &Position) -> &'static str {
    match position {
        Position::Goalkeeper => "common.positions.Goalkeeper",
        Position::Defender => "common.positions.Defender",
        Position::Midfielder => "common.positions.Midfielder",
        Position::Forward => "common.positions.Forward",
        _ => "scouting.youthAnyPosition",
    }
}

#[allow(clippy::too_many_arguments)]
fn build_scout_report(
    assignment_id: &str,
    scout_name: &str,
    player_id: &str,
    player_name: &str,
    nationality: &str,
    dob: &str,
    position: &str,
    attrs: &domain::player::PlayerAttributes,
    morale: u8,
    condition: u8,
    player_ovr: u8,
    player_potential: u8,
    judging_ability: u8,
    judging_potential: u8,
    team_name: Option<&str>,
    date: &str,
) -> InboxMessage {
    // What the scout sees is part of the assignment, so two replays of the day agree.
    let mut rng = crate::seed::rng_from_key(&format!("scout-report/{assignment_id}/{date}"));

    // Accuracy: higher judging = less noise on reported attributes
    let noise_range = if judging_ability >= 80 {
        2
    } else if judging_ability >= 60 {
        5
    } else if judging_ability >= 40 {
        8
    } else {
        12
    };

    let mut fuzz = |val: u8| -> u8 {
        let delta: i16 = rng.random_range(-(noise_range as i16)..=(noise_range as i16));
        ((val as i16) + delta).clamp(1, 99) as u8
    };

    // Build fuzzed attribute values
    let all_fuzzed: [(u8, &str); 6] = [
        (fuzz(attrs.pace), "Pace"),
        (fuzz(attrs.shooting), "Shooting"),
        (fuzz(attrs.passing), "Passing"),
        (fuzz(attrs.dribbling), "Dribbling"),
        (fuzz(attrs.defending), "Defending"),
        (fuzz(attrs.strength), "Physical"),
    ];

    // Discovery mechanic: scout ability determines how many attrs are revealed
    // 80+: all 6 attrs + condition + morale
    // 60-79: 5 attrs + condition
    // 40-59: 3 attrs
    // <40: 2 attrs
    let reveal_count: usize = if judging_ability >= 80 {
        6
    } else if judging_ability >= 60 {
        5
    } else if judging_ability >= 40 {
        3
    } else {
        2
    };

    // Shuffle indices to determine which attrs are hidden
    let mut indices: Vec<usize> = (0..6).collect();
    for i in (1..indices.len()).rev() {
        let j = rng.random_range(0..=i);
        indices.swap(i, j);
    }
    let revealed: std::collections::HashSet<usize> =
        indices[..reveal_count].iter().cloned().collect();

    let to_opt = |idx: usize| -> Option<u8> {
        if revealed.contains(&idx) {
            Some(all_fuzzed[idx].0)
        } else {
            None
        }
    };

    let pace = to_opt(0);
    let shooting = to_opt(1);
    let passing = to_opt(2);
    let dribbling = to_opt(3);
    let defending = to_opt(4);
    let physical = to_opt(5);

    let reported_condition = if judging_ability >= 60 {
        Some(condition)
    } else {
        None
    };
    let reported_morale = if judging_ability >= 80 {
        Some(morale)
    } else {
        None
    };

    // Overall rating assessment based on the player's position-weighted OVR (fuzzed by scout ability).
    // Fall back to attribute average if OVR is unavailable (legacy players).
    let rating_base = if player_ovr > 0 {
        let delta: i16 = rng.random_range(-(noise_range as i16)..=(noise_range as i16));
        ((player_ovr as i16) + delta).clamp(1, 99) as u32
    } else {
        let revealed_vals: Vec<u32> = (0..6).filter_map(|i| to_opt(i).map(|v| v as u32)).collect();
        if revealed_vals.is_empty() {
            0
        } else {
            revealed_vals.iter().sum::<u32>() / revealed_vals.len() as u32
        }
    };

    let rating_key = if rating_base >= 80 {
        "common.scoutRatings.excellent"
    } else if rating_base >= 70 {
        "common.scoutRatings.veryGood"
    } else if rating_base >= 60 {
        "common.scoutRatings.good"
    } else if rating_base >= 50 {
        "common.scoutRatings.average"
    } else {
        "common.scoutRatings.belowAverage"
    };

    // Potential assessment: use the player's actual potential (fuzzed) when the scout
    // has sufficient judging_potential skill.  High-potential scouts can also spot
    // Wonderkid-level talent accurately.
    let potential_key = if judging_potential >= 70 {
        let fuzzed_potential = if player_potential > 0 {
            let delta: i16 = rng.random_range(-(noise_range as i16)..=(noise_range as i16));
            ((player_potential as i16) + delta).clamp(1, 99) as u32
        } else {
            rating_base // fallback to fuzzed OVR if no potential stored
        };
        if fuzzed_potential >= 85 {
            "common.scoutPotential.worldClass"
        } else if fuzzed_potential >= 70 {
            "common.scoutPotential.strong"
        } else {
            "common.scoutPotential.moderate"
        }
    } else {
        "common.scoutPotential.unclear"
    };

    // Confidence level
    let confidence_key = if judging_ability >= 80 {
        "common.scoutConfidence.high"
    } else if judging_ability >= 60 {
        "common.scoutConfidence.moderate"
    } else {
        "common.scoutConfidence.low"
    };

    // Build structured report data for the player card
    let report_data = ScoutReportData {
        player_id: player_id.to_string(),
        player_name: player_name.to_string(),
        position: position.to_string(),
        nationality: nationality.to_string(),
        dob: dob.to_string(),
        team_name: team_name.map(|s| s.to_string()),
        pace,
        shooting,
        passing,
        dribbling,
        defending,
        physical,
        condition: reported_condition,
        morale: reported_morale,
        avg_rating: Some(rating_base),
        rating_key: rating_key.to_string(),
        potential_key: potential_key.to_string(),
        confidence_key: confidence_key.to_string(),
    };

    let msg_id = format!("scout_report_{}", assignment_id);

    InboxMessage::new(
        msg_id,
        String::new(),
        String::new(),
        scout_name.to_string(),
        date.to_string(),
    )
    .with_category(MessageCategory::ScoutReport)
    .with_priority(MessagePriority::Normal)
    .with_sender_role("Scout")
    .with_action(MessageAction {
        id: "ack".to_string(),
        label: "Noted".to_string(),
        action_type: ActionType::Acknowledge,
        resolved: false,
        label_key: Some("be.msg.event.ack".to_string()),
    })
    .with_context(MessageContext {
        player_id: Some(player_id.to_string()),
        scout_report: Some(report_data),
        ..Default::default()
    })
    .with_i18n("be.msg.scoutReport.subject", "be.msg.scoutReport.body", {
        let mut p = params(&[("player", player_name), ("scout", scout_name)]);
        p.insert("ratingDesc".to_string(), rating_key.to_string());
        p.insert("potentialDesc".to_string(), potential_key.to_string());
        p.insert("confidence".to_string(), confidence_key.to_string());
        p
    })
    .with_sender_i18n("be.sender.scout", "be.role.scout")
}

#[cfg(test)]
mod tests {
    use super::build_scout_report;
    use domain::message::{ActionType, MessageCategory, MessagePriority};
    use domain::player::{PlayerAttributes, Position};

    /// Given a youth search, when the region is unknown, then its own error is returned.
    #[test]
    fn an_unknown_youth_search_region_is_refused() {
        let result = super::parse_youth_region(Some("Intergalactic"));

        assert_eq!(
            result.unwrap_err(),
            super::INVALID_YOUTH_SCOUTING_REGION_ERROR
        );
    }

    /// Given a youth search, when the objective is unknown, then its own error is returned.
    #[test]
    fn an_unknown_youth_search_objective_is_refused() {
        let result = super::parse_youth_objective(Some("WonderkidOnly"));

        assert_eq!(
            result.unwrap_err(),
            super::INVALID_YOUTH_SCOUTING_OBJECTIVE_ERROR
        );
    }

    /// Given a youth search, when the target position is unknown, then its own error is returned.
    #[test]
    fn an_unknown_youth_search_target_position_is_refused() {
        let result = super::parse_youth_target_position(Some("Sweeper"));

        assert_eq!(
            result.unwrap_err(),
            super::INVALID_YOUTH_SCOUTING_TARGET_POSITION_ERROR
        );
    }

    /// Given the shorthands an agent may send
    /// When they are read by the parser the screen uses too
    /// Then each names the option it always did
    #[test]
    fn the_shorthands_an_agent_sends_name_the_same_options() {
        assert_eq!(
            super::parse_youth_objective(Some("Potential")),
            Ok(super::YouthScoutingObjective::HighPotential)
        );
        assert_eq!(
            super::parse_youth_objective(Some("Immediate")),
            Ok(super::YouthScoutingObjective::ReadySoon)
        );
        for (code, position) in [
            ("gk", Position::Goalkeeper),
            ("LWB", Position::Defender),
            ("cam", Position::Midfielder),
            ("ST", Position::Forward),
        ] {
            assert_eq!(
                super::parse_youth_target_position(Some(code)),
                Ok(Some(position)),
                "{code}"
            );
        }
    }

    /// Given a youth search, when the full goalkeeper name is sent, then the search targets keepers.
    #[test]
    fn a_search_accepts_the_full_goalkeeper_name() {
        let result = super::parse_youth_target_position(Some("Goalkeeper"));

        assert_eq!(result.unwrap(), Some(Position::Goalkeeper));
    }

    fn sample_attrs() -> PlayerAttributes {
        PlayerAttributes {
            pace: 70,
            stamina: 68,
            strength: 66,
            agility: 69,
            passing: 72,
            shooting: 64,
            tackling: 58,
            dribbling: 71,
            defending: 57,
            positioning: 65,
            vision: 70,
            decisions: 67,
            composure: 68,
            aggression: 52,
            teamwork: 73,
            leadership: 48,
            handling: 18,
            reflexes: 20,
            aerial: 55,
        }
    }

    fn report_for(assignment: &str) -> String {
        let message = build_scout_report(
            assignment,
            "Alex Scout",
            "player-1",
            "Jamie Prospect",
            "ENG",
            "2004-03-12",
            "Midfielder",
            &sample_attrs(),
            74,
            89,
            67,
            79,
            50,
            50,
            Some("London FC"),
            "2026-08-01",
        );
        serde_json::to_value(message).unwrap().to_string()
    }

    /// Given a scout assigned to a player,
    /// When the report is written twice, for each of thirty assignments,
    /// Then it reads the same both times — the scout's noise is part of the report, so a
    ///      replayed day must not see different numbers — and the noise is not the same
    ///      for every assignment.
    #[test]
    fn a_scout_report_reads_the_same_each_time() {
        let ids: Vec<String> = (0..30).map(|n| format!("assignment-{n}")).collect();
        for id in &ids {
            assert_eq!(report_for(id), report_for(id), "{id}");
        }
        let distinct: std::collections::BTreeSet<String> = ids
            .iter()
            .map(|id| report_for(id).replace(id.as_str(), ""))
            .collect();
        assert!(distinct.len() > 1, "the scout's noise never varied");
    }

    #[test]
    fn build_scout_report_uses_i18n_keys_without_raw_fallbacks() {
        let message = build_scout_report(
            "assignment-1",
            "Alex Scout",
            "player-1",
            "Jamie Prospect",
            "ENG",
            "2004-03-12",
            "Midfielder",
            &sample_attrs(),
            74,
            89,
            67,
            79,
            85,
            83,
            Some("London FC"),
            "2026-08-01",
        );

        assert_eq!(message.subject, "");
        assert_eq!(message.body, "");
        assert_eq!(message.sender, "Alex Scout");
        assert_eq!(message.sender_role, "Scout");
        assert_eq!(message.category, MessageCategory::ScoutReport);
        assert_eq!(message.priority, MessagePriority::Normal);
        assert_eq!(
            message.subject_key.as_deref(),
            Some("be.msg.scoutReport.subject")
        );
        assert_eq!(message.body_key.as_deref(), Some("be.msg.scoutReport.body"));
        assert_eq!(message.sender_key.as_deref(), Some("be.sender.scout"));
        assert_eq!(message.sender_role_key.as_deref(), Some("be.role.scout"));
        assert_eq!(
            message.i18n_params.get("player"),
            Some(&"Jamie Prospect".to_string())
        );
        assert_eq!(
            message.i18n_params.get("scout"),
            Some(&"Alex Scout".to_string())
        );
        assert!(
            matches!(message.actions.as_slice(), [action] if matches!(action.action_type, ActionType::Acknowledge))
        );
        let report = message
            .context
            .scout_report
            .expect("scout report context should be attached");
        assert_eq!(report.player_id, "player-1");
        assert_eq!(report.player_name, "Jamie Prospect");
        assert_eq!(report.team_name.as_deref(), Some("London FC"));
    }

    fn scouted(
        assignment: &str,
        judging_ability: u8,
        judging_potential: u8,
        ovr: u8,
        potential: u8,
    ) -> domain::message::ScoutReportData {
        build_scout_report(
            assignment,
            "Alex Scout",
            "player-1",
            "Jamie Prospect",
            "ENG",
            "2004-03-12",
            "Midfielder",
            &sample_attrs(),
            74,
            89,
            ovr,
            potential,
            judging_ability,
            judging_potential,
            Some("London FC"),
            "2026-08-01",
        )
        .context
        .scout_report
        .expect("a scout report carries its data")
    }

    /// The scout's reported figures beside the real ones, for each attribute he revealed.
    fn revealed_pairs(report: &domain::message::ScoutReportData) -> Vec<(u8, u8)> {
        let real = sample_attrs();
        [
            (report.pace, real.pace),
            (report.shooting, real.shooting),
            (report.passing, real.passing),
            (report.dribbling, real.dribbling),
            (report.defending, real.defending),
            (report.physical, real.strength),
        ]
        .into_iter()
        .filter_map(|(reported, actual)| reported.map(|value| (value, actual)))
        .collect()
    }

    /// Given a good judge (ability 80, within 2 of the truth) and players rated 85, 75, 65, 55
    ///       and 40, each at least 3 from a band's edge
    /// When he reports on each
    /// Then he calls them excellent, very good, good, average and below average
    #[test]
    fn a_scouts_rating_band_follows_the_players_overall() {
        let bands: Vec<String> = [85, 75, 65, 55, 40]
            .into_iter()
            .map(|ovr| scouted("band", 80, 50, ovr, 0).rating_key)
            .collect();

        assert_eq!(
            bands,
            [
                "common.scoutRatings.excellent",
                "common.scoutRatings.veryGood",
                "common.scoutRatings.good",
                "common.scoutRatings.average",
                "common.scoutRatings.belowAverage"
            ]
        );
    }

    /// Given a good judge of potential (75) and a player rated 55 with a ceiling of 90
    /// When he reports
    /// Then he calls the potential world class: he reports the ceiling, not the current rating
    #[test]
    fn a_good_judge_of_potential_reports_the_ceiling_not_the_current_rating() {
        assert_eq!(
            scouted("ceiling", 80, 75, 55, 90).potential_key,
            "common.scoutPotential.worldClass"
        );
    }

    /// Given a good judge of potential (75) and a player rated 92 with no ceiling on record
    /// When he reports
    /// Then he calls the potential world class from the rating he saw, not from a ceiling of 0
    #[test]
    fn a_player_with_no_ceiling_on_record_is_judged_on_his_rating() {
        assert_eq!(
            scouted("no-ceiling", 80, 75, 92, 0).potential_key,
            "common.scoutPotential.worldClass"
        );
    }

    /// Given a good scout (ability 80) and a player from an old save with no overall on record,
    ///       over twenty assignments
    /// When the scout reports
    /// Then the overall he gives is the average of the attribute figures he revealed, not a figure
    ///      built on an overall of 0
    #[test]
    fn a_player_with_no_overall_on_record_is_rated_on_the_attributes_seen() {
        for n in 0..20 {
            let report = scouted(&format!("no-overall-{n}"), 80, 50, 0, 0);
            let seen: Vec<u32> = revealed_pairs(&report)
                .into_iter()
                .map(|(reported, _)| u32::from(reported))
                .collect();
            let average = seen.iter().sum::<u32>() / seen.len() as u32;

            assert_eq!(
                report.avg_rating,
                Some(average),
                "assignment {n}: saw {seen:?}"
            );
        }
    }

    /// Given a middling scout (ability 45) and two hundred assignments
    /// When he reports each time
    /// Then every figure he reveals is within 8 of the truth
    #[test]
    fn a_middling_scouts_figures_stay_within_eight_of_the_truth() {
        for n in 0..200 {
            for (reported, actual) in revealed_pairs(&scouted(&format!("mid-{n}"), 45, 50, 60, 0)) {
                assert!(
                    (i16::from(reported) - i16::from(actual)).abs() <= 8,
                    "assignment {n}: {reported} for {actual}"
                );
            }
        }
    }

    /// Given a poor scout (ability 25) and two hundred assignments
    /// When he reports each time
    /// Then at least one figure he reveals is more than 8 from the truth
    #[test]
    fn a_poor_scouts_figures_stray_beyond_eight() {
        let strays = (0..200)
            .flat_map(|n| revealed_pairs(&scouted(&format!("poor-{n}"), 25, 50, 60, 0)))
            .filter(|(reported, actual)| (i16::from(*reported) - i16::from(*actual)).abs() > 8)
            .count();

        assert!(strays > 0);
    }

    /// Given a good scout (ability 80) and fifty assignments
    /// When he reports each time
    /// Then some figures he reveals are below the truth and some above: the noise goes both ways
    #[test]
    fn a_scouts_figures_fall_on_both_sides_of_the_truth() {
        let pairs: Vec<(u8, u8)> = (0..50)
            .flat_map(|n| revealed_pairs(&scouted(&format!("both-{n}"), 80, 50, 60, 0)))
            .collect();

        assert!(pairs.iter().any(|(reported, actual)| reported < actual));
        assert!(pairs.iter().any(|(reported, actual)| reported > actual));
    }

    /// Given a youth prospect rated 40 with a ceiling of 90
    /// When he is ranked for each kind of search
    /// Then a balanced search ranks him by ability plus half his ceiling (85, then 90); a search
    ///      for potential by ceiling then ability (90, 40); one for readiness by ability then
    ///      ceiling (40, 90)
    #[test]
    fn a_balanced_search_ranks_a_prospect_by_ability_plus_half_his_ceiling() {
        use crate::game::YouthScoutingObjective::{Balanced, HighPotential, ReadySoon};
        let mut prospect = domain::player::Player::new(
            "prospect".to_string(),
            "Prospect".to_string(),
            "Prospect".to_string(),
            "2010-01-01".to_string(),
            "England".to_string(),
            domain::player::Position::Midfielder,
            sample_attrs(),
        );
        prospect.ovr = 40;
        prospect.potential = 90;

        assert_eq!(
            (
                super::prospect_score(&prospect, Balanced),
                super::prospect_score(&prospect, HighPotential),
                super::prospect_score(&prospect, ReadySoon)
            ),
            ((85, 90), (90, 40), (40, 90))
        );
    }

    /// Given a youth assignment targeting central defenders at home for high potential
    /// When its inbox report is built
    /// Then the saved context holds the explicit names the inbox translates, not the enums' Debug text.
    #[test]
    fn a_youth_report_stores_explicit_context_names() {
        let message = super::build_youth_recruitment_report(
            "assignment-1",
            "Scout",
            "team-1",
            "Test FC",
            &[],
            super::YouthScoutingRegion::Domestic,
            super::YouthScoutingObjective::HighPotential,
            Some(&Position::CenterBack),
            "2026-08-01",
        );

        assert_eq!(
            message.context.youth_target_position.as_deref(),
            Some("Defender")
        );
        assert_eq!(
            message.context.youth_search_region.as_deref(),
            Some("Domestic")
        );
        assert_eq!(
            message.context.youth_search_objective.as_deref(),
            Some("HighPotential")
        );
    }

    /// Given every youth-search context value a message can carry
    /// When its stored name is asked for
    /// Then it is the exact spelling the inbox already translates, with no Rust variant names leaking.
    #[test]
    fn every_youth_context_name_is_explicit() {
        use super::{stored_position, stored_youth_objective, stored_youth_region};

        for (position, expected) in [
            (Position::Goalkeeper, "Goalkeeper"),
            (Position::Defender, "Defender"),
            (Position::Midfielder, "Midfielder"),
            (Position::Forward, "Forward"),
        ] {
            assert_eq!(stored_position(&position), expected, "{position:?}");
        }

        // The youth generator groups with the domain fold; the report must not have a second
        // fold that disagrees. Every position therefore lands in one of the four stored groups.
        let groups = ["Goalkeeper", "Defender", "Midfielder", "Forward"];
        for position in [
            Position::Goalkeeper,
            Position::Defender,
            Position::RightBack,
            Position::CenterBack,
            Position::LeftBack,
            Position::RightWingBack,
            Position::LeftWingBack,
            Position::Midfielder,
            Position::DefensiveMidfielder,
            Position::CentralMidfielder,
            Position::AttackingMidfielder,
            Position::RightMidfielder,
            Position::LeftMidfielder,
            Position::Forward,
            Position::RightWinger,
            Position::LeftWinger,
            Position::Striker,
        ] {
            let grouped = position.to_group_position();
            assert!(
                groups.contains(&stored_position(&grouped)),
                "{position:?} grouped to {grouped:?} with no stored group name"
            );
        }

        for (region, expected) in [
            (super::YouthScoutingRegion::Domestic, "Domestic"),
            (super::YouthScoutingRegion::International, "International"),
        ] {
            assert_eq!(stored_youth_region(region), expected);
        }
        for (objective, expected) in [
            (super::YouthScoutingObjective::Balanced, "Balanced"),
            (
                super::YouthScoutingObjective::HighPotential,
                "HighPotential",
            ),
            (super::YouthScoutingObjective::ReadySoon, "ReadySoon"),
        ] {
            assert_eq!(stored_youth_objective(objective), expected);
        }
    }
}
