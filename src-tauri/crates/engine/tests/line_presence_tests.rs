//! What the engine does with a slot's placement: `PlayerData::line_presence`, a player's weight
//! when a line is asked for a player, and `PlayerData::pitch_spot`, where the caller stood him. The
//! caller (ofm_core's bridge) decides both; these tests pin how the live match carries them through
//! its own changes (a substitution, a swap of two starters, a change of shape), and that the
//! presence reaches the events of a match. The pick itself is pinned beside it, in `shared.rs`.

mod common;

use common::equal_side;
use engine::live_match::{LiveMatchState, MatchCommand};
use engine::{EventType, MatchConfig, PitchSpot, PlayerData, PlayerRole, Position, Side, TeamData};
use rand::SeedableRng;
use rand::rngs::StdRng;

/// Half in midfield, half in attack.
const BETWEEN_THE_LINES: [f64; 4] = [0.0, 0.0, 0.5, 0.5];
/// Wholly in attack.
const UP_FRONT: [f64; 4] = [0.0, 0.0, 0.0, 1.0];
/// Where every placed player of these tests was stood.
const SPOT: PitchSpot = PitchSpot {
    depth: 68,
    lateral: 37,
};

fn placed(mut side: TeamData, id: &str, presence: [f64; 4]) -> TeamData {
    let player = side
        .players
        .iter_mut()
        .find(|player| player.id == id)
        .expect("the player is in the side");
    player.line_presence = Some(presence);
    player.pitch_spot = Some(SPOT);
    side
}

fn substitute(id: &str) -> PlayerData {
    let mut player = equal_side("bench").players.remove(1);
    player.id = id.to_string();
    player.name = id.to_string();
    player
}

fn starter<'a>(state: &'a LiveMatchState, side: Side, id: &str) -> &'a PlayerData {
    state
        .team(side)
        .players
        .iter()
        .find(|player| player.id == id)
        .expect("the player is in the eleven")
}

fn presence_of(state: &LiveMatchState, side: Side, id: &str) -> Option<[f64; 4]> {
    starter(state, side, id).line_presence
}

fn spot_of(state: &LiveMatchState, side: Side, id: &str) -> Option<PitchSpot> {
    starter(state, side, id).pitch_spot
}

fn slot_of(state: &LiveMatchState, side: Side, id: &str) -> usize {
    state
        .team(side)
        .players
        .iter()
        .position(|player| player.id == id)
        .expect("the player is in the eleven")
}

fn eleven_of(state: &LiveMatchState, side: Side) -> Vec<String> {
    state
        .team(side)
        .players
        .iter()
        .map(|player| player.id.clone())
        .collect()
}

fn match_between(home: TeamData, away: TeamData, home_bench: Vec<PlayerData>) -> LiveMatchState {
    LiveMatchState::new(
        home,
        away,
        MatchConfig::default(),
        home_bench,
        vec![],
        false,
    )
}

fn swap(state: &mut LiveMatchState, a: &str, b: &str) -> Result<(), String> {
    state.apply_command(MatchCommand::SwapStarters {
        side: Side::Home,
        player_a_id: a.to_string(),
        player_b_id: b.to_string(),
    })
}

/// How many dribbles at the defence `id` made over a whole match from one seed.
fn dribbles_by(home: TeamData, id: &str) -> usize {
    let mut state = match_between(home, equal_side("a"), vec![]);
    let mut rng = StdRng::seed_from_u64(2026);
    for _ in 0..400 {
        if state.is_finished() {
            break;
        }
        state.step_minute(&mut rng);
    }
    assert!(state.is_finished(), "the match is played to its end");
    state
        .snapshot()
        .events
        .iter()
        .filter(|event| {
            event.event_type == EventType::Dribble && event.player_id.as_deref() == Some(id)
        })
        .count()
}

/// Given a player written before a slot's placement existed (a caller that does not set it, or a
/// live match stored by an older build),
/// When he is read,
/// Then he is unplaced: he works in his own line alone and stands at no spot, as before the fields
/// existed.
#[test]
fn a_player_without_a_placement_is_unplaced() {
    let mut json = serde_json::to_value(equal_side("h").players.remove(5)).expect("it serialises");
    let fields = json.as_object_mut().expect("a player is an object");
    fields.remove("line_presence");
    fields.remove("pitch_spot");

    let read: PlayerData = serde_json::from_value(json).expect("it reads without the fields");

    assert_eq!(read.line_presence, None);
    assert_eq!(read.pitch_spot, None);
}

/// Given a home midfielder placed between the lines,
/// When a substitute comes on for him,
/// Then the substitute takes over that presence and that spot: they belong to the slot, as the
/// line does.
#[test]
fn a_substitute_takes_over_the_placement_of_the_slot_he_takes() {
    let home = placed(equal_side("h"), "h_5", BETWEEN_THE_LINES);
    let mut state = match_between(home, equal_side("a"), vec![substitute("h_sub")]);

    state
        .apply_command(MatchCommand::Substitute {
            side: Side::Home,
            player_off_id: "h_5".to_string(),
            player_on_id: "h_sub".to_string(),
        })
        .expect("the substitution is allowed");

    assert_eq!(
        presence_of(&state, Side::Home, "h_sub"),
        Some(BETWEEN_THE_LINES)
    );
    assert_eq!(spot_of(&state, Side::Home, "h_sub"), Some(SPOT));
}

/// Given a side whose goalkeeper has been sent off, and a midfielder placed between the lines,
/// When a substitute goalkeeper comes on for that midfielder,
/// Then the keeper goes in goal with no placement: an outfield slot's is not a keeper's.
#[test]
fn a_substitute_keeper_takes_no_placement_from_the_outfielder_he_replaces() {
    let home = placed(equal_side("h"), "h_5", BETWEEN_THE_LINES);
    let mut keeper = substitute("h_gk2");
    keeper.position = Position::Goalkeeper;
    let mut state = match_between(home, equal_side("a"), vec![keeper]);
    state.test_send_off("h_gk");

    state
        .apply_command(MatchCommand::Substitute {
            side: Side::Home,
            player_off_id: "h_5".to_string(),
            player_on_id: "h_gk2".to_string(),
        })
        .expect("a keeper may come on for an outfielder");

    assert_eq!(presence_of(&state, Side::Home, "h_gk2"), None);
    assert_eq!(spot_of(&state, Side::Home, "h_gk2"), None);
}

/// Given the same side before kick-off,
/// When the manager swaps a bench player in for the placed midfielder, and then swaps the
/// midfielder back in for him,
/// Then each takes the slot's placement as he takes the slot, and the one who left carries none
/// away with him.
#[test]
fn a_pre_match_swap_hands_the_slots_placement_to_whoever_takes_it() {
    let home = placed(equal_side("h"), "h_5", BETWEEN_THE_LINES);
    let mut state = match_between(home, equal_side("a"), vec![substitute("h_sub")]);

    state
        .apply_command(MatchCommand::PreMatchSwap {
            side: Side::Home,
            player_off_id: "h_5".to_string(),
            player_on_id: "h_sub".to_string(),
        })
        .expect("a swap before kick-off is allowed");
    assert_eq!(
        presence_of(&state, Side::Home, "h_sub"),
        Some(BETWEEN_THE_LINES)
    );
    assert_eq!(spot_of(&state, Side::Home, "h_sub"), Some(SPOT));

    state
        .apply_command(MatchCommand::PreMatchSwap {
            side: Side::Home,
            player_off_id: "h_sub".to_string(),
            player_on_id: "h_5".to_string(),
        })
        .expect("the swap back is allowed");
    assert_eq!(
        presence_of(&state, Side::Home, "h_5"),
        Some(BETWEEN_THE_LINES)
    );
    assert_eq!(spot_of(&state, Side::Home, "h_5"), Some(SPOT));
}

/// Given a placed midfielder on each side,
/// When the home side changes to 4-3-3,
/// Then every home placement is cleared, since the spots were set against the old shape, and the
/// away side's is left alone.
#[test]
fn a_change_of_shape_clears_that_sides_placements() {
    let home = placed(equal_side("h"), "h_5", BETWEEN_THE_LINES);
    let away = placed(equal_side("a"), "a_5", BETWEEN_THE_LINES);
    let mut state = match_between(home, away, vec![]);

    state
        .apply_command(MatchCommand::ChangeFormation {
            side: Side::Home,
            formation: "4-3-3".to_string(),
        })
        .expect("a change of shape is always accepted");

    assert!(
        state
            .team(Side::Home)
            .players
            .iter()
            .all(|player| player.line_presence.is_none() && player.pitch_spot.is_none())
    );
    assert_eq!(
        presence_of(&state, Side::Away, "a_5"),
        Some(BETWEEN_THE_LINES)
    );
    assert_eq!(spot_of(&state, Side::Away, "a_5"), Some(SPOT));
}

/// Given a placed home midfielder,
/// When the home side is told to play the shape it already plays,
/// Then his placement stands: a change to the same shape moves nobody.
#[test]
fn a_change_to_the_same_shape_keeps_the_placements() {
    let home = placed(equal_side("h"), "h_5", BETWEEN_THE_LINES);
    let mut state = match_between(home, equal_side("a"), vec![]);

    state
        .apply_command(MatchCommand::ChangeFormation {
            side: Side::Home,
            formation: "4-4-2".to_string(),
        })
        .expect("a change of shape is always accepted");

    assert_eq!(
        presence_of(&state, Side::Home, "h_5"),
        Some(BETWEEN_THE_LINES)
    );
    assert_eq!(spot_of(&state, Side::Home, "h_5"), Some(SPOT));
}

/// Given two sides of equal players and one seed,
/// When a home midfielder is left unplaced, and when he is placed wholly in attack,
/// Then unplaced he never dribbles at the defence over the whole match (that is the forwards'
/// work), and placed up front he does: where the manager stands him changes what he does.
#[test]
fn a_midfielder_placed_in_attack_dribbles_at_the_defence() {
    assert_eq!(equal_side("h").players[5].position, Position::Midfielder);

    let unplaced = dribbles_by(equal_side("h"), "h_5");
    let up_front = dribbles_by(placed(equal_side("h"), "h_5", UP_FRONT), "h_5");

    assert_eq!(unplaced, 0);
    assert!(up_front > 0, "placed in attack he made {up_front} dribbles");
}

/// Given an unplaced home midfielder,
/// When the caller stands him between the lines at a spot, and then unplaces him again,
/// Then he carries that presence and that spot, and then neither; and a player on the bench, who
/// stands in no slot, is reported as not found and left alone.
#[test]
fn the_caller_can_place_and_unplace_a_starter_but_not_a_bench_player() {
    let mut state = match_between(equal_side("h"), equal_side("a"), vec![substitute("h_sub")]);

    assert!(state.set_placement(Side::Home, "h_5", Some(BETWEEN_THE_LINES), Some(SPOT)));
    assert_eq!(
        presence_of(&state, Side::Home, "h_5"),
        Some(BETWEEN_THE_LINES)
    );
    assert_eq!(spot_of(&state, Side::Home, "h_5"), Some(SPOT));

    assert!(state.set_placement(Side::Home, "h_5", None, None));
    assert_eq!(presence_of(&state, Side::Home, "h_5"), None);
    assert_eq!(spot_of(&state, Side::Home, "h_5"), None);

    assert!(!state.set_placement(Side::Home, "h_sub", Some(UP_FRONT), Some(SPOT)));
}

/// Given a home midfielder (slot 5) placed between the lines and an unplaced forward (slot 9),
/// When the manager swaps the two,
/// Then each stands in the other's slot and plays its line, and the placement stays with the slot:
/// the forward, now in midfield, carries it, and the midfielder, now up front, carries none.
#[test]
fn two_starters_who_swap_take_each_others_slot_line_and_placement() {
    let home = placed(equal_side("h"), "h_5", BETWEEN_THE_LINES);
    let mut state = match_between(home, equal_side("a"), vec![]);

    swap(&mut state, "h_5", "h_9").expect("two starters can always swap");

    assert_eq!(slot_of(&state, Side::Home, "h_9"), 5);
    assert_eq!(slot_of(&state, Side::Home, "h_5"), 9);
    assert_eq!(
        starter(&state, Side::Home, "h_9").position,
        Position::Midfielder
    );
    assert_eq!(
        starter(&state, Side::Home, "h_5").position,
        Position::Forward
    );
    assert_eq!(
        presence_of(&state, Side::Home, "h_9"),
        Some(BETWEEN_THE_LINES)
    );
    assert_eq!(spot_of(&state, Side::Home, "h_9"), Some(SPOT));
    assert_eq!(presence_of(&state, Side::Home, "h_5"), None);
    assert_eq!(spot_of(&state, Side::Home, "h_5"), None);
}

/// Given a midfielder playing as a box-to-box midfielder and a forward playing as a poacher,
/// When the two swap,
/// Then each plays the standard role: neither role is one the line he now plays in admits.
#[test]
fn a_swapped_starter_whose_role_his_new_line_does_not_admit_plays_the_standard_role() {
    let mut home = equal_side("h");
    home.players[5].role = PlayerRole::BoxToBox;
    home.players[9].role = PlayerRole::Poacher;
    let mut state = match_between(home, equal_side("a"), vec![]);

    swap(&mut state, "h_5", "h_9").expect("two starters can always swap");

    assert_eq!(
        starter(&state, Side::Home, "h_5").role,
        PlayerRole::Standard
    );
    assert_eq!(
        starter(&state, Side::Home, "h_9").role,
        PlayerRole::Standard
    );
}

/// Given two midfielders, one a box-to-box midfielder,
/// When the two swap,
/// Then he keeps his role: the slot he took is in his own line, which admits it.
#[test]
fn a_swapped_starter_keeps_a_role_his_new_slot_admits() {
    let mut home = equal_side("h");
    home.players[5].role = PlayerRole::BoxToBox;
    let mut state = match_between(home, equal_side("a"), vec![]);

    swap(&mut state, "h_5", "h_7").expect("two starters can always swap");

    assert_eq!(slot_of(&state, Side::Home, "h_5"), 7);
    assert_eq!(
        starter(&state, Side::Home, "h_5").role,
        PlayerRole::BoxToBox
    );
}

/// Given a placed home midfielder,
/// When the manager swaps him with himself,
/// Then nothing changes and nothing is refused: a player dropped where he stands stays there.
#[test]
fn swapping_a_starter_with_himself_changes_nothing() {
    let home = placed(equal_side("h"), "h_5", BETWEEN_THE_LINES);
    let mut state = match_between(home, equal_side("a"), vec![]);

    swap(&mut state, "h_5", "h_5").expect("a swap with himself is not an error");

    assert_eq!(slot_of(&state, Side::Home, "h_5"), 5);
    assert_eq!(
        presence_of(&state, Side::Home, "h_5"),
        Some(BETWEEN_THE_LINES)
    );
}

/// Given a home side with a player on its bench and another sent off,
/// When the manager swaps a starter with the bench player, and with the player sent off,
/// Then each is refused with the not-on-the-pitch key and the eleven is as it was: a swap is
/// between two players who are playing.
#[test]
fn a_swap_with_a_player_who_is_not_playing_is_refused() {
    let mut state = match_between(equal_side("h"), equal_side("a"), vec![substitute("h_sub")]);
    state.test_send_off("h_7");
    let before = eleven_of(&state, Side::Home);

    for other in ["h_sub", "h_7"] {
        assert_eq!(
            swap(&mut state, "h_5", other),
            Err("be.error.liveMatch.playerNotOnPitch".to_string())
        );
    }

    assert_eq!(eleven_of(&state, Side::Home), before);
}

/// Given a swap on the home side,
/// When it is made,
/// Then the away eleven is as it was: a manager's order is for his own team.
#[test]
fn a_swap_leaves_the_other_side_alone() {
    let mut state = match_between(equal_side("h"), equal_side("a"), vec![]);
    let away_before = eleven_of(&state, Side::Away);

    swap(&mut state, "h_5", "h_9").expect("two starters can always swap");

    assert_eq!(eleven_of(&state, Side::Away), away_before);
}
