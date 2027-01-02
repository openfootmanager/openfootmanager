pub mod ai;
pub mod engine;
pub mod event;
pub mod live_match;
pub mod rating;
pub mod report;
pub(crate) mod shared;
#[cfg(test)]
pub(crate) mod test_support;
pub mod types;

// Re-export key types for convenience
pub use engine::simulate_with_rng;
pub use event::{EventType, MatchEvent};
pub use live_match::{
    FieldedPlayer, IncidentKind, LiveMatchState, MIN_PLAYERS_ON_THE_PITCH, MatchCommand,
    MatchIncident, MatchPhase, MatchSnapshot, MinuteResult, PenaltyShootoutSnapshot,
    REGULATION_SHOOTOUT_KICKS, SetPieceTakers, ShootoutOrderSnapshot, SubstituteArrival,
    SubstitutionRecord, awarded_score,
};
pub use report::{GoalDetail, GoalSource, MatchReport, PlayerMatchStats, TeamStats};
pub use shared::role_has_match_effect;
pub use types::{
    BreakSpeed, CounterPressDuration, DefensiveLine, DefensiveShape, MarkingStyle, MatchConfig,
    PlayStyle, PlayerData, PlayerRole, Position, PressingIntensity, Side, TacticalDial,
    TacticsBuildUpStyle, TacticsConfig, TacticsPitchWidth, TeamData, Tempo, Zone,
};
