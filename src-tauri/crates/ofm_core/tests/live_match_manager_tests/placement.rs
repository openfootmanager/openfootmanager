//! Where a manager stands his players in a live match: what the match takes from the saved team at
//! kick-off, and what he changes for this match alone (a starter stood somewhere, two starters
//! swapped). The session never writes the saved team; that it does not is pinned at the command.

use super::*;
use domain::team::PitchSpot;
use engine::{MatchCommand, PlayerData, Side};
use ofm_core::live_match_manager::LiveMatchSession;

/// Halfway between midfield and attack: half of each line's work.
const BETWEEN_THE_LINES: PitchSpot = PitchSpot {
    depth: 68,
    lateral: 37,
};
const BETWEEN_THE_LINES_PRESENCE: [f64; 4] = [0.0, 0.0, 0.5, 0.5];
/// The first central-midfield slot of the 4-4-2 the user's club plays.
const MIDFIELD_SLOT: usize = 6;
/// A full-back's slot and a striker's.
const DEFENCE_SLOT: usize = 1;
const ATTACK_SLOT: usize = 9;
/// The entries of `line_familiarity` the defence and the attack read.
const DEFENCE: usize = 1;
const ATTACK: usize = 3;
const OUT_OF_POSITION: f64 = 0.90;

fn home_eleven(session: &LiveMatchSession) -> &[PlayerData] {
    &session.match_state.team(Side::Home).players
}

fn id_at(session: &LiveMatchSession, slot: usize) -> String {
    home_eleven(session)[slot].id.clone()
}

fn same_presence(presence: Option<[f64; 4]>, expected: [f64; 4]) -> bool {
    presence.is_some_and(|presence| {
        presence
            .iter()
            .zip(expected)
            .all(|(share, expected)| (share - expected).abs() < 1e-9)
    })
}

fn engine_spot(spot: PitchSpot) -> engine::PitchSpot {
    engine::PitchSpot {
        depth: spot.depth,
        lateral: spot.lateral,
    }
}

/// Given a user club that stood its first central-midfield slot between the lines on the Tactics
///       screen
/// When its match is created
/// Then the starter of that slot kicks off at that spot with its share of each line's work, and
///      the starter beside him, whose slot nobody placed, at none.
#[test]
fn a_match_kicks_off_with_the_placements_the_manager_saved() {
    let mut game = make_game_with_fixture();
    ofm_core::pitch_spot::set_slot_spot(&mut game.teams[0], MIDFIELD_SLOT, Some(BETWEEN_THE_LINES))
        .expect("the slot can be placed");

    let session = waiting_session(&game);

    let placed = &home_eleven(&session)[MIDFIELD_SLOT];
    assert_eq!(placed.pitch_spot, Some(engine_spot(BETWEEN_THE_LINES)));
    assert!(same_presence(
        placed.line_presence,
        BETWEEN_THE_LINES_PRESENCE
    ));
    let beside = &home_eleven(&session)[MIDFIELD_SLOT + 1];
    assert_eq!(beside.pitch_spot, None);
    assert_eq!(beside.line_presence, None);
}

/// Given a match waiting at kick-off with nobody placed
/// When the manager stands a midfielder between the lines for this match, and then puts him back
/// Then he carries that spot and its share of each line's work, and then neither.
#[test]
fn a_starter_can_be_stood_somewhere_for_this_match_and_put_back() {
    let mut session = waiting_session(&make_game_with_fixture());
    let midfielder = id_at(&session, MIDFIELD_SLOT);

    session
        .place_player(&midfielder, Some(BETWEEN_THE_LINES))
        .expect("a starter can be placed");
    let placed = &home_eleven(&session)[MIDFIELD_SLOT];
    assert_eq!(placed.pitch_spot, Some(engine_spot(BETWEEN_THE_LINES)));
    assert!(same_presence(
        placed.line_presence,
        BETWEEN_THE_LINES_PRESENCE
    ));

    session
        .place_player(&midfielder, None)
        .expect("a starter can always be put back");
    let put_back = &home_eleven(&session)[MIDFIELD_SLOT];
    assert_eq!(put_back.pitch_spot, None);
    assert_eq!(put_back.line_presence, None);
}

/// Given a match in play
/// When the manager stands a midfielder between the lines
/// Then it is taken as before kick-off: a manager moves his players during a match too.
#[test]
fn a_starter_can_be_stood_somewhere_while_the_match_is_in_play() {
    let mut session = waiting_session(&make_game_with_fixture());
    session.step();
    assert_ne!(session.match_state.phase(), MatchPhase::PreKickOff);
    let midfielder = id_at(&session, MIDFIELD_SLOT);

    session
        .place_player(&midfielder, Some(BETWEEN_THE_LINES))
        .expect("a starter can be placed in play");

    assert_eq!(
        home_eleven(&session)[MIDFIELD_SLOT].pitch_spot,
        Some(engine_spot(BETWEEN_THE_LINES))
    );
}

/// Given a match waiting at kick-off
/// When the manager stands the goalkeeper somewhere, a starter off the pitch, and a player who is
///      on the bench
/// Then each is refused with its own key and nobody in the eleven is placed.
#[test]
fn the_goalkeeper_a_spot_off_the_pitch_and_a_bench_player_are_refused() {
    let mut session = waiting_session(&make_game_with_fixture());
    let keeper = id_at(&session, 0);
    let midfielder = id_at(&session, MIDFIELD_SLOT);
    let on_the_bench = session
        .snapshot()
        .home_bench
        .first()
        .expect("the bench has a player")
        .id
        .clone();
    let off_the_pitch = PitchSpot {
        depth: 50,
        lateral: 130,
    };

    assert_eq!(
        session.place_player(&keeper, Some(BETWEEN_THE_LINES)),
        Err("be.error.slotSpotGoalkeeper".to_string())
    );
    assert_eq!(
        session.place_player(&midfielder, Some(off_the_pitch)),
        Err("be.error.slotSpotOffThePitch".to_string())
    );
    assert_eq!(
        session.place_player(&on_the_bench, Some(BETWEEN_THE_LINES)),
        Err("be.error.liveMatch.playerNotOnPitch".to_string())
    );
    assert!(
        home_eleven(&session)
            .iter()
            .all(|player| player.pitch_spot.is_none() && player.line_presence.is_none())
    );
}

/// Given a match in which one striker of the user's 4-4-2 already stands in midfield
/// When the manager stands the other striker in midfield too, which would leave nobody in attack
/// Then it is refused with the empties-a-line key and he keeps the place he had; stood between
///      the lines instead, where he still does part of the attack's work, he is accepted.
#[test]
fn a_placement_that_leaves_a_line_with_nobody_in_it_is_refused_in_a_match() {
    let mut session = waiting_session(&make_game_with_fixture());
    let first_striker = id_at(&session, ATTACK_SLOT);
    let second_striker = id_at(&session, ATTACK_SLOT + 1);
    let in_midfield = PitchSpot {
        depth: 60,
        lateral: 50,
    };
    session
        .place_player(&first_striker, Some(in_midfield))
        .unwrap();

    let refused = session.place_player(&second_striker, Some(in_midfield));

    assert_eq!(refused, Err("be.error.slotSpotEmptiesALine".to_string()));
    assert!(
        home_eleven(&session)[ATTACK_SLOT + 1]
            .line_presence
            .is_none()
    );
    assert_eq!(
        session.place_player(&second_striker, Some(BETWEEN_THE_LINES)),
        Ok(())
    );
}

/// Given a match in which both strikers of the user's 4-4-2 have been sent off, so the attack
///       has nobody in it already
/// When the manager stands a midfielder a little further up, still in midfield
/// Then it is accepted: the move empties no line that had somebody in it.
#[test]
fn a_line_emptied_by_sendings_off_does_not_stop_other_moves() {
    let mut session = waiting_session(&make_game_with_fixture());
    for slot in [ATTACK_SLOT, ATTACK_SLOT + 1] {
        let striker = id_at(&session, slot);
        session.match_state.test_send_off(&striker);
    }
    let midfielder = id_at(&session, MIDFIELD_SLOT);

    let placed = session.place_player(
        &midfielder,
        Some(PitchSpot {
            depth: 58,
            lateral: 40,
        }),
    );

    assert_eq!(placed, Ok(()));
}

/// Given a match in which a midfielder of the user's eleven has been sent off
/// When the manager stands him somewhere
/// Then it is refused with the not-on-the-pitch key, as a swap with him is, and he is not placed.
#[test]
fn a_player_who_was_sent_off_cannot_be_stood_anywhere() {
    let mut session = waiting_session(&make_game_with_fixture());
    let midfielder = id_at(&session, MIDFIELD_SLOT);
    session.match_state.test_send_off(&midfielder);

    let refused = session.place_player(&midfielder, Some(BETWEEN_THE_LINES));

    assert_eq!(
        refused,
        Err("be.error.liveMatch.playerNotOnPitch".to_string())
    );
    assert!(home_eleven(&session)[MIDFIELD_SLOT].line_presence.is_none());
}

/// Given a match the user only watches (no side is theirs)
/// When a placement is asked for
/// Then it is refused with the not-your-side key: there is no eleven of theirs to place.
#[test]
fn a_watched_match_has_no_side_to_place() {
    let game = make_game_with_fixture();
    let mut session =
        live_match_manager::create_live_match(&game, 0, MatchMode::Spectator, false).unwrap();
    let midfielder = id_at(&session, MIDFIELD_SLOT);

    assert_eq!(
        session.place_player(&midfielder, Some(BETWEEN_THE_LINES)),
        Err("be.error.liveMatch.notYourSide".to_string())
    );
}

/// Given a match waiting at kick-off, a defender in a full-back's slot and a forward in a
///       striker's, each in his own line (so better than out of position there)
/// When the manager swaps the two
/// Then each stands in the other's slot, and plays it at what it costs him: the forward out of
///      position in defence and the defender out of position up front.
#[test]
fn two_starters_swapped_before_kick_off_play_at_the_familiarity_of_their_new_slots() {
    let mut session = waiting_session(&make_game_with_fixture());
    let (defender, striker) = (id_at(&session, DEFENCE_SLOT), id_at(&session, ATTACK_SLOT));
    assert!(home_eleven(&session)[DEFENCE_SLOT].line_familiarity[DEFENCE] > OUT_OF_POSITION);
    assert!(home_eleven(&session)[ATTACK_SLOT].line_familiarity[ATTACK] > OUT_OF_POSITION);

    session
        .apply_command(MatchCommand::SwapStarters {
            side: Side::Home,
            player_a_id: defender.clone(),
            player_b_id: striker.clone(),
        })
        .expect("two starters can always swap");

    assert_eq!(id_at(&session, DEFENCE_SLOT), striker);
    assert_eq!(id_at(&session, ATTACK_SLOT), defender);
    let striker_in_defence = home_eleven(&session)[DEFENCE_SLOT].line_familiarity[DEFENCE];
    let defender_up_front = home_eleven(&session)[ATTACK_SLOT].line_familiarity[ATTACK];
    assert!((striker_in_defence - OUT_OF_POSITION).abs() < 1e-9);
    assert!((defender_up_front - OUT_OF_POSITION).abs() < 1e-9);
}

/// Given a placed midfield slot
/// When its starter is swapped with a striker
/// Then the striker, now in that slot, carries its placement and the midfielder carries none:
///      the session passes the swap on with the slot's placement intact.
#[test]
fn a_swap_leaves_a_slots_placement_with_the_slot() {
    let mut session = waiting_session(&make_game_with_fixture());
    let (midfielder, striker) = (id_at(&session, MIDFIELD_SLOT), id_at(&session, ATTACK_SLOT));
    session
        .place_player(&midfielder, Some(BETWEEN_THE_LINES))
        .expect("a starter can be placed");

    session
        .apply_command(MatchCommand::SwapStarters {
            side: Side::Home,
            player_a_id: midfielder,
            player_b_id: striker.clone(),
        })
        .expect("two starters can always swap");

    assert_eq!(id_at(&session, MIDFIELD_SLOT), striker);
    assert_eq!(
        home_eleven(&session)[MIDFIELD_SLOT].pitch_spot,
        Some(engine_spot(BETWEEN_THE_LINES))
    );
    assert_eq!(home_eleven(&session)[ATTACK_SLOT].pitch_spot, None);
}
