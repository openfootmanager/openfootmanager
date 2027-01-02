use domain::player::{PlayerAttributes, Position};

/// Compute a sensible alternate position based on primary position and attributes.
pub(super) fn compute_alternate_position(
    primary: &Position,
    attrs: &PlayerAttributes,
) -> Option<Position> {
    match primary.to_group_position() {
        Position::Goalkeeper => None,
        Position::Defender => {
            // Defenders with good passing/vision → Midfielder
            if attrs.passing >= 65 && attrs.vision >= 60 {
                Some(Position::Midfielder)
            } else {
                None
            }
        }
        Position::Midfielder => {
            // Midfielders with strong defending/tackling → Defender
            if attrs.defending >= 65 && attrs.tackling >= 60 {
                Some(Position::Defender)
            }
            // Midfielders with good shooting/dribbling → Forward
            else if attrs.shooting >= 65 && attrs.dribbling >= 60 {
                Some(Position::Forward)
            } else {
                None
            }
        }
        Position::Forward => {
            // Forwards with good passing/vision → Midfielder
            if attrs.passing >= 65 && attrs.vision >= 60 {
                Some(Position::Midfielder)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Number of slots in a generated squad. The slot layout is `GK 0-1`, `DEF 2-8`,
/// `MID 9-15`, `FWD 16-21` — see [`super::generate_random_player_from_def`]. This is the
/// single source of truth for squad size; anything that walks or wraps slots
/// should use it rather than repeating the literal.
pub(in crate::generator) const SQUAD_SLOTS: usize = 22;

/// The squad floor lives in `squad_floor`; trimming generated players off an
/// authored squad must never take a group below it — a club with no goalkeeper
/// is unplayable.
pub(in crate::generator) use crate::squad_floor::MIN_PLAYERS_PER_GROUP;

/// Squad slots reserved as youth-aged, one per position group in
/// `[GK, DEF, MID, FWD]` order. Scouted youth recruits target these slots so they
/// generate at a consistent academy age, and senior generation must avoid them.
/// This is the single source of truth shared by the youth-recruit targeting,
/// youth-age generation, and national-team senior remap logic.
const YOUTH_RESERVED_SLOTS: [usize; 4] = [1, 8, 15, 21];

/// Candidate youth slots for a (group) position target. A specific group yields
/// its single reserved slot; `None` (or any other position) yields all of them.
pub(in crate::generator) fn youth_slots_for_target(group: Option<Position>) -> &'static [usize] {
    match group {
        Some(Position::Goalkeeper) => &YOUTH_RESERVED_SLOTS[0..1],
        Some(Position::Defender) => &YOUTH_RESERVED_SLOTS[1..2],
        Some(Position::Midfielder) => &YOUTH_RESERVED_SLOTS[2..3],
        Some(Position::Forward) => &YOUTH_RESERVED_SLOTS[3..4],
        _ => &YOUTH_RESERVED_SLOTS,
    }
}

/// Whether a squad slot is reserved for a youth-aged player.
pub(super) fn is_youth_reserved_slot(slot: usize) -> bool {
    YOUTH_RESERVED_SLOTS.contains(&slot)
}

/// The position group a generated squad slot holds: GK 0-1, DEF 2-8, MID 9-15,
/// FWD 16-21.
pub(super) fn position_for_slot(index: usize) -> Position {
    if index < 2 {
        Position::Goalkeeper
    } else if index < 9 {
        Position::Defender
    } else if index < 16 {
        Position::Midfielder
    } else {
        Position::Forward
    }
}

/// The first squad slot that generates a senior player of this group.
pub(in crate::generator) fn senior_slot_for(group: &Position) -> usize {
    (0..SQUAD_SLOTS)
        .find(|slot| position_for_slot(*slot) == *group && !is_youth_reserved_slot(*slot))
        .unwrap_or(0)
}

/// Remap a youth-reserved slot to the adjacent senior slot (same position group)
/// so the player generates at a senior age; non-reserved slots pass through.
pub(in crate::generator) fn senior_slot(slot: usize) -> usize {
    if is_youth_reserved_slot(slot) {
        slot - 1
    } else {
        slot
    }
}

pub(super) fn jersey_number_for_slot(index: usize) -> Option<u8> {
    let n: u8 = match index {
        0 => 1,
        1 => 13,
        2 => 2,
        3 => 5,
        4 => 6,
        5 => 3,
        6 => 4,
        7 => 12,
        8 => 22,
        9 => 8,
        10 => 7,
        11 => 10,
        12 => 14,
        13 => 11,
        14 => 16,
        15 => 23,
        16 => 9,
        17 => 17,
        18 => 18,
        19 => 19,
        20 => 20,
        21 => 24,
        _ => return None,
    };
    Some(n)
}
