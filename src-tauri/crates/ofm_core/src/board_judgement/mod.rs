//! How a board judges its manager as the season goes (#1509): each league match against what the
//! side was expected to take at kick-off, and a drift back toward the middle at each rollover.
//! One rule for the user and every AI manager (#676).
//!
//! At the end of each league edition, the season review measures it against the board's mandate
//! (#1514, slice 9c of epic #1526).

mod course;
mod drift;
mod matches;
mod review;

pub(crate) use course::{course_reading, stint_on_course};
pub(crate) use drift::drift_toward_neutral;
pub(crate) use matches::{
    BoardSteps, expected_for_fixture, expected_home_lead, kick_off_expectations,
};
pub(crate) use review::review_completed_editions;
