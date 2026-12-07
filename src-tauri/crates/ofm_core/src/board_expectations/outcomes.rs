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

/// How a match is settled, which decides how much a rating gap is worth in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Settlement {
    /// Played by the match engine: a competition in the career's active scope.
    MatchEngine,
    /// Settled by scoreline alone: a dormant competition, outside the active scope.
    Scoreline,
}

impl Settlement {
    /// How the matches of `league` are settled in this career.
    pub(super) fn of(game: &crate::game::Game, league: &domain::league::League) -> Self {
        if game.competition_in_active_scope(league) {
            Self::MatchEngine
        } else {
            Self::Scoreline
        }
    }

    fn model(self) -> &'static Model {
        match self {
            Self::MatchEngine => &MATCH_ENGINE,
            Self::Scoreline => &SCORELINE,
        }
    }
}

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

const MATCH_ENGINE: Model = Model {
    slope_per_ovr_point: 0.064,
    home_edge: 0.10,
    draw_weight: 0.57,
};

const SCORELINE: Model = Model {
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

pub(super) fn match_odds(home_ovr: f64, away_ovr: f64, settlement: Settlement) -> MatchOdds {
    let model = settlement.model();
    let z = model.slope_per_ovr_point * (home_ovr - away_ovr) + model.home_edge;
    let (home_weight, away_weight) = (z.exp(), (-z).exp());
    let total = home_weight + away_weight + model.draw_weight;
    MatchOdds {
        home_win: home_weight / total,
        draw: model.draw_weight / total,
        away_win: away_weight / total,
    }
}

/// The league points the home and the away side are each expected to take from one match.
pub(super) fn expected_points(home_ovr: f64, away_ovr: f64, settlement: Settlement) -> (f64, f64) {
    let odds = match_odds(home_ovr, away_ovr, settlement);
    (
        3.0 * odds.home_win + odds.draw,
        3.0 * odds.away_win + odds.draw,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTLEMENTS: [Settlement; 2] = [Settlement::MatchEngine, Settlement::Scoreline];

    /// Given any two ratings, level or far apart, in a match of either settlement
    /// When the odds of a match between them are worked out
    /// Then the three results' odds add up to one
    #[test]
    fn the_odds_of_the_three_results_sum_to_one() {
        for settlement in SETTLEMENTS {
            for (home, away) in [(70.0, 70.0), (85.0, 40.0), (40.0, 85.0), (0.0, 100.0)] {
                let odds = match_odds(home, away, settlement);
                assert!((odds.home_win + odds.draw + odds.away_win - 1.0).abs() < 1e-12);
            }
        }
    }

    /// Given two clubs of the same rating, in a match of either settlement
    /// When one match between them is worked out
    /// Then the home side is expected to take more points than the away side
    #[test]
    fn level_clubs_favour_the_home_side() {
        for settlement in SETTLEMENTS {
            let (home, away) = expected_points(70.0, 70.0, settlement);

            assert!(home > away, "{settlement:?}: {home} against {away}");
        }
    }

    /// Given a club ten rating points stronger than another, in a match of either settlement
    /// When it plays at home and away against it
    /// Then it is expected to take more points than the weaker club does in both matches
    #[test]
    fn a_stronger_side_is_expected_to_take_more_points_home_and_away() {
        for settlement in SETTLEMENTS {
            let (strong_at_home, weak_away) = expected_points(80.0, 70.0, settlement);
            let (weak_at_home, strong_away) = expected_points(70.0, 80.0, settlement);

            assert!(strong_at_home > weak_away, "{settlement:?}");
            assert!(strong_away > weak_at_home, "{settlement:?}");
        }
    }

    /// Given an absurd rating gap in either direction, in a match of either settlement
    /// When the expected points are worked out
    /// Then neither side is expected fewer than 0 or more than 3 points
    #[test]
    fn expected_points_stay_between_zero_and_three() {
        for settlement in SETTLEMENTS {
            for (home, away) in [(100.0, 0.0), (0.0, 100.0), (50.0, 50.0)] {
                let (home_points, away_points) = expected_points(home, away, settlement);
                assert!((0.0..=3.0).contains(&home_points), "{home_points}");
                assert!((0.0..=3.0).contains(&away_points), "{away_points}");
            }
        }
    }
}
