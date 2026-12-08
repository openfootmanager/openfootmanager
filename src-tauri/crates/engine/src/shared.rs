use rand::{Rng, RngExt};

use crate::types::{
    BreakSpeed, CounterPressDuration, DefensiveLine, DefensiveShape, MarkingStyle, MatchConfig,
    PlayStyle, PlayerData, PlayerRole, Position, PressingIntensity, Side, TacticsBuildUpStyle,
    TacticsConfig, TacticsPitchWidth, Tempo,
};

// ---------------------------------------------------------------------------
// PlayerSnap — lightweight snapshot of a player to avoid borrow conflicts
// ---------------------------------------------------------------------------

#[derive(Clone)]
#[allow(dead_code)]
pub(crate) struct PlayerSnap {
    pub id: String,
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
    pub traits: Vec<String>,
    pub role: PlayerRole,
    pub injury_risk: f64,
    /// The factor on this player's match rating for the line he was picked from.
    pub familiarity: f64,
    /// The factor on this player's match rating for his mood (`PlayerData::morale_factor`).
    pub morale_factor: f64,
}

impl PlayerSnap {
    /// Nobody — every attribute at zero and no id.
    ///
    /// A side with no players cannot play, and `simulate` refuses such a match
    /// before a single minute runs, so this should never reach a match report.
    /// It exists so that the picker has something to return instead of indexing
    /// an empty squad: a blank name in an event is a bug worth reporting, a
    /// panic in a Tauri command is a window that stops responding.
    pub fn nobody() -> Self {
        Self {
            id: String::new(),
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
            traits: Vec::new(),
            role: PlayerRole::Standard,
            injury_risk: 1.0,
            familiarity: 1.0,
            morale_factor: 1.0,
        }
    }

    pub fn from(p: &PlayerData) -> Self {
        Self {
            id: p.id.clone(),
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
            traits: p.traits.clone(),
            role: p.role,
            injury_risk: p.injury_risk,
            familiarity: p.familiarity_factor(),
            morale_factor: p.morale_factor,
        }
    }

    /// `p` picked to play in `line`, at his factor there. Picked from his own line this is
    /// `from`; picked from another (an outfielder in goal, a midfielder up front because no
    /// forward is left), he keeps his own attributes but plays out of position.
    pub(crate) fn playing_in(p: &PlayerData, line: Position) -> Self {
        Self {
            familiarity: p.familiarity_in(line),
            ..Self::from(p)
        }
    }

    pub fn has_trait(&self, name: &str) -> bool {
        self.traits.iter().any(|t| t == name)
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

/// Compute a multiplicative trait bonus for a specific action context.
/// Returns a modifier >= 1.0 (bonus) based on relevant traits.
/// Pick a player from `players`, preferring `preferred` and skipping anyone
/// already sent off. `None` only when the side has nobody at all.
///
/// One definition on purpose. `engine` and `live_match` each carried a
/// byte-identical copy of this, and both ended with `players[0]` when the pool
/// came up empty — which is an index out of bounds on a club with no players.
/// That panic unwound out of the engine, through the day loop, and out of the
/// Tauri command running it, which then never returned a response at all.
pub(crate) fn snap_from_squad<R: Rng>(
    players: &[PlayerData],
    sent_off: &std::collections::HashSet<String>,
    preferred: Position,
    rng: &mut R,
) -> Option<PlayerSnap> {
    let available: Vec<&PlayerData> = players
        .iter()
        .filter(|player| !sent_off.contains(&player.id))
        .collect();
    // A side somebody was placed in shares the line's work by presence. A side nobody was placed
    // in skips this and takes the draw below, the one it always took, so its matches do not move.
    if available
        .iter()
        .any(|player| player.line_presence.is_some())
        && let Some(picked) = pick_by_presence(&available, preferred, rng)
    {
        return Some(PlayerSnap::playing_in(picked, preferred));
    }
    let candidates: Vec<&PlayerData> = available
        .iter()
        .filter(|player| player.position == preferred)
        .copied()
        .collect();

    let pool = if candidates.is_empty() {
        &available
    } else {
        &candidates
    };
    if !pool.is_empty() {
        let picked = pool[rng.random_range(0..pool.len())];
        return Some(PlayerSnap::playing_in(picked, preferred));
    }
    // Everyone available has been sent off: anyone on the teamsheet will do.
    players
        .first()
        .map(|player| PlayerSnap::playing_in(player, preferred))
}

/// One of `available` for `line`, each weighed by his presence there (`PlayerData::line_presence`).
/// `None` when nobody is present in the line at all: the caller then picks as for an unplaced side.
fn pick_by_presence<'a, R: Rng>(
    available: &[&'a PlayerData],
    line: Position,
    rng: &mut R,
) -> Option<&'a PlayerData> {
    let total: f64 = available
        .iter()
        .map(|player| player.presence_in(line))
        .sum();
    if total <= 0.0 {
        return None;
    }
    let mut roll = rng.random_range(0.0..total);
    let mut last_present = None;
    for player in available {
        let weight = player.presence_in(line);
        if weight <= 0.0 {
            continue;
        }
        if roll < weight {
            return Some(player);
        }
        roll -= weight;
        last_present = Some(*player);
    }
    // The roll can land on the total itself after the subtractions round: the last one present.
    last_present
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

pub(crate) fn trait_bonus(snap: &PlayerSnap, context: TraitContext) -> f64 {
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
            line_presence: None,
            pitch_spot: None,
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
mod line_presence_tests {
    use super::snap_from_squad;
    use crate::test_support::full_side;
    use crate::types::{PlayerData, Position, TeamData};
    use rand::rngs::StdRng;
    use rand::{RngExt, SeedableRng};
    use std::collections::{HashMap, HashSet};

    const ASKS: usize = 20_000;
    /// Three standard errors of a share near a half over `ASKS` asks, with room to spare.
    const TOLERANCE: f64 = 0.02;

    /// The share of `ASKS` asks of `line` that each player of `side` answers.
    fn shares(side: &TeamData, sent_off: &HashSet<String>, line: Position) -> HashMap<String, f64> {
        let mut rng = StdRng::seed_from_u64(11);
        let mut counts: HashMap<String, usize> = HashMap::new();
        for _ in 0..ASKS {
            let picked = snap_from_squad(&side.players, sent_off, line, &mut rng)
                .expect("a full side always has someone");
            *counts.entry(picked.id).or_default() += 1;
        }
        counts
            .into_iter()
            .map(|(id, count)| (id, count as f64 / ASKS as f64))
            .collect()
    }

    fn share_of(shares: &HashMap<String, f64>, id: &str) -> f64 {
        shares.get(id).copied().unwrap_or(0.0)
    }

    fn place(side: &mut TeamData, id: &str, presence: [f64; 4]) {
        let player = side
            .players
            .iter_mut()
            .find(|player| player.id == id)
            .expect("the player is in the side");
        player.line_presence = Some(presence);
    }

    /// Given a side nobody has been placed in,
    /// When each outfield line is asked for a player again and again from one seed,
    /// Then the picks are the ones a plain draw among that line's players gives, draw for draw:
    /// a side that sets no presence plays the match it always played.
    #[test]
    fn a_side_with_nobody_placed_is_picked_from_as_it_always_was() {
        let side = full_side("h");
        for line in [Position::Defender, Position::Midfielder, Position::Forward] {
            let own: Vec<&PlayerData> = side
                .players
                .iter()
                .filter(|player| player.position == line)
                .collect();
            let mut rng = StdRng::seed_from_u64(7);
            let mut plain = StdRng::seed_from_u64(7);
            for _ in 0..200 {
                let picked = snap_from_squad(&side.players, &HashSet::new(), line, &mut rng)
                    .expect("a full side always has someone");
                assert_eq!(picked.id, own[plain.random_range(0..own.len())].id);
            }
        }
    }

    /// Given two forwards each given, in the attack, the largest weight a float can hold: a
    /// caller may, since any positive finite weight counts,
    /// When the attack is asked for a player again and again,
    /// Then one of the two answers every ask and they share the asks evenly: weights whose sum
    /// is past what a float can hold must not stop the match.
    #[test]
    fn weights_too_large_to_add_up_still_share_the_line() {
        let mut side = full_side("h");
        place(&mut side, "h_fwd0", [0.0, 0.0, 0.0, f64::MAX]);
        place(&mut side, "h_fwd1", [0.0, 0.0, 0.0, f64::MAX]);

        let shares = shares(&side, &HashSet::new(), Position::Forward);

        assert!((share_of(&shares, "h_fwd0") - 0.5).abs() < TOLERANCE);
        assert!((share_of(&shares, "h_fwd1") - 0.5).abs() < TOLERANCE);
    }

    /// Given a forward given three times a whole player's weight in the attack, beside a forward
    /// nobody placed,
    /// When the attack is asked for a player again and again,
    /// Then the two share the asks evenly: a weight is a share of one player's work, and more
    /// than all of it counts as all of it.
    #[test]
    fn a_weight_above_a_whole_player_counts_as_a_whole_player() {
        let mut side = full_side("h");
        place(&mut side, "h_fwd0", [0.0, 0.0, 0.0, 3.0]);

        let shares = shares(&side, &HashSet::new(), Position::Forward);

        assert!((share_of(&shares, "h_fwd0") - 0.5).abs() < TOLERANCE);
        assert!((share_of(&shares, "h_fwd1") - 0.5).abs() < TOLERANCE);
    }

    /// Given a 4-4-2 whose midfielder is placed half in midfield and half in attack,
    /// When the attack is asked for a player,
    /// Then he answers a fifth of the asks (0.5 of the 2.5 present) and each forward two fifths:
    /// the attack's work is shared by presence, not left to the forwards alone.
    #[test]
    fn a_midfielder_placed_half_in_attack_does_a_share_of_the_attacks_work() {
        let mut side = full_side("h");
        place(&mut side, "h_mid0", [0.0, 0.0, 0.5, 0.5]);

        let attack = shares(&side, &HashSet::new(), Position::Forward);

        assert!((share_of(&attack, "h_mid0") - 0.2).abs() < TOLERANCE);
        assert!((share_of(&attack, "h_fwd0") - 0.4).abs() < TOLERANCE);
        assert!((share_of(&attack, "h_fwd1") - 0.4).abs() < TOLERANCE);
    }

    /// Given the same side,
    /// When the midfield is asked for a player,
    /// Then he answers a seventh of the asks (0.5 of the 3.5 present) and each other midfielder
    /// two sevenths: what he does in attack he no longer does in midfield.
    #[test]
    fn a_midfielder_placed_half_in_attack_does_less_of_the_midfields_work() {
        let mut side = full_side("h");
        place(&mut side, "h_mid0", [0.0, 0.0, 0.5, 0.5]);

        let midfield = shares(&side, &HashSet::new(), Position::Midfielder);

        assert!((share_of(&midfield, "h_mid0") - 1.0 / 7.0).abs() < TOLERANCE);
        for other in ["h_mid1", "h_mid2", "h_mid3"] {
            assert!((share_of(&midfield, other) - 2.0 / 7.0).abs() < TOLERANCE);
        }
        assert_eq!(share_of(&midfield, "h_fwd0"), 0.0);
    }

    /// Given a forward placed wholly in midfield,
    /// When the attack and then the midfield are asked for a player,
    /// Then the attack is the other forward's alone, and he answers the midfield as one of its
    /// five.
    #[test]
    fn a_forward_placed_wholly_in_midfield_leaves_the_attack_to_the_others() {
        let mut side = full_side("h");
        place(&mut side, "h_fwd0", [0.0, 0.0, 1.0, 0.0]);

        let attack = shares(&side, &HashSet::new(), Position::Forward);
        let midfield = shares(&side, &HashSet::new(), Position::Midfielder);

        assert_eq!(share_of(&attack, "h_fwd0"), 0.0);
        assert_eq!(share_of(&attack, "h_fwd1"), 1.0);
        assert!((share_of(&midfield, "h_fwd0") - 0.2).abs() < TOLERANCE);
    }

    /// Given a midfielder placed half in attack who carries 0.9 in the attacking line,
    /// When he is the one picked for the attack,
    /// Then he plays that action at 0.9: placed where he is not at home, he pays for it there.
    #[test]
    fn a_player_picked_for_another_line_plays_at_his_factor_for_it() {
        let mut side = full_side("h");
        place(&mut side, "h_mid0", [0.0, 0.0, 0.5, 0.5]);
        side.players
            .iter_mut()
            .find(|player| player.id == "h_mid0")
            .expect("the midfielder is in the side")
            .line_familiarity = [1.0, 1.0, 1.0, 0.9];
        let mut rng = StdRng::seed_from_u64(3);

        let as_attacker = std::iter::repeat_with(|| {
            snap_from_squad(&side.players, &HashSet::new(), Position::Forward, &mut rng)
                .expect("a full side always has someone")
        })
        .take(ASKS)
        .find(|picked| picked.id == "h_mid0")
        .expect("he is picked for the attack within the asks");

        assert_eq!(as_attacker.familiarity, 0.9);
    }

    /// Given a midfielder placed half in attack who has been sent off,
    /// When the attack and the midfield are asked for a player,
    /// Then he answers neither: a placement keeps nobody on the pitch.
    #[test]
    fn a_placed_player_who_is_sent_off_is_never_picked() {
        let mut side = full_side("h");
        place(&mut side, "h_mid0", [0.0, 0.0, 0.5, 0.5]);
        let sent_off: HashSet<String> = ["h_mid0".to_string()].into();

        assert_eq!(
            share_of(&shares(&side, &sent_off, Position::Forward), "h_mid0"),
            0.0
        );
        assert_eq!(
            share_of(&shares(&side, &sent_off, Position::Midfielder), "h_mid0"),
            0.0
        );
    }

    /// Given both forwards placed wholly in midfield, so nobody is present in attack,
    /// When the attack is asked for a player,
    /// Then a forward still answers, each half the time: a line nobody is placed in is worked by
    /// the players whose line it is, as in a side that set nothing.
    #[test]
    fn a_line_nobody_is_placed_in_is_still_worked_by_its_own_players() {
        let mut side = full_side("h");
        place(&mut side, "h_fwd0", [0.0, 0.0, 1.0, 0.0]);
        place(&mut side, "h_fwd1", [0.0, 0.0, 1.0, 0.0]);

        let attack = shares(&side, &HashSet::new(), Position::Forward);

        assert!((share_of(&attack, "h_fwd0") - 0.5).abs() < TOLERANCE);
        assert!((share_of(&attack, "h_fwd1") - 0.5).abs() < TOLERANCE);
    }

    /// Given a midfielder whose midfield weight is not a number, one whose weight is negative and
    /// one whose weight is infinite,
    /// When the midfield is asked for a player,
    /// Then none of the three answers and the fourth midfielder answers every ask: a weight that
    /// is not a positive finite number counts as no presence, and the pick never fails on one.
    #[test]
    fn a_presence_that_is_not_a_weight_counts_as_none() {
        let mut side = full_side("h");
        place(&mut side, "h_mid0", [0.0, 0.0, f64::NAN, 0.0]);
        place(&mut side, "h_mid1", [0.0, 0.0, -1.0, 0.0]);
        place(&mut side, "h_mid2", [0.0, 0.0, f64::INFINITY, 0.0]);

        let midfield = shares(&side, &HashSet::new(), Position::Midfielder);

        assert_eq!(share_of(&midfield, "h_mid3"), 1.0);
    }
}
