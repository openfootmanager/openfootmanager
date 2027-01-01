//! What the board expects of a club's season, measured against Club OVR.
//!
//! Each domestic league edition gets one forecast per rated club: the league points its Club OVR
//! says it should win ([`outcomes`] is the per-match model, [`forecast`] sums it over the club's
//! fixtures), issued once when the edition's fixtures exist and closed with the real points when
//! the edition is complete. Before the edition's first match, the forecasts set each club's
//! mandate ([`mandate`]): one vector of requests (the forecast, last season's form carried over,
//! and the board's [`ambition`]) gives every club a place and a points total, either of which meets
//! it, so the targets of one league are coherent. A manager who takes over mid-edition gets a
//! contract for the matches left, points only. All of it is kept on
//! [`crate::game::Game::board`], and none of it draws a random number. The per-match model also
//! sets what each league match is judged against (`board_judgement`).

mod ambition;
mod forecast;
mod mandate;
mod outcomes;

pub(crate) use forecast::{
    close_completed_editions, issue_missing_forecasts, reissue_open_forecasts,
    rescore_forecasts_on_changed_settlement,
};
pub(crate) use mandate::{
    RelegationPlaces, club_edition_mandate, division_size, issue_missing_mandates,
    issue_opening_mandates, last_safe_place, mandate_in_force, mandate_met, points_answered_for,
    reissue_contracts, results_answered_for, stint_current_edition, stint_mandate_for_edition,
    stint_mandate_in_play, stint_mandate_shown,
};
pub(crate) use outcomes::expected_points as match_expected_points;
