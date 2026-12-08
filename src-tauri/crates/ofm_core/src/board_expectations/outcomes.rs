//! The per-match model: how many league points a Club OVR gap is worth.
//!
//! ```text
//! z = SLOPE * (home_ovr - away_ovr) + HOME_EDGE
//! P(home) = e^z / (e^z + e^-z + DRAW_WEIGHT)
//! P(away) = e^-z / (e^z + e^-z + DRAW_WEIGHT)
//! P(draw) = DRAW_WEIGHT / (e^z + e^-z + DRAW_WEIGHT)
//! ```
//!
//! A pure function of two ratings: no game, no random numbers.

/// The version stamped on every forecast the constants below produced, so a forecast can say
/// which model it came from once the constants are refitted.
pub(super) const MODEL_VERSION: u32 = 1;

/// The model's three constants, kept together so they are refitted together.
///
/// These are starting values. PR 4 of epic #1526 refits them on the season harness's seeds
/// 21 to 32 and bumps [`MODEL_VERSION`].
struct Model {
    /// How strongly a Club OVR point moves the odds, per point of difference.
    slope_per_ovr_point: f64,
    /// The home side's edge, on the same log-odds scale as the rating gap.
    home_edge: f64,
    /// How much of the odds a draw takes when the sides are level (the draw's weight beside
    /// `e^z` and `e^-z`).
    draw_weight: f64,
}

const MODEL: Model = Model {
    slope_per_ovr_point: 0.064,
    home_edge: 0.10,
    draw_weight: 0.57,
};

/// The odds of each result of one match.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct MatchOdds {
    pub(super) home_win: f64,
    pub(super) draw: f64,
    pub(super) away_win: f64,
}

pub(super) fn match_odds(home_ovr: f64, away_ovr: f64) -> MatchOdds {
    let z = MODEL.slope_per_ovr_point * (home_ovr - away_ovr) + MODEL.home_edge;
    let (home_weight, away_weight) = (z.exp(), (-z).exp());
    let total = home_weight + away_weight + MODEL.draw_weight;
    MatchOdds {
        home_win: home_weight / total,
        draw: MODEL.draw_weight / total,
        away_win: away_weight / total,
    }
}

/// The league points the home and the away side are each expected to take from one match.
pub(super) fn expected_points(home_ovr: f64, away_ovr: f64) -> (f64, f64) {
    let odds = match_odds(home_ovr, away_ovr);
    (
        3.0 * odds.home_win + odds.draw,
        3.0 * odds.away_win + odds.draw,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given any two ratings, level or far apart
    /// When the odds of a match between them are worked out
    /// Then the three results' odds add up to one
    #[test]
    fn the_odds_of_the_three_results_sum_to_one() {
        for (home, away) in [(70.0, 70.0), (85.0, 40.0), (40.0, 85.0), (0.0, 100.0)] {
            let odds = match_odds(home, away);
            assert!((odds.home_win + odds.draw + odds.away_win - 1.0).abs() < 1e-12);
        }
    }

    /// Given two clubs of the same rating
    /// When one match between them is worked out
    /// Then the home side is expected to take more points than the away side
    #[test]
    fn level_clubs_favour_the_home_side() {
        let (home, away) = expected_points(70.0, 70.0);

        assert!(home > away, "{home} against {away}");
    }

    /// Given a club ten rating points stronger than another
    /// When it plays at home and away against it
    /// Then it is expected to take more points than the weaker club does in both matches
    #[test]
    fn a_stronger_side_is_expected_to_take_more_points_home_and_away() {
        let (strong_at_home, weak_away) = expected_points(80.0, 70.0);
        let (weak_at_home, strong_away) = expected_points(70.0, 80.0);

        assert!(strong_at_home > weak_away);
        assert!(strong_away > weak_at_home);
    }

    /// Given an absurd rating gap in either direction
    /// When the expected points are worked out
    /// Then neither side is expected fewer than 0 or more than 3 points
    #[test]
    fn expected_points_stay_between_zero_and_three() {
        for (home, away) in [(100.0, 0.0), (0.0, 100.0), (50.0, 50.0)] {
            let (home_points, away_points) = expected_points(home, away);
            assert!((0.0..=3.0).contains(&home_points), "{home_points}");
            assert!((0.0..=3.0).contains(&away_points), "{away_points}");
        }
    }
}
