use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
pub enum SeasonPhase {
    #[default]
    Preseason,
    InSeason,
    PostSeason,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
pub enum TransferWindowStatus {
    #[default]
    Closed,
    Open,
    DeadlineDay,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[serde(default)]
pub struct TransferWindowContext {
    pub status: TransferWindowStatus,
    pub opens_on: Option<String>,
    pub closes_on: Option<String>,
    pub days_until_opens: Option<i64>,
    pub days_remaining: Option<i64>,
    /// The day a deal agreed today is registered: today while the window is open, the day it opens
    /// while it is shut. None when no day is known, and then no deal can be agreed.
    pub deals_register_on: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
#[serde(default)]
pub struct SeasonContext {
    pub phase: SeasonPhase,
    pub season_start: Option<String>,
    pub season_end: Option<String>,
    /// The end date of a loan that runs to the end of the season: the day after the last league
    /// match, because a loan's return is handled before that day's matches.
    #[serde(default)]
    pub season_loan_end: Option<String>,
    /// Whether the season that loan runs to the end of is over in December or the first days of
    /// January. A loan to 1 January is then a loan to the end of the season, give or take.
    pub season_ends_in_december: bool,
    pub days_until_season_start: Option<i64>,
    pub transfer_window: TransferWindowContext,
    /// Whether the rollover to next season is available *now*.
    ///
    /// This is the same answer `advance_to_next_season` enforces before it will
    /// do anything, so the screen that offers the rollover and the command that
    /// performs it can never disagree. `phase` is not a substitute: it is
    /// derived from the user's primary league alone, while this accounts for
    /// every division the rollover waits on.
    pub season_complete: bool,
}
