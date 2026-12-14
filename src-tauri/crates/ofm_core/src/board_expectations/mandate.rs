//! The board's season mandate for each club of a league edition: a finishing place and a points
//! total, either of which meets it (#1510).
//!
//! Every club of the edition is judged from one vector of requests, the league points the board
//! asks of each, so the targets are coherent with each other: a league never tells several clubs
//! that each must win it.

use crate::end_of_season::season_has_started;
use crate::game::Game;
use crate::seed::normal_cdf;
use domain::board::{AmbitionContribution, ClubEditionForecast, MandateKind, SeasonMandate, Stint};
use domain::league::League;

use super::ambition::{ambition_inputs, ambition_per_game};
use super::forecast::club_schedules;
use super::outcomes::{MODEL_VERSION, settlement_of};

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

/// The share of the wins its schedule is expected to bring that the board names as its milestone.
const WINS_MILESTONE_SHARE: f64 = 0.9;

/// Issues every mandate due today:
/// - each rated club of a league edition that has its forecasts and has not started gets its
///   mandate for the whole edition, all of the edition's at once, so the targets are coherent;
/// - each manager who took over a club after its edition's first match gets a contract for the
///   matches left, points only.
///
/// An edition already under way when it had no mandates keeps none: a save from before the board
/// set them is judged on the objectives it was given until that season ends. A club rated only
/// after its edition's mandates were issued gets none that edition. Run after the forecasts, daily
/// and on an appointment; it issues nothing twice.
pub(crate) fn issue_missing_mandates(game: &mut Game) {
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    let mut issued: Vec<SeasonMandate> = Vec::new();
    for league in &game.competitions {
        let forecasts = open_forecasts_of(game, league);
        if forecasts.is_empty()
            || season_has_started(league)
            || has_edition_mandates(game, &league.id, league.season)
        {
            continue;
        }
        issued.extend(edition_mandates(game, league, &forecasts, &today));
    }
    game.board.mandates.extend(issued);

    let contracts: Vec<SeasonMandate> = game
        .board
        .stints
        .iter()
        .filter(|stint| stint.ended_on.is_none())
        .filter_map(|stint| remaining_contract(game, stint, &today))
        .collect();
    game.board.mandates.extend(contracts);
}

/// The forecasts of `league`'s current edition not yet closed.
fn open_forecasts_of<'a>(game: &'a Game, league: &League) -> Vec<&'a ClubEditionForecast> {
    game.board
        .forecasts
        .iter()
        .filter(|forecast| {
            forecast.competition_id == league.id
                && forecast.season == league.season
                && forecast.actual_points.is_none()
        })
        .collect()
}

fn has_edition_mandates(game: &Game, competition_id: &str, season: u32) -> bool {
    game.board.mandates.iter().any(|mandate| {
        mandate.kind == MandateKind::FullEdition
            && mandate.competition_id == competition_id
            && mandate.season == season
    })
}

/// `points` held within what `games` matches can give.
fn within_the_season(points: f64, games: u32) -> f64 {
    points.clamp(0.0, f64::from(games * 3))
}

/// The mandates of every club of one edition, from one vector of requests.
fn edition_mandates(
    game: &Game,
    league: &League,
    forecasts: &[&ClubEditionForecast],
    today: &str,
) -> Vec<SeasonMandate> {
    let rated: Vec<(&str, f64)> = forecasts
        .iter()
        .map(|forecast| (forecast.club_id.as_str(), forecast.club_ovr))
        .collect();
    let schedules = club_schedules(league, &rated, settlement_of(game, league), |_| true);
    let ambition = ambition_per_game(&ambition_inputs(game, forecasts));
    let before_ambition: Vec<f64> = forecasts
        .iter()
        .map(|forecast| {
            within_the_season(
                forecast.ovr_points + forecast.residual_points,
                forecast.games,
            )
        })
        .collect();
    let requests: Vec<f64> = forecasts
        .iter()
        .zip(&before_ambition)
        .zip(&ambition)
        .map(|((forecast, before), parts)| {
            let per_game: f64 = parts.iter().map(|(_, part)| part).sum();
            within_the_season(
                before + per_game * f64::from(forecast.games),
                forecast.games,
            )
        })
        .collect();
    let games = forecasts
        .iter()
        .map(|forecast| forecast.games)
        .max()
        .unwrap_or(0);
    let Some(targets) = position_targets(&requests, &before_ambition, games) else {
        return Vec::new();
    };
    forecasts
        .iter()
        .enumerate()
        .map(|(club, forecast)| SeasonMandate {
            club_id: forecast.club_id.clone(),
            competition_id: league.id.clone(),
            season: league.season,
            kind: MandateKind::FullEdition,
            stint_id: None,
            issued_on: today.to_string(),
            model_version: MODEL_VERSION,
            position_target: Some(targets[club]),
            points_floor: points_floor(requests[club], forecast.games),
            games: forecast.games,
            requested_points: requests[club],
            expected_wins: schedules
                .get(forecast.club_id.as_str())
                .map_or(0, |schedule| milestone_wins(schedule.wins)),
            ambition: ambition[club]
                .iter()
                .map(|(factor, per_game)| AmbitionContribution {
                    factor: *factor,
                    points: per_game * f64::from(forecast.games),
                })
                .collect(),
        })
        .collect()
}

fn milestone_wins(expected_wins: f64) -> u32 {
    (WINS_MILESTONE_SHARE * expected_wins).floor() as u32
}

/// The contract of a manager who took over `stint`'s club after its edition's first match: the
/// points the board asks of the matches left, from the same forecast, form and ambition as the
/// club's mandate for the edition, and no place in a table the manager inherited. `None` when the
/// stint answers for the whole edition, already has its contract, or the edition has no mandate
/// for the club or no match left.
fn remaining_contract(game: &Game, stint: &Stint, today: &str) -> Option<SeasonMandate> {
    let edition = game.board.mandates.iter().find(|mandate| {
        mandate.kind == MandateKind::FullEdition
            && mandate.club_id == stint.club_id
            && game.board.forecasts.iter().any(|forecast| {
                forecast.club_id == mandate.club_id
                    && forecast.competition_id == mandate.competition_id
                    && forecast.season == mandate.season
                    && forecast.actual_points.is_none()
            })
    })?;
    let already_issued = game.board.mandates.iter().any(|mandate| {
        mandate.stint_id == Some(stint.id)
            && mandate.competition_id == edition.competition_id
            && mandate.season == edition.season
    });
    if already_issued {
        return None;
    }
    let league = game
        .competitions
        .iter()
        .find(|league| league.id == edition.competition_id && league.season == edition.season)?;
    let forecasts = open_forecasts_of(game, league);
    let forecast = forecasts
        .iter()
        .find(|forecast| forecast.club_id == stint.club_id)?;
    let club_id = stint.club_id.as_str();
    let plays_in = |fixture: &domain::league::Fixture| {
        fixture.home_team_id == club_id || fixture.away_team_id == club_id
    };
    let before_the_stint = league.fixtures.iter().any(|fixture| {
        fixture.counts_for_league_standings()
            && plays_in(fixture)
            && fixture.date.as_str() < stint.started_on.as_str()
    });
    if !before_the_stint {
        return None;
    }
    let rated: Vec<(&str, f64)> = forecasts
        .iter()
        .map(|forecast| (forecast.club_id.as_str(), forecast.club_ovr))
        .collect();
    let schedules = club_schedules(league, &rated, settlement_of(game, league), |fixture| {
        plays_in(fixture) && stint.started_on.as_str() <= fixture.date.as_str()
    });
    let left = schedules.get(club_id)?;
    if left.games == 0 || edition.games == 0 || forecast.games == 0 {
        return None;
    }
    let share_left = f64::from(left.games) / f64::from(edition.games);
    let ambition: Vec<AmbitionContribution> = edition
        .ambition
        .iter()
        .map(|part| AmbitionContribution {
            factor: part.factor,
            points: part.points * share_left,
        })
        .collect();
    let form = forecast.residual_points * f64::from(left.games) / f64::from(forecast.games);
    let requested = within_the_season(
        left.points + form + ambition.iter().map(|part| part.points).sum::<f64>(),
        left.games,
    );
    Some(SeasonMandate {
        club_id: stint.club_id.clone(),
        competition_id: edition.competition_id.clone(),
        season: edition.season,
        kind: MandateKind::Remaining,
        stint_id: Some(stint.id),
        issued_on: today.to_string(),
        model_version: MODEL_VERSION,
        position_target: None,
        points_floor: points_floor(requested, left.games),
        games: left.games,
        requested_points: requested,
        expected_wins: milestone_wins(left.wins),
        ambition,
    })
}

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
