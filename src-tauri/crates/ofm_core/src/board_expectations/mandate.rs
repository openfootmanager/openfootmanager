//! The board's season mandate for each club of a league edition: a finishing place and a points
//! total, either of which meets it (#1510).
//!
//! Every club of the edition is judged from one vector of requests, the league points the board
//! asks of each, so the targets are coherent with each other: a league never tells several clubs
//! that each must win it.

use crate::seed::normal_cdf;

/// How widely a club's league points spread around its forecast over a 38-game season, fitted on
/// the season harness's seeds 21 to 32 (see `forecast.rs`). A shorter season spreads less, by the
/// square root of its length.
const SEASON_POINTS_SPREAD: f64 = 12.05;
const FULL_SEASON_GAMES: f64 = 38.0;
/// How far under its request a club's points floor sits, in season spreads: the board accepts a
/// season that falls a little short of its hopes. A starting value, tuned by the final calibration.
const FLOOR_TOLERANCE_SPREADS: f64 = 0.35;
/// A club is asked for the title only if it is expected to finish better than this, with and
/// without the board's ambition: a clear favourite, not merely the strongest of several.
const TITLE_FAVOURITE_FINISH: f64 = 1.5;

/// The spread of one club's season points around its request, over `games` league matches.
fn season_spread(games: u32) -> f64 {
    SEASON_POINTS_SPREAD * (f64::from(games) / FULL_SEASON_GAMES).sqrt()
}

/// Each club's expected finishing place: one, plus the chance of each other club finishing above
/// it when both seasons' points spread independently around their requests. The places of all
/// clubs add up to those of the table.
fn expected_finishes(requests: &[f64], games: u32) -> Vec<f64> {
    let pair_spread = season_spread(games) * std::f64::consts::SQRT_2;
    requests
        .iter()
        .enumerate()
        .map(|(club, own)| {
            1.0 + requests
                .iter()
                .enumerate()
                .filter(|(rival, _)| *rival != club)
                .map(|(_, theirs)| normal_cdf((theirs - own) / pair_spread))
                .sum::<f64>()
        })
        .collect()
}

/// The finishing place the board asks of each club, in the order of `requests`, or `None` for an
/// edition with no league matches.
///
/// `requests` are the points the board asks of each club; `before_ambition` the same clubs'
/// requests without the board's ambition. The title goes to at most one club: the one expected to
/// finish highest, and only if it is a clear favourite on both. Every other club is asked for the
/// place after its expected one, and never for the title.
pub(super) fn position_targets(
    requests: &[f64],
    before_ambition: &[f64],
    games: u32,
) -> Option<Vec<u32>> {
    if games == 0 || requests.is_empty() {
        return None;
    }
    let clubs = requests.len() as u32;
    if clubs == 1 {
        return Some(vec![1]);
    }
    let finishes = expected_finishes(requests, games);
    let finishes_before_ambition = expected_finishes(before_ambition, games);
    let favourite = finishes
        .iter()
        .enumerate()
        .min_by(|(_, left), (_, right)| left.total_cmp(right))
        .map(|(club, _)| club);
    Some(
        finishes
            .iter()
            .enumerate()
            .map(|(club, finish)| {
                let clear_favourite = Some(club) == favourite
                    && *finish < TITLE_FAVOURITE_FINISH
                    && finishes_before_ambition
                        .get(club)
                        .is_some_and(|before| *before < TITLE_FAVOURITE_FINISH);
                if clear_favourite {
                    1
                } else {
                    (finish.round() as u32 + 1).clamp(2, clubs)
                }
            })
            .collect(),
    )
}

/// The league points that meet the mandate whatever the table says: the request, less the board's
/// tolerance, kept within what `games` matches can give.
pub(super) fn points_floor(request: f64, games: u32) -> u32 {
    let most = f64::from(games * 3);
    (request - FLOOR_TOLERANCE_SPREADS * season_spread(games))
        .floor()
        .clamp(0.0, most) as u32
}

/// A season meets the mandate by its finish or by its points: a crowded table does not fail a club
/// that collected what was asked of it.
pub(super) fn mandate_met(
    finish: u32,
    points: u32,
    position_target: u32,
    points_floor: u32,
) -> bool {
    finish <= position_target || points >= points_floor
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEASON: u32 = 38;

    /// Twenty requests three points apart, from 85 down to 28, strongest first: a league with no
    /// favourite.
    fn an_even_league() -> Vec<f64> {
        (0..20).map(|rank| 85.0 - 3.0 * f64::from(rank)).collect()
    }

    /// Given twenty clubs with any spread of requests
    /// When their expected finishes are worked out
    /// Then they add up to the places of the table, 1 + 2 + … + 20
    #[test]
    fn the_expected_finishes_share_out_the_places_of_the_table() {
        for requests in [an_even_league(), vec![55.0; 20]] {
            let total: f64 = expected_finishes(&requests, SEASON).iter().sum();

            assert!((total - 210.0).abs() < 1e-9, "{total}");
        }
    }

    /// Given a league where one club's request is far above the rest
    /// When the board sets its targets
    /// Then that club, and only that club, is asked for the title
    #[test]
    fn a_clear_favourite_is_the_only_club_asked_for_the_title() {
        let mut requests = an_even_league();
        requests[0] = 105.0;

        let targets = position_targets(&requests, &requests, SEASON).unwrap();

        assert_eq!(targets[0], 1);
        assert_eq!(targets.iter().filter(|target| **target == 1).count(), 1);
    }

    /// Given a league topped by four clubs the board rates the same (#1510: four clubs of 800
    /// reputation or more were each told to win it)
    /// When the board sets its targets
    /// Then none of them is asked for the title, and each is asked for a place in the top half
    #[test]
    fn four_level_leaders_are_none_of_them_asked_for_the_title() {
        let mut requests = an_even_league();
        requests[..4].fill(85.0);

        let targets = position_targets(&requests, &requests, SEASON).unwrap();

        assert!(targets.iter().all(|target| *target != 1), "{targets:?}");
        assert!(
            targets[..4].iter().all(|target| (2..=10).contains(target)),
            "{targets:?}"
        );
    }

    /// Given a club that is the clear favourite only once the board's ambition is added
    /// When the board sets its targets
    /// Then it is not asked for the title: ambition alone never makes a title demand
    #[test]
    fn ambition_alone_never_makes_a_title_demand() {
        let before_ambition = an_even_league();
        let mut requests = before_ambition.clone();
        requests[0] = 105.0;

        let targets = position_targets(&requests, &before_ambition, SEASON).unwrap();

        assert_eq!(targets[0], 2);
    }

    /// Given the ninth strongest of twenty evenly spread clubs (#1510: a 650-799 club ranked ninth
    /// was asked for the top quarter)
    /// When the board sets its targets
    /// Then it is asked for a top-half or mid-table finish, and the weakest club only to stay off
    /// the bottom
    #[test]
    fn the_ninth_of_twenty_is_asked_for_the_top_half() {
        let targets = position_targets(&an_even_league(), &an_even_league(), SEASON).unwrap();

        assert_eq!(targets[8], 10);
        assert_eq!(targets[19], 19);
    }

    /// Given a league of one club, and a league with no matches
    /// When the board sets its targets
    /// Then the lone club is asked to top it, and the empty edition gets no targets
    #[test]
    fn a_lone_club_tops_its_table_and_an_edition_without_matches_has_no_targets() {
        assert_eq!(position_targets(&[60.0], &[60.0], SEASON), Some(vec![1]));
        assert_eq!(
            position_targets(&an_even_league(), &an_even_league(), 0),
            None
        );
    }

    /// Given a request of 70 points over a 38-game season, and requests beyond either end
    /// When the points floor is set
    /// Then it sits 0.35 season spreads under the request, rounded down, within 0 and 3 a game
    #[test]
    fn the_points_floor_sits_under_the_request_within_what_the_season_allows() {
        assert_eq!(points_floor(70.0, SEASON), 65);
        assert_eq!(points_floor(2.0, SEASON), 0);
        assert_eq!(points_floor(200.0, SEASON), 114);
    }

    /// Given a club asked for the top 6 or 62 points
    /// When it finishes 6th on 50 points, 9th on 62, or 7th on 61
    /// Then the first two meet the mandate, and only the season short on both misses it
    #[test]
    fn the_mandate_is_met_by_the_finish_or_by_the_points() {
        assert!(mandate_met(6, 50, 6, 62));
        assert!(mandate_met(9, 62, 6, 62));
        assert!(!mandate_met(7, 61, 6, 62));
    }
}
