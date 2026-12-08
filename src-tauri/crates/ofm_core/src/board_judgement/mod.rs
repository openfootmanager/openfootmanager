//! How a board judges its manager as the season goes (#1509): each league match against what the
//! side was expected to take at kick-off, and a drift back toward the middle at each rollover.
//! One rule for the user and every AI manager (#676).
//!
//! The season review against the edition mandate is slice 9c of epic #1526.

mod drift;
mod matches;

pub(crate) use drift::drift_toward_neutral;
pub(crate) use matches::{expected_for_fixture, judge_competition_result, judge_league_result};
