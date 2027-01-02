use rand::{Rng, RngExt};

use crate::event::{EventType, MatchEvent};
use crate::types::{
    BreakSpeed, CounterPressDuration, DefensiveLine, DefensiveShape, MarkingStyle, MatchConfig,
    PlayStyle, PlayerData, PlayerRole, Position, PressingIntensity, Side, TacticsBuildUpStyle,
    TacticsConfig, TacticsPitchWidth, Tempo, Zone,
};

/// An action borrows the player's id and traits from the teamsheet. The line
/// he was picked for can change his familiarity and whether he stands in goal.
#[derive(Clone)]
#[allow(dead_code)]
pub(crate) struct PlayerSnap<'a> {
    pub id: &'a str,
    is_stand_in: bool,
    pub pace: u8,
    pub stamina: u8,
    pub strength: u8,
    pub agility: u8,
    pub passing: u8,
    pub shooting: u8,
    pub tackling: u8,
    pub dribbling: u8,
    pub defending: u8,
    pub positioning: u8,
    pub vision: u8,
    pub decisions: u8,
    pub composure: u8,
    pub aggression: u8,
    pub teamwork: u8,
    pub leadership: u8,
    pub handling: u8,
    pub reflexes: u8,
    pub aerial: u8,
    pub traits: &'a [String],
    pub role: PlayerRole,
    pub injury_risk: f64,
    /// The factor on this player's match rating for the line he was picked from.
    pub familiarity: f64,
    /// The factor on this player's match rating for his mood (`PlayerData::morale_factor`).
    pub morale_factor: f64,
}

impl<'a> PlayerSnap<'a> {
    /// Nobody — every attribute at zero and no id.
    ///
    /// A side with no players cannot play, and `simulate` refuses such a match
    /// before a single minute runs, so this should never reach a match report.
    /// It exists so that the picker has something to return instead of indexing
    /// an empty squad: a blank name in an event is a bug worth reporting, a
    /// panic in a Tauri command is a window that stops responding.
    pub fn nobody() -> Self {
        Self {
            id: "",
            is_stand_in: false,
            pace: 0,
            stamina: 0,
            strength: 0,
            agility: 0,
            passing: 0,
            shooting: 0,
            tackling: 0,
            dribbling: 0,
            defending: 0,
            positioning: 0,
            vision: 0,
            decisions: 0,
            composure: 0,
            aggression: 0,
            teamwork: 0,
            leadership: 0,
            handling: 0,
            reflexes: 0,
            aerial: 0,
            traits: &[],
            role: PlayerRole::Standard,
            injury_risk: 1.0,
            familiarity: 1.0,
            morale_factor: 1.0,
        }
    }

    pub fn from(p: &'a PlayerData) -> Self {
        Self {
            id: &p.id,
            is_stand_in: false,
            pace: p.pace,
            stamina: p.stamina,
            strength: p.strength,
            agility: p.agility,
            passing: p.passing,
            shooting: p.shooting,
            tackling: p.tackling,
            dribbling: p.dribbling,
            defending: p.defending,
            positioning: p.positioning,
            vision: p.vision,
            decisions: p.decisions,
            composure: p.composure,
            aggression: p.aggression,
            teamwork: p.teamwork,
            leadership: p.leadership,
            handling: p.handling,
            reflexes: p.reflexes,
            aerial: p.aerial,
            traits: &p.traits,
            role: p.role,
            injury_risk: p.injury_risk,
            familiarity: p.familiarity_factor(),
            morale_factor: p.morale_factor,
        }
    }

    /// `p` picked to play in `line`, at his factor there. Picked from his own line this is
    /// `from`; picked from another (an outfielder in goal, a midfielder up front because no
    /// forward is left), he keeps his own attributes but plays out of position.
    pub(crate) fn playing_in(p: &'a PlayerData, line: Position) -> Self {
        Self {
            is_stand_in: line == Position::Goalkeeper && p.position != line,
            familiarity: p.familiarity_in(line),
            ..Self::from(p)
        }
    }

    /// `p`, an outfielder who was put in goal and keeps it.
    pub(crate) fn standing_in(p: &'a PlayerData) -> Self {
        Self {
            is_stand_in: true,
            ..Self::from(p)
        }
    }

    pub fn has_trait(&self, name: &str) -> bool {
        self.traits.iter().any(|t| t == name)
    }

    /// His strength with the ball in a midfield duel ([`duel_strength`]).
    pub(crate) fn midfield_duel_on_the_ball(&self) -> f64 {
        duel_strength([self.dribbling, self.passing, self.vision, self.teamwork])
    }

    /// His strength against the man with the ball in a midfield duel.
    pub(crate) fn midfield_duel_off_the_ball(&self) -> f64 {
        duel_strength([
            self.tackling,
            self.positioning,
            self.decisions,
            self.teamwork,
        ])
    }

    /// His strength with the ball in a duel in the attacking third.
    pub(crate) fn final_third_duel_on_the_ball(&self) -> f64 {
        duel_strength([self.dribbling, self.pace, self.agility, self.composure])
    }

    /// His strength against the man with the ball in a duel in the attacking third.
    pub(crate) fn final_third_duel_off_the_ball(&self) -> f64 {
        duel_strength([self.defending, self.tackling, self.positioning, self.aerial])
    }

    pub(crate) fn penalty_skill(&self) -> f64 {
        (f64::from(self.shooting) + f64::from(self.composure)) / 2.0
    }

    pub(crate) fn in_match_penalty_chance(&self, keeper: &Self) -> f64 {
        let keeper_skill = (f64::from(keeper.positioning) + f64::from(keeper.decisions)) / 2.0;
        (0.75 + (self.penalty_skill() - keeper_skill) / 300.0).clamp(0.55, 0.92)
    }
}

/// What a player's four skills for a duel are worth in it: their mean to the fourth power.
///
/// A duel is won with chance `a / (a + d)`, so only the ratio of the two strengths counts. With the
/// plain mean an 80 beat a 70 in 53% of duels, and a strong club took too few points from a weak one
/// (#1525). With the fourth power he wins 63%. Condition, familiarity, mood, traits, tactics and the
/// home ground multiply this strength afterwards, so they weigh what they always did.
fn duel_strength(skills: [u8; 4]) -> f64 {
    let mean = skills.map(f64::from).iter().sum::<f64>() / 4.0;
    let squared = mean * mean;
    squared * squared
}

/// Only a stand-in needs naming on a save. Keeping the usual event unchanged
/// lets a seeded match with both keepers replay with the same log.
pub(crate) fn saved_shot(
    minute: u8,
    attacking_side: Side,
    shooter: &PlayerSnap<'_>,
    keeper: &PlayerSnap<'_>,
) -> MatchEvent {
    let event = MatchEvent::new(
        minute,
        EventType::ShotSaved,
        attacking_side,
        Zone::attacking_box(attacking_side),
    )
    .with_player(shooter.id);
    if keeper.is_stand_in {
        event.with_secondary(keeper.id)
    } else {
        event
    }
}

// ---------------------------------------------------------------------------
// TraitContext — which game action context we're computing a bonus for
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub(crate) enum TraitContext {
    Shooting,
    Dribbling,
    Passing,
    Tackling,
    Goalkeeping,
    Foul,
    Midfield,
}

/// Pick a player from `players`, preferring `preferred` and skipping anyone
/// already sent off. `None` only when the side has nobody at all.
///
/// One definition on purpose. `engine` and `live_match` each carried a
/// byte-identical copy of this, and both ended with `players[0]` when the pool
/// came up empty — which is an index out of bounds on a club with no players.
/// That panic unwound out of the engine, through the day loop, and out of the
/// Tauri command running it, which then never returned a response at all.
pub(crate) fn snap_from_squad<'a, R: Rng>(
    players: &'a [PlayerData],
    off_the_pitch: &std::collections::HashSet<String>,
    preferred: Position,
    rng: &mut R,
) -> Option<PlayerSnap<'a>> {
    if let Some(picked) = draw_available(players, off_the_pitch, preferred, None, rng) {
        return Some(PlayerSnap::playing_in(picked, preferred));
    }
    // Everyone available has been sent off: anyone on the teamsheet will do.
    players
        .first()
        .map(|player| PlayerSnap::playing_in(player, preferred))
}

/// An empty outfield line can borrow anyone. In goal only the stand-in can cover.
/// `excluded` keeps a shooter from assisting himself or a stand-in from taking a penalty.
fn draw_available<'a, R: Rng>(
    players: &'a [PlayerData],
    off_the_pitch: &std::collections::HashSet<String>,
    preferred: Position,
    excluded: Option<&str>,
    rng: &mut R,
) -> Option<&'a PlayerData> {
    let available = |player: &&PlayerData| {
        !off_the_pitch.contains(&player.id) && excluded != Some(player.id.as_str())
    };
    let in_line = players
        .iter()
        .filter(|player| player.position == preferred)
        .filter(available);
    if let Some(player) = draw_uniform(in_line, rng) {
        return Some(player);
    }
    if preferred == Position::Goalkeeper {
        let keeper = goalkeeper_in_goal(players, off_the_pitch)?;
        return draw_uniform(std::iter::once(keeper), rng);
    }
    draw_uniform(players.iter().filter(available), rng)
}

// Even a pool of one consumes a draw. Counting first keeps the same range and
// the same teamsheet order without storing the eligible players.
fn draw_uniform<T, R: Rng>(mut pool: impl Iterator<Item = T> + Clone, rng: &mut R) -> Option<T> {
    let count = pool.clone().count();
    if count == 0 {
        return None;
    }
    pool.nth(rng.random_range(0..count))
}

/// Who stands in goal: the goalkeeper, or with none left on the pitch the first player who is.
pub(crate) fn goalkeeper_in_goal<'a>(
    players: &'a [PlayerData],
    off_the_pitch: &std::collections::HashSet<String>,
) -> Option<&'a PlayerData> {
    let mut on_pitch = players.iter().filter(|p| !off_the_pitch.contains(&p.id));
    on_pitch
        .clone()
        .find(|player| player.position == Position::Goalkeeper)
        .or_else(|| on_pitch.next())
}

/// A stand-in still has his outfield position on the teamsheet. Leave him out
/// both when finding the first available line and when drawing from it.
pub(crate) fn pick_penalty_taker<'a, R: Rng>(
    players: &'a [PlayerData],
    off_the_pitch: &std::collections::HashSet<String>,
    lines: &[Position],
    rng: &mut R,
) -> PlayerSnap<'a> {
    let stand_in = goalkeeper_in_goal(players, off_the_pitch)
        .filter(|player| player.position != Position::Goalkeeper);
    let excluded = stand_in.map(|player| player.id.as_str());
    let preferred = lines.iter().copied().find(|line| {
        players.iter().any(|player| {
            player.position == *line
                && !off_the_pitch.contains(&player.id)
                && Some(player.id.as_str()) != excluded
        })
    });
    // The instant engine asks for a forward even with none left, so the
    // draw then falls back to the whole side as it did before.
    draw_available(
        players,
        off_the_pitch,
        preferred.unwrap_or(Position::Forward),
        excluded,
        rng,
    )
    .or(stand_in)
    .or_else(|| players.first())
    .map(PlayerSnap::from)
    .unwrap_or_else(PlayerSnap::nobody)
}

/// How often a player of each outfield line takes a shot, against a forward's 1.0. Penalties and
/// shootouts apart, that is every shot: the finish of a corner and of a free kick near the box
/// too.
///
/// The weights are a modelling choice guided by the goals by position at the European
/// Championships of 2012 to 2020 (VAVEL, "Every goal from Euro 2012 to Euro 2020 analysed", 13
/// June 2024, <https://www.vavel.com/en/international-football/2024/06/13/1185123-every-goal-from-euro-2012-to-euro-2020-analysed.amp.html>):
/// 124 by forwards, 95 by wingers, 57 by central midfielders and 38 by defenders. Read as a
/// 4-3-3 with one central forward, two wingers, three midfielders and four defenders, that is per
/// place 0.38 of a forward's goals for a winger, 0.15 for a midfielder and 0.08 for a defender.
/// - Midfielders get 0.25, between the winger's and the central midfielder's, as the line here
///   holds wide and attacking midfielders as well as central ones.
/// - Defenders get 0.09, their 0.08 rounded up.
/// - The wingers of a front three are forwards here, so they shoot as often as the central one,
///   which is more than the source gives them.
///
/// Goals stand in for shots, as if every line finished equally well; the shooter's own attributes
/// then decide what comes of each.
const SHOT_WEIGHT_MIDFIELDER: f64 = 0.25;
const SHOT_WEIGHT_DEFENDER: f64 = 0.09;

fn shot_weight(line: Position) -> f64 {
    match line {
        Position::Goalkeeper => 0.0,
        Position::Defender => SHOT_WEIGHT_DEFENDER,
        Position::Midfielder => SHOT_WEIGHT_MIDFIELDER,
        Position::Forward => 1.0,
    }
}

/// Who takes a shot that is not a penalty: any outfield player still on the pitch, by
/// `shot_weight`, in the line he plays, except one who has gone in goal. With nobody else left it
/// falls back as `snap_from_squad` does.
pub(crate) fn pick_shooter<'a, R: Rng>(
    players: &'a [PlayerData],
    off_the_pitch: &std::collections::HashSet<String>,
    rng: &mut R,
) -> Option<PlayerSnap<'a>> {
    let in_goal = goalkeeper_in_goal(players, off_the_pitch).map(|player| player.id.as_str());
    let shooters = players.iter().filter(|player| {
        !off_the_pitch.contains(&player.id)
            && in_goal != Some(player.id.as_str())
            && shot_weight(player.position) > 0.0
    });
    match draw_by_weight(shooters, |player| shot_weight(player.position), rng) {
        Some(picked) => Some(PlayerSnap::playing_in(picked, picked.position)),
        None => snap_from_squad(players, off_the_pitch, Position::Forward, rng),
    }
}

/// One of `pool`, each as likely as his `weight`, which must be above zero. `None` from an empty
/// pool, without a draw.
fn draw_by_weight<T, R: Rng>(
    pool: impl Iterator<Item = T> + Clone,
    weight: impl Fn(&T) -> f64,
    rng: &mut R,
) -> Option<T> {
    let total: f64 = pool.clone().map(|item| weight(&item)).sum();
    if total == 0.0 {
        return None;
    }
    let mut left = rng.random_range(0.0..total);
    let mut last = None;
    for item in pool {
        left -= weight(&item);
        if left < 0.0 {
            return Some(item);
        }
        last = Some(item);
    }
    // Rounding can leave a sliver of `left` after the last weight.
    last
}

/// The chance that a player of the defending side fouls before a shot is taken. The outfield foul
/// setting (`MatchConfig::foul_probability`) does not apply in the box.
pub(crate) const BOX_FOUL_PROBABILITY: f64 = 0.036;

/// The share of fouls in the box that the goalkeeper commits. An assumption: no source we found
/// counts the penalties goalkeepers give away. It is set above the 14% that the five keepers with
/// two or more gave away in the Premier League of 2024/25 (12 of 83), which leaves out every keeper
/// with one. `docs/MATCH_SIMULATION.md` has the sources.
const GOALKEEPER_BOX_FOUL_SHARE: f64 = 0.20;

/// The line of the player who fouls in his own box: in goal, or in defence.
pub(crate) fn box_fouler_line<R: Rng>(rng: &mut R) -> Position {
    if rng.random_range(0.0..1.0f64) < GOALKEEPER_BOX_FOUL_SHARE {
        Position::Goalkeeper
    } else {
        Position::Defender
    }
}

/// The share of match injuries that are the fouled player's own. The UEFA injury study puts foul
/// play behind 21% of them (Ekstrand, Hägglund and Waldén, 2011,
/// <https://pubmed.ncbi.nlm.nih.gov/19553225/>); the rest come from tackling, collisions, sprints
/// and landings, which the match does not play out one by one.
const FOULED_PLAYER_INJURY_SHARE: f64 = 0.21;

/// How often a player of each line is hurt other than by being fouled, against a goalkeeper.
///
/// Set so that, with the fouled players added, a 4-4-2 is hurt as the UEFA cohort was: against a
/// goalkeeper, 1.91 times as often in defence, 1.78 in midfield and 1.82 in attack (Kristenson and
/// others, 2013, 6,140 injuries, <https://pubmed.ncbi.nlm.nih.gov/23613443/>). Midfielders and
/// forwards weigh less than that here because they are the only ones the match fouls, midfielders
/// in 56% of fouls and forwards in 44%. `docs/MATCH_SIMULATION.md` has the sum.
fn injury_weight(line: Position) -> f64 {
    match line {
        Position::Goalkeeper => 1.0,
        Position::Defender => 1.91,
        Position::Midfielder => 1.21,
        Position::Forward => 0.93,
    }
}

/// Who is hurt when play stops for a foul on `fouled`, if anybody: him, or anyone on the pitch
/// (`home` and `away` less those `off_the_pitch`). Whoever it might be is drawn first, so that the
/// chance is `probability` times his own risk.
pub(crate) fn hurt_in_a_foul<R: Rng>(
    probability: f64,
    (fouled_side, fouled): (Side, &PlayerSnap<'_>),
    home: &[PlayerData],
    away: &[PlayerData],
    off_the_pitch: &std::collections::HashSet<String>,
    rng: &mut R,
) -> Option<(Side, String)> {
    let (side, id, risk) = if rng.random_range(0.0..1.0f64) < FOULED_PLAYER_INJURY_SHARE {
        (fouled_side, fouled.id, fouled.injury_risk)
    } else {
        let on_the_pitch = [(Side::Home, home), (Side::Away, away)]
            .into_iter()
            .flat_map(|(side, players)| players.iter().map(move |player| (side, player)))
            .filter(|(_, player)| !off_the_pitch.contains(&player.id));
        let (side, player) = draw_by_weight(
            on_the_pitch,
            |(_, player)| injury_weight(player.position),
            rng,
        )?;
        (side, player.id.as_str(), player.injury_risk)
    };
    (rng.random_range(0.0..1.0f64) < probability * risk).then(|| (side, id.to_string()))
}

/// The id of who set the shot up: a midfielder other than the shooter, or with none on the pitch
/// any other teammate. `None` when nobody else is left.
pub(crate) fn pick_assister<R: Rng>(
    players: &[PlayerData],
    off_the_pitch: &std::collections::HashSet<String>,
    shooter_id: &str,
    rng: &mut R,
) -> Option<String> {
    draw_available(
        players,
        off_the_pitch,
        Position::Midfielder,
        Some(shooter_id),
        rng,
    )
    .map(|player| player.id.clone())
}

/// The share of his skill a player brings at `condition` (0 to 100): all of it fresh, about 80%
/// half spent, 60% at nothing left. The live match plays him at it, and the AI weighs a
/// substitute by it.
pub(crate) fn condition_factor(condition: f64) -> f64 {
    0.6 + 0.4 * (condition / 100.0)
}

/// The most a player's mood may move his match rating either way. The caller's table is a few
/// percent (ofm_core's is 3%); this is the room the engine allows it, so a table that is wrong
/// cannot make a side unbeatable or hopeless.
pub(crate) const MORALE_FACTOR_RANGE: (f64, f64) = (0.9, 1.1);

/// `morale_factor` as the engine will use it: within `MORALE_FACTOR_RANGE`, and neutral for a value
/// that is not a number. The neutral 1.0 comes back as exactly 1.0.
pub(crate) fn clamp_morale_factor(morale_factor: f64) -> f64 {
    if morale_factor.is_finite() {
        morale_factor.clamp(MORALE_FACTOR_RANGE.0, MORALE_FACTOR_RANGE.1)
    } else {
        1.0
    }
}

/// The factor on a player's match rating for what the caller knows about him that the engine cannot
/// see: his `familiarity` with the line he plays in and his mood (`morale_factor`). The one place
/// both engines apply them: the line averages of the instant engine and the live engine's duels
/// and line averages. With a neutral mood it is exactly `familiarity`.
pub(crate) fn rating_factor(familiarity: f64, morale_factor: f64) -> f64 {
    familiarity * clamp_morale_factor(morale_factor)
}

/// Matching traits multiply the action's base value. The factor can fall below
/// 1.0 because CoolHead reduces the chance of a foul.
pub(crate) fn trait_bonus(snap: &PlayerSnap<'_>, context: TraitContext) -> f64 {
    let mut bonus = 1.0;
    match context {
        TraitContext::Shooting => {
            if snap.has_trait("Sharpshooter") {
                bonus *= 1.08;
            }
            if snap.has_trait("CoolHead") {
                bonus *= 1.04;
            }
            if snap.has_trait("CompleteForward") {
                bonus *= 1.05;
            }
        }
        TraitContext::Dribbling => {
            if snap.has_trait("Dribbler") {
                bonus *= 1.08;
            }
            if snap.has_trait("Speedster") {
                bonus *= 1.04;
            }
            if snap.has_trait("Agile") {
                bonus *= 1.04;
            }
        }
        TraitContext::Passing => {
            if snap.has_trait("Playmaker") {
                bonus *= 1.08;
            }
            if snap.has_trait("Visionary") {
                bonus *= 1.05;
            }
            if snap.has_trait("SetPieceSpecialist") {
                bonus *= 1.03;
            }
        }
        TraitContext::Tackling => {
            if snap.has_trait("BallWinner") {
                bonus *= 1.08;
            }
            if snap.has_trait("Rock") {
                bonus *= 1.05;
            }
            if snap.has_trait("Tank") {
                bonus *= 1.04;
            }
        }
        TraitContext::Goalkeeping => {
            if snap.has_trait("SafeHands") {
                bonus *= 1.08;
            }
            if snap.has_trait("CatReflexes") {
                bonus *= 1.06;
            }
            if snap.has_trait("AerialDominance") {
                bonus *= 1.04;
            }
        }
        TraitContext::Foul => {
            if snap.has_trait("HotHead") {
                bonus *= 1.25;
            }
            if snap.has_trait("CoolHead") {
                bonus *= 0.70;
            }
        }
        TraitContext::Midfield => {
            if snap.has_trait("Engine") {
                bonus *= 1.06;
            }
            if snap.has_trait("TeamPlayer") {
                bonus *= 1.04;
            }
            if snap.has_trait("Tireless") {
                bonus *= 1.03;
            }
        }
    }
    bonus
}

// ---------------------------------------------------------------------------
// Play-style modifiers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlayStylePhase {
    Midfield,
    Attack,
    Defense,
    Press,
}

pub(crate) fn play_style_modifier(
    style: PlayStyle,
    phase: PlayStylePhase,
    is_own_phase: bool,
) -> f64 {
    if !is_own_phase {
        return 1.0;
    }
    match (style, phase) {
        (PlayStyle::Attacking, PlayStylePhase::Attack) => 1.12,
        (PlayStyle::Attacking, PlayStylePhase::Defense) => 0.93,
        (PlayStyle::Defensive, PlayStylePhase::Defense) => 1.12,
        (PlayStyle::Defensive, PlayStylePhase::Attack) => 0.93,
        (PlayStyle::Possession, PlayStylePhase::Midfield) => 1.15,
        (PlayStyle::Possession, PlayStylePhase::Attack) => 0.97,
        (PlayStyle::Counter, PlayStylePhase::Attack) => 1.18,
        (PlayStyle::Counter, PlayStylePhase::Midfield) => 0.92,
        (PlayStyle::HighPress, PlayStylePhase::Press) => 1.20,
        (PlayStyle::HighPress, PlayStylePhase::Defense) => 0.95,
        _ => 1.0,
    }
}

// ---------------------------------------------------------------------------
// Role attribute modifier — applied per-player during zone resolution
// ---------------------------------------------------------------------------

/// The phases the resolvers ask a player of this position about. A table entry
/// for any other phase can never fire.
pub(crate) fn consulted_phases(position: Position) -> &'static [PlayStylePhase] {
    match position {
        Position::Goalkeeper => &[],
        Position::Defender => &[PlayStylePhase::Defense],
        Position::Midfielder => &[PlayStylePhase::Midfield, PlayStylePhase::Defense],
        Position::Forward => &[PlayStylePhase::Attack, PlayStylePhase::Press],
    }
}

/// What the resolvers call: the table, but only for a phase the position is
/// actually consulted on, so an entry nobody asks about stays inert.
/// `position` is the position the resolver asked for in this phase, not the picked
/// player's own: `snap_from_squad` can fall back to any available player.
pub(crate) fn role_modifier(position: Position, role: PlayerRole, phase: PlayStylePhase) -> f64 {
    if consulted_phases(position).contains(&phase) {
        role_attribute_modifier(role, phase)
    } else {
        1.0
    }
}

/// The share of a forward's Press entry above Standard that reaches his side's press. The press
/// is the midfield's work (`effective_press` reads its line), and the front line starts it, so a
/// Pressing Forward (1.15) adds 3.75% and two add 7.5%.
const FORWARD_PRESS_SHARE: f64 = 0.25;

/// What a side's forwards add to its press, from their roles: 1.0 for a front line on Standard.
pub(crate) fn forward_press_factor<'a>(forwards: impl Iterator<Item = &'a PlayerData>) -> f64 {
    1.0 + forwards
        .map(|forward| {
            (role_modifier(Position::Forward, forward.role, PlayStylePhase::Press) - 1.0)
                * FORWARD_PRESS_SHARE
        })
        .sum::<f64>()
}

/// What a role costs a player in condition each minute: a Pressing Forward runs more, at the
/// aggressive press's rate (`tactics_pressing_fatigue`). The live engine's alone, which is the
/// one that tracks each player's condition. Only while the line he plays admits the role
/// (`PlayerRole::suits`, the rule the press reads the front line by): a striker moved into
/// midfield by a change of shape no longer presses, so he no longer pays for it.
pub(crate) fn role_fatigue(role: PlayerRole, position: Position) -> f64 {
    match role {
        PlayerRole::PressingForward if role.suits(position) => 1.08,
        _ => 1.0,
    }
}

/// Whether the engine plays `role` differently from Standard for a player in `position`'s line:
/// some phase that line is consulted on has an entry for it, or the AI's substitutions prefer
/// it. Read off the table the resolvers use and the preference the AI reads, so a role starts to
/// count here the moment either reads it. `Standard` is the baseline the others are measured
/// from, and counts as itself.
pub fn role_has_match_effect(role: PlayerRole, position: Position) -> bool {
    role == PlayerRole::Standard
        || consulted_phases(position)
            .iter()
            .any(|phase| role_attribute_modifier(role, *phase) != 1.0)
        || crate::ai::substitution_reads_role(role, position)
}

/// Returns a multiplier (0.88–1.20) applied to the player's effective skill
/// calculation based on their assigned tactical role. Values reflect the
/// attribute biases described in domain::team::PlayerRole documentation.
//
// The penalty half of AttackingFB, WingBack and ShadowStriker is gone: their boost is on
// a phase the resolvers never ask their position about, so only the penalty fired.
// Restore both halves together when that phase is wired.
fn role_attribute_modifier(role: PlayerRole, phase: PlayStylePhase) -> f64 {
    match (role, phase) {
        // Goalkeepers
        (PlayerRole::SweeperKeeper, PlayStylePhase::Defense) => 1.06,
        (PlayerRole::BallPlayingKeeper, PlayStylePhase::Midfield) => 1.06,
        // Center Backs
        (PlayerRole::Stopper, PlayStylePhase::Defense) => 1.08,
        (PlayerRole::BallPlayingCB, PlayStylePhase::Midfield) => 1.05,
        (PlayerRole::CoverCB, PlayStylePhase::Defense) => 1.05,
        // Full Backs
        (PlayerRole::AttackingFB, PlayStylePhase::Attack) => 1.08,
        (PlayerRole::DefensiveFB, PlayStylePhase::Defense) => 1.08,
        (PlayerRole::DefensiveFB, PlayStylePhase::Attack) => 0.93,
        (PlayerRole::WingBack, PlayStylePhase::Attack) => 1.10,
        (PlayerRole::InvertedFB, PlayStylePhase::Midfield) => 1.06,
        // Defensive Midfielders
        (PlayerRole::AnchorMan, PlayStylePhase::Defense) => 1.10,
        (PlayerRole::AnchorMan, PlayStylePhase::Attack) => 0.90,
        (PlayerRole::BallWinner, PlayStylePhase::Defense) => 1.08,
        (PlayerRole::DeepLyingPlaymaker, PlayStylePhase::Midfield) => 1.10,
        (PlayerRole::DeepLyingPlaymaker, PlayStylePhase::Attack) => 0.93,
        // Central Midfielders
        (PlayerRole::BoxToBox, PlayStylePhase::Midfield) => 1.06,
        (PlayerRole::BoxToBox, PlayStylePhase::Attack) => 1.05,
        (PlayerRole::Mezzala, PlayStylePhase::Attack) => 1.08,
        (PlayerRole::Carrilero, PlayStylePhase::Defense) => 1.06,
        // Attacking Midfielders
        (PlayerRole::AdvancedPlaymaker, PlayStylePhase::Attack) => 1.10,
        (PlayerRole::ShadowStriker, PlayStylePhase::Attack) => 1.08,
        // Wide
        (PlayerRole::WideForward, PlayStylePhase::Attack) => 1.08,
        (PlayerRole::InsideForward, PlayStylePhase::Attack) => 1.10,
        (PlayerRole::InvertedWinger, PlayStylePhase::Midfield) => 1.08,
        // Strikers
        (PlayerRole::Poacher, PlayStylePhase::Attack) => 1.12,
        (PlayerRole::Poacher, PlayStylePhase::Defense) => 0.85,
        (PlayerRole::TargetMan, PlayStylePhase::Attack) => 1.08,
        (PlayerRole::DeepLyingForward, PlayStylePhase::Midfield) => 1.06,
        (PlayerRole::False9, PlayStylePhase::Midfield) => 1.08,
        (PlayerRole::False9, PlayStylePhase::Attack) => 1.05,
        (PlayerRole::PressingForward, PlayStylePhase::Press) => 1.15,
        (PlayerRole::CompleteForward, PlayStylePhase::Attack) => 1.10,
        (PlayerRole::CompleteForward, PlayStylePhase::Defense) => 1.03,
        _ => 1.0,
    }
}

// ---------------------------------------------------------------------------
// Tactics modifiers — translate TacticsConfig settings to simulation multipliers
// ---------------------------------------------------------------------------

/// Foul rate multiplier from the defensive team's pressing + marking style.
pub(crate) fn tactics_foul_modifier(tactics: &TacticsConfig) -> f64 {
    let press = match tactics.pressing_intensity {
        PressingIntensity::Aggressive => 1.25,
        PressingIntensity::Passive => 0.80,
        PressingIntensity::Medium => 1.0,
    };
    let marking = match tactics.marking_style {
        MarkingStyle::ManToMan => 1.15,
        MarkingStyle::Mixed => 1.05,
        MarkingStyle::Zonal => 1.0,
    };
    press * marking
}

/// Cross attempt probability based on the attacking team's pitch width setting.
pub(crate) fn tactics_cross_probability(tactics: &TacticsConfig) -> f64 {
    match tactics.width {
        TacticsPitchWidth::Wide => 0.72,
        TacticsPitchWidth::Narrow => 0.45,
        TacticsPitchWidth::Normal => 0.60,
    }
}

/// Shot conversion multiplier from the defending team's defensive line depth.
/// High line = more space in behind = easier for attackers to score.
pub(crate) fn tactics_defensive_conversion_mod(tactics: &TacticsConfig) -> f64 {
    match tactics.defensive_line {
        DefensiveLine::High => 1.12,
        DefensiveLine::Low => 0.92,
        DefensiveLine::VeryLow => 0.85,
        DefensiveLine::Medium => 1.0,
    }
}

/// Build-up pass success modifier based on the attacking team's build-up style.
/// Short passing = safer in own half; Long ball = riskier.
pub(crate) fn tactics_buildup_mod(tactics: &TacticsConfig) -> f64 {
    match tactics.build_up_style {
        TacticsBuildUpStyle::Short => 1.08,
        TacticsBuildUpStyle::Long => 0.88,
        TacticsBuildUpStyle::Mixed => 1.0,
    }
}

// --- Extended phase dials (tempo / shape / pressing-possession / transitions) ---
//
// These cover dimensions the original five dials don't touch. Each neutral
// (#[default]) option returns ×1.0 — and the transition rolls return 0.0 — so a
// team on its defaults leaves the simulation (and the RNG stream) unchanged.
// build_up / width / def_line / marking are intentionally NOT re-hooked here:
// they already have live effects above, and re-hooking would double-count.

/// Tempo's progression side: Direct breaks through midfield faster, Patient is
/// more measured. Applied to the attacker's midfield contest.
pub(crate) fn tactics_tempo_progression(tactics: &TacticsConfig) -> f64 {
    match tactics.tempo {
        Tempo::Direct => 1.0,
        Tempo::Patient => 0.92,
    }
}

/// Tempo's retention side: Patient circulates and holds possession longer.
/// Applied to the possessing side's weight in the per-minute possession contest.
pub(crate) fn tactics_tempo_retention(tactics: &TacticsConfig) -> f64 {
    match tactics.tempo {
        Tempo::Patient => 1.03,
        Tempo::Direct => 1.0,
    }
}

/// Pressing's ball-winning side in the per-minute possession contest: harder
/// pressing recovers the ball more often. Applied to the defending side's weight.
pub(crate) fn tactics_pressing_contest(tactics: &TacticsConfig) -> f64 {
    match tactics.pressing_intensity {
        PressingIntensity::Passive => 0.97,
        PressingIntensity::Medium => 1.0,
        PressingIntensity::Aggressive => 1.05,
    }
}

/// Pressing scales the effectiveness of the press that opposes the opponent's
/// build-up (a higher press forces more build-up turnovers).
pub(crate) fn tactics_pressing_press(tactics: &TacticsConfig) -> f64 {
    match tactics.pressing_intensity {
        PressingIntensity::Passive => 0.96,
        PressingIntensity::Medium => 1.0,
        PressingIntensity::Aggressive => 1.06,
    }
}

/// Pressing's energy cost: aggressive pressing tires a side faster. Applies only
/// to the live engine, which tracks in-match condition.
pub(crate) fn tactics_pressing_fatigue(tactics: &TacticsConfig) -> f64 {
    match tactics.pressing_intensity {
        PressingIntensity::Passive => 0.96,
        PressingIntensity::Medium => 1.0,
        PressingIntensity::Aggressive => 1.08,
    }
}

/// Defensive shape scales how hard it is to create chances against the team.
/// Applied to the defender's rating in the attacking third.
pub(crate) fn tactics_shape_modifier(tactics: &TacticsConfig) -> f64 {
    match tactics.defensive_shape {
        DefensiveShape::Stretched => 0.93,
        DefensiveShape::Normal => 1.0,
        DefensiveShape::Compact => 1.07,
    }
}

/// Counter-press duration: chance for the side that just lost the ball to win it
/// straight back at the possession flip. None ⇒ no roll (neutral, RNG-safe).
pub(crate) fn tactics_counter_press_rewin(tactics: &TacticsConfig) -> f64 {
    match tactics.counter_press_duration {
        CounterPressDuration::None => 0.0,
        CounterPressDuration::Short => 0.06,
        CounterPressDuration::Long => 0.12,
    }
}

/// Break speed: chance for the side that just won the ball to spring a fast
/// counter into its attacking third instead of resetting to midfield. Neutral
/// (Medium/Slow) ⇒ no roll; only Fast enables counters.
pub(crate) fn tactics_break_speed_counter(tactics: &TacticsConfig) -> f64 {
    match tactics.break_speed {
        BreakSpeed::Slow => 0.0,
        BreakSpeed::Medium => 0.0,
        BreakSpeed::Fast => 0.10,
    }
}

// --- What the defensive dials cost ---
//
// Three of the dials above used to only ever help the side that set them, which
// made them free wins rather than choices. Measured between equal squads, a
// club that sat deep and countered took about eight more league points a season
// than one that attacked — off a play style the world generator assigns at
// random and shows to nobody. The three functions below are the other half of
// those trades. Each is neutral (×1.0, or 0.0 for a roll) on a default config,
// so a side that has set nothing still simulates exactly as before.

/// What a deep line concedes: the ball. A side defending on its own box wins it
/// back less often than one squeezing high up the pitch. Applied to the
/// defending side's weight in the possession contest, opposite
/// [`tactics_defensive_conversion_mod`], which is what a deep line buys.
pub(crate) fn tactics_defensive_line_recovery(tactics: &TacticsConfig) -> f64 {
    match tactics.defensive_line {
        DefensiveLine::VeryLow => 0.88,
        DefensiveLine::Low => 0.93,
        DefensiveLine::Medium => 1.0,
        DefensiveLine::High => 1.06,
    }
}

/// How far a break has to travel, from the depth the side was defending at.
///
/// Scales [`tactics_break_speed_counter`]: springing a counter from your own
/// box means eighty yards of open field, and fewer of those arrive than the
/// same break launched from halfway. Without this a deep line was pure profit
/// for a counter-attacking side — the ball-recovery cost above does not touch
/// it, because a side that lives on turnovers is not hurt by conceding
/// possession. This is the cost it actually pays.
pub(crate) fn tactics_break_distance(tactics: &TacticsConfig) -> f64 {
    match tactics.defensive_line {
        DefensiveLine::VeryLow => 0.70,
        DefensiveLine::Low => 0.80,
        DefensiveLine::Medium => 1.0,
        DefensiveLine::High => 1.15,
    }
}

/// What a counter-press costs when it fails: shape. A side that commits bodies
/// to winning the ball back immediately and does not get it is played through,
/// so the opponent breaks away whatever its own break-speed setting says.
/// Added to [`tactics_break_speed_counter`] on the turnover the counter-press
/// lost, and the mirror of [`tactics_counter_press_rewin`], which is what it
/// buys.
pub(crate) fn tactics_counter_press_exposure(tactics: &TacticsConfig) -> f64 {
    match tactics.counter_press_duration {
        CounterPressDuration::None => 0.0,
        CounterPressDuration::Short => 0.05,
        CounterPressDuration::Long => 0.11,
    }
}

/// Width against shape, as a matchup rather than two separate dials.
///
/// A compact block defends the middle and can be pulled apart by width; a
/// narrow attack plays straight into it. Without this, `Compact` was a free
/// defensive gain and `Wide` a pure handicap — the engine charged for the
/// crosses width produces without modelling the space it creates.
///
/// Multiplies the defender's rating in the attacking third, so below 1.0 means
/// the attack has the better of the matchup.
pub(crate) fn tactics_width_versus_shape(
    attacking: &TacticsConfig,
    defending: &TacticsConfig,
) -> f64 {
    match (&attacking.width, &defending.defensive_shape) {
        (TacticsPitchWidth::Wide, DefensiveShape::Compact) => 0.93,
        (TacticsPitchWidth::Wide, DefensiveShape::Normal) => 0.97,
        (TacticsPitchWidth::Narrow, DefensiveShape::Compact) => 1.05,
        (TacticsPitchWidth::Narrow, DefensiveShape::Normal) => 1.02,
        // A stretched block has no middle to overload and no width to exploit,
        // and a normal attack has no shape preference to reward either way.
        _ => 1.0,
    }
}

// ---------------------------------------------------------------------------
// Home advantage modifier
// ---------------------------------------------------------------------------

pub(crate) fn home_mod(side: Side, config: &MatchConfig) -> f64 {
    match side {
        Side::Home => config.home_advantage,
        Side::Away => 1.0,
    }
}

/// A booked player is carded at this share of the usual chance: he goes into a tackle knowing a
/// second yellow sends him off, and a referee weighs a second caution harder. Without it, the
/// real yellow-card rate would send off about twice the real number of players on a second
/// yellow, since fouls fall on the few players in each duel.
pub(crate) const BOOKED_CARD_FACTOR: f64 = 0.2;

#[cfg(test)]
mod duel_strength_tests {
    use super::PlayerSnap;

    type Skill = (&'static str, for<'a> fn(&mut PlayerSnap<'a>));
    const SKILLS: [Skill; 13] = [
        ("pace", |one| one.pace = 40),
        ("agility", |one| one.agility = 40),
        ("passing", |one| one.passing = 40),
        ("tackling", |one| one.tackling = 40),
        ("dribbling", |one| one.dribbling = 40),
        ("defending", |one| one.defending = 40),
        ("positioning", |one| one.positioning = 40),
        ("vision", |one| one.vision = 40),
        ("decisions", |one| one.decisions = 40),
        ("composure", |one| one.composure = 40),
        ("teamwork", |one| one.teamwork = 40),
        ("aerial", |one| one.aerial = 40),
        ("stamina", |one| one.stamina = 40),
    ];

    /// The skills that count, each found by giving it to a player who has nothing else.
    fn read_by(strength: for<'a> fn(&PlayerSnap<'a>) -> f64) -> Vec<&'static str> {
        let mut read = Vec::new();
        for (name, learn) in SKILLS {
            let mut player = PlayerSnap::nobody();
            learn(&mut player);
            let worth = strength(&player);
            if worth != 0.0 {
                // A quarter of 40, to the fourth power: each skill weighs the same.
                assert_eq!(worth, 10_000.0, "{name}");
                read.push(name);
            }
        }
        read
    }

    /// Given a player with a single skill,
    /// When his strength in each duel is read,
    /// Then only that duel's own four skills count, and each as much as the others.
    #[test]
    fn each_duel_reads_its_own_four_skills() {
        assert_eq!(
            read_by(|one| one.midfield_duel_on_the_ball()),
            ["passing", "dribbling", "vision", "teamwork"]
        );
        assert_eq!(
            read_by(|one| one.midfield_duel_off_the_ball()),
            ["tackling", "positioning", "decisions", "teamwork"]
        );
        assert_eq!(
            read_by(|one| one.final_third_duel_on_the_ball()),
            ["pace", "agility", "dribbling", "composure"]
        );
        assert_eq!(
            read_by(|one| one.final_third_duel_off_the_ball()),
            ["tackling", "defending", "positioning", "aerial"]
        );
    }
}

#[cfg(test)]
mod phase_modifier_tests {
    /// Given every role and the phases its position is consulted on,
    /// When the modifiers the engine can actually apply are collected,
    /// Then none is a penalty without a boost: no role is strictly worse than Standard.
    #[test]
    fn no_role_is_strictly_worse_than_standard_where_the_engine_consults_it() {
        for role in PlayerRole::ALL {
            for &group in role.position_groups() {
                let applied: Vec<f64> = consulted_phases(group)
                    .iter()
                    .map(|phase| role_modifier(group, role, *phase))
                    .filter(|modifier| *modifier != 1.0)
                    .collect();
                assert!(
                    applied.is_empty() || applied.iter().any(|modifier| *modifier > 1.0),
                    "{role:?} as a {group:?} only ever gets penalties from the engine: {applied:?}"
                );
            }
        }
    }

    /// Given a table entry for a phase the position is never consulted on,
    /// When the resolvers ask for it, Then it is inert.
    #[test]
    fn an_entry_for_a_phase_nobody_asks_about_never_fires() {
        assert_eq!(
            role_modifier(
                Position::Defender,
                PlayerRole::AttackingFB,
                PlayStylePhase::Attack
            ),
            1.0
        );
        assert_eq!(
            role_modifier(
                Position::Goalkeeper,
                PlayerRole::SweeperKeeper,
                PlayStylePhase::Defense
            ),
            1.0
        );
    }

    /// Given the entries the engine does consult, When asked, Then they still apply.
    #[test]
    fn an_entry_for_a_consulted_phase_still_fires() {
        assert_eq!(
            role_modifier(
                Position::Defender,
                PlayerRole::Stopper,
                PlayStylePhase::Defense
            ),
            1.08
        );
        assert_eq!(
            role_modifier(
                Position::Forward,
                PlayerRole::Poacher,
                PlayStylePhase::Attack
            ),
            1.12
        );
    }

    use super::*;

    fn cfg(f: impl FnOnce(&mut TacticsConfig)) -> TacticsConfig {
        let mut c = TacticsConfig::default();
        f(&mut c);
        c
    }

    /// The load-bearing invariant: a default TacticsConfig must leave every new
    /// dial neutral (×1.0 for ratings, 0.0 for the probabilistic transitions),
    /// so default teams simulate byte-identically to the pre-dial engine.
    #[test]
    fn default_config_is_fully_neutral() {
        let d = TacticsConfig::default();
        assert_eq!(tactics_tempo_progression(&d), 1.0);
        assert_eq!(tactics_tempo_retention(&d), 1.0);
        assert_eq!(tactics_pressing_contest(&d), 1.0);
        assert_eq!(tactics_pressing_press(&d), 1.0);
        assert_eq!(tactics_pressing_fatigue(&d), 1.0);
        assert_eq!(tactics_shape_modifier(&d), 1.0);
        assert_eq!(tactics_counter_press_rewin(&d), 0.0);
        assert_eq!(tactics_break_speed_counter(&d), 0.0);
    }

    #[test]
    fn tempo_directions() {
        // Direct is neutral; Patient progresses slower but retains more.
        assert!(tactics_tempo_progression(&cfg(|c| c.tempo = Tempo::Patient)) < 1.0);
        assert_eq!(
            tactics_tempo_progression(&cfg(|c| c.tempo = Tempo::Direct)),
            1.0
        );
        assert!(tactics_tempo_retention(&cfg(|c| c.tempo = Tempo::Patient)) > 1.0);
        assert_eq!(
            tactics_tempo_retention(&cfg(|c| c.tempo = Tempo::Direct)),
            1.0
        );
    }

    #[test]
    fn pressing_directions_monotonic() {
        let passive = cfg(|c| c.pressing_intensity = PressingIntensity::Passive);
        let medium = cfg(|c| c.pressing_intensity = PressingIntensity::Medium);
        let aggressive = cfg(|c| c.pressing_intensity = PressingIntensity::Aggressive);
        for f in [
            tactics_pressing_contest,
            tactics_pressing_press,
            tactics_pressing_fatigue,
        ] {
            assert!(f(&passive) < f(&medium), "passive should be < medium");
            assert!(f(&medium) < f(&aggressive), "medium should be < aggressive");
            assert_eq!(f(&medium), 1.0, "medium must be neutral");
        }
    }

    #[test]
    fn shape_directions_monotonic() {
        let stretched = cfg(|c| c.defensive_shape = DefensiveShape::Stretched);
        let normal = cfg(|c| c.defensive_shape = DefensiveShape::Normal);
        let compact = cfg(|c| c.defensive_shape = DefensiveShape::Compact);
        assert!(tactics_shape_modifier(&stretched) < 1.0);
        assert_eq!(tactics_shape_modifier(&normal), 1.0);
        assert!(tactics_shape_modifier(&compact) > 1.0);
    }

    /// A dial that only ever helps is not a tactic, it is a free win. These
    /// three cover the ones that used to be exactly that.
    #[test]
    fn every_advantage_is_paid_for_somewhere() {
        // Sitting deep is safer to defend against and concedes the ball for it.
        let very_low = cfg(|c| c.defensive_line = DefensiveLine::VeryLow);
        let high = cfg(|c| c.defensive_line = DefensiveLine::High);
        assert!(
            tactics_defensive_conversion_mod(&very_low) < tactics_defensive_conversion_mod(&high),
            "a deep line must be the safer one to defend with"
        );
        assert!(
            tactics_defensive_line_recovery(&very_low) < tactics_defensive_line_recovery(&high),
            "and must win the ball back less often, or it costs nothing"
        );
        assert!(
            tactics_break_distance(&very_low) < tactics_break_distance(&high),
            "and must complete fewer breaks, because the ball has further to go — \
             conceding possession is not a cost to a side that lives on turnovers"
        );

        // Counter-pressing wins the ball back and leaves space behind when it
        // does not.
        let long = cfg(|c| c.counter_press_duration = CounterPressDuration::Long);
        let short = cfg(|c| c.counter_press_duration = CounterPressDuration::Short);
        assert!(tactics_counter_press_rewin(&long) > tactics_counter_press_rewin(&short));
        assert!(
            tactics_counter_press_exposure(&long) > tactics_counter_press_exposure(&short),
            "the longer the press, the further out of shape when it is beaten"
        );

        // Width is a matchup, not a handicap: going wide pulls a compact block
        // apart, going narrow plays straight into it.
        let wide = cfg(|c| c.width = TacticsPitchWidth::Wide);
        let narrow = cfg(|c| c.width = TacticsPitchWidth::Narrow);
        let compact = cfg(|c| c.defensive_shape = DefensiveShape::Compact);
        assert!(
            tactics_width_versus_shape(&wide, &compact) < 1.0,
            "a compact block must be vulnerable to width, or Compact is free"
        );
        assert!(
            tactics_width_versus_shape(&narrow, &compact) > 1.0,
            "attacking narrow into a compact block must be the hard way to play"
        );
    }

    /// The neutrality invariant extends to the new dials: nothing new may fire
    /// for a side that has set nothing.
    #[test]
    fn the_new_costs_are_neutral_by_default() {
        let d = TacticsConfig::default();
        assert_eq!(tactics_defensive_line_recovery(&d), 1.0);
        assert_eq!(tactics_break_distance(&d), 1.0);
        assert_eq!(tactics_counter_press_exposure(&d), 0.0);
        assert_eq!(tactics_width_versus_shape(&d, &d), 1.0);
    }

    #[test]
    fn transition_dials_are_probabilities_with_neutral_zero() {
        // Counter-press: None rolls nothing; Long > Short > 0.
        assert_eq!(
            tactics_counter_press_rewin(&cfg(
                |c| c.counter_press_duration = CounterPressDuration::None
            )),
            0.0
        );
        let short = tactics_counter_press_rewin(&cfg(|c| {
            c.counter_press_duration = CounterPressDuration::Short
        }));
        let long = tactics_counter_press_rewin(&cfg(|c| {
            c.counter_press_duration = CounterPressDuration::Long
        }));
        assert!(0.0 < short && short < long && long < 1.0);
        // Break speed: only Fast rolls; Slow and Medium are no-ops.
        assert_eq!(
            tactics_break_speed_counter(&cfg(|c| c.break_speed = BreakSpeed::Slow)),
            0.0
        );
        assert_eq!(
            tactics_break_speed_counter(&cfg(|c| c.break_speed = BreakSpeed::Medium)),
            0.0
        );
        let fast = tactics_break_speed_counter(&cfg(|c| c.break_speed = BreakSpeed::Fast));
        assert!(0.0 < fast && fast < 1.0);
    }
}

#[cfg(test)]
mod emergency_keeper_tests {
    use super::snap_from_squad;
    use crate::types::{PlayerData, PlayerRole, Position};
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use std::collections::HashSet;

    fn player(id: &str, position: Position) -> PlayerData {
        PlayerData {
            id: id.to_string(),
            name: id.to_string(),
            position,
            ovr: 70,
            condition: 100,
            fitness: 100,
            injury_risk: 1.0,
            // Natural in his own line; in goal, half the player he is (a factor no real cost
            // reaches, so only the goalkeeping entry can produce it).
            line_familiarity: [0.5, 1.0, 1.0, 1.0],
            morale_factor: 1.0,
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
            handling: 70,
            reflexes: 70,
            aerial: 70,
            traits: vec![],
            role: PlayerRole::Standard,
        }
    }

    /// Given a keeper and his first stand-in both sent off,
    /// when the next shots come in, then the next player left stays in goal.
    #[test]
    fn the_next_player_takes_over_after_the_stand_in_sees_red() {
        let players = [
            player("keeper", Position::Goalkeeper),
            player("first", Position::Defender),
            player("next", Position::Midfielder),
            player("last", Position::Forward),
        ];
        let mut off = HashSet::from(["keeper".to_string()]);
        let mut rng = StdRng::seed_from_u64(1773);
        for expected in ["first", "next"] {
            for _ in 0..16 {
                let keeper =
                    snap_from_squad(&players, &off, Position::Goalkeeper, &mut rng).unwrap();
                assert_eq!(keeper.id, expected);
                assert_eq!(keeper.familiarity, 0.5);
            }
            off.insert(expected.to_string());
        }
    }

    /// Given a side with no goalkeeper, only defenders who are half the player in goal,
    /// When a resolver asks for its goalkeeper,
    /// Then the defender who goes in keeps his own attributes but plays at his goalkeeping
    /// factor: out of position, not in his own line.
    #[test]
    fn a_keeper_picked_from_the_outfield_plays_at_his_goalkeeping_factor() {
        let players = vec![
            player("d1", Position::Defender),
            player("d2", Position::Defender),
        ];
        let mut rng = StdRng::seed_from_u64(1);

        let keeper = snap_from_squad(&players, &HashSet::new(), Position::Goalkeeper, &mut rng)
            .expect("someone goes in goal");

        assert_eq!(keeper.familiarity, 0.5);
    }

    /// Given the same side with every player sent off,
    /// When a resolver still asks for its goalkeeper (the last resort, anyone on the teamsheet),
    /// Then that player too plays at his goalkeeping factor.
    #[test]
    fn a_keeper_picked_as_the_last_resort_plays_at_his_goalkeeping_factor() {
        let players = vec![player("d1", Position::Defender)];
        let sent_off: HashSet<String> = ["d1".to_string()].into();
        let mut rng = StdRng::seed_from_u64(1);

        let keeper = snap_from_squad(&players, &sent_off, Position::Goalkeeper, &mut rng)
            .expect("the teamsheet still names someone");

        assert_eq!(keeper.familiarity, 0.5);
    }
}

#[cfg(test)]
mod picked_player_tests {
    use super::snap_from_squad;
    use crate::test_support::player;
    use crate::types::Position;
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use std::collections::HashSet;

    /// Given a goalkeeper with one trait,
    /// When he is picked for an action,
    /// Then he has that trait there, and no other.
    #[test]
    fn a_picked_player_keeps_his_traits() {
        let mut keeper = player("keeper", Position::Goalkeeper);
        keeper.traits = vec!["SafeHands".to_string()];
        let side = [keeper];
        let mut rng = StdRng::seed_from_u64(1);

        let picked = snap_from_squad(&side, &HashSet::new(), Position::Goalkeeper, &mut rng)
            .expect("the keeper is on the pitch");

        assert!(picked.has_trait("SafeHands"));
        assert!(!picked.has_trait("CatReflexes"));
    }
}

#[cfg(test)]
mod forward_press_factor_tests {
    use super::forward_press_factor;
    use crate::test_support::{player, same};
    use crate::types::{PlayerData, PlayerRole, Position};

    fn forward_as(role: PlayerRole) -> PlayerData {
        let mut forward = player("fwd", Position::Forward);
        forward.role = role;
        forward
    }

    /// Given no forwards, or a front line on Standard,
    /// When what they add to the press is read,
    /// Then it adds nothing: 1.0.
    #[test]
    fn a_front_line_on_standard_adds_nothing_to_the_press() {
        let standard = [
            forward_as(PlayerRole::Standard),
            forward_as(PlayerRole::Standard),
        ];

        assert_eq!(forward_press_factor(std::iter::empty()), 1.0);
        assert_eq!(forward_press_factor(standard.iter()), 1.0);
    }

    /// Given one Pressing Forward (a Press entry of 1.15), and two,
    /// When what they add to the press is read,
    /// Then each adds a quarter of his entry above Standard: 3.75% for one, 7.5% for two.
    #[test]
    fn each_pressing_forward_adds_a_quarter_of_his_press_entry() {
        let one = [
            forward_as(PlayerRole::PressingForward),
            forward_as(PlayerRole::Standard),
        ];
        let two = [
            forward_as(PlayerRole::PressingForward),
            forward_as(PlayerRole::PressingForward),
        ];

        assert!(same(forward_press_factor(one.iter()), 1.0375));
        assert!(same(forward_press_factor(two.iter()), 1.075));
    }
}

#[cfg(test)]
mod rating_factor_tests {
    use super::{MORALE_FACTOR_RANGE, rating_factor};

    /// Given a neutral mood
    /// When the rating factor is read
    /// Then it is exactly the familiarity, bit for bit: a side that carries no morale plays as it
    ///      always did
    #[test]
    fn a_neutral_mood_leaves_familiarity_exactly_as_it_was() {
        for familiarity in [1.0, 0.9, 0.9666666666666667, 0.5] {
            assert_eq!(rating_factor(familiarity, 1.0), familiarity);
        }
    }

    /// Given a mood above or below neutral
    /// When the rating factor is read
    /// Then it is familiarity times mood: one factor for the two
    #[test]
    fn a_mood_multiplies_familiarity() {
        assert!((rating_factor(0.9, 1.03) - 0.927).abs() < 1e-12);
        assert!((rating_factor(1.0, 0.97) - 0.97).abs() < 1e-12);
    }

    /// Given a mood beyond what the engine allows, or one that is not a number
    /// When the rating factor is read
    /// Then the mood is held within the range, and a non-number counts as neutral
    #[test]
    fn a_mood_is_held_within_the_range_and_a_non_number_is_neutral() {
        assert_eq!(rating_factor(1.0, 9.0), MORALE_FACTOR_RANGE.1);
        assert_eq!(rating_factor(1.0, -1.0), MORALE_FACTOR_RANGE.0);
        assert_eq!(rating_factor(1.0, f64::NAN), 1.0);
        assert_eq!(rating_factor(1.0, f64::INFINITY), 1.0);
    }
}

#[cfg(test)]
mod shot_pick_tests {
    use std::collections::HashSet;

    use rand::SeedableRng;
    use rand::rngs::StdRng;

    use super::{pick_assister, pick_shooter};
    use crate::test_support::player;
    use crate::types::{PlayerData, Position};

    fn squad() -> Vec<PlayerData> {
        vec![
            player("keeper", Position::Goalkeeper),
            player("defender", Position::Defender),
            player("midfielder", Position::Midfielder),
            player("striker", Position::Forward),
        ]
    }

    fn off(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| (*id).to_string()).collect()
    }

    /// Given a side whose striker is sent off,
    /// When its shots are taken,
    /// Then they are shared by the outfield players left, and neither he nor the keeper shoots.
    #[test]
    fn a_player_sent_off_does_not_shoot() {
        let (squad, off) = (squad(), off(&["striker"]));
        let mut rng = StdRng::seed_from_u64(1);
        let shooters: HashSet<String> = (0..500)
            .filter_map(|_| pick_shooter(&squad, &off, &mut rng))
            .map(|shooter| shooter.id.to_owned())
            .collect();
        assert_eq!(
            shooters,
            HashSet::from(["defender".to_string(), "midfielder".to_string()])
        );
    }

    /// Given a side with only its goalkeeper left,
    /// When a shot is taken,
    /// Then he takes it, and nobody has the assist.
    #[test]
    fn the_last_player_left_shoots_unassisted() {
        let (squad, off) = (squad(), off(&["defender", "midfielder", "striker"]));
        let mut rng = StdRng::seed_from_u64(1);
        let shooter = pick_shooter(&squad, &off, &mut rng).expect("the keeper is left");
        assert_eq!(shooter.id, "keeper");
        assert!(pick_assister(&squad, &off, shooter.id, &mut rng).is_none());
    }

    /// Given a side whose keeper is sent off with nobody to replace him,
    /// When its shots are taken,
    /// Then the player who went in goal takes none and the others share them.
    #[test]
    fn the_outfielder_in_goal_does_not_shoot() {
        let (squad, off) = (squad(), off(&["keeper"]));
        let mut rng = StdRng::seed_from_u64(1);
        let shooters: HashSet<String> = (0..500)
            .filter_map(|_| pick_shooter(&squad, &off, &mut rng))
            .map(|shooter| shooter.id.to_owned())
            .collect();
        assert_eq!(
            shooters,
            HashSet::from(["midfielder".to_string(), "striker".to_string()])
        );
    }

    /// Given three midfielders of whom one shoots and one is sent off,
    /// When the assister is picked,
    /// Then it is always the third, never a player of another line.
    #[test]
    fn the_midfielder_left_sets_the_shot_up() {
        let mut squad = squad();
        squad.push(player("dismissed", Position::Midfielder));
        squad.push(player("available", Position::Midfielder));
        let mut rng = StdRng::seed_from_u64(1);
        for _ in 0..200 {
            let assister = pick_assister(&squad, &off(&["dismissed"]), "midfielder", &mut rng);
            assert_eq!(assister.as_deref(), Some("available"));
        }
    }

    /// Given a side whose only midfielder shoots,
    /// When the assister is picked,
    /// Then it is another player on the pitch.
    #[test]
    fn a_shooting_midfielder_is_set_up_by_somebody_else() {
        let squad = squad();
        let mut rng = StdRng::seed_from_u64(1);
        for _ in 0..200 {
            let assister = pick_assister(&squad, &off(&[]), "midfielder", &mut rng);
            assert_ne!(assister.expect("three others"), "midfielder");
        }
    }
}

#[cfg(test)]
mod hurt_in_a_foul_tests {
    use super::{PlayerSnap, hurt_in_a_foul};
    use crate::test_support::full_side;
    use crate::types::{PlayerData, Side};
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use std::collections::{HashMap, HashSet};

    fn snap<'a>(players: &'a [PlayerData], id: &str) -> PlayerSnap<'a> {
        let player = players.iter().find(|player| player.id == id).unwrap();
        PlayerSnap::playing_in(player, player.position)
    }

    /// Who is hurt in `fouls` fouls on the home player `fouled` names for each, at `probability`,
    /// with the home goalkeeper carrying `keeper_risk` and everyone else a risk of 1.0.
    fn hurt_in(
        fouls: usize,
        probability: f64,
        keeper_risk: f64,
        off_the_pitch: &[&str],
        fouled: impl Fn(usize) -> String,
    ) -> Vec<(Side, String)> {
        let (mut home, away) = (full_side("h").players, full_side("a").players);
        home[0].injury_risk = keeper_risk;
        let off: HashSet<String> = off_the_pitch.iter().map(|id| id.to_string()).collect();
        let mut rng = StdRng::seed_from_u64(1843);
        (0..fouls)
            .filter_map(|foul| {
                let fouled = snap(&home, &fouled(foul));
                hurt_in_a_foul(
                    probability,
                    (Side::Home, &fouled),
                    &home,
                    &away,
                    &off,
                    &mut rng,
                )
            })
            .collect()
    }

    fn on_the_first_midfielder(_: usize) -> String {
        "h_mid0".to_string()
    }

    /// Given one keeper on each side, when a foul causes an injury,
    /// then the home keeper comes first in the draw and the next roll stays in step.
    #[test]
    fn the_injury_draw_visits_home_before_away() {
        use rand::{Rng, RngExt};

        let home = full_side("h");
        let away = full_side("a");
        let fouled = snap(&home.players, "h_gk");
        let mut rng = StdRng::seed_from_u64(1843);
        let mut rolls = StdRng::seed_from_u64(1843);
        let mut saw_away = false;
        for _ in 0..32 {
            let expected = if rolls.random_range(0.0..1.0f64) < 0.21
                || rolls.random_range(0.0..2.0f64) < 1.0
            {
                (Side::Home, "h_gk".to_string())
            } else {
                saw_away = true;
                (Side::Away, "a_gk".to_string())
            };
            let _ = rolls.random_range(0.0..1.0f64);
            let hurt = hurt_in_a_foul(
                1.0,
                (Side::Home, &fouled),
                &home.players[..1],
                &away.players[..1],
                &HashSet::new(),
                &mut rng,
            );
            assert_eq!(hurt, Some(expected));
        }
        assert!(saw_away);
        assert_eq!(rng.next_u64(), rolls.next_u64());
    }

    /// Given fouls shared as the match shares them, 56% on midfielders and 44% on forwards,
    /// When somebody is hurt in each,
    /// Then against a goalkeeper a defender is hurt 1.91 times as often, a midfielder 1.78 and a
    ///      forward 1.82, as in the source. The keepers' count, about 2,060, is within 2.2% of its
    ///      mean, so the band is over five standard errors wide.
    #[test]
    fn each_line_is_hurt_as_often_as_the_source_has_it() {
        let hurt = hurt_in(40_000, 1.0, 1.0, &[], |foul| match foul % 25 {
            0..=13 => format!("h_mid{}", foul % 4),
            _ => format!("h_fwd{}", foul % 2),
        });
        let each_of = |line: &str, players: f64| {
            hurt.iter().filter(|(_, id)| id.contains(line)).count() as f64 / players
        };
        let keeper = each_of("_gk", 2.0);
        for (line, players, source) in [
            ("_def", 8.0, 1.91),
            ("_mid", 8.0, 1.78),
            ("_fwd", 4.0, 1.82),
        ] {
            let ratio = each_of(line, players) / keeper;
            assert!((ratio - source).abs() < 0.25, "{line}: {ratio:.2}");
        }
    }

    /// Given fouls on one midfielder only,
    /// When somebody is hurt in each of 10,000,
    /// Then he is hurt 2,100 times more than the midfielder beside him, the fouled player's own
    ///      share; the band is five standard errors either way.
    #[test]
    fn the_fouled_player_is_hurt_more_than_the_man_beside_him() {
        let mut times: HashMap<String, i32> = HashMap::new();
        for (_, id) in hurt_in(10_000, 1.0, 1.0, &[], on_the_first_midfielder) {
            *times.entry(id).or_default() += 1;
        }
        let more = times["h_mid0"] - times["h_mid1"];
        assert!((1_850..=2_350).contains(&more), "{more} more");
    }

    /// Given a goalkeeper with three times the injury risk of the other goalkeeper,
    /// When somebody may be hurt in each foul,
    /// Then he is hurt about three times as often, on counts near 1,030 and 340: four standard
    ///      errors of the ratio are 0.8.
    #[test]
    fn a_player_who_was_not_fouled_is_weighed_by_his_own_risk() {
        let hurt = hurt_in(40_000, 1.0 / 3.0, 3.0, &[], on_the_first_midfielder);
        let times = |keeper: &str| hurt.iter().filter(|(_, id)| id == keeper).count() as f64;
        let ratio = times("h_gk") / times("a_gk");
        assert!((2.2..=3.8).contains(&ratio), "ratio {ratio:.2}");
    }

    /// Given players who all carry the match's own risk,
    /// When somebody may be hurt in each of 20,000 fouls at 30%,
    /// Then about 6,000 are, as when only the fouled player could be: six standard errors are 390.
    #[test]
    fn as_many_are_hurt_as_when_only_the_fouled_player_could_be() {
        let hurt = hurt_in(20_000, 0.3, 1.0, &[], on_the_first_midfielder).len();
        assert!((5_610..=6_390).contains(&hurt), "{hurt} hurt");
    }

    /// Given a goalkeeper, a defender and a forward off the pitch, one of them for the foul itself,
    /// When somebody is hurt in each of 2,000 fouls,
    /// Then it is never one of them.
    #[test]
    fn nobody_off_the_pitch_is_hurt() {
        let off = ["h_gk", "a_def0", "a_fwd0"];
        let hurt = hurt_in(2_000, 1.0, 1.0, &off, on_the_first_midfielder);
        assert_eq!(hurt.len(), 2_000);
        assert!(hurt.iter().all(|(_, id)| !off.contains(&id.as_str())));
    }

    /// Given players of both sides hurt in fouls on a home player,
    /// When each is named,
    /// Then the side named is his own.
    #[test]
    fn a_hurt_player_is_named_for_his_own_side() {
        let hurt = hurt_in(2_000, 1.0, 1.0, &[], on_the_first_midfielder);
        for (side, id) in &hurt {
            let his_own = if id.starts_with("h_") {
                Side::Home
            } else {
                Side::Away
            };
            assert_eq!(*side, his_own, "{id}");
        }
        assert!(hurt.iter().any(|(side, _)| *side == Side::Away));
    }
}

#[cfg(test)]
mod box_fouler_tests {
    use super::box_fouler_line;
    use crate::types::Position;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    /// Given 10,000 fouls in the box,
    /// When the line of each fouler is drawn,
    /// Then the goalkeeper commits about a fifth, 2,000 with a standard error of 40, and the
    ///      defence the rest.
    #[test]
    fn a_fifth_of_the_fouls_in_the_box_are_the_goalkeepers() {
        let mut rng = StdRng::seed_from_u64(1843);
        let lines: Vec<Position> = (0..10_000).map(|_| box_fouler_line(&mut rng)).collect();
        let by = |line: Position| lines.iter().filter(|drawn| **drawn == line).count();
        let keepers = by(Position::Goalkeeper);
        assert!((1_800..=2_200).contains(&keepers), "{keepers} by keepers");
        assert_eq!(by(Position::Defender), 10_000 - keepers);
    }
}
