use crate::career_stints::SeasonStints;
use crate::negotiation::ClubMood;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Player {
    pub id: String,
    pub match_name: String,
    pub full_name: String,
    pub date_of_birth: String,
    pub nationality: String,
    #[serde(default)]
    pub football_nation: String,
    #[serde(default)]
    pub birth_country: Option<String>,
    #[serde(default)]
    pub media: PlayerMedia,

    pub position: Position,

    // The player's natural/preferred position (never changed by formation logic)
    #[serde(default)]
    pub natural_position: Position,

    // Alternate positions this player can also play (with reduced effectiveness)
    #[serde(default)]
    pub alternate_positions: Vec<Position>,

    #[serde(default)]
    pub footedness: Footedness,

    #[serde(default = "default_weak_foot")]
    pub weak_foot: u8,

    // Core attributes 0-100
    pub attributes: PlayerAttributes,

    // Dynamic match/season values
    pub condition: u8, // 0-100 (short-term energy; depletes during matches, recovers daily)
    pub morale: u8,    // 0-100
    /// Long-term physical shape (0–100). Determines how fast condition depletes and
    /// recovers, and modulates injury risk. Changes slowly over weeks.
    #[serde(default = "default_fitness")]
    pub fitness: u8,

    pub injury: Option<Injury>,
    pub team_id: Option<String>,
    #[serde(default)]
    pub retired: bool,
    #[serde(default)]
    pub squad_role: SquadRole,

    // Traits / flairs derived from attributes
    #[serde(default)]
    pub traits: Vec<PlayerTrait>,

    // Derived ratings (set by ofm_core, backend is source of truth)
    /// Position-weighted overall rating (1–99). Computed from natural position.
    #[serde(default)]
    pub ovr: u8,
    /// Player's ceiling rating (1–99). Set at generation; higher than ovr for young players.
    /// The game's hidden truth: a screen always receives 0 here (`ofm_core::wire`), and reads the
    /// club's opinion of it from `get_potential_opinion` instead.
    #[serde(default)]
    pub potential: u8,

    // Contract & value
    //
    // A player's contract is not a field. It is the latest entry in `movement_history`
    // (see `contract_ledger`): read it with `wage()`, `contract_start()` and
    // `contract_end()`, and change it by recording a movement. The ledger still writes
    // `wage`, `contract_start` and `contract_end` when a player is serialized, so the
    // frontend and the save columns keep the shape they always had.
    pub market_value: u64,
    /// The price an author set for him, none when the game's formula priced him. No reader receives
    /// it: it names an exact figure for a player the club may only know a range for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub authored_value: Option<AuthoredValue>,

    // Season stats: every competitive match (`ofm_core::turn::post_match`).
    pub stats: PlayerSeasonStats,
    /// This season's league matches, keyed by the competition where they were played.
    /// Transfers preserve the entries; each division ranks only its own matches.
    #[serde(default)]
    pub league_stats_by_competition: std::collections::BTreeMap<String, PlayerSeasonStats>,

    // Career history
    pub career: Vec<CareerEntry>,
    /// The season in progress split by club, closed at every move and resolved into `career` rows
    /// at the rollover. It is saved in its own SQLite column (`player_repo`), not through this
    /// serializer, and no screen reads it: like the archives on `Game`, the wire never carries it,
    /// so the TypeScript type and the JSON agree. A JSON player (a legacy save) has none.
    #[serde(skip)]
    #[ts(skip)]
    pub season_stints: SeasonStints,
    /// Whether he is safe from the two rules that take an unwanted player out of the game: leaving
    /// at 21 and retiring after seasons without a club. True for a player a package author made,
    /// and for everyone in a save or a world file that cannot say who that was. Saved in its own
    /// SQLite column; no screen and no exported world carries it.
    #[serde(skip)]
    #[ts(skip)]
    pub protected_from_leaving: bool,
    /// The day (ISO date) he has been without a club since, for a free agent whose history holds no
    /// release. Read it through [`Player::without_a_club_since`]. Saved like the field above.
    #[serde(skip)]
    #[ts(skip)]
    pub free_since: Option<String>,
    /// Every move and every contract. Flattened so the wire and the saves keep their
    /// keys: it reads and writes `movement_history`, `wage`, `contract_start` and
    /// `contract_end` itself.
    #[serde(flatten)]
    pub movement_history: crate::contract_ledger::MovementLedger,

    // Individual training focus override (takes priority over group and team default)
    #[serde(default)]
    pub training_focus: Option<crate::team::TrainingFocus>,

    // Transfer status
    #[serde(default)]
    pub transfer_listed: bool,
    #[serde(default)]
    pub loan_listed: bool,
    #[serde(default)]
    pub transfer_offers: Vec<TransferOffer>,
    #[serde(default)]
    pub loan_offers: Vec<LoanOffer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_loan: Option<ActiveLoan>,
    #[serde(default)]
    pub morale_core: PlayerMoraleCore,

    /// Jersey/squad number (1–99). None means unassigned.
    #[serde(default)]
    pub jersey_number: Option<u8>,
}

/// A market value an author set, with the point it is measured from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AuthoredValue {
    pub value: u64,
    /// What his rating and age made him worth when the career opened. 0 until it has.
    #[serde(default)]
    pub worth_at_start: u64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, TS)]
pub struct PlayerMedia {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize, TS)]
pub enum Position {
    #[default]
    Goalkeeper,
    Defender,
    Midfielder,
    Forward,
    RightBack,
    CenterBack,
    LeftBack,
    RightWingBack,
    LeftWingBack,
    DefensiveMidfielder,
    CentralMidfielder,
    AttackingMidfielder,
    RightMidfielder,
    LeftMidfielder,
    RightWinger,
    LeftWinger,
    Striker,
}

impl Position {
    /// Every position, so a table over positions cannot miss one. A new variant breaks the
    /// exhaustive match in `position_all_lists_every_variant_once`; add it to that match, to its
    /// `VARIANTS` constant and to this list.
    pub const ALL: [Position; 17] = [
        Position::Goalkeeper,
        Position::Defender,
        Position::Midfielder,
        Position::Forward,
        Position::RightBack,
        Position::CenterBack,
        Position::LeftBack,
        Position::RightWingBack,
        Position::LeftWingBack,
        Position::DefensiveMidfielder,
        Position::CentralMidfielder,
        Position::AttackingMidfielder,
        Position::RightMidfielder,
        Position::LeftMidfielder,
        Position::RightWinger,
        Position::LeftWinger,
        Position::Striker,
    ];

    /// Every role a player in this position may be given, `Standard` first.
    ///
    /// This is the canonical backend table. It lived in the Tauri command layer,
    /// which put it out of reach of anything below the commands — so a second
    /// backend copy was the only way for `ofm_core` to assign a role, and there
    /// were already two more (the engine's own mirror, which the crate-boundary
    /// rule requires, and `src/lib/playerRoles.ts` on the front end). Which
    /// roles a position admits is a property of the two types, in the same way
    /// `TrainingSchedule::is_training_day` is a property of a schedule, so it
    /// belongs here where every layer can reach it.
    ///
    /// **The front-end mirror must stay in lock-step, and nothing checks that
    /// mechanically.** `role_valid_for_position_matches_canonical_table` in
    /// `commands/squad.rs` pins this table to a literal copy of it, and
    /// `src/lib/playerRoles.test.ts` pins the TypeScript mirror to its own; no
    /// test compares the two. Change one side, change the other.
    ///
    /// The four coarse buckets are the legacy position groups, and they admit
    /// every role of every granular position beneath them — a squad generated
    /// today is entirely coarse (`generation/slots.rs` hands out `Goalkeeper`,
    /// `Defender`, `Midfielder`, `Forward` and nothing finer), so these are the
    /// arms that get the most use, not the least.
    pub fn valid_roles(&self) -> &'static [crate::team::PlayerRole] {
        use crate::team::PlayerRole as R;
        match self {
            Position::Goalkeeper => &[R::Standard, R::BallPlayingKeeper, R::SweeperKeeper],
            Position::CenterBack => &[R::Standard, R::Stopper, R::CoverCB, R::BallPlayingCB],
            Position::RightBack
            | Position::LeftBack
            | Position::RightWingBack
            | Position::LeftWingBack => &[
                R::Standard,
                R::AttackingFB,
                R::DefensiveFB,
                R::InvertedFB,
                R::WingBack,
            ],
            Position::DefensiveMidfielder => &[
                R::Standard,
                R::AnchorMan,
                R::BallWinner,
                R::DeepLyingPlaymaker,
            ],
            Position::CentralMidfielder => &[R::Standard, R::BoxToBox, R::Carrilero, R::Mezzala],
            Position::AttackingMidfielder => &[R::Standard, R::AdvancedPlaymaker, R::ShadowStriker],
            Position::RightMidfielder
            | Position::LeftMidfielder
            | Position::RightWinger
            | Position::LeftWinger => &[
                R::Standard,
                R::WideForward,
                R::InsideForward,
                R::InvertedWinger,
            ],
            Position::Striker => &[
                R::Standard,
                R::Poacher,
                R::TargetMan,
                R::DeepLyingForward,
                R::False9,
                R::PressingForward,
                R::CompleteForward,
            ],
            // Coarse buckets: the union of the granular positions they cover.
            Position::Defender => &[
                R::Standard,
                R::Stopper,
                R::CoverCB,
                R::BallPlayingCB,
                R::AttackingFB,
                R::DefensiveFB,
                R::InvertedFB,
                R::WingBack,
            ],
            Position::Midfielder => &[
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
            Position::Forward => &[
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
        }
    }

    /// Whether this position admits that role. See [`Position::valid_roles`].
    pub fn admits_role(&self, role: &crate::team::PlayerRole) -> bool {
        self.valid_roles().contains(role)
    }

    /// Whether this is one of the four coarse positions an older save wrote (`Defender`,
    /// `Midfielder`, `Forward`) or `Goalkeeper`, which is in the set on purpose although a keeper
    /// was never coarse.
    ///
    /// `Player::natural_position` is `#[serde(default)]` and `Position`'s default is `Goalkeeper`,
    /// so a save from before the field existed loads every player as a natural goalkeeper. Counting
    /// `Goalkeeper` here is what makes the load-time identity upgrade
    /// (`ofm_core::player_identity::needs_identity_upgrade`) and `primary_position` read his
    /// `position` instead of trusting that default. Dropping it would turn those players into
    /// keepers, so a caller that wants only the three outfield buckets must say so (match them
    /// explicitly, as `critical_penalty` does), not reuse this.
    pub fn is_legacy_bucket(&self) -> bool {
        matches!(
            self,
            Position::Goalkeeper | Position::Defender | Position::Midfielder | Position::Forward
        )
    }

    /// Where the position sits in a squad list: goalkeeper first, then the back line, midfield and
    /// attack, so a list sorted by it reads in pitch order. Each legacy bucket takes the round
    /// number at the start of its line (Defender 20, CenterBack 21 ...), so an unmigrated player
    /// stays next to his granular teammates instead of scattering to the end.
    pub fn sort_rank(&self) -> u32 {
        match self {
            Position::Goalkeeper => 10,
            Position::Defender => 20,
            Position::CenterBack => 21,
            Position::LeftBack => 22,
            Position::RightBack => 23,
            Position::LeftWingBack => 24,
            Position::RightWingBack => 25,
            Position::Midfielder => 30,
            Position::DefensiveMidfielder => 31,
            Position::CentralMidfielder => 32,
            Position::AttackingMidfielder => 33,
            Position::LeftMidfielder => 34,
            Position::RightMidfielder => 35,
            Position::Forward => 40,
            Position::LeftWinger => 41,
            Position::RightWinger => 42,
            Position::Striker => 43,
        }
    }

    pub fn to_group_position(&self) -> Position {
        match self {
            Position::Goalkeeper => Position::Goalkeeper,
            Position::Defender
            | Position::RightBack
            | Position::CenterBack
            | Position::LeftBack
            | Position::RightWingBack
            | Position::LeftWingBack => Position::Defender,
            Position::Midfielder
            | Position::DefensiveMidfielder
            | Position::CentralMidfielder
            | Position::AttackingMidfielder
            | Position::RightMidfielder
            | Position::LeftMidfielder => Position::Midfielder,
            Position::Forward
            | Position::RightWinger
            | Position::LeftWinger
            | Position::Striker => Position::Forward,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, TS)]
pub enum Footedness {
    Left,
    #[default]
    Right,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, TS)]
pub enum SquadRole {
    #[default]
    Senior,
    Youth,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct PlayerAttributes {
    // Physical
    pub pace: u8,
    pub stamina: u8,
    pub strength: u8,
    #[serde(default = "default_attr")]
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
    #[serde(default = "default_attr")]
    pub composure: u8,
    #[serde(default = "default_attr")]
    pub aggression: u8,
    #[serde(default = "default_attr")]
    pub teamwork: u8,
    #[serde(default = "default_attr")]
    pub leadership: u8,

    // Goalkeeper
    #[serde(default = "default_attr")]
    pub handling: u8,
    #[serde(default = "default_attr")]
    pub reflexes: u8,
    #[serde(default = "default_attr")]
    pub aerial: u8,
}

/// The name of one of a player's attributes: the [`PlayerAttributes`] field it reads, spelled as
/// that field is (and so as the screens' `common.attributes.*` labels are).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum AttributeKey {
    Pace,
    Stamina,
    Strength,
    Agility,
    Passing,
    Shooting,
    Tackling,
    Dribbling,
    Defending,
    Positioning,
    Vision,
    Decisions,
    Composure,
    Aggression,
    Teamwork,
    Leadership,
    Handling,
    Reflexes,
    Aerial,
}

impl AttributeKey {
    /// Every attribute, in the order `PlayerAttributes` declares them.
    pub const ALL: [AttributeKey; 19] = [
        AttributeKey::Pace,
        AttributeKey::Stamina,
        AttributeKey::Strength,
        AttributeKey::Agility,
        AttributeKey::Passing,
        AttributeKey::Shooting,
        AttributeKey::Tackling,
        AttributeKey::Dribbling,
        AttributeKey::Defending,
        AttributeKey::Positioning,
        AttributeKey::Vision,
        AttributeKey::Decisions,
        AttributeKey::Composure,
        AttributeKey::Aggression,
        AttributeKey::Teamwork,
        AttributeKey::Leadership,
        AttributeKey::Handling,
        AttributeKey::Reflexes,
        AttributeKey::Aerial,
    ];

    /// This attribute's value in `attributes`.
    pub fn value_in(self, attributes: &PlayerAttributes) -> u8 {
        match self {
            AttributeKey::Pace => attributes.pace,
            AttributeKey::Stamina => attributes.stamina,
            AttributeKey::Strength => attributes.strength,
            AttributeKey::Agility => attributes.agility,
            AttributeKey::Passing => attributes.passing,
            AttributeKey::Shooting => attributes.shooting,
            AttributeKey::Tackling => attributes.tackling,
            AttributeKey::Dribbling => attributes.dribbling,
            AttributeKey::Defending => attributes.defending,
            AttributeKey::Positioning => attributes.positioning,
            AttributeKey::Vision => attributes.vision,
            AttributeKey::Decisions => attributes.decisions,
            AttributeKey::Composure => attributes.composure,
            AttributeKey::Aggression => attributes.aggression,
            AttributeKey::Teamwork => attributes.teamwork,
            AttributeKey::Leadership => attributes.leadership,
            AttributeKey::Handling => attributes.handling,
            AttributeKey::Reflexes => attributes.reflexes,
            AttributeKey::Aerial => attributes.aerial,
        }
    }
}

fn default_attr() -> u8 {
    50
}

/// The range a weak-foot skill is held to. `Player::weak_foot` is a bare `u8`, so
/// nothing in the type stops a 0 or a 200; the rating clamps to this, and package
/// validation refuses a value outside it, from the one definition.
pub const WEAK_FOOT_MIN: u8 = 1;
pub const WEAK_FOOT_MAX: u8 = 5;

/// Default used when a save predates weak-foot ratings.
pub fn default_weak_foot() -> u8 {
    2
}

fn default_fitness() -> u8 {
    75
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Injury {
    pub name: String,
    pub days_remaining: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub enum PlayerIssueCategory {
    Contract,
    PlayingTime,
    Morale,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct PlayerIssue {
    pub category: PlayerIssueCategory,
    pub severity: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[serde(default)]
pub struct RecentTreatmentMemory {
    pub action_key: String,
    pub times_recently_used: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub enum PlayerPromiseKind {
    PlayingTime,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
pub enum RenewalSessionStatus {
    #[default]
    Idle,
    Open,
    Agreed,
    Blocked,
    Stalled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
pub enum RenewalSessionOutcome {
    #[default]
    None,
    AcceptedByManager,
    AcceptedByAssistant,
    RejectedByPlayer,
    BlockedByManager,
    Stalled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContractExitIntent {
    LetExpire {
        set_on: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(default)]
pub struct ContractRenewalState {
    pub status: RenewalSessionStatus,
    pub manager_blocked_until: Option<String>,
    pub last_attempt_date: Option<String>,
    pub last_assistant_attempt_date: Option<String>,
    pub last_outcome: Option<RenewalSessionOutcome>,
    pub conversation_round: u8,
    pub exit_intent: Option<ContractExitIntent>,
}

impl Default for ContractRenewalState {
    fn default() -> Self {
        Self {
            status: RenewalSessionStatus::Idle,
            manager_blocked_until: None,
            last_attempt_date: None,
            last_assistant_attempt_date: None,
            last_outcome: None,
            conversation_round: 0,
            exit_intent: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(default)]
pub struct PlayerPromise {
    pub kind: PlayerPromiseKind,
    pub matches_remaining: u8,
}

impl Default for PlayerPromise {
    fn default() -> Self {
        Self {
            kind: PlayerPromiseKind::PlayingTime,
            matches_remaining: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(default)]
pub struct PlayerMoraleCore {
    pub manager_trust: u8,
    pub unresolved_issue: Option<PlayerIssue>,
    pub recent_treatment: Option<RecentTreatmentMemory>,
    pub pending_promise: Option<PlayerPromise>,
    pub talk_cooldown_until: Option<String>,
    pub renewal_state: Option<ContractRenewalState>,
}

impl Default for PlayerMoraleCore {
    fn default() -> Self {
        Self {
            manager_trust: 50,
            unresolved_issue: None,
            recent_treatment: None,
            pending_promise: None,
            talk_cooldown_until: None,
            renewal_state: None,
        }
    }
}

fn default_transfer_offer_status() -> TransferOfferStatus {
    TransferOfferStatus::Pending
}

fn default_transfer_offer_date() -> String {
    String::new()
}

fn default_transfer_offer_round() -> u8 {
    0
}

fn default_loan_offer_round() -> u8 {
    0
}

fn default_loan_offer_status() -> LoanOfferStatus {
    LoanOfferStatus::Pending
}

fn default_loan_offer_date() -> String {
    String::new()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default, TS)]
#[serde(default)]
pub struct PlayerSeasonStats {
    pub appearances: u32,
    pub goals: u32,
    pub assists: u32,
    pub clean_sheets: u32,
    pub yellow_cards: u32,
    pub red_cards: u32,
    pub avg_rating: f32,
    /// Matches that fed `avg_rating`; appearances below the rating threshold
    /// and matches from before ratings existed are not among them.
    pub rated_appearances: u32,
    pub minutes_played: u32,
    pub shots: u32,
    pub shots_on_target: u32,
    pub passes_completed: u32,
    pub passes_attempted: u32,
    pub tackles_won: u32,
    pub interceptions: u32,
    pub fouls_committed: u32,
    /// The club he last played for in these matches, which for a player on loan is the club that
    /// borrowed him. Kept for one league's matches, whose awards name it (#1669). `None` in his
    /// totals over every competition, and in a save from before it was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_club_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct CareerEntry {
    pub season: u32,
    pub team_id: String,
    pub team_name: String,
    pub appearances: u32,
    pub goals: u32,
    pub assists: u32,
    // The three days below are `YYYY-MM-DD`, the format of a movement's `date`. A row from before
    // they were kept has none, and a package's rows need not carry them (#1402); `None` is left
    // out of the file, so exports and the editor's files hold no nulls.
    //
    // The day he arrived at the club for this stint; `None` when he was there as the season began.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    // The day he left the club; `None` while he was there at the season's end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    // The day the season's stats began counting (the real reset, which is not always the
    // calendar's start); the same on every row of one season.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season_began_on: Option<String>,
    // The four below are the season's snapshot, written at its end for a row that exists (a
    // club he appeared for). `None` is not recorded: a row from before they were kept, a row a
    // package wrote, a generated past season. Left out of the file when None, like the days.
    //
    /// His rating at the season's end, before he aged; the same on every row of one season.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ovr: Option<u8>,
    /// His true potential at the season's end: the game's record, never sent to a reader
    /// (`ofm_core::wire`), and never a number on a list. Same on every row of one season.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub potential: Option<u8>,
    /// The minutes he played for this club that season (`Some(n)`: a row exists only with
    /// appearances); `None` when they were not recorded, which is not 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
    /// His average match rating at this club over the matches that were rated; `None` when
    /// none was. Kept as computed: a screen rounds it where it shows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub average_rating: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum PlayerMovementKind {
    PermanentTransfer,
    LoanStart,
    LoanReturn,
    LoanToBuy,
    FreeAgentSigning,
    Released,
    /// A new agreement with the club he is already at.
    Renewal,
    Retired,
    /// The contract in force when a career opened, or made from a save that
    /// predates the ledger.
    InitialContract,
}

impl PlayerMovementKind {
    /// Whether the club he plays for changes with this movement. A loan's purchase makes the
    /// borrower his owner without moving him, and a renewal, a retirement and an opening
    /// contract do not move him either.
    pub fn changes_where_he_plays(&self) -> bool {
        matches!(
            self,
            Self::PermanentTransfer
                | Self::LoanStart
                | Self::LoanReturn
                | Self::FreeAgentSigning
                | Self::Released
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct PlayerMovementEntry {
    pub date: String,
    pub kind: PlayerMovementKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_team_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_team_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_team_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_team_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fee: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loan_end_date: Option<String>,
    /// Present when this entry establishes a contract. See `contract_ledger`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract: Option<crate::contract_ledger::ContractRecord>,
    /// Present on a `Released` entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_reason: Option<crate::contract_ledger::ReleaseReason>,
}

impl PlayerMovementEntry {
    /// An entry with nothing but its date and kind; the rest is filled by struct
    /// update at the call site, so a new optional field does not touch every caller.
    pub fn new(date: impl Into<String>, kind: PlayerMovementKind) -> Self {
        Self {
            date: date.into(),
            kind,
            from_team_id: None,
            from_team_name: None,
            to_team_id: None,
            to_team_name: None,
            fee: None,
            loan_end_date: None,
            contract: None,
            release_reason: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct TransferOffer {
    pub id: String,
    pub from_team_id: String,
    pub fee: u64,
    pub wage_offered: u32,
    #[serde(default)]
    pub last_manager_fee: Option<u64>,
    #[serde(default = "default_transfer_offer_round")]
    pub negotiation_round: u8,
    #[serde(default)]
    pub suggested_counter_fee: Option<u64>,
    #[serde(default = "default_transfer_offer_status")]
    pub status: TransferOfferStatus,
    #[serde(default = "default_transfer_offer_date")]
    pub date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registration_date: Option<String>,
    /// Why an agreed transfer was voided at registration, rather than abandoned during talks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registration_failure_reason: Option<TransferRegistrationFailureReason>,
    /// When talks ended, for offers that were rejected or withdrawn.
    ///
    /// Distinct from `date`, which is when the offer *arrived* and is rewritten whenever a club
    /// re-opens talks — so it can never answer "how long ago was this club turned away".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_on: Option<String>,
    /// Kept so that reopening the talks shows what the last answer showed. None for an approach
    /// not yet answered, and in saves from before it was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub club_mood: Option<ClubMood>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub enum TransferOfferStatus {
    Pending,
    PendingRegistration,
    Accepted,
    Rejected,
    Withdrawn,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
pub enum TransferRegistrationFailureReason {
    InsufficientFunds,
    LoanConflict,
    PlayerUnavailable,
    RegistrationBlocked,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct LoanOffer {
    pub id: String,
    pub from_team_id: String,
    pub parent_team_id: String,
    pub start_date: String,
    pub end_date: String,
    pub wage_contribution_pct: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buy_option_fee: Option<u64>,
    #[serde(default)]
    pub last_manager_wage_contribution_pct: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_manager_end_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_manager_buy_option_fee: Option<u64>,
    #[serde(default = "default_loan_offer_round")]
    pub negotiation_round: u8,
    #[serde(default)]
    pub suggested_wage_contribution_pct: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_end_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_buy_option_fee: Option<u64>,
    #[serde(default = "default_loan_offer_status")]
    pub status: LoanOfferStatus,
    #[serde(default = "default_loan_offer_date")]
    pub date: String,
    /// When talks ended, for offers that were rejected or withdrawn. See
    /// [`TransferOffer::closed_on`] for why `date` cannot serve this purpose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_on: Option<String>,
}

impl LoanOffer {
    /// Whether `team_id` is a party to this loan: the club borrowing the player
    /// (`from_team_id`) or the club lending him (`parent_team_id`).
    pub fn involves(&self, team_id: &str) -> bool {
        self.from_team_id == team_id || self.parent_team_id == team_id
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub enum LoanOfferStatus {
    Pending,
    PendingRegistration,
    Accepted,
    Rejected,
    Withdrawn,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct ActiveLoan {
    pub parent_team_id: String,
    pub loan_team_id: String,
    pub start_date: String,
    pub end_date: String,
    pub wage_contribution_pct: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buy_option_fee: Option<u64>,
    #[serde(default)]
    pub loan_start_minutes: u32,
    #[serde(default)]
    pub loan_start_appearances: u32,
    #[serde(default)]
    pub development_reported_minutes: u32,
    #[serde(default)]
    pub development_reported_appearances: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
pub enum PlayerTrait {
    // Physical
    Speedster, // pace >= 85
    Tank,      // strength >= 85 && stamina >= 75
    Agile,     // agility >= 85
    Tireless,  // stamina >= 90
    // Technical
    Playmaker,    // passing >= 80 && vision >= 80
    Sharpshooter, // shooting >= 85
    Dribbler,     // dribbling >= 85
    BallWinner,   // tackling >= 80 && aggression >= 70
    Rock,         // defending >= 85 && positioning >= 75
    // Mental
    Leader,     // leadership >= 85 && teamwork >= 75
    CoolHead,   // composure >= 85 && decisions >= 80
    Visionary,  // vision >= 85
    HotHead,    // aggression >= 85 && composure < 50
    TeamPlayer, // teamwork >= 85
    // Goalkeeper-oriented. Like every trait here, earned from attributes alone, by any player:
    // `compute_traits` reads no position (#596).
    SafeHands,       // handling >= 85
    CatReflexes,     // reflexes >= 85
    AerialDominance, // aerial >= 85
    // Combo / Special
    CompleteForward, // shooting >= 75 && dribbling >= 75 && pace >= 70 && strength >= 70
    Engine,          // stamina >= 85 && pace >= 70 && teamwork >= 75
    SetPieceSpecialist, // passing >= 80 && shooting >= 75 && vision >= 75
    // Potential / Star
    // The stored trait uses true potential. The profile applies the same rule to the club's
    // estimate. See ofm_core::player_rating::qualifies_for_wonderkid and PotentialOpinion::of.
    Wonderkid,
}

/// Derive traits purely from a player's attributes (position-independent).
pub fn compute_traits(attrs: &PlayerAttributes, _position: &Position) -> Vec<PlayerTrait> {
    let mut traits = Vec::new();

    // Physical
    if attrs.pace >= 85 {
        traits.push(PlayerTrait::Speedster);
    }
    if attrs.strength >= 85 && attrs.stamina >= 75 {
        traits.push(PlayerTrait::Tank);
    }
    if attrs.agility >= 85 {
        traits.push(PlayerTrait::Agile);
    }
    if attrs.stamina >= 90 {
        traits.push(PlayerTrait::Tireless);
    }

    // Technical
    if attrs.passing >= 80 && attrs.vision >= 80 {
        traits.push(PlayerTrait::Playmaker);
    }
    if attrs.shooting >= 85 {
        traits.push(PlayerTrait::Sharpshooter);
    }
    if attrs.dribbling >= 85 {
        traits.push(PlayerTrait::Dribbler);
    }
    if attrs.tackling >= 80 && attrs.aggression >= 70 {
        traits.push(PlayerTrait::BallWinner);
    }
    if attrs.defending >= 85 && attrs.positioning >= 75 {
        traits.push(PlayerTrait::Rock);
    }

    // Mental
    if attrs.leadership >= 85 && attrs.teamwork >= 75 {
        traits.push(PlayerTrait::Leader);
    }
    if attrs.composure >= 85 && attrs.decisions >= 80 {
        traits.push(PlayerTrait::CoolHead);
    }
    if attrs.vision >= 85 {
        traits.push(PlayerTrait::Visionary);
    }
    if attrs.aggression >= 85 && attrs.composure < 50 {
        traits.push(PlayerTrait::HotHead);
    }
    if attrs.teamwork >= 85 {
        traits.push(PlayerTrait::TeamPlayer);
    }

    // Goalkeeper-oriented (any player with high GK stats can earn these)
    if attrs.handling >= 85 {
        traits.push(PlayerTrait::SafeHands);
    }
    if attrs.reflexes >= 85 {
        traits.push(PlayerTrait::CatReflexes);
    }
    if attrs.aerial >= 85 {
        traits.push(PlayerTrait::AerialDominance);
    }

    // Combo / Special — purely attribute-based
    if attrs.shooting >= 75 && attrs.dribbling >= 75 && attrs.pace >= 70 && attrs.strength >= 70 {
        traits.push(PlayerTrait::CompleteForward);
    }
    if attrs.stamina >= 85 && attrs.pace >= 70 && attrs.teamwork >= 75 {
        traits.push(PlayerTrait::Engine);
    }
    if attrs.passing >= 80 && attrs.shooting >= 75 && attrs.vision >= 75 {
        traits.push(PlayerTrait::SetPieceSpecialist);
    }

    traits
}

impl Player {
    /// This season's totals in the division `division_id` alone, as that division's tables and
    /// awards count them: its own matches, not a cup run or another competition. `None` when he has
    /// played none of its matches.
    pub fn division_stats(&self, division_id: &str) -> Option<&PlayerSeasonStats> {
        self.league_stats_by_competition.get(division_id)
    }

    /// Starts his season totals over: the totals, and the split of them by club, which means
    /// nothing against fresh totals. The one place both are cleared together.
    pub fn reset_season_totals(&mut self) {
        self.stats = PlayerSeasonStats::default();
        self.season_stints = SeasonStints::default();
    }

    pub fn new(
        id: String,
        match_name: String,
        full_name: String,
        date_of_birth: String,
        nationality: String,
        position: Position,
        attributes: PlayerAttributes,
    ) -> Self {
        let traits = compute_traits(&attributes, &position);
        let football_nation = crate::identity::normalize_football_nation_code(&nationality);
        let birth_country = crate::identity::derive_birth_country_code(&nationality);
        Self {
            id,
            match_name,
            full_name,
            date_of_birth,
            nationality,
            football_nation,
            birth_country,
            media: PlayerMedia::default(),
            natural_position: position.clone(),
            position,
            alternate_positions: Vec::new(),
            footedness: Footedness::default(),
            weak_foot: default_weak_foot(),
            attributes,
            condition: 100,
            morale: 100,
            fitness: 75,
            injury: None,
            team_id: None,
            retired: false,
            squad_role: SquadRole::Senior,
            traits,
            ovr: 0,
            potential: 0,
            market_value: 0,
            authored_value: None,
            stats: PlayerSeasonStats::default(),
            league_stats_by_competition: Default::default(),
            career: Vec::new(),
            season_stints: Default::default(),
            protected_from_leaving: false,
            free_since: None,
            movement_history: Default::default(),
            training_focus: None,
            transfer_listed: false,
            loan_listed: false,
            transfer_offers: Vec::new(),
            loan_offers: Vec::new(),
            active_loan: None,
            morale_core: PlayerMoraleCore::default(),
            jersey_number: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given an offer with feedback, when it is serialized for the screen,
    /// then its TypeScript declaration includes the optional mood that serde sends.
    #[test]
    fn the_transfer_offer_wire_type_includes_the_recorded_club_mood() {
        let offer: TransferOffer = serde_json::from_value(serde_json::json!({
            "id": "bid", "from_team_id": "buyer", "fee": 610000, "wage_offered": 0,
            "club_mood": {"mood": "tense", "tension": 72, "patience": 40}
        }))
        .unwrap();
        let sent = serde_json::to_value(offer).unwrap();
        assert_eq!(sent["club_mood"]["mood"], "tense");
        let declaration = TransferOffer::decl(&ts_rs::Config::new());
        assert!(
            declaration.contains("club_mood?: ClubMood"),
            "{declaration}"
        );
    }

    /// Given two offers with partial mood records, when the saved list is read,
    /// then both offers survive with their recorded values and defaults for missing fields.
    #[test]
    fn partial_club_moods_preserve_the_offer_list() {
        use crate::negotiation::NegotiationMood;

        let offers: Vec<TransferOffer> = serde_json::from_value(serde_json::json!([
            {"id": "first", "from_team_id": "a", "fee": 610000, "wage_offered": 0,
             "club_mood": {"mood": "guarded"}},
            {"id": "second", "from_team_id": "b", "fee": 750000, "wage_offered": 0,
             "club_mood": {"tension": 61, "patience": 23}}
        ]))
        .unwrap();

        assert_eq!(offers.len(), 2);
        let first = offers[0].club_mood.as_ref().unwrap();
        assert_eq!(first.mood, NegotiationMood::Guarded);
        assert_eq!((first.tension, first.patience), (0, 0));
        let second = offers[1].club_mood.as_ref().unwrap();
        assert_eq!(second.mood, NegotiationMood::Calm);
        assert_eq!((second.tension, second.patience), (61, 23));
    }

    /// Given a career row written before seasons kept a snapshot (or by a package)
    /// When it is read
    /// Then it loads, with none of the snapshot recorded (None, which is not 0), and writes none
    ///      of it back
    #[test]
    fn an_old_career_row_has_no_snapshot() {
        let entry: CareerEntry = serde_json::from_str(
            r#"{"season":2024,"team_id":"t","team_name":"T FC","appearances":30,"goals":4,"assists":9}"#,
        )
        .unwrap();

        assert_eq!(
            (
                entry.ovr,
                entry.potential,
                entry.minutes,
                entry.average_rating
            ),
            (None, None, None, None)
        );
        let written = serde_json::to_value(&entry).unwrap();
        for key in ["ovr", "potential", "minutes", "average_rating"] {
            assert!(written.get(key).is_none(), "{key} is left out of the file");
        }
    }

    /// Given a loan from "lender" to "borrower"
    /// When each club, and a third, is asked whether it is a party to it
    /// Then the borrower and the lender are, and the third club is not
    #[test]
    fn a_loan_involves_its_borrower_and_its_lender_only() {
        let loan: LoanOffer = serde_json::from_value(serde_json::json!({
            "id": "loan", "from_team_id": "borrower", "parent_team_id": "lender",
            "start_date": "2026-01-12", "end_date": "2026-06-30", "wage_contribution_pct": 50
        }))
        .unwrap();

        assert!(loan.involves("borrower"));
        assert!(loan.involves("lender"));
        assert!(!loan.involves("third"));
    }

    /// Given an attribute block whose nineteen values all differ
    /// When each attribute name is written and read from it
    /// Then the names are exactly the block's own field names, each once, and each reads its own
    ///      field: a name the screens look up as a label always names a real attribute
    #[test]
    fn every_attribute_name_is_a_field_of_the_attribute_block_and_reads_it() {
        let names: Vec<String> = AttributeKey::ALL
            .iter()
            .map(|key| {
                serde_json::to_value(key)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        let values: serde_json::Map<String, serde_json::Value> = names
            .iter()
            .enumerate()
            .map(|(index, name)| (name.clone(), serde_json::Value::from(index as u8 + 1)))
            .collect();
        let attributes: PlayerAttributes =
            serde_json::from_value(serde_json::Value::Object(values.clone())).unwrap();
        let fields = serde_json::to_value(&attributes).unwrap();
        let mut field_names: Vec<&String> = fields.as_object().unwrap().keys().collect();
        let mut sorted_names: Vec<&String> = names.iter().collect();
        field_names.sort();
        sorted_names.sort();

        assert_eq!(sorted_names, field_names);
        for (key, name) in AttributeKey::ALL.iter().zip(&names) {
            assert_eq!(
                serde_json::Value::from(key.value_in(&attributes)),
                values[name],
                "{name}"
            );
        }
    }

    /// Given every position,
    /// When its sort rank is read,
    /// Then the ranks are all different, a position ranks inside the band of its group (the bucket's
    ///      round number up to nine more), and the keeper is first and the striker last.
    #[test]
    fn sort_rank_puts_each_position_in_its_groups_band_in_pitch_order() {
        let mut ranks: Vec<u32> = Position::ALL.iter().map(Position::sort_rank).collect();
        ranks.sort_unstable();
        ranks.dedup();
        assert_eq!(ranks.len(), Position::ALL.len());

        for position in Position::ALL {
            let band_start = position.to_group_position().sort_rank();
            assert!(
                (band_start..band_start + 10).contains(&position.sort_rank()),
                "{position:?}"
            );
        }
        assert_eq!(Position::Goalkeeper.sort_rank(), 10);
        assert_eq!(
            Position::ALL.iter().map(Position::sort_rank).max(),
            Some(43)
        );
        assert!(Position::Defender.sort_rank() < Position::Midfielder.sort_rank());
        assert!(Position::Midfielder.sort_rank() < Position::Forward.sort_rank());
    }

    /// Given the list of every position and an exhaustive numbering of the enum's variants,
    /// When the list is checked against it,
    /// Then the list has one entry per number: a variant added to the enum breaks the numbering
    ///      until it gets one, and the list is short until it is added to it too.
    #[test]
    fn position_all_lists_every_variant_once() {
        const VARIANTS: usize = 17;
        fn number(position: &Position) -> usize {
            match position {
                Position::Goalkeeper => 0,
                Position::Defender => 1,
                Position::Midfielder => 2,
                Position::Forward => 3,
                Position::RightBack => 4,
                Position::CenterBack => 5,
                Position::LeftBack => 6,
                Position::RightWingBack => 7,
                Position::LeftWingBack => 8,
                Position::DefensiveMidfielder => 9,
                Position::CentralMidfielder => 10,
                Position::AttackingMidfielder => 11,
                Position::RightMidfielder => 12,
                Position::LeftMidfielder => 13,
                Position::RightWinger => 14,
                Position::LeftWinger => 15,
                Position::Striker => 16,
            }
        }

        let mut numbers: Vec<usize> = Position::ALL.iter().map(number).collect();
        numbers.sort_unstable();

        assert_eq!(numbers, (0..VARIANTS).collect::<Vec<_>>());
    }

    fn sample_attributes() -> PlayerAttributes {
        PlayerAttributes {
            pace: 70,
            stamina: 72,
            strength: 65,
            agility: 68,
            passing: 74,
            shooting: 61,
            tackling: 58,
            dribbling: 69,
            defending: 56,
            positioning: 67,
            vision: 73,
            decisions: 71,
            composure: 66,
            aggression: 54,
            teamwork: 76,
            leadership: 49,
            handling: 20,
            reflexes: 24,
            aerial: 44,
        }
    }

    #[test]
    fn player_new_defaults_footedness_and_weak_foot() {
        let player = Player::new(
            "p-001".to_string(),
            "J. Smith".to_string(),
            "John Smith".to_string(),
            "2000-01-15".to_string(),
            "GB".to_string(),
            Position::Midfielder,
            sample_attributes(),
        );

        assert_eq!(player.footedness, Footedness::Right);
        assert_eq!(player.weak_foot, 2);
        assert_eq!(player.squad_role, SquadRole::Senior);
        assert_eq!(player.squad_role, SquadRole::Senior);
    }

    #[test]
    fn position_group_conversion_maps_granular_positions_back_to_legacy_groups() {
        assert_eq!(Position::RightBack.to_group_position(), Position::Defender);
        assert_eq!(
            Position::AttackingMidfielder.to_group_position(),
            Position::Midfielder,
        );
        assert_eq!(Position::LeftWinger.to_group_position(), Position::Forward);
    }

    #[test]
    fn player_deserialization_defaults_missing_foot_fields() {
        let player: Player = serde_json::from_value(serde_json::json!({
            "id": "p-legacy",
            "match_name": "J. Legacy",
            "full_name": "John Legacy",
            "date_of_birth": "2000-01-15",
            "nationality": "GB",
            "position": "Midfielder",
            "natural_position": "Midfielder",
            "alternate_positions": [],
            "attributes": sample_attributes(),
            "condition": 100,
            "morale": 100,
            "injury": null,
            "team_id": null,
            "traits": [],
            "contract_end": null,
            "wage": 0,
            "market_value": 0,
            "stats": {},
            "career": [],
            "transfer_listed": false,
            "loan_listed": false,
            "transfer_offers": [],
            "morale_core": {}
        }))
        .expect("legacy player json should deserialize");

        assert_eq!(player.footedness, Footedness::Right);
        assert_eq!(player.weak_foot, 2);
        assert_eq!(player.natural_position, Position::Midfielder);
        assert!(!player.retired);
        assert!(player.movement_history.is_empty());
        assert_eq!(player.authored_value, None);
    }
}
