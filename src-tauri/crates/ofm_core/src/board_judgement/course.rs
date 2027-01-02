//! Whether a manager is on course for the board's mandate (design D-2, approved 2 Dec 2026): the
//! board sacks a manager past the dismissal grace only while the stint is off course. One rule for
//! the user and every AI manager.
//!
//! On course means the stint's points from the league matches it was judged on reach the points
//! those matches were expected to bring (the xP stored on each result at kick-off), less the
//! mandate's tolerance pro rata: the gap between what the board asked for and its floor, over the
//! share of the mandate's matches played. A hard opening run is weighed by its xP, so it does not
//! count as off course on its own. A comeback after a deep early slump is not protected.
//!
//! The design also protects a whole-edition mandate whose place is already clinched. That part is
//! deferred: a club whose place is safe is almost always on pace, and telling clinched from not
//! needs a projection of every rival's remaining fixtures that nothing else in the board keeps.

use crate::game::Game;
use domain::board::{SeasonMandate, Stint};
use domain::league::League;

/// The league matches a stint was judged on: how many, the points they brought, and the points
/// they were expected to bring.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Pace {
    played: u32,
    earned: u32,
    expected: f64,
}

/// Where a stint stands against a mandate as the off-course guard reads it: the league matches it
/// was judged on, the points they brought and were expected to bring, and the line those points
/// must reach to be on course. The Home card shows the same reading the board acts on (#1512).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CourseReading {
    pub(crate) judged: u32,
    pub(crate) earned: u32,
    pub(crate) expected: f64,
    /// The expected points less the mandate's tolerance pro rata.
    pub(crate) line: f64,
    /// The fewest points that reach the line. The verdict is read from it, so the two never differ.
    pub(crate) on_course_from: u32,
    pub(crate) on_course: bool,
}

/// Whether `stint` is on course for the mandate of the league edition being played. A stint with
/// no such mandate, between editions or never set one, is never protected: the ladder alone
/// decides, as before the guard.
pub(crate) fn stint_on_course(game: &Game, stint: &Stint) -> bool {
    crate::board_expectations::stint_mandate_in_play(game, stint)
        .is_some_and(|(mandate, league)| course_reading(league, stint, mandate).on_course)
}

/// The guard's reading of `stint` against `mandate` over `league`.
pub(crate) fn course_reading(
    league: &League,
    stint: &Stint,
    mandate: &SeasonMandate,
) -> CourseReading {
    let pace = judged_pace(league, stint);
    let line = course_line(pace, mandate);
    let on_course_from = points_reaching(line);
    CourseReading {
        judged: pace.played,
        earned: pace.earned,
        expected: pace.expected,
        line,
        on_course_from,
        on_course: pace.earned >= on_course_from,
    }
}

/// The league matches of `league` judged for `stint`: those whose stored kick-off expectation
/// names it.
fn judged_pace(league: &League, stint: &Stint) -> Pace {
    let mut pace = Pace::default();
    for fixture in league
        .fixtures
        .iter()
        .filter(|fixture| fixture.counts_for_league_standings())
    {
        let Some(result) = fixture.result.as_ref() else {
            continue;
        };
        let Some(expected) = result.expected_points.as_ref() else {
            continue;
        };
        let (scored, conceded, xp) = if expected.home_stint == Some(stint.id) {
            (result.home_goals, result.away_goals, expected.home)
        } else if expected.away_stint == Some(stint.id) {
            (result.away_goals, result.home_goals, expected.away)
        } else {
            continue;
        };
        pace.played += 1;
        pace.earned += domain::league::league_points(scored, conceded);
        pace.expected += xp;
    }
    pace
}

/// The points `pace` must reach to be on course for `mandate`: its expected points less the
/// mandate's tolerance pro rata. No match judged yet sets a line of nothing.
fn course_line(pace: Pace, mandate: &SeasonMandate) -> f64 {
    let tolerance = (mandate.requested_points - f64::from(mandate.points_floor)).max(0.0);
    let matches = mandate.games.max(pace.played).max(1);
    let played_share = f64::from(pace.played) / f64::from(matches);
    pace.expected - tolerance * played_share
}

/// The fewest whole points that reach `line`; none when the line asks for nothing.
fn points_reaching(line: f64) -> u32 {
    line.max(0.0).ceil() as u32
}

/// Whether `pace` is on course for `mandate`. No match judged yet is on course: nothing earned
/// against nothing expected.
#[cfg(test)]
fn on_course(pace: Pace, mandate: &SeasonMandate) -> bool {
    pace.earned >= points_reaching(course_line(pace, mandate))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mandate of 4 matches asking for 6 points with a floor of 4: a tolerance of 2.
    fn mandate() -> SeasonMandate {
        SeasonMandate {
            games: 4,
            requested_points: 6.0,
            points_floor: 4,
            ..SeasonMandate::default()
        }
    }

    /// Given two of a mandate's four matches judged, expected to bring 3 points, with a tolerance
    ///       of 2 over the mandate (1 for half of it)
    /// When the stint has 2 points, and when it has 1
    /// Then 2 is on course, exactly at the expected points less the tolerance pro rata, and 1 is
    ///      off course
    #[test]
    fn a_stint_is_on_course_down_to_its_expected_points_less_the_tolerance_pro_rata() {
        let pace = |earned| Pace {
            played: 2,
            earned,
            expected: 3.0,
        };

        assert!(on_course(pace(2), &mandate()));
        assert!(!on_course(pace(1), &mandate()));
    }

    /// Given a stint with no league match judged yet
    /// When its course is read
    /// Then it is on course: nothing has gone wrong yet
    #[test]
    fn a_stint_with_no_match_judged_is_on_course() {
        assert!(on_course(Pace::default(), &mandate()));
    }

    /// Given two matches judged against strong sides, expected to bring 1.5 points
    /// When the stint has 1, under the 2 points the floor asks for pro rata
    /// Then it is on course: a hard opening run is measured on its expected points, not on the
    ///      floor's pace
    #[test]
    fn a_hard_opening_run_is_measured_on_its_expected_points() {
        let pace = Pace {
            played: 2,
            earned: 1,
            expected: 1.5,
        };

        assert!(on_course(pace, &mandate()));
    }

    /// Given two draws in a league of four equal clubs, a mandate of 6 matches asking for 8.27
    ///       points with a floor of 6: the line they leave is 2 and a rounding error, not 2
    /// When the points that reach it are read
    /// Then they are 3 and the 2 points earned are off course, so a screen that shows them never
    ///      gives a tally the manager already has beside a verdict of off course
    #[test]
    fn the_points_that_reach_the_line_never_contradict_the_verdict() {
        let mandate = SeasonMandate {
            games: 6,
            requested_points: 8.274839231685771,
            points_floor: 6,
            ..SeasonMandate::default()
        };
        let pace = Pace {
            played: 2,
            earned: 2,
            expected: 2.7582797438952573,
        };
        let line = course_line(pace, &mandate);

        assert!(line > 2.0 && line < 2.000_000_1, "{line}");
        assert_eq!(points_reaching(line), 3);
        assert!(!on_course(pace, &mandate));
    }

    /// Given a line on a whole number of points, one between two and one under nothing
    /// When the points that reach each are read
    /// Then the first is that number, the second the next one up, and the last is no points
    #[test]
    fn a_line_is_reached_by_the_next_whole_point() {
        assert_eq!(points_reaching(2.0), 2);
        assert_eq!(points_reaching(1.0077), 2);
        assert_eq!(points_reaching(-0.3), 0);
    }
}
