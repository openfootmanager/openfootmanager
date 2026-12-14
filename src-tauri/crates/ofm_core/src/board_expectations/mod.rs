//! What the board expects of a club's season, measured against Club OVR.
//!
//! Each domestic league edition gets one forecast per rated club: the league points its Club OVR
//! says it should win ([`outcomes`] is the per-match model, [`forecast`] sums it over the club's
//! fixtures), issued once when the edition's fixtures exist and closed with the real points when
//! the edition is complete. The forecasts are kept on [`crate::game::Game::board`] and, for now,
//! only kept: nothing reads them, and neither step draws a random number or touches anything
//! outside `game.board`. The per-match model also sets what each league match is judged against
//! (`board_judgement`).

mod ambition;
mod forecast;
mod mandate;
mod outcomes;

pub(crate) use forecast::{
    close_completed_editions, issue_missing_forecasts, reissue_open_forecasts,
    rescore_forecasts_on_changed_settlement,
};
pub(crate) use outcomes::{expected_points as match_expected_points, settlement_of};
