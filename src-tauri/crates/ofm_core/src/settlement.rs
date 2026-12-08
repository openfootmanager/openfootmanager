//! The one writer of a played fixture's result (design §2 of epic #1526).
//!
//! Every route a club fixture is settled by goes through [`settle_fixture`]: the match engine's
//! (a watched, an unwatched or a swept match) and the scoreline's (the dormant tier, a fixture
//! stranded in the past, the catch-up of a season a career joins under way, and a side the
//! kick-off could not field). So the fixture, its result, the table, any bracket and both boards
//! are written by one rule, once.

use crate::board_judgement::BoardSteps;
use domain::league::{FixtureStatus, League, MatchResult};

/// Writes `result` as the result of the fixture at `fixture_index` of `competition`, between
/// `home_team_id` and `away_team_id`: the fixture completed, the table if it counts for one, the
/// group or knockout round it belongs to. Returns how each board its result is judged for moves
/// ([`BoardSteps`]), for the caller to apply.
///
/// A completed fixture is terminal: `None`, and nothing written, for a fixture already settled,
/// and for an index with no fixture. So a second call cannot count a result twice or move a board
/// twice.
#[must_use = "apply the BoardSteps to the game once it is held, or no board answers the result"]
pub(crate) fn settle_fixture(
    competition: &mut League,
    fixture_index: usize,
    (home_team_id, away_team_id): (&str, &str),
    result: MatchResult,
) -> Option<BoardSteps> {
    let fixture = competition.fixtures.get_mut(fixture_index)?;
    if fixture.status == FixtureStatus::Completed {
        return None;
    }
    fixture.status = FixtureStatus::Completed;
    let counts_for_standings = fixture.counts_for_league_standings();
    let (home_goals, away_goals) = (result.home_goals, result.away_goals);
    fixture.result = Some(result);
    if counts_for_standings {
        crate::competition_results::record_result(
            &mut competition.standings,
            home_team_id,
            away_team_id,
            home_goals,
            away_goals,
        );
    }
    crate::group_stage::process_completed_fixture(competition, fixture_index);
    crate::schedule::advance_knockout_competition_round(competition);
    Some(if counts_for_standings {
        BoardSteps::for_result(competition, fixture_index)
    } else {
        BoardSteps::default()
    })
}
