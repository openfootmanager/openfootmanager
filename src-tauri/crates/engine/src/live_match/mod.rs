mod goalkeeper;
mod helpers;
mod kick_off_eleven;
mod observation;
mod off_the_pitch;
mod penalty;
mod short_side;
mod simulation;
mod snapshot;
mod substitution;
mod zone_resolution;

use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

pub use kick_off_eleven::FieldedPlayer;
pub(crate) use observation::AiObservation;
pub use penalty::REGULATION_SHOOTOUT_KICKS;
pub use short_side::{MIN_PLAYERS_ON_THE_PITCH, awarded_score};
pub use substitution::SubstituteArrival;

use goalkeeper::as_he_was;

use crate::event::MatchEvent;
use crate::report::{MatchReport, TeamStats};
use crate::types::{
    MatchConfig, PlayStyle, PlayerData, PlayerRole, Position, Side, TacticalDial, TeamData, Zone,
};

// ---------------------------------------------------------------------------
// MatchPhase — tracks where we are in the match lifecycle
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchPhase {
    PreKickOff,
    FirstHalf,
    HalfTime,
    SecondHalf,
    FullTime,
    ExtraTimeFirstHalf,
    ExtraTimeHalfTime,
    ExtraTimeSecondHalf,
    ExtraTimeEnd,
    PenaltyShootout,
    Finished,
}

// ---------------------------------------------------------------------------
// MatchCommand — actions injected by user or AI between minutes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum MatchCommand {
    Substitute {
        side: Side,
        player_off_id: String,
        player_on_id: String,
    },
    ChangeFormation {
        side: Side,
        formation: String,
    },
    ChangePlayStyle {
        side: Side,
        play_style: PlayStyle,
    },
    SetFreeKickTaker {
        side: Side,
        player_id: String,
    },
    SetCornerTaker {
        side: Side,
        player_id: String,
    },
    SetPenaltyTaker {
        side: Side,
        player_id: String,
    },
    SetCaptain {
        side: Side,
        player_id: String,
    },
    PreMatchSwap {
        side: Side,
        player_off_id: String,
        player_on_id: String,
    },
    ChangePlayerRole {
        side: Side,
        player_id: String,
        role: PlayerRole,
    },
    /// Turn one of the nine tactical dials, leaving the other eight alone.
    ChangeTacticalDial {
        side: Side,
        dial: TacticalDial,
    },
    /// Put an outfielder on the pitch in goal. Refused while the side has a keeper on.
    PutInGoal {
        side: Side,
        player_id: String,
    },
    /// Set the order a side takes its shootout kicks in: every eligible player, reordered.
    /// Accepted only once the shootout has started and before its first kick.
    SetShootoutOrder {
        side: Side,
        player_ids: Vec<String>,
    },
}

impl MatchCommand {
    /// The side the command is for. Every command names one: a manager's orders go to a team.
    pub fn side(&self) -> Side {
        match self {
            Self::Substitute { side, .. }
            | Self::ChangeFormation { side, .. }
            | Self::ChangePlayStyle { side, .. }
            | Self::SetFreeKickTaker { side, .. }
            | Self::SetCornerTaker { side, .. }
            | Self::SetPenaltyTaker { side, .. }
            | Self::SetCaptain { side, .. }
            | Self::PreMatchSwap { side, .. }
            | Self::ChangePlayerRole { side, .. }
            | Self::ChangeTacticalDial { side, .. }
            | Self::PutInGoal { side, .. }
            | Self::SetShootoutOrder { side, .. } => *side,
        }
    }
}

// ---------------------------------------------------------------------------
// SubstitutionRecord — tracks a substitution that was made
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubstitutionRecord {
    pub minute: u8,
    pub side: Side,
    pub player_off_id: String,
    pub player_on_id: String,
}

// ---------------------------------------------------------------------------
// SetPieceTakers — designated set piece takers for a side
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SetPieceTakers {
    pub free_kick_taker: Option<String>,
    pub corner_taker: Option<String>,
    pub penalty_taker: Option<String>,
    pub captain: Option<String>,
}

// ---------------------------------------------------------------------------
// MinuteResult — what happened during one simulated minute
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinuteResult {
    pub minute: u8,
    pub phase: MatchPhase,
    pub events: Vec<MatchEvent>,
    pub home_score: u8,
    pub away_score: u8,
    pub possession: Side,
    pub ball_zone: Zone,
    pub is_finished: bool,
    /// The players the manager lost this minute and has to answer for, when the match goes on.
    /// Filled by the host, which knows whose side is managed and how bad an injury is: the engine
    /// leaves it empty.
    #[serde(default)]
    pub incidents: Vec<MatchIncident>,
}

/// A player of the manager's own side who has left the pitch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchIncident {
    pub kind: IncidentKind,
    pub player_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IncidentKind {
    SeriousInjury,
    SentOff,
}

// ---------------------------------------------------------------------------
// MatchSnapshot — full read-only view of the match for the UI
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchSnapshot {
    pub phase: MatchPhase,
    pub current_minute: u8,
    pub home_score: u8,
    pub away_score: u8,
    pub possession: Side,
    pub ball_zone: Zone,
    pub home_team: TeamData,
    pub away_team: TeamData,
    pub home_bench: Vec<PlayerData>,
    pub away_bench: Vec<PlayerData>,
    pub home_possession_pct: f64,
    pub away_possession_pct: f64,
    pub events: Vec<MatchEvent>,
    pub home_subs_made: u8,
    pub away_subs_made: u8,
    pub max_subs: u8,
    pub home_set_pieces: SetPieceTakers,
    pub away_set_pieces: SetPieceTakers,
    pub substitutions: Vec<SubstitutionRecord>,
    pub allows_extra_time: bool,
    pub home_yellows: HashMap<String, u8>,
    pub away_yellows: HashMap<String, u8>,
    pub sent_off: HashSet<String>,
    /// Everyone who went off injured, whether or not someone has come on for him since.
    #[serde(default)]
    pub injured_off: HashSet<String>,
    pub penalty_shootout: Option<PenaltyShootoutSnapshot>,
    /// Marks out of ten for everyone who played, filled once the match is over;
    /// empty while it is live so a snapshot stays cheap to build every minute.
    #[serde(default)]
    pub player_ratings: HashMap<String, f32>,
    /// What each side has done so far, counted from the match's events by the one rule the
    /// post-match report uses, so the live stats tab, the half-time summary and the report agree.
    #[serde(default)]
    pub home_stats: TeamStats,
    #[serde(default)]
    pub away_stats: TeamStats,
    /// For each starter, by player id, the roles the slot he stands in admits: the engine's own
    /// check of a role change, so a screen offers a starter only what a change will not refuse
    /// (a left-back is not offered the stopper's role of the defender line he plays in).
    #[serde(default)]
    pub home_admitted_roles: HashMap<String, Vec<PlayerRole>>,
    #[serde(default)]
    pub away_admitted_roles: HashMap<String, Vec<PlayerRole>>,
    /// For each starter, by player id, the name of the position he plays: his slot's, moved where
    /// his manager moved it. Filled by the host, which knows slots: the engine knows only lines and
    /// leaves it empty.
    #[serde(default)]
    pub home_slot_positions: HashMap<String, String>,
    #[serde(default)]
    pub away_slot_positions: HashMap<String, String>,
    /// Whether each side has to put somebody in goal before the match can go on: the engine's own
    /// reason to refuse the next minute, so a screen does not work it out.
    #[serde(default)]
    pub home_needs_keeper: bool,
    #[serde(default)]
    pub away_needs_keeper: bool,
    /// The players on each bench who may still come on: none when the side can make no more
    /// substitutions.
    #[serde(default)]
    pub home_can_come_on: Vec<String>,
    #[serde(default)]
    pub away_can_come_on: Vec<String>,
    /// The side with a penalty still to take, because the other side's goalkeeper was sent off for
    /// it: whoever goes in goal for that side faces it in the next minute.
    #[serde(default)]
    pub penalty_to_take: Option<Side>,
}

// ---------------------------------------------------------------------------
// PenaltyShootoutSnapshot — public snapshot of shootout progress for the UI
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PenaltyShootoutSnapshot {
    pub home_taken: u8,
    pub away_taken: u8,
    pub home_scored: u8,
    pub away_scored: u8,
    pub sudden_death: bool,
    /// A side's planned order, for the manager of that side only. The engine's own snapshot
    /// never fills these: the live session fills in its user's side, so the opponent's order
    /// stays hidden until each kick is taken.
    #[serde(default)]
    pub home_order: Option<ShootoutOrderSnapshot>,
    #[serde(default)]
    pub away_order: Option<ShootoutOrderSnapshot>,
}

/// One side's shootout order: everyone eligible to kick, in the order they will kick, and how
/// many of them kick. The players after the first `kickers` sit out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShootoutOrderSnapshot {
    pub player_ids: Vec<String>,
    pub kickers: u8,
}

// ---------------------------------------------------------------------------
// PenaltyShootoutState — tracks penalty shootout progress
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
struct PenaltyShootoutState {
    round: u8,
    home_taken: u8,
    away_taken: u8,
    home_scored: u8,
    away_scored: u8,
    sudden_death: bool,
    /// Each side's order: the ids of everyone on the pitch at the final whistle, in the order
    /// they kick. A manager may reorder it before the first kick.
    home_order: Vec<String>,
    away_order: Vec<String>,
    /// How many of each order kick: the length of the shorter one. Kick `n` of a side is taken
    /// by entry `n % kickers`, so everyone kicks once before anyone kicks twice, and the
    /// entries after `kickers` sit out.
    kickers: usize,
}

// ---------------------------------------------------------------------------
// LiveMatchState — the core step-by-step simulation engine
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct LiveMatchState {
    // Teams (owned — subs mutate the player list)
    home: TeamData,
    away: TeamData,
    config: MatchConfig,
    home_formation_slots: HashMap<String, Vec<(String, Position, bool)>>,
    away_formation_slots: HashMap<String, Vec<(String, Position, bool)>>,

    // Match progress
    phase: MatchPhase,
    current_minute: u8,

    // Score
    home_score: u8,
    away_score: u8,

    // Field state
    ball_zone: Zone,
    possession: Side,

    // Events log
    events: Vec<MatchEvent>,
    /// Events a command created between minutes. The live feed is built from each minute's
    /// results, so they are handed to the next minute's results, once, as well as logged.
    unreported_events: Vec<MatchEvent>,

    // Possession tracking
    home_possession_ticks: u32,
    away_possession_ticks: u32,

    // Discipline
    yellows: HashMap<String, u8>,
    /// Everyone who has left the pitch other than by a substitution, which takes him out of his
    /// side's players.
    off_the_pitch: HashSet<String>,
    /// Those of `off_the_pitch` who were injured, and the minute each went off.
    injured_off: HashMap<String, u8>,

    /// The minutes each player has stood in goal, for the clean sheet.
    minutes_in_goal: HashMap<String, u8>,
    /// The line a player is rated in, where the one he is listed in is not it: an outfielder in
    /// goal, the keeper he changed places with, and a player off injured whom a change of shape
    /// listed in another line after he had gone.
    rated_as: HashMap<String, Position>,
    /// The goalkeepers who came on, or were swapped in before kick-off, in an outfield line. They are rated in that line while they play
    /// there, and are goalkeepers still, not stand-ins, if they go in goal later.
    goalkeepers_in_the_outfield: HashSet<String>,
    /// For a side with an outfielder in goal, who is listed in the place he left: the keeper he
    /// changed places with.
    place_of_the_stand_in: HashMap<Side, String>,

    // Substitutions
    home_subs_made: u8,
    away_subs_made: u8,
    max_subs: u8,
    substitutions: Vec<SubstitutionRecord>,

    // Bench players (available for substitution)
    home_bench: Vec<PlayerData>,
    away_bench: Vec<PlayerData>,
    home_slot_roles: Option<Vec<Vec<crate::types::PlayerRole>>>,
    away_slot_roles: Option<Vec<Vec<crate::types::PlayerRole>>>,

    // Set piece takers
    home_set_pieces: SetPieceTakers,
    away_set_pieces: SetPieceTakers,

    // Extra time / knockout
    allows_extra_time: bool,

    // Stoppage time (pre-computed when each half starts)
    first_half_stoppage: u8,
    second_half_stoppage: u8,
    et_first_half_stoppage: u8,
    et_second_half_stoppage: u8,
    /// The minute the period being played kicked off. The clock runs on through
    /// stoppage, so a period's end is measured from here rather than from a
    /// fixed minute: see `check_phase_end`.
    period_started_at: u8,

    // Per-minute stamina depletion tracking (player_id → current effective condition)
    player_conditions: HashMap<String, f64>,

    /// The side with a penalty still to take, because the other side's goalkeeper was sent off for
    /// it. The next minute is that kick, against whoever has gone in goal by then.
    penalty_to_take: Option<Side>,

    // Penalty shootout state
    penalty_state: PenaltyShootoutState,

    // Rolling window of the last 10 ball_zone values (oldest first)
    recent_zones: VecDeque<Zone>,
}

impl LiveMatchState {
    /// Create a new live match. `starting_xi` are already in `home.players` / `away.players`.
    /// Bench players are separate and available for substitution.
    pub fn new(
        home: TeamData,
        away: TeamData,
        config: MatchConfig,
        home_bench: Vec<PlayerData>,
        away_bench: Vec<PlayerData>,
        allows_extra_time: bool,
    ) -> Self {
        // Initialize player conditions from their condition attribute
        let mut player_conditions = HashMap::new();
        for p in home.players.iter().chain(away.players.iter()) {
            player_conditions.insert(p.id.clone(), p.condition as f64);
        }

        Self {
            home,
            away,
            config,
            home_formation_slots: HashMap::new(),
            away_formation_slots: HashMap::new(),
            phase: MatchPhase::PreKickOff,
            current_minute: 0,
            home_score: 0,
            away_score: 0,
            ball_zone: Zone::Midfield,
            possession: Side::Home,
            events: Vec::with_capacity(300),
            unreported_events: Vec::new(),
            home_possession_ticks: 0,
            away_possession_ticks: 0,
            yellows: HashMap::new(),
            off_the_pitch: HashSet::new(),
            injured_off: HashMap::new(),
            minutes_in_goal: HashMap::new(),
            rated_as: HashMap::new(),
            goalkeepers_in_the_outfield: HashSet::new(),
            place_of_the_stand_in: HashMap::new(),
            home_subs_made: 0,
            away_subs_made: 0,
            max_subs: 5,
            substitutions: Vec::new(),
            home_bench,
            away_bench,
            home_slot_roles: None,
            away_slot_roles: None,
            home_set_pieces: SetPieceTakers::default(),
            away_set_pieces: SetPieceTakers::default(),
            allows_extra_time,
            first_half_stoppage: 0,
            second_half_stoppage: 0,
            et_first_half_stoppage: 0,
            et_second_half_stoppage: 0,
            period_started_at: 0,
            player_conditions,
            penalty_to_take: None,
            penalty_state: PenaltyShootoutState::default(),
            recent_zones: VecDeque::with_capacity(10),
        }
    }

    /// Step one minute forward. Returns the events that occurred, or the key of why the minute
    /// cannot be played, with the match as it was: nothing goes on, from a minute of play to the end
    /// of an interval, while a side has nobody in goal. A side too short to play on ends the match
    /// instead.
    pub fn step_minute<R: Rng>(&mut self, rng: &mut R) -> Result<MinuteResult, String> {
        let mut result = match self.abandon_for_a_short_side() {
            Some(abandoned) => abandoned,
            None if self.needs_a_keeper(Side::Home) || self.needs_a_keeper(Side::Away) => {
                return Err("be.error.liveMatch.noKeeper".into());
            }
            None => self.play_phase(rng),
        };
        if !self.unreported_events.is_empty() {
            let mut events = std::mem::take(&mut self.unreported_events);
            events.append(&mut result.events);
            result.events = events;
        }
        Ok(result)
    }

    fn play_phase<R: Rng>(&mut self, rng: &mut R) -> MinuteResult {
        match self.phase {
            MatchPhase::PreKickOff => self.start_match(rng),
            MatchPhase::FirstHalf => self.play_minute(rng),
            MatchPhase::HalfTime => self.start_second_half(rng),
            MatchPhase::SecondHalf => self.play_minute(rng),
            MatchPhase::FullTime => self.handle_full_time(rng),
            MatchPhase::ExtraTimeFirstHalf => self.play_minute(rng),
            MatchPhase::ExtraTimeHalfTime => self.start_et_second_half(rng),
            MatchPhase::ExtraTimeSecondHalf => self.play_minute(rng),
            MatchPhase::ExtraTimeEnd => self.handle_et_end(rng),
            MatchPhase::PenaltyShootout => self.play_penalty_round(rng),
            MatchPhase::Finished => self.make_result(true),
        }
    }

    /// Apply a command (substitution, tactic change, set piece assignment).
    pub fn apply_command(&mut self, cmd: MatchCommand) -> Result<(), String> {
        self.refuse_once_over()?;
        match cmd {
            MatchCommand::Substitute {
                side,
                player_off_id,
                player_on_id,
            } => self
                .do_substitution(side, &player_off_id, &player_on_id)
                .map(|_| ()),
            MatchCommand::ChangeFormation { side, formation } => {
                self.apply_formation(side, &formation);
                Ok(())
            }
            MatchCommand::ChangePlayStyle { side, play_style } => {
                self.team_mut(side).play_style = play_style;
                Ok(())
            }
            MatchCommand::SetFreeKickTaker { side, player_id } => {
                self.set_pieces_mut(side).free_kick_taker = Some(player_id);
                Ok(())
            }
            MatchCommand::SetCornerTaker { side, player_id } => {
                self.set_pieces_mut(side).corner_taker = Some(player_id);
                Ok(())
            }
            MatchCommand::SetPenaltyTaker { side, player_id } => {
                self.set_pieces_mut(side).penalty_taker = Some(player_id);
                Ok(())
            }
            MatchCommand::SetCaptain { side, player_id } => {
                self.set_pieces_mut(side).captain = Some(player_id);
                Ok(())
            }
            MatchCommand::PreMatchSwap {
                side,
                player_off_id,
                player_on_id,
            } => {
                if self.phase != MatchPhase::PreKickOff {
                    return Err("be.error.liveMatch.preMatchSwapTooLate".into());
                }
                self.do_pre_match_swap(side, &player_off_id, &player_on_id)
            }
            MatchCommand::ChangeTacticalDial { side, dial } => {
                dial.set_on(&mut self.team_mut(side).tactics);
                Ok(())
            }
            MatchCommand::PutInGoal { side, player_id } => self.put_in_goal(side, &player_id),
            MatchCommand::SetShootoutOrder { side, player_ids } => {
                self.set_shootout_order(side, player_ids)
            }
            MatchCommand::ChangePlayerRole {
                side,
                player_id,
                role,
            } => {
                let players = &self.team_ref(side).players;
                let index = players
                    .iter()
                    .position(|p| p.id == player_id)
                    .ok_or("be.error.liveMatch.playerNotOnPitch")?;
                if !self.slot_admits_role(side, index, players[index].position, role) {
                    return Err("be.error.roleNotValidForPosition".into());
                }
                self.team_mut(side).players[index].role = role;
                Ok(())
            }
        }
    }

    /// Convert the finished match into a MatchReport.
    pub fn into_report(mut self) -> MatchReport {
        let events = std::mem::take(&mut self.events);
        self.report_from(events)
    }

    /// The report for the match as it stands, rated; `events` is passed in so
    /// `into_report` can move them instead of cloning.
    pub(crate) fn report_from(&self, events: Vec<MatchEvent>) -> MatchReport {
        let tracked_player_ids = self
            .home
            .players
            .iter()
            .chain(self.away.players.iter())
            .map(|player| player.id.clone())
            .collect();

        let mut report = MatchReport::from_events_with_players(
            events,
            self.home_possession_ticks,
            self.away_possession_ticks,
            self.current_minute,
            tracked_player_ids,
            &self.injured_off,
        );
        if self.penalty_state.home_taken > 0 || self.penalty_state.away_taken > 0 {
            report.home_penalties = Some(self.penalty_state.home_scored);
            report.away_penalties = Some(self.penalty_state.away_scored);
        }
        let moved = self.players_rated_in_another_line();
        let home_squad: Vec<&PlayerData> = self
            .squad(Side::Home)
            .map(|player| as_he_was(&moved, player))
            .collect();
        let away_squad: Vec<&PlayerData> = self
            .squad(Side::Away)
            .map(|player| as_he_was(&moved, player))
            .collect();
        for (id, stats) in report.player_stats.iter_mut() {
            stats.minutes_in_goal = Some(self.minutes_in_goal.get(id).copied().unwrap_or(0));
        }
        report.assign_ratings(&home_squad, &away_squad);
        report
    }

    /// Is the match finished?
    pub fn is_finished(&self) -> bool {
        self.phase == MatchPhase::Finished
    }

    /// Current phase
    pub fn phase(&self) -> MatchPhase {
        self.phase
    }

    /// Current minute
    pub fn minute(&self) -> u8 {
        self.current_minute
    }

    /// The side on the pitch, in slot order: entry i of its players plays its formation's slot i.
    pub fn team(&self, side: Side) -> &TeamData {
        self.team_ref(side)
    }

    /// A side's whole squad: the eleven and its bench together. A player substituted off sits on his
    /// own bench, so this is everyone who is or was on the pitch for the side, and the others who
    /// could have played; a question of which side a player belongs to is asked of this, never of
    /// the eleven alone.
    fn squad(&self, side: Side) -> impl Iterator<Item = &PlayerData> {
        match side {
            Side::Home => self.home.players.iter().chain(&self.home_bench),
            Side::Away => self.away.players.iter().chain(&self.away_bench),
        }
    }

    /// Get the bench for a side
    pub fn bench(&self, side: Side) -> &[PlayerData] {
        match side {
            Side::Home => &self.home_bench,
            Side::Away => &self.away_bench,
        }
    }

    /// Simulate a red card for a player (he leaves the pitch).
    /// Primarily used for testing substitution guards.
    #[doc(hidden)]
    pub fn test_send_off(&mut self, player_id: &str) {
        self.off_the_pitch.insert(player_id.to_string());
    }

    /// Put the match in `phase` without playing to it. For tests of what a caller does at a phase
    /// that a seed rarely reaches (the extra-time interval needs a drawn knockout tie).
    #[doc(hidden)]
    pub fn test_set_phase(&mut self, phase: MatchPhase) {
        self.phase = phase;
    }

    /// Put a scoreline on the board without playing the match that produced it.
    ///
    /// For tests about what a manager does when he is two down with twenty
    /// minutes left. Reaching that position by simulation would make the test
    /// about the seed rather than about the decision.
    #[doc(hidden)]
    pub fn test_set_score(&mut self, home: u8, away: u8) {
        self.home_score = home;
        self.away_score = away;
    }
}
