//! The per-match model: how many league points a Club OVR gap is worth.
//!
//! ```text
//! z = SLOPE * (home_ovr - away_ovr) + HOME_EDGE
//! P(home) = e^z / (e^z + e^-z + DRAW_WEIGHT)
//! P(away) = e^-z / (e^z + e^-z + DRAW_WEIGHT)
//! P(draw) = DRAW_WEIGHT / (e^z + e^-z + DRAW_WEIGHT)
//! ```
//!
//! A pure function of two ratings and how the match is settled: no game, no random numbers.
//!
//! The constants were fitted by maximum likelihood on the season harness's seeds 21 to 32
//! (`season-harness/tests/measure_board_fit.rs`, `scripts/board_fit.py`) on each league match's
//! kick-off Club OVR gap. The match engine's were refitted on 68,400 matches when its duels began
//! to count a difference in skill for more (#1525). A scoreline follows the rating gap at under
//! half the engine's rate (#1548), so it has its own, from 41,800 scorelines; no league match is
//! settled that way any more, so there was nothing to refit them on.
//!
//! Checked on seeds 33 to 40, the engine's set is within 0.05 points a match of the real results
//! in every band of Club OVR gap, over the three divisions together. By division these bands are
//! further off (mean points - xP per side, by the side's gap to its opponent):
//! - England's second: +0.051 below -4, +0.091 from -4 to -1.5, -0.091 from +1.5 to +4, -0.058
//!   above +4. Its results follow the gap less closely than the others';
//! - Portugal's first: +0.058 above +4.

/// The version stamped on every forecast the constants below produced, so a forecast can say
/// which model it came from once the constants are refitted.
pub(super) const MODEL_VERSION: u32 = 3;

pub(super) use domain::board::Settlement;

fn model(settlement: Settlement) -> &'static Model {
    match settlement {
        Settlement::MatchEngine => &MATCH_ENGINE,
        Settlement::Scoreline => &SCORELINE,
    }
}

/// The model's three constants, kept together so they are refitted together. A refit bumps
/// [`MODEL_VERSION`].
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
    slope_per_ovr_point: 0.0971,
    home_edge: 0.1038,
    draw_weight: 0.5681,
};

const SCORELINE: Model = Model {
    slope_per_ovr_point: 0.0331,
    home_edge: 0.138,
    draw_weight: 0.756,
};

/// The odds of each result of one match.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct MatchOdds {
    pub(super) home_win: f64,
    pub(super) draw: f64,
    pub(super) away_win: f64,
}

pub(super) fn match_odds(home_ovr: f64, away_ovr: f64, settlement: Settlement) -> MatchOdds {
    let model = model(settlement);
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
pub(crate) fn expected_points(home_ovr: f64, away_ovr: f64, settlement: Settlement) -> (f64, f64) {
    match_odds(home_ovr, away_ovr, settlement).expected_points()
}

impl MatchOdds {
    /// The league points the home and the away side are each expected to take at these odds.
    pub(super) fn expected_points(&self) -> (f64, f64) {
        (
            3.0 * self.home_win + self.draw,
            3.0 * self.away_win + self.draw,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTLEMENTS: [Settlement; 2] = [Settlement::MatchEngine, Settlement::Scoreline];

    /// Given level clubs, and a home side five Club OVR points stronger or weaker
    /// When the expected points of a match engine match and of a scoreline are worked out
    /// Then each is the fitted model's (seeds 21 to 32 of the season harness), to 1e-4
    #[test]
    fn the_fitted_models_expected_points_at_level_and_five_point_gaps() {
        let table = [
            (Settlement::MatchEngine, 0.0, (1.5108, 1.2689)),
            (Settlement::MatchEngine, 5.0, (2.0428, 0.7630)),
            (Settlement::MatchEngine, -5.0, (0.9634, 1.8274)),
            (Settlement::Scoreline, 0.0, (1.5134, 1.2141)),
            (Settlement::Scoreline, 5.0, (1.6918, 1.0428)),
            (Settlement::Scoreline, -5.0, (1.3330, 1.3928)),
        ];
        for (settlement, gap, (home, away)) in table {
            let (home_points, away_points) = expected_points(70.0 + gap, 70.0, settlement);

            assert!(
                (home_points - home).abs() < 1e-4 && (away_points - away).abs() < 1e-4,
                "{settlement:?} at {gap:+}: {home_points:.4} / {away_points:.4}"
            );
        }
    }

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
