//! What the board expects of the user's league season, and where the user stands against it
//! (#1512, epic #1526 design §5): one projection for the Home card and the MCP agent, so neither
//! works a board rule out again.
//!
//! Every number is the board's own: the mandate as it was issued, the club's place and points as
//! the table has them, the off-course guard's reading of the judged matches
//! (`board_judgement::course_reading`), the forecast the mandate was set from, and the record of
//! what has moved the board since it was last satisfied, with the cause its letters name.

use domain::board::{AmbitionFactor, MandateKind, SeasonMandate, Stint};
use domain::league::League;
use serde::Serialize;
use ts_rs::TS;

use crate::firing::{WarningCause, warning_cause};
use crate::game::Game;

/// The board's expectation of the user's league edition and the user's progress against it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct BoardExpectationView {
    pub competition_id: String,
    pub competition_name: String,
    pub season: u32,
    /// Whether the edition is being played. Before its first match, or between the phases of a
    /// split season, the board already shows the next mandate, with nothing judged yet.
    pub in_play: bool,
    pub scope: MandateScope,
    /// The highest place that meets the mandate; `None` when only points do.
    pub position_target: Option<u32>,
    /// The league points that meet the mandate, whatever the table says.
    pub points_floor: u32,
    /// The points the board asks for; the floor sits a tolerance under it.
    pub requested_points: f64,
    /// The league matches the mandate covers.
    pub games: u32,
    /// The wins the board would like to see: a milestone, never a sanction.
    pub expected_wins: u32,
    pub progress: MandateProgress,
    pub pace: MandatePace,
    /// Why the board asks for this; `None` when it issued no forecast for the club's edition.
    pub basis: Option<ExpectationBasis>,
    pub pressure: BoardPressureView,
}

/// Which league matches the mandate covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum MandateScope {
    /// The whole edition.
    FullEdition,
    /// The matches left when the user took over mid-edition: points only, and earlier results do
    /// not count against the user.
    MatchesLeft,
}

/// The club's season so far, as the mandate counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
pub struct MandateProgress {
    /// The club's place in the table now; `None` before the table has it.
    pub place: Option<u32>,
    /// Clubs in the table.
    pub clubs: u32,
    /// The points the mandate counts: the club's table points for the whole edition, or the points
    /// from the matches the user answers for.
    pub points: u32,
    /// The wins among those matches, to set beside the wins the board hopes for.
    pub won: u32,
    /// The matches those points came from.
    pub played: u32,
    /// The mandate's matches still to play.
    pub remaining: u32,
}

/// The off-course guard's reading of the matches the user was judged on, as the board acts on it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct MandatePace {
    pub judged: u32,
    pub earned: u32,
    /// The points those matches were expected to bring, at kick-off.
    pub expected: f64,
    /// What the points must reach to be on course: the expected points less the mandate's
    /// tolerance pro rata.
    pub line: f64,
    /// The fewest points that reach the line: what the verdict is read from, and what a screen
    /// shows as the points to be on course from.
    pub on_course_from: u32,
    pub on_course: bool,
}

/// What the board's request was built from.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ExpectationBasis {
    /// The club's Club OVR rank in the edition, 1 the strongest.
    pub ovr_rank: u32,
    /// Rated clubs in the edition.
    pub clubs: u32,
    /// The league points the squad's rating is worth over the matches the mandate covers.
    pub squad_points: f64,
    /// Last season's points beyond, or short of, the rating, carried over to those matches.
    pub last_season_points: f64,
    /// The board's ambition, factor by factor, in points over the mandate's matches.
    pub ambition: Vec<AmbitionView>,
    /// What holding the request within what its matches can give took off it (negative) or added
    /// (positive); 0 when it was not held. With the rest it adds up to the points asked.
    pub season_limit_points: f64,
}

/// One factor of the board's ambition.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct AmbitionView {
    pub factor: AmbitionFactorView,
    pub points: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum AmbitionFactorView {
    RecentFinishes,
    Honours,
    Resources,
    Staff,
    Reputation,
}

/// What has moved the board since it was last satisfied, and what it blames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
pub struct BoardPressureView {
    pub results: i32,
    pub finance: i32,
    pub review: i32,
    pub drift: i32,
    /// What the board's warning letters name.
    pub cause: WarningCause,
}

/// The board's expectation of the user's league season; `None` when the user has no club, or the
/// board has set the user's stint no mandate.
pub fn board_expectation(game: &Game) -> Option<BoardExpectationView> {
    let club_id = game.manager.team_id.as_deref()?;
    let stint_id = crate::board_state::open_stint_id(&game.board, &game.manager.id, club_id)?;
    let stint = game
        .board
        .stints
        .iter()
        .find(|stint| stint.id == stint_id)?;
    let (mandate, league, in_play) = crate::board_expectations::stint_mandate_shown(game, stint)?;
    let reading = crate::board_judgement::course_reading(league, stint, mandate);
    Some(BoardExpectationView {
        competition_id: league.id.clone(),
        competition_name: league.name.clone(),
        season: league.season,
        in_play,
        scope: match mandate.kind {
            MandateKind::FullEdition => MandateScope::FullEdition,
            MandateKind::Remaining => MandateScope::MatchesLeft,
        },
        position_target: mandate.position_target,
        points_floor: mandate.points_floor,
        requested_points: mandate.requested_points,
        games: mandate.games,
        expected_wins: mandate.expected_wins,
        progress: progress(league, stint, mandate),
        pace: MandatePace {
            judged: reading.judged,
            earned: reading.earned,
            expected: reading.expected,
            line: reading.line,
            on_course_from: reading.on_course_from,
            on_course: reading.on_course,
        },
        basis: basis(mandate),
        pressure: BoardPressureView {
            results: stint.pressure.results,
            finance: stint.pressure.finance,
            review: stint.pressure.review,
            drift: stint.pressure.drift,
            cause: warning_cause(&stint.pressure),
        },
    })
}

/// The season so far as `mandate` counts it. A contract for the matches left counts the results of
/// the matches the stint answers for, judged or not; the guard's pace keeps its own count of the
/// judged ones.
fn progress(league: &League, stint: &Stint, mandate: &SeasonMandate) -> MandateProgress {
    let table = league.sorted_standings();
    let index = table
        .iter()
        .position(|entry| entry.team_id == stint.club_id);
    let entry = index.map(|index| &table[index]);
    let (points, won, played) = match mandate.kind {
        MandateKind::FullEdition => {
            entry.map_or((0, 0, 0), |entry| (entry.points, entry.won, entry.played))
        }
        MandateKind::Remaining => {
            let answered = crate::board_expectations::results_answered_for(league, stint);
            (answered.points, answered.won, answered.played)
        }
    };
    MandateProgress {
        place: index.map(|index| index as u32 + 1),
        clubs: table.len() as u32,
        points,
        won,
        played,
        remaining: mandate.games.saturating_sub(played),
    }
}

/// What the board built its request for `mandate` from, as the mandate kept it at issue. A mandate
/// saved before the board kept it is explained not at all rather than wrongly: its forecast may
/// have been rescored since (a settlement, a new model), and a contract for the matches left was
/// built from a share of it that cannot be told after the fact.
fn basis(mandate: &SeasonMandate) -> Option<ExpectationBasis> {
    let built_from = mandate.request_basis?;
    Some(ExpectationBasis {
        ovr_rank: built_from.ovr_rank,
        clubs: built_from.clubs,
        squad_points: built_from.squad_points,
        last_season_points: built_from.form_points,
        season_limit_points: built_from.season_limit_points,
        ambition: mandate
            .ambition
            .iter()
            .map(|contribution| AmbitionView {
                factor: ambition_factor(contribution.factor),
                points: contribution.points,
            })
            .collect(),
    })
}

fn ambition_factor(factor: AmbitionFactor) -> AmbitionFactorView {
    match factor {
        AmbitionFactor::RecentFinishes => AmbitionFactorView::RecentFinishes,
        AmbitionFactor::Honours => AmbitionFactorView::Honours,
        AmbitionFactor::Resources => AmbitionFactorView::Resources,
        AmbitionFactor::Staff => AmbitionFactorView::Staff,
        AmbitionFactor::Reputation => AmbitionFactorView::Reputation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{club_in_442, game_with_user_at_user};
    use chrono::{TimeZone, Utc};
    use domain::board::{
        AmbitionContribution, BoardPressure, ClubEditionForecast, MandateKind, RequestBasis,
        SeasonMandate,
    };
    use domain::league::{ExpectedPoints, FixtureStatus, MatchResult};

    /// The user in charge of "a" since 1 July 2026, on an open stint, in a league of "a" and "b"
    /// whose double round robin is unplayed; the board's mandate for "a" over the edition is 1st or
    /// 4 points from 2 matches, asking for 4.5, set from a forecast ranking "a" 1st of 2.
    fn season_ahead() -> Game {
        let teams = ["user", "a", "b"].into_iter().map(club_in_442).collect();
        let mut game = game_with_user_at_user(teams, Vec::new());
        game.manager.hire("a".to_string());
        let user_id = game.manager.id.clone();
        crate::board_state::open_stint(&mut game, &user_id, "a", "2026-07-01");
        let start = Utc.with_ymd_and_hms(2026, 9, 12, 12, 0, 0).unwrap();
        let league = crate::schedule::generate_league(
            "Test League",
            2026,
            &["a".to_string(), "b".to_string()],
            start.into(),
        );
        game.board.mandates.push(SeasonMandate {
            club_id: "a".into(),
            competition_id: league.id.clone(),
            season: 2026,
            kind: MandateKind::FullEdition,
            position_target: Some(1),
            points_floor: 4,
            requested_points: 4.5,
            games: 2,
            expected_wins: 1,
            ambition: vec![AmbitionContribution {
                factor: domain::board::AmbitionFactor::Honours,
                points: 0.5,
            }],
            request_basis: Some(RequestBasis {
                ovr_rank: 1,
                clubs: 2,
                squad_points: 3.5,
                form_points: 0.5,
                season_limit_points: 0.0,
            }),
            ..SeasonMandate::default()
        });
        game.board.forecasts.push(ClubEditionForecast {
            club_id: "a".into(),
            competition_id: league.id.clone(),
            season: 2026,
            ovr_rank: 1,
            clubs: 2,
            games: 2,
            ovr_points: 3.5,
            residual_points: 0.5,
            ..ClubEditionForecast::default()
        });
        game.competitions.push(league);
        game
    }

    /// Plays the league's first fixture as a 1-0 win for "a", expected to bring "a" 1.5 points
    /// and judged for the user's stint.
    fn a_wins_the_first_match(game: &mut Game) {
        let stint_id = game.board.stints[0].id;
        let league = game.competitions.last_mut().unwrap();
        let fixture = &mut league.fixtures[0];
        let a_at_home = fixture.home_team_id == "a";
        fixture.status = FixtureStatus::Completed;
        fixture.result = Some(MatchResult {
            home_goals: u8::from(a_at_home),
            away_goals: u8::from(!a_at_home),
            expected_points: Some(ExpectedPoints {
                home: 1.5,
                away: 1.5,
                home_stint: a_at_home.then_some(stint_id),
                away_stint: (!a_at_home).then_some(stint_id),
            }),
            ..MatchResult::default()
        });
        for entry in &mut league.standings {
            entry.played = 1;
            entry.won = u32::from(entry.team_id == "a");
            entry.points = if entry.team_id == "a" { 3 } else { 0 };
        }
    }

    /// Given the user's edition one match in, won where 1.5 points were expected
    /// When the board's expectation is read
    /// Then it is the mandate as issued, the table's place and points, and the guard's own reading:
    ///      3 earned against a line of 1.5 less half the tolerance of 0.5, which 2 points reach, so
    ///      on course
    #[test]
    fn the_view_is_the_mandate_the_table_and_the_guards_reading() {
        let mut game = season_ahead();
        a_wins_the_first_match(&mut game);

        let view = board_expectation(&game).expect("the user has a mandate");

        assert!(view.in_play);
        assert_eq!(view.scope, MandateScope::FullEdition);
        assert_eq!(
            (view.position_target, view.points_floor, view.games),
            (Some(1), 4, 2)
        );
        assert_eq!(
            view.progress,
            MandateProgress {
                place: Some(1),
                clubs: 2,
                points: 3,
                won: 1,
                played: 1,
                remaining: 1,
            }
        );
        assert_eq!((view.pace.judged, view.pace.earned), (1, 3));
        assert_eq!(view.pace.line, 1.25);
        assert_eq!(view.pace.on_course_from, 2);
        assert!(view.pace.on_course);
    }

    /// Given the user's edition one match in, drawn
    /// When the board's expectation is read
    /// Then the match counts as played and brings a point, but it is no win
    #[test]
    fn a_draw_in_the_table_is_not_counted_as_a_win() {
        let mut game = season_ahead();
        let league = game.competitions.last_mut().unwrap();
        for entry in &mut league.standings {
            entry.played = 1;
            entry.drawn = 1;
            entry.points = 1;
        }

        let progress = board_expectation(&game)
            .expect("the user has a mandate")
            .progress;

        assert_eq!((progress.points, progress.won, progress.played), (1, 0, 1));
    }

    /// Given the same edition before its first match
    /// When the board's expectation is read
    /// Then the mandate is shown ahead of the season, not in play, with nothing judged
    #[test]
    fn before_the_first_match_the_coming_mandate_is_shown_with_nothing_judged() {
        let game = season_ahead();

        let view = board_expectation(&game).expect("the coming mandate is shown");

        assert!(!view.in_play);
        assert_eq!(view.pace.judged, 0);
        assert_eq!(view.progress.remaining, 2);
    }

    /// Given the user took over mid-edition on a contract for the matches left, of 3 points from
    ///       2 matches, after the club had lost the first match under someone else
    /// When the board's expectation is read
    /// Then it counts only the matches the user answers for: no points, no wins, none played, both left
    #[test]
    fn a_contract_for_the_matches_left_counts_only_the_users_matches() {
        let mut game = season_ahead();
        let league = game.competitions.last_mut().unwrap();
        let fixture = &mut league.fixtures[0];
        fixture.status = FixtureStatus::Completed;
        fixture.result = Some(MatchResult {
            home_goals: u8::from(fixture.home_team_id != "a"),
            away_goals: u8::from(fixture.home_team_id == "a"),
            ..MatchResult::default()
        });
        let first_match = fixture.date.clone();
        let competition_id = league.id.clone();
        for entry in &mut league.standings {
            entry.played = 1;
            entry.points = if entry.team_id == "b" { 3 } else { 0 };
        }
        let stint = &mut game.board.stints[0];
        stint.started_on = first_match.get(..10).unwrap_or(&first_match).to_string();
        stint.opened_after_the_days_matches = true;
        let stint_id = stint.id;
        game.board.mandates.push(SeasonMandate {
            club_id: "a".into(),
            competition_id,
            season: 2026,
            kind: MandateKind::Remaining,
            stint_id: Some(stint_id),
            points_floor: 3,
            requested_points: 3.5,
            games: 1,
            ..SeasonMandate::default()
        });

        let view = board_expectation(&game).expect("the user has a contract");

        assert_eq!(view.scope, MandateScope::MatchesLeft);
        assert_eq!(view.position_target, None);
        assert_eq!(
            (
                view.progress.points,
                view.progress.won,
                view.progress.played,
                view.progress.remaining
            ),
            (0, 0, 0, 1)
        );
        assert_eq!(view.progress.place, Some(2));
    }

    /// The user's club "a" in a league of "a", "b" and "c" (four league matches each), taken over
    /// on the day of its first match after the predecessor lost it, on a contract for the 3 left
    /// asking for 4.5 points. Returns the game and the indices of "a"'s fixtures, by date.
    fn taken_over_after_a_loss() -> (Game, Vec<usize>) {
        let teams = ["user", "a", "b", "c"]
            .into_iter()
            .map(club_in_442)
            .collect();
        let mut game = game_with_user_at_user(teams, Vec::new());
        game.manager.hire("a".to_string());
        let user_id = game.manager.id.clone();
        crate::board_state::open_stint(&mut game, &user_id, "a", "2026-07-01");
        let start = Utc.with_ymd_and_hms(2026, 9, 12, 12, 0, 0).unwrap();
        let mut league = crate::schedule::generate_league(
            "Test League",
            2026,
            &["a".to_string(), "b".to_string(), "c".to_string()],
            start.into(),
        );
        let mut of_a: Vec<usize> = (0..league.fixtures.len())
            .filter(|&index| {
                let fixture = &league.fixtures[index];
                fixture.home_team_id == "a" || fixture.away_team_id == "a"
            })
            .collect();
        of_a.sort_by(|&left, &right| league.fixtures[left].date.cmp(&league.fixtures[right].date));
        let lost = &mut league.fixtures[of_a[0]];
        lost.status = FixtureStatus::Completed;
        lost.result = Some(MatchResult {
            home_goals: u8::from(lost.home_team_id != "a"),
            away_goals: u8::from(lost.home_team_id == "a"),
            ..MatchResult::default()
        });
        let first_match = lost.date.get(..10).unwrap_or(&lost.date).to_string();
        let stint = &mut game.board.stints[0];
        stint.started_on = first_match;
        stint.opened_after_the_days_matches = true;
        let stint_id = stint.id;
        game.board.mandates.push(SeasonMandate {
            club_id: "a".into(),
            competition_id: league.id.clone(),
            season: 2026,
            kind: MandateKind::Remaining,
            stint_id: Some(stint_id),
            points_floor: 4,
            requested_points: 4.5,
            games: 3,
            ..SeasonMandate::default()
        });
        game.competitions.push(league);
        (game, of_a)
    }

    /// Given a contract for the 3 matches left, and the first of them drawn 1-1
    /// When the board's expectation is read
    /// Then the match counts as played and brings a point, but it is no win
    #[test]
    fn a_draw_after_a_takeover_is_not_counted_as_a_win() {
        let (mut game, of_a) = taken_over_after_a_loss();
        let league = game.competitions.last_mut().unwrap();
        let drawn = &mut league.fixtures[of_a[1]];
        drawn.status = FixtureStatus::Completed;
        drawn.result = Some(MatchResult {
            home_goals: 1,
            away_goals: 1,
            ..MatchResult::default()
        });

        let progress = board_expectation(&game)
            .expect("the user has a contract")
            .progress;

        assert_eq!((progress.points, progress.won, progress.played), (1, 0, 1));
    }

    /// Given a contract for the 3 matches left, and the first of them won 1-0 with no kick-off
    ///       expectation (a club could not field eleven, so the board judged nothing)
    /// When the board's expectation is read
    /// Then the progress counts the win (3 points, 1 win from 1 played, 2 to play), while the guard's
    ///      pace still has nothing judged
    #[test]
    fn a_takeovers_unjudged_result_still_counts_as_played() {
        let (mut game, of_a) = taken_over_after_a_loss();
        let league = game.competitions.last_mut().unwrap();
        let won = &mut league.fixtures[of_a[1]];
        won.status = FixtureStatus::Completed;
        won.result = Some(MatchResult {
            home_goals: u8::from(won.home_team_id == "a"),
            away_goals: u8::from(won.home_team_id != "a"),
            expected_points: None,
            ..MatchResult::default()
        });

        let view = board_expectation(&game).expect("the user has a contract");

        assert_eq!(view.scope, MandateScope::MatchesLeft);
        assert_eq!(
            (
                view.progress.points,
                view.progress.won,
                view.progress.played,
                view.progress.remaining
            ),
            (3, 1, 1, 2)
        );
        assert_eq!(view.pace.judged, 0);
    }

    /// Given the same edition and the basis and ambition the mandate kept when it was issued
    /// When the board's expectation is read
    /// Then the basis is the kept rank, squad points and last season's, and each ambition factor
    #[test]
    fn the_basis_is_what_the_mandate_kept_at_issue() {
        let game = season_ahead();

        let basis = board_expectation(&game)
            .unwrap()
            .basis
            .expect("a kept basis");

        assert_eq!((basis.ovr_rank, basis.clubs), (1, 2));
        assert_eq!((basis.squad_points, basis.last_season_points), (3.5, 0.5));
        assert_eq!(basis.season_limit_points, 0.0);
        assert_eq!(
            basis.ambition,
            vec![AmbitionView {
                factor: AmbitionFactorView::Honours,
                points: 0.5,
            }]
        );
    }

    /// Given the same edition, its forecast rescored after the mandate was issued (a settlement or
    ///       a new model): 2nd now, worth 5 and 1.5
    /// When the board's expectation is read
    /// Then the basis is still what built the request: 1st, worth 3.5 and 0.5
    #[test]
    fn a_rescored_forecast_leaves_the_basis_as_issued() {
        let mut game = season_ahead();
        let forecast = game.board.forecasts.last_mut().unwrap();
        forecast.ovr_rank = 2;
        forecast.ovr_points = 5.0;
        forecast.residual_points = 1.5;

        let basis = board_expectation(&game)
            .unwrap()
            .basis
            .expect("a kept basis");

        assert_eq!((basis.ovr_rank, basis.clubs), (1, 2));
        assert_eq!((basis.squad_points, basis.last_season_points), (3.5, 0.5));
    }

    /// Given a mandate for the edition saved before the board kept what built its request, and
    ///       the club's forecast of the edition
    /// When the board's expectation is read
    /// Then there is no basis: the forecast may have been rescored since, and would then explain
    ///      a request it did not build
    #[test]
    fn an_older_edition_mandate_without_its_basis_explains_nothing() {
        let mut game = season_ahead();
        game.board.mandates.last_mut().unwrap().request_basis = None;

        assert_eq!(board_expectation(&game).unwrap().basis, None);
    }

    /// Given a contract for the 3 matches left, built from 2nd of 3, 2.25 squad points, 0.25 of
    ///       last season's form, 0.5 of ambition and 0.5 taken off to hold it within those matches,
    ///       while the club's forecast for the whole edition is 1st, worth 7 and 1
    /// When the board's expectation is read
    /// Then the basis is what built the contract's request, the hold among it, not the edition's
    ///      forecast
    #[test]
    fn a_takeover_contracts_basis_is_what_built_its_request() {
        let (mut game, _) = taken_over_after_a_loss();
        let competition_id = game.competitions.last().unwrap().id.clone();
        let contract = game.board.mandates.last_mut().unwrap();
        contract.request_basis = Some(RequestBasis {
            ovr_rank: 2,
            clubs: 3,
            squad_points: 2.25,
            form_points: 0.25,
            season_limit_points: -0.5,
        });
        contract.ambition = vec![AmbitionContribution {
            factor: domain::board::AmbitionFactor::Staff,
            points: 0.5,
        }];
        game.board.forecasts.push(ClubEditionForecast {
            club_id: "a".into(),
            competition_id,
            season: 2026,
            ovr_rank: 1,
            clubs: 3,
            games: 4,
            ovr_points: 7.0,
            residual_points: 1.0,
            ..ClubEditionForecast::default()
        });

        let basis = board_expectation(&game)
            .unwrap()
            .basis
            .expect("a kept basis");

        assert_eq!((basis.ovr_rank, basis.clubs), (2, 3));
        assert_eq!((basis.squad_points, basis.last_season_points), (2.25, 0.25));
        assert_eq!(basis.season_limit_points, -0.5);
        assert_eq!(
            basis.ambition,
            vec![AmbitionView {
                factor: AmbitionFactorView::Staff,
                points: 0.5,
            }]
        );
    }

    /// Given a contract for the matches left saved before the board kept what built its request,
    ///       and the club's forecast for the whole edition
    /// When the board's expectation is read
    /// Then there is no basis: the edition's forecast would not add up to the contract's request
    #[test]
    fn an_older_takeover_contract_without_its_basis_explains_nothing() {
        let (mut game, _) = taken_over_after_a_loss();
        let competition_id = game.competitions.last().unwrap().id.clone();
        game.board.forecasts.push(ClubEditionForecast {
            club_id: "a".into(),
            competition_id,
            season: 2026,
            ovr_rank: 2,
            clubs: 3,
            games: 4,
            ovr_points: 7.0,
            residual_points: 1.0,
            ..ClubEditionForecast::default()
        });

        assert_eq!(board_expectation(&game).unwrap().basis, None);
    }

    /// Given a stint whose board fell 12 from results and 12 from finances since it was last
    ///       satisfied
    /// When the board's expectation is read
    /// Then it carries the record and the cause the letters name: both
    #[test]
    fn the_pressure_and_its_cause_are_the_letters_own() {
        let mut game = season_ahead();
        game.board.stints[0].pressure = BoardPressure {
            results: -12,
            finance: -12,
            review: 0,
            drift: 0,
        };

        let pressure = board_expectation(&game).unwrap().pressure;

        assert_eq!((pressure.results, pressure.finance), (-12, -12));
        assert_eq!(pressure.cause, WarningCause::Both);
    }

    /// Given the user out of work
    /// When the board's expectation is read
    /// Then there is none
    #[test]
    fn there_is_no_expectation_without_a_club() {
        let mut unemployed = season_ahead();
        unemployed.manager.team_id = None;

        assert_eq!(board_expectation(&unemployed), None);
    }

    /// Given the user at a club the board set no mandate
    /// When the board's expectation is read
    /// Then there is none
    #[test]
    fn there_is_no_expectation_without_a_mandate() {
        let mut unmandated = season_ahead();
        unmandated.board.mandates.clear();

        assert_eq!(board_expectation(&unmandated), None);
    }
}
