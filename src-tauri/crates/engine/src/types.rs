use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Position — mirrors domain::player::Position but kept independent
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Position {
    Goalkeeper,
    Defender,
    Midfielder,
    Forward,
}

// ---------------------------------------------------------------------------
// PlayStyle — mirrors domain::team::PlayStyle
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayStyle {
    Balanced,
    Attacking,
    Defensive,
    Possession,
    Counter,
    HighPress,
}

// ---------------------------------------------------------------------------
// PlayerRole — mirrors domain::team::PlayerRole, kept independent
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlayerRole {
    // Goalkeeper
    #[default]
    Standard,
    BallPlayingKeeper,
    SweeperKeeper,
    // Center Back
    Stopper,
    CoverCB,
    BallPlayingCB,
    // Full Back / Wing Back
    AttackingFB,
    DefensiveFB,
    InvertedFB,
    WingBack,
    // Defensive Midfielder
    AnchorMan,
    BallWinner,
    DeepLyingPlaymaker,
    // Central Midfielder
    BoxToBox,
    Carrilero,
    Mezzala,
    // Attacking Midfielder
    AdvancedPlaymaker,
    ShadowStriker,
    // Wide
    WideForward,
    InsideForward,
    InvertedWinger,
    // Striker
    Poacher,
    TargetMan,
    DeepLyingForward,
    False9,
    PressingForward,
    CompleteForward,
}

impl PlayerRole {
    /// Every role, so a test can walk the table. `ofm_core` checks it against
    /// the domain's roles, which is what keeps it complete.
    pub const ALL: [PlayerRole; 27] = [
        Self::Standard,
        Self::BallPlayingKeeper,
        Self::SweeperKeeper,
        Self::Stopper,
        Self::CoverCB,
        Self::BallPlayingCB,
        Self::AttackingFB,
        Self::DefensiveFB,
        Self::InvertedFB,
        Self::WingBack,
        Self::AnchorMan,
        Self::BallWinner,
        Self::DeepLyingPlaymaker,
        Self::BoxToBox,
        Self::Carrilero,
        Self::Mezzala,
        Self::AdvancedPlaymaker,
        Self::ShadowStriker,
        Self::WideForward,
        Self::InsideForward,
        Self::InvertedWinger,
        Self::Poacher,
        Self::TargetMan,
        Self::DeepLyingForward,
        Self::False9,
        Self::PressingForward,
        Self::CompleteForward,
    ];

    /// Whether a player in `position`'s group may be given this role: the one rule, which the
    /// live role command asks.
    pub fn suits(self, position: Position) -> bool {
        self == Self::Standard || self.position_groups().contains(&position)
    }

    /// The position groups whose players may be given this role. The wide roles
    /// are open to wide midfielders and to wingers; `Standard` suits everyone
    /// and is left out.
    pub fn position_groups(self) -> &'static [Position] {
        const MIDFIELDER_OR_FORWARD: &[Position] = &[Position::Midfielder, Position::Forward];
        match self {
            Self::Standard => &[],
            Self::BallPlayingKeeper | Self::SweeperKeeper => &[Position::Goalkeeper],
            Self::Stopper
            | Self::CoverCB
            | Self::BallPlayingCB
            | Self::AttackingFB
            | Self::DefensiveFB
            | Self::InvertedFB
            | Self::WingBack => &[Position::Defender],
            Self::AnchorMan
            | Self::BallWinner
            | Self::DeepLyingPlaymaker
            | Self::BoxToBox
            | Self::Carrilero
            | Self::Mezzala
            | Self::AdvancedPlaymaker
            | Self::ShadowStriker => &[Position::Midfielder],
            Self::WideForward | Self::InsideForward | Self::InvertedWinger => MIDFIELDER_OR_FORWARD,
            Self::Poacher
            | Self::TargetMan
            | Self::DeepLyingForward
            | Self::False9
            | Self::PressingForward
            | Self::CompleteForward => &[Position::Forward],
        }
    }
}

// ---------------------------------------------------------------------------
// PlayerData — a snapshot of a player for engine consumption
// ---------------------------------------------------------------------------

/// A spot on the pitch as a side's own manager sees it, in whole percent: `depth` from the side's
/// own goal line (0) to the opponent's (100), `lateral` from its left touchline (0) to its right
/// (100). The engine's own mirror of the caller's type, carried for the screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PitchSpot {
    pub depth: u8,
    pub lateral: u8,
}

/// The weight of a player who does all of his work in one line: what an unplaced player has in
/// his own, and the most a placed one can have in any.
const WHOLE_PRESENCE: f64 = 1.0;

/// The weight, when `asked` is asked for a player, of one who plays in `own_line` and was given
/// `line_presence` (`PlayerData::line_presence`): unplaced, all of it in his own line and none
/// elsewhere. The rule the engine picks by, for a caller that must know, before it places a slot,
/// which lines would still have somebody in them.
pub fn presence_weight(
    own_line: Position,
    line_presence: Option<[f64; 4]>,
    asked: Position,
) -> f64 {
    match line_presence {
        None if own_line == asked => WHOLE_PRESENCE,
        None => 0.0,
        Some(presence) => {
            let weight = presence[line_entry(asked)];
            if weight.is_finite() && weight > 0.0 {
                weight.min(WHOLE_PRESENCE)
            } else {
                0.0
            }
        }
    }
}

/// What a caller gave one slot of the eleven: how much of each line's work it does, and where it
/// was stood. It belongs to the slot, so it moves between players as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct SlotPlacement {
    pub line_presence: Option<[f64; 4]>,
    pub pitch_spot: Option<PitchSpot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerData {
    pub id: String,
    pub name: String,
    pub position: Position,
    #[serde(default)]
    pub ovr: u8,
    pub condition: u8, // 0-100
    /// Long-term physical shape (0-100). Multiplies stamina depletion rate in-match.
    #[serde(default = "default_fitness")]
    pub fitness: u8,
    /// How much likelier than the match's injury probability a foul is to injure this player.
    /// The engine does not decide it: the caller does, from whatever makes a player fragile (for
    /// a club match, ofm_core's fitness table). 1.0 is the match's own probability.
    #[serde(default = "default_injury_risk")]
    pub injury_risk: f64,
    /// What playing in each line costs this player, as a factor on his match rating, in the order
    /// goalkeeper, defence, midfield, attack. The engine applies the entry for the line he is in
    /// now (`position`), so a substitution or a change of shape that moves him carries its own
    /// cost. The caller decides the factors (for a club match, ofm_core's familiarity table);
    /// all 1.0 is a player at home in every line. Both engines' line averages apply it, and the
    /// live engine's duels; the instant engine's duels do not, since its callers (sim-bench, the
    /// sim lab) build synthetic players at 1.0.
    #[serde(default = "default_line_familiarity")]
    pub line_familiarity: [f64; 4],
    /// The factor on this player's match rating for his mood: 1.0 is neutral, above 1.0 a player
    /// who is playing well within himself, below it one who is not. The engine does not decide it:
    /// the caller does (for a club match, ofm_core's morale table, a few percent either way), and
    /// may change it mid-match (`LiveMatchState::set_morale_factor`), as at the half-time talk. It
    /// rides with `line_familiarity` everywhere that is applied (`shared::rating_factor`), is
    /// kept within `shared::MORALE_FACTOR_RANGE`, and the default is neutral, so a caller that
    /// sets nothing, and a match saved before this field existed, play as they always did.
    #[serde(default = "default_morale_factor")]
    pub morale_factor: f64,
    /// How much of each line's work this player does, in the order goalkeeper, defence, midfield,
    /// attack: his weight when the engine asks that line for a player (the passer, the dribbler,
    /// the tackler). `None` is a player who works in his own line and nowhere else, which is every
    /// player of a side nobody has placed, so that side is picked from exactly as it always was.
    /// The engine does not decide the weights: the caller does (for a club match, ofm_core, from
    /// where the manager stood him on the pitch). A weight that is not a positive finite number
    /// counts as none, and one above 1 counts as 1: a weight is a share of one player's work, and
    /// nobody does more than all of it. Picked for a line that is not his own, he plays that
    /// action at his `line_familiarity` for it. The line averages still count him in `position`
    /// alone. A substitute takes over the presence of the slot he takes, and a change of shape
    /// clears it.
    #[serde(default)]
    pub line_presence: Option<[f64; 4]>,
    /// Where the caller stood this player's slot on the pitch, for the screens that draw the side.
    /// The engine never reads it: what the spot does in a match is `line_presence`, which the
    /// caller sets with it. It travels with `line_presence`: a substitute takes it over with the
    /// slot, two starters who swap leave it with their slots, and a change of shape clears it.
    #[serde(default)]
    pub pitch_spot: Option<PitchSpot>,

    // Physical
    pub pace: u8,
    pub stamina: u8,
    pub strength: u8,
    #[serde(default = "default_engine_attr")]
    pub agility: u8,

    // Technical
    pub passing: u8,
    pub shooting: u8,
    pub tackling: u8,
    pub dribbling: u8,
    pub defending: u8,

    // Mental
    pub positioning: u8,
    pub vision: u8,
    pub decisions: u8,
    #[serde(default = "default_engine_attr")]
    pub composure: u8,
    #[serde(default = "default_engine_attr")]
    pub aggression: u8,
    #[serde(default = "default_engine_attr")]
    pub teamwork: u8,
    #[serde(default = "default_engine_attr")]
    pub leadership: u8,

    // Goalkeeper
    #[serde(default = "default_engine_attr")]
    pub handling: u8,
    #[serde(default = "default_engine_attr")]
    pub reflexes: u8,
    #[serde(default = "default_engine_attr")]
    pub aerial: u8,

    // Traits (string names matching domain::player::PlayerTrait variants)
    #[serde(default)]
    pub traits: Vec<String>,

    #[serde(default)]
    pub role: PlayerRole,
}

fn default_engine_attr() -> u8 {
    50
}

/// What a midfielder brings to the midfield battle.
fn midfield_skill(p: &PlayerData) -> u8 {
    ((p.passing as u16 + p.vision as u16 + p.decisions as u16 + p.stamina as u16) / 4) as u8
}

fn default_fitness() -> u8 {
    75
}

fn default_injury_risk() -> f64 {
    1.0
}

fn default_line_familiarity() -> [f64; 4] {
    [1.0; 4]
}

fn default_morale_factor() -> f64 {
    1.0
}

/// Where `line` sits in a player's per-line arrays (`line_familiarity`, `line_presence`).
fn line_entry(line: Position) -> usize {
    match line {
        Position::Goalkeeper => 0,
        Position::Defender => 1,
        Position::Midfielder => 2,
        Position::Forward => 3,
    }
}

impl PlayerData {
    /// The factor on this player's match rating for the line he is in now.
    pub fn familiarity_factor(&self) -> f64 {
        self.familiarity_in(self.position)
    }

    /// The factor on this player's match rating for everything the caller knows about him that
    /// the engine cannot see: his familiarity with the line he is in now, and his mood.
    fn rating_factor(&self) -> f64 {
        crate::shared::rating_factor(self.familiarity_factor(), self.morale_factor)
    }

    /// The factor on this player's match rating were he to play in `line`.
    pub fn familiarity_in(&self, line: Position) -> f64 {
        self.line_familiarity[line_entry(line)]
    }

    /// Takes the placement of the slot he stood in, leaving him unplaced: what a player who leaves
    /// a slot gives up, for whoever takes it.
    pub(crate) fn take_placement(&mut self) -> SlotPlacement {
        SlotPlacement {
            line_presence: self.line_presence.take(),
            pitch_spot: self.pitch_spot.take(),
        }
    }

    /// Stands him in a slot with `placement`.
    pub(crate) fn set_placement(&mut self, placement: SlotPlacement) {
        self.line_presence = placement.line_presence;
        self.pitch_spot = placement.pitch_spot;
    }

    /// His weight when `line` is asked for a player (`line_presence`): unplaced, all of it in his
    /// own line and none elsewhere. A weight that is not a positive finite number is none, and
    /// one above a whole player's is a whole player's, so the weights of a side always add up.
    pub(crate) fn presence_in(&self, line: Position) -> f64 {
        presence_weight(self.position, self.line_presence, line)
    }

    /// Overall rating (simple mean of core 11 attributes).
    pub fn overall(&self) -> f64 {
        (self.pace as f64
            + self.stamina as f64
            + self.strength as f64
            + self.passing as f64
            + self.shooting as f64
            + self.tackling as f64
            + self.dribbling as f64
            + self.defending as f64
            + self.positioning as f64
            + self.vision as f64
            + self.decisions as f64)
            / 11.0
    }

    /// Effective rating accounting for current condition (0-100).
    pub fn effective_overall(&self) -> f64 {
        self.overall() * (self.condition as f64 / 100.0)
    }
}

// ---------------------------------------------------------------------------
// TacticsConfig — tactical settings that influence simulation modifiers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PressingIntensity {
    Passive,
    #[default]
    Medium,
    Aggressive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DefensiveLine {
    VeryLow,
    Low,
    #[default]
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TacticsPitchWidth {
    Narrow,
    #[default]
    Normal,
    Wide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TacticsBuildUpStyle {
    Short,
    #[default]
    Mixed,
    Long,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MarkingStyle {
    #[default]
    Zonal,
    Mixed,
    ManToMan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Tempo {
    Patient,
    #[default]
    Direct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DefensiveShape {
    Stretched,
    #[default]
    Normal,
    Compact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CounterPressDuration {
    #[default]
    None,
    Short,
    Long,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BreakSpeed {
    Slow,
    #[default]
    Medium,
    Fast,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TacticsConfig {
    pub pressing_intensity: PressingIntensity,
    pub defensive_line: DefensiveLine,
    pub width: TacticsPitchWidth,
    pub build_up_style: TacticsBuildUpStyle,
    pub marking_style: MarkingStyle,
    // Phase-blueprint dials added on top of the original five. Each defaults to
    // the neutral option so existing `TacticsConfig::default()` callers and
    // serialized saves are unaffected.
    #[serde(default)]
    pub tempo: Tempo,
    #[serde(default)]
    pub defensive_shape: DefensiveShape,
    #[serde(default)]
    pub counter_press_duration: CounterPressDuration,
    #[serde(default)]
    pub break_speed: BreakSpeed,
}

/// One dial of a side's tactical plan, and the setting to put it on.
///
/// A play style is a label for a whole approach; these are the nine settings
/// underneath it. Until now the only thing a manager could change during a match
/// was the label, which is a blunt instrument — "push the line up" and "start
/// the whole side attacking" are not the same instruction, and a side that is
/// already attacking had nothing left to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TacticalDial {
    PressingIntensity(PressingIntensity),
    DefensiveLine(DefensiveLine),
    Width(TacticsPitchWidth),
    BuildUpStyle(TacticsBuildUpStyle),
    MarkingStyle(MarkingStyle),
    Tempo(Tempo),
    DefensiveShape(DefensiveShape),
    CounterPressDuration(CounterPressDuration),
    BreakSpeed(BreakSpeed),
}

impl TacticsConfig {
    /// All nine dials of this plan, each set as the plan has it. A tenth dial will not compile
    /// until it is listed here.
    pub fn dials(&self) -> [TacticalDial; 9] {
        let TacticsConfig {
            pressing_intensity,
            defensive_line,
            width,
            build_up_style,
            marking_style,
            tempo,
            defensive_shape,
            counter_press_duration,
            break_speed,
        } = self.clone();
        [
            TacticalDial::PressingIntensity(pressing_intensity),
            TacticalDial::DefensiveLine(defensive_line),
            TacticalDial::Width(width),
            TacticalDial::BuildUpStyle(build_up_style),
            TacticalDial::MarkingStyle(marking_style),
            TacticalDial::Tempo(tempo),
            TacticalDial::DefensiveShape(defensive_shape),
            TacticalDial::CounterPressDuration(counter_press_duration),
            TacticalDial::BreakSpeed(break_speed),
        ]
    }
}

impl TacticalDial {
    /// Whether this setting plays differently from the dial's others. Slow break speed plays as
    /// Medium does. Every other setting changes the match, Long build-up and non-zonal marking
    /// included, though today they only cost.
    pub fn has_match_effect(self) -> bool {
        !matches!(self, TacticalDial::BreakSpeed(BreakSpeed::Slow))
    }

    /// Turn this one dial, leaving the other eight where they are.
    pub fn set_on(self, tactics: &mut TacticsConfig) {
        match self {
            Self::PressingIntensity(value) => tactics.pressing_intensity = value,
            Self::DefensiveLine(value) => tactics.defensive_line = value,
            Self::Width(value) => tactics.width = value,
            Self::BuildUpStyle(value) => tactics.build_up_style = value,
            Self::MarkingStyle(value) => tactics.marking_style = value,
            Self::Tempo(value) => tactics.tempo = value,
            Self::DefensiveShape(value) => tactics.defensive_shape = value,
            Self::CounterPressDuration(value) => tactics.counter_press_duration = value,
            Self::BreakSpeed(value) => tactics.break_speed = value,
        }
    }
}

// ---------------------------------------------------------------------------
// TeamData — everything the engine needs to know about one side
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamData {
    pub id: String,
    pub name: String,
    pub formation: String,
    pub play_style: PlayStyle,
    pub players: Vec<PlayerData>,
    #[serde(default)]
    pub tactics: TacticsConfig,
}

impl TeamData {
    /// Count players by position.
    pub fn count_position(&self, pos: Position) -> usize {
        self.players.iter().filter(|p| p.position == pos).count()
    }

    /// Average of a specific attribute among players in the given position.
    pub fn position_attr_avg(&self, pos: Position, attr_fn: fn(&PlayerData) -> u8) -> f64 {
        let players: Vec<_> = self.players.iter().filter(|p| p.position == pos).collect();
        if players.is_empty() {
            return 40.0; // fallback
        }
        players
            .iter()
            .map(|p| attr_fn(p) as f64 * p.rating_factor())
            .sum::<f64>()
            / players.len() as f64
    }

    /// Composite defense rating (from defenders + goalkeeper).
    pub fn defense_rating(&self) -> f64 {
        let def_avg = self.position_attr_avg(Position::Defender, |p| {
            ((p.defending as u16 + p.tackling as u16 + p.positioning as u16 + p.strength as u16)
                / 4) as u8
        });
        let gk_avg = self.position_attr_avg(Position::Goalkeeper, |p| {
            ((p.positioning as u16 + p.decisions as u16 + p.strength as u16 + p.pace as u16) / 4)
                as u8
        });
        def_avg * 0.7 + gk_avg * 0.3
    }

    /// A line's strength with players off the pitch: the attribute summed over the line's
    /// players still on it, divided by the places they must cover. A player who has left the
    /// pitch leaves an empty place that weighs the line down until a change of shape takes it
    /// away. The places are the line's slots in the side's shape, never more than the line has
    /// players, so a line with nobody off is its plain average whatever the shape says. Each
    /// player counts at his familiarity with the line, as in `position_attr_avg`.
    pub fn line_strength(
        &self,
        pos: Position,
        attr_fn: fn(&PlayerData) -> u8,
        off_the_pitch: &dyn Fn(&str) -> bool,
        slots: usize,
    ) -> f64 {
        let line: Vec<_> = self.players.iter().filter(|p| p.position == pos).collect();
        let on_the_pitch: Vec<_> = line
            .iter()
            .copied()
            .filter(|p| !off_the_pitch(&p.id))
            .collect();
        let places = slots.min(line.len()).max(on_the_pitch.len());
        if places == 0 {
            return 40.0; // fallback
        }
        on_the_pitch
            .iter()
            .map(|p| attr_fn(p) as f64 * p.rating_factor())
            .sum::<f64>()
            / places as f64
    }

    /// The composite midfield rating with players off the pitch (see `line_strength`).
    pub fn midfield_rating_on_the_pitch(
        &self,
        off_the_pitch: &dyn Fn(&str) -> bool,
        slots: usize,
    ) -> f64 {
        self.line_strength(Position::Midfielder, midfield_skill, off_the_pitch, slots)
    }

    /// Composite midfield rating.
    pub fn midfield_rating(&self) -> f64 {
        self.position_attr_avg(Position::Midfielder, midfield_skill)
    }

    /// Composite attack rating (from forwards + midfielders).
    pub fn attack_rating(&self) -> f64 {
        let fwd_avg = self.position_attr_avg(Position::Forward, |p| {
            ((p.shooting as u16 + p.dribbling as u16 + p.pace as u16 + p.positioning as u16) / 4)
                as u8
        });
        let mid_contrib = self.position_attr_avg(Position::Midfielder, |p| {
            ((p.shooting as u16 + p.passing as u16 + p.vision as u16) / 3) as u8
        });
        fwd_avg * 0.75 + mid_contrib * 0.25
    }

    /// Goalkeeper save rating.
    pub fn goalkeeper_rating(&self) -> f64 {
        self.position_attr_avg(Position::Goalkeeper, |p| {
            ((p.positioning as u16 + p.decisions as u16 + p.pace as u16 + p.strength as u16) / 4)
                as u8
        })
    }
}

// ---------------------------------------------------------------------------
// MatchConfig — tuneable simulation parameters
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchConfig {
    /// Multiplier applied to the home team's ratings (e.g. 1.08 = 8% boost).
    pub home_advantage: f64,
    /// Base probability that a shot from the box is on target (0.0–1.0).
    pub shot_accuracy_base: f64,
    /// Base probability that an on-target shot beats the keeper (0.0–1.0).
    pub goal_conversion_base: f64,
    /// Per-minute fatigue factor applied to condition.
    pub fatigue_per_minute: f64,
    /// Probability of a foul on any defensive action (0.0–1.0).
    pub foul_probability: f64,
    /// Probability a foul results in a yellow card.
    pub yellow_card_probability: f64,
    /// Probability a yellow-card foul is upgraded to red (second yellow or serious foul).
    pub red_card_probability: f64,
    /// Probability that a foul inside the attacking box is adjudicated as a penalty kick.
    /// Conditional on a box foul occurring — not a per-game rate. ~50% in real football.
    pub penalty_probability: f64,
    /// Minutes of stoppage time per half (0 = none).
    pub stoppage_time_max: u8,
    /// Probability of an injury per foul event.
    pub injury_probability: f64,
}

impl Default for MatchConfig {
    fn default() -> Self {
        Self {
            home_advantage: 1.08,
            // Calibrated (#1132): a shot finds the target as often as the Premier League's
            // 45% of unblocked shots (premierleague.com/news/4027257), and the share of those
            // scored is set so a season of the shipped world lands in #1001's goals band
            // (`engine/tests/shot_rate_tests.rs`). Set again after #1139's world (0.28 gave 3.1
            // goals a game and home clean sheets under the band); below 0.25 away clean sheets
            // leave theirs. Measure again when the world's quality moves (#1078, the academy).
            shot_accuracy_base: 0.245,
            goal_conversion_base: 0.25,
            fatigue_per_minute: 0.20,
            foul_probability: 0.40,
            // Calibrated against CIES Football Observatory Monthly Report n°57 (Big Five: 3.39 to
            // 5.27 yellows and 0.12 to 0.27 reds a match; cited, not derived), with the booked
            // player's caution in `shared::BOOKED_CARD_FACTOR`: the shipped world shows about 4.0
            // yellows and 0.21 reds a match (`engine/tests/card_rate_tests.rs`).
            yellow_card_probability: 0.20,
            red_card_probability: 0.02,
            penalty_probability: 0.50,
            stoppage_time_max: 4,
            injury_probability: 0.03,
        }
    }
}

// ---------------------------------------------------------------------------
// Side — which side of the match
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side {
    Home,
    Away,
}

impl Side {
    pub fn opposite(self) -> Side {
        match self {
            Side::Home => Side::Away,
            Side::Away => Side::Home,
        }
    }
}

// ---------------------------------------------------------------------------
// Zone — regions of the pitch from the perspective of the match (not a team)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Zone {
    HomeBox,
    HomeDefense,
    Midfield,
    AwayDefense,
    AwayBox,
}

impl Zone {
    /// The attacking zone for a given side (where they score).
    pub fn attacking_box(side: Side) -> Zone {
        match side {
            Side::Home => Zone::AwayBox,
            Side::Away => Zone::HomeBox,
        }
    }

    /// The attacking third for a given side.
    pub fn attacking_third(side: Side) -> Zone {
        match side {
            Side::Home => Zone::AwayDefense,
            Side::Away => Zone::HomeDefense,
        }
    }

    /// The defensive third for a given side.
    pub fn defensive_third(side: Side) -> Zone {
        match side {
            Side::Home => Zone::HomeDefense,
            Side::Away => Zone::AwayDefense,
        }
    }

    /// Advance the ball one zone towards the given side's goal.
    pub fn advance_towards(self, attacking_side: Side) -> Zone {
        match attacking_side {
            Side::Home => match self {
                Zone::HomeBox => Zone::HomeDefense,
                Zone::HomeDefense => Zone::Midfield,
                Zone::Midfield => Zone::AwayDefense,
                Zone::AwayDefense => Zone::AwayBox,
                Zone::AwayBox => Zone::AwayBox,
            },
            Side::Away => match self {
                Zone::AwayBox => Zone::AwayDefense,
                Zone::AwayDefense => Zone::Midfield,
                Zone::Midfield => Zone::HomeDefense,
                Zone::HomeDefense => Zone::HomeBox,
                Zone::HomeBox => Zone::HomeBox,
            },
        }
    }

    /// Is this zone the attacking box for the given side?
    pub fn is_box_for(self, attacking_side: Side) -> bool {
        self == Zone::attacking_box(attacking_side)
    }
}
