use crate::player_tier::{PlayerTier, player_tier};
use domain::date::Day;
use domain::player::{
    AttributeKey, Footedness, Player, PlayerAttributes, PlayerTrait, Position, WEAK_FOOT_MAX,
    WEAK_FOOT_MIN,
};
use rand::RngExt;

/// The wonderkid rule's three requirements (`qualifies_for_wonderkid`). The screens explain the
/// badge from them.
pub const WONDERKID_MAX_AGE: u32 = 20;
pub const WONDERKID_POTENTIAL_TIER: PlayerTier = PlayerTier::S;
pub const WONDERKID_MIN_GROWTH_ROOM: u8 = 14;

pub fn formation_slots(formation: &str) -> Vec<Position> {
    formation_slot_rows(formation)
        .into_iter()
        .flatten()
        .collect()
}

/// The granular field position a player is deployed in for `team`, derived from
/// the team's formation and starting XI order.
///
/// Returns `None` when the player is not in the starting XI (e.g. on the bench);
/// such players have no deployed slot and callers should fall back to the
/// player's natural position. This is the single source of truth for "where the
/// player is currently playing", since `player.position` is no longer mutated to
/// encode the deployed slot.
pub fn deployed_position(team: &domain::team::Team, player_id: &str) -> Option<Position> {
    let slot_index = team.starting_xi_ids.iter().position(|id| id == player_id)?;
    team_slots(team).get(slot_index).cloned()
}

/// The slots `team` fields, in the order `formation_slots` lists them: its formation's, each with
/// the position the manager moved it to where they did (`Team::slot_positions`, a centre
/// midfielder asked to play as a defensive midfielder).
///
/// An override is taken only as a whole and only within a line: a list that is not one per slot of
/// the formation (a save from before the formation changed, or no override at all) gives the
/// formation's own slots, and one slot that names another line's position keeps its own. A slot
/// never leaves its line, so the match engine, which knows lines and not slots, plays the side as it
/// always has; what moves is the slot's position-specific rating, familiarity and roles.
pub fn team_slots(team: &domain::team::Team) -> Vec<Position> {
    slots_with_overrides(formation_slots(&team.formation), &team.slot_positions)
}

/// The positions of `slot`'s line, in the game's own order: what a manager may move that slot to (a
/// slot never leaves its line). The one definition of the line rule for a screen to be offered.
pub(crate) fn positions_of_line(slot: &Position) -> Vec<Position> {
    Position::ALL
        .iter()
        .filter(|position| {
            position.to_group_position() == slot.to_group_position()
                && !is_legacy_outfield_bucket(position)
        })
        .cloned()
        .collect()
}

/// The three outfield buckets an unmigrated player may still hold as his position (defender,
/// midfielder, forward). Not `Position::is_legacy_bucket`, which includes the goalkeeper on purpose
/// (a player's position defaults to it): a slot can be the goalkeeper's, never a bucket.
fn is_legacy_outfield_bucket(position: &Position) -> bool {
    matches!(
        position,
        Position::Defender | Position::Midfielder | Position::Forward
    )
}

/// The error for a slot index the team's formation has no slot for.
pub const SLOT_OUT_OF_RANGE_ERROR: &str = "be.error.slotOutOfRange";
/// The error for a position in another line than the slot's own.
pub const SLOT_POSITION_OTHER_LINE_ERROR: &str = "be.error.slotPositionOtherLine";
/// The error for a word that names no position a slot can take (not a position, or one of the
/// legacy buckets: defender, midfielder, forward).
pub const SLOT_POSITION_UNKNOWN_ERROR: &str = "be.error.slotPositionUnknown";

/// Drops from every club's stored moves the ones no slot can play (a legacy bucket where a granular
/// position belongs), at load. Returns whether anything changed.
pub fn drop_unplayable_slot_moves(teams: &mut [domain::team::Team]) -> bool {
    let mut changed = false;
    for team in teams {
        let playable = normalized_slot_positions(&team.formation, &team.slot_positions);
        if playable != team.slot_positions {
            team.slot_positions = playable;
            changed = true;
        }
    }
    changed
}

/// Moves slot `slot_index` of `team`'s formation to `position`, within its line: the one rule for a
/// manager moving a slot (a centre midfielder asked to play as a defensive midfielder), whoever asks.
///
/// The slot must exist in the formation and `position` must be one of its own line, else nothing is
/// stored and the error is a translation key. The list stored is the whole one, one position per slot;
/// it is empty again when no slot differs from the formation's own. The roles a moved slot no longer
/// admits are the caller's to reconcile.
pub fn set_slot_position(
    team: &mut domain::team::Team,
    slot_index: usize,
    position: Position,
) -> Result<(), String> {
    let own = formation_slots(&team.formation);
    let Some(own_slot) = own.get(slot_index) else {
        return Err(SLOT_OUT_OF_RANGE_ERROR.to_string());
    };
    if is_legacy_outfield_bucket(&position) {
        return Err(SLOT_POSITION_UNKNOWN_ERROR.to_string());
    }
    if own_slot.to_group_position() != position.to_group_position() {
        return Err(SLOT_POSITION_OTHER_LINE_ERROR.to_string());
    }
    let mut slots = team_slots(team);
    slots[slot_index] = position;
    team.slot_positions = moved_slots_of(&team.formation, slots);
    Ok(())
}

/// The slots of `formation` with the moves in `moves` (a saved tactic's list): the formation's own
/// where the list is not one per slot, and a stray slot keeps its own, as for a team's.
pub(crate) fn slots_with_moves(formation: &str, moves: &[Position]) -> Vec<Position> {
    slots_with_overrides(formation_slots(formation), moves)
}

/// What a team stores for `formation` played with `moves`: the slots it fields when any is moved,
/// else an empty list (no slot is moved). A list that is not one per slot, or whose every entry is
/// the formation's own, is none.
pub(crate) fn normalized_slot_positions(formation: &str, moves: &[Position]) -> Vec<Position> {
    moved_slots_of(formation, slots_with_moves(formation, moves))
}

fn moved_slots_of(formation: &str, slots: Vec<Position>) -> Vec<Position> {
    if slots == formation_slots(formation) {
        Vec::new()
    } else {
        slots
    }
}

/// The slots of `formation` as `team` fields them when it plays that formation, else as the
/// formation lists them (a club with no overrides, or one playing another shape than its own).
pub fn team_slots_for(team: Option<&domain::team::Team>, formation: &str) -> Vec<Position> {
    match team {
        Some(team) if team.formation == formation => team_slots(team),
        _ => formation_slots(formation),
    }
}

fn slots_with_overrides(slots: Vec<Position>, overrides: &[Position]) -> Vec<Position> {
    if overrides.len() != slots.len() {
        return slots;
    }
    slots
        .into_iter()
        .zip(overrides)
        .map(|(own, moved)| {
            // A move stays within the slot's line and is a granular position: a stored legacy
            // bucket is not played.
            if own.to_group_position() == moved.to_group_position()
                && !is_legacy_outfield_bucket(moved)
            {
                moved.clone()
            } else {
                own
            }
        })
        .collect()
}

/// Refresh a player's derived fields: `ovr`, `potential`, and `traits`.
///
/// - `ovr` is recomputed from the player's natural position using position-weighted attributes.
/// - `potential` is set only if it is currently 0 (unset), using a random bonus based on age.
///   Once set it is preserved so training gains can grow OVR toward the ceiling naturally.
/// - `traits` are recomputed from current attributes, and the `Wonderkid` trait is applied by
///   `qualifies_for_wonderkid`: age 20 or under, an S-tier ceiling, and 14 or more to grow.
///
/// Ages are reckoned on `on`: the game's date, or `domain::age::season_midpoint` when only a
/// year is known.
pub fn refresh_player_derived(player: &mut Player, on: Day) {
    // 1. Compute position-weighted OVR
    let ovr = natural_rating_from(player, &player.attributes);

    // 2. Compute potential if not yet set (initial generation or legacy saves)
    let age = domain::age::playing_age(on.into(), &player.date_of_birth);
    let potential = if player.potential == 0 {
        // A player with no potential yet (a legacy save, a hand-built player): drawn from
        // the player's own id, so the same player gets the same ceiling every time.
        generate_potential(ovr, age, &mut crate::seed::rng_from_key(&player.id))
    } else {
        // Keep existing potential; clamp so it is always >= ovr
        player.potential.max(ovr)
    };

    // 3. Recompute attribute-based traits
    let mut traits = domain::player::compute_traits(&player.attributes, &player.natural_position);

    // 4. Award Wonderkid trait: young player whose ceiling far exceeds current ability
    if qualifies_for_wonderkid(age, potential, ovr) && !traits.contains(&PlayerTrait::Wonderkid) {
        traits.push(PlayerTrait::Wonderkid);
    }

    player.ovr = ovr;
    player.potential = potential;
    player.traits = traits;
}

/// Apply the wonderkid rule to a player's stored traits without touching anything else: add the tag
/// when he qualifies and lacks it, take it off when he has it and no longer qualifies. `true` when a
/// trait changed. Used on load, so a save written under an older rule is judged by the current one.
pub fn reconcile_wonderkid_trait(player: &mut Player, on: Day) -> bool {
    let age = domain::age::playing_age(on.into(), &player.date_of_birth);
    let qualifies = qualifies_for_wonderkid(age, player.potential, player.ovr);
    let tagged = player.traits.contains(&PlayerTrait::Wonderkid);
    match (qualifies, tagged) {
        (true, false) => player.traits.push(PlayerTrait::Wonderkid),
        (false, true) => player.traits.retain(|t| *t != PlayerTrait::Wonderkid),
        _ => return false,
    }
    true
}

/// Returns `true` when a player qualifies as a wonderkid: they are at or below
/// `WONDERKID_MAX_AGE`, have a ceiling in `WONDERKID_POTENTIAL_TIER` (the game's one definition of
/// elite, see `player_tier`), and their remaining growth (`potential - ovr`) meets
/// `WONDERKID_MIN_GROWTH_ROOM`. The gate is read from the tier so it moves with the scale, and is
/// applied alike to a player generated now and to one loaded from an older save.
pub fn qualifies_for_wonderkid(age: u32, potential: u8, ovr: u8) -> bool {
    age <= WONDERKID_MAX_AGE
        && player_tier(potential) == WONDERKID_POTENTIAL_TIER
        && potential.saturating_sub(ovr) >= WONDERKID_MIN_GROWTH_ROOM
}

/// How far above his current rating a player of `age` can still grow: the one rule for the gap
/// between current ability and ceiling. Read forwards (ceiling minus this) when a player is
/// generated ceiling-first, and backwards (rating plus this) when an author gave a rating and no
/// ceiling, so the two can never disagree about what a 17-year-old's headroom is.
pub fn growth_headroom_range(age: u32) -> std::ops::RangeInclusive<u8> {
    match age {
        ..=18 => 15..=30,
        19..=20 => 8..=22,
        21..=22 => 4..=14,
        23..=25 => 0..=7,
        _ => 0..=0,
    }
}

/// A headroom drawn from `growth_headroom_range(age)`. A range of one value is returned without
/// drawing, so a veteran costs the stream nothing.
pub fn roll_growth_headroom(age: u32, rng: &mut impl rand::Rng) -> u8 {
    let range = growth_headroom_range(age);
    if range.start() == range.end() {
        *range.start()
    } else {
        rng.random_range(range)
    }
}

/// Generate a potential rating for a player whose current rating is already known: `ovr` plus a
/// headroom for `age`. Returns a value in [1, 99] that is always >= `ovr`.
/// The lower bound of 1 (via `ovr.max(1)`) ensures potential is never 0 even when `ovr` is 0.
pub fn generate_potential(ovr: u8, age: u32, rng: &mut impl rand::Rng) -> u8 {
    let bonus = roll_growth_headroom(age, rng);
    (ovr.saturating_add(bonus)).min(99).max(ovr.max(1))
}

/// Move every attribute by the same amount, one point at a time in one direction, until the
/// position-weighted rating reaches `target_ovr` or passes it, then keep whichever of the last two
/// steps is closer (or stop at an attribute running into 1 or 99). Keeps the shape of the player (a
/// keeper stays a keeper) and moves only his level: down, a ceiling becomes a younger, less
/// developed self; up, a rolled rating is lifted onto a ceiling. A rating already within half a
/// point of the target is left alone. Moving in one direction only is what guarantees it ends.
pub fn move_attributes_to(attributes: &mut PlayerAttributes, position: &Position, target_ovr: u8) {
    let target = f64::from(target_ovr);
    let mut current = ovr_from_attributes(attributes, position);
    if (current - target).abs() <= 0.5 {
        return;
    }
    let step: i8 = if current > target { -1 } else { 1 };
    loop {
        let before = attributes.clone();
        if !shift_each_attribute(attributes, step) {
            return;
        }
        let next = ovr_from_attributes(attributes, position);
        let passed = (step < 0 && next <= target) || (step > 0 && next >= target);
        if passed {
            if (current - target).abs() < (next - target).abs() {
                *attributes = before;
            }
            return;
        }
        current = next;
    }
}

fn every_attribute_mut(a: &mut PlayerAttributes) -> [&mut u8; 19] {
    [
        &mut a.pace,
        &mut a.stamina,
        &mut a.strength,
        &mut a.agility,
        &mut a.passing,
        &mut a.shooting,
        &mut a.tackling,
        &mut a.dribbling,
        &mut a.defending,
        &mut a.positioning,
        &mut a.vision,
        &mut a.decisions,
        &mut a.composure,
        &mut a.aggression,
        &mut a.teamwork,
        &mut a.leadership,
        &mut a.handling,
        &mut a.reflexes,
        &mut a.aerial,
    ]
}

/// Moves every attribute by `step` (+1 or -1) inside 1..=99. `false` when none could move.
fn shift_each_attribute(attributes: &mut PlayerAttributes, step: i8) -> bool {
    let mut moved = false;
    for value in every_attribute_mut(attributes) {
        let shifted = (i16::from(*value) + i16::from(step)).clamp(1, 99) as u8;
        moved |= shifted != *value;
        *value = shifted;
    }
    moved
}

/// The lines of a formation read strictly: `"4-4-2"` is `[4, 4, 2]` and `"4-1-4-1"` is
/// `[4, 1, 4, 1]`. Three or four numeric parts, none empty, adding up to the ten outfield
/// players; anything else is not a formation the game can lay out.
pub fn parse_formation(formation: &str) -> Option<Vec<usize>> {
    let parts: Vec<usize> = formation
        .split('-')
        .map(|part| part.parse::<usize>().ok())
        .collect::<Option<_>>()?;
    let well_formed = matches!(parts.len(), 3 | 4)
        && parts.iter().all(|line| (1..=10).contains(line))
        && parts.iter().sum::<usize>() == 10;
    well_formed.then_some(parts)
}

/// How many players stand in each line of the formation as it is laid out, goalkeeper first:
/// `"4-2-3-1"` is `[1, 4, 2, 3, 1]`. The same layout [`formation_slots`] numbers, so a slot index
/// and its line agree; a formation that does not parse is laid out, and counted, as 4-4-2.
pub fn formation_row_lengths(formation: &str) -> Vec<usize> {
    formation_slot_rows(formation)
        .iter()
        .map(Vec::len)
        .collect()
}

fn formation_slot_rows(formation: &str) -> Vec<Vec<Position>> {
    // A formation that does not parse is 4-4-2: old saves may hold one, and the lineup must
    // still be laid out. New ones are refused where they are set (`parse_formation`).
    let parts = parse_formation(formation).unwrap_or_else(|| vec![4, 4, 2]);

    match parts.as_slice() {
        [defenders, midfielders, forwards] => vec![
            vec![Position::Goalkeeper],
            defender_line(*defenders),
            midfield_line(*midfielders),
            forward_line(*forwards),
        ],
        [defenders, deep_midfielders, attacking_midfielders, forwards] => vec![
            vec![Position::Goalkeeper],
            defender_line(*defenders),
            deep_midfield_line(*deep_midfielders),
            attacking_midfield_line(*attacking_midfielders),
            forward_line(*forwards),
        ],
        // `parse_formation` yields three or four lines, so this is not reached.
        _ => Vec::new(),
    }
}

pub fn natural_ovr(player: &Player) -> f64 {
    let natural_position = primary_position(player);
    ovr_for_position(player, &natural_position)
}

/// The whole-number rating `attributes` give the player at his natural position: his `ovr` when
/// they are his own, and the figure a scout's report rates him at when they are the report's
/// snapshot (`player_knowledge`). One rounding for both, so the two can be compared.
pub(crate) fn natural_rating_from(player: &Player, attributes: &PlayerAttributes) -> u8 {
    ovr_from_attributes(attributes, &primary_position(player)).round() as u8
}

pub fn ovr_for_position(player: &Player, position: &Position) -> f64 {
    ovr_from_attributes(&player.attributes, position)
}

/// Position-weighted rating for a bare attribute block.
///
/// The same maths as [`ovr_for_position`], reachable before a [`Player`] has
/// been assembled — world generation needs it to size market value and wage,
/// which previously used a flat average of eleven outfield attributes. That
/// average excluded `handling`, `reflexes` and `aerial` entirely, so keepers
/// were priced as if their actual craft did not exist.
///
/// `position` may be a legacy bucket (`Defender`/`Midfielder`/`Forward`); it is
/// canonicalised before scoring.
pub fn ovr_from_attributes(attributes: &PlayerAttributes, position: &Position) -> f64 {
    let canonical = canonical_position(position);
    let base = weighted_score(attributes, &canonical);
    let penalty = critical_penalty(attributes, &canonical);
    (base - penalty).clamp(1.0, 99.0)
}

/// Condition-free positional fit for a formation slot: ovr-for-position minus
/// compatibility and footedness penalties, floored at 1.0. This is the
/// `effective_rating_for_assignment` value BEFORE the condition multiplier —
/// used by AI load-management so a tired starter and a fresh alternative are
/// compared on quality alone (condition is weighed separately by the caller).
pub fn positional_fit_for_assignment(player: &Player, slot_position: &Position) -> f64 {
    let canonical_slot = canonical_position(slot_position);
    let base = ovr_for_position(player, &canonical_slot);
    let compatibility_penalty = compatibility_penalty(player, &canonical_slot);
    let foot_penalty = footedness_penalty(player, &canonical_slot);
    (base - compatibility_penalty - foot_penalty).max(1.0)
}

pub fn effective_rating_for_assignment(player: &Player, slot_position: &Position) -> f64 {
    positional_fit_for_assignment(player, slot_position) * (player.condition as f64 / 100.0)
}

fn defender_line(count: usize) -> Vec<Position> {
    match count {
        3 => vec![
            Position::CenterBack,
            Position::CenterBack,
            Position::CenterBack,
        ],
        4 => vec![
            Position::LeftBack,
            Position::CenterBack,
            Position::CenterBack,
            Position::RightBack,
        ],
        5 => vec![
            Position::LeftWingBack,
            Position::CenterBack,
            Position::CenterBack,
            Position::CenterBack,
            Position::RightWingBack,
        ],
        _ => vec![Position::CenterBack; count],
    }
}

fn midfield_line(count: usize) -> Vec<Position> {
    match count {
        2 => vec![Position::CentralMidfielder, Position::CentralMidfielder],
        3 => vec![
            Position::DefensiveMidfielder,
            Position::CentralMidfielder,
            Position::AttackingMidfielder,
        ],
        4 => vec![
            Position::LeftMidfielder,
            Position::CentralMidfielder,
            Position::CentralMidfielder,
            Position::RightMidfielder,
        ],
        5 => vec![
            Position::LeftMidfielder,
            Position::DefensiveMidfielder,
            Position::CentralMidfielder,
            Position::AttackingMidfielder,
            Position::RightMidfielder,
        ],
        _ => vec![Position::CentralMidfielder; count],
    }
}

fn deep_midfield_line(count: usize) -> Vec<Position> {
    match count {
        1 => vec![Position::DefensiveMidfielder],
        2 => vec![Position::DefensiveMidfielder, Position::CentralMidfielder],
        _ => vec![Position::DefensiveMidfielder; count],
    }
}

fn attacking_midfield_line(count: usize) -> Vec<Position> {
    match count {
        1 => vec![Position::AttackingMidfielder],
        2 => vec![Position::AttackingMidfielder, Position::AttackingMidfielder],
        3 => vec![
            Position::LeftMidfielder,
            Position::AttackingMidfielder,
            Position::RightMidfielder,
        ],
        _ => vec![Position::AttackingMidfielder; count],
    }
}

fn forward_line(count: usize) -> Vec<Position> {
    match count {
        1 => vec![Position::Striker],
        2 => vec![Position::Striker, Position::Striker],
        3 => vec![
            Position::LeftWinger,
            Position::Striker,
            Position::RightWinger,
        ],
        _ => vec![Position::Striker; count],
    }
}

/// His natural position, granular: `natural_position`, or the coarse `position` for a player still
/// on a legacy bucket. `pub(crate)` for the position ratings (`crate::position_ratings`).
pub(crate) fn primary_position(player: &Player) -> Position {
    let preferred = if player.natural_position.is_legacy_bucket() {
        player.position.clone()
    } else {
        player.natural_position.clone()
    };

    canonical_position(&preferred)
}

/// A legacy bucket as the granular position it is scored as; any other position as it is.
/// `pub(crate)` for the position ratings (`crate::position_ratings`).
pub(crate) fn canonical_position(position: &Position) -> Position {
    match position {
        Position::Goalkeeper => Position::Goalkeeper,
        Position::Defender => Position::CenterBack,
        Position::Midfielder => Position::CentralMidfielder,
        Position::Forward => Position::Striker,
        granular => granular.clone(),
    }
}

/// How far a granular `slot_position` is from what a player plays: his own position, one of his
/// alternates, another position in the same line, or another line. The AI's selection penalty
/// (`compatibility_penalty`) and the screens' words (`familiarity`) both read it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PositionStep {
    Natural,
    Alternate,
    SameLine,
    OtherLine,
}

fn position_step(player: &Player, slot_position: &Position) -> PositionStep {
    let primary = primary_position(player);
    if &primary == slot_position {
        return PositionStep::Natural;
    }
    let is_alternate = player
        .alternate_positions
        .iter()
        .map(canonical_position)
        .any(|position| &position == slot_position);
    if is_alternate {
        PositionStep::Alternate
    } else if primary.to_group_position() == slot_position.to_group_position()
        || is_flank_partner(&primary, slot_position)
    {
        PositionStep::SameLine
    } else {
        PositionStep::OtherLine
    }
}

/// A winger and the wide midfielder on his side play the same flank, one line apart, so the step
/// between them is priced and named like a step within a line. Only familiarity reads this: the
/// winger still counts in the forward line (`to_group_position`).
fn is_flank_partner(primary: &Position, slot_position: &Position) -> bool {
    matches!(
        (primary, slot_position),
        (Position::RightWinger, Position::RightMidfielder)
            | (Position::RightMidfielder, Position::RightWinger)
            | (Position::LeftWinger, Position::LeftMidfielder)
            | (Position::LeftMidfielder, Position::LeftWinger)
    )
}

fn compatibility_penalty(player: &Player, slot_position: &Position) -> f64 {
    match position_step(player, slot_position) {
        PositionStep::Natural => 0.0,
        PositionStep::Alternate => 4.0,
        PositionStep::SameLine => 8.0,
        PositionStep::OtherLine => 14.0,
    }
}

/// How a player stands at a position, in the screens' three words: his natural position, one he
/// can play (an alternate, or another position in his own line), or out of position. Never a
/// verdict on how well he would do there (maintainer, 21 Oct): the rating says that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum Familiarity {
    Natural,
    CanPlay,
    OutOfPosition,
}

/// `player`'s familiarity with `position` (a legacy bucket is read as its granular position).
pub fn familiarity(player: &Player, position: &Position) -> Familiarity {
    match position_step(player, &canonical_position(position)) {
        PositionStep::Natural => Familiarity::Natural,
        PositionStep::Alternate | PositionStep::SameLine => Familiarity::CanPlay,
        PositionStep::OtherLine => Familiarity::OutOfPosition,
    }
}

fn footedness_penalty(player: &Player, slot_position: &Position) -> f64 {
    let Some(required_side) = slot_side(slot_position) else {
        return 0.0;
    };

    match (player.footedness, required_side) {
        (Footedness::Both, _) => 0.0,
        (Footedness::Left, Side::Left) | (Footedness::Right, Side::Right) => 0.0,
        _ => (10_i32 - (player.weak_foot.clamp(WEAK_FOOT_MIN, WEAK_FOOT_MAX) as i32 * 2)).max(0)
            as f64,
    }
}

// How much of a position's rating each attribute is worth, in percent: the one table the rating
// (`weighted_score`) is read from and the profile shows (`position_weights`). Each adds up to 100.
const GOALKEEPER: [(AttributeKey, u8); 7] = [
    (AttributeKey::Handling, 28),
    (AttributeKey::Reflexes, 28),
    (AttributeKey::Aerial, 14),
    (AttributeKey::Positioning, 10),
    (AttributeKey::Decisions, 10),
    (AttributeKey::Composure, 5),
    (AttributeKey::Strength, 5),
];

const FULL_BACK: [(AttributeKey, u8); 8] = [
    (AttributeKey::Pace, 18),
    (AttributeKey::Stamina, 16),
    (AttributeKey::Tackling, 17),
    (AttributeKey::Defending, 16),
    (AttributeKey::Positioning, 12),
    (AttributeKey::Passing, 10),
    (AttributeKey::Dribbling, 6),
    (AttributeKey::Decisions, 5),
];

const CENTRE_BACK: [(AttributeKey, u8); 7] = [
    (AttributeKey::Defending, 24),
    (AttributeKey::Tackling, 18),
    (AttributeKey::Positioning, 18),
    (AttributeKey::Strength, 14),
    (AttributeKey::Aerial, 12),
    (AttributeKey::Decisions, 8),
    (AttributeKey::Composure, 6),
];

const WING_BACK: [(AttributeKey, u8); 8] = [
    (AttributeKey::Pace, 18),
    (AttributeKey::Stamina, 18),
    (AttributeKey::Tackling, 14),
    (AttributeKey::Defending, 12),
    (AttributeKey::Passing, 13),
    (AttributeKey::Dribbling, 11),
    (AttributeKey::Vision, 7),
    (AttributeKey::Decisions, 7),
];

const DEFENSIVE_MIDFIELD: [(AttributeKey, u8); 8] = [
    (AttributeKey::Tackling, 18),
    (AttributeKey::Positioning, 18),
    (AttributeKey::Decisions, 16),
    (AttributeKey::Passing, 14),
    (AttributeKey::Defending, 12),
    (AttributeKey::Stamina, 10),
    (AttributeKey::Vision, 7),
    (AttributeKey::Strength, 5),
];

const CENTRAL_MIDFIELD: [(AttributeKey, u8); 8] = [
    (AttributeKey::Passing, 20),
    (AttributeKey::Vision, 16),
    (AttributeKey::Decisions, 16),
    (AttributeKey::Stamina, 12),
    (AttributeKey::Dribbling, 10),
    (AttributeKey::Positioning, 9),
    (AttributeKey::Teamwork, 9),
    (AttributeKey::Tackling, 8),
];

const ATTACKING_MIDFIELD: [(AttributeKey, u8); 8] = [
    (AttributeKey::Vision, 20),
    (AttributeKey::Passing, 18),
    (AttributeKey::Dribbling, 16),
    (AttributeKey::Decisions, 14),
    (AttributeKey::Shooting, 10),
    (AttributeKey::Positioning, 8),
    (AttributeKey::Composure, 8),
    (AttributeKey::Pace, 6),
];

const WIDE_MIDFIELD: [(AttributeKey, u8); 8] = [
    (AttributeKey::Pace, 17),
    (AttributeKey::Stamina, 16),
    (AttributeKey::Passing, 15),
    (AttributeKey::Dribbling, 14),
    (AttributeKey::Vision, 10),
    (AttributeKey::Decisions, 10),
    (AttributeKey::Positioning, 10),
    (AttributeKey::Tackling, 8),
];

const WINGER: [(AttributeKey, u8); 8] = [
    (AttributeKey::Pace, 22),
    (AttributeKey::Dribbling, 22),
    (AttributeKey::Passing, 14),
    (AttributeKey::Shooting, 12),
    (AttributeKey::Vision, 10),
    (AttributeKey::Decisions, 8),
    (AttributeKey::Positioning, 6),
    (AttributeKey::Stamina, 6),
];

const STRIKER: [(AttributeKey, u8); 8] = [
    (AttributeKey::Shooting, 26),
    (AttributeKey::Positioning, 18),
    (AttributeKey::Decisions, 14),
    (AttributeKey::Pace, 12),
    (AttributeKey::Dribbling, 10),
    (AttributeKey::Strength, 8),
    (AttributeKey::Composure, 8),
    (AttributeKey::Aerial, 4),
];

/// What the game weighs at `position`, attribute by attribute, in percent and summing to 100: the
/// table `ovr_from_attributes` rates a player there by, so what a screen shows of it is what the
/// rating is built from. A legacy bucket reads as its granular position, as `canonical_position`
/// maps it.
pub fn position_weights(position: &Position) -> &'static [(AttributeKey, u8)] {
    match position {
        Position::Goalkeeper => &GOALKEEPER,
        Position::RightBack | Position::LeftBack => &FULL_BACK,
        Position::CenterBack | Position::Defender => &CENTRE_BACK,
        Position::RightWingBack | Position::LeftWingBack => &WING_BACK,
        Position::DefensiveMidfielder => &DEFENSIVE_MIDFIELD,
        Position::CentralMidfielder | Position::Midfielder => &CENTRAL_MIDFIELD,
        Position::AttackingMidfielder => &ATTACKING_MIDFIELD,
        Position::RightMidfielder | Position::LeftMidfielder => &WIDE_MIDFIELD,
        Position::RightWinger | Position::LeftWinger => &WINGER,
        Position::Striker | Position::Forward => &STRIKER,
    }
}

/// How much an attribute counts at a position, in three steps, from its weight there: 3 for 16 percent
/// and more, 2 for 8 to 15, 1 for anything else the position weighs, 0 for an attribute it does not
/// weigh. The one place the steps are cut: the profile's weight dots read this and never cut the
/// percentages themselves.
pub(crate) fn weight_importance(weight: u8) -> u8 {
    match weight {
        0 => 0,
        1..=7 => 1,
        8..=15 => 2,
        _ => 3,
    }
}

fn weighted_score(attrs: &PlayerAttributes, position: &Position) -> f64 {
    position_weights(position)
        .iter()
        .map(|(key, weight)| key.value_in(attrs) as f64 * *weight as f64)
        .sum::<f64>()
        / 100.0
}

/// The three attributes a player in `position` cannot do without: a weakness in any of them costs
/// him rating there, however good the rest are (`critical_penalty`), and the profile names them
/// beside his rating at the position. One list for both. A legacy bucket reads as its granular
/// position (`canonical_position`).
pub fn key_attributes(position: &Position) -> [AttributeKey; 3] {
    use AttributeKey::{
        Decisions, Defending, Dribbling, Handling, Pace, Passing, Positioning, Reflexes, Shooting,
        Stamina, Tackling, Vision,
    };
    match position {
        Position::Goalkeeper => [Handling, Reflexes, Positioning],
        Position::RightBack | Position::LeftBack => [Tackling, Defending, Positioning],
        Position::CenterBack | Position::Defender => [Defending, Tackling, Positioning],
        Position::RightWingBack | Position::LeftWingBack => [Pace, Stamina, Tackling],
        Position::DefensiveMidfielder => [Tackling, Positioning, Passing],
        Position::CentralMidfielder | Position::Midfielder => [Passing, Vision, Decisions],
        Position::AttackingMidfielder => [Vision, Passing, Dribbling],
        Position::RightMidfielder | Position::LeftMidfielder => [Pace, Passing, Stamina],
        Position::RightWinger | Position::LeftWinger => [Pace, Dribbling, Passing],
        Position::Striker | Position::Forward => [Shooting, Positioning, Decisions],
    }
}

fn critical_penalty(attrs: &PlayerAttributes, position: &Position) -> f64 {
    // An outfield bucket is never scored here (`ovr_from_attributes` canonicalises first); it has
    // always carried no penalty. Not `is_legacy_bucket`: it counts the goalkeeper too, on purpose (see
    // its doc).
    if matches!(
        position,
        Position::Defender | Position::Midfielder | Position::Forward
    ) {
        return 0.0;
    }
    let critical_min = key_attributes(position)
        .iter()
        .map(|key| key.value_in(attrs))
        .min()
        .unwrap_or(u8::MAX);

    if critical_min >= 45 {
        0.0
    } else {
        (45 - critical_min) as f64 * 0.6
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

fn slot_side(position: &Position) -> Option<Side> {
    match position {
        Position::LeftBack
        | Position::LeftWingBack
        | Position::LeftMidfielder
        | Position::LeftWinger => Some(Side::Left),
        Position::RightBack
        | Position::RightWingBack
        | Position::RightMidfielder
        | Position::RightWinger => Some(Side::Right),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- Characterization: key attributes and familiarity keep the penalties as they were ---

    /// `critical_penalty` before its key attributes became `key_attributes`, kept verbatim as the
    /// oracle the refactor is held to.
    fn critical_penalty_before(attrs: &PlayerAttributes, position: &Position) -> f64 {
        let critical_min = match position {
            Position::Goalkeeper => attrs.handling.min(attrs.reflexes).min(attrs.positioning),
            Position::RightBack | Position::LeftBack => {
                attrs.tackling.min(attrs.defending).min(attrs.positioning)
            }
            Position::CenterBack => attrs.defending.min(attrs.tackling).min(attrs.positioning),
            Position::RightWingBack | Position::LeftWingBack => {
                attrs.pace.min(attrs.stamina).min(attrs.tackling)
            }
            Position::DefensiveMidfielder => {
                attrs.tackling.min(attrs.positioning).min(attrs.passing)
            }
            Position::CentralMidfielder => attrs.passing.min(attrs.vision).min(attrs.decisions),
            Position::AttackingMidfielder => attrs.vision.min(attrs.passing).min(attrs.dribbling),
            Position::RightMidfielder | Position::LeftMidfielder => {
                attrs.pace.min(attrs.passing).min(attrs.stamina)
            }
            Position::RightWinger | Position::LeftWinger => {
                attrs.pace.min(attrs.dribbling).min(attrs.passing)
            }
            Position::Striker => attrs.shooting.min(attrs.positioning).min(attrs.decisions),
            Position::Defender | Position::Midfielder | Position::Forward => 50,
        };
        if critical_min >= 45 {
            0.0
        } else {
            (45 - critical_min) as f64 * 0.6
        }
    }

    /// `compatibility_penalty` before its steps became `position_step`, kept verbatim.
    fn compatibility_penalty_before(player: &Player, slot_position: &Position) -> f64 {
        let primary = primary_position(player);
        if &primary == slot_position {
            return 0.0;
        }
        let alternates = player
            .alternate_positions
            .iter()
            .map(canonical_position)
            .collect::<Vec<_>>();
        if alternates.iter().any(|position| position == slot_position) {
            4.0
        } else if primary.to_group_position() == slot_position.to_group_position() {
            8.0
        } else {
            14.0
        }
    }

    /// Attribute blocks that reach every branch: all fine, all weak, one key attribute weak at a
    /// time, two key attributes tied at the minimum, and an irregular block.
    fn characterization_blocks() -> Vec<PlayerAttributes> {
        use crate::test_support::uniform_attributes as uniform;
        // One attribute set by name, through the block's own field names.
        fn with(attrs: PlayerAttributes, key: AttributeKey, value: u8) -> PlayerAttributes {
            let mut json = serde_json::to_value(attrs).unwrap();
            json[serde_json::to_value(key).unwrap().as_str().unwrap()] = value.into();
            serde_json::from_value(json).unwrap()
        }
        let mut blocks = vec![uniform(70), uniform(30), uniform(45), uniform(44)];
        for key in AttributeKey::ALL {
            blocks.push(with(uniform(70), key, 20));
        }
        // Two attributes tied at the minimum, in every pair that some position counts as key.
        for position in Position::ALL {
            let [first, second, _] = key_attributes(&position);
            blocks.push(with(with(uniform(70), first, 31), second, 31));
        }
        let mut irregular = uniform(55);
        for (index, key) in AttributeKey::ALL.iter().enumerate() {
            irregular = with(irregular, *key, 25 + (index as u8 * 7) % 60);
        }
        blocks.push(irregular);
        blocks
    }

    /// Given every position and attribute blocks that reach every branch of the penalty, a tie at
    ///       the minimum included
    /// When the critical penalty is read through `key_attributes`
    /// Then it is what it was before, and so is every rating built on it
    #[test]
    fn the_critical_penalty_is_unchanged_by_naming_its_key_attributes() {
        for attrs in characterization_blocks() {
            for position in Position::ALL {
                assert_eq!(
                    critical_penalty(&attrs, &position),
                    critical_penalty_before(&attrs, &position),
                    "{position:?} {attrs:?}"
                );
            }
        }
    }

    /// Given a centre back who can also play right back, a right back with no alternates, and a
    ///       legacy-bucket midfielder
    /// When the selection penalty is read at every position through `position_step`
    /// Then it is what it was before
    #[test]
    fn the_selection_penalty_is_unchanged_by_naming_its_steps() {
        let mut centre_back = make_player(Position::CenterBack);
        centre_back.natural_position = Position::CenterBack;
        centre_back.alternate_positions = vec![Position::RightBack];
        let mut right_back = make_player(Position::RightBack);
        right_back.natural_position = Position::RightBack;
        let bucket = make_player(Position::Midfielder);
        for player in [&centre_back, &right_back, &bucket] {
            for position in Position::ALL {
                let slot = canonical_position(&position);
                assert_eq!(
                    compatibility_penalty(player, &slot),
                    compatibility_penalty_before(player, &slot),
                    "{:?} at {slot:?}",
                    player.natural_position
                );
            }
        }
    }

    /// The average the old inline weights were read through, kept for the oracle below.
    fn weighted_average(values: &[(u8, i32)]) -> f64 {
        values
            .iter()
            .map(|(value, weight)| *value as f64 * *weight as f64)
            .sum::<f64>()
            / 100.0
    }

    /// `weighted_score` before its weights became `position_weights`, kept verbatim as the oracle
    /// the refactor is held to.
    fn weighted_score_before(attrs: &PlayerAttributes, position: &Position) -> f64 {
        match position {
            Position::Goalkeeper => weighted_average(&[
                (attrs.handling, 28),
                (attrs.reflexes, 28),
                (attrs.aerial, 14),
                (attrs.positioning, 10),
                (attrs.decisions, 10),
                (attrs.composure, 5),
                (attrs.strength, 5),
            ]),
            Position::RightBack | Position::LeftBack => weighted_average(&[
                (attrs.pace, 18),
                (attrs.stamina, 16),
                (attrs.tackling, 17),
                (attrs.defending, 16),
                (attrs.positioning, 12),
                (attrs.passing, 10),
                (attrs.dribbling, 6),
                (attrs.decisions, 5),
            ]),
            Position::CenterBack => weighted_average(&[
                (attrs.defending, 24),
                (attrs.tackling, 18),
                (attrs.positioning, 18),
                (attrs.strength, 14),
                (attrs.aerial, 12),
                (attrs.decisions, 8),
                (attrs.composure, 6),
            ]),
            Position::RightWingBack | Position::LeftWingBack => weighted_average(&[
                (attrs.pace, 18),
                (attrs.stamina, 18),
                (attrs.tackling, 14),
                (attrs.defending, 12),
                (attrs.passing, 13),
                (attrs.dribbling, 11),
                (attrs.vision, 7),
                (attrs.decisions, 7),
            ]),
            Position::DefensiveMidfielder => weighted_average(&[
                (attrs.tackling, 18),
                (attrs.positioning, 18),
                (attrs.decisions, 16),
                (attrs.passing, 14),
                (attrs.defending, 12),
                (attrs.stamina, 10),
                (attrs.vision, 7),
                (attrs.strength, 5),
            ]),
            Position::CentralMidfielder => weighted_average(&[
                (attrs.passing, 20),
                (attrs.vision, 16),
                (attrs.decisions, 16),
                (attrs.stamina, 12),
                (attrs.dribbling, 10),
                (attrs.positioning, 9),
                (attrs.teamwork, 9),
                (attrs.tackling, 8),
            ]),
            Position::AttackingMidfielder => weighted_average(&[
                (attrs.vision, 20),
                (attrs.passing, 18),
                (attrs.dribbling, 16),
                (attrs.decisions, 14),
                (attrs.shooting, 10),
                (attrs.positioning, 8),
                (attrs.composure, 8),
                (attrs.pace, 6),
            ]),
            Position::RightMidfielder | Position::LeftMidfielder => weighted_average(&[
                (attrs.pace, 17),
                (attrs.stamina, 16),
                (attrs.passing, 15),
                (attrs.dribbling, 14),
                (attrs.vision, 10),
                (attrs.decisions, 10),
                (attrs.positioning, 10),
                (attrs.tackling, 8),
            ]),
            Position::RightWinger | Position::LeftWinger => weighted_average(&[
                (attrs.pace, 22),
                (attrs.dribbling, 22),
                (attrs.passing, 14),
                (attrs.shooting, 12),
                (attrs.vision, 10),
                (attrs.decisions, 8),
                (attrs.positioning, 6),
                (attrs.stamina, 6),
            ]),
            Position::Striker => weighted_average(&[
                (attrs.shooting, 26),
                (attrs.positioning, 18),
                (attrs.decisions, 14),
                (attrs.pace, 12),
                (attrs.dribbling, 10),
                (attrs.strength, 8),
                (attrs.composure, 8),
                (attrs.aerial, 4),
            ]),
            Position::Defender | Position::Midfielder | Position::Forward => unreachable!(),
        }
    }

    /// Given every granular position and attribute blocks that reach every branch of the penalty
    /// When the weighted score is read through `position_weights`
    /// Then it is what it was before, to the last bit, so no rating in the game moves
    #[test]
    fn the_weighted_score_is_unchanged_by_reading_its_weights_from_a_table() {
        for attrs in characterization_blocks() {
            for position in Position::ALL {
                if matches!(
                    position,
                    Position::Defender | Position::Midfielder | Position::Forward
                ) {
                    continue;
                }
                assert_eq!(
                    weighted_score(&attrs, &position),
                    weighted_score_before(&attrs, &position),
                    "{position:?} {attrs:?}"
                );
            }
        }
    }

    /// Given every position, the legacy buckets included
    /// When the attributes it weighs are read
    /// Then each is named once, with a weight, and the weights add up to 100: the score divides
    ///      by 100, so a table that does not add up would rate every player there too high or low
    #[test]
    fn every_position_weighs_each_attribute_once_and_the_weights_add_up_to_a_hundred() {
        for position in Position::ALL {
            let weights = position_weights(&position);
            let mut keys: Vec<_> = weights.iter().map(|(key, _)| *key).collect();
            keys.sort_by_key(|key| format!("{key:?}"));
            keys.dedup();
            assert_eq!(
                keys.len(),
                weights.len(),
                "{position:?} repeats an attribute"
            );
            assert!(
                weights.iter().all(|(_, weight)| *weight > 0),
                "{position:?}"
            );
            assert_eq!(
                weights
                    .iter()
                    .map(|(_, weight)| u32::from(*weight))
                    .sum::<u32>(),
                100,
                "{position:?}"
            );
        }
    }

    /// Given every position
    /// When its three key attributes (the ones whose weakness costs rating) are read against what
    ///      it weighs
    /// Then each is one the position weighs: the two lists cannot disagree about what matters
    #[test]
    fn a_positions_key_attributes_are_among_the_attributes_it_weighs() {
        for position in Position::ALL {
            let weighed: Vec<_> = position_weights(&position)
                .iter()
                .map(|(key, _)| *key)
                .collect();
            for key in key_attributes(&position) {
                assert!(
                    weighed.contains(&key),
                    "{position:?} does not weigh its key {key:?}"
                );
            }
        }
    }

    /// Given weights across the range the tables hold (4 to 28 percent), and one the position does
    ///       not weigh
    /// When each is turned into an importance
    /// Then 16 and more is 3, 8 to 15 is 2, 1 to 7 is 1 and none is 0: the one place the three
    ///      steps are cut, which the profile's weight dots read and never recompute
    #[test]
    fn a_weight_is_one_to_three_in_importance_and_none_is_zero() {
        assert_eq!(weight_importance(28), 3);
        assert_eq!(weight_importance(16), 3);
        assert_eq!(weight_importance(15), 2);
        assert_eq!(weight_importance(8), 2);
        assert_eq!(weight_importance(7), 1);
        assert_eq!(weight_importance(4), 1);
        assert_eq!(weight_importance(1), 1);
        assert_eq!(weight_importance(0), 0);
    }

    /// Given every position
    /// When the importance of each attribute it weighs is read
    /// Then the heaviest attribute of a position is always 3 and none is 0: a position's table has
    ///      something that matters most
    #[test]
    fn every_position_has_a_most_important_attribute_and_weighs_nothing_at_zero() {
        for position in Position::ALL {
            let weights = position_weights(&position);
            let heaviest = weights.iter().map(|(_, weight)| *weight).max().unwrap();
            assert_eq!(weight_importance(heaviest), 3, "{position:?}");
            assert!(
                weights
                    .iter()
                    .all(|(_, weight)| weight_importance(*weight) >= 1),
                "{position:?}"
            );
        }
    }

    /// Given a legacy bucket (Defender, Midfielder, Forward)
    /// When its weights are read
    /// Then they are those of the granular position it reads as, as its key attributes are
    #[test]
    fn a_legacy_bucket_weighs_what_its_granular_position_does() {
        for bucket in [Position::Defender, Position::Midfielder, Position::Forward] {
            assert_eq!(
                position_weights(&bucket),
                position_weights(&canonical_position(&bucket)),
                "{bucket:?}"
            );
        }
    }

    /// Given a centre back who can also play right back
    /// When his familiarity with centre back, right back, left back and striker is read
    /// Then it is natural, can play (an alternate), can play (his own line) and out of position
    #[test]
    fn familiarity_reads_natural_alternate_line_and_out_of_position() {
        let mut player = make_player(Position::CenterBack);
        player.natural_position = Position::CenterBack;
        player.alternate_positions = vec![Position::RightBack];

        assert_eq!(
            familiarity(&player, &Position::CenterBack),
            Familiarity::Natural
        );
        assert_eq!(
            familiarity(&player, &Position::RightBack),
            Familiarity::CanPlay
        );
        assert_eq!(
            familiarity(&player, &Position::LeftBack),
            Familiarity::CanPlay
        );
        assert_eq!(
            familiarity(&player, &Position::Striker),
            Familiarity::OutOfPosition
        );
    }

    /// A player whose natural position is `natural`, with no alternates.
    fn natural_at(natural: Position) -> Player {
        let mut player = make_player(natural.clone());
        player.natural_position = natural;
        player
    }

    /// Given a natural right winger, left winger, right midfielder and left midfielder
    /// When each is read at the wide position on his own flank in the other line
    /// Then each can play it: a winger and the wide midfielder on his side play the same flank
    #[test]
    fn a_winger_can_play_wide_midfield_on_his_own_flank() {
        let flank_pairs = [
            (Position::RightWinger, Position::RightMidfielder),
            (Position::RightMidfielder, Position::RightWinger),
            (Position::LeftWinger, Position::LeftMidfielder),
            (Position::LeftMidfielder, Position::LeftWinger),
        ];
        for (natural, slot) in flank_pairs {
            assert_eq!(
                familiarity(&natural_at(natural.clone()), &slot),
                Familiarity::CanPlay,
                "a natural {natural:?} at {slot:?}"
            );
        }
    }

    /// Given a natural right winger
    /// When he is read at left midfield, the other flank in the other line
    /// Then he is out of position: only his own flank's wide midfield is one step away
    #[test]
    fn a_winger_at_wide_midfield_on_the_other_flank_is_out_of_position() {
        assert_eq!(
            familiarity(
                &natural_at(Position::RightWinger),
                &Position::LeftMidfielder
            ),
            Familiarity::OutOfPosition
        );
    }

    /// Given a natural right winger
    /// When the lineup choice prices him at right midfield
    /// Then it charges a step within a line (8), not another line (14): the AI and the screens
    ///      read the one table
    #[test]
    fn the_ai_prices_a_winger_at_wide_midfield_as_a_step_within_a_line() {
        assert_eq!(
            compatibility_penalty(
                &natural_at(Position::RightWinger),
                &Position::RightMidfielder
            ),
            8.0
        );
    }

    /// Given a natural right winger and a natural right midfielder
    /// When their lines are read
    /// Then the winger is still a forward and the midfielder a midfielder: the flank step changes
    ///      familiarity only, never which line a player counts in
    #[test]
    fn a_winger_still_counts_in_the_forward_line() {
        assert_eq!(Position::RightWinger.to_group_position(), Position::Forward);
        assert_eq!(
            Position::RightMidfielder.to_group_position(),
            Position::Midfielder
        );
    }

    /// Where the screens' copy of this grid lives: the frontend reads it to check that the
    /// helpers it still has for the squad and tactics tones grade a player the way `familiarity`
    /// does, until those helpers are replaced by the backend's answer.
    const FAMILIARITY_FIXTURE: &str = "src/components/squad/familiarity.generated.json";

    /// The players the fixture grades: every position as a natural position, each with no
    /// alternate, a right back as his alternate and a striker as his alternate, and a few legacy
    /// buckets (the old coarse natural position, with a granular `position` or without), and a
    /// natural goalkeeper whose `position` says otherwise (`is_legacy_bucket` counts the goalkeeper
    /// among the buckets, so the backend reads his `position`).
    fn familiarity_fixture_players() -> Vec<Player> {
        let mut players = Vec::new();
        for natural in Position::ALL {
            let alternates: [Vec<Position>; 3] =
                [vec![], vec![Position::RightBack], vec![Position::Striker]];
            for alternate_positions in alternates {
                if alternate_positions.contains(&natural) {
                    continue;
                }
                let mut player = make_player(natural.clone());
                player.natural_position = natural.clone();
                player.alternate_positions = alternate_positions;
                players.push(player);
            }
        }
        for (position, natural) in [
            (Position::LeftBack, Position::Defender),
            (Position::DefensiveMidfielder, Position::Midfielder),
            (Position::RightWinger, Position::Forward),
            (Position::CenterBack, Position::Goalkeeper),
        ] {
            let mut player = make_player(position);
            player.natural_position = natural;
            players.push(player);
        }
        players
    }

    /// Given the same players and slots
    /// When the selection penalty (what the lineup choice and the team rating subtract for playing a
    ///      player out of his position) is set beside `familiarity`
    /// Then no penalty is natural, the alternate and same-line penalties are can play, and the
    ///      other-line penalty is out of position: the screens' words are the penalties' bands
    #[test]
    fn familiarity_is_the_band_of_the_selection_penalty() {
        for player in familiarity_fixture_players() {
            for slot in Position::ALL {
                let canonical = canonical_position(&slot);
                let penalty = compatibility_penalty(&player, &canonical);
                let expected = if penalty == 0.0 {
                    Familiarity::Natural
                } else if penalty == 14.0 {
                    Familiarity::OutOfPosition
                } else {
                    Familiarity::CanPlay
                };
                assert_eq!(
                    familiarity(&player, &slot),
                    expected,
                    "{:?} (alternates {:?}) at {slot:?}: penalty {penalty}",
                    player.natural_position,
                    player.alternate_positions,
                );
            }
        }
    }

    /// Given every position as a natural position (with and without an alternate) and every
    ///       position as a slot
    /// When `familiarity` is read for each pair
    /// Then it is exactly what the frontend's fixture records
    ///
    /// Regenerate with:
    ///   OFM_UPDATE_FAMILIARITY_FIXTURE=1 cargo test --manifest-path src-tauri/Cargo.toml -p ofm_core --lib the_familiarity_fixture
    #[test]
    fn the_familiarity_fixture_is_what_the_backend_says() {
        let rows: Vec<serde_json::Value> = familiarity_fixture_players()
            .iter()
            .map(|player| {
                let mut by_slot = serde_json::Map::new();
                for slot in Position::ALL {
                    by_slot.insert(
                        serde_json::to_value(&slot)
                            .map(|v| v.as_str().unwrap_or_default().to_string())
                            .expect("a position serializes"),
                        serde_json::to_value(familiarity(player, &slot))
                            .expect("a familiarity serializes"),
                    );
                }
                serde_json::json!({
                    "position": player.position,
                    "natural_position": player.natural_position,
                    "alternate_positions": player.alternate_positions,
                    "familiarity": by_slot,
                })
            })
            .collect();
        let rendered = format!(
            "{}\n",
            serde_json::to_string_pretty(&rows).expect("the fixture serializes")
        );
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../")
            .join(FAMILIARITY_FIXTURE);

        if std::env::var("OFM_UPDATE_FAMILIARITY_FIXTURE").is_ok() {
            std::fs::create_dir_all(path.parent().expect("has a parent")).ok();
            std::fs::write(&path, &rendered).expect("the fixture is writable");
            return;
        }

        let on_disk = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!(
                "cannot read {} ({e}). Regenerate with \
                 OFM_UPDATE_FAMILIARITY_FIXTURE=1 cargo test --manifest-path src-tauri/Cargo.toml -p ofm_core --lib the_familiarity_fixture",
                path.display()
            )
        });
        assert_eq!(
            on_disk.trim(),
            rendered.trim(),
            "familiarity changed but {FAMILIARITY_FIXTURE} is stale. Regenerate with \
             OFM_UPDATE_FAMILIARITY_FIXTURE=1 cargo test --manifest-path src-tauri/Cargo.toml -p ofm_core --lib the_familiarity_fixture, \
             then check the frontend's parity test."
        );
    }

    /// A specialist keeper: elite at keeping, poor at everything an outfielder
    /// does. The flat attribute average buries him; the weighted OVR does not.
    fn make_specialist_keeper() -> Player {
        let mut player = make_player(Position::Goalkeeper);
        player.natural_position = Position::Goalkeeper;
        let a = &mut player.attributes;
        a.handling = 87;
        a.reflexes = 90;
        a.aerial = 83;
        a.positioning = 88;
        a.decisions = 84;
        a.composure = 88;
        a.strength = 74;
        // Irrelevant to keeping, and low — exactly what a flat average punishes.
        a.shooting = 20;
        a.tackling = 30;
        a.dribbling = 30;
        a.defending = 55;
        a.pace = 58;
        a.passing = 58;
        a.stamina = 70;
        a.vision = 68;
        player
    }

    #[test]
    fn ovr_from_attributes_matches_the_player_level_rating() {
        let keeper = make_specialist_keeper();

        let direct = ovr_from_attributes(&keeper.attributes, &Position::Goalkeeper);

        assert_eq!(
            direct.round() as u8,
            natural_ovr(&keeper).round() as u8,
            "the attribute-level entry point must agree with the player-level one",
        );
    }

    #[test]
    fn ovr_from_attributes_resolves_legacy_position_buckets() {
        let keeper = make_specialist_keeper();

        // `Defender`/`Midfielder`/`Forward` are legacy buckets that
        // `weighted_score` cannot score directly; they must be canonicalised.
        for bucket in [Position::Defender, Position::Midfielder, Position::Forward] {
            let score = ovr_from_attributes(&keeper.attributes, &bucket);
            assert!(
                (1.0..=99.0).contains(&score),
                "{bucket:?} must resolve to a canonical position, got {score}",
            );
        }
    }

    #[test]
    fn keeper_rating_ignores_outfield_attributes() {
        // The bug this guards: market value and wage were sized from a flat
        // average of eleven outfield attributes that excluded handling,
        // reflexes and aerial entirely, so an elite keeper priced like a
        // journeyman. The rating must not collapse when outfield attributes do.
        let keeper = make_specialist_keeper();

        let rating = ovr_from_attributes(&keeper.attributes, &Position::Goalkeeper);

        assert!(
            rating >= 80.0,
            "an elite keeper must rate as elite, got {rating}",
        );
    }

    fn make_player(position: Position) -> Player {
        Player::new(
            "p-1".to_string(),
            "Test".to_string(),
            "Test Player".to_string(),
            "2000-01-01".to_string(),
            "GB".to_string(),
            position,
            PlayerAttributes {
                pace: 70,
                stamina: 70,
                strength: 70,
                agility: 70,
                passing: 70,
                shooting: 70,
                tackling: 70,
                dribbling: 70,
                defending: 70,
                positioning: 70,
                vision: 70,
                decisions: 70,
                composure: 70,
                aggression: 70,
                teamwork: 70,
                leadership: 70,
                handling: 20,
                reflexes: 20,
                aerial: 70,
            },
        )
    }

    /// Given a four-line formation
    /// When its line lengths are read
    /// Then they are its lines as laid out, goalkeeper first
    #[test]
    fn a_formations_line_lengths_are_its_lines_goalkeeper_first() {
        assert_eq!(formation_row_lengths("4-2-3-1"), vec![1, 4, 2, 3, 1]);
    }

    /// Given a formation that does not parse (eleven outfielders)
    /// When its line lengths are read
    /// Then they are the 4-4-2 it is laid out as, not the numbers in its text
    #[test]
    fn an_unparseable_formation_counts_as_the_four_four_two_it_is_laid_out_as() {
        assert_eq!(formation_row_lengths("5-3-3"), vec![1, 4, 4, 2]);
    }

    /// Given formations that parse and formations that do not
    /// When their line lengths are read
    /// Then each adds up to the slots the same formation lays out, so a slot index and its line
    ///      always agree
    #[test]
    fn line_lengths_add_up_to_the_slots_for_every_formation() {
        for formation in ["3-5-2", "4-1-4-1", "5-3-3", "4-4", "not-a-formation"] {
            assert_eq!(
                formation_row_lengths(formation).iter().sum::<usize>(),
                formation_slots(formation).len(),
                "{formation}"
            );
        }
    }

    #[test]
    fn formation_slots_return_exact_role_layout() {
        assert_eq!(
            formation_slots("4-4-2"),
            vec![
                Position::Goalkeeper,
                Position::LeftBack,
                Position::CenterBack,
                Position::CenterBack,
                Position::RightBack,
                Position::LeftMidfielder,
                Position::CentralMidfielder,
                Position::CentralMidfielder,
                Position::RightMidfielder,
                Position::Striker,
                Position::Striker,
            ]
        );
    }

    #[test]
    fn deployed_position_maps_starting_xi_index_to_formation_slot() {
        use domain::team::Team;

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
        team.starting_xi_ids = vec![
            "gk".to_string(),
            "lb".to_string(),
            "cb1".to_string(),
            "cb2".to_string(),
            "rb".to_string(),
        ];

        assert_eq!(deployed_position(&team, "gk"), Some(Position::Goalkeeper));
        assert_eq!(deployed_position(&team, "lb"), Some(Position::LeftBack));
        assert_eq!(deployed_position(&team, "rb"), Some(Position::RightBack));
        // Not in the starting XI -> no deployed slot.
        assert_eq!(deployed_position(&team, "bench"), None);
    }

    fn slots_team() -> domain::team::Team {
        let mut team = domain::team::Team::new(
            "t1".to_string(),
            "Test FC".to_string(),
            "TFC".to_string(),
            "England".to_string(),
            "London".to_string(),
            "Ground".to_string(),
            25_000,
        );
        team.formation = "4-4-2".to_string();
        team.starting_xi_ids = (0..11).map(|i| format!("p{i}")).collect();
        team
    }

    /// Given a team that has moved no slot
    /// When its slots are read
    /// Then they are its formation's own.
    #[test]
    fn a_team_with_no_slot_positions_fields_its_formations_slots() {
        let team = slots_team();

        assert_eq!(team_slots(&team), formation_slots("4-4-2"));
    }

    /// Given a centre midfielder slot (index 6) moved to a defensive midfielder, and a left back
    ///       slot (index 1) moved to a left wing-back
    /// When the team's slots and a player's deployed position are read
    /// Then exactly those two slots changed, and the player in slot 6 is deployed as a defensive
    ///      midfielder.
    #[test]
    fn a_slot_position_moves_its_slot_within_the_line() {
        let mut team = slots_team();
        let mut moved = formation_slots("4-4-2");
        moved[1] = Position::LeftWingBack;
        moved[6] = Position::DefensiveMidfielder;
        team.slot_positions = moved.clone();

        let slots = team_slots(&team);

        assert_eq!(slots, moved);
        assert_eq!(slots[5], Position::LeftMidfielder);
        assert_eq!(
            deployed_position(&team, "p6"),
            Some(Position::DefensiveMidfielder)
        );
        assert_eq!(deployed_position(&team, "p1"), Some(Position::LeftWingBack));
    }

    /// Given a slot position that is another line's (a striker for a defender), and a list that is
    ///       not one per slot
    /// When the slots are read
    /// Then the stray slot keeps its own position, and the wrong-length list is ignored whole.
    #[test]
    fn a_slot_position_from_another_line_or_a_list_of_the_wrong_length_is_ignored() {
        let mut team = slots_team();
        let mut stray = formation_slots("4-4-2");
        stray[2] = Position::Striker;
        stray[7] = Position::DefensiveMidfielder;
        team.slot_positions = stray;

        let slots = team_slots(&team);

        assert_eq!(slots[2], Position::CenterBack);
        assert_eq!(slots[7], Position::DefensiveMidfielder);
        team.slot_positions = vec![Position::Goalkeeper; 3];
        assert_eq!(team_slots(&team), formation_slots("4-4-2"));
    }

    /// Given a 4-4-2 team
    /// When a central-midfield slot (6) is moved to defensive midfield, and another slot (1) to a
    ///      left wing-back
    /// Then both show in its slots, the others are the formation's own, and the stored list is one
    ///      per slot.
    #[test]
    fn a_slot_is_moved_within_its_line_and_a_second_move_keeps_the_first() {
        let mut team = slots_team();

        set_slot_position(&mut team, 6, Position::DefensiveMidfielder).unwrap();
        set_slot_position(&mut team, 1, Position::LeftWingBack).unwrap();

        let mut expected = formation_slots("4-4-2");
        expected[6] = Position::DefensiveMidfielder;
        expected[1] = Position::LeftWingBack;
        assert_eq!(team_slots(&team), expected);
        assert_eq!(team.slot_positions, expected);
    }

    /// Given a team that moved a slot
    /// When it moves it back to the formation's own position
    /// Then the stored list is empty again (no slot is moved), not a list equal to the formation's.
    #[test]
    fn moving_the_only_moved_slot_back_clears_the_list() {
        let mut team = slots_team();
        set_slot_position(&mut team, 6, Position::DefensiveMidfielder).unwrap();

        set_slot_position(&mut team, 6, Position::CentralMidfielder).unwrap();

        assert!(team.slot_positions.is_empty());
    }

    /// Given a 4-4-2 team
    /// When a slot is asked to take a position of another line, and a slot the formation has not
    /// Then both are refused with their own error, and nothing is stored.
    #[test]
    fn a_slot_cannot_leave_its_line_or_the_formation() {
        let mut team = slots_team();

        let other_line = set_slot_position(&mut team, 6, Position::Striker);
        let beyond = set_slot_position(&mut team, 11, Position::CentralMidfielder);

        assert_eq!(other_line, Err(SLOT_POSITION_OTHER_LINE_ERROR.to_string()));
        assert_eq!(beyond, Err(SLOT_OUT_OF_RANGE_ERROR.to_string()));
        assert!(team.slot_positions.is_empty());
    }

    /// Given a slot of each line
    /// When the positions it may become are asked for
    /// Then each line lists its granular positions in the game's order, and not the legacy bucket
    ///      (defender, midfielder, forward); the goalkeeper's line is the goalkeeper alone.
    #[test]
    fn a_line_offers_its_granular_positions_and_not_the_legacy_bucket() {
        assert_eq!(
            positions_of_line(&Position::LeftBack),
            vec![
                Position::RightBack,
                Position::CenterBack,
                Position::LeftBack,
                Position::RightWingBack,
                Position::LeftWingBack,
            ]
        );
        assert_eq!(
            positions_of_line(&Position::CentralMidfielder),
            vec![
                Position::DefensiveMidfielder,
                Position::CentralMidfielder,
                Position::AttackingMidfielder,
                Position::RightMidfielder,
                Position::LeftMidfielder,
            ]
        );
        assert_eq!(
            positions_of_line(&Position::Striker),
            vec![
                Position::RightWinger,
                Position::LeftWinger,
                Position::Striker,
            ]
        );
        assert_eq!(
            positions_of_line(&Position::Goalkeeper),
            vec![Position::Goalkeeper]
        );
    }

    /// Given a 4-4-2 team
    /// When a defender slot, a midfield slot and an attack slot are each asked to take their line's
    ///      legacy bucket
    /// Then each is refused as not a position a slot can take, and nothing is stored.
    #[test]
    fn a_slot_cannot_take_a_legacy_bucket() {
        let mut team = slots_team();

        let refused = [
            set_slot_position(&mut team, 1, Position::Defender),
            set_slot_position(&mut team, 6, Position::Midfielder),
            set_slot_position(&mut team, 9, Position::Forward),
        ];

        for refusal in refused {
            assert_eq!(refusal, Err(SLOT_POSITION_UNKNOWN_ERROR.to_string()));
        }
        assert!(team.slot_positions.is_empty());
    }

    /// Given a stored list (a save from the days a bucket could be written) that moves slot 6 to the
    ///       midfield bucket and slot 7 to defensive midfield
    /// When the team's slots are read and the list is normalized
    /// Then slot 6 plays the formation's own position, slot 7 keeps its real move; a list whose only
    ///      move is a bucket is no move at all.
    #[test]
    fn a_stored_bucket_plays_the_formations_own_slot() {
        let mut team = slots_team();
        let mut stored = formation_slots("4-4-2");
        stored[6] = Position::Midfielder;
        stored[7] = Position::DefensiveMidfielder;
        team.slot_positions = stored;
        let mut only_a_bucket = formation_slots("4-4-2");
        only_a_bucket[6] = Position::Midfielder;

        let slots = team_slots(&team);

        assert_eq!(slots[6], Position::CentralMidfielder);
        assert_eq!(slots[7], Position::DefensiveMidfielder);
        assert!(normalized_slot_positions("4-4-2", &only_a_bucket).is_empty());
    }

    /// Given two clubs, one holding a stored bucket next to a real move and one holding no move
    /// When a save is loaded (`drop_unplayable_slot_moves`)
    /// Then the first club's list holds only the real move (the bucket is the formation's own
    ///      position again) and the load says it changed something; the second changes nothing, and
    ///      a second pass changes nothing.
    #[test]
    fn loading_drops_the_moves_no_slot_can_play() {
        let mut dirty = slots_team();
        let mut stored = formation_slots("4-4-2");
        stored[6] = Position::Midfielder;
        stored[7] = Position::DefensiveMidfielder;
        dirty.slot_positions = stored;
        let mut clean = slots_team();
        clean.id = "t2".to_string();
        let mut teams = vec![dirty, clean];

        let changed = drop_unplayable_slot_moves(&mut teams);

        let mut expected = formation_slots("4-4-2");
        expected[7] = Position::DefensiveMidfielder;
        assert!(changed);
        assert_eq!(teams[0].slot_positions, expected);
        assert!(teams[1].slot_positions.is_empty());
        assert!(!drop_unplayable_slot_moves(&mut teams));
    }

    /// Given a team that has moved a slot, asked for in its own formation and in another one
    /// When `team_slots_for` reads them
    /// Then its own formation has the move and another formation is the formation's own.
    #[test]
    fn team_slots_for_applies_the_overrides_only_to_the_teams_own_formation() {
        let mut team = slots_team();
        let mut moved = formation_slots("4-4-2");
        moved[6] = Position::DefensiveMidfielder;
        team.slot_positions = moved.clone();

        assert_eq!(team_slots_for(Some(&team), "4-4-2"), moved);
        assert_eq!(
            team_slots_for(Some(&team), "4-3-3"),
            formation_slots("4-3-3")
        );
        assert_eq!(team_slots_for(None, "4-4-2"), formation_slots("4-4-2"));
    }

    #[test]
    fn role_specific_rating_favors_matching_profile() {
        let mut player = make_player(Position::CenterBack);
        player.natural_position = Position::CenterBack;
        player.attributes.defending = 88;
        player.attributes.tackling = 84;
        player.attributes.positioning = 82;
        player.attributes.strength = 80;
        player.attributes.passing = 55;
        player.attributes.vision = 50;
        player.attributes.shooting = 40;
        player.attributes.dribbling = 44;

        assert!(
            ovr_for_position(&player, &Position::CenterBack)
                > ovr_for_position(&player, &Position::Striker)
        );
    }

    #[test]
    fn assignment_penalty_drops_wrong_side_fullback_more_with_poor_weak_foot() {
        let mut player = make_player(Position::RightBack);
        player.natural_position = Position::RightBack;
        player.footedness = Footedness::Right;
        player.weak_foot = 1;
        player.attributes.tackling = 82;
        player.attributes.defending = 80;
        player.attributes.positioning = 78;
        player.attributes.pace = 81;
        player.attributes.stamina = 79;

        let same_side = effective_rating_for_assignment(&player, &Position::RightBack);
        let wrong_side = effective_rating_for_assignment(&player, &Position::LeftBack);

        assert!(same_side > wrong_side);
    }

    #[test]
    fn alternate_positions_reduce_assignment_penalty() {
        let mut player = make_player(Position::CentralMidfielder);
        player.natural_position = Position::CentralMidfielder;
        player.alternate_positions = vec![Position::AttackingMidfielder];
        player.attributes.passing = 82;
        player.attributes.vision = 84;
        player.attributes.decisions = 78;
        player.attributes.dribbling = 76;

        let alternate_role =
            effective_rating_for_assignment(&player, &Position::AttackingMidfielder);
        let out_of_group_role = effective_rating_for_assignment(&player, &Position::RightBack);

        assert!(alternate_role > out_of_group_role);
    }

    #[test]
    fn formation_slots_532_yields_11_granular_positions() {
        let slots = formation_slots("5-3-2");
        assert_eq!(slots.len(), 11);
        assert_eq!(slots[0], Position::Goalkeeper);
        // 5 defenders
        assert_eq!(
            &slots[1..6],
            &[
                Position::LeftWingBack,
                Position::CenterBack,
                Position::CenterBack,
                Position::CenterBack,
                Position::RightWingBack,
            ]
        );
        // 3 midfielders
        assert_eq!(
            &slots[6..9],
            &[
                Position::DefensiveMidfielder,
                Position::CentralMidfielder,
                Position::AttackingMidfielder,
            ]
        );
        // 2 forwards
        assert_eq!(&slots[9..11], &[Position::Striker, Position::Striker]);
    }

    #[test]
    fn formation_slots_4141_yields_11_granular_positions() {
        let slots = formation_slots("4-1-4-1");
        assert_eq!(slots.len(), 11);
        assert_eq!(slots[0], Position::Goalkeeper);
        // 4 defenders
        assert_eq!(
            &slots[1..5],
            &[
                Position::LeftBack,
                Position::CenterBack,
                Position::CenterBack,
                Position::RightBack,
            ]
        );
        // 1 deep midfielder
        assert_eq!(slots[5], Position::DefensiveMidfielder);
        // 4 attacking midfielders (attacking_midfield_line wildcard arm: all AM)
        assert_eq!(
            &slots[6..10],
            &[
                Position::AttackingMidfielder,
                Position::AttackingMidfielder,
                Position::AttackingMidfielder,
                Position::AttackingMidfielder,
            ]
        );
        // 1 forward
        assert_eq!(slots[10], Position::Striker);
    }

    /// Given a leap day birth, when the player turns 21 on 1 March, then his youth tag expires.
    #[test]
    fn a_leap_day_wonderkid_keeps_his_tag_through_february() {
        let mut player = make_player(Position::Striker);
        player.date_of_birth = "2004-2-29".to_string();
        player.potential = 95;
        refresh_player_derived(&mut player, Day::from_ymd(2025, 2, 28).unwrap());
        assert!(player.traits.contains(&PlayerTrait::Wonderkid));
        assert!(reconcile_wonderkid_trait(
            &mut player,
            Day::from_ymd(2025, 3, 1).unwrap()
        ));
        assert!(!player.traits.contains(&PlayerTrait::Wonderkid));
    }

    /// Given a high-potential player born in December of the year he turns 21, when his derived
    /// ratings are refreshed in 2026, then he is still 20 in July and is a Wonderkid: the year of
    /// his birth alone would call him 21.
    #[test]
    fn a_december_birthday_does_not_age_a_player_a_year_early() {
        let mut player = make_player(Position::Striker);
        player.date_of_birth = "2005-12-01".to_string();
        player.natural_position = Position::Striker;
        player.potential = 95;

        refresh_player_derived(&mut player, domain::age::season_midpoint(2026).into());

        assert!(player.traits.contains(&PlayerTrait::Wonderkid));
    }

    /// Given the same player born in January, when refreshed, then he is a Wonderkid too:
    /// the fix moves the December birthdays, not the January ones.
    #[test]
    fn a_january_birthday_is_the_same_age_as_before() {
        let mut player = make_player(Position::Striker);
        player.date_of_birth = "2006-01-01".to_string();
        player.natural_position = Position::Striker;
        player.potential = 95;

        refresh_player_derived(&mut player, domain::age::season_midpoint(2026).into());

        assert!(player.traits.contains(&PlayerTrait::Wonderkid));
    }

    #[test]
    fn refresh_does_not_award_wonderkid_below_elite_potential_threshold() {
        let mut player = make_player(Position::Striker);
        player.date_of_birth = "2007-01-01".to_string();
        player.natural_position = Position::Striker;
        player.attributes.shooting = 55;
        player.attributes.positioning = 55;
        player.attributes.decisions = 55;
        player.attributes.pace = 55;
        player.attributes.dribbling = 55;
        player.attributes.strength = 55;
        player.attributes.composure = 55;
        player.attributes.aerial = 55;
        player.potential = 80;

        refresh_player_derived(&mut player, domain::age::season_midpoint(2026).into());

        assert!(player.potential >= player.ovr.saturating_add(14));
        assert!(!player.traits.contains(&PlayerTrait::Wonderkid));
    }

    /// Given the 3-5-2 formation
    /// When its slots are laid out
    /// Then the five in midfield are left, defensive, central, attacking and right midfielders
    #[test]
    fn formation_slots_352_lays_out_a_five_man_midfield() {
        assert_eq!(
            formation_slots("3-5-2")[4..9],
            [
                Position::LeftMidfielder,
                Position::DefensiveMidfielder,
                Position::CentralMidfielder,
                Position::AttackingMidfielder,
                Position::RightMidfielder,
            ]
        );
    }

    fn footed(footedness: Footedness, weak_foot: u8) -> Player {
        let mut player = make_player(Position::LeftBack);
        player.footedness = footedness;
        player.weak_foot = weak_foot;
        player
    }

    /// Given right-footed players with weak-foot ratings 1 to 5
    /// When each plays left back
    /// Then the wrong foot costs 10 less twice the weak-foot rating: 8, 6, 4, 2 and 0
    #[test]
    fn the_wrong_foot_costs_ten_less_twice_the_weak_foot_rating() {
        let penalties: Vec<f64> = (1..=5)
            .map(|weak_foot| {
                footedness_penalty(&footed(Footedness::Right, weak_foot), &Position::LeftBack)
            })
            .collect();

        assert_eq!(penalties, vec![8.0, 6.0, 4.0, 2.0, 0.0]);
    }

    /// Given a right-footed player at right back and a left-footed one at left back, both with the
    ///       poorest weak foot
    /// When their foot penalty is worked out
    /// Then neither pays one: each plays on his strong side
    #[test]
    fn a_player_on_his_strong_side_pays_no_foot_penalty() {
        assert_eq!(
            (
                footedness_penalty(&footed(Footedness::Right, 1), &Position::RightBack),
                footedness_penalty(&footed(Footedness::Left, 1), &Position::LeftBack)
            ),
            (0.0, 0.0)
        );
    }

    /// Given a two-footed player with the poorest weak-foot rating
    /// When he plays left back and right back
    /// Then he pays no foot penalty on either side
    #[test]
    fn a_two_footed_player_pays_no_foot_penalty_on_either_side() {
        assert_eq!(
            (
                footedness_penalty(&footed(Footedness::Both, 1), &Position::LeftBack),
                footedness_penalty(&footed(Footedness::Both, 1), &Position::RightBack)
            ),
            (0.0, 0.0)
        );
    }
}
