//! The board's season letter to the user (#1512): the wording follows the board's own review of
//! the season against its mandate, not the place alone.

use crate::game::Game;
use domain::board::{MandateKind, ReviewVerdict};

/// The board's verdict on the user's `season` at `team_id`, from its review of the last league
/// edition of that season the user's stint answered for, and which matches that review covered:
/// the whole edition, or those left when the user took over (#1512). `None` when the board
/// reviewed none, as in a season from before the reviews.
pub(super) fn users_season_verdict(
    game: &Game,
    team_id: &str,
    season: u32,
) -> Option<(ReviewVerdict, MandateKind)> {
    let stint_id = crate::board_state::open_stint_id(&game.board, &game.manager.id, team_id)?;
    let stint = game
        .board
        .stints
        .iter()
        .find(|stint| stint.id == stint_id)?;
    let review = stint
        .reviews
        .iter()
        .filter(|review| review.season == season)
        .max_by(|a, b| a.reviewed_on.cmp(&b.reviewed_on))?;
    let took_over = game.board.mandates.iter().any(|mandate| {
        mandate.kind == MandateKind::Remaining
            && mandate.stint_id == Some(stint.id)
            && mandate.competition_id == review.competition_id
            && mandate.season == review.season
    });
    let kind = if took_over {
        MandateKind::Remaining
    } else {
        MandateKind::FullEdition
    };
    Some((review.verdict, kind))
}

/// The body of the board's season letter. A title is a title. Otherwise the letter follows the
/// board's verdict against its mandate, so a club that met a survival mandate in the lower half is
/// not told it fell below expectations; a season the board reviewed no mandate for keeps the
/// wording by place.
pub(super) fn season_review_body(
    verdict: Option<(ReviewVerdict, MandateKind)>,
    position: u32,
    total_teams: u32,
) -> &'static str {
    if position == 1 {
        return "be.msg.seasonReview.body.champion";
    }
    match verdict {
        Some((ReviewVerdict::Met, MandateKind::FullEdition)) => "be.msg.seasonReview.body.met",
        Some((ReviewVerdict::Met, MandateKind::Remaining)) => {
            "be.msg.seasonReview.body.metSinceTakeover"
        }
        Some((ReviewVerdict::NearMiss, _)) => "be.msg.seasonReview.body.nearMiss",
        Some((ReviewVerdict::Missed, MandateKind::FullEdition)) => {
            "be.msg.seasonReview.body.missed"
        }
        Some((ReviewVerdict::Missed, MandateKind::Remaining)) => {
            "be.msg.seasonReview.body.missedSinceTakeover"
        }
        None if position <= 4 => "be.msg.seasonReview.body.topFour",
        None if position <= total_teams / 2 => "be.msg.seasonReview.body.midTable",
        None => "be.msg.seasonReview.body.lowerHalf",
    }
}
