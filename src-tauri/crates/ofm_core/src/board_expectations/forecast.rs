//! Issuing a forecast for each rated club of each domestic league edition, and closing it with
//! the real result.

use std::collections::{HashMap, HashSet};

use crate::club_rating::{Availability, club_ovr};
use crate::end_of_season::{has_full_schedule, is_league_complete, season_has_started};
use crate::game::Game;
use crate::slices::teams::league_member_ids;
use crate::world::ladder::is_ladder_table;
use domain::board::{BoardState, ClubEditionForecast};
use domain::league::League;

use super::outcomes::{MODEL_VERSION, expected_points};

/// How much of what a club did beyond its rating last season is carried into this one, as a share
/// of last season's per-game gap. One half: a season over- or under-performed is part luck.
const RESIDUAL_CARRY: f64 = 0.5;

/// A club's side of one edition's fixtures: the points its Club OVR expects from them.
#[derive(Default)]
struct ClubSchedule {
    games: u32,
    points: f64,
}

/// Issues the forecasts of every domestic league edition that has its fixtures and none yet, and
/// the forecast of each club of an edition under way that has none and is rated now.
///
/// A club that cannot field eleven is unrated and gets none until it can: a squad emptied by
/// expiring contracts on the day its edition is issued, refilled later, still gets its forecast,
/// and the rest of the edition keeps the ones it was issued. Run daily: an edition whose fixtures
/// are not scheduled yet is picked up the day they are, and one already under way is forecast
/// `partial`. Keeps only each club's current and previous edition.
pub(crate) fn issue_missing_forecasts(game: &mut Game) {
    let mut forecast_clubs: HashMap<(&str, u32), HashSet<&str>> = HashMap::new();
    for forecast in &game.board.forecasts {
        forecast_clubs
            .entry((forecast.competition_id.as_str(), forecast.season))
            .or_default()
            .insert(forecast.club_id.as_str());
    }
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    let issued: Vec<ClubEditionForecast> = game
        .competitions
        .iter()
        .filter(|league| is_ladder_table(league))
        .filter(|league| has_full_schedule(league))
        // An edition that is over has no season left to forecast, whether it has forecasts or not.
        .filter(|league| !is_league_complete(league))
        .flat_map(
            |league| match forecast_clubs.get(&(league.id.as_str(), league.season)) {
                None => edition_forecasts(game, league, &today),
                Some(clubs) => late_forecasts(game, league, clubs, &today),
            },
        )
        .collect();
    if issued.is_empty() {
        return;
    }
    game.board.forecasts.extend(issued);
    keep_current_and_previous_editions(&mut game.board);
}

/// Drops every forecast not yet closed and issues the forecasts again, for a path that
/// regenerates editions in place (the clock set back to a club's season start). Closed forecasts
/// stay: the next forecast of their club reads them.
pub(crate) fn reissue_open_forecasts(game: &mut Game) {
    game.board
        .forecasts
        .retain(|forecast| forecast.actual_points.is_some());
    issue_missing_forecasts(game);
}

/// The forecasts of one edition, one per rated club.
fn edition_forecasts(game: &Game, league: &League, today: &str) -> Vec<ClubEditionForecast> {
    let rated: Vec<(&str, f64)> = league_member_ids(league)
        .into_iter()
        .filter_map(|club_id| {
            club_ovr(game, club_id, Availability::FullStrength).map(|ovr| (club_id, ovr))
        })
        .collect();
    forecasts_among(game, league, rated, |_| true, today)
}

/// The forecasts of the clubs of an edition under way that have none and are rated now. Each is
/// ranked and scheduled among the ratings the edition's other forecasts were issued with, which
/// stay as they are.
fn late_forecasts(
    game: &Game,
    league: &League,
    forecast_clubs: &HashSet<&str>,
    today: &str,
) -> Vec<ClubEditionForecast> {
    let newly_rated: Vec<(&str, f64)> = league_member_ids(league)
        .into_iter()
        .filter(|club_id| !forecast_clubs.contains(club_id))
        .filter_map(|club_id| {
            club_ovr(game, club_id, Availability::FullStrength).map(|ovr| (club_id, ovr))
        })
        .collect();
    if newly_rated.is_empty() {
        return Vec::new();
    }
    let late: HashSet<&str> = newly_rated.iter().map(|(club_id, _)| *club_id).collect();
    let rated: Vec<(&str, f64)> = game
        .board
        .forecasts
        .iter()
        .filter(|forecast| forecast.competition_id == league.id && forecast.season == league.season)
        .map(|forecast| (forecast.club_id.as_str(), forecast.club_ovr))
        .chain(newly_rated)
        .collect();
    forecasts_among(game, league, rated, |club_id| late.contains(club_id), today)
}

/// The forecasts of the clubs of `rated` that `wanted` picks, each ranked and scheduled among all
/// of `rated`.
fn forecasts_among(
    game: &Game,
    league: &League,
    mut rated: Vec<(&str, f64)>,
    wanted: impl Fn(&str) -> bool,
    today: &str,
) -> Vec<ClubEditionForecast> {
    if rated.is_empty() {
        return Vec::new();
    }
    // Strongest first; level clubs by id, so the rank never depends on the order of the list.
    rated.sort_by(|left, right| right.1.total_cmp(&left.1).then_with(|| left.0.cmp(right.0)));
    let schedules = club_schedules(league, &rated);
    let partial = season_has_started(league);
    let clubs = rated.len() as u32;

    rated
        .iter()
        .enumerate()
        .filter(|(_, (club_id, _))| wanted(club_id))
        .map(|(position, (club_id, ovr))| {
            let schedule = schedules.get(club_id);
            let games = schedule.map_or(0, |schedule| schedule.games);
            ClubEditionForecast {
                club_id: (*club_id).to_string(),
                competition_id: league.id.clone(),
                season: league.season,
                model_version: MODEL_VERSION,
                issued_on: today.to_string(),
                club_ovr: *ovr,
                ovr_rank: position as u32 + 1,
                clubs,
                games,
                ovr_points: schedule.map_or(0.0, |schedule| schedule.points),
                residual_points: f64::from(games)
                    * RESIDUAL_CARRY
                    * last_seasons_overperformance(&game.board, club_id, league),
                partial,
                actual_points: None,
                actual_games: None,
            }
        })
        .collect()
}

/// The points each rated club's league fixtures are worth to it, home and away as scheduled.
///
/// A fixture against a club that is not rated is played against an average one: the mean Club OVR
/// of the edition's rated clubs. Writing it off would leave the rated side with fewer games than
/// the table says it plays. The mean is summed in `rated`'s order, which is fixed, so it is the
/// same to the last bit every time: a map's order changes from one run to the next.
fn club_schedules<'a>(
    league: &'a League,
    rated: &[(&'a str, f64)],
) -> HashMap<&'a str, ClubSchedule> {
    let mean_ovr = rated.iter().map(|(_, ovr)| ovr).sum::<f64>() / rated.len() as f64;
    let ovr_by_club: HashMap<&str, f64> = rated.iter().copied().collect();
    let ovr_of = |club_id: &str| ovr_by_club.get(club_id).copied().unwrap_or(mean_ovr);
    let mut schedules: HashMap<&str, ClubSchedule> = HashMap::new();
    for fixture in league
        .fixtures
        .iter()
        .filter(|fixture| fixture.counts_for_league_standings())
    {
        let (home_points, away_points) =
            expected_points(ovr_of(&fixture.home_team_id), ovr_of(&fixture.away_team_id));
        for (club_id, points) in [
            (fixture.home_team_id.as_str(), home_points),
            (fixture.away_team_id.as_str(), away_points),
        ] {
            if ovr_by_club.contains_key(club_id) {
                let schedule = schedules.entry(club_id).or_default();
                schedule.games += 1;
                schedule.points += points;
            }
        }
    }
    schedules
}

/// Points per game the club took beyond its Club OVR's forecast in the same competition the
/// season before, or 0 when there is nothing to carry: no such edition (a club that was promoted
/// or relegated is in a different competition, so it starts afresh), one not yet closed, or one
/// forecast mid-season, whose points the rating never saw the start of.
fn last_seasons_overperformance(board: &BoardState, club_id: &str, league: &League) -> f64 {
    let Some(previous_season) = league.season.checked_sub(1) else {
        return 0.0;
    };
    board
        .forecasts
        .iter()
        .find(|forecast| {
            forecast.club_id == club_id
                && forecast.competition_id == league.id
                && forecast.season == previous_season
        })
        .filter(|forecast| !forecast.partial)
        .and_then(|forecast| {
            let (points, games) = forecast.actual_points.zip(forecast.actual_games)?;
            (games > 0).then(|| (f64::from(points) - forecast.ovr_points) / f64::from(games))
        })
        .unwrap_or(0.0)
}

/// Per club, the two latest editions: the one in progress and the one before it, which the next
/// forecast reads.
fn keep_current_and_previous_editions(board: &mut BoardState) {
    let mut latest: HashMap<String, u32> = HashMap::new();
    for forecast in &board.forecasts {
        let season = latest.entry(forecast.club_id.clone()).or_insert(0);
        *season = (*season).max(forecast.season);
    }
    board.forecasts.retain(|forecast| {
        latest
            .get(&forecast.club_id)
            .is_some_and(|season| forecast.season + 1 >= *season)
    });
}

/// Fills in the real points and games of every forecast whose edition is complete, from that
/// edition's table. Run at the rollover, before the competitions are regenerated and the table
/// is gone.
pub(crate) fn close_completed_editions(game: &mut Game) {
    let closed: Vec<(usize, u32, u32)> = game
        .board
        .forecasts
        .iter()
        .enumerate()
        .filter(|(_, forecast)| forecast.actual_points.is_none())
        .filter_map(|(index, forecast)| {
            let league = game.competitions.iter().find(|league| {
                league.id == forecast.competition_id && league.season == forecast.season
            })?;
            if !is_league_complete(league) {
                return None;
            }
            let row = league
                .standings
                .iter()
                .find(|row| row.team_id == forecast.club_id)?;
            Some((index, row.points, row.played))
        })
        .collect();
    for (index, points, played) in closed {
        game.board.forecasts[index].actual_points = Some(points);
        game.board.forecasts[index].actual_games = Some(played);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven};
    use chrono::{TimeZone, Utc};
    use domain::league::FixtureStatus;

    const EDITION: u32 = 2026;

    /// A game with one league of the given clubs, each rated by a squad of that rating (`None`
    /// leaves the club one player short of a side), its double round robin scheduled and unplayed.
    fn game_with_league(clubs: &[(&str, Option<u8>)]) -> Game {
        let teams = std::iter::once("user")
            .chain(clubs.iter().map(|(id, _)| *id))
            .map(club_in_442)
            .collect();
        let players = clubs
            .iter()
            .flat_map(|(id, rating)| {
                let squad = natural_eleven(&format!("{id}-p"), id, rating.unwrap_or(60));
                let fielded = if rating.is_some() { 11 } else { 10 };
                squad.into_iter().take(fielded)
            })
            .collect();
        let mut game = game_with_user_at_user(teams, players);
        let ids: Vec<String> = clubs.iter().map(|(id, _)| (*id).to_string()).collect();
        let start = Utc.with_ymd_and_hms(2026, 9, 12, 12, 0, 0).unwrap();
        game.competitions.push(crate::schedule::generate_league(
            "Test League",
            EDITION,
            &ids,
            start,
        ));
        game
    }

    fn forecast_of<'a>(game: &'a Game, club_id: &str) -> &'a ClubEditionForecast {
        game.board
            .forecasts
            .iter()
            .find(|forecast| forecast.club_id == club_id && forecast.season == EDITION)
            .expect("a forecast for that club and edition")
    }

    fn complete_the_edition(game: &mut Game) {
        let league = &mut game.competitions[0];
        for fixture in &mut league.fixtures {
            fixture.status = FixtureStatus::Completed;
        }
        for (position, row) in league.standings.iter_mut().enumerate() {
            row.played = 2 * (league.participant_ids.len() as u32 - 1);
            row.points = 10 * (position as u32 + 1);
        }
    }

    /// The eleventh player `game_with_league` leaves out of an unrated club's squad.
    fn eleventh_player(club_id: &str) -> domain::player::Player {
        natural_eleven(&format!("{club_id}-p"), club_id, 60)
            .pop()
            .expect("an eleven has an eleventh")
    }

    /// Given an edition issued while one of its clubs could not field eleven
    /// When that club is whole again and the forecasts are checked
    /// Then it gets its forecast, the one it would have had if it had been whole from the start,
    ///      and every other club keeps the one it was issued
    #[test]
    fn a_club_rated_after_its_edition_was_issued_gets_its_forecast_and_the_others_keep_theirs() {
        let mut game = game_with_league(&[("a", Some(70)), ("b", Some(65)), ("c", None)]);
        issue_missing_forecasts(&mut game);
        let issued = game.board.forecasts.clone();

        game.players.push(eleventh_player("c"));
        issue_missing_forecasts(&mut game);

        let mut whole = game_with_league(&[("a", Some(70)), ("b", Some(65)), ("c", Some(60))]);
        issue_missing_forecasts(&mut whole);
        let late = forecast_of(&game, "c");
        let from_the_start = forecast_of(&whole, "c");
        assert_eq!(
            (late.ovr_rank, late.clubs, late.games),
            (3, 3, from_the_start.games)
        );
        assert!(
            (late.ovr_points - from_the_start.ovr_points).abs() < 1e-9,
            "{} against {}",
            late.ovr_points,
            from_the_start.ovr_points
        );
        let others: Vec<&ClubEditionForecast> = game
            .board
            .forecasts
            .iter()
            .filter(|forecast| forecast.club_id != "c")
            .collect();
        assert_eq!(others, issued.iter().collect::<Vec<_>>());
    }

    /// Given an edition that is over and has no forecasts at all
    /// When the forecasts are checked
    /// Then none is issued: there is no season left to forecast
    #[test]
    fn an_edition_that_is_over_is_never_forecast() {
        let mut game = game_with_league(&[("a", Some(70)), ("b", Some(65))]);
        complete_the_edition(&mut game);

        issue_missing_forecasts(&mut game);

        assert!(game.board.forecasts.is_empty());
    }

    /// Given a league loaded from a save written before participants were recorded, its clubs
    ///       known only from its table
    /// When the forecasts are issued
    /// Then every rated club of its table gets one
    #[test]
    fn a_legacy_league_with_no_participant_list_is_forecast_from_its_table() {
        let mut game = game_with_league(&[("a", Some(70)), ("b", Some(65))]);
        game.competitions[0].participant_ids.clear();

        issue_missing_forecasts(&mut game);

        let mut clubs: Vec<&str> = game
            .board
            .forecasts
            .iter()
            .map(|forecast| forecast.club_id.as_str())
            .collect();
        clubs.sort_unstable();
        assert_eq!(clubs, ["a", "b"]);
    }

    /// Given an edition that is over, issued while one of its clubs could not field eleven
    /// When that club is whole again and the forecasts are checked
    /// Then it gets none: there is no season left to forecast
    #[test]
    fn a_club_rated_after_its_edition_is_over_gets_no_forecast() {
        let mut game = game_with_league(&[("a", Some(70)), ("b", Some(65)), ("c", None)]);
        issue_missing_forecasts(&mut game);
        complete_the_edition(&mut game);

        game.players.push(eleventh_player("c"));
        issue_missing_forecasts(&mut game);

        assert!(
            game.board
                .forecasts
                .iter()
                .all(|forecast| forecast.club_id != "c")
        );
    }

    fn a_closed_edition_of(game: &Game, club_id: &str, partial: bool) -> ClubEditionForecast {
        ClubEditionForecast {
            club_id: club_id.into(),
            competition_id: game.competitions[0].id.clone(),
            season: EDITION - 1,
            model_version: MODEL_VERSION,
            issued_on: "2025-07-01".into(),
            club_ovr: 70.0,
            ovr_rank: 1,
            clubs: 4,
            games: 38,
            ovr_points: 60.0,
            residual_points: 0.0,
            partial,
            actual_points: Some(70),
            actual_games: Some(38),
        }
    }

    /// Given two leagues of rated clubs
    /// When the forecasts are issued twice
    /// Then every club of each league has exactly one forecast, and the second call adds nothing
    #[test]
    fn every_rated_club_gets_one_forecast_per_edition_and_a_second_call_adds_none() {
        let mut game = game_with_league(&[("a", Some(70)), ("b", Some(65)), ("c", Some(60))]);
        let mut other = game.competitions[0].clone();
        other.id = "other-league".into();
        game.competitions.push(other);

        issue_missing_forecasts(&mut game);
        let first = game.board.forecasts.clone();
        issue_missing_forecasts(&mut game);

        for league in game.competitions.iter().map(|league| league.id.as_str()) {
            for club in ["a", "b", "c"] {
                let count = first
                    .iter()
                    .filter(|f| f.club_id == club && f.competition_id == league)
                    .count();
                assert_eq!(count, 1, "club {club} in {league}");
            }
        }
        assert_eq!(game.board.forecasts, first);
    }

    /// Given an edition whose rated clubs' Club OVRs give a different last bit when summed in a
    ///       different order, and one unrated club, played as their mean
    /// When the points of its fixtures are worked out again and again
    /// Then every time gives the same points to the last bit: the mean is taken in the rated
    ///      clubs' fixed order, never in a map's
    #[test]
    fn the_unrated_clubs_stand_in_rating_is_the_same_every_time() {
        let game = game_with_league(&[
            ("a", Some(60)),
            ("b", Some(60)),
            ("c", Some(60)),
            ("d", Some(60)),
            ("e", Some(60)),
            ("thin", None),
        ]);
        let league = &game.competitions[0];
        let rated = [
            ("a", 60.1),
            ("b", 60.2),
            ("c", 60.3),
            ("d", 70.7),
            ("e", 55.9),
        ];
        let points_of_a = || {
            club_schedules(league, &rated)
                .get("a")
                .map(|schedule| schedule.points.to_bits())
                .expect("a's schedule")
        };

        let first = points_of_a();

        for _ in 0..200 {
            assert_eq!(points_of_a(), first);
        }
    }

    /// Given a league where one club has only ten players
    /// When the forecasts are issued
    /// Then that club has no forecast, the others do, and its fixtures still count for them
    #[test]
    fn an_unrated_club_gets_no_forecast() {
        let mut game = game_with_league(&[("a", Some(70)), ("b", Some(65)), ("thin", None)]);

        issue_missing_forecasts(&mut game);

        assert!(game.board.forecasts.iter().all(|f| f.club_id != "thin"));
        let a = forecast_of(&game, "a");
        assert_eq!(a.clubs, 2);
        assert_eq!(
            a.games, 4,
            "two matches against each of the other two clubs"
        );
    }

    /// Given a league of a strong, a middling and a weak squad
    /// When the forecasts are issued
    /// Then the stronger the squad the more points and the better the rank, rank 1 being the best
    #[test]
    fn a_stronger_squad_gets_more_ovr_points_and_a_better_rank() {
        let mut game =
            game_with_league(&[("weak", Some(55)), ("strong", Some(80)), ("mid", Some(68))]);

        issue_missing_forecasts(&mut game);

        let (strong, mid, weak) = (
            forecast_of(&game, "strong"),
            forecast_of(&game, "mid"),
            forecast_of(&game, "weak"),
        );
        assert!(strong.club_ovr > mid.club_ovr && mid.club_ovr > weak.club_ovr);
        assert!(strong.ovr_points > mid.ovr_points && mid.ovr_points > weak.ovr_points);
        assert_eq!((strong.ovr_rank, mid.ovr_rank, weak.ovr_rank), (1, 2, 3));
        assert_eq!(strong.clubs, 3);
        assert_eq!(strong.model_version, MODEL_VERSION);
    }

    /// Given an edition with a match already played, and one with none
    /// When the forecasts are issued
    /// Then the first is forecast partial and the second is not
    #[test]
    fn an_edition_already_under_way_is_forecast_partial() {
        let mut fresh = game_with_league(&[("a", Some(70)), ("b", Some(65))]);
        let mut started = fresh.clone();
        started.competitions[0].fixtures[0].status = FixtureStatus::Completed;

        issue_missing_forecasts(&mut fresh);
        issue_missing_forecasts(&mut started);

        assert!(!forecast_of(&fresh, "a").partial);
        assert!(forecast_of(&started, "a").partial);
    }

    /// Given a club whose forecast for the same league last season was closed with 70 points
    ///       against the 60 its rating gave it, over 38 games
    /// When this season's forecast is issued
    /// Then its residual is the club's games times one half of that gap per game
    #[test]
    fn the_residual_is_half_of_last_seasons_gap_per_game_over_this_seasons_games() {
        let mut game = game_with_league(&[("a", Some(70)), ("b", Some(65))]);
        game.board
            .forecasts
            .push(a_closed_edition_of(&game, "a", false));

        issue_missing_forecasts(&mut game);

        let a = forecast_of(&game, "a");
        let expected = f64::from(a.games) * 0.5 * ((70.0 - 60.0) / 38.0);
        assert!(a.residual_points > 0.0);
        assert!(
            (a.residual_points - expected).abs() < 1e-9,
            "{}",
            a.residual_points
        );
        assert_eq!(forecast_of(&game, "b").residual_points, 0.0);
    }

    /// Given a club whose closed forecast of last season was for a different competition
    /// When this season's forecast is issued
    /// Then its residual is zero: a promoted or relegated club starts afresh
    #[test]
    fn the_residual_is_zero_after_a_change_of_competition() {
        let mut game = game_with_league(&[("a", Some(70)), ("b", Some(65))]);
        let mut previous = a_closed_edition_of(&game, "a", false);
        previous.competition_id = "the-division-below".into();
        game.board.forecasts.push(previous);

        issue_missing_forecasts(&mut game);

        assert_eq!(forecast_of(&game, "a").residual_points, 0.0);
    }

    /// Given a club whose forecast of last season was issued mid-season
    /// When this season's forecast is issued
    /// Then its residual is zero: the rating never saw that season's start
    #[test]
    fn the_residual_is_zero_after_a_partial_previous_edition() {
        let mut game = game_with_league(&[("a", Some(70)), ("b", Some(65))]);
        game.board
            .forecasts
            .push(a_closed_edition_of(&game, "a", true));

        issue_missing_forecasts(&mut game);

        assert_eq!(forecast_of(&game, "a").residual_points, 0.0);
    }

    /// Given a finished edition with a forecast for each club, and one still being played
    /// When the completed editions are closed
    /// Then each club of the finished one has its points and games from the table, and the
    ///      unfinished one stays open
    #[test]
    fn closing_an_edition_fills_the_actual_points_from_the_standings() {
        let mut finished = game_with_league(&[("a", Some(70)), ("b", Some(65)), ("c", Some(60))]);
        issue_missing_forecasts(&mut finished);
        let mut running = finished.clone();
        complete_the_edition(&mut finished);

        close_completed_editions(&mut finished);
        close_completed_editions(&mut running);

        assert_eq!(forecast_of(&finished, "a").actual_points, Some(10));
        assert_eq!(forecast_of(&finished, "c").actual_points, Some(30));
        assert_eq!(forecast_of(&finished, "b").actual_games, Some(4));
        assert!(
            running
                .board
                .forecasts
                .iter()
                .all(|f| f.actual_points.is_none())
        );
    }

    /// Given a club forecast for three editions in a row
    /// When the third is issued
    /// Then only the third and the second remain
    #[test]
    fn only_the_current_and_previous_editions_are_kept() {
        let mut game = game_with_league(&[("a", Some(70)), ("b", Some(65))]);

        for season in [2026, 2027, 2028] {
            game.competitions[0].season = season;
            issue_missing_forecasts(&mut game);
        }

        let mut seasons: Vec<u32> = game
            .board
            .forecasts
            .iter()
            .filter(|forecast| forecast.club_id == "a")
            .map(|forecast| forecast.season)
            .collect();
        seasons.sort_unstable();
        assert_eq!(seasons, vec![2027, 2028]);
    }
}
