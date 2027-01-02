use crate::player::Position;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Team {
    pub id: String,
    pub name: String,
    pub short_name: String,
    pub country: String,
    #[serde(default)]
    pub football_nation: String,
    pub city: String,
    pub stadium_name: String,
    pub stadium_capacity: u32,

    // Current state
    /// Cash on hand, in integer euros. Equal to the sum of cash-journal posts
    /// for this club once the journal has been seeded.
    pub finance: i64,
    pub manager_id: Option<String>,
    pub reputation: u32,

    // Financial breakdown
    pub wage_budget: i64,
    /// Board season limit for transfer fees. Settlement posts cash; it does not
    /// debit this scalar. Available room is the limit minus reserved
    /// pending-registration fees minus net settled transfer-fee spend this season.
    pub transfer_budget: i64,
    pub season_income: i64,
    pub season_expenses: i64,
    #[serde(default)]
    pub financial_ledger: Vec<FinancialTransaction>,
    #[serde(default)]
    pub sponsorship: Option<Sponsorship>,
    #[serde(default)]
    pub facilities: Facilities,

    // Tactical
    pub formation: String,
    pub play_style: PlayStyle,
    /// Per-player tactical role assignments. Keyed by player ID.
    /// Missing entries default to the position's standard role.
    #[serde(default)]
    pub player_roles: HashMap<String, PlayerRole>,
    #[serde(default)]
    pub tactics_phase: TacticsPhaseSettings,
    /// A slot's own position where the manager moved it within its line (a centre midfielder asked to
    /// play as a defensive midfielder): one per slot of `formation`, in the order the formation lists
    /// its slots. Empty means every slot is the formation's own, as in a save from before this field.
    /// A change of formation clears it. Only the managed club's moves are played: an AI-run club fields
    /// its formation's own slots whatever it holds.
    #[serde(default)]
    pub slot_positions: Vec<Position>,

    // Training
    #[serde(default)]
    pub training_focus: TrainingFocus,
    #[serde(default)]
    pub training_intensity: TrainingIntensity,
    #[serde(default)]
    pub training_schedule: TrainingSchedule,

    // Club info
    pub founded_year: u32,
    pub colors: TeamColors,
    #[serde(default)]
    pub kit_pattern: KitPattern,
    #[serde(default)]
    pub media: TeamMedia,

    // Training groups: allow per-group focus overrides for subsets of players
    #[serde(default)]
    pub training_groups: Vec<TrainingGroup>,

    // Persistent starting XI (player IDs). If empty, auto-select by OVR.
    #[serde(default)]
    pub starting_xi_ids: Vec<String>,

    #[serde(default)]
    pub match_roles: MatchRoles,

    // Recent form: last 5 results as "W", "D", "L" (most recent last)
    #[serde(default)]
    pub form: Vec<String>,

    // History
    pub history: Vec<TeamSeasonRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, TS)]
pub struct MatchRoles {
    pub captain: Option<String>,
    pub vice_captain: Option<String>,
    pub penalty_taker: Option<String>,
    pub free_kick_taker: Option<String>,
    pub corner_taker: Option<String>,
}

/// Tactical role for a player within the team's formation.
/// Each role biases attribute weighting in match resolution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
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

impl std::str::FromStr for PlayerRole {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "Standard" => Ok(Self::Standard),
            "BallPlayingKeeper" => Ok(Self::BallPlayingKeeper),
            "SweeperKeeper" => Ok(Self::SweeperKeeper),
            "Stopper" => Ok(Self::Stopper),
            "CoverCB" => Ok(Self::CoverCB),
            "BallPlayingCB" => Ok(Self::BallPlayingCB),
            "AttackingFB" => Ok(Self::AttackingFB),
            "DefensiveFB" => Ok(Self::DefensiveFB),
            "InvertedFB" => Ok(Self::InvertedFB),
            "WingBack" => Ok(Self::WingBack),
            "AnchorMan" => Ok(Self::AnchorMan),
            "BallWinner" => Ok(Self::BallWinner),
            "DeepLyingPlaymaker" => Ok(Self::DeepLyingPlaymaker),
            "BoxToBox" => Ok(Self::BoxToBox),
            "Carrilero" => Ok(Self::Carrilero),
            "Mezzala" => Ok(Self::Mezzala),
            "AdvancedPlaymaker" => Ok(Self::AdvancedPlaymaker),
            "ShadowStriker" => Ok(Self::ShadowStriker),
            "WideForward" => Ok(Self::WideForward),
            "InsideForward" => Ok(Self::InsideForward),
            "InvertedWinger" => Ok(Self::InvertedWinger),
            "Poacher" => Ok(Self::Poacher),
            "TargetMan" => Ok(Self::TargetMan),
            "DeepLyingForward" => Ok(Self::DeepLyingForward),
            "False9" => Ok(Self::False9),
            "PressingForward" => Ok(Self::PressingForward),
            "CompleteForward" => Ok(Self::CompleteForward),
            _ => Err(format!("unknown PlayerRole: {}", s)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
#[serde(default)]
pub struct TacticsPhaseSettings {
    // With ball
    pub build_up_style: BuildUpStyle,
    pub width: PitchWidth,
    pub tempo: Tempo,
    // Without ball
    pub defensive_line: DefensiveLine,
    pub pressing_intensity: PressingIntensity,
    pub defensive_shape: DefensiveShape,
    pub marking_style: MarkingStyle,
    // Transitions
    pub counter_press_duration: CounterPressDuration,
    pub break_speed: BreakSpeed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
pub enum BuildUpStyle {
    Short,
    #[default]
    Mixed,
    Long,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
pub enum PitchWidth {
    Narrow,
    #[default]
    Normal,
    Wide,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
pub enum Tempo {
    Patient,
    #[default]
    Direct,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
pub enum DefensiveLine {
    VeryLow,
    Low,
    #[default]
    Medium,
    High,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
pub enum PressingIntensity {
    Passive,
    #[default]
    Medium,
    Aggressive,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
pub enum DefensiveShape {
    Stretched,
    #[default]
    Normal,
    Compact,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
pub enum MarkingStyle {
    #[default]
    Zonal,
    Mixed,
    ManToMan,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
pub enum CounterPressDuration {
    #[default]
    None,
    Short,
    Long,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
pub enum BreakSpeed {
    Slow,
    #[default]
    Medium,
    Fast,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
pub enum TrainingFocus {
    #[default]
    Physical,
    Technical,
    Tactical,
    Defending,
    Attacking,
    Recovery,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
pub enum TrainingIntensity {
    Low,
    #[default]
    Medium,
    High,
}

/// Weekly training schedule controlling how many days per week are training vs rest.
/// Rest days give full condition recovery with no training cost.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
pub enum TrainingSchedule {
    /// 6 training days, 1 rest (Sunday). Max growth, minimal recovery.
    Intense,
    /// 4 training days (Mon, Tue, Thu, Fri), 3 rest (Wed, Sat, Sun). Good balance.
    #[default]
    Balanced,
    /// 2 training days (Tue, Thu), 5 rest. Minimal growth, excellent recovery.
    Light,
}

impl TrainingSchedule {
    /// The weekdays this schedule trains on, in [`crate::date::Day::weekday_from_monday`]'s
    /// numbers: Monday is zero.
    pub fn training_days(&self) -> &'static [u32] {
        match self {
            TrainingSchedule::Intense => &[0, 1, 2, 3, 4, 5],
            TrainingSchedule::Balanced => &[0, 1, 3, 4],
            TrainingSchedule::Light => &[1, 3],
        }
    }

    pub fn is_training_day(&self, weekday_num: u32) -> bool {
        self.training_days().contains(&weekday_num)
    }
}

/// A named training group with its own focus. Players in a group train
/// with the group's focus instead of the team-wide default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct TrainingGroup {
    pub id: String,
    pub name: String,
    pub focus: TrainingFocus,
    pub player_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct TeamColors {
    pub primary: String,
    pub secondary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default, TS)]
pub enum KitPattern {
    #[default]
    Solid,
    Stripes,
    Hoops,
    HalfAndHalf,
    Diagonal,
}

impl KitPattern {
    /// Every pattern. `kit_pattern_all_lists_every_variant_once` fails until a new one is added.
    pub const ALL: [KitPattern; 5] = [
        KitPattern::Solid,
        KitPattern::Stripes,
        KitPattern::Hoops,
        KitPattern::HalfAndHalf,
        KitPattern::Diagonal,
    ];

    /// How the pattern is written in a save, a package and the screens.
    pub fn name(&self) -> &'static str {
        match self {
            KitPattern::Solid => "Solid",
            KitPattern::Stripes => "Stripes",
            KitPattern::Hoops => "Hoops",
            KitPattern::HalfAndHalf => "HalfAndHalf",
            KitPattern::Diagonal => "Diagonal",
        }
    }
}

impl std::fmt::Display for KitPattern {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl std::str::FromStr for KitPattern {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut patterns = Self::ALL.into_iter();
        patterns.find(|pattern| pattern.name() == s).ok_or(())
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
pub struct TeamMedia {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub enum PlayStyle {
    Balanced,
    Attacking,
    Defensive,
    Possession,
    Counter,
    HighPress,
}

impl PlayStyle {
    /// Every style. `play_style_all_lists_every_variant_once` fails until a new one is added.
    pub const ALL: [PlayStyle; 6] = [
        PlayStyle::Balanced,
        PlayStyle::Attacking,
        PlayStyle::Defensive,
        PlayStyle::Possession,
        PlayStyle::Counter,
        PlayStyle::HighPress,
    ];

    /// How the style is written in a save, a package and the screens.
    pub fn name(&self) -> &'static str {
        match self {
            PlayStyle::Balanced => "Balanced",
            PlayStyle::Attacking => "Attacking",
            PlayStyle::Defensive => "Defensive",
            PlayStyle::Possession => "Possession",
            PlayStyle::Counter => "Counter",
            PlayStyle::HighPress => "HighPress",
        }
    }
}

impl std::str::FromStr for PlayStyle {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut styles = Self::ALL.into_iter();
        styles.find(|style| style.name() == s).ok_or(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct TeamSeasonRecord {
    pub season: u32,
    pub league_position: u32,
    pub played: u32,
    pub won: u32,
    pub drawn: u32,
    pub lost: u32,
    pub goals_for: u32,
    pub goals_against: u32,
    /// The league this record's table belongs to; blank on a record saved before it was kept,
    /// which reads as "unknown" (see `ofm_core::hall_of_fame` for what a title is).
    #[serde(default)]
    pub competition_id: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
pub enum FinancialTransactionKind {
    PrizeMoney,
    ContractTermination,
    BoardSupport,
    CommercialCampaign,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct FinancialTransaction {
    pub date: String,
    pub description: String,
    pub amount: i64,
    pub kind: FinancialTransactionKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub enum SponsorshipBonusCriterion {
    LeaguePosition {
        max_position: u32,
        bonus_amount: i64,
    },
    UnbeatenRun {
        required_matches: usize,
        bonus_amount: i64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default, TS)]
#[serde(default)]
pub struct Sponsorship {
    pub sponsor_name: String,
    pub base_value: i64,
    pub remaining_weeks: u32,
    pub bonus_criteria: Vec<SponsorshipBonusCriterion>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum FacilityType {
    Training,
    Medical,
    Scouting,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(default)]
pub struct Facilities {
    pub training: u8,
    pub medical: u8,
    pub scouting: u8,
}

impl Default for Facilities {
    fn default() -> Self {
        Self {
            training: 1,
            medical: 1,
            scouting: 1,
        }
    }
}

impl Team {
    /// Plays `formation` from now on. A change of shape clears `slot_positions`: every formation has
    /// eleven slots, so the length check could not tell a list kept from the old shape from one made
    /// for the new, and slot 7 of the old 4-4-2 would be read as slot 7 of the 4-3-3. Naming the
    /// shape the team already plays changes nothing.
    pub fn change_formation(&mut self, formation: &str) {
        if self.formation != formation {
            self.formation = formation.to_string();
            self.slot_positions.clear();
        }
    }

    pub fn new(
        id: String,
        name: String,
        short_name: String,
        country: String,
        city: String,
        stadium_name: String,
        stadium_capacity: u32,
    ) -> Self {
        let football_nation = crate::identity::normalize_football_nation_code(&country);
        Self {
            id,
            name,
            short_name,
            country,
            football_nation,
            city,
            stadium_name,
            stadium_capacity,
            finance: 1_000_000,
            manager_id: None,
            reputation: 500,
            wage_budget: 200_000,
            transfer_budget: 500_000,
            season_income: 0,
            season_expenses: 0,
            financial_ledger: Vec::new(),
            sponsorship: None,
            facilities: Facilities::default(),
            formation: "4-4-2".to_string(),
            play_style: PlayStyle::Balanced,
            player_roles: HashMap::new(),
            tactics_phase: TacticsPhaseSettings::default(),
            slot_positions: Vec::new(),
            training_focus: TrainingFocus::default(),
            training_intensity: TrainingIntensity::default(),
            training_schedule: TrainingSchedule::default(),
            training_groups: Vec::new(),
            founded_year: 1900,
            colors: TeamColors {
                primary: "#10b981".to_string(),
                secondary: "#ffffff".to_string(),
            },
            kit_pattern: KitPattern::default(),
            media: TeamMedia::default(),
            starting_xi_ids: Vec::new(),
            match_roles: MatchRoles::default(),
            form: Vec::new(),
            history: Vec::new(),
        }
    }

    pub fn remove_player_references(&mut self, player_id: &str) {
        self.starting_xi_ids.retain(|id| id != player_id);
        self.player_roles.remove(player_id);

        for group in &mut self.training_groups {
            group.player_ids.retain(|id| id != player_id);
        }

        clear_match_role_if_matches(&mut self.match_roles.captain, player_id);
        clear_match_role_if_matches(&mut self.match_roles.vice_captain, player_id);
        clear_match_role_if_matches(&mut self.match_roles.penalty_taker, player_id);
        clear_match_role_if_matches(&mut self.match_roles.free_kick_taker, player_id);
        clear_match_role_if_matches(&mut self.match_roles.corner_taker, player_id);
    }
}

fn clear_match_role_if_matches(role: &mut Option<String>, player_id: &str) {
    if role.as_deref() == Some(player_id) {
        *role = None;
    }
}

#[cfg(test)]
mod named_value_tests {
    use super::{KitPattern, PlayStyle};

    /// Given the list of every play style and an exhaustive numbering of the enum's variants
    /// When the list is checked against it
    /// Then it has one entry per number, in order: a new style breaks the numbering until it gets
    ///      one, and the list is short until it is added to it too.
    #[test]
    fn play_style_all_lists_every_variant_once() {
        fn number(style: &PlayStyle) -> usize {
            match style {
                PlayStyle::Balanced => 0,
                PlayStyle::Attacking => 1,
                PlayStyle::Defensive => 2,
                PlayStyle::Possession => 3,
                PlayStyle::Counter => 4,
                PlayStyle::HighPress => 5,
            }
        }

        let numbers: Vec<usize> = PlayStyle::ALL.iter().map(number).collect();

        assert_eq!(numbers, vec![0, 1, 2, 3, 4, 5]);
    }

    /// Given the list of every kit pattern and an exhaustive numbering of the enum's variants
    /// When the list is checked against it
    /// Then it has one entry per number, in order.
    #[test]
    fn kit_pattern_all_lists_every_variant_once() {
        fn number(pattern: &KitPattern) -> usize {
            match pattern {
                KitPattern::Solid => 0,
                KitPattern::Stripes => 1,
                KitPattern::Hoops => 2,
                KitPattern::HalfAndHalf => 3,
                KitPattern::Diagonal => 4,
            }
        }

        let numbers: Vec<usize> = KitPattern::ALL.iter().map(number).collect();

        assert_eq!(numbers, vec![0, 1, 2, 3, 4]);
    }

    /// Given every play style
    /// When its name is compared with how it is serialized, and read back
    /// Then the two spellings are one and the name gives the same style.
    #[test]
    fn a_play_style_name_is_its_serialized_spelling_and_reads_back() {
        for style in PlayStyle::ALL {
            assert_eq!(serde_json::to_value(&style).unwrap(), style.name());
            assert_eq!(style.name().parse::<PlayStyle>(), Ok(style));
        }
    }

    /// Given every kit pattern
    /// When its name is compared with how it is serialized, and read back
    /// Then the two spellings are one and the name gives the same pattern.
    #[test]
    fn a_kit_pattern_name_is_its_serialized_spelling_and_reads_back() {
        for pattern in KitPattern::ALL {
            assert_eq!(serde_json::to_value(&pattern).unwrap(), pattern.name());
            assert_eq!(pattern.name().parse::<KitPattern>(), Ok(pattern));
        }
    }

    /// Given a style and a pattern in another case, and one with a space around it
    /// When they are read
    /// Then none is accepted: only the exact spelling is a value.
    #[test]
    fn a_style_or_pattern_in_another_spelling_is_not_read() {
        for text in ["balanced", "BALANCED", " Balanced", ""] {
            assert_eq!(text.parse::<PlayStyle>(), Err(()), "{text:?}");
        }
        for text in ["solid", "Half-and-half", "Solid ", ""] {
            assert_eq!(text.parse::<KitPattern>(), Err(()), "{text:?}");
        }
    }
}

#[cfg(test)]
mod slot_positions_tests {
    use super::*;

    fn team() -> Team {
        Team::new(
            "t1".to_string(),
            "Test FC".to_string(),
            "TFC".to_string(),
            "England".to_string(),
            "London".to_string(),
            "Ground".to_string(),
            25_000,
        )
    }

    /// Given a team saved before slot positions existed (its JSON has no such field)
    /// When it is read
    /// Then it has none: every slot is its formation's own.
    #[test]
    fn a_team_saved_before_slot_positions_has_none() {
        let mut json = serde_json::to_value(team()).unwrap();
        json.as_object_mut().unwrap().remove("slot_positions");

        let read: Team = serde_json::from_value(json).unwrap();

        assert!(read.slot_positions.is_empty());
    }

    /// Given a team with a slot moved within its line
    /// When it is written and read back
    /// Then the slot positions are as they were.
    #[test]
    fn slot_positions_survive_a_serde_round_trip() {
        let mut moved = team();
        moved.slot_positions = vec![Position::Goalkeeper, Position::DefensiveMidfielder];

        let read: Team = serde_json::from_str(&serde_json::to_string(&moved).unwrap()).unwrap();

        assert_eq!(read.slot_positions, moved.slot_positions);
    }

    /// Given a team with a slot moved in its 4-4-2
    /// When it changes formation, and then names the shape it plays
    /// Then the moved slots are cleared at the change and a repeat of the same shape keeps what was
    ///      set after it.
    #[test]
    fn a_change_of_formation_clears_the_moved_slots_and_a_repeat_keeps_them() {
        let mut moved = team();
        moved.formation = "4-4-2".to_string();
        moved.slot_positions = vec![Position::Goalkeeper; 11];

        moved.change_formation("4-4-2");
        assert_eq!(
            moved.slot_positions.len(),
            11,
            "the same shape changes nothing"
        );
        moved.change_formation("4-3-3");

        assert_eq!(moved.formation, "4-3-3");
        assert!(moved.slot_positions.is_empty());
    }
}

#[cfg(test)]
mod training_schedule_tests {
    use super::TrainingSchedule;

    fn days_trained(schedule: TrainingSchedule) -> Vec<u32> {
        (0..7)
            .filter(|weekday| schedule.is_training_day(*weekday))
            .collect()
    }

    /// Given an Intense week
    /// When each of its days is asked for
    /// Then the club trains on every day but Sunday.
    #[test]
    fn an_intense_week_rests_on_sunday_alone() {
        assert_eq!(days_trained(TrainingSchedule::Intense), [0, 1, 2, 3, 4, 5]);
    }

    /// Given a Balanced week
    /// When each of its days is asked for
    /// Then the club trains on Monday, Tuesday, Thursday and Friday.
    #[test]
    fn a_balanced_week_rests_on_wednesday_and_the_weekend() {
        assert_eq!(days_trained(TrainingSchedule::Balanced), [0, 1, 3, 4]);
    }

    /// Given a Light week
    /// When each of its days is asked for
    /// Then the club trains on Tuesday and Thursday.
    #[test]
    fn a_light_week_trains_on_tuesday_and_thursday() {
        assert_eq!(days_trained(TrainingSchedule::Light), [1, 3]);
    }
}
