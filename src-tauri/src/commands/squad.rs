use log::info;
use serde::de::value::Error as ValueError;
use serde::de::{DeserializeOwned, IntoDeserializer};
use std::sync::Arc;
use tauri::State;

use ofm_core::custom_tactics::parse_play_style;
use ofm_core::game::Game;
use ofm_core::live_match_manager::AutoSetPieces;
use ofm_core::match_day_eligibility::validate_starting_xi;
use ofm_core::player_rating::SLOT_POSITION_UNKNOWN_ERROR;
use ofm_core::state::{Career, StateManager};
use ofm_core::tactics_lineup::eleven_with_a_starter_benched;
use ofm_core::training::{SquadFitness, MAX_TRAINING_GROUPS};

use crate::commands::util::{mutate_active_game_for, user_team_id, user_team_mut};

const UNKNOWN_TRAINING_FOCUS: &str = "be.error.unknownTrainingFocus";
const UNKNOWN_TACTICS_VALUE: &str = "be.error.unknownTacticsValue";

/// The value with this name, as saves and the screens spell it, or `unknown` when there is none.
fn parse_by_name<T: DeserializeOwned>(name: &str, unknown: &str) -> Result<T, String> {
    T::deserialize(name.into_deserializer()).map_err(|_: ValueError| unknown.to_string())
}

/// Sets the user's formation and drops roles the new shape no longer admits.
fn apply_formation(game: &mut Game, formation: &str) -> Result<(), String> {
    let team_id = user_team_id(game)?;

    // Note: `player.position` is intentionally NOT mutated here. A player's
    // stored position is their natural position; the position they are
    // *deployed* in is derived on demand from the formation + starting XI
    // (see `player_rating::deployed_position`). The previous stat-ranked
    // bucket overwrite corrupted role validation and match simulation
    // (issue #257).
    let team = user_team_mut(game)?;
    team.change_formation(formation);

    reconcile_player_roles(game, &team_id);

    Ok(())
}

/// Where a slot move judges the role of the slot's saved starter.
enum RoleJudged {
    /// At the saved slot he stands in: no match is waiting at kick-off, or he is on its bench (the
    /// saved team then still has him in that slot, so its roles must stay valid for it).
    AtTheSavedSlot,
    /// At the slot he fills in the match waiting at kick-off (a swap before it may have moved him).
    AtMatchSlot(usize),
}

/// Moves one slot of the user's formation to another position of its line, and drops the role of the
/// slot's starter if the position he plays does not admit it. `position` is a position's name
/// ("DefensiveMidfielder"). Only his role is judged (a move elsewhere touches no other role), and
/// where a match waits at kick-off it is the slot he fills there, which a swap may have changed from
/// the saved one. Says whether his saved role was removed.
fn apply_slot_position(
    game: &mut Game,
    slot_index: usize,
    position: &str,
    judged: &RoleJudged,
) -> Result<bool, String> {
    let position: domain::player::Position =
        serde_json::from_value(serde_json::Value::String(position.to_string()))
            .map_err(|_| SLOT_POSITION_UNKNOWN_ERROR.to_string())?;
    let team = user_team_mut(game)?;
    ofm_core::player_rating::set_slot_position(team, slot_index, position)?;

    let judged_slot = match judged {
        RoleJudged::AtTheSavedSlot => slot_index,
        RoleJudged::AtMatchSlot(index) => *index,
    };
    let invalidated_starter = starter_whose_role_the_slot_refuses(team, slot_index, judged_slot);
    let removed = invalidated_starter.is_some();
    if let Some(starter) = invalidated_starter {
        team.player_roles.remove(&starter);
    }

    Ok(removed)
}

/// The saved starter of `slot_index`, when the position of `judged_slot` (the slot he plays) does
/// not admit the role he was given.
fn starter_whose_role_the_slot_refuses(
    team: &domain::team::Team,
    slot_index: usize,
    judged_slot: usize,
) -> Option<String> {
    let slot = ofm_core::player_rating::team_slots(team)
        .get(judged_slot)?
        .clone();
    let starter = team.starting_xi_ids.get(slot_index)?;
    let role = team.player_roles.get(starter.as_str())?;
    (!role_valid_for_position(role, &slot)).then(|| starter.clone())
}

/// A save that rewrote the team's roles also reaches the match waiting at kick-off. A hand-off the
/// match cannot take is logged, not reported: the save is done, and an error here would roll the
/// screen back to roles that are no longer the saved ones.
pub(crate) fn follow_saved_roles_into_the_waiting_match(state: &StateManager, game: &Game) {
    if let Err(error) =
        crate::application::live_match::follow_saved_roles_before_kick_off(state, game)
    {
        log::warn!("[cmd] the waiting match did not take the saved roles: {error}");
    }
}

pub fn set_formation_internal(
    state: &StateManager,
    career: Career,
    formation: &str,
) -> Result<Game, String> {
    ofm_core::custom_tactics::formation_lines(formation)?;
    // One step against a role save, a swap or a kick-off: the commit and the hand-off to the match.
    let _operation = crate::application::live_session::operation();
    let game = mutate_active_game_for(state, career, |game| apply_formation(game, formation))?;
    follow_saved_roles_into_the_waiting_match(state, &game);
    Ok(game)
}

/// Picks a tactic preset: its formation and play style, and the phase blueprint
/// that style implies (`blueprint_for`, the same one AI clubs take the field with).
///
/// Distinct from `set_play_style_internal` on purpose: tweaking the style alone
/// must not wipe dials a manager tuned by hand, but choosing a whole preset is
/// a request for that preset's setup (#365).
///
/// With `keep_instructions` (the manager answered "Keep mine", or nothing of theirs would be
/// replaced) the formation and play style are written in the same one mutation and the manager's own
/// team instructions are left as they are. A refused style or formation must leave both untouched.
pub fn apply_tactic_preset_internal(
    state: &StateManager,
    career: Career,
    formation: &str,
    play_style: &str,
    keep_instructions: bool,
) -> Result<Game, String> {
    let style = parse_play_style(play_style)?;
    ofm_core::custom_tactics::formation_lines(formation)?;
    // One step against a role save, a swap or a kick-off: the commit and the hand-off to the match.
    let _operation = crate::application::live_session::operation();
    let game = mutate_active_game_for(state, career, |game| {
        apply_formation(game, formation)?;

        let team = user_team_mut(game)?;
        if !keep_instructions {
            team.tactics_phase = ofm_core::ai_tactics::blueprint_for(&style);
        }
        team.play_style = style;

        Ok(())
    })?;
    follow_saved_roles_into_the_waiting_match(state, &game);
    Ok(game)
}

#[tauri::command]
pub fn apply_tactic_preset(
    state: State<'_, Arc<StateManager>>,
    formation: String,
    play_style: String,
    keep_instructions: Option<bool>,
    career_token: u64,
) -> Result<Game, String> {
    info!("[cmd] apply_tactic_preset: {} / {}", formation, play_style);
    apply_tactic_preset_internal(
        &state,
        Career::Token(career_token),
        &formation,
        &play_style,
        keep_instructions.unwrap_or(false),
    )
}

/// Whether the manager's phase dials differ from a play style's blueprint: their own style's, or,
/// asked about a style, the one a preset of that style would put in their place.
///
/// The Tactics screen's unsaved-changes badge compares formation and style on its own; this is the
/// part only the backend can answer, because `blueprint_for` is the rule that defines a style's
/// dials and the frontend holds no copy of it. The screen asks it about a preset's style before
/// applying the preset: if the dials already equal that blueprint nothing of the manager's would be
/// replaced and it applies without asking.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TacticsBlueprintStatus {
    pub modified: bool,
}

pub fn get_tactics_blueprint_status_internal(
    state: &StateManager,
    play_style: Option<&str>,
) -> Result<TacticsBlueprintStatus, String> {
    let asked_style = play_style.map(parse_play_style).transpose()?;
    state
        .get_game(|game| {
            let team_id = user_team_id(game)?;
            let team = game
                .teams
                .iter()
                .find(|team| team.id == team_id)
                .ok_or_else(|| "be.error.managedTeamNotFound".to_string())?;
            let style = asked_style.as_ref().unwrap_or(&team.play_style);
            Ok(TacticsBlueprintStatus {
                modified: team.tactics_phase != ofm_core::ai_tactics::blueprint_for(style),
            })
        })
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())?
}

#[tauri::command]
pub fn get_tactics_blueprint_status(
    state: State<'_, Arc<StateManager>>,
    play_style: Option<String>,
) -> Result<TacticsBlueprintStatus, String> {
    get_tactics_blueprint_status_internal(&state, play_style.as_deref())
}

pub fn set_starting_xi_internal(
    state: &StateManager,
    career: Career,
    player_ids: Vec<String>,
) -> Result<Game, String> {
    save_the_eleven(state, career, |_, _| Ok(player_ids))
}

/// Sends a starter of the user's club to the bench; the match-day rule says who takes his slot
/// (`eleven_with_a_starter_benched`), and the eleven is saved as one the manager picked.
pub fn bench_starter_internal(
    state: &StateManager,
    career: Career,
    player_id: &str,
) -> Result<Game, String> {
    save_the_eleven(state, career, |game, team_id| {
        eleven_with_a_starter_benched(game, team_id, player_id)
    })
}

/// Saves the eleven `choose` picks for the user's club (the game and the club's id).
fn save_the_eleven(
    state: &StateManager,
    career: Career,
    choose: impl FnOnce(&Game, &str) -> Result<Vec<String>, String>,
) -> Result<Game, String> {
    // One step against a role save, a swap or a kick-off: the commit and the hand-off to the match.
    let _operation = crate::application::live_session::operation();
    let game = mutate_active_game_for(state, career, |game| {
        let team_id = user_team_id(game)?;
        let player_ids = choose(game, &team_id)?;
        // Refused before anything is written: the screens and an MCP agent both save through here.
        validate_starting_xi(&game.players, &team_id, &player_ids)?;

        let team = user_team_mut(game)?;
        team.starting_xi_ids = player_ids;

        reconcile_player_roles(game, &team_id);

        Ok(())
    })?;
    follow_saved_roles_into_the_waiting_match(state, &game);
    Ok(game)
}

/// Moves one slot of the user's formation to another position of its line (a centre midfielder
/// asked to play as a defensive midfielder). The manager's own saved team: a match waiting at
/// kick-off follows, with its roles and each starter's familiarity.
pub fn set_slot_position_internal(
    state: &StateManager,
    career: Career,
    slot_index: usize,
    position: &str,
) -> Result<Game, String> {
    // One step against a role save, a swap or a kick-off: the commit and the hand-off to the match.
    let _operation = crate::application::live_session::operation();
    // The saved starter of the slot, the team's shape, and where he plays in a match waiting at
    // kick-off (a swap may have moved him; none when it has another shape): read before the game
    // is locked.
    let (starter, formation) = state
        .get_game(|game| {
            let team = game
                .teams
                .iter()
                .find(|team| game.manager.team_id.as_deref() == Some(team.id.as_str()))?;
            Some((
                team.starting_xi_ids.get(slot_index).cloned(),
                team.formation.clone(),
            ))
        })
        .flatten()
        .unwrap_or_default();
    let deployment = starter.as_deref().and_then(|id| {
        crate::application::live_match::user_slot_index_before_kick_off(state, id, &formation)
    });
    let mut role_removed = false;
    let game = mutate_active_game_for(state, career, |game| {
        let judged = match deployment {
            Some((token, Some(index))) if token == game.career_token => {
                RoleJudged::AtMatchSlot(index)
            }
            _ => RoleJudged::AtTheSavedSlot,
        };
        role_removed = apply_slot_position(game, slot_index, position, &judged)?;
        Ok(())
    })?;
    // The match takes the moved slot (and with it the roles each slot admits). The starter's role is
    // handed over only when this move removed it: a role changed in the match since is not this
    // move's to put back, his own included.
    follow_saved_slots_into_the_waiting_match(state, &game);
    if let Some(starter) = starter.filter(|_| role_removed) {
        if let Err(error) = crate::application::live_match::follow_saved_role_before_kick_off(
            state, &game, &starter,
        ) {
            log::warn!("[cmd] the waiting match did not take the starter's role: {error}");
        }
    }
    Ok(game)
}

/// A moved slot also reaches the match waiting at kick-off. A hand-off the match cannot take is
/// logged, not reported: the save is done (as for the roles).
pub(crate) fn follow_saved_slots_into_the_waiting_match(state: &StateManager, game: &Game) {
    if let Err(error) =
        crate::application::live_match::follow_saved_slots_before_kick_off(state, game)
    {
        log::warn!("[cmd] the waiting match did not take the moved slot: {error}");
    }
}

#[tauri::command]
pub fn set_slot_position(
    state: State<'_, Arc<StateManager>>,
    slot_index: usize,
    position: String,
    career_token: u64,
) -> Result<Game, String> {
    info!("[cmd] set_slot_position: {slot_index} {position}");
    set_slot_position_internal(&state, Career::Token(career_token), slot_index, &position)
}

#[tauri::command]
pub fn set_formation(
    state: State<'_, Arc<StateManager>>,
    formation: String,
    career_token: u64,
) -> Result<Game, String> {
    info!("[cmd] set_formation: {}", formation);
    set_formation_internal(&state, Career::Token(career_token), &formation)
}

#[tauri::command]
pub fn set_starting_xi(
    state: State<'_, Arc<StateManager>>,
    player_ids: Vec<String>,
    career_token: u64,
) -> Result<Game, String> {
    info!("[cmd] set_starting_xi: {} players", player_ids.len());
    set_starting_xi_internal(&state, Career::Token(career_token), player_ids)
}

#[tauri::command]
pub fn bench_starter(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    career_token: u64,
) -> Result<Game, String> {
    info!("[cmd] bench_starter: {player_id}");
    bench_starter_internal(&state, Career::Token(career_token), &player_id)
}

#[tauri::command]
pub fn set_play_style(
    state: State<'_, Arc<StateManager>>,
    play_style: String,
    career_token: u64,
) -> Result<Game, String> {
    info!("[cmd] set_play_style: {}", play_style);
    set_play_style_internal(&state, Career::Token(career_token), &play_style)
}

pub fn set_play_style_internal(
    state: &StateManager,
    career: Career,
    play_style: &str,
) -> Result<Game, String> {
    let style = parse_play_style(play_style)?;
    mutate_active_game_for(state, career, |game| {
        let team = user_team_mut(game)?;
        team.play_style = style;

        Ok(())
    })
}

#[tauri::command]
pub fn set_team_match_roles(
    state: State<'_, Arc<StateManager>>,
    match_roles: domain::team::MatchRoles,
    career_token: u64,
) -> Result<Game, String> {
    info!("[cmd] set_team_match_roles");
    set_team_match_roles_internal(&state, Career::Token(career_token), match_roles)
}

pub fn set_team_match_roles_internal(
    state: &StateManager,
    career: Career,
    match_roles: domain::team::MatchRoles,
) -> Result<Game, String> {
    mutate_active_game_for(state, career, |game| {
        let team = user_team_mut(game)?;
        team.match_roles = match_roles;

        Ok(())
    })
}

#[tauri::command]
pub fn get_squad_fitness(
    state: State<'_, Arc<StateManager>>,
) -> Result<Option<SquadFitness>, String> {
    get_squad_fitness_internal(&state)
}

/// How fit the user's squad is, from the one summary the staff's warnings read too; none when the
/// user has no club.
pub fn get_squad_fitness_internal(state: &StateManager) -> Result<Option<SquadFitness>, String> {
    state
        .get_game(|game| {
            let team_id = game.manager.team_id.as_deref()?;
            Some(ofm_core::training::squad_fitness(game, team_id))
        })
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())
}

#[tauri::command]
pub fn set_training(
    state: State<'_, Arc<StateManager>>,
    focus: String,
    intensity: String,
    career_token: u64,
) -> Result<Game, String> {
    info!(
        "[cmd] set_training: focus={}, intensity={}",
        focus, intensity
    );
    set_training_internal(&state, Career::Token(career_token), &focus, &intensity)
}

pub fn set_training_internal(
    state: &StateManager,
    career: Career,
    focus: &str,
    intensity: &str,
) -> Result<Game, String> {
    let training_focus = parse_by_name(focus, UNKNOWN_TRAINING_FOCUS)?;
    let training_intensity = parse_by_name(intensity, "be.error.unknownTrainingIntensity")?;
    mutate_active_game_for(state, career, |game| {
        let team = user_team_mut(game)?;
        team.training_focus = training_focus;
        team.training_intensity = training_intensity;

        Ok(())
    })
}

/// Every rating's tier, 0 to 99, for the screens that colour a rating. Needs no game, so the
/// package editor, which works on package data alone, reads it too.
#[tauri::command]
pub fn get_rating_tiers() -> Vec<ofm_core::player_tier::PlayerTier> {
    ofm_core::player_tier::rating_tiers()
}

#[tauri::command]
pub fn get_morale_bands() -> Vec<ofm_core::morale::MoraleStatus> {
    ofm_core::morale::morale_bands()
}

/// The band of every condition from 0 to 100, indexed by condition. It needs no game.
#[tauri::command]
pub fn get_condition_bands() -> Vec<ofm_core::training::ConditionStatus> {
    ofm_core::training::condition_bands()
}

#[tauri::command]
pub fn get_training_focus_attributes() -> Vec<ofm_core::training::TrainingFocusAttributes> {
    ofm_core::training::training_focus_attributes()
}

#[tauri::command]
pub fn set_training_schedule(
    state: State<'_, Arc<StateManager>>,
    schedule: String,
    career_token: u64,
) -> Result<Game, String> {
    info!("[cmd] set_training_schedule: {}", schedule);
    set_training_schedule_internal(&state, Career::Token(career_token), &schedule)
}

pub fn set_training_schedule_internal(
    state: &StateManager,
    career: Career,
    schedule: &str,
) -> Result<Game, String> {
    let training_schedule = parse_by_name(schedule, "be.error.unknownTrainingSchedule")?;
    mutate_active_game_for(state, career, |game| {
        let team = user_team_mut(game)?;
        team.training_schedule = training_schedule;

        Ok(())
    })
}

#[tauri::command]
pub fn set_training_groups(
    state: State<'_, Arc<StateManager>>,
    groups: Vec<domain::team::TrainingGroup>,
    career_token: u64,
) -> Result<Game, String> {
    info!("[cmd] set_training_groups: {} groups", groups.len());
    set_training_groups_internal(&state, Career::Token(career_token), groups)
}

/// Replaces the user's club's training groups. More than the limit is refused, except that a save
/// that already holds more may keep as many as it has, so its groups can still be changed.
pub fn set_training_groups_internal(
    state: &StateManager,
    career: Career,
    groups: Vec<domain::team::TrainingGroup>,
) -> Result<Game, String> {
    mutate_active_game_for(state, career, |game| {
        let team = user_team_mut(game)?;
        if groups.len() > MAX_TRAINING_GROUPS.max(team.training_groups.len()) {
            return Err(format!(
                "be.error.tooManyTrainingGroups?max={MAX_TRAINING_GROUPS}"
            ));
        }
        team.training_groups = groups;

        Ok(())
    })
}

#[tauri::command]
pub fn set_player_training_focus(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    focus: Option<serde_json::Value>,
    career_token: u64,
) -> Result<Game, String> {
    set_player_training_focus_internal(
        &state,
        Career::Token(career_token),
        &player_id,
        focus.as_ref(),
    )
}

pub fn set_player_training_focus_internal(
    state: &StateManager,
    career: Career,
    player_id: &str,
    focus: Option<&serde_json::Value>,
) -> Result<Game, String> {
    let training_focus = match focus {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(name)) => Some(parse_by_name(name, UNKNOWN_TRAINING_FOCUS)?),
        Some(_) => return Err(UNKNOWN_TRAINING_FOCUS.to_string()),
    };
    info!(
        "[cmd] set_player_training_focus: player={}, focus={:?}",
        player_id, training_focus
    );
    mutate_active_game_for(state, career, |game| {
        let team_id = user_team_id(game)?;

        if let Some(player) = game
            .players
            .iter_mut()
            .find(|p| p.id == player_id && p.team_id.as_deref() == Some(team_id.as_str()))
        {
            player.training_focus = training_focus;
        } else {
            return Err("be.error.playerNotFound".to_string());
        }

        Ok(())
    })
}

#[tauri::command]
pub fn set_player_squad_role(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    squad_role: String,
    career_token: u64,
) -> Result<Game, String> {
    set_player_squad_role_internal(&state, Career::Token(career_token), &player_id, &squad_role)
}

pub fn set_player_squad_role_internal(
    state: &StateManager,
    career: Career,
    player_id: &str,
    squad_role: &str,
) -> Result<Game, String> {
    info!(
        "[cmd] set_player_squad_role: player={}, squad_role={}",
        player_id, squad_role
    );
    let target_role = parse_by_name(squad_role, "be.error.invalidSquadRole")?;
    mutate_active_game_for(state, career, |game| {
        let team_id = user_team_id(game)?;
        let current_date = game.clock.today();

        let player_index = game
            .players
            .iter()
            .position(|player| player.id == player_id)
            .ok_or("be.error.playerNotFound".to_string())?;

        if game.players[player_index].team_id.as_deref() != Some(team_id.as_str()) {
            return Err("be.error.playerNotInSquad".to_string());
        }

        if matches!(target_role, domain::player::SquadRole::Youth) {
            let young_enough = ofm_core::roster::young_enough_for_youth_academy(
                &game.players[player_index].date_of_birth,
                current_date,
            )
            .ok_or("be.error.invalidDateOfBirth".to_string())?;
            if !young_enough {
                return Err("be.error.youthAcademyOverage".to_string());
            }
        }

        // Drop the player from the XI first. It is the only step here that can
        // fail, and mutate_active_game mutates the live game, so doing it after
        // the squad-role write would leave that write in place on an error.
        if matches!(target_role, domain::player::SquadRole::Youth) {
            user_team_mut(game)?
                .starting_xi_ids
                .retain(|id| id != player_id);
        }

        game.players[player_index].squad_role = target_role;

        Ok(())
    })
}

#[tauri::command]
pub fn auto_select_set_pieces(
    state: State<'_, Arc<StateManager>>,
    player_ids: Vec<String>,
) -> Result<AutoSetPieces, String> {
    log::debug!("[cmd] auto_select_set_pieces: {} players", player_ids.len());
    auto_select_set_pieces_internal(&state, &player_ids)
}

pub fn auto_select_set_pieces_internal(
    state: &StateManager,
    player_ids: &[String],
) -> Result<AutoSetPieces, String> {
    state
        .get_game(|game| ofm_core::live_match_manager::auto_select_set_pieces(game, player_ids))
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())
}

pub fn assign_jersey_number_internal(
    state: &StateManager,
    career: Career,
    player_id: &str,
    jersey_number: Option<u8>,
) -> Result<Game, String> {
    mutate_active_game_for(state, career, |game| {
        let team_id = user_team_id(game)?;

        if let Some(n) = jersey_number {
            if !(1..=99).contains(&n) {
                return Err("be.error.jerseyNumberOutOfRange".to_string());
            }
            let conflict = game.players.iter().any(|p| {
                p.id != player_id
                    && p.team_id.as_deref() == Some(team_id.as_str())
                    && p.jersey_number == Some(n)
            });
            if conflict {
                return Err("be.error.jerseyNumberTaken".to_string());
            }
        }

        let player = game
            .players
            .iter_mut()
            .find(|p| p.id == player_id && p.team_id.as_deref() == Some(team_id.as_str()))
            .ok_or("be.error.playerNotFound".to_string())?;

        player.jersey_number = jersey_number;
        Ok(())
    })
}

#[tauri::command]
pub fn assign_jersey_number(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    jersey_number: Option<u8>,
    career_token: u64,
) -> Result<Game, String> {
    info!(
        "[cmd] assign_jersey_number: player={}, number={:?}",
        player_id, jersey_number
    );
    assign_jersey_number_internal(
        &state,
        Career::Token(career_token),
        &player_id,
        jersey_number,
    )
}

pub fn set_team_kit_pattern_internal(
    state: &StateManager,
    career: Career,
    kit_pattern: domain::team::KitPattern,
) -> Result<Game, String> {
    mutate_active_game_for(state, career, |game| {
        if game.season_context.phase != domain::season::SeasonPhase::Preseason {
            return Err("be.error.kitChangesLockedInSeason".to_string());
        }

        let team_id = user_team_id(game)?;

        let team = game
            .teams
            .iter_mut()
            .find(|t| t.id == team_id)
            .ok_or("be.error.teamNotFound".to_string())?;

        team.kit_pattern = kit_pattern;
        Ok(())
    })
}

#[tauri::command]
pub fn set_team_kit_pattern(
    state: State<'_, Arc<StateManager>>,
    kit_pattern: domain::team::KitPattern,
    career_token: u64,
) -> Result<Game, String> {
    info!("[cmd] set_team_kit_pattern: {:?}", kit_pattern);
    set_team_kit_pattern_internal(&state, Career::Token(career_token), kit_pattern)
}

/// Drop any assigned player function (role) that is no longer valid for the
/// granular field position the player now occupies in the starting XI.
///
/// The backend only tracks coarse position buckets on `player.position`, so the
/// granular slot is derived from the team's formation + starting XI order (the
/// same mapping the UI uses). This keeps player functions dependent on the
/// player's *current* field position: e.g. a striker's `Poacher` is cleared
/// when they are moved into a defensive slot.
pub(crate) fn reconcile_player_roles(game: &mut Game, team_id: &str) {
    // Natural position of every player on the team, for validating roles of
    // players who are not in the starting XI (bench players have no slot).
    let natural_positions: std::collections::HashMap<String, domain::player::Position> = game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some(team_id))
        .map(|p| (p.id.clone(), p.natural_position.clone()))
        .collect();

    let Some(team) = game.teams.iter_mut().find(|t| t.id == team_id) else {
        return;
    };
    if team.player_roles.is_empty() {
        return;
    }

    // The slots the club fields, a moved one as the manager moved it: a role valid for that slot is
    // kept, as the match will play it.
    let slots = ofm_core::player_rating::team_slots(team);
    // Validate EVERY assigned role, not just starters: a role that was valid in
    // a player's slot must be cleared once they are benched (validated against
    // their natural position there), otherwise the stale assignment persists and
    // leaks back into match simulation.
    let invalid: Vec<String> = team
        .player_roles
        .iter()
        .filter_map(|(player_id, role)| {
            let position = team
                .starting_xi_ids
                .iter()
                .position(|id| id == player_id)
                .and_then(|slot_index| slots.get(slot_index).cloned())
                .or_else(|| natural_positions.get(player_id).cloned())?;
            if role_valid_for_position(role, &position) {
                None
            } else {
                Some(player_id.clone())
            }
        })
        .collect();

    for player_id in invalid {
        team.player_roles.remove(&player_id);
    }
}

/// Whether a role may be given to a player in this position.
///
/// The table itself lives on `domain::player::Position::valid_roles` — it used
/// to live here, which put it out of reach of `ofm_core` and made a second
/// backend copy the only way to assign a role below the command layer.
fn role_valid_for_position(
    role: &domain::team::PlayerRole,
    pos: &domain::player::Position,
) -> bool {
    pos.admits_role(role)
}

#[tauri::command]
pub fn set_player_role(
    state: State<'_, Arc<StateManager>>,
    player_id: String,
    role: Option<String>,
    career_token: u64,
) -> Result<Game, String> {
    set_player_role_internal(&state, Career::Token(career_token), player_id, role)
}

pub fn set_player_role_internal(
    state: &StateManager,
    career: Career,
    player_id: String,
    role: Option<String>,
) -> Result<Game, String> {
    info!(
        "[cmd] set_player_role: player={} role={:?}",
        player_id, role
    );
    // One step against a swap or a kick-off: the read of his slot, the save and the hand-off to
    // the match. The data locks are still taken one at a time, never nested.
    let _operation = crate::application::live_session::operation();
    // Where a pre-match swap has put him, read before the game lock (the two locks are never
    // nested). A swap or a change of shape moves players in the waiting match alone, so the saved
    // team's slots no longer describe it. If a swap lands between this read and the save, the
    // saved role is judged by the old slot while the match is still handed the right one: the
    // hand-off below filters it by the slot he now fills.
    let waiting_slot = crate::application::live_match::user_slot_before_kick_off(state, &player_id);
    let game = mutate_active_game_for(state, career, |game| {
        let team_id = user_team_id(game)?;
        let game_career_token = game.career_token;

        // Validate the role against where the player is actually deployed (the
        // granular slot from formation + starting XI), falling back to their
        // natural position when they are not in the starting XI. Using the
        // deployed slot keeps the validator in agreement with the role options
        // the UI offers and fixes spurious rejections (issue #257).
        let natural_position = game
            .players
            .iter()
            .find(|p| p.id == player_id && p.team_id.as_deref() == Some(&team_id))
            .map(|p| p.natural_position.clone())
            .ok_or_else(|| "be.error.playerNotOnTeam".to_string())?;
        let team = user_team_mut(game)?;
        let validation_position = match waiting_slot {
            Some((career_token, slot)) if career_token == game_career_token => slot,
            _ => ofm_core::player_rating::deployed_position(team, &player_id)
                .unwrap_or(natural_position),
        };

        match role {
            Some(r) => {
                let role_enum = r
                    .parse::<domain::team::PlayerRole>()
                    .map_err(|_| "be.error.invalidPlayerRole".to_string())?;
                if !role_valid_for_position(&role_enum, &validation_position) {
                    return Err("be.error.roleNotValidForPosition".to_string());
                }
                team.player_roles.insert(player_id.clone(), role_enum);
            }
            None => {
                team.player_roles.remove(&player_id);
            }
        }

        Ok(())
    })?;
    // The role is saved. A hand-off the waiting match cannot take is logged, not reported: an
    // error here would roll the pre-match screen back to a role that is no longer the saved one.
    if let Err(error) =
        crate::application::live_match::follow_saved_role_before_kick_off(state, &game, &player_id)
    {
        log::warn!(
            "[cmd] set_player_role: the waiting match did not take {player_id}'s role: {error}"
        );
    }
    Ok(game)
}

/// One optional value per tactical dial, as the screen sends them; `None` leaves a dial alone.
#[derive(Debug, Default)]
pub(crate) struct TacticsPhasePatch {
    pub(crate) build_up_style: Option<String>,
    pub(crate) width: Option<String>,
    pub(crate) tempo: Option<String>,
    pub(crate) defensive_line: Option<String>,
    pub(crate) pressing_intensity: Option<String>,
    pub(crate) defensive_shape: Option<String>,
    pub(crate) marking_style: Option<String>,
    pub(crate) counter_press_duration: Option<String>,
    pub(crate) break_speed: Option<String>,
}

// One `Option<String>` per tactical dial is the IPC signature the UI sends; the command gathers
// them into a `TacticsPhasePatch` for the internal function.
#[expect(
    clippy::too_many_arguments,
    reason = "the IPC signature the screen sends: one optional value per tactical dial"
)]
#[tauri::command]
pub fn set_tactics_phase(
    state: State<'_, Arc<StateManager>>,
    build_up_style: Option<String>,
    width: Option<String>,
    tempo: Option<String>,
    defensive_line: Option<String>,
    pressing_intensity: Option<String>,
    defensive_shape: Option<String>,
    marking_style: Option<String>,
    counter_press_duration: Option<String>,
    break_speed: Option<String>,
    career_token: u64,
) -> Result<Game, String> {
    set_tactics_phase_internal(
        &state,
        Career::Token(career_token),
        TacticsPhasePatch {
            build_up_style,
            width,
            tempo,
            defensive_line,
            pressing_intensity,
            defensive_shape,
            marking_style,
            counter_press_duration,
            break_speed,
        },
    )
}

/// Sets one dial to the value sent for it; `None` leaves it alone.
fn turn_dial<T: DeserializeOwned>(dial: &mut T, value: Option<String>) -> Result<(), String> {
    if let Some(name) = value {
        *dial = parse_by_name(&name, UNKNOWN_TACTICS_VALUE)?;
    }
    Ok(())
}

pub(crate) fn set_tactics_phase_internal(
    state: &StateManager,
    career: Career,
    patch: TacticsPhasePatch,
) -> Result<Game, String> {
    info!("[cmd] set_tactics_phase");
    let game = mutate_active_game_for(state, career, |game| {
        let team = user_team_mut(game)?;
        // Turned on a copy, so a refused value leaves every dial where it was.
        let mut dials = team.tactics_phase.clone();
        turn_dial(&mut dials.build_up_style, patch.build_up_style)?;
        turn_dial(&mut dials.width, patch.width)?;
        turn_dial(&mut dials.tempo, patch.tempo)?;
        turn_dial(&mut dials.defensive_line, patch.defensive_line)?;
        turn_dial(&mut dials.pressing_intensity, patch.pressing_intensity)?;
        turn_dial(&mut dials.defensive_shape, patch.defensive_shape)?;
        turn_dial(&mut dials.marking_style, patch.marking_style)?;
        turn_dial(
            &mut dials.counter_press_duration,
            patch.counter_press_duration,
        )?;
        turn_dial(&mut dials.break_speed, patch.break_speed)?;
        team.tactics_phase = dials;

        Ok(())
    })?;
    // The dials are saved. A hand-off the waiting match cannot take is logged, not reported: an
    // error here would roll the pre-match screen back to dials that are no longer the saved ones.
    if let Err(error) =
        crate::application::live_match::follow_saved_dials_before_kick_off(state, &game)
    {
        log::warn!("[cmd] set_tactics_phase: the waiting match did not take the dials: {error}");
    }
    Ok(game)
}

#[cfg(test)]
mod tests {
    use super::TacticsBlueprintStatus;
    use super::{
        apply_tactic_preset_internal, bench_starter_internal, get_condition_bands,
        get_rating_tiers, get_squad_fitness_internal, get_tactics_blueprint_status_internal,
        set_formation_internal, set_play_style_internal, set_player_role_internal,
        set_player_squad_role_internal, set_player_training_focus_internal,
        set_starting_xi_internal, set_tactics_phase_internal, TacticsPhasePatch,
    };
    use domain::date::Day;
    use domain::manager::Manager;
    use domain::player::{Player, PlayerAttributes, Position, SquadRole};
    use domain::team::Team;
    use domain::team::{PitchWidth, PlayStyle, Tempo};
    use domain::team::{TrainingFocus, TrainingGroup};
    use ofm_core::ai_tactics::blueprint_for;
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;
    use ofm_core::state::Career;
    use ofm_core::state::StateManager;

    fn default_attrs() -> PlayerAttributes {
        PlayerAttributes {
            pace: 60,
            stamina: 60,
            strength: 60,
            agility: 60,
            passing: 60,
            shooting: 60,
            tackling: 60,
            dribbling: 60,
            defending: 60,
            positioning: 60,
            vision: 60,
            decisions: 60,
            composure: 60,
            aggression: 60,
            teamwork: 60,
            leadership: 60,
            handling: 30,
            reflexes: 30,
            aerial: 60,
        }
    }

    fn make_user_team() -> Team {
        let mut team = make_team("team-1", "User FC", "USR");
        team.manager_id = Some("manager-1".to_string());
        team.starting_xi_ids = vec!["player-1".to_string()];
        team
    }

    fn make_team(id: &str, name: &str, short_name: &str) -> Team {
        Team::new(
            id.to_string(),
            name.to_string(),
            short_name.to_string(),
            "England".to_string(),
            "London".to_string(),
            format!("{} Ground", name),
            25_000,
        )
    }

    fn make_player(date_of_birth: &str) -> Player {
        make_player_for_team("player-1", "team-1", date_of_birth)
    }

    fn make_player_for_team(id: &str, team_id: &str, date_of_birth: &str) -> Player {
        let mut player = Player::new(
            id.to_string(),
            "P. One".to_string(),
            "Player One".to_string(),
            date_of_birth.to_string(),
            "England".to_string(),
            Position::Forward,
            default_attrs(),
        );
        player.team_id = Some(team_id.to_string());
        player
    }

    fn make_game(player: Player) -> Game {
        let clock = GameClock::new(Day::from_ymd(2026, 8, 1).unwrap().noon());
        let mut manager = Manager::new(
            "manager-1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team-1".to_string());

        Game::new(
            clock,
            manager,
            vec![make_user_team()],
            vec![player],
            vec![],
            vec![],
        )
    }

    /// The manager holds a team id, but no club in the world has it. This used
    /// to be a silent no-op: the lookup was written `if let Some(team) = ...`
    /// with no else, so the command reported success having changed nothing.
    fn make_game_with_dangling_team_id(player: Player) -> Game {
        let mut game = make_game(player);
        game.teams[0].id = "team-elsewhere".to_string();
        game
    }

    /// Given an active game whose club has one fit player on 30 and one injured player on 10
    /// When the squad fitness is asked for
    /// Then the figures are over the fit player alone; with no game the command says so, and a
    ///      manager with no club has none.
    #[test]
    fn get_squad_fitness_internal_answers_from_the_users_club() {
        let state = StateManager::new();
        assert_eq!(
            get_squad_fitness_internal(&state).err().as_deref(),
            Some("be.error.noActiveGameSession")
        );

        let mut fit = make_player("1998-01-01");
        fit.condition = 30;
        let mut injured = make_player_for_team("player-2", "team-1", "1998-01-01");
        injured.condition = 10;
        injured.injury = Some(domain::player::Injury {
            name: "knock".to_string(),
            days_remaining: 5,
        });
        let mut game = make_game(fit);
        game.players.push(injured);
        state.set_game(game.clone());

        let fitness = get_squad_fitness_internal(&state)
            .expect("fitness")
            .expect("a summary");

        assert_eq!(fitness.players, 1);
        assert_eq!(fitness.average_condition, Some(30.0));
        assert_eq!(fitness.exhausted_count, 1);
        assert_eq!(fitness.critical_count, 0);
        // The injured player is outside the figures but not outside the lists.
        assert_eq!(fitness.statuses.len(), 2);
        assert_eq!(
            fitness.statuses["player-2"].band,
            ofm_core::training::FitnessStatus::Critical
        );

        game.manager.team_id = None;
        state.set_game(game);
        assert_eq!(get_squad_fitness_internal(&state), Ok(None));
    }

    #[test]
    fn set_formation_internal_reports_a_team_id_that_matches_no_club() {
        let state = StateManager::new();
        state.set_game(make_game_with_dangling_team_id(make_player("1998-01-01")));

        let result = set_formation_internal(&state, Career::Active, "4-3-3");

        assert_eq!(result.err(), Some("be.error.teamNotFound".into()));

        let stored = state.get_game(|game| game.clone()).expect("stored game");
        assert_ne!(stored.teams[0].formation, "4-3-3");
    }

    /// Given career B is active (token 2) and a screen still holds career A's token (1)
    /// When the lineup, formation, style, role and training writes arrive with A's token
    /// Then each is refused with the career-changed key and career B's club is untouched.
    #[test]
    fn squad_writes_for_a_replaced_career_are_refused_and_change_nothing() {
        use super::{set_starting_xi_internal, set_training_internal};
        let state = StateManager::new();
        let mut game = make_game(make_player("1998-01-01"));
        game.career_token = 2;
        state.set_game(game);
        let before = state.get_game(|game| game.teams.clone()).unwrap();
        let stale = Career::Token(1);
        let careers_changed = "be.error.careerChanged".to_string();

        let refusals = [
            set_formation_internal(&state, stale, "4-3-3").map(|_| ()),
            set_play_style_internal(&state, stale, "Attacking").map(|_| ()),
            set_starting_xi_internal(&state, stale, vec!["player-1".to_string()]).map(|_| ()),
            set_training_internal(&state, stale, "Physical", "High").map(|_| ()),
        ];

        for refusal in refusals {
            assert_eq!(refusal, Err(careers_changed.clone()));
        }
        let after = state.get_game(|game| game.teams.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&after).unwrap(),
            serde_json::to_value(&before).unwrap()
        );
        assert!(set_formation_internal(&state, Career::Token(2), "4-3-3").is_ok());
    }

    /// The user's club with twelve healthy seniors (`own-0` .. `own-11`) and a rival's player.
    fn state_with_twelve_players_and_a_rival() -> StateManager {
        let mut game = make_game(make_player_for_team("own-0", "team-1", "1998-01-01"));
        for index in 1..12 {
            game.players.push(make_player_for_team(
                &format!("own-{index}"),
                "team-1",
                "1998-01-01",
            ));
        }
        game.players
            .push(make_player_for_team("rival-0", "team-2", "1998-01-01"));
        let state = StateManager::new();
        state.set_game(game);
        state
    }

    fn own_ids(range: std::ops::Range<usize>) -> Vec<String> {
        range.map(|index| format!("own-{index}")).collect()
    }

    fn stored_xi(state: &StateManager) -> Vec<String> {
        state
            .get_game(|game| game.teams[0].starting_xi_ids.clone())
            .expect("stored game")
    }

    /// Given a club of twelve healthy players,
    /// When eleven of them are saved as the starting XI (the entry the screens and the MCP tool share),
    /// Then the XI is stored as given.
    #[test]
    fn set_starting_xi_internal_saves_a_valid_xi() {
        let state = state_with_twelve_players_and_a_rival();

        let result = set_starting_xi_internal(&state, Career::Active, own_ids(1..12));

        assert!(result.is_ok());
        assert_eq!(stored_xi(&state), own_ids(1..12));
    }

    /// Given a club's saved XI and an attempt (from a screen or an MCP agent) to save one that
    ///       names a rival's player, one too short, and one with a player twice,
    /// When each is saved,
    /// Then each is refused with its own translation key and the saved XI is unchanged.
    #[test]
    fn set_starting_xi_internal_refuses_a_bad_xi_and_changes_nothing() {
        let state = state_with_twelve_players_and_a_rival();
        let before = stored_xi(&state);
        let mut with_rival = own_ids(0..10);
        with_rival.push("rival-0".to_string());
        let mut with_a_repeat = own_ids(0..10);
        with_a_repeat.push("own-3".to_string());

        let refusals = [
            (with_rival, "be.error.startingXiPlayerNotEligible"),
            (own_ids(0..10), "be.error.startingXiWrongSize"),
            (with_a_repeat, "be.error.startingXiDuplicatePlayer"),
        ];

        for (ids, key) in refusals {
            let result = set_starting_xi_internal(&state, Career::Active, ids).map(|_| ());
            assert_eq!(result, Err(key.to_string()));
            assert_eq!(stored_xi(&state), before);
        }
    }

    /// Given a club of twelve whose eleven is saved, and the twelfth man free
    /// When one starter is sent to the bench, and then a player who does not start
    /// Then the twelfth man is saved in the starter's slot with everyone else in his own, and the
    ///      second is refused with its key and saves nothing.
    #[test]
    fn bench_starter_internal_saves_the_eleven_with_the_backends_pick() {
        let state = state_with_twelve_players_and_a_rival();
        set_starting_xi_internal(&state, Career::Active, own_ids(0..11)).expect("a valid eleven");
        let mut expected = own_ids(0..11);
        expected[4] = "own-11".to_string();

        let saved = bench_starter_internal(&state, Career::Active, "own-4");
        assert!(saved.is_ok());
        assert_eq!(stored_xi(&state), expected);

        let refused = bench_starter_internal(&state, Career::Active, "own-4").map(|_| ());
        assert_eq!(
            refused,
            Err("be.error.liveMatch.playerNotInStartingXi".to_string())
        );
        assert_eq!(stored_xi(&state), expected);
    }

    /// A club whose manager has hand-tuned two dials away from its style's blueprint.
    fn state_with_custom_dials() -> StateManager {
        let state = StateManager::new();
        let mut game = make_game(make_player("1998-01-01"));
        game.teams[0].play_style = PlayStyle::Balanced;
        game.teams[0].tactics_phase.width = PitchWidth::Wide;
        game.teams[0].tactics_phase.tempo = Tempo::Patient;
        state.set_game(game);
        state
    }

    fn stored_team(state: &StateManager) -> Team {
        state
            .get_game(|game| game.teams[0].clone())
            .expect("stored game")
    }

    fn counter_attacking_club() -> StateManager {
        let state = StateManager::new();
        let mut game = make_game(make_player("1998-01-01"));
        let club = &mut game.teams[0];
        club.play_style = PlayStyle::Counter;
        club.tactics_phase.width = PitchWidth::Wide;
        club.tactics_phase.tempo = Tempo::Patient;
        club.slot_positions = ofm_core::player_rating::formation_slots("4-4-2");
        club.slot_positions[6] = Position::DefensiveMidfielder;
        state.set_game(game);
        state
    }

    fn assert_tactics_unchanged(state: &StateManager, before: &Team) {
        let club = stored_team(state);
        assert_eq!(club.formation, before.formation);
        assert_eq!(club.play_style, before.play_style);
        assert_eq!(club.tactics_phase, before.tactics_phase);
        assert_eq!(club.slot_positions, before.slot_positions);
        assert_eq!(state.get_game(|game| game.revision), Some(0));
    }

    /// Given a club playing Counter, when the style is unknown, then all its tactics stay put.
    #[test]
    fn an_unknown_play_style_leaves_the_tactics_alone() {
        let state = counter_attacking_club();
        let before = stored_team(&state);
        for style in ["Pressing", "balanced", ""] {
            let result = set_play_style_internal(&state, Career::Active, style);
            assert_eq!(
                result.err().as_deref(),
                Some("be.error.customTactic.invalidPlayStyle")
            );
            assert_tactics_unchanged(&state, &before);
        }
    }

    /// Given Counter and custom dials, when a new shape comes with an unknown style,
    /// then neither choice about keeping instructions changes the tactics.
    #[test]
    fn a_preset_with_an_unknown_style_leaves_the_tactics_alone() {
        let state = counter_attacking_club();
        let before = stored_team(&state);
        for keep in [false, true] {
            let result =
                apply_tactic_preset_internal(&state, Career::Active, "3-4-3", "Pressing", keep);
            assert_eq!(
                result.err().as_deref(),
                Some("be.error.customTactic.invalidPlayStyle")
            );
            assert_tactics_unchanged(&state, &before);
        }
    }

    /// Given a manager with custom dials
    /// When they pick a tactic preset
    /// Then formation and play style change and the phase blueprint becomes that
    ///      style's blueprint
    #[test]
    fn apply_tactic_preset_resets_the_blueprint_to_the_presets_style() {
        let state = state_with_custom_dials();

        apply_tactic_preset_internal(&state, Career::Active, "3-4-3", "Defensive", false)
            .expect("preset applies");

        let team = stored_team(&state);
        assert_eq!(team.formation, "3-4-3");
        assert_eq!(team.play_style, PlayStyle::Defensive);
        assert_eq!(team.tactics_phase, blueprint_for(&PlayStyle::Defensive));
    }

    /// Given a manager whose phase dials were tuned away from their style's blueprint
    /// When the blueprint status is read
    /// Then it reports the blueprint as modified
    #[test]
    fn tuned_dials_report_the_blueprint_as_modified() {
        let state = state_with_custom_dials();

        assert_eq!(
            get_tactics_blueprint_status_internal(&state, None),
            Ok(TacticsBlueprintStatus { modified: true })
        );
    }

    /// Given a manager whose dials are exactly their style's blueprint
    /// When the blueprint status is read
    /// Then it reports the blueprint as unmodified
    #[test]
    fn a_style_blueprint_left_alone_is_not_modified() {
        let state = state_with_custom_dials();
        apply_tactic_preset_internal(&state, Career::Active, "4-4-2", "Defensive", false)
            .expect("preset applies");

        assert_eq!(
            get_tactics_blueprint_status_internal(&state, None),
            Ok(TacticsBlueprintStatus { modified: false })
        );
    }

    /// Given dials that equal the blueprint of the previous style
    /// When only the play style changes
    /// Then the blueprint reads as modified, because it no longer matches the new style
    #[test]
    fn changing_the_style_alone_leaves_the_old_blueprint_modified() {
        let state = state_with_custom_dials();
        apply_tactic_preset_internal(&state, Career::Active, "4-4-2", "Balanced", false)
            .expect("preset applies");
        set_play_style_internal(&state, Career::Active, "Attacking").expect("style applies");

        assert_eq!(
            get_tactics_blueprint_status_internal(&state, None),
            Ok(TacticsBlueprintStatus { modified: true })
        );
    }

    /// Given a manager with hand-tuned dials
    /// When they apply a preset keeping their instructions
    /// Then the preset's formation and play style are set in one write and the tuned dials stay.
    #[test]
    fn a_preset_applied_keeping_instructions_takes_only_the_formation_and_style() {
        let state = state_with_custom_dials();

        apply_tactic_preset_internal(&state, Career::Active, "3-4-3", "Defensive", true)
            .expect("preset applies");

        let team = stored_team(&state);
        assert_eq!(team.formation, "3-4-3");
        assert_eq!(team.play_style, PlayStyle::Defensive);
        assert_eq!(team.tactics_phase.width, PitchWidth::Wide);
        assert_eq!(team.tactics_phase.tempo, Tempo::Patient);
    }

    /// Given a manager with hand-tuned dials
    /// When a preset whose formation the game cannot lay out is applied keeping their instructions
    /// Then it is refused and neither the formation nor the play style changed: it is one write.
    #[test]
    fn a_refused_preset_kept_instructions_changes_neither_formation_nor_style() {
        let state = state_with_custom_dials();
        let before = stored_team(&state);

        assert_eq!(
            apply_tactic_preset_internal(&state, Career::Active, "9-9-9", "Defensive", true).err(),
            Some(ofm_core::custom_tactics::INVALID_FORMATION_ERROR.to_string())
        );

        let team = stored_team(&state);
        assert_eq!(team.formation, before.formation);
        assert_eq!(team.play_style, before.play_style);
        assert_eq!(team.tactics_phase, before.tactics_phase);
    }

    /// Given dials that are exactly the Defensive blueprint
    /// When the blueprint status is asked about the Defensive style, and about the Attacking one
    /// Then Defensive reports nothing would be replaced, and Attacking that the dials would be.
    #[test]
    fn the_blueprint_status_can_be_asked_about_the_style_a_preset_would_apply() {
        let state = state_with_custom_dials();
        apply_tactic_preset_internal(&state, Career::Active, "4-4-2", "Defensive", false)
            .expect("preset applies");

        assert_eq!(
            get_tactics_blueprint_status_internal(&state, Some("Defensive")),
            Ok(TacticsBlueprintStatus { modified: false })
        );
        assert_eq!(
            get_tactics_blueprint_status_internal(&state, Some("Attacking")),
            Ok(TacticsBlueprintStatus { modified: true })
        );
    }

    /// Given a style name the game does not have
    /// When the blueprint status is asked about it
    /// Then it is refused with the invalid-play-style key.
    #[test]
    fn the_blueprint_status_refuses_a_style_the_game_does_not_have() {
        let state = state_with_custom_dials();

        assert_eq!(
            get_tactics_blueprint_status_internal(&state, Some("Sideways")),
            Err(ofm_core::custom_tactics::INVALID_PLAY_STYLE_ERROR.to_string())
        );
    }

    /// Given no active game session
    /// When the blueprint status is read
    /// Then it fails with the no-session key
    #[test]
    fn the_blueprint_status_needs_a_session() {
        assert_eq!(
            get_tactics_blueprint_status_internal(&StateManager::new(), None),
            Err("be.error.noActiveGameSession".to_string())
        );
    }

    /// Given a manager with custom dials
    /// When they change the play style alone
    /// Then the custom dials are kept
    #[test]
    fn changing_the_play_style_alone_keeps_the_custom_dials() {
        let state = state_with_custom_dials();

        set_play_style_internal(&state, Career::Active, "Defensive").expect("style applies");

        let team = stored_team(&state);
        assert_eq!(team.play_style, PlayStyle::Defensive);
        assert_eq!(team.tactics_phase.width, PitchWidth::Wide);
        assert_eq!(team.tactics_phase.tempo, Tempo::Patient);
    }

    /// Given a manager whose club already plays the preset's style with custom dials
    /// When they pick that same preset again
    /// Then the dials return to the preset's blueprint
    #[test]
    fn re_picking_the_active_preset_restores_its_blueprint() {
        let state = state_with_custom_dials();

        apply_tactic_preset_internal(&state, Career::Active, "4-4-2", "Balanced", false)
            .expect("preset applies");

        assert_eq!(
            stored_team(&state).tactics_phase,
            blueprint_for(&PlayStyle::Balanced)
        );
    }

    /// Given a manager holding a club that does not exist
    /// When a preset is applied
    /// Then it reports the missing club and changes nothing
    #[test]
    fn apply_tactic_preset_reports_a_team_id_that_matches_no_club() {
        let state = StateManager::new();
        state.set_game(make_game_with_dangling_team_id(make_player("1998-01-01")));

        let result =
            apply_tactic_preset_internal(&state, Career::Active, "3-4-3", "Attacking", false);

        assert_eq!(result.err(), Some("be.error.teamNotFound".into()));
        let team = stored_team(&state);
        assert_ne!(team.formation, "3-4-3");
        assert_eq!(team.tactics_phase, blueprint_for(&PlayStyle::Balanced));
    }

    /// Given an unemployed manager
    /// When a preset is applied
    /// Then it reports that no team is assigned
    #[test]
    fn apply_tactic_preset_reports_an_unemployed_manager() {
        let state = StateManager::new();
        let mut game = make_game(make_player("1998-01-01"));
        game.manager.team_id = None;
        state.set_game(game);

        assert_eq!(
            apply_tactic_preset_internal(&state, Career::Active, "3-4-3", "Attacking", false).err(),
            Some("be.error.noTeamAssigned".into())
        );
    }

    /// Given a managed club
    /// When a formation the game cannot lay out is set
    /// Then it is refused and the club keeps the one it had.
    #[test]
    fn set_formation_internal_refuses_a_formation_that_does_not_parse() {
        let state = state_with_custom_dials();
        let before = stored_team(&state).formation;
        let revision = state.get_game(|game| game.revision);

        let result = set_formation_internal(&state, Career::Active, "10-0-0");
        assert_eq!(state.get_game(|game| game.revision), revision);

        assert_eq!(
            result.err(),
            Some("be.error.customTactic.invalidFormation".to_string())
        );
        assert_eq!(stored_team(&state).formation, before);
    }

    /// Given custom tactics, when the preset has a malformed shape, then no write begins.
    #[test]
    fn an_unknown_preset_formation_leaves_the_revision_alone() {
        let state = counter_attacking_club();
        let before = stored_team(&state);
        let result =
            apply_tactic_preset_internal(&state, Career::Active, "4-x-4-2", "Balanced", false);
        assert_eq!(
            result.err().as_deref(),
            Some("be.error.customTactic.invalidFormation")
        );
        assert_tactics_unchanged(&state, &before);
    }

    #[test]
    fn set_formation_internal_reports_an_unemployed_manager() {
        let state = StateManager::new();
        let mut game = make_game(make_player("1998-01-01"));
        game.manager.team_id = None;
        state.set_game(game);

        assert_eq!(
            set_formation_internal(&state, Career::Active, "4-3-3").err(),
            Some("be.error.noTeamAssigned".into())
        );
    }

    /// Given a senior player, when the requested squad role is unknown, then no write begins.
    #[test]
    fn an_unknown_squad_role_keeps_the_player_and_the_revision_in_place() {
        let state = StateManager::new();
        state.set_game(make_game(make_player("2008-01-01")));
        let result = set_player_squad_role_internal(&state, Career::Active, "player-1", "Junior");
        assert_eq!(result.err().as_deref(), Some("be.error.invalidSquadRole"));
        assert_eq!(
            state.get_game(|g| (g.revision, g.players[0].squad_role)),
            Some((0, SquadRole::Senior))
        );
    }

    #[test]
    fn set_player_squad_role_internal_reports_a_team_id_that_matches_no_club() {
        let state = StateManager::new();
        state.set_game(make_game_with_dangling_team_id(make_player("2008-01-01")));

        let result = set_player_squad_role_internal(&state, Career::Active, "player-1", "Youth");

        assert_eq!(result.err(), Some("be.error.teamNotFound".into()));

        // The XI edit is the fallible step and runs first, so the squad-role
        // write must not have happened either.
        let stored = state.get_game(|game| game.clone()).expect("stored game");
        assert_ne!(stored.players[0].squad_role, SquadRole::Youth);
    }

    #[test]
    fn set_player_squad_role_internal_updates_state_and_removes_from_xi() {
        let state = StateManager::new();
        state.set_game(make_game(make_player("2008-01-01")));

        let response = set_player_squad_role_internal(&state, Career::Active, "player-1", "Youth")
            .expect("response");

        assert_eq!(response.players[0].squad_role, SquadRole::Youth);
        assert!(response.teams[0].starting_xi_ids.is_empty());

        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        assert_eq!(stored_game.players[0].squad_role, SquadRole::Youth);
        assert!(stored_game.teams[0].starting_xi_ids.is_empty());
    }

    #[test]
    fn reconcile_player_roles_clears_function_invalid_for_current_slot() {
        use domain::team::PlayerRole;

        let mut game = make_game(make_player("1998-01-01"));
        {
            let team = &mut game.teams[0];
            team.formation = "4-4-2".to_string();
            // Slot 0 in 4-4-2 is the Goalkeeper; a striker function is invalid there.
            team.starting_xi_ids = vec!["player-1".to_string()];
            team.player_roles
                .insert("player-1".to_string(), PlayerRole::Poacher);
        }

        super::reconcile_player_roles(&mut game, "team-1");

        assert!(!game.teams[0].player_roles.contains_key("player-1"));
    }

    #[test]
    fn reconcile_player_roles_keeps_function_valid_for_current_slot() {
        use domain::team::PlayerRole;

        let mut game = make_game(make_player("1998-01-01"));
        {
            let team = &mut game.teams[0];
            team.formation = "4-4-2".to_string();
            // Standard is valid for every position and must be preserved.
            team.starting_xi_ids = vec!["player-1".to_string()];
            team.player_roles
                .insert("player-1".to_string(), PlayerRole::Standard);
        }

        super::reconcile_player_roles(&mut game, "team-1");

        assert_eq!(
            game.teams[0].player_roles.get("player-1"),
            Some(&PlayerRole::Standard)
        );
    }

    /// Given a starter in a slot moved from central to defensive midfield, with an anchor man role
    /// When the slot is moved back to central midfield
    /// Then the role goes (an anchor man is not a central midfielder's role), as it does for any
    ///      change of what a slot is.
    #[test]
    fn moving_a_slot_back_drops_a_role_the_slot_no_longer_admits() {
        use domain::team::PlayerRole;

        let mut game = make_game(make_player("1998-01-01"));
        {
            let team = &mut game.teams[0];
            team.formation = "4-4-2".to_string();
            team.starting_xi_ids = (0..6)
                .map(|index| format!("filler-{index}"))
                .chain(std::iter::once("player-1".to_string()))
                .collect();
        }
        super::apply_slot_position(
            &mut game,
            6,
            "DefensiveMidfielder",
            &super::RoleJudged::AtTheSavedSlot,
        )
        .expect("the move is valid");
        game.teams[0]
            .player_roles
            .insert("player-1".to_string(), PlayerRole::AnchorMan);

        super::apply_slot_position(
            &mut game,
            6,
            "CentralMidfielder",
            &super::RoleJudged::AtTheSavedSlot,
        )
        .expect("the move is valid");

        assert!(!game.teams[0].player_roles.contains_key("player-1"));
    }

    /// Given a starter with a role the new position still admits
    /// When his slot is moved within the line
    /// Then the role stays.
    #[test]
    fn moving_a_slot_keeps_a_role_the_new_position_admits() {
        use domain::team::PlayerRole;

        let mut game = make_game(make_player("1998-01-01"));
        {
            let team = &mut game.teams[0];
            team.formation = "4-4-2".to_string();
            team.starting_xi_ids = (0..6)
                .map(|index| format!("filler-{index}"))
                .chain(std::iter::once("player-1".to_string()))
                .collect();
            team.player_roles
                .insert("player-1".to_string(), PlayerRole::Standard);
        }

        super::apply_slot_position(
            &mut game,
            6,
            "DefensiveMidfielder",
            &super::RoleJudged::AtTheSavedSlot,
        )
        .expect("the move is valid");

        assert_eq!(
            game.teams[0].player_roles.get("player-1"),
            Some(&PlayerRole::Standard)
        );
        assert_eq!(
            ofm_core::player_rating::team_slots(&game.teams[0])[6],
            Position::DefensiveMidfielder
        );
    }

    /// Given a 4-4-2 team
    /// When a slot is asked to take another line's position, a slot the shape lacks, and a word
    ///      that is no position
    /// Then each is refused with its own translation key and nothing is moved.
    #[test]
    fn a_slot_move_that_cannot_be_made_is_refused_with_its_key() {
        let mut game = make_game(make_player("1998-01-01"));
        game.teams[0].formation = "4-4-2".to_string();

        let other_line =
            super::apply_slot_position(&mut game, 6, "Striker", &super::RoleJudged::AtTheSavedSlot);
        let beyond = super::apply_slot_position(
            &mut game,
            11,
            "CentralMidfielder",
            &super::RoleJudged::AtTheSavedSlot,
        );
        let unknown = super::apply_slot_position(
            &mut game,
            6,
            "Sweeper-Libero",
            &super::RoleJudged::AtTheSavedSlot,
        );

        assert_eq!(
            other_line,
            Err("be.error.slotPositionOtherLine".to_string())
        );
        assert_eq!(beyond, Err("be.error.slotOutOfRange".to_string()));
        assert_eq!(unknown, Err("be.error.slotPositionUnknown".to_string()));
        assert!(game.teams[0].slot_positions.is_empty());
    }

    /// Given a 4-4-2 team
    /// When a slot is asked to take its line's legacy bucket ("Defender", "Midfielder", "Forward")
    /// Then each is refused as not a position (the screen offers granular ones only) and nothing is
    ///      moved.
    #[test]
    fn a_slot_move_to_a_legacy_bucket_is_refused_as_not_a_position() {
        let mut game = make_game(make_player("1998-01-01"));
        game.teams[0].formation = "4-4-2".to_string();

        for (slot, bucket) in [(1, "Defender"), (6, "Midfielder"), (9, "Forward")] {
            let refused = super::apply_slot_position(
                &mut game,
                slot,
                bucket,
                &super::RoleJudged::AtTheSavedSlot,
            );

            assert_eq!(
                refused,
                Err("be.error.slotPositionUnknown".to_string()),
                "{bucket}"
            );
        }
        assert!(game.teams[0].slot_positions.is_empty());
    }

    /// Given a defensive-midfield role (an anchor man) assigned to the starter of a slot the manager
    ///       moved from central to defensive midfield
    /// When the roles are reconciled with the same eleven (as a save of an unchanged XI does)
    /// Then the role stays: it is valid for the slot he plays, as the club has set it.
    #[test]
    fn reconcile_player_roles_keeps_a_role_valid_for_a_slot_the_manager_moved() {
        use domain::team::PlayerRole;

        let mut game = make_game(make_player("1998-01-01"));
        {
            let team = &mut game.teams[0];
            team.formation = "4-4-2".to_string();
            let mut slots = ofm_core::player_rating::formation_slots("4-4-2");
            slots[6] = Position::DefensiveMidfielder;
            team.slot_positions = slots;
            // player-1 starts in the slot the manager moved (index 6).
            team.starting_xi_ids = (0..6)
                .map(|index| format!("filler-{index}"))
                .chain(std::iter::once("player-1".to_string()))
                .collect();
            team.player_roles
                .insert("player-1".to_string(), PlayerRole::AnchorMan);
        }

        super::reconcile_player_roles(&mut game, "team-1");

        assert_eq!(
            game.teams[0].player_roles.get("player-1"),
            Some(&PlayerRole::AnchorMan)
        );
    }

    /// Given a club with a slot moved to defensive midfield in 4-4-2
    /// When the manager changes the formation (to 4-3-3), and then to 4-3-3 again
    /// Then the moved slot is gone at the change (every formation has eleven slots, so a stale list
    ///      would otherwise be read as the new formation's own), and a repeat of the same formation
    ///      changes nothing.
    #[test]
    fn changing_the_formation_clears_the_slots_the_manager_moved() {
        let mut game = make_game(make_player("1998-01-01"));
        let mut slots = ofm_core::player_rating::formation_slots("4-4-2");
        slots[6] = Position::DefensiveMidfielder;
        game.teams[0].formation = "4-4-2".to_string();
        game.teams[0].slot_positions = slots.clone();

        super::apply_formation(&mut game, "4-4-2").expect("the formation is valid");
        assert_eq!(
            game.teams[0].slot_positions, slots,
            "the same shape keeps them"
        );
        super::apply_formation(&mut game, "4-3-3").expect("the formation is valid");

        assert!(game.teams[0].slot_positions.is_empty());
        assert_eq!(
            ofm_core::player_rating::team_slots(&game.teams[0]),
            ofm_core::player_rating::formation_slots("4-3-3")
        );
    }

    #[test]
    fn reconcile_player_roles_clears_invalid_role_for_benched_player() {
        use domain::team::PlayerRole;

        let mut game = make_game(make_player("1998-01-01"));
        {
            let team = &mut game.teams[0];
            team.formation = "4-4-2".to_string();
            // player-1 (a natural Forward) is benched; a centre-back function is
            // invalid for their natural position and must be cleared.
            team.starting_xi_ids = vec![];
            team.player_roles
                .insert("player-1".to_string(), PlayerRole::Stopper);
        }

        super::reconcile_player_roles(&mut game, "team-1");

        assert!(!game.teams[0].player_roles.contains_key("player-1"));
    }

    #[test]
    fn reconcile_player_roles_keeps_valid_role_for_benched_player() {
        use domain::team::PlayerRole;

        let mut game = make_game(make_player("1998-01-01"));
        {
            let team = &mut game.teams[0];
            team.formation = "4-4-2".to_string();
            // A forward function is valid for a benched forward and is preserved.
            team.starting_xi_ids = vec![];
            team.player_roles
                .insert("player-1".to_string(), PlayerRole::Poacher);
        }

        super::reconcile_player_roles(&mut game, "team-1");

        assert_eq!(
            game.teams[0].player_roles.get("player-1"),
            Some(&PlayerRole::Poacher)
        );
    }

    #[test]
    fn set_formation_internal_does_not_mutate_player_position() {
        let state = StateManager::new();
        // player-1 is a Forward and the only outfield player on the team.
        state.set_game(make_game(make_player("1998-01-01")));

        set_formation_internal(&state, Career::Active, "4-4-2").expect("formation set");

        let stored = state.get_game(|game| game.clone()).expect("stored game");
        // Previously set_formation stat-ranked this player into the Defender
        // bucket; their stored position must now be left untouched.
        assert_eq!(stored.players[0].position, Position::Forward);
        assert_eq!(stored.teams[0].formation, "4-4-2");
    }

    #[test]
    fn set_player_role_internal_validates_against_deployed_slot() {
        use domain::team::PlayerRole;

        let mut game = make_game(make_player("1998-01-01"));
        {
            // Deploy the (natural Forward) player at the right-back slot of 4-4-2
            // (slot index 4). The validator must judge the role by that slot.
            let team = &mut game.teams[0];
            team.formation = "4-4-2".to_string();
            team.starting_xi_ids = vec![
                "x0".to_string(),
                "x1".to_string(),
                "x2".to_string(),
                "x3".to_string(),
                "player-1".to_string(),
            ];
        }
        let state = StateManager::new();
        state.set_game(game);

        // A full-back role is valid at the RB slot even though the player's
        // natural position is Forward (the issue #257 repro).
        let result = set_player_role_internal(
            &state,
            Career::Active,
            "player-1".to_string(),
            Some("DefensiveFB".to_string()),
        )
        .expect("DefensiveFB is valid at the RB slot");
        assert_eq!(
            result.teams[0].player_roles.get("player-1"),
            Some(&PlayerRole::DefensiveFB)
        );

        // A midfield role is not valid at the RB slot.
        let error = set_player_role_internal(
            &state,
            Career::Active,
            "player-1".to_string(),
            Some("BoxToBox".to_string()),
        )
        .expect_err("BoxToBox is not valid at the RB slot");
        assert_eq!(error, "be.error.roleNotValidForPosition");
    }

    /// Pins the backend validator to the canonical position->roles table. This
    /// MUST stay in lock-step with the front-end mirror in
    /// src/lib/playerRoles.ts (guarded there by playerRoles.test.ts). If you
    /// change one side, change the other.
    #[test]
    fn role_valid_for_position_matches_canonical_table() {
        use domain::player::Position as P;
        use domain::team::PlayerRole as R;

        let all_roles = [
            R::Standard,
            R::BallPlayingKeeper,
            R::SweeperKeeper,
            R::Stopper,
            R::CoverCB,
            R::BallPlayingCB,
            R::AttackingFB,
            R::DefensiveFB,
            R::InvertedFB,
            R::WingBack,
            R::AnchorMan,
            R::BallWinner,
            R::DeepLyingPlaymaker,
            R::BoxToBox,
            R::Carrilero,
            R::Mezzala,
            R::AdvancedPlaymaker,
            R::ShadowStriker,
            R::WideForward,
            R::InsideForward,
            R::InvertedWinger,
            R::Poacher,
            R::TargetMan,
            R::DeepLyingForward,
            R::False9,
            R::PressingForward,
            R::CompleteForward,
        ];

        // One representative per granular branch (FB and wide-mid positions share
        // a branch in role_valid_for_position).
        let canonical: &[(P, &[R])] = &[
            (
                P::Goalkeeper,
                &[R::Standard, R::BallPlayingKeeper, R::SweeperKeeper],
            ),
            (
                P::CenterBack,
                &[R::Standard, R::Stopper, R::CoverCB, R::BallPlayingCB],
            ),
            (
                P::RightBack,
                &[
                    R::Standard,
                    R::AttackingFB,
                    R::DefensiveFB,
                    R::InvertedFB,
                    R::WingBack,
                ],
            ),
            (
                P::DefensiveMidfielder,
                &[
                    R::Standard,
                    R::AnchorMan,
                    R::BallWinner,
                    R::DeepLyingPlaymaker,
                ],
            ),
            (
                P::CentralMidfielder,
                &[R::Standard, R::BoxToBox, R::Carrilero, R::Mezzala],
            ),
            (
                P::AttackingMidfielder,
                &[R::Standard, R::AdvancedPlaymaker, R::ShadowStriker],
            ),
            (
                P::RightMidfielder,
                &[
                    R::Standard,
                    R::WideForward,
                    R::InsideForward,
                    R::InvertedWinger,
                ],
            ),
            (
                P::Striker,
                &[
                    R::Standard,
                    R::Poacher,
                    R::TargetMan,
                    R::DeepLyingForward,
                    R::False9,
                    R::PressingForward,
                    R::CompleteForward,
                ],
            ),
            // Legacy coarse buckets (deny-list branches): the union of the
            // group's detailed roles.
            (
                P::Defender,
                &[
                    R::Standard,
                    R::Stopper,
                    R::CoverCB,
                    R::BallPlayingCB,
                    R::AttackingFB,
                    R::DefensiveFB,
                    R::InvertedFB,
                    R::WingBack,
                ],
            ),
            (
                P::Midfielder,
                &[
                    R::Standard,
                    R::AnchorMan,
                    R::BallWinner,
                    R::DeepLyingPlaymaker,
                    R::BoxToBox,
                    R::Carrilero,
                    R::Mezzala,
                    R::AdvancedPlaymaker,
                    R::ShadowStriker,
                    R::WideForward,
                    R::InsideForward,
                    R::InvertedWinger,
                ],
            ),
            (
                P::Forward,
                &[
                    R::Standard,
                    R::WideForward,
                    R::InsideForward,
                    R::InvertedWinger,
                    R::Poacher,
                    R::TargetMan,
                    R::DeepLyingForward,
                    R::False9,
                    R::PressingForward,
                    R::CompleteForward,
                ],
            ),
        ];

        for (pos, expected) in canonical {
            for role in &all_roles {
                let want = expected.contains(role);
                assert_eq!(
                    super::role_valid_for_position(role, pos),
                    want,
                    "role {:?} at {:?}: expected valid={}",
                    role,
                    pos,
                    want
                );
            }
        }
    }

    #[test]
    fn set_player_squad_role_internal_rejects_overage_youth_assignment() {
        let state = StateManager::new();
        state.set_game(make_game(make_player("1998-01-01")));

        let error = set_player_squad_role_internal(&state, Career::Active, "player-1", "Youth")
            .expect_err("error");

        assert_eq!(error, "be.error.youthAcademyOverage");
    }

    #[test]
    fn set_player_training_focus_internal_rejects_players_from_other_teams() {
        let state = StateManager::new();
        let clock = GameClock::new(Day::from_ymd(2026, 8, 1).unwrap().noon());
        let mut manager = Manager::new(
            "manager-1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team-1".to_string());

        let other_player = make_player_for_team("player-2", "team-2", "2004-01-01");
        let game = Game::new(
            clock,
            manager,
            vec![make_user_team(), make_team("team-2", "Rivals FC", "RIV")],
            vec![make_player("2008-01-01"), other_player],
            vec![],
            vec![],
        );
        state.set_game(game);

        let error = set_player_training_focus_internal(
            &state,
            Career::Active,
            "player-2",
            Some(&serde_json::json!("Technical")),
        )
        .expect_err("cross-team player should be rejected");

        assert_eq!(error, "be.error.playerNotFound");

        let stored_game = state.get_game(|game| game.clone()).expect("stored game");
        let other_player = stored_game
            .players
            .iter()
            .find(|player| player.id == "player-2")
            .expect("other player");
        assert_eq!(other_player.training_focus, None);

        let user_player = stored_game
            .players
            .iter()
            .find(|player| player.id == "player-1")
            .expect("user player");
        assert_ne!(user_player.training_focus, Some(TrainingFocus::Technical));
    }

    fn club_in_training() -> StateManager {
        let state = StateManager::new();
        let mut game = make_game(make_player("1998-01-01"));
        let club = &mut game.teams[0];
        club.training_focus = TrainingFocus::Tactical;
        club.training_intensity = domain::team::TrainingIntensity::High;
        club.training_schedule = domain::team::TrainingSchedule::Light;
        state.set_game(game);
        state
    }

    /// Given Tactical at High, when the focus is unknown, then even a valid new intensity stays out.
    #[test]
    fn an_unknown_club_focus_leaves_both_settings_alone() {
        let state = club_in_training();
        let before = stored_team(&state);
        for focus in ["Physycal", "physical", ""] {
            let result = super::set_training_internal(&state, Career::Active, focus, "Low");
            assert_eq!(
                result.err().as_deref(),
                Some("be.error.unknownTrainingFocus")
            );
            let club = stored_team(&state);
            assert_eq!(club.training_focus, before.training_focus);
            assert_eq!(club.training_intensity, before.training_intensity);
        }
    }

    /// Given Tactical at High, when the intensity is unknown, then the club keeps both settings.
    #[test]
    fn an_unknown_intensity_leaves_both_settings_alone() {
        let state = club_in_training();
        let before = stored_team(&state);
        for intensity in ["Hihg", "low", ""] {
            let result =
                super::set_training_internal(&state, Career::Active, "Recovery", intensity);
            assert_eq!(
                result.err().as_deref(),
                Some("be.error.unknownTrainingIntensity")
            );
            let club = stored_team(&state);
            assert_eq!(club.training_focus, before.training_focus);
            assert_eq!(club.training_intensity, before.training_intensity);
        }
    }

    /// Given a Light week, when the schedule is unknown, then the club keeps its Light week.
    #[test]
    fn an_unknown_schedule_leaves_the_training_week_alone() {
        let state = club_in_training();
        for schedule in ["Intensive", "balanced", ""] {
            let result = super::set_training_schedule_internal(&state, Career::Active, schedule);
            assert_eq!(
                result.err().as_deref(),
                Some("be.error.unknownTrainingSchedule")
            );
            assert_eq!(
                stored_team(&state).training_schedule,
                domain::team::TrainingSchedule::Light
            );
        }
    }

    /// Given a Light week, when the manager picks the usual defaults, then all three apply.
    #[test]
    fn the_default_training_values_are_valid_choices() {
        let state = club_in_training();
        super::set_training_internal(&state, Career::Active, "Physical", "Medium").unwrap();
        super::set_training_schedule_internal(&state, Career::Active, "Balanced").unwrap();
        let club = stored_team(&state);
        assert_eq!(club.training_focus, TrainingFocus::Physical);
        assert_eq!(
            club.training_intensity,
            domain::team::TrainingIntensity::Medium
        );
        assert_eq!(
            club.training_schedule,
            domain::team::TrainingSchedule::Balanced
        );
    }

    fn training_groups(count: usize) -> Vec<TrainingGroup> {
        (0..count)
            .map(|index| TrainingGroup {
                id: format!("group-{index}"),
                name: format!("Group {index}"),
                focus: TrainingFocus::Physical,
                player_ids: vec![],
            })
            .collect()
    }

    /// Asks for `wanted` groups at a club that has `saved`, and returns the answer's refusal, if
    /// any, with the number of groups the club has afterwards.
    fn ask_for_groups(saved: usize, wanted: usize) -> (Option<String>, usize) {
        let state = StateManager::new();
        let mut game = make_game(make_player("1998-01-01"));
        game.teams[0].training_groups = training_groups(saved);
        state.set_game(game);
        let answer =
            super::set_training_groups_internal(&state, Career::Active, training_groups(wanted));
        (answer.err(), stored_team(&state).training_groups.len())
    }

    /// Given a club without training groups, when it asks for five, then it has five.
    #[test]
    fn a_club_may_have_five_training_groups() {
        assert_eq!(ask_for_groups(0, 5), (None, 5));
    }

    /// Given a club with five training groups, when it asks for six, then it is refused and keeps
    /// its five.
    #[test]
    fn a_sixth_training_group_is_refused() {
        let refusal = "be.error.tooManyTrainingGroups?max=5".to_string();
        assert_eq!(ask_for_groups(5, 6), (Some(refusal), 5));
    }

    /// Given a save with seven training groups, when one of them is renamed, then the seven are
    /// saved with the new name.
    #[test]
    fn a_save_with_too_many_training_groups_can_still_rename_one() {
        let state = StateManager::new();
        let mut game = make_game(make_player("1998-01-01"));
        game.teams[0].training_groups = training_groups(7);
        state.set_game(game);
        let mut renamed = training_groups(7);
        renamed[6].name = "Keepers".to_string();

        super::set_training_groups_internal(&state, Career::Active, renamed.clone()).unwrap();

        assert_eq!(stored_team(&state).training_groups, renamed);
    }

    /// Given a save with seven training groups, when one is removed, then the six left are saved.
    #[test]
    fn a_save_with_too_many_training_groups_can_drop_one() {
        assert_eq!(ask_for_groups(7, 6), (None, 6));
    }

    /// Given a save with seven training groups, when an eighth is asked for, then it is refused
    /// and the seven stay.
    #[test]
    fn a_save_with_too_many_training_groups_gets_no_more() {
        let (refusal, kept) = ask_for_groups(7, 8);
        assert!(refusal.is_some());
        assert_eq!(kept, 7);
    }

    fn user_player_focus(state: &StateManager) -> Option<TrainingFocus> {
        state
            .get_game(|game| game.players[0].training_focus.clone())
            .expect("a game")
    }

    /// Given an individual focus, when the request contains a non-text value, then the focus survives.
    #[test]
    fn malformed_focus_values_cannot_clear_a_players_training() {
        let state = StateManager::new();
        let mut game = make_game(make_player("2008-01-01"));
        game.players[0].training_focus = Some(TrainingFocus::Tactical);
        state.set_game(game);
        for value in [
            serde_json::json!(false),
            serde_json::json!(42),
            serde_json::json!(["Physical"]),
            serde_json::json!({"Physical": null}),
        ] {
            let result = set_player_training_focus_internal(
                &state,
                Career::Active,
                "player-1",
                Some(&value),
            );
            assert_eq!(
                result.err().as_deref(),
                Some("be.error.unknownTrainingFocus")
            );
            assert_eq!(state.get_game(|g| g.revision), Some(0));
            assert_eq!(user_player_focus(&state), Some(TrainingFocus::Tactical));
        }
    }

    /// Given a player with a training focus of his own,
    /// When a focus nobody defined is sent for him,
    /// Then it is refused and he keeps the focus he had.
    #[test]
    fn an_unknown_training_focus_is_refused_and_clears_nothing() {
        let state = StateManager::new();
        let mut game = make_game(make_player("2008-01-01"));
        game.players[0].training_focus = Some(TrainingFocus::Technical);
        state.set_game(game);

        for unknown in ["Physycal", "physical", ""] {
            let refused = set_player_training_focus_internal(
                &state,
                Career::Active,
                "player-1",
                Some(&serde_json::json!(unknown)),
            );
            assert_eq!(
                refused.err().as_deref(),
                Some("be.error.unknownTrainingFocus"),
                "{unknown:?}"
            );
            assert_eq!(state.get_game(|g| g.revision), Some(0));
            assert_eq!(user_player_focus(&state), Some(TrainingFocus::Technical));
        }
    }

    /// Given a player,
    /// When each focus is set for him and then none,
    /// Then he has each in turn, and at the end no focus of his own.
    #[test]
    fn every_training_focus_applies_and_none_clears_it() {
        let state = StateManager::new();
        state.set_game(make_game(make_player("2008-01-01")));

        for (sent, expected) in [
            (Some("Physical"), Some(TrainingFocus::Physical)),
            (Some("Technical"), Some(TrainingFocus::Technical)),
            (Some("Tactical"), Some(TrainingFocus::Tactical)),
            (Some("Defending"), Some(TrainingFocus::Defending)),
            (Some("Attacking"), Some(TrainingFocus::Attacking)),
            (Some("Recovery"), Some(TrainingFocus::Recovery)),
            (None, None),
        ] {
            set_player_training_focus_internal(
                &state,
                Career::Active,
                "player-1",
                sent.map(serde_json::Value::from).as_ref(),
            )
            .expect("a known focus");
            assert_eq!(user_player_focus(&state), expected, "{sent:?}");
        }
    }

    type DialSetter = fn(&mut TacticsPhasePatch, String);

    /// Every dial, with a setter for its place in the patch and the values it knows.
    const DIALS: [(&str, DialSetter, &[&str]); 9] = [
        (
            "build_up_style",
            |patch, value| patch.build_up_style = Some(value),
            &["Short", "Mixed", "Long"],
        ),
        (
            "width",
            |patch, value| patch.width = Some(value),
            &["Narrow", "Normal", "Wide"],
        ),
        (
            "tempo",
            |patch, value| patch.tempo = Some(value),
            &["Patient", "Direct"],
        ),
        (
            "defensive_line",
            |patch, value| patch.defensive_line = Some(value),
            &["VeryLow", "Low", "Medium", "High"],
        ),
        (
            "pressing_intensity",
            |patch, value| patch.pressing_intensity = Some(value),
            &["Passive", "Medium", "Aggressive"],
        ),
        (
            "defensive_shape",
            |patch, value| patch.defensive_shape = Some(value),
            &["Stretched", "Normal", "Compact"],
        ),
        (
            "marking_style",
            |patch, value| patch.marking_style = Some(value),
            &["Zonal", "Mixed", "ManToMan"],
        ),
        (
            "counter_press_duration",
            |patch, value| patch.counter_press_duration = Some(value),
            &["None", "Short", "Long"],
        ),
        (
            "break_speed",
            |patch, value| patch.break_speed = Some(value),
            &["Slow", "Medium", "Fast"],
        ),
    ];

    /// The user's saved dials by name, as the screens read them.
    fn saved_dials(state: &StateManager) -> serde_json::Value {
        state
            .get_game(|game| serde_json::to_value(&game.teams[0].tactics_phase).expect("dials"))
            .expect("a game")
    }

    /// Given a club whose dials are all away from their defaults,
    /// When a patch sends one dial a value it does not know beside a good value for another,
    /// Then the patch is refused and no dial moves, whichever dial it was.
    #[test]
    fn an_unknown_dial_value_is_refused_and_moves_no_dial() {
        let state = StateManager::new();
        state.set_game(make_game(make_player("2008-01-01")));
        let mut away_from_default = TacticsPhasePatch::default();
        for (dial, set, known) in DIALS {
            let default = saved_dials(&state)[dial].clone();
            let other = known.iter().find(|value| default != **value);
            set(
                &mut away_from_default,
                other.expect("two values").to_string(),
            );
        }
        set_tactics_phase_internal(&state, Career::Active, away_from_default).expect("known");
        let before = saved_dials(&state);

        for (index, (dial, set_unknown, _)) in DIALS.into_iter().enumerate() {
            let (neighbour, set_known, known) = DIALS[(index + 1) % DIALS.len()];
            let new_value = known.iter().find(|value| before[neighbour] != **value);
            let mut patch = TacticsPhasePatch::default();
            set_unknown(&mut patch, "Sideways".to_string());
            set_known(&mut patch, new_value.expect("two values").to_string());

            let refused = set_tactics_phase_internal(&state, Career::Active, patch);

            assert_eq!(
                refused.err().as_deref(),
                Some("be.error.unknownTacticsValue"),
                "{dial}"
            );
            assert_eq!(saved_dials(&state), before, "{dial}");
        }
    }

    /// Given a club's dials,
    /// When each value a dial knows is sent for it alone,
    /// Then that dial takes it and the dials left null stay as they were.
    #[test]
    fn every_known_dial_value_applies_and_leaves_the_other_dials() {
        let state = StateManager::new();
        state.set_game(make_game(make_player("2008-01-01")));

        for (dial, set, known) in DIALS {
            for value in known {
                let mut expected = saved_dials(&state);
                expected[dial] = serde_json::json!(value);
                let mut patch = TacticsPhasePatch::default();
                set(&mut patch, value.to_string());

                set_tactics_phase_internal(&state, Career::Active, patch).expect("known");

                assert_eq!(saved_dials(&state), expected, "{dial} = {value}");
            }
        }
    }

    /// Given the command that names every rating's tier,
    /// When it is asked for,
    /// Then it is the backend's table: a 69 is the rest, a 70 and a 76 are B, a 77 an A, an 81 an S,
    ///      and it needs no game.
    #[test]
    fn get_rating_tiers_is_the_backends_table() {
        use ofm_core::player_tier::PlayerTier;

        let tiers = get_rating_tiers();

        assert_eq!(tiers.len(), 100);
        assert_eq!(tiers[69], PlayerTier::Rest);
        assert_eq!(tiers[70], PlayerTier::B);
        assert_eq!(tiers[76], PlayerTier::B);
        assert_eq!(tiers[77], PlayerTier::A);
        assert_eq!(tiers[81], PlayerTier::S);
    }

    /// Given no career, when the screen asks for the scale, then the command returns the complete core table.
    #[test]
    fn morale_bands_need_no_active_game() {
        assert_eq!(super::get_morale_bands(), ofm_core::morale::morale_bands());
    }

    /// Given no game at all
    /// When a screen asks for the condition bands
    /// Then it gets one for every condition from 0 to 100, changing at 25, 40 and 75.
    #[test]
    fn get_condition_bands_is_the_backends_table() {
        use ofm_core::training::FitnessStatus;

        let bands = get_condition_bands();

        assert_eq!(bands.len(), 101);
        assert_eq!(bands[24].band, FitnessStatus::Critical);
        assert_eq!(bands[25].band, FitnessStatus::Exhausted);
        assert_eq!(bands[39].band, FitnessStatus::Exhausted);
        assert_eq!(bands[40].band, FitnessStatus::Tiring);
        assert_eq!(bands[74].band, FitnessStatus::Tiring);
        assert_eq!(bands[75].band, FitnessStatus::Fresh);
        assert_eq!(bands[100], ofm_core::training::condition_status(100));
    }
}
