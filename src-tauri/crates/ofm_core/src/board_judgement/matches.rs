//! The board's judgement of each league match: the points the side took against the points it was
//! expected to take.
//!
//! The expectation is frozen at kick-off, from both clubs' Club OVR as they can line up that day
//! and the match model of the way the match is settled (`board_expectations::outcomes`). It is
//! stored on the result together with the board stint each side's result counts for, so a result
//! is judged for the manager who was in charge when it kicked off and never for his successor. A
//! club that cannot field eleven, or has no manager in post, is judged for nobody; so is a result
//! from before this rule.

use crate::board_expectations::{match_expected_points, settlement_of};
use crate::club_rating::{Availability, club_ovr_among};
use crate::game::Game;
use domain::board::{PressureCause, Settlement};
use domain::league::{ExpectedPoints, Fixture, League, MatchResult};
use domain::manager::Manager;
use domain::player::Player;
use std::collections::HashMap;

/// Satisfaction per league point taken above or below expectation: the reputation-era
/// calibration's value (design §2), refitted with the rest of the board in the final calibration.
const SATISFACTION_PER_POINT: f64 = 1.25;

/// What each side of `fixture` in `league` is expected to take from it, as the two clubs can line
/// up now, which is the moment it kicks off. `squads` are the home and the away club's players.
/// `None` for a fixture that does not count for the league table, or when either club cannot
/// field eleven.
pub(crate) fn expected_for_fixture(
    game: &Game,
    league: &League,
    fixture: &Fixture,
    squads: (&[&Player], &[&Player]),
) -> Option<ExpectedPoints> {
    expected_for_fixture_settled_by(game, fixture, squads, settlement_of(game, league))
}

/// [`expected_for_fixture`] under the match model of `settlement`, for a fixture settled some other
/// way than its league's scope settles it: a fixture stranded in the past is settled by scoreline
/// even in a league the match engine plays.
fn expected_for_fixture_settled_by(
    game: &Game,
    fixture: &Fixture,
    (home_squad, away_squad): (&[&Player], &[&Player]),
    settlement: Settlement,
) -> Option<ExpectedPoints> {
    if !fixture.counts_for_league_standings() {
        return None;
    }
    let (home, away) = (fixture.home_team_id.as_str(), fixture.away_team_id.as_str());
    let (home_points, away_points) =
        points_between(game, (home, home_squad), (away, away_squad), settlement)?;
    Some(ExpectedPoints {
        home: home_points,
        away: away_points,
        home_stint: stint_in_charge(game, home, &fixture.date),
        away_stint: stint_in_charge(game, away, &fixture.date),
    })
}

/// The points the home and the away club are each expected to take from a match between them, as
/// they can line up now. `None` when either cannot field eleven.
fn points_between(
    game: &Game,
    (home, home_squad): (&str, &[&Player]),
    (away, away_squad): (&str, &[&Player]),
    settlement: Settlement,
) -> Option<(f64, f64)> {
    let home_ovr = club_ovr_among(game, home, home_squad, Availability::Today)?;
    let away_ovr = club_ovr_among(game, away, away_squad, Availability::Today)?;
    Some(match_expected_points(home_ovr, away_ovr, settlement))
}

/// How many more points the home club is expected to take than the away club from a match the
/// engine played, for a match with no expectation frozen at kick-off: a cup tie or a friendly. No
/// board judges those, but the players still know who the favourite was. Zero when either side
/// cannot field eleven.
pub(crate) fn expected_home_lead(
    game: &Game,
    home: (&str, &[&Player]),
    away: (&str, &[&Player]),
) -> f64 {
    points_between(game, home, away, Settlement::MatchEngine)
        .map_or(0.0, |(home_points, away_points)| home_points - away_points)
}

/// What each side of every league fixture in `fixtures` is expected to take at kick-off, keyed by
/// the fixture's competition id and its own id. Frozen from the clubs as they can line up today
/// (`squads`: every club's players, grouped once), under the model `settlement_for` says settles
/// the fixture's competition. A fixture that does not count for the table, or a side that cannot
/// field eleven, has none.
pub(crate) fn kick_off_expectations<'a>(
    game: &Game,
    fixtures: impl IntoIterator<Item = (&'a League, &'a Fixture)>,
    squads: &HashMap<&str, Vec<&Player>>,
    settlement_for: impl Fn(&League) -> Settlement,
) -> HashMap<(String, String), ExpectedPoints> {
    let squad = |club: &str| squads.get(club).map_or(&[][..], Vec::as_slice);
    fixtures
        .into_iter()
        .filter_map(|(league, fixture)| {
            let sides = (squad(&fixture.home_team_id), squad(&fixture.away_team_id));
            let points =
                expected_for_fixture_settled_by(game, fixture, sides, settlement_for(league))?;
            Some(((league.id.clone(), fixture.id.clone()), points))
        })
        .collect()
}

/// The open board stint of the manager in post at `club_id`, if it had begun by `date`, the
/// fixture's (`YYYY-MM-DD`, as a stint's dates are). A fixture from before the manager took charge,
/// left unplayed in the past and settled late, is not theirs to answer for.
fn stint_in_charge(game: &Game, club_id: &str, date: &str) -> Option<u64> {
    let manager_id = game
        .teams
        .iter()
        .find(|team| team.id == club_id)?
        .manager_id
        .as_deref()?;
    // A manager has at most one open stint at a club (`board_state::open_stint` reuses it).
    game.board
        .stints
        .iter()
        .find(|stint| {
            stint.ended_on.is_none()
                && stint.manager_id == manager_id
                && stint.club_id == club_id
                && stint.started_on.as_str() <= date
        })
        .map(|stint| stint.id)
}

/// How each board a settled league result is judged for moves: both sides', each by what its side
/// took against what it was expected to take. Found by the settlement writer
/// (`settlement::settle_fixture`) when it writes the result, and applied by its caller, which
/// holds the game; the writer may be working on a competition taken out of it.
#[derive(Debug, Default)]
#[must_use = "apply the steps to the game once it is held, or no board answers the result"]
pub(crate) struct BoardSteps(Vec<(u64, i32)>);

impl BoardSteps {
    /// The steps of the league result at `fixture_index` of `league`, just written.
    pub(crate) fn for_result(league: &League, fixture_index: usize) -> Self {
        Self(board_changes(league, fixture_index))
    }

    /// Moves each board by its step, if its stint is still running and its manager still in post.
    /// Each judgement also counts toward its stint's dismissal grace, a step of nought included.
    pub(crate) fn apply(self, game: &mut Game) {
        for (stint, change) in self.0 {
            crate::board_state::count_judged_league_match(game, stint);
            move_board(game, stint, change);
        }
    }

    /// Adds `other`'s steps after these.
    pub(crate) fn extend(&mut self, other: Self) {
        self.0.extend(other.0);
    }
}

/// The move of each board the league result at `fixture_index` of `league` is judged for.
fn board_changes(league: &League, fixture_index: usize) -> Vec<(u64, i32)> {
    let Some(fixture) = league.fixtures.get(fixture_index) else {
        return Vec::new();
    };
    if !fixture.counts_for_league_standings() {
        return Vec::new();
    }
    let Some(expected) = fixture
        .result
        .as_ref()
        .and_then(|result| result.expected_points.as_ref())
    else {
        return Vec::new();
    };
    [expected.home_stint, expected.away_stint]
        .into_iter()
        .flatten()
        .map(|stint| (stint, satisfaction_change(league, &fixture.id, stint)))
        .collect()
}

/// What the result of `fixture_id` moves the board of `stint` by: the step in the rounded running
/// total of the stint's judged league matches of this edition, with and without this one, summed
/// in date then id order.
///
/// Satisfaction is whole points. Rounding each match on its own would drift by several points a
/// season; taking the step of the running total makes a season's steps add up to its rounded
/// total exactly, and a postponed match played late cannot shift the rounding of the others.
fn satisfaction_change(league: &League, fixture_id: &str, stint: u64) -> i32 {
    let mut judged: Vec<(&str, &str, f64)> = league
        .fixtures
        .iter()
        .filter(|fixture| fixture.counts_for_league_standings())
        .filter_map(|fixture| {
            let margin = margin_for(fixture.result.as_ref()?, stint)?;
            Some((fixture.date.as_str(), fixture.id.as_str(), margin))
        })
        .collect();
    judged.sort_by(|a, b| a.0.cmp(b.0).then_with(|| a.1.cmp(b.1)));
    let after: f64 = judged.iter().map(|(_, _, margin)| margin).sum();
    let before: f64 = judged
        .iter()
        .filter(|(_, id, _)| *id != fixture_id)
        .map(|(_, _, margin)| margin)
        .sum();
    scaled(after) - scaled(before)
}

/// The points `stint`'s side took from `result` above (or below) what it was expected to take,
/// or `None` when the result is not `stint`'s.
fn margin_for(result: &MatchResult, stint: u64) -> Option<f64> {
    let expected = result.expected_points.as_ref()?;
    if expected.home_stint == Some(stint) {
        Some(league_points(result.home_goals, result.away_goals) - expected.home)
    } else if expected.away_stint == Some(stint) {
        Some(league_points(result.away_goals, result.home_goals) - expected.away)
    } else {
        None
    }
}

fn league_points(scored: u8, conceded: u8) -> f64 {
    f64::from(domain::league::league_points(scored, conceded))
}

fn scaled(points_above_expectation: f64) -> i32 {
    (SATISFACTION_PER_POINT * points_above_expectation).round() as i32
}

/// Moves the board of the manager whose stint is `stint_id` by `change`, if that stint is still
/// running and its manager still in post.
fn move_board(game: &mut Game, stint_id: u64, change: i32) {
    if change == 0 {
        return;
    }
    judge_board(game, stint_id, PressureCause::Results, |satisfaction| {
        moved(satisfaction, change)
    });
}

/// Sets the board of the manager whose stint is `stint_id` to what `judged` makes of its
/// satisfaction, if that stint is still running and its manager still in post: the user's own
/// record, or the AI manager's. What it moved by is recorded on the stint under `cause`.
pub(super) fn judge_board(
    game: &mut Game,
    stint_id: u64,
    cause: PressureCause,
    judged: impl Fn(u8) -> u8,
) {
    let Some(stint) = game
        .board
        .stints
        .iter()
        .find(|stint| stint.id == stint_id && stint.ended_on.is_none())
    else {
        return;
    };
    let (manager_id, club_id) = (stint.manager_id.clone(), stint.club_id.clone());
    let satisfaction = if in_charge(&game.manager, &manager_id, &club_id) {
        Some(&mut game.manager.satisfaction)
    } else {
        game.managers
            .iter_mut()
            .find(|manager| in_charge(manager, &manager_id, &club_id))
            .map(|manager| &mut manager.satisfaction)
    };
    let Some(satisfaction) = satisfaction else {
        return;
    };
    let before = *satisfaction;
    *satisfaction = judged(before);
    let after = *satisfaction;
    crate::board_state::record_pressure(
        game,
        stint_id,
        cause,
        i32::from(after) - i32::from(before),
        after,
    );
}

fn in_charge(manager: &Manager, manager_id: &str, club_id: &str) -> bool {
    manager.id == manager_id && manager.team_id.as_deref() == Some(club_id)
}

pub(super) fn moved(satisfaction: u8, change: i32) -> u8 {
    (i32::from(satisfaction) + change).clamp(0, 100) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven};
    use chrono::{TimeZone, Utc};
    use domain::board::{BoardPressure, Stint};

    /// The user in charge of "a" and an AI manager in charge of "b", each on an open stint, both
    /// boards at 50; one league of the two, its double round robin unplayed. `ratings` rates each
    /// club's eleven (`None` leaves it one player short of a side).
    fn two_club_game(ratings: [Option<u8>; 2]) -> Game {
        let teams = ["user", "a", "b"].into_iter().map(club_in_442).collect();
        let players = ["a", "b"]
            .into_iter()
            .zip(ratings)
            .flat_map(|(club, rating)| {
                let fielded = if rating.is_some() { 11 } else { 10 };
                natural_eleven(&format!("{club}-p"), club, rating.unwrap_or(60))
                    .into_iter()
                    .take(fielded)
            })
            .collect();
        let mut game = game_with_user_at_user(teams, players);
        game.manager.hire("a".to_string());
        game.manager.satisfaction = 50;
        let mut rival = Manager::new(
            "rival".into(),
            "Rival".into(),
            "Manager".into(),
            "1975-01-01".into(),
            "England".into(),
        );
        rival.hire("b".to_string());
        rival.satisfaction = 50;
        game.managers.push(rival);
        game.board.stints = vec![
            stint(1, &game.manager.id.clone(), "a"),
            stint(2, "rival", "b"),
        ];
        let user_id = game.manager.id.clone();
        for team in &mut game.teams {
            team.manager_id = match team.id.as_str() {
                "a" => Some(user_id.clone()),
                "b" => Some("rival".to_string()),
                _ => team.manager_id.clone(),
            };
        }
        let start = Utc.with_ymd_and_hms(2026, 9, 12, 12, 0, 0).unwrap();
        game.league = Some(crate::schedule::generate_league(
            "Test League",
            2026,
            &["a".to_string(), "b".to_string()],
            start,
        ));
        game
    }

    fn stint(id: u64, manager_id: &str, club_id: &str) -> Stint {
        Stint {
            id,
            manager_id: manager_id.into(),
            club_id: club_id.into(),
            started_on: "2026-07-01".into(),
            ..Stint::default()
        }
    }

    /// Plays fixture `index` of the league as `home_goals`–`away_goals` against `expected`, and
    /// lets both boards answer it.
    fn played(game: &mut Game, index: usize, score: (u8, u8), expected: Option<ExpectedPoints>) {
        let league = game.league.as_mut().unwrap();
        let fixture = &league.fixtures[index];
        let clubs = (fixture.home_team_id.clone(), fixture.away_team_id.clone());
        let steps = crate::settlement::settle_fixture(
            league,
            index,
            (&clubs.0, &clubs.1),
            MatchResult {
                home_goals: score.0,
                away_goals: score.1,
                expected_points: expected,
                ..MatchResult::default()
            },
        )
        .expect("the fixture is still to be played");
        steps.apply(game);
    }

    /// What fixture `index` of the league is expected to give each side, as the clubs stand now.
    fn expected_at(game: &Game, index: usize) -> Option<ExpectedPoints> {
        let league = game.league.as_ref().unwrap();
        let fixture = &league.fixtures[index];
        let squad = |club: &str| crate::match_day_eligibility::club_players(&game.players, club);
        let (home, away) = (squad(&fixture.home_team_id), squad(&fixture.away_team_id));
        expected_for_fixture(game, league, fixture, (&home, &away))
    }

    fn rival_satisfaction(game: &Game) -> u8 {
        game.managers
            .iter()
            .find(|manager| manager.id == "rival")
            .unwrap()
            .satisfaction
    }

    fn first_fixture_with_home(game: &Game, club: &str) -> usize {
        game.league
            .as_ref()
            .unwrap()
            .fixtures
            .iter()
            .position(|fixture| fixture.home_team_id == club)
            .unwrap()
    }

    /// Given a league match already settled, the stronger home side beaten and both boards moved
    /// When the same fixture is settled again
    /// Then nothing is written: the table counts it once and neither board moves a second time
    #[test]
    fn a_settled_fixture_is_settled_once() {
        let mut game = two_club_game([Some(80), Some(50)]);
        let index = first_fixture_with_home(&game, "a");
        let expected = expected_at(&game, index);
        played(&mut game, index, (0, 1), expected.clone());
        let after_first = (game.manager.satisfaction, rival_satisfaction(&game));
        assert!(after_first.0 < 50 && after_first.1 > 50, "{after_first:?}");

        let league = game.league.as_mut().unwrap();
        let again = crate::settlement::settle_fixture(
            league,
            index,
            ("a", "b"),
            MatchResult {
                home_goals: 3,
                away_goals: 0,
                expected_points: expected,
                ..MatchResult::default()
            },
        );

        assert!(again.is_none());
        let league = game.league.as_ref().unwrap();
        let result = league.fixtures[index].result.as_ref().unwrap();
        assert_eq!((result.home_goals, result.away_goals), (0, 1));
        assert!(league.standings.iter().all(|entry| entry.played == 1));
        assert_eq!(
            (game.manager.satisfaction, rival_satisfaction(&game)),
            after_first
        );
    }

    /// Given the user's club at home to an AI club of the same rating, both boards at 50
    /// When the home side wins 1-0
    /// Then each board moves by its side's points against its expectation, by the same rule: the
    ///      user's gains 2 (3 taken, about 1.5 expected) and the AI manager's loses 2 (none taken,
    ///      about 1.25 expected)
    #[test]
    fn both_boards_weigh_the_same_match_by_the_same_rule() {
        let mut game = two_club_game([Some(65), Some(65)]);
        let index = first_fixture_with_home(&game, "a");
        let expected = expected_at(&game, index);

        played(&mut game, index, (1, 0), expected);

        assert_eq!(
            (game.manager.satisfaction, rival_satisfaction(&game)),
            (52, 48)
        );
    }

    /// Given the user's and an AI manager's boards at 49, just below satisfied, each stint's record
    ///       holding a finance fall of 5
    /// When the user's side wins 1-0 between clubs of the same rating
    /// Then the user's board reaches 51 and its record is cleared, satisfied again; the AI
    ///      manager's falls to 47 and its record adds the 2 under results beside the finance fall
    #[test]
    fn a_judged_match_is_recorded_under_results_for_both_boards() {
        let mut game = two_club_game([Some(65), Some(65)]);
        game.manager.satisfaction = 49;
        game.managers
            .iter_mut()
            .find(|manager| manager.id == "rival")
            .unwrap()
            .satisfaction = 49;
        for stint in &mut game.board.stints {
            stint.pressure.finance = -5;
        }
        let index = first_fixture_with_home(&game, "a");
        let expected = expected_at(&game, index);

        played(&mut game, index, (1, 0), expected);

        assert_eq!(
            (game.manager.satisfaction, rival_satisfaction(&game)),
            (51, 47)
        );
        assert_eq!(game.board.stints[0].pressure, BoardPressure::default());
        assert_eq!(
            game.board.stints[1].pressure,
            BoardPressure {
                results: -2,
                finance: -5,
                ..BoardPressure::default()
            }
        );
    }

    /// Given a stronger home side, expected to take more
    /// When the expectation is frozen
    /// Then the stronger side is expected more points than the weaker, and each side carries the
    ///      stint of the manager in post
    #[test]
    fn the_stronger_side_is_expected_more_and_each_side_names_its_managers_stint() {
        let game = two_club_game([Some(75), Some(55)]);
        let index = first_fixture_with_home(&game, "a");

        let expected = expected_at(&game, index).unwrap();

        assert!(expected.home > expected.away, "{expected:?}");
        assert_eq!(
            (expected.home_stint, expected.away_stint),
            (Some(1), Some(2))
        );
    }

    /// Given a league fixture dated before the user's stint began (a match left unplayed in the
    ///       past and settled late, after a new manager took over)
    /// When its expectation is frozen
    /// Then the user's side names no stint, so the result is judged for nobody there; the rival,
    ///      in charge since before it, keeps theirs
    #[test]
    fn a_fixture_from_before_a_stint_began_is_not_judged_for_it() {
        let mut game = two_club_game([Some(65), Some(65)]);
        let index = first_fixture_with_home(&game, "a");
        let fixture_date = game.league.as_ref().unwrap().fixtures[index].date.clone();
        game.board.stints[0].started_on = "2099-01-01".into();
        assert!(fixture_date.as_str() < "2099-01-01");

        let expected = expected_at(&game, index).unwrap();

        assert_eq!((expected.home_stint, expected.away_stint), (None, Some(2)));
    }

    /// Given a league fixture on the very day the user's stint began (an appointment dates the
    ///       stint today, and that day's fixtures follow)
    /// When its expectation is frozen
    /// Then the user's side names their stint: a manager appointed on match day answers for it
    #[test]
    fn a_manager_appointed_on_match_day_answers_for_that_match() {
        let mut game = two_club_game([Some(65), Some(65)]);
        let index = first_fixture_with_home(&game, "a");
        let fixture_date = game.league.as_ref().unwrap().fixtures[index].date.clone();
        game.board.stints[0].started_on = fixture_date;

        let expected = expected_at(&game, index).unwrap();

        assert_eq!(
            (expected.home_stint, expected.away_stint),
            (Some(1), Some(2))
        );
    }

    /// Both stints of the two-club game counting from nought, as stints opened in a career do.
    fn counting_from_nought(game: &mut Game) {
        for stint in &mut game.board.stints {
            stint.league_matches_judged = Some(0);
        }
    }

    fn judged_count(game: &Game, stint_id: u64) -> Option<u32> {
        game.board
            .stints
            .iter()
            .find(|stint| stint.id == stint_id)
            .and_then(|stint| stint.league_matches_judged)
    }

    /// Given both managers' stints counting judged league matches from nought
    /// When a 1-1 is judged against an expectation of one point each (a step of nought)
    /// Then it counts for both stints' dismissal grace: a match is judged whatever it moves
    #[test]
    fn a_judged_league_match_counts_for_both_stints_even_when_it_moves_no_board() {
        let mut game = two_club_game([Some(65), Some(65)]);
        counting_from_nought(&mut game);
        let index = first_fixture_with_home(&game, "a");
        let expected = ExpectedPoints {
            home: 1.0,
            away: 1.0,
            home_stint: Some(1),
            away_stint: Some(2),
        };

        played(&mut game, index, (1, 1), Some(expected));

        assert_eq!(
            (game.manager.satisfaction, rival_satisfaction(&game)),
            (50, 50)
        );
        assert_eq!(
            (judged_count(&game, 1), judged_count(&game, 2)),
            (Some(1), Some(1))
        );
    }

    /// Given the same stints, and a league result that carries no expectation
    /// When it is settled
    /// Then it counts for neither: a match nobody was judged on is not part of the grace
    #[test]
    fn a_result_with_no_expectation_counts_for_no_stint() {
        let mut game = two_club_game([Some(65), Some(65)]);
        counting_from_nought(&mut game);
        let index = first_fixture_with_home(&game, "a");

        played(&mut game, index, (2, 0), None);

        assert_eq!(
            (judged_count(&game, 1), judged_count(&game, 2)),
            (Some(0), Some(0))
        );
    }

    /// Given a club one player short of a side
    /// When its league match's expectation is frozen
    /// Then there is none: a club that cannot be rated is judged for nobody
    #[test]
    fn a_club_that_cannot_field_eleven_leaves_its_match_unjudged() {
        let game = two_club_game([Some(65), None]);
        let index = first_fixture_with_home(&game, "a");

        assert_eq!(expected_at(&game, index), None);
    }

    /// Given three home wins each 0.3 points above expectation (0.375 satisfaction apiece)
    /// When they are judged one after another
    /// Then the board moves 0, 1, 0: the steps of the rounded running total, which add up to the
    ///      season's rounded total of 1.125, where rounding each match alone would give nothing
    #[test]
    fn the_steps_of_a_season_add_up_to_its_rounded_total() {
        let mut game = two_club_game([Some(65), Some(65)]);
        let league = game.league.as_mut().unwrap();
        let template = league.fixtures[0].clone();
        league.fixtures = (0..3)
            .map(|n| Fixture {
                id: format!("home-{n}"),
                home_team_id: "a".into(),
                away_team_id: "b".into(),
                date: format!("2026-09-1{n}"),
                ..template.clone()
            })
            .collect();
        let beat_by_three_tenths = Some(ExpectedPoints {
            home: 2.7,
            away: 0.3,
            home_stint: Some(1),
            away_stint: None,
        });

        let steps: Vec<u8> = (0..3)
            .map(|index| {
                let before = game.manager.satisfaction;
                played(&mut game, index, (1, 0), beat_by_three_tenths.clone());
                game.manager.satisfaction - before
            })
            .collect();

        assert_eq!(steps, vec![0, 1, 0]);
    }

    /// Given a result whose home side counts for a stint that has since ended (the predecessor's)
    /// When it is judged
    /// Then the manager now in post at that club is not moved
    #[test]
    fn a_result_from_before_the_manager_took_charge_is_judged_for_nobody() {
        let mut game = two_club_game([Some(65), Some(65)]);
        game.board.stints[0].ended_on = Some("2026-09-01".into());
        let index = first_fixture_with_home(&game, "a");

        played(
            &mut game,
            index,
            (3, 0),
            Some(ExpectedPoints {
                home: 1.0,
                away: 1.0,
                home_stint: Some(1),
                away_stint: None,
            }),
        );

        assert_eq!(game.manager.satisfaction, 50);
    }

    /// Given a result recorded before expectations were kept
    /// When it is judged
    /// Then neither board moves
    #[test]
    fn a_result_with_no_expectation_moves_no_board() {
        let mut game = two_club_game([Some(65), Some(65)]);
        let index = first_fixture_with_home(&game, "a");

        played(&mut game, index, (5, 0), None);

        assert_eq!(
            (game.manager.satisfaction, rival_satisfaction(&game)),
            (50, 50)
        );
    }

    /// Given a board at 99 and a win worth four satisfaction points, and one at 1 and a defeat
    ///       worth four against it
    /// When each result is judged
    /// Then the board stops at 100 or 0: satisfaction is a percentage, and no result can carry it
    ///      past either end
    #[test]
    fn satisfaction_stops_at_zero_and_one_hundred() {
        let expected_with = |home: f64, away: f64| {
            Some(ExpectedPoints {
                home,
                away,
                home_stint: Some(1),
                away_stint: Some(2),
            })
        };
        let mut high = two_club_game([Some(65), Some(65)]);
        high.manager.satisfaction = 99;
        let index = first_fixture_with_home(&high, "a");
        // A win worth three points against an expectation of none: four satisfaction points.
        played(&mut high, index, (5, 0), expected_with(0.0, 3.0));
        assert_eq!(high.manager.satisfaction, 100);

        let mut low = two_club_game([Some(65), Some(65)]);
        low.manager.satisfaction = 1;
        let index = first_fixture_with_home(&low, "a");
        // A defeat worth three points against an expectation of three: four points lost.
        played(&mut low, index, (0, 5), expected_with(3.0, 0.0));
        assert_eq!(low.manager.satisfaction, 0);
    }

    /// Given a club with no manager in post when its match kicks off
    /// When the expectation is frozen and the result judged
    /// Then that side names no stint and its result is judged for nobody, while the other side's
    ///      board still answers the result
    #[test]
    fn a_club_with_no_manager_in_post_is_judged_for_nobody() {
        let mut game = two_club_game([Some(65), Some(65)]);
        game.teams
            .iter_mut()
            .find(|team| team.id == "a")
            .unwrap()
            .manager_id = None;
        let index = first_fixture_with_home(&game, "a");

        let expected = expected_at(&game, index).unwrap();
        assert_eq!((expected.home_stint, expected.away_stint), (None, Some(2)));

        played(&mut game, index, (1, 0), Some(expected));

        assert_eq!(game.manager.satisfaction, 50);
        assert_eq!(rival_satisfaction(&game), 48);
    }
}
