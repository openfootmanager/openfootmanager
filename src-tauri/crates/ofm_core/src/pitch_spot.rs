//! Where a manager stands a slot of his eleven on the pitch, and what that does in a match.
//!
//! The slot stays in its line (`player_rating::team_slots`): its position, its familiarity and its
//! roles are still the line's. A spot adds how much of each line's work the slot does. Stood
//! between midfield and attack, a midfielder answers some of the attack's asks and fewer of the
//! midfield's (`engine::PlayerData::line_presence`), and plays them at his familiarity for the
//! line he is answering for. A slot nobody placed does its own line's work alone, so a club that
//! places nobody plays exactly as it did before spots existed.
//!
//! Only `depth` counts yet. `lateral` is where the screens draw the slot: the match engine has no
//! left or right for it to move.

use domain::player::Position;
use domain::team::{PitchSpot, Team};

use crate::player_rating::{SLOT_OUT_OF_RANGE_ERROR, formation_slots};
use crate::turn::squad::engine_line;

/// The error for a spot that is not on the pitch: a depth or a lateral past 100.
pub const SLOT_SPOT_OFF_THE_PITCH_ERROR: &str = "be.error.slotSpotOffThePitch";
/// The error for placing the goalkeeper's slot: he stands in goal.
pub const SLOT_SPOT_GOALKEEPER_ERROR: &str = "be.error.slotSpotGoalkeeper";
/// The error for a change that would leave a line of the eleven with nobody in it.
pub const SLOT_SPOT_EMPTIES_A_LINE_ERROR: &str = "be.error.slotSpotEmptiesALine";

/// The far end of the pitch, and its far touchline, in a spot's percent.
const PITCH_END: u8 = 100;

// The depths, in percent from the team's own goal line, where each outfield line does its work
// alone. Each band holds where the screens draw that line's slots (defence about 30, midfield from
// 46 for a holding midfielder to 62 for an attacking one, attack from 78), so a slot nudged from
// its drawn place still plays as it did. The eight points between two bands are where the work is
// shared, by how far across them the slot stands.
const DEFENCE_UNTIL: f64 = 36.0;
const MIDFIELD_FROM: f64 = 44.0;
const MIDFIELD_UNTIL: f64 = 64.0;
const ATTACK_FROM: f64 = 72.0;

/// How much of each line's work a slot stood at `spot` does, in the engine's order (goalkeeper,
/// defence, midfield, attack). The outfield shares add up to one and the goalkeeper's is none. A
/// depth past the far end counts as the far end.
pub fn line_presence(spot: PitchSpot) -> [f64; 4] {
    let depth = f64::from(spot.depth.min(PITCH_END));
    let attack = share_across(depth, MIDFIELD_UNTIL, ATTACK_FROM);
    let defence = 1.0 - share_across(depth, DEFENCE_UNTIL, MIDFIELD_FROM);
    [0.0, defence, 1.0 - defence - attack, attack]
}

/// How far `depth` stands across the gap from `from` to `until`: none before it, all past it.
fn share_across(depth: f64, from: f64, until: f64) -> f64 {
    ((depth - from) / (until - from)).clamp(0.0, 1.0)
}

/// Where `team`'s manager stood each slot it fields, one entry per slot of its formation in the
/// formation's order: `None` for a slot left where the formation draws it. A stored list that is
/// not one per slot (a save from before the formation changed, or nobody placed) places nobody,
/// and the goalkeeper's slot is never placed, whatever is stored for it.
pub fn team_slot_spots(team: &Team) -> Vec<Option<PitchSpot>> {
    let slots = formation_slots(&team.formation);
    if team.slot_spots.len() != slots.len() {
        return vec![None; slots.len()];
    }
    slots
        .iter()
        .zip(&team.slot_spots)
        .map(|(slot, spot)| spot.filter(|_| *slot != Position::Goalkeeper))
        .collect()
}

/// Refuses, with a translation key, a spot that is not on the pitch: a depth or a lateral past its
/// far end. The one check, for a slot of the saved team and for a starter in a live match.
pub(crate) fn check_on_the_pitch(spot: PitchSpot) -> Result<(), String> {
    if spot.depth > PITCH_END || spot.lateral > PITCH_END {
        return Err(SLOT_SPOT_OFF_THE_PITCH_ERROR.to_string());
    }
    Ok(())
}

/// One of an eleven as far as a line having somebody in it goes: the line he plays in, and the
/// share of each line's work he was given if he was stood somewhere.
pub(crate) type Manning = (engine::Position, Option<[f64; 4]>);

const OUTFIELD_LINES: [engine::Position; 3] = [
    engine::Position::Defender,
    engine::Position::Midfielder,
    engine::Position::Forward,
];

/// Whether somebody of `eleven` does any of `line`'s work, by the engine's own weights.
fn has_somebody_in(eleven: &[Manning], line: engine::Position) -> bool {
    eleven
        .iter()
        .any(|(own_line, presence)| engine::presence_weight(*own_line, *presence, line) > 0.0)
}

/// Refuses, with a translation key, a change of placements that takes the last player out of an
/// outfield line: one with somebody in it `before` and nobody `after`. The engine gives a line
/// nobody is in back to the players whose line it is, so the player stood out of it would do all
/// of its work on top of his share elsewhere, more than one player's, while the screen showed him
/// doing none of it. A line already empty (a striker sent off, a side stored before this rule) is
/// not this change's doing, and does not stop it. The one check, for a slot of the saved team and
/// for a starter in a live match.
pub(crate) fn check_no_line_is_emptied(
    before: &[Manning],
    after: &[Manning],
) -> Result<(), String> {
    let empties_a_line = OUTFIELD_LINES
        .into_iter()
        .any(|line| has_somebody_in(before, line) && !has_somebody_in(after, line));
    if empties_a_line {
        return Err(SLOT_SPOT_EMPTIES_A_LINE_ERROR.to_string());
    }
    Ok(())
}

/// Stands slot `slot_index` of `team`'s formation at `spot`, or back where the formation draws it
/// (`None`): the one rule for a manager placing a slot, whoever asks.
///
/// The slot must exist in the formation, must not be the goalkeeper's, the spot must be on the
/// pitch, and the change must not leave a line with nobody in it (`check_no_line_is_emptied`),
/// else nothing is stored and the error is a translation key. The list stored is the whole one,
/// one entry per slot; it is empty again when no slot is placed.
pub fn set_slot_spot(
    team: &mut Team,
    slot_index: usize,
    spot: Option<PitchSpot>,
) -> Result<(), String> {
    let slots = formation_slots(&team.formation);
    let Some(slot) = slots.get(slot_index) else {
        return Err(SLOT_OUT_OF_RANGE_ERROR.to_string());
    };
    if let Some(spot) = spot {
        if *slot == Position::Goalkeeper {
            return Err(SLOT_SPOT_GOALKEEPER_ERROR.to_string());
        }
        check_on_the_pitch(spot)?;
    }
    let stood = team_slot_spots(team);
    let mut spots = stood.clone();
    spots[slot_index] = spot;
    let eleven = |spots: &[Option<PitchSpot>]| -> Vec<Manning> {
        slots
            .iter()
            .zip(spots)
            .map(|(slot, spot)| (engine_line(slot), spot.map(line_presence)))
            .collect()
    };
    check_no_line_is_emptied(&eleven(&stood), &eleven(&spots))?;
    team.slot_spots = if spots.iter().all(Option::is_none) {
        Vec::new()
    } else {
        spots
    };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The slots of 4-4-2 this module's tests name: the keeper, a centre back, the first centre
    /// midfielder and a striker.
    const KEEPER: usize = 0;
    const CENTRE_BACK: usize = 2;
    const CENTRE_MIDFIELDER: usize = 6;
    const STRIKER: usize = 9;

    fn at(depth: u8) -> PitchSpot {
        PitchSpot { depth, lateral: 50 }
    }

    fn team() -> Team {
        let mut team = Team::new(
            "t1".to_string(),
            "Test FC".to_string(),
            "TFC".to_string(),
            "England".to_string(),
            "London".to_string(),
            "Ground".to_string(),
            25_000,
        );
        team.formation = "4-4-2".to_string();
        team
    }

    fn same(left: [f64; 4], right: [f64; 4]) -> bool {
        left.iter()
            .zip(right)
            .all(|(left, right)| (left - right).abs() < 1e-9)
    }

    /// Given the depths the screens draw each line's slots at (a back four at 30; a holding
    ///       midfielder at 46, a centre midfielder at 50 or 54, an attacking one at 60 or 62; the
    ///       forwards at 78 to 84)
    /// When the work a slot does from there is read
    /// Then it is all its own line's: a slot standing where its formation draws it plays as an
    ///      unplaced one does.
    #[test]
    fn a_spot_where_a_line_is_drawn_does_that_lines_work_alone() {
        assert!(same(line_presence(at(30)), [0.0, 1.0, 0.0, 0.0]));
        for depth in [46, 50, 54, 60, 62] {
            assert!(same(line_presence(at(depth)), [0.0, 0.0, 1.0, 0.0]));
        }
        for depth in [78, 84] {
            assert!(same(line_presence(at(depth)), [0.0, 0.0, 0.0, 1.0]));
        }
    }

    /// Given spots in the gaps between two lines (40, halfway from defence to midfield; 66, a
    ///       quarter of the way from midfield to attack; 70, three quarters of it)
    /// When the work a slot does from there is read
    /// Then the two lines share it by how far across the gap the slot stands.
    #[test]
    fn a_spot_between_two_lines_shares_their_work_by_how_far_across_it_stands() {
        assert!(same(line_presence(at(40)), [0.0, 0.5, 0.5, 0.0]));
        assert!(same(line_presence(at(66)), [0.0, 0.0, 0.75, 0.25]));
        assert!(same(line_presence(at(70)), [0.0, 0.0, 0.25, 0.75]));
    }

    /// Given every depth of the pitch, from the team's own goal line to the opponent's
    /// When the work a slot does from there is read
    /// Then the outfield shares add up to one, none is negative, and none of it is the keeper's.
    #[test]
    fn the_shares_of_any_spot_add_up_to_one_and_none_is_the_keepers() {
        for depth in 0..=100 {
            let [keeper, defence, midfield, attack] = line_presence(at(depth));
            assert_eq!(keeper, 0.0);
            assert!(
                defence >= 0.0 && midfield >= 0.0 && attack >= 0.0,
                "at {depth}"
            );
            assert!(
                (defence + midfield + attack - 1.0).abs() < 1e-9,
                "at {depth}"
            );
        }
    }

    /// Given a depth past the far end of the pitch (a value a save should never hold)
    /// When the work a slot does from there is read
    /// Then it is read as the far end: all attack.
    #[test]
    fn a_depth_past_the_far_end_is_read_as_the_far_end() {
        assert!(same(line_presence(at(250)), [0.0, 0.0, 0.0, 1.0]));
    }

    /// Given two spots at the same depth, one on the left touchline and one on the right
    /// When the work a slot does from each is read
    /// Then it is the same: the match has no left or right yet, so `lateral` only draws the slot.
    #[test]
    fn the_lateral_of_a_spot_does_not_change_the_work_it_does() {
        let left = PitchSpot {
            depth: 66,
            lateral: 0,
        };
        let right = PitchSpot {
            depth: 66,
            lateral: 100,
        };

        assert_eq!(line_presence(left), line_presence(right));
    }

    /// Given a 4-4-2 with nobody placed
    /// When the manager stands the first centre midfielder between midfield and attack
    /// Then the team holds one entry per slot, that slot's the spot and every other unplaced.
    #[test]
    fn placing_a_slot_stores_one_entry_per_slot_with_the_others_unplaced() {
        let mut team = team();
        let spot = PitchSpot {
            depth: 68,
            lateral: 41,
        };

        set_slot_spot(&mut team, CENTRE_MIDFIELDER, Some(spot)).expect("the slot can be placed");

        let mut expected = vec![None; 11];
        expected[CENTRE_MIDFIELDER] = Some(spot);
        assert_eq!(team.slot_spots, expected);
        assert_eq!(team_slot_spots(&team), expected);
    }

    /// Given a team with one slot placed
    /// When the manager puts it back where the formation draws it
    /// Then the team holds no spots at all, as a team nobody was placed in.
    #[test]
    fn putting_the_only_placed_slot_back_leaves_no_spots() {
        let mut team = team();
        set_slot_spot(&mut team, STRIKER, Some(at(60))).expect("the slot can be placed");

        set_slot_spot(&mut team, STRIKER, None).expect("a slot can always be put back");

        assert!(team.slot_spots.is_empty());
    }

    /// Given a team with a centre back and a striker placed
    /// When the striker is placed again somewhere else
    /// Then his spot is the new one and the centre back's stands.
    #[test]
    fn placing_a_slot_again_leaves_the_other_placed_slots_alone() {
        let mut team = team();
        set_slot_spot(&mut team, CENTRE_BACK, Some(at(40))).expect("the slot can be placed");
        set_slot_spot(&mut team, STRIKER, Some(at(60))).expect("the slot can be placed");

        set_slot_spot(&mut team, STRIKER, Some(at(70))).expect("the slot can be placed");

        let spots = team_slot_spots(&team);
        assert_eq!(spots[CENTRE_BACK], Some(at(40)));
        assert_eq!(spots[STRIKER], Some(at(70)));
    }

    /// Given a 4-4-2, whose slots are 0 to 10
    /// When the manager places slot 11
    /// Then it is refused with the slot's key and nothing is stored.
    #[test]
    fn a_slot_the_formation_does_not_have_is_refused() {
        let mut team = team();

        let refused = set_slot_spot(&mut team, 11, Some(at(50)));

        assert_eq!(refused, Err(SLOT_OUT_OF_RANGE_ERROR.to_string()));
        assert!(team.slot_spots.is_empty());
    }

    /// Given a 4-4-2
    /// When the manager places the goalkeeper's slot
    /// Then it is refused with the goalkeeper's key and nothing is stored: he stands in goal.
    #[test]
    fn the_goalkeepers_slot_cannot_be_placed() {
        let mut team = team();

        let refused = set_slot_spot(&mut team, KEEPER, Some(at(50)));

        assert_eq!(refused, Err(SLOT_SPOT_GOALKEEPER_ERROR.to_string()));
        assert!(team.slot_spots.is_empty());
    }

    /// Given a 4-4-2
    /// When the manager places a slot past the far end of the pitch, or past its far touchline
    /// Then each is refused with the off-the-pitch key and nothing is stored.
    #[test]
    fn a_spot_off_the_pitch_is_refused() {
        let mut team = team();
        let past_the_end = PitchSpot {
            depth: 101,
            lateral: 50,
        };
        let past_the_touchline = PitchSpot {
            depth: 50,
            lateral: 101,
        };

        for spot in [past_the_end, past_the_touchline] {
            let refused = set_slot_spot(&mut team, STRIKER, Some(spot));
            assert_eq!(refused, Err(SLOT_SPOT_OFF_THE_PITCH_ERROR.to_string()));
        }
        assert!(team.slot_spots.is_empty());
    }

    /// Given a team that holds spots for a shape with fewer entries than its formation has slots
    ///       (a list kept from before the formation changed)
    /// When its slots' spots are read
    /// Then nobody is placed: a list that is not one per slot cannot say which slot it meant.
    #[test]
    fn a_stored_list_that_is_not_one_per_slot_places_nobody() {
        let mut team = team();
        team.slot_spots = vec![None, Some(at(40)), Some(at(60))];

        assert_eq!(team_slot_spots(&team), vec![None; 11]);
    }

    /// Given a team whose stored list holds a spot for the goalkeeper's slot (a tampered save)
    /// When its slots' spots are read
    /// Then the keeper is unplaced and the outfield slot beside him keeps its spot.
    #[test]
    fn a_stored_spot_for_the_goalkeeper_is_not_read() {
        let mut team = team();
        let mut stored = vec![None; 11];
        stored[KEEPER] = Some(at(50));
        stored[CENTRE_BACK] = Some(at(40));
        team.slot_spots = stored;

        let spots = team_slot_spots(&team);

        assert_eq!(spots[KEEPER], None);
        assert_eq!(spots[CENTRE_BACK], Some(at(40)));
    }

    /// The two strikers of the 4-4-2, and its wide midfielder on the right.
    const SECOND_STRIKER: usize = 10;
    const WIDE_MIDFIELDER: usize = 8;

    /// Given a 4-4-2 whose first striker already stands in midfield
    /// When the second striker is stood in midfield too, which would leave nobody in attack
    /// Then it is refused with its own key and he is not placed: every line the formation fields
    ///      keeps somebody in it, so no player does a line's whole work on top of his own share.
    #[test]
    fn a_placement_that_leaves_a_line_with_nobody_in_it_is_refused() {
        let mut team = team();
        set_slot_spot(&mut team, STRIKER, Some(at(60))).unwrap();
        let before = team.slot_spots.clone();

        let refused = set_slot_spot(&mut team, SECOND_STRIKER, Some(at(60)));

        assert_eq!(refused, Err(SLOT_SPOT_EMPTIES_A_LINE_ERROR.to_string()));
        assert_eq!(team.slot_spots, before);
    }

    /// Given a 4-4-2 whose first striker stands in midfield
    /// When the second striker is stood between the lines, where he still does part of the
    ///      attack's work
    /// Then it is accepted: the attack still has somebody in it.
    #[test]
    fn a_placement_that_keeps_a_share_of_the_line_is_accepted() {
        let mut team = team();
        set_slot_spot(&mut team, STRIKER, Some(at(60))).unwrap();

        let accepted = set_slot_spot(&mut team, SECOND_STRIKER, Some(at(68)));

        assert_eq!(accepted, Ok(()));
    }

    /// Given a 4-4-2 with a midfielder stood in attack and both strikers then stood in midfield,
    ///       so that midfielder is the only one in attack
    /// When the midfielder is put back where the formation draws him
    /// Then it is refused and he stays where he was stood: putting a slot back can empty a line
    ///      as surely as standing one somewhere.
    #[test]
    fn putting_back_the_only_slot_in_a_line_is_refused() {
        let mut team = team();
        set_slot_spot(&mut team, WIDE_MIDFIELDER, Some(at(80))).unwrap();
        set_slot_spot(&mut team, STRIKER, Some(at(60))).unwrap();
        set_slot_spot(&mut team, SECOND_STRIKER, Some(at(60))).unwrap();
        let before = team.slot_spots.clone();

        let refused = set_slot_spot(&mut team, WIDE_MIDFIELDER, None);

        assert_eq!(refused, Err(SLOT_SPOT_EMPTIES_A_LINE_ERROR.to_string()));
        assert_eq!(team.slot_spots, before);
    }

    /// Given a 4-4-2 stored with both strikers in midfield, by a build from before the rule
    /// When a centre back is stood a little further up, which empties no line that had somebody
    /// Then it is accepted: only a change that empties a line is refused, so a side already
    ///      short of a line can still be put right one slot at a time.
    #[test]
    fn a_side_already_short_of_a_line_can_still_be_changed() {
        let mut team = team();
        let mut stored = vec![None; 11];
        stored[STRIKER] = Some(at(60));
        stored[SECOND_STRIKER] = Some(at(60));
        team.slot_spots = stored;

        assert_eq!(set_slot_spot(&mut team, CENTRE_BACK, Some(at(34))), Ok(()));
        assert_eq!(set_slot_spot(&mut team, STRIKER, None), Ok(()));
    }
}
