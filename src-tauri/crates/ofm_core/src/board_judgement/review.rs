//! The board's season review (#1514): once per stint and league edition, on the day the edition
//! completes, the board measures the season against its mandate. A mandate is one demand, met by
//! the place or by the points; a near miss is neither praised nor held against the manager; a miss
//! costs in proportion to the points short. One rule for the user and every AI manager.

use crate::game::Game;
use domain::board::{
    EditionReview, MandateKind, PressureCause, ReviewVerdict, SeasonMandate, Stint,
};
use domain::league::{CompetitionType, League};

/// What a met mandate lifts the board by over a whole season's league matches.
const MET_CHANGE: f64 = 15.0;
/// The most a missed mandate costs over a whole season's league matches.
const MOST_LOST: f64 = 15.0;
/// What each league point short of the floor costs. Position weighs most (#1514): a club that
/// misses its place by three or more and its points too loses this much for every point.
const LOST_PER_POINT_SHORT: f64 = 1.5;
/// Places under its target a club may finish, still clear of the drop, for a near miss.
const NEAR_MISS_PLACES: u32 = 2;

/// Reviews every open stint of every league edition that has completed and that the board has not
/// yet reviewed it for. Run in the day's tail, after the day's matches and before the board
/// decides on its managers, so the review is what that decision reads.
pub(crate) fn review_completed_editions(game: &mut Game) {
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    let relegation = crate::board_expectations::RelegationPlaces::new(&game.competitions);
    let due: Vec<(u64, EditionReview)> = league_editions(game)
        .filter(|league| crate::end_of_season::is_league_complete(league))
        .flat_map(|league| {
            game.board
                .stints
                .iter()
                .filter(|stint| stint.ended_on.is_none() && !reviewed(stint, league))
                .filter_map(|stint| review_of(game, league, stint, &today, &relegation))
                .collect::<Vec<_>>()
        })
        .collect();
    for (stint_id, review) in due {
        let change = review.change;
        let met = review.verdict == ReviewVerdict::Met;
        super::matches::judge_board(game, stint_id, PressureCause::Review, |satisfaction| {
            let moved = super::matches::moved(satisfaction, change);
            // A met mandate leaves the board satisfied: it lifts a warning a slow start drew.
            if met {
                moved.max(crate::firing::SATISFIED_FROM)
            } else {
                moved
            }
        });
        if let Some(stint) = game
            .board
            .stints
            .iter_mut()
            .find(|stint| stint.id == stint_id)
        {
            stint.reviews.push(review);
        }
    }
}

/// The league editions in play: the competitions, or the one league of a save from before them.
fn league_editions(game: &Game) -> impl Iterator<Item = &League> {
    let legacy = game
        .competitions
        .is_empty()
        .then_some(game.league.as_ref())
        .flatten();
    game.competitions
        .iter()
        .chain(legacy)
        .filter(|league| league.kind == CompetitionType::League)
}

fn reviewed(stint: &Stint, league: &League) -> bool {
    stint
        .reviews
        .iter()
        .any(|review| review.competition_id == league.id && review.season == league.season)
}

/// The review of `stint` over `league`'s completed edition, or `None` when the stint answers to no
/// mandate there: its club is not in the league, it was appointed after the last match, or the
/// board set none.
fn review_of(
    game: &Game,
    league: &League,
    stint: &Stint,
    today: &str,
    relegation: &crate::board_expectations::RelegationPlaces<'_>,
) -> Option<(u64, EditionReview)> {
    if !Game::club_takes_part_in(league, &stint.club_id) {
        return None;
    }
    let mandate = crate::board_expectations::stint_mandate_for_edition(game, league, stint)?;
    let (finish, points) = match mandate.kind {
        MandateKind::FullEdition => {
            let standings = league.sorted_standings();
            let position = standings
                .iter()
                .position(|standing| standing.team_id == stint.club_id)?;
            (Some(position as u32 + 1), standings[position].points)
        }
        MandateKind::Remaining => (
            None,
            crate::board_expectations::points_answered_for(league, stint),
        ),
    };
    let last_safe_place = crate::board_expectations::last_safe_place(
        crate::board_expectations::division_size(league) as u32,
        relegation.of(league),
    );
    let (verdict, points_short) = verdict(mandate, finish, points, last_safe_place);
    let share = season_share(league, mandate);
    Some((
        stint.id,
        EditionReview {
            competition_id: league.id.clone(),
            season: league.season,
            verdict,
            points_short,
            change: change_for(verdict, points_short, share),
            reviewed_on: today.to_string(),
        },
    ))
}

/// How the season at `finish` (`None` for a contract that asks for points only) with `points`
/// measures up to `mandate`, and the points it fell short of the floor by.
fn verdict(
    mandate: &SeasonMandate,
    finish: Option<u32>,
    points: u32,
    last_safe_place: u32,
) -> (ReviewVerdict, u32) {
    let place = mandate.position_target.zip(finish);
    let reached_the_place = place.is_some_and(|(target, finish)| finish <= target);
    if reached_the_place || points >= mandate.points_floor {
        return (ReviewVerdict::Met, 0);
    }
    let points_short = mandate.points_floor - points;
    // A club that went down did not nearly meet its mandate, however close the target was.
    let near_miss = place.is_some_and(|(target, finish)| {
        finish <= target + NEAR_MISS_PLACES && finish <= last_safe_place
    });
    if near_miss {
        (ReviewVerdict::NearMiss, points_short)
    } else {
        (ReviewVerdict::Missed, points_short)
    }
}

/// What a review moves the board by, for a mandate covering `share` of the club's league season.
fn change_for(verdict: ReviewVerdict, points_short: u32, share: f64) -> i32 {
    let whole_season = match verdict {
        ReviewVerdict::Met => MET_CHANGE,
        ReviewVerdict::NearMiss => 0.0,
        ReviewVerdict::Missed => -(LOST_PER_POINT_SHORT * f64::from(points_short))
            .round()
            .min(MOST_LOST),
    };
    (whole_season * share).round() as i32
}

/// The share of a season's swing that `mandate` carries: its matches over a full double round
/// robin of its league, at most the whole (the maintainer's ruling of 14 Dec). A single round robin
/// phase of a split season, or a contract for the matches left, moves the board by its share, so a
/// year of two phases swings it about as far as a year of one.
fn season_share(league: &League, mandate: &SeasonMandate) -> f64 {
    let clubs = crate::board_expectations::division_size(league) as u32;
    let double_round_robin = 2 * clubs.saturating_sub(1);
    if double_round_robin == 0 {
        return 1.0;
    }
    (f64::from(mandate.games) / f64::from(double_round_robin)).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{club_in_442, game_with_user_at_user};
    use chrono::{TimeZone, Utc};
    use domain::league::{FixtureStatus, MatchResult, StandingEntry};
    use domain::manager::Manager;

    fn mandate(place: Option<u32>, floor: u32) -> SeasonMandate {
        SeasonMandate {
            club_id: "a".into(),
            position_target: place,
            points_floor: floor,
            games: 38,
            ..SeasonMandate::default()
        }
    }

    /// Given a title mandate with a floor of 80 points, in a twenty-club league that keeps sixteen up
    /// When the season ends 2nd on 76 points
    /// Then it is a near miss, neutral: 2nd against a title target is not punished (#1514)
    #[test]
    fn second_against_a_title_target_is_a_near_miss() {
        let (verdict, short) = verdict(&mandate(Some(1), 80), Some(2), 76, 16);

        assert_eq!((verdict, short), (ReviewVerdict::NearMiss, 4));
        assert_eq!(change_for(verdict, short, 1.0), 0);
    }

    /// Given a mandate of 6th or 60 points
    /// When the season ends 9th on 61 points, and when it ends 6th on 40
    /// Then both meet it: the place or the points, either one
    #[test]
    fn the_place_or_the_points_meets_the_mandate() {
        assert_eq!(
            verdict(&mandate(Some(6), 60), Some(9), 61, 16),
            (ReviewVerdict::Met, 0)
        );
        assert_eq!(
            verdict(&mandate(Some(6), 60), Some(6), 40, 16),
            (ReviewVerdict::Met, 0)
        );
        assert_eq!(change_for(ReviewVerdict::Met, 0, 1.0), 15);
    }

    /// Given a mandate of 6th or 60 points
    /// When the season ends 9th, three places short, on 56 points
    /// Then it is missed, and costs 1.5 a point short: 6
    #[test]
    fn a_miss_costs_in_proportion_to_the_points_short() {
        let (verdict, short) = verdict(&mandate(Some(6), 60), Some(9), 56, 16);

        assert_eq!((verdict, short), (ReviewVerdict::Missed, 4));
        assert_eq!(change_for(verdict, short, 1.0), -6);
    }

    /// Given a mandate of 4th or 70 points
    /// When the season ends 15th on 40 points, thirty short
    /// Then the cost stops at 15
    #[test]
    fn a_miss_costs_no_more_than_fifteen() {
        let (verdict, short) = verdict(&mandate(Some(4), 70), Some(15), 40, 16);

        assert_eq!(change_for(verdict, short, 1.0), -15);
    }

    /// Given a mandate of 16th, the last place clear of the drop, or 42 points
    /// When the season ends 17th on 40 points, relegated
    /// Then it is a miss, not a near miss: a club that went down did not nearly meet its mandate
    #[test]
    fn a_relegated_club_did_not_nearly_meet_its_mandate() {
        let (verdict, short) = verdict(&mandate(Some(16), 42), Some(17), 40, 16);

        assert_eq!((verdict, short), (ReviewVerdict::Missed, 2));
        assert_eq!(change_for(verdict, short, 1.0), -3);
    }

    /// Given a contract for the matches left that asks for 20 points and no place
    /// When the run-in brings 19
    /// Then it is missed by the points alone: there is no place to nearly reach
    #[test]
    fn a_points_only_contract_has_no_near_miss() {
        let (verdict, short) = verdict(&mandate(None, 20), None, 19, 16);

        assert_eq!((verdict, short), (ReviewVerdict::Missed, 1));
        assert_eq!(change_for(verdict, short, 1.0), -2);
    }

    /// Given a league of four clubs, and mandates of 3 matches (a single round robin, as one phase
    ///       of a split season), 6 (a double round robin) and 9 (a triple)
    /// When the share of the season's swing each carries is read
    /// Then it is a half, the whole and the whole: the matches over a full double round robin,
    ///      never more than one season's swing
    #[test]
    fn a_mandate_carries_its_matches_over_a_double_round_robin() {
        let league = League::new(
            "league".into(),
            "League".into(),
            2026,
            &["a".into(), "b".into(), "c".into(), "d".into()],
        );
        let over = |games: u32| {
            season_share(
                &league,
                &SeasonMandate {
                    games,
                    ..SeasonMandate::default()
                },
            )
        };

        assert_eq!((over(3), over(6), over(9)), (0.5, 1.0, 1.0));
    }

    /// Given a mandate that covers half the club's league season, one phase of a split season
    /// When it is met, and when it is missed by ten points
    /// Then the board moves by half: +8 and −8, so a year of two phases swings it as far as a year
    ///      of one
    #[test]
    fn a_phase_moves_the_board_by_its_share_of_the_season() {
        assert_eq!(change_for(ReviewVerdict::Met, 0, 0.5), 8);
        assert_eq!(change_for(ReviewVerdict::Missed, 10, 0.5), -8);
    }

    /// The user in charge of "a" and an AI manager in charge of "b", both boards at `satisfaction`,
    /// on stints open since 1 July 2026; one league of the two whose double round robin "a" won
    /// both matches of and is complete; mandates of `a_mandate` for "a" and 2nd or 0 points for "b".
    fn finished_season(satisfaction: u8, a_mandate: SeasonMandate) -> Game {
        let teams = ["user", "a", "b"].into_iter().map(club_in_442).collect();
        let mut game = game_with_user_at_user(teams, Vec::new());
        game.manager.hire("a".to_string());
        game.manager.satisfaction = satisfaction;
        let mut rival = Manager::new(
            "rival".into(),
            "Rival".into(),
            "Manager".into(),
            "1975-01-01".into(),
            "England".into(),
        );
        rival.hire("b".to_string());
        rival.satisfaction = satisfaction;
        game.managers.push(rival);
        let user_id = game.manager.id.clone();
        for team in &mut game.teams {
            team.manager_id = match team.id.as_str() {
                "a" => Some(user_id.clone()),
                "b" => Some("rival".to_string()),
                _ => team.manager_id.clone(),
            };
        }
        let start = Utc.with_ymd_and_hms(2026, 9, 12, 12, 0, 0).unwrap();
        let mut league = crate::schedule::generate_league(
            "Test League",
            2026,
            &["a".to_string(), "b".to_string()],
            start.into(),
        );
        for fixture in &mut league.fixtures {
            let a_at_home = fixture.home_team_id == "a";
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(MatchResult {
                home_goals: u8::from(a_at_home),
                away_goals: u8::from(!a_at_home),
                ..MatchResult::default()
            });
        }
        let standing = |club: &str, won: u32| StandingEntry {
            played: 2,
            won,
            lost: 2 - won,
            points: 3 * won,
            ..StandingEntry::new(club.to_string())
        };
        league.standings = vec![standing("a", 2), standing("b", 0)];
        let edition = |club: &str, place: Option<u32>, floor: u32| SeasonMandate {
            club_id: club.into(),
            competition_id: league.id.clone(),
            season: 2026,
            kind: MandateKind::FullEdition,
            position_target: place,
            points_floor: floor,
            games: 2,
            ..SeasonMandate::default()
        };
        game.board.mandates = vec![
            SeasonMandate {
                competition_id: league.id.clone(),
                season: 2026,
                kind: MandateKind::FullEdition,
                games: 2,
                ..a_mandate
            },
            edition("b", Some(2), 0),
        ];
        game.league = Some(league);
        crate::board_state::open_stint(&mut game, &user_id, "a", "2026-07-01");
        crate::board_state::open_stint(&mut game, "rival", "b", "2026-07-01");
        game
    }

    fn rival_satisfaction(game: &Game) -> u8 {
        game.managers
            .iter()
            .find(|manager| manager.id == "rival")
            .unwrap()
            .satisfaction
    }

    fn reviews_of(game: &Game, club_id: &str) -> Vec<EditionReview> {
        game.board
            .stints
            .iter()
            .find(|stint| stint.club_id == club_id)
            .unwrap()
            .reviews
            .clone()
    }

    /// Given a completed edition the user's "a" won, against a mandate of 1st or 6 points, the
    ///       user's board at 20, and the AI's "b", 2nd against a mandate of 2nd, its board at 20
    /// When the board reviews the completed editions
    /// Then both mandates are met: each board gains 15 and is lifted to 50, and each stint records
    ///      its review of the edition
    #[test]
    fn a_met_mandate_lifts_the_user_and_the_ai_board_to_satisfied() {
        let mut game = finished_season(20, mandate(Some(1), 6));

        review_completed_editions(&mut game);

        assert_eq!(game.manager.satisfaction, 50);
        assert_eq!(rival_satisfaction(&game), 50);
        let review = &reviews_of(&game, "a")[0];
        assert_eq!(review.verdict, ReviewVerdict::Met);
        assert_eq!(review.change, 15);
        assert_eq!(review.season, 2026);
        assert_eq!(reviews_of(&game, "b")[0].verdict, ReviewVerdict::Met);
    }

    /// Given a completed edition in which the user's "a" took 6 points against a points-only
    ///       mandate of 10, both boards at 40, and the AI's "b" 2nd against a mandate of 2nd
    /// When the board reviews it
    /// Then the user's miss is recorded under the review, 6 down to 34; the AI manager's met
    ///      mandate leaves its board satisfied, so its record is cleared
    #[test]
    fn a_review_is_recorded_under_the_review() {
        let mut game = finished_season(40, mandate(None, 10));
        for stint in &mut game.board.stints {
            stint.pressure.results = -10;
        }

        review_completed_editions(&mut game);

        assert_eq!(game.manager.satisfaction, 34);
        let record = |club: &str| {
            game.board
                .stints
                .iter()
                .find(|stint| stint.club_id == club)
                .unwrap()
                .pressure
        };
        assert_eq!((record("a").results, record("a").review), (-10, -6));
        assert_eq!(record("b"), domain::board::BoardPressure::default());
    }

    /// Given the same completed edition, both boards at 60
    /// When the board reviews it
    /// Then each gains 15, to 75: the floor of 50 only lifts a board below it
    #[test]
    fn a_met_mandate_adds_fifteen_to_a_satisfied_board() {
        let mut game = finished_season(60, mandate(Some(1), 6));

        review_completed_editions(&mut game);

        assert_eq!(game.manager.satisfaction, 75);
        assert_eq!(rival_satisfaction(&game), 75);
    }

    /// Given a completed edition reviewed once
    /// When the board reviews the completed editions again, as the next day's pass does
    /// Then nothing changes: one review per stint and edition
    #[test]
    fn an_edition_is_reviewed_once() {
        let mut game = finished_season(60, mandate(Some(1), 6));
        review_completed_editions(&mut game);

        review_completed_editions(&mut game);

        assert_eq!(game.manager.satisfaction, 75);
        assert_eq!(reviews_of(&game, "a").len(), 1);
    }

    /// Given a completed edition, and the user appointed at "a" after its last match
    /// When the board reviews it
    /// Then the user's board is not moved and no review is written: the season was not theirs
    #[test]
    fn a_manager_appointed_after_the_last_match_is_not_reviewed() {
        let mut game = finished_season(40, mandate(Some(1), 6));
        game.board.stints[0].started_on = "2027-06-01".into();

        review_completed_editions(&mut game);

        assert_eq!(game.manager.satisfaction, 40);
        assert!(reviews_of(&game, "a").is_empty());
    }

    /// Given an edition with one match still to play
    /// When the board reviews the completed editions
    /// Then it waits: no review until the edition is complete
    #[test]
    fn an_edition_still_being_played_is_not_reviewed() {
        let mut game = finished_season(40, mandate(Some(1), 6));
        let league = game.league.as_mut().unwrap();
        league.fixtures[1].status = FixtureStatus::Scheduled;
        league.fixtures[1].result = None;

        review_completed_editions(&mut game);

        assert_eq!(game.manager.satisfaction, 40);
        assert!(reviews_of(&game, "a").is_empty());
    }

    /// Given a manager who took over "a" after its first match with a contract of 4 points from
    ///       the one match left, which "a" won (3 points), against the club's 6 for the edition
    /// When the board reviews the edition
    /// Then the contract is missed by a point: it is measured on the stint's own matches, not the
    ///      club's table, and costs 1.5 rounded, over half the season: −1
    #[test]
    fn a_contract_is_reviewed_on_the_stints_own_matches() {
        let mut game = finished_season(40, mandate(Some(1), 6));
        let first_match = game.league.as_ref().unwrap().fixtures[0].date[..10].to_string();
        let second_match = game.league.as_ref().unwrap().fixtures[1].date[..10].to_string();
        assert!(first_match < second_match);
        let stint = game.board.stints[0].id;
        game.board.stints[0].started_on = second_match;
        let edition = game.board.mandates[0].clone();
        game.board.mandates.push(SeasonMandate {
            kind: MandateKind::Remaining,
            stint_id: Some(stint),
            position_target: None,
            points_floor: 4,
            games: 1,
            ..edition
        });

        review_completed_editions(&mut game);

        let review = &reviews_of(&game, "a")[0];
        assert_eq!(review.verdict, ReviewVerdict::Missed);
        assert_eq!(review.points_short, 1);
        assert_eq!(review.change, -1);
        assert_eq!(game.manager.satisfaction, 39);
    }
}
