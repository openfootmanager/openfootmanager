//! The board's season mandate for each club of a league edition: a finishing place and a points
//! total, either of which meets it (#1510).
//!
//! Every club of the edition is judged from one vector of requests, the league points the board
//! asks of each, so the targets are coherent with each other: a league never tells several clubs
//! that each must win it.

use crate::board_state::answers_for;
use crate::end_of_season::{is_league_complete, season_has_started};
use crate::game::Game;
use crate::seed::normal_cdf;
use domain::board::{
    AmbitionContribution, ClubEditionForecast, MandateKind, RequestBasis, SeasonMandate, Stint,
};
use domain::league::League;

use super::ambition::{ambition_inputs, ambition_per_game};
use super::forecast::club_schedules;
use super::outcomes::{MODEL_VERSION, Settlement};

/// How widely a club's league points spread around its forecast over a 38-game season, fitted on
/// the season harness's seeds 21 to 32 (see `forecast.rs`). A shorter season spreads less, by the
/// square root of its length.
const SEASON_POINTS_SPREAD: f64 = 13.118;
const FULL_SEASON_GAMES: f64 = 38.0;
/// How far under its request a club's points floor sits, in season spreads: the board accepts a
/// season that falls a little short of its hopes. A starting value, tuned by the final calibration.
const FLOOR_TOLERANCE_SPREADS: f64 = 0.35;
/// A club is asked for the title only if it is ranked first, with and without the board's
/// ambition, and the second club's expected finish is at least this many places behind: a clear
/// favourite, not merely the strongest of several. One place is about a six-point lead over a
/// season of 3-point steps. A starting value, tuned by the final calibration.
const TITLE_MARGIN_PLACES: f64 = 1.0;
/// How many places below its rank the board's target sits: it accepts a club finishing one place
/// under where it ranks.
const PLACE_TOLERANCE: u32 = 1;

/// The share of the wins its schedule is expected to bring that the board names as its milestone.
const WINS_MILESTONE_SHARE: f64 = 0.9;

/// Which league editions a pass sets the mandates of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Editions {
    /// Those not started yet: the day-by-day pass.
    NotStarted,
    /// Every one still being played: the world's opening.
    StillPlayed,
}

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
    issue_mandates(game, Editions::NotStarted);
}

/// As [`issue_missing_mandates`], at the world's opening: when a world is built, and when a career
/// opening rebuilds its editions or plays the matches it missed. An edition under way then was not
/// played under anyone the board judges (a calendar-year league in a career that opens on 1 July),
/// so its clubs get their mandates as well: every club of the world has one from the first day,
/// and a manager who takes over one of them gets the matches left.
pub(crate) fn issue_opening_mandates(game: &mut Game) {
    issue_mandates(game, Editions::StillPlayed);
}

/// Issues the contracts for the matches left again, for stints whose first day has moved: one that
/// now starts before its club's season answers for all of it.
pub(crate) fn reissue_contracts(game: &mut Game) {
    game.board
        .mandates
        .retain(|mandate| mandate.kind != MandateKind::Remaining);
    issue_opening_mandates(game);
}

fn issue_mandates(game: &mut Game, editions: Editions) {
    let today = game.clock.today().to_iso();
    let mut issued: Vec<SeasonMandate> = Vec::new();
    let relegation = RelegationPlaces::new(&game.competitions);
    for league in &game.competitions {
        if editions == Editions::NotStarted && season_has_started(league) {
            continue;
        }
        let forecasts = open_forecasts_of(game, league);
        if forecasts.is_empty() || has_edition_mandates(game, &league.id, league.season) {
            continue;
        }
        issued.extend(edition_mandates(
            game,
            league,
            &forecasts,
            &today,
            relegation.of(league),
        ));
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

/// The edition of `competition_id` in `season`, while it is still being played: one of the game's
/// competitions, or the league mirror of a game from before them.
fn edition_in_play<'a>(game: &'a Game, competition_id: &str, season: u32) -> Option<&'a League> {
    let is_it = |league: &&League| league.id == competition_id && league.season == season;
    if game.competitions.is_empty() {
        game.league.as_ref().filter(is_it)
    } else {
        game.competitions.iter().find(is_it)
    }
}

/// Whether the club of `stint` played a league match of `league` its manager does not answer for:
/// a manager who took over then answers for the matches left, not the edition.
fn took_over_mid_edition(league: &League, stint: &Stint) -> bool {
    let club_id = stint.club_id.as_str();
    league.fixtures.iter().any(|fixture| {
        fixture.counts_for_league_standings()
            && (fixture.home_team_id == club_id || fixture.away_team_id == club_id)
            && !answers_for(stint, &fixture.date)
    })
}

/// The club's mandate for its edition, and that edition, if the board set one.
///
/// With a stint, the edition is the first, by its club's first league match, that holds a match
/// the stint answers for: a manager in charge through a split season's first phase stays bound to
/// it, and one appointed during or before the second phase is bound to the second. The binding
/// does not move as the phases finish, so objectives set from it are measured on it to the end.
/// With no stint (the team-selection preview), or a stint that answers for no match (appointed
/// after the last), it is the edition still being played, or the first.
pub(crate) fn club_edition_mandate<'a>(
    game: &'a Game,
    club_id: &str,
    stint: Option<&Stint>,
) -> Option<(&'a SeasonMandate, &'a League)> {
    let mut editions = game
        .board
        .mandates
        .iter()
        .filter(|mandate| mandate.kind == MandateKind::FullEdition && mandate.club_id == club_id)
        .filter_map(|mandate| {
            edition_in_play(game, &mandate.competition_id, mandate.season)
                .map(|league| (mandate, league))
        })
        .peekable();
    let first = editions.next()?;
    // With one edition, both the stint rule and its fallback pick that edition.
    if editions.peek().is_none() {
        return Some(first);
    }
    let mut editions = std::iter::once(first).chain(editions);
    let answered = stint.and_then(|stint| {
        editions
            .clone()
            .filter(|(_, league)| {
                club_fixture_dates(league, club_id).any(|date| answers_for(stint, date))
            })
            .min_by_key(|&(_, league)| first_match(league, club_id))
    });
    // A split season's two phases are both in play until the rollover: the one still being
    // played is the one that binds, and the finished one only when nothing else is left.
    answered
        .or_else(|| editions.find(|(_, league)| !is_league_complete(league)))
        .or(Some(first))
}

/// The dates of `club_id`'s league matches in `league`.
fn club_fixture_dates<'l>(league: &'l League, club_id: &'l str) -> impl Iterator<Item = &'l str> {
    league
        .fixtures
        .iter()
        .filter(move |fixture| {
            fixture.counts_for_league_standings()
                && (fixture.home_team_id == club_id || fixture.away_team_id == club_id)
        })
        .map(|fixture| fixture.date.as_str())
}

/// The mandate that binds the manager of `stint` at `club_id`, and the edition it is measured on:
/// the club's mandate for the edition when the stint was in charge from its first match (or there
/// is no stint), else the stint's own contract for the matches left. `None` when the board set the
/// club no mandate, or a manager who took over mid-edition has no contract (appointed after the
/// last match, or in an edition from before the board set mandates).
pub(crate) fn mandate_in_force<'a>(
    game: &'a Game,
    club_id: &str,
    stint: Option<&Stint>,
) -> Option<(&'a SeasonMandate, &'a League)> {
    let (edition, league) = club_edition_mandate(game, club_id, stint)?;
    let mandate = match stint {
        Some(stint) if took_over_mid_edition(league, stint) => {
            game.board.mandates.iter().find(|mandate| {
                mandate.kind == MandateKind::Remaining
                    && mandate.stint_id == Some(stint.id)
                    && mandate.competition_id == edition.competition_id
                    && mandate.season == edition.season
            })?
        }
        _ => edition,
    };
    Some((mandate, league))
}

/// The mandate the manager of `stint` answers to over `league`'s edition: the club's mandate for
/// the edition when the stint was in charge from its first match, else the stint's own contract
/// for the matches left. `None` when the stint answers for none of the club's matches of the
/// edition (appointed after its last, or before an edition it never reached), or the board set no
/// mandate. The season review reads it for every edition, not only the one being played.
pub(crate) fn stint_mandate_for_edition<'a>(
    game: &'a Game,
    league: &League,
    stint: &Stint,
) -> Option<&'a SeasonMandate> {
    let club_id = stint.club_id.as_str();
    if !club_fixture_dates(league, club_id).any(|date| answers_for(stint, date)) {
        return None;
    }
    let took_over = took_over_mid_edition(league, stint);
    game.board.mandates.iter().find(|mandate| {
        mandate.club_id == club_id
            && mandate.competition_id == league.id
            && mandate.season == league.season
            && if took_over {
                mandate.kind == MandateKind::Remaining && mandate.stint_id == Some(stint.id)
            } else {
                mandate.kind == MandateKind::FullEdition
            }
    })
}

/// The mandate the manager of `stint` answers to over the league edition being played, and that
/// edition: of the editions in play (begun and not yet complete), the first by its club's first
/// league match whose mandate binds the stint. `None` from an edition's last match until the next
/// one's first, even when the next edition's mandate is already set: a split season's second
/// phase holds no pace to be on course for before it begins (#1620). `None` too when the board
/// set no mandate. The off-course guard reads it (#1514).
pub(crate) fn stint_mandate_in_play<'a>(
    game: &'a Game,
    stint: &Stint,
) -> Option<(&'a SeasonMandate, &'a League)> {
    first_binding_mandate(game, stint, |league| {
        season_has_started(league) && !is_league_complete(league)
    })
}

/// The mandate the board shows the manager of `stint`, its edition, and whether that edition is
/// in play: the mandate in play ([`stint_mandate_in_play`]) when there is one, otherwise the first
/// edition not yet begun whose mandate binds the stint, as before a season's first match or between
/// a split season's phases (#1512). `None` when the board has set the stint no mandate.
pub(crate) fn stint_mandate_shown<'a>(
    game: &'a Game,
    stint: &Stint,
) -> Option<(&'a SeasonMandate, &'a League, bool)> {
    if let Some((mandate, league)) = stint_mandate_in_play(game, stint) {
        return Some((mandate, league, true));
    }
    first_binding_mandate(game, stint, |league| !season_has_started(league))
        .map(|(mandate, league)| (mandate, league, false))
}

/// The edition whose mandate is the manager of `stint`'s now: the one the board shows
/// ([`stint_mandate_shown`]), or, with none left to show, the last that bound the stint. `None`
/// when no edition's mandate binds it.
pub(crate) fn stint_current_edition<'a>(game: &'a Game, stint: &Stint) -> Option<&'a League> {
    if let Some((_, league, _)) = stint_mandate_shown(game, stint) {
        return Some(league);
    }
    binding_mandates(game, stint, |_| true)
        .into_iter()
        .max_by_key(|&(_, league)| first_match(league, &stint.club_id))
        .map(|(_, league)| league)
}

/// Of the league editions of the club of `stint` that `admits`, the first by its club's first
/// league match whose mandate binds the stint, with that mandate.
fn first_binding_mandate<'a>(
    game: &'a Game,
    stint: &Stint,
    admits: impl Fn(&League) -> bool,
) -> Option<(&'a SeasonMandate, &'a League)> {
    binding_mandates(game, stint, admits)
        .into_iter()
        .min_by_key(|&(_, league)| first_match(league, &stint.club_id))
}

fn first_match<'a>(league: &'a League, club_id: &'a str) -> Option<&'a str> {
    club_fixture_dates(league, club_id).min()
}

/// The league editions of the club of `stint` that `admits` and whose mandate binds the stint,
/// each with that mandate.
fn binding_mandates<'a>(
    game: &'a Game,
    stint: &Stint,
    admits: impl Fn(&League) -> bool,
) -> Vec<(&'a SeasonMandate, &'a League)> {
    let club_id = stint.club_id.as_str();
    game.competitions
        .iter()
        .filter(|league| {
            league.kind == domain::league::CompetitionType::League
                && admits(league)
                && Game::club_takes_part_in(league, club_id)
        })
        .filter_map(|league| {
            stint_mandate_for_edition(game, league, stint).map(|mandate| (mandate, league))
        })
        .collect()
}

/// The league results the club of `stint` has in the played matches of `league` its manager
/// answers for: what a contract for the matches left is measured on. Every result counts, judged or
/// not: a match no one could set a kick-off expectation for still settles the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct AnsweredResults {
    pub(crate) points: u32,
    pub(crate) won: u32,
    pub(crate) played: u32,
}

pub(crate) fn results_answered_for(league: &League, stint: &Stint) -> AnsweredResults {
    let club_id = stint.club_id.as_str();
    league
        .fixtures
        .iter()
        .filter(|fixture| {
            fixture.counts_for_league_standings() && answers_for(stint, &fixture.date)
        })
        .filter_map(|fixture| {
            let result = fixture.result.as_ref()?;
            if fixture.home_team_id == club_id {
                Some((result.home_goals, result.away_goals))
            } else if fixture.away_team_id == club_id {
                Some((result.away_goals, result.home_goals))
            } else {
                None
            }
        })
        .fold(AnsweredResults::default(), |sum, (scored, conceded)| {
            AnsweredResults {
                points: sum.points + domain::league::league_points(scored, conceded),
                won: sum.won + u32::from(scored > conceded),
                played: sum.played + 1,
            }
        })
}

/// The league points of [`results_answered_for`].
pub(crate) fn points_answered_for(league: &League, stint: &Stint) -> u32 {
    results_answered_for(league, stint).points
}

/// One set of counts per batch of mandates, reviews or club cards. Most days no
/// edition needs one, so defer planning until the first board asks.
pub(crate) struct RelegationPlaces<'a> {
    competitions: &'a [League],
    counts: std::cell::OnceCell<std::collections::HashMap<&'a str, u32>>,
}

impl<'a> RelegationPlaces<'a> {
    pub(crate) fn new(competitions: &'a [League]) -> Self {
        Self {
            competitions,
            counts: std::cell::OnceCell::new(),
        }
    }

    /// An ordinary table must keep the target above the first place that goes
    /// down, even if a lower place goes up. In a split division every half
    /// marks the same departing clubs, including those relegated by another
    /// half. Only their number describes the size of the drop zone.
    pub(crate) fn of(&self, league: &League) -> u32 {
        let competitions = self.competitions;
        let counts = self.counts.get_or_init(|| {
            let split = crate::end_of_season::split_table_ids(competitions);
            competitions
                .iter()
                .zip(crate::end_of_season::table_zones(competitions))
                .map(|(division, zones)| {
                    let places = if split.contains(division.id.as_str()) {
                        zones.relegation.len()
                    } else {
                        zones.relegation.first().map_or(0, |highest| {
                            (division_size(division) + 1).saturating_sub(*highest)
                        })
                    };
                    (division.id.as_str(), places as u32)
                })
                .collect()
        });
        counts.get(league.id.as_str()).copied().unwrap_or(0)
    }
}

pub(crate) fn division_size(league: &League) -> usize {
    if league.participant_ids.is_empty() {
        league.standings.len()
    } else {
        league.participant_ids.len()
    }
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
    relegation_places: u32,
) -> Vec<SeasonMandate> {
    // Strongest Club OVR first, then by club id: the order `ranking` breaks a full tie by.
    let mut forecasts = forecasts.to_vec();
    forecasts.sort_by(|left, right| {
        right
            .club_ovr
            .total_cmp(&left.club_ovr)
            .then_with(|| left.club_id.cmp(&right.club_id))
    });
    let forecasts = forecasts.as_slice();
    let rated: Vec<(&str, f64)> = forecasts
        .iter()
        .map(|forecast| (forecast.club_id.as_str(), forecast.club_ovr))
        .collect();
    let schedules = club_schedules(league, &rated, Settlement::MatchEngine, |_| true);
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
    if games == 0 {
        return Vec::new();
    }
    let field = division_size(league);
    let lowest_asked = lowest_place_asked(field as u32, relegation_places);
    let targets: Vec<Option<u32>> = if forecasts.len() < 2 && field > 1 {
        // A lone rated club among clubs that cannot field a side has no one to be ranked against:
        // the board asks it for points only.
        vec![None; forecasts.len()]
    } else {
        let Some(places) = position_targets(&requests, &before_ambition, games) else {
            return Vec::new();
        };
        places
            .into_iter()
            .map(|place| capped_target(place, lowest_asked))
            .collect()
    };
    forecasts
        .iter()
        .enumerate()
        .map(|(club, forecast)| {
            let contributions: Vec<AmbitionContribution> = ambition[club]
                .iter()
                .map(|(factor, per_game)| AmbitionContribution {
                    factor: *factor,
                    points: per_game * f64::from(forecast.games),
                })
                .collect();
            let basis = request_basis(
                forecast,
                forecast.ovr_points,
                forecast.residual_points,
                &contributions,
                requests[club],
            );
            edition_mandate(
                league,
                forecast,
                today,
                (targets[club], requests[club]),
                schedules
                    .get(forecast.club_id.as_str())
                    .map_or(0, |schedule| milestone_wins(schedule.wins)),
                contributions,
                basis,
            )
        })
        .collect()
}

/// Club `forecast`'s mandate for the edition of `league`: the place asked, if any, and the points
/// asked.
fn edition_mandate(
    league: &League,
    forecast: &ClubEditionForecast,
    today: &str,
    (position_target, requested_points): (Option<u32>, f64),
    expected_wins: u32,
    ambition: Vec<AmbitionContribution>,
    basis: RequestBasis,
) -> SeasonMandate {
    SeasonMandate {
        club_id: forecast.club_id.clone(),
        competition_id: league.id.clone(),
        season: league.season,
        kind: MandateKind::FullEdition,
        stint_id: None,
        issued_on: today.to_string(),
        model_version: MODEL_VERSION,
        position_target,
        points_floor: points_floor(requested_points, forecast.games),
        games: forecast.games,
        requested_points,
        expected_wins,
        ambition,
        request_basis: Some(basis),
    }
}

/// What a request of `requested` points was built from: the club's rank in `forecast`, the
/// squad's and last season's points over the matches covered, and what holding the request
/// within those matches' points took off or added, so that with `ambition` the parts add up to it.
fn request_basis(
    forecast: &ClubEditionForecast,
    squad_points: f64,
    form_points: f64,
    ambition: &[AmbitionContribution],
    requested: f64,
) -> RequestBasis {
    let unheld = squad_points + form_points + ambition.iter().map(|part| part.points).sum::<f64>();
    let held = requested - unheld;
    RequestBasis {
        ovr_rank: forecast.ovr_rank,
        clubs: forecast.clubs,
        squad_points,
        form_points,
        // The same sum taken in another order differs in its last bits: a request that was not
        // held is held by nothing.
        season_limit_points: if held.abs() < 1e-9 { 0.0 } else { held },
    }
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
    let (edition, league) = club_edition_mandate(game, &stint.club_id, Some(stint))?;
    if !took_over_mid_edition(league, stint) {
        return None;
    }
    let already_issued = game.board.mandates.iter().any(|mandate| {
        mandate.stint_id == Some(stint.id)
            && mandate.competition_id == edition.competition_id
            && mandate.season == edition.season
    });
    if already_issued {
        return None;
    }
    let forecasts = open_forecasts_of(game, league);
    let forecast = forecasts
        .iter()
        .find(|forecast| forecast.club_id == stint.club_id)?;
    let club_id = stint.club_id.as_str();
    let plays_in = |fixture: &domain::league::Fixture| {
        fixture.home_team_id == club_id || fixture.away_team_id == club_id
    };
    let rated: Vec<(&str, f64)> = forecasts
        .iter()
        .map(|forecast| (forecast.club_id.as_str(), forecast.club_ovr))
        .collect();
    let schedules = club_schedules(league, &rated, Settlement::MatchEngine, |fixture| {
        plays_in(fixture) && answers_for(stint, &fixture.date)
    });
    let left = schedules.get(club_id)?;
    // A club with no match left after the takeover has no schedule entry, so `?` above ends it.
    if edition.games == 0 || forecast.games == 0 {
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
    let basis = request_basis(forecast, left.points, form, &ambition, requested);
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
        request_basis: Some(basis),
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
/// requests without the board's ambition. The clubs are ranked by expected finish (see
/// [`ranking`]) and each is asked for its rank plus [`PLACE_TOLERANCE`]: the ranking keeps the
/// order every input gives (Club OVR, form, ambition) without the expected finishes' pull toward
/// mid-table. The title goes to at most one club, the clear favourite (see [`clear_favourite`]).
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
    let order = ranking(&finishes, before_ambition);
    let favourite = clear_favourite(&finishes, &finishes_before_ambition, before_ambition);
    let mut targets = vec![0; requests.len()];
    for (place, &club) in order.iter().enumerate() {
        let rank = place as u32 + 1;
        targets[club] = if Some(club) == favourite {
            1
        } else {
            (rank + PLACE_TOLERANCE).clamp(2, clubs)
        };
    }
    Some(targets)
}

/// The clubs, best first: by expected finish; level clubs by their request before ambition, the
/// higher first; and clubs level on both by their order, which the caller makes the strongest
/// Club OVR first, then the club id.
fn ranking(finishes: &[f64], before_ambition: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..finishes.len()).collect();
    order.sort_by(|&left, &right| {
        finishes[left]
            .total_cmp(&finishes[right])
            .then_with(|| before_ambition[right].total_cmp(&before_ambition[left]))
            .then_with(|| left.cmp(&right))
    });
    order
}

/// The club asked for the title, if any: ranked first with and without the board's ambition, and
/// at least [`TITLE_MARGIN_PLACES`] ahead of the second on both. Ambition alone never makes a
/// favourite.
fn clear_favourite(
    finishes: &[f64],
    finishes_before_ambition: &[f64],
    before_ambition: &[f64],
) -> Option<usize> {
    let clear_leader = |finishes: &[f64]| {
        let order = ranking(finishes, before_ambition);
        let (first, second) = (*order.first()?, *order.get(1)?);
        (finishes[second] - finishes[first] >= TITLE_MARGIN_PLACES).then_some(first)
    };
    let favourite = clear_leader(finishes)?;
    (clear_leader(finishes_before_ambition) == Some(favourite)).then_some(favourite)
}

/// `place`, or `lowest_asked` when that is higher up the table. The clear favourite's title demand
/// stands. When only first place stays up, every other club is asked for its points alone: the cap
/// would otherwise ask it for the title it was not set.
fn capped_target(place: u32, lowest_asked: u32) -> Option<u32> {
    if place == 1 {
        Some(1)
    } else if lowest_asked < 2 {
        None
    } else {
        Some(place.min(lowest_asked))
    }
}

/// The lowest place the board of any club of a `field`-club table asks for: clear of the drop
/// zone, and never last place where nobody goes down, which no season could miss.
fn lowest_place_asked(field: u32, relegation_places: u32) -> u32 {
    last_safe_place(field, relegation_places.max(1))
}

/// The lowest place of a `field`-club table that keeps a club up when its bottom
/// `relegation_places` go down: the board never asks for a place in the drop zone, and a club
/// expected to go down is asked to stay up, or for its points.
pub(crate) fn last_safe_place(field: u32, relegation_places: u32) -> u32 {
    field.saturating_sub(relegation_places).max(1)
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
pub(crate) fn mandate_met(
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
    use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven};
    use domain::date::Day;
    use domain::league::FixtureStatus;

    const EDITION: u32 = 2026;

    /// A game with one league of the given clubs, each rated by a squad of that rating, its double
    /// round robin scheduled from 12 September 2026 and unplayed, and its forecasts issued.
    fn game_with_league(clubs: &[(&str, u8)]) -> Game {
        let teams = std::iter::once("user")
            .chain(clubs.iter().map(|(id, _)| *id))
            .map(club_in_442)
            .collect();
        let players = clubs
            .iter()
            .flat_map(|(id, rating)| natural_eleven(&format!("{id}-p"), id, *rating))
            .collect();
        let mut game = game_with_user_at_user(teams, players);
        let ids: Vec<String> = clubs.iter().map(|(id, _)| (*id).to_string()).collect();
        let start = Day::from_ymd(2026, 9, 12).unwrap().noon();
        game.competitions.push(crate::schedule::generate_league(
            "Test League",
            EDITION,
            &ids,
            start,
        ));
        crate::board_expectations::issue_missing_forecasts(&mut game);
        assert_eq!(
            game.board.forecasts.len(),
            clubs.len(),
            "every club forecast"
        );
        game
    }

    fn six_clubs() -> Vec<(&'static str, u8)> {
        vec![
            ("a", 82),
            ("b", 70),
            ("c", 68),
            ("d", 66),
            ("e", 64),
            ("f", 55),
        ]
    }

    // The closing table sends f down. In the opening table f is first and
    // nobody in the bottom five is relegated.
    fn split_top_flight() -> Game {
        let mut game = game_with_league(&six_clubs());
        let opening = &mut game.competitions[0];
        opening.country_id = Some("ENG".into());
        opening.priority = 0;
        let mut closing = opening.clone();
        closing.id = "closing".into();
        closing.priority = 1;
        closing.participant_ids.reverse();
        opening.standings.sort_by_key(|row| row.team_id != "f");
        let mut lower = League::new(
            "lower".into(),
            "Lower".into(),
            EDITION,
            &["x".into(), "y".into()],
        );
        lower.country_id = Some("ENG".into());
        lower.priority = 2;
        lower.berths.push(domain::league::Berth {
            target: closing.id.clone(),
            rule: domain::league::BerthRule::PositionRange { from: 1, to: 1 },
            fallback_to: None,
        });
        game.competitions.extend([closing, lower]);
        game
    }

    /// Given one relegation marked first in the opening and last in the closing table,
    /// when the halves are listed in either order, then both boards count one place.
    #[test]
    fn both_halves_count_the_same_single_relegation() {
        let mut game = split_top_flight();
        for _ in 0..2 {
            let places = RelegationPlaces::new(&game.competitions);
            assert_eq!(places.of(&game.competitions[0]), 1);
            assert_eq!(places.of(&game.competitions[1]), 1);
            game.competitions.swap(0, 1);
        }
    }

    /// Given a split top flight losing one club, when the opening mandate is issued,
    /// then the weakest club is asked for fifth even though the first row is marked.
    #[test]
    fn the_opening_mandate_asks_for_the_last_safe_place() {
        let mut game = split_top_flight();
        issue_missing_mandates(&mut game);
        let mandate = game
            .board
            .mandates
            .iter()
            .find(|m| m.club_id == "f" && m.competition_id == game.competitions[0].id)
            .unwrap();
        assert_eq!(mandate.position_target, Some(5));
    }

    fn third_place_mandate(game: &mut Game) {
        game.board.mandates.push(SeasonMandate {
            club_id: "c".into(),
            competition_id: game.competitions[0].id.clone(),
            season: EDITION,
            kind: MandateKind::FullEdition,
            position_target: Some(3),
            points_floor: 15,
            games: 10,
            ..Default::default()
        });
    }

    /// Given third requested and one club going down, when c finishes fourth with too few points,
    /// then its opening review records a near miss.
    #[test]
    fn a_safe_fourth_is_a_near_miss_in_the_opening_review() {
        use domain::board::ReviewVerdict;
        let mut game = split_top_flight();
        third_place_mandate(&mut game);
        game.manager.hire("c".into());
        let manager = game.manager.id.clone();
        crate::board_state::open_stint(&mut game, &manager, "c", "2026-07-01");
        let opening = &mut game.competitions[0];
        for fixture in &mut opening.fixtures {
            fixture.status = FixtureStatus::Completed;
        }
        for (row, points) in opening.standings.iter_mut().zip([22, 19, 16, 13, 10, 7]) {
            row.points = points;
            row.played = 10;
        }
        assert_eq!(opening.sorted_standings()[3].team_id, "c");
        crate::board_judgement::review_completed_editions(&mut game);
        let reviews = &game
            .board
            .stints
            .iter()
            .find(|s| s.club_id == "c")
            .unwrap()
            .reviews;
        assert_eq!(reviews.len(), 1);
        assert_eq!(reviews[0].verdict, ReviewVerdict::NearMiss);
    }

    /// Given a third-place target in a split six-team league with one relegation,
    /// when the club card is read, then third is mid-table, clear of the survival fight.
    #[test]
    fn the_club_card_keeps_third_out_of_the_survival_fight() {
        let mut game = split_top_flight();
        third_place_mandate(&mut game);
        game.manager.team_id = None;
        game.manager.career_history.clear();
        let cards = crate::slices::team_selection::query_team_selection(&game);
        let card = cards.clubs.iter().find(|club| club.team_id == "c").unwrap();
        let expectation = card.opening_expectation.as_ref().unwrap();
        assert_eq!(expectation.target_position, Some(3));
        assert_eq!(expectation.label_key, "teamSelect.expectations.midTable");
    }

    fn mandates_of(game: &Game, kind: MandateKind) -> Vec<&SeasonMandate> {
        game.board
            .mandates
            .iter()
            .filter(|mandate| mandate.kind == kind)
            .collect()
    }

    /// A manager in charge of `club_id` from `started_on`, on an open stint.
    fn manager_from(game: &mut Game, club_id: &str, started_on: &str) -> u64 {
        crate::board_state::open_stint(game, &format!("mgr-{club_id}"), club_id, started_on)
    }

    /// Given a league of six rated clubs whose edition has not started
    /// When the board issues its mandates
    /// Then every club gets one for the whole edition, with a place and a points floor within the
    ///      season, and at most one is asked for the title
    #[test]
    fn every_rated_club_of_an_edition_not_yet_started_gets_its_mandate() {
        let mut game = game_with_league(&six_clubs());

        issue_missing_mandates(&mut game);

        let mandates = mandates_of(&game, MandateKind::FullEdition);
        assert_eq!(mandates.len(), 6);
        assert!(mandates.iter().all(|mandate| {
            mandate
                .position_target
                .is_some_and(|target| (1..=6).contains(&target))
                && mandate.games == 10
                && mandate.points_floor <= 30
                && f64::from(mandate.points_floor) <= mandate.requested_points
        }));
        let titles = mandates
            .iter()
            .filter(|mandate| mandate.position_target == Some(1))
            .count();
        assert!(titles <= 1, "{titles} title demands");
    }

    /// Given an edition whose mandates are issued
    /// When the board issues its mandates again, on a later day
    /// Then nothing is issued twice
    #[test]
    fn mandates_are_issued_once() {
        let mut game = game_with_league(&six_clubs());
        issue_missing_mandates(&mut game);
        let first = game.board.mandates.clone();

        issue_missing_mandates(&mut game);

        assert_eq!(game.board.mandates, first);
    }

    /// Given an edition already under way with no mandates, as in a save from before the board
    ///       set them
    /// When the board issues its mandates
    /// Then it issues none for that edition: the season keeps the objectives it was given
    #[test]
    fn an_edition_under_way_without_mandates_gets_none() {
        let mut game = game_with_league(&six_clubs());
        game.competitions[0].fixtures[0].status = FixtureStatus::Completed;

        issue_missing_mandates(&mut game);

        assert!(game.board.mandates.is_empty());
    }

    /// Given a league edition already under way when the world opens, as a calendar-year league
    ///       is in a world built on 1 July
    /// When the world's opening issues its mandates
    /// Then every club gets one for the whole edition, so none opens the career with nothing asked
    #[test]
    fn an_edition_under_way_at_the_worlds_opening_gets_its_mandates() {
        let mut game = game_with_league(&six_clubs());
        game.competitions[0].fixtures[0].status = FixtureStatus::Completed;

        issue_opening_mandates(&mut game);

        assert_eq!(mandates_of(&game, MandateKind::FullEdition).len(), 6);
    }

    /// Given an edition with its mandates whose every league match is played
    /// When a manager is appointed at club "b" after the last match
    /// Then the board sets them no contract: there is nothing left to answer for
    #[test]
    fn a_manager_appointed_after_the_last_match_gets_no_contract() {
        let mut game = game_with_league(&six_clubs());
        issue_missing_mandates(&mut game);
        for fixture in &mut game.competitions[0].fixtures {
            fixture.status = FixtureStatus::Completed;
        }
        manager_from(&mut game, "b", "2027-07-01");

        issue_missing_mandates(&mut game);

        assert!(mandates_of(&game, MandateKind::Remaining).is_empty());
    }

    /// Given the six clubs' league as England's top flight, over a second division of six that
    ///       one club a season goes down to
    /// When the board issues the edition's mandates
    /// Then no club is asked for a place in the drop zone: the weakest, expected last, is asked
    ///      to finish 5th, the last place that stays up
    #[test]
    fn the_weakest_club_is_asked_to_stay_up_not_to_finish_in_the_drop_zone() {
        let mut game = game_with_league(&six_clubs());
        game.competitions[0].country_id = Some("ENG".into());
        game.competitions[0].priority = 0;
        let lower_ids: Vec<String> = (1..=6).map(|index| format!("lower-{index}")).collect();
        let mut lower = crate::schedule::generate_league(
            "Second Division",
            EDITION,
            &lower_ids,
            Day::from_ymd(2026, 9, 12).unwrap().noon(),
        );
        lower.id = "second-division".into();
        lower.country_id = Some("ENG".into());
        lower.priority = 1;
        game.competitions.push(lower);
        assert_eq!(
            RelegationPlaces::new(&game.competitions).of(&game.competitions[0]),
            1
        );

        issue_missing_mandates(&mut game);

        let target_of = |club: &str| {
            mandates_of(&game, MandateKind::FullEdition)
                .into_iter()
                .find(|mandate| mandate.club_id == club)
                .and_then(|mandate| mandate.position_target)
        };
        assert_eq!(target_of("f"), Some(5));
        assert!(
            mandates_of(&game, MandateKind::FullEdition)
                .iter()
                .all(|mandate| mandate.position_target.is_some_and(|target| target <= 5))
        );
    }

    /// Given the six-club edition, and a manager taking over "b" after its third match
    /// When the board issues its mandates
    /// Then every milestone counts wins: the favourite's edition asks for more than the weakest
    ///      club's, and b's contract for some, but no more than b's edition
    #[test]
    fn the_wins_milestone_counts_the_expected_wins() {
        let mut game = game_with_league(&six_clubs());
        issue_missing_mandates(&mut game);
        let after_third_match = game.competitions[0]
            .fixtures
            .iter()
            .filter(|fixture| fixture.home_team_id == "b" || fixture.away_team_id == "b")
            .map(|fixture| fixture.date[..10].to_string())
            .nth(3)
            .unwrap();
        manager_from(&mut game, "b", &after_third_match);

        issue_missing_mandates(&mut game);

        let editions = mandates_of(&game, MandateKind::FullEdition);
        let wins_of = |club_id: &str| {
            editions
                .iter()
                .find(|mandate| mandate.club_id == club_id)
                .map(|mandate| mandate.expected_wins)
                .unwrap()
        };
        assert!(
            wins_of("a") > wins_of("f"),
            "a {} f {}",
            wins_of("a"),
            wins_of("f")
        );
        let contract = mandates_of(&game, MandateKind::Remaining)[0].expected_wins;
        assert!(contract > 0);
        assert!(
            contract <= wins_of("b"),
            "contract {contract} edition {}",
            wins_of("b")
        );
    }

    /// Given a league of six whose only club able to field a side is "a"
    /// When the board issues the edition's mandates
    /// Then "a" is asked for points only: there is no one to rank it against
    #[test]
    fn a_lone_rated_club_is_asked_for_points_not_a_place() {
        let mut game = game_with_league(&six_clubs());
        game.board
            .forecasts
            .retain(|forecast| forecast.club_id == "a");

        issue_missing_mandates(&mut game);

        let mandates = mandates_of(&game, MandateKind::FullEdition);
        assert_eq!(mandates.len(), 1);
        assert_eq!(mandates[0].position_target, None);
        assert!(mandates[0].points_floor > 0);
    }

    /// Given club "b" with mandates for both phases of a split season, the first phase finished
    ///       and listed first
    /// When the board looks up the mandate for b's edition
    /// Then it is the phase still being played
    #[test]
    fn the_phase_still_being_played_binds_a_split_season() {
        let mut game = game_with_league(&six_clubs());
        issue_missing_mandates(&mut game);
        let mut first_phase = game.competitions[0].clone();
        first_phase.id = "first-phase".into();
        for fixture in &mut first_phase.fixtures {
            fixture.status = FixtureStatus::Completed;
        }
        game.competitions.push(first_phase);
        let mut finished = mandates_of(&game, MandateKind::FullEdition)
            .into_iter()
            .find(|mandate| mandate.club_id == "b")
            .cloned()
            .unwrap();
        finished.competition_id = "first-phase".into();
        game.board.mandates.insert(0, finished);

        let (mandate, _) = club_edition_mandate(&game, "b", None).expect("b's mandate");

        assert_eq!(mandate.competition_id, game.competitions[0].id);
    }

    /// Given an edition with its mandates, and a manager appointed at club "b" after its third
    ///       league match
    /// When the board issues its mandates
    /// Then the manager gets a contract for the matches left: points only, no place, the stint
    ///      named, and fewer games than the edition
    #[test]
    fn a_manager_taking_over_mid_edition_gets_points_for_the_matches_left() {
        let mut game = game_with_league(&six_clubs());
        issue_missing_mandates(&mut game);
        let third_match = game.competitions[0]
            .fixtures
            .iter()
            .filter(|fixture| fixture.home_team_id == "b" || fixture.away_team_id == "b")
            .map(|fixture| fixture.date.clone())
            .nth(3)
            .unwrap();
        let stint_id = manager_from(&mut game, "b", &third_match[..10]);

        issue_missing_mandates(&mut game);

        let contracts = mandates_of(&game, MandateKind::Remaining);
        assert_eq!(contracts.len(), 1);
        let contract = contracts[0];
        assert_eq!(contract.stint_id, Some(stint_id));
        assert_eq!(contract.position_target, None);
        assert_eq!(contract.games, 7);
        assert!(f64::from(contract.points_floor) <= contract.requested_points);
    }

    /// Given an edition with its mandates, and a manager appointed at club "b" after its third
    ///       league match
    /// When the board issues the contract for the matches left
    /// Then it keeps what the request was built from over those matches: the squad's points and
    ///      last season's form for the matches left (less than the edition's), which with the
    ///      ambition add up to the points asked
    #[test]
    fn a_takeover_contract_keeps_what_its_request_was_built_from() {
        let mut game = game_with_league(&six_clubs());
        issue_missing_mandates(&mut game);
        let third_match = game.competitions[0]
            .fixtures
            .iter()
            .filter(|fixture| fixture.home_team_id == "b" || fixture.away_team_id == "b")
            .map(|fixture| fixture.date.clone())
            .nth(3)
            .unwrap();
        manager_from(&mut game, "b", &third_match[..10]);

        issue_missing_mandates(&mut game);

        let contract = mandates_of(&game, MandateKind::Remaining)[0];
        let basis = contract
            .request_basis
            .expect("the contract keeps its basis");
        assert_its_parts_add_up(contract);
        let edition = game
            .board
            .forecasts
            .iter()
            .find(|forecast| forecast.club_id == "b")
            .unwrap();
        assert!(basis.squad_points < edition.ovr_points);
    }

    /// Asserts that `mandate`'s kept basis and its ambition add up to the points it asks.
    fn assert_its_parts_add_up(mandate: &SeasonMandate) {
        let basis = mandate.request_basis.expect("the mandate keeps its basis");
        let ambition: f64 = mandate.ambition.iter().map(|part| part.points).sum();
        let parts = basis.squad_points + basis.form_points + ambition + basis.season_limit_points;
        assert!(
            (parts - mandate.requested_points).abs() < 1e-9,
            "{basis:?} + {ambition} of ambition should be the {} asked of {}",
            mandate.requested_points,
            mandate.club_id
        );
    }

    /// Given an edition not yet started
    /// When the board issues its mandates
    /// Then each keeps its club's forecast as what its request was built from: the rank, the
    ///      squad's points and last season's form over the edition, none of them held
    #[test]
    fn an_edition_mandate_keeps_its_forecast_as_its_request_basis() {
        let mut game = game_with_league(&six_clubs());

        issue_missing_mandates(&mut game);

        for mandate in mandates_of(&game, MandateKind::FullEdition) {
            let forecast = game
                .board
                .forecasts
                .iter()
                .find(|forecast| forecast.club_id == mandate.club_id)
                .unwrap();
            assert_eq!(
                mandate.request_basis,
                Some(RequestBasis {
                    ovr_rank: forecast.ovr_rank,
                    clubs: forecast.clubs,
                    squad_points: forecast.ovr_points,
                    form_points: forecast.residual_points,
                    season_limit_points: 0.0,
                }),
                "{}",
                mandate.club_id
            );
        }
    }

    /// Sets club `club_id`'s forecast of the edition to be worth `squad_points` and `form_points`.
    fn forecast_worth(game: &mut Game, club_id: &str, squad_points: f64, form_points: f64) {
        let forecast = game
            .board
            .forecasts
            .iter_mut()
            .find(|forecast| forecast.club_id == club_id)
            .unwrap();
        forecast.ovr_points = squad_points;
        forecast.residual_points = form_points;
    }

    /// Club `club_id`'s mandate of `kind`.
    fn mandate_of<'a>(game: &'a Game, club_id: &str, kind: MandateKind) -> &'a SeasonMandate {
        mandates_of(game, kind)
            .into_iter()
            .find(|mandate| mandate.club_id == club_id)
            .unwrap()
    }

    /// Given an edition whose forecast makes club "a" worth more than its ten matches can give
    /// When the board issues its mandates
    /// Then "a" is asked for no more than the 30 points the matches allow, and its basis keeps the
    ///      cut as its own part, so the reasons add up to what is asked
    #[test]
    fn an_edition_request_held_at_the_matches_points_keeps_the_cut_as_a_part() {
        let mut game = game_with_league(&six_clubs());
        forecast_worth(&mut game, "a", 40.0, 2.0);

        issue_missing_mandates(&mut game);

        let mandate = mandate_of(&game, "a", MandateKind::FullEdition);
        assert!(mandate.requested_points <= 30.0);
        assert!(mandate.request_basis.unwrap().season_limit_points < 0.0);
        assert_its_parts_add_up(mandate);
    }

    /// Given an edition whose forecast makes club "f" worth less than nothing, from a dreadful
    ///       last season
    /// When the board issues its mandates
    /// Then "f" is asked for no fewer than 0 points, and its basis keeps the lift as its own part
    #[test]
    fn an_edition_request_held_at_zero_keeps_the_lift_as_a_part() {
        let mut game = game_with_league(&six_clubs());
        forecast_worth(&mut game, "f", 4.0, -40.0);

        issue_missing_mandates(&mut game);

        let mandate = mandate_of(&game, "f", MandateKind::FullEdition);
        assert!(mandate.requested_points >= 0.0);
        assert!(mandate.request_basis.unwrap().season_limit_points > 0.0);
        assert_its_parts_add_up(mandate);
    }

    /// Club "b"'s contract after a manager took over after its third league match, with its
    /// edition forecast carrying `form_points` of last season's form.
    fn takeover_at_b_with_form(form_points: f64) -> Game {
        let mut game = game_with_league(&six_clubs());
        issue_missing_mandates(&mut game);
        let squad_points = game
            .board
            .forecasts
            .iter()
            .find(|forecast| forecast.club_id == "b")
            .unwrap()
            .ovr_points;
        forecast_worth(&mut game, "b", squad_points, form_points);
        let third_match = game.competitions[0]
            .fixtures
            .iter()
            .filter(|fixture| fixture.home_team_id == "b" || fixture.away_team_id == "b")
            .map(|fixture| fixture.date.clone())
            .nth(3)
            .unwrap();
        manager_from(&mut game, "b", &third_match[..10]);
        issue_missing_mandates(&mut game);
        game
    }

    /// Given a takeover at club "b" whose edition form is worth more than its matches left can give
    /// When the board issues the contract for the matches left
    /// Then it asks for all the points those matches allow, and its basis keeps the cut as a part
    #[test]
    fn a_takeover_request_held_at_the_matches_points_keeps_the_cut_as_a_part() {
        let game = takeover_at_b_with_form(100.0);

        let contract = mandate_of(&game, "b", MandateKind::Remaining);
        assert_eq!(contract.requested_points, f64::from(contract.games * 3));
        assert!(contract.request_basis.unwrap().season_limit_points < 0.0);
        assert_its_parts_add_up(contract);
    }

    /// Given a takeover at club "b" whose edition form is worth less than nothing
    /// When the board issues the contract for the matches left
    /// Then it asks for no points below zero, and its basis keeps the lift as a part
    #[test]
    fn a_takeover_request_held_at_zero_keeps_the_lift_as_a_part() {
        let game = takeover_at_b_with_form(-100.0);

        let contract = mandate_of(&game, "b", MandateKind::Remaining);
        assert_eq!(contract.requested_points, 0.0);
        assert!(contract.request_basis.unwrap().season_limit_points > 0.0);
        assert_its_parts_add_up(contract);
    }

    /// Given an edition with its mandates, and an AI manager appointed at club "b" in the tail of
    ///       the day of its first league match, after that match was played
    /// When the board issues its mandates
    /// Then the manager gets a contract for the nine matches left: the first was not his
    #[test]
    fn an_ai_manager_appointed_after_the_days_match_answers_from_the_next_one() {
        let mut game = game_with_league(&six_clubs());
        issue_missing_mandates(&mut game);
        let first_match = first_match_of(&game, "b");
        let stint_id = crate::board_state::open_stint_after_the_days_matches(
            &mut game,
            "mgr-b",
            "b",
            &first_match,
        );

        issue_missing_mandates(&mut game);

        let contracts = mandates_of(&game, MandateKind::Remaining);
        assert_eq!(contracts.len(), 1);
        assert_eq!(contracts[0].stint_id, Some(stint_id));
        assert_eq!(contracts[0].games, 9);
    }

    /// Given an edition with its mandates, and a manager appointed at club "b" on the day of its
    ///       first league match, before it is played, as the user takes a job
    /// When the board issues its mandates
    /// Then the manager gets no contract of their own: the club's mandate for the edition binds
    #[test]
    fn a_manager_appointed_on_the_first_match_day_before_it_answers_for_the_edition() {
        let mut game = game_with_league(&six_clubs());
        issue_missing_mandates(&mut game);
        let first_match = first_match_of(&game, "b");
        manager_from(&mut game, "b", &first_match);

        issue_missing_mandates(&mut game);

        assert!(mandates_of(&game, MandateKind::Remaining).is_empty());
    }

    /// The day of `club_id`'s first league match.
    fn first_match_of(game: &Game, club_id: &str) -> String {
        game.competitions[0]
            .fixtures
            .iter()
            .filter(|fixture| fixture.home_team_id == club_id || fixture.away_team_id == club_id)
            .map(|fixture| fixture.date[..10].to_string())
            .min()
            .unwrap()
    }

    /// Given an edition with its mandates, and a manager appointed at club "b" before its first
    ///       league match
    /// When the board issues its mandates
    /// Then the manager gets no contract of their own: the club's mandate for the edition binds
    #[test]
    fn a_manager_in_charge_from_the_first_match_answers_for_the_whole_edition() {
        let mut game = game_with_league(&six_clubs());
        issue_missing_mandates(&mut game);
        manager_from(&mut game, "b", "2026-09-01");

        issue_missing_mandates(&mut game);

        assert!(mandates_of(&game, MandateKind::Remaining).is_empty());
    }

    const SEASON: u32 = 38;

    /// Twenty requests three points apart, from 85 down to 28, strongest first: a league with no
    /// favourite.
    /// Given a table where only first place stays up, as in a two-club division over another
    /// When a club ranked to be asked for 2nd, and the clear favourite, are held clear of the drop
    /// Then the first is asked for its points alone, not the title, and the favourite for the title
    #[test]
    fn a_table_only_its_winner_survives_asks_the_others_for_points_not_the_title() {
        assert_eq!(capped_target(2, 1), None);
        assert_eq!(capped_target(1, 1), Some(1));
    }

    /// Given a twenty-club league that relegates four, one that relegates none, and a one-club
    ///       table
    /// When the last place clear of the drop is read, and targets are held to it
    /// Then it is 16th, the last place clear of the drop; 20th; and 1st; and a 19th becomes 16th
    ///      while a 3rd stays 3rd
    #[test]
    fn the_board_never_asks_for_a_place_in_the_drop_zone() {
        assert_eq!(capped_target(19, 16), Some(16));
        assert_eq!(capped_target(3, 16), Some(3));
        assert_eq!(last_safe_place(20, 4), 16);
        assert_eq!(last_safe_place(20, 0), 20);
        assert_eq!(last_safe_place(1, 1), 1);
    }

    /// Given tables where none, one or four clubs go down
    /// When the lowest place the board asks for is read
    /// Then it is the last one clear of the drop, and last but one where nobody goes down
    #[test]
    fn no_board_asks_for_last_place() {
        assert_eq!(lowest_place_asked(20, 0), 19);
        assert_eq!(lowest_place_asked(20, 1), 19);
        assert_eq!(lowest_place_asked(20, 4), 16);
    }

    /// Given six clubs in a league from which nobody goes down
    /// When the season's mandates are issued
    /// Then the weakest club is asked for fifth, not for the last place it is ranked in
    #[test]
    fn the_weakest_club_of_a_league_without_relegation_is_asked_to_finish_off_the_bottom() {
        let mut game = game_with_league(&six_clubs());
        assert_eq!(
            RelegationPlaces::new(&game.competitions).of(&game.competitions[0]),
            0
        );

        issue_missing_mandates(&mut game);

        let weakest = mandates_of(&game, MandateKind::FullEdition)
            .into_iter()
            .find(|mandate| mandate.club_id == "f")
            .and_then(|mandate| mandate.position_target);
        assert_eq!(weakest, Some(5));
    }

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

            assert!((total - 210.0).abs() < 1e-6, "{total}");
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

    /// Given a club clear of the league on its rating, whose three nearest rivals the board's
    ///       ambition lifts level with it
    /// When the board sets its targets
    /// Then it is not asked for the title: it must be the clear favourite with the ambition too
    #[test]
    fn a_favourite_the_rivals_ambition_catches_is_not_asked_for_the_title() {
        let mut before_ambition = an_even_league();
        before_ambition[0] = 150.0;
        assert_eq!(
            position_targets(&before_ambition, &before_ambition, SEASON).unwrap()[0],
            1
        );
        let mut requests = before_ambition.clone();
        // A hair below, so the club stays the strict favourite whatever the summing order.
        requests[1..4].fill(149.9);

        let targets = position_targets(&requests, &before_ambition, SEASON).unwrap();

        assert_ne!(targets[0], 1, "{targets:?}");
    }

    /// Given twenty clubs a level three points apart, whose expected finishes bunch toward
    ///       mid-table (the leader is expected about 3rd)
    /// When the board sets its targets
    /// Then each club is asked for the place after its rank: 2nd for the leader, 10th for the
    ///      ninth, last for the last
    #[test]
    fn targets_follow_the_clubs_ranked_by_expected_finish() {
        let targets = position_targets(&an_even_league(), &an_even_league(), SEASON).unwrap();

        let by_rank: Vec<u32> = (0..20).map(|rank| (rank + 2).min(20)).collect();
        assert_eq!(targets, by_rank);
    }

    /// Given a leader eight points clear of the second, expected about 2.5th and more than a
    ///       place ahead of it
    /// When the board sets its targets
    /// Then the leader is asked for the title
    #[test]
    fn a_leader_a_clear_place_ahead_is_asked_for_the_title() {
        let mut requests = an_even_league();
        requests[0] = 90.0;

        let targets = position_targets(&requests, &requests, SEASON).unwrap();

        assert_eq!(targets[0], 1);
    }

    /// Given a leader five points clear of the second, under a place ahead of it
    /// When the board sets its targets
    /// Then the leader is asked for 2nd, not the title
    #[test]
    fn a_leader_less_than_a_place_ahead_is_not_asked_for_the_title() {
        let mut requests = an_even_league();
        requests[0] = 87.0;

        let targets = position_targets(&requests, &requests, SEASON).unwrap();

        assert_eq!(targets[0], 2);
    }

    /// Given three clubs the board asks the same points of, the second of which it rated higher
    ///       before its ambition
    /// When the board sets its targets
    /// Then the second is ranked first; and three clubs level on both are ranked in their order
    #[test]
    fn level_clubs_are_ranked_by_their_request_before_ambition_then_by_their_order() {
        let level = [70.0, 70.0, 70.0];

        let targets = position_targets(&level, &[68.0, 70.0, 60.0], SEASON).unwrap();
        assert_eq!(targets, vec![3, 2, 3]);

        let targets = position_targets(&level, &level, SEASON).unwrap();
        assert_eq!(targets, vec![2, 3, 3]);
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
    /// Then it is asked for a top-half finish, and the weakest club for the place it is ranked in,
    /// before the lowest place a board asks for is applied
    #[test]
    fn the_ninth_of_twenty_is_asked_for_the_top_half() {
        let targets = position_targets(&an_even_league(), &an_even_league(), SEASON).unwrap();

        assert_eq!(targets[8], 10);
        assert_eq!(targets[19], 20);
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
