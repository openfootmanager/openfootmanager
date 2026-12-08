//! The rows the board's per-match model and season forecast are fitted on (epic #1526, PR 4).
//!
//! One run per seed of the gate world for [`SEASONS`] seasons. For every league of England and
//! Portugal it prints:
//!
//! * `BOARD_FIT_MATCH`, one per league match: both clubs' Club OVR as the match day opens (the
//!   players available that day, and the full squad), the board stint each club's manager was on,
//!   how the match was settled (`engine`, with a match report, or `scoreline`), and the score.
//! * `BOARD_FIT_EDITION`, one per club and closed league edition: the board's stored forecast
//!   (`game.board.forecasts`), the club's reputation when the forecast was issued and when the
//!   season ended, and where it finished.
//!
//! The forecast's points come from the model constants of the build that ran, so the fit never
//! reads them: it recomputes the expected points from the Club OVRs with the constants it fits
//! (`scripts/board_fit.py`).
//!
//! Argentina is left out: its split season is not at its end at England's rollover.
//!
//! * `BOARD_FIT_SEEDS`: an inclusive range, `21-32` by default (the fitting seeds of the design;
//!   33 to 40 validate, 41 to 50 are kept for the final confirmation).
//! * `BOARD_AI_SCOPE=followed`: what a career gets, the player's competitions in full and the rest
//!   settled by scoreline. By default every club is simulated in full.
//!
//! Measurement only: the test is `#[ignore]`d and prints its rows, so it runs outside the PR gate,
//! in release mode:
//!
//! `cargo test --release -p season-harness --test measure_board_fit -- --ignored --nocapture`

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use domain::league::{CompetitionType, Fixture, League, StandingEntry};
use ofm_core::club_rating::{Availability, club_ovr};
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::worlds::{Scope, WorldSpec};

const SEASONS: u32 = 5;
/// The nations whose leagues are measured: they share one calendar.
const NATIONS: [&str; 2] = ["ENG", "PT"];

/// A league edition: its competition and its season.
type Edition = (String, u32);
/// A club in a league edition.
type ClubEdition = (String, String, u32);

/// One club as a match day opened.
#[derive(Clone, Copy, Default)]
struct KickOffSide {
    today: Option<f64>,
    full_strength: Option<f64>,
    stint: Option<u64>,
}

#[derive(Default)]
struct FitRows {
    seed: u64,
    scope: &'static str,
    /// The sides of each league fixture, read as the day it was played on opened.
    kick_off: HashMap<(String, u32, String), (KickOffSide, KickOffSide)>,
    /// Each forecast's club reputation on the first day the forecast was seen.
    reputation_at_issue: HashMap<ClubEdition, u32>,
    /// Each finished edition's table: club → (position, reputation at the season's end).
    finished: HashMap<Edition, HashMap<String, (usize, u32)>>,
    emitted_editions: HashSet<ClubEdition>,
    rows: Vec<String>,
}

fn is_measured_league(game: &Game, league: &League) -> bool {
    league.kind == CompetitionType::League
        && league.participant_ids.first().is_some_and(|club| {
            game.teams
                .iter()
                .any(|team| &team.id == club && NATIONS.contains(&team.football_nation.as_str()))
        })
}

fn measured_leagues(game: &Game) -> impl Iterator<Item = &League> {
    game.competitions
        .iter()
        .filter(|league| is_measured_league(game, league))
}

/// The open board stint of the manager in charge of `club`.
fn open_stint(game: &Game, club: &str) -> Option<u64> {
    let manager = game
        .teams
        .iter()
        .find(|team| team.id == club)?
        .manager_id
        .as_deref()?;
    game.board
        .stints
        .iter()
        .find(|stint| {
            stint.ended_on.is_none() && stint.manager_id == manager && stint.club_id == club
        })
        .map(|stint| stint.id)
}

fn side(game: &Game, club: &str) -> KickOffSide {
    KickOffSide {
        today: club_ovr(game, club, Availability::Today),
        full_strength: club_ovr(game, club, Availability::FullStrength),
        stint: open_stint(game, club),
    }
}

/// The table in finishing order: points, then goal difference, then goals scored.
fn table(league: &League) -> Vec<&StandingEntry> {
    let mut entries: Vec<&StandingEntry> = league.standings.iter().collect();
    entries.sort_by(|a, b| {
        let gd =
            |entry: &StandingEntry| i64::from(entry.goals_for) - i64::from(entry.goals_against);
        b.points
            .cmp(&a.points)
            .then_with(|| gd(b).cmp(&gd(a)))
            .then_with(|| b.goals_for.cmp(&a.goals_for))
    });
    entries
}

fn rating(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_string(), |ovr| format!("{ovr:.4}"))
}

fn id(value: Option<u64>) -> String {
    value.map_or_else(|| "-".to_string(), |id| id.to_string())
}

impl FitRows {
    fn new(game: &Game, seed: u64, scope: &'static str) -> Self {
        let mut rows = Self {
            seed,
            scope,
            ..Self::default()
        };
        rows.read_the_day_that_opens(game);
        rows
    }

    /// Reads both sides of every league fixture of the day the clock now shows, which is the day
    /// the turn processes next: the clock moves on at the end of each day, before the observer
    /// sees it.
    fn read_the_day_that_opens(&mut self, game: &Game) {
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        let fixtures: Vec<(&League, &Fixture)> = measured_leagues(game)
            .flat_map(|league| league.fixtures.iter().map(move |fixture| (league, fixture)))
            .filter(|(_, fixture)| {
                fixture.date == today
                    && fixture.result.is_none()
                    && fixture.counts_for_league_standings()
            })
            .collect();
        for (league, fixture) in fixtures {
            let sides = (
                side(game, &fixture.home_team_id),
                side(game, &fixture.away_team_id),
            );
            self.kick_off.insert(
                (league.id.clone(), league.season, fixture.id.clone()),
                sides,
            );
        }
    }

    fn note_new_forecasts(&mut self, game: &Game) {
        for forecast in &game.board.forecasts {
            let key = (
                forecast.club_id.clone(),
                forecast.competition_id.clone(),
                forecast.season,
            );
            if self.reputation_at_issue.contains_key(&key) {
                continue;
            }
            if let Some(team) = game.teams.iter().find(|team| team.id == forecast.club_id) {
                self.reputation_at_issue.insert(key, team.reputation);
            }
        }
    }

    fn record_matches(&mut self, game: &Game, season: u32) {
        let mut rows = Vec::new();
        for league in measured_leagues(game) {
            for fixture in league
                .fixtures
                .iter()
                .filter(|fixture| fixture.counts_for_league_standings())
            {
                let Some(result) = &fixture.result else {
                    continue;
                };
                let (home, away) = self
                    .kick_off
                    .get(&(league.id.clone(), league.season, fixture.id.clone()))
                    .copied()
                    .unwrap_or_default();
                let mechanism = if result.report.is_some() {
                    "engine"
                } else {
                    "scoreline"
                };
                rows.push(format!(
                    "BOARD_FIT_MATCH seed={} scope={} season={season} comp={} edition={} fixture={} date={} home={} away={} today_home={} today_away={} full_home={} full_away={} stint_home={} stint_away={} mechanism={mechanism} score={}-{}",
                    self.seed,
                    self.scope,
                    league.id,
                    league.season,
                    fixture.id,
                    fixture.date,
                    fixture.home_team_id,
                    fixture.away_team_id,
                    rating(home.today),
                    rating(away.today),
                    rating(home.full_strength),
                    rating(away.full_strength),
                    id(home.stint),
                    id(away.stint),
                    result.home_goals,
                    result.away_goals,
                ));
            }
        }
        self.rows.extend(rows);
    }

    fn record_tables(&mut self, game: &Game) {
        for league in measured_leagues(game) {
            let finished: HashMap<String, (usize, u32)> = table(league)
                .into_iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    let team = game.teams.iter().find(|team| team.id == entry.team_id)?;
                    Some((entry.team_id.clone(), (index + 1, team.reputation)))
                })
                .collect();
            self.finished
                .insert((league.id.clone(), league.season), finished);
        }
    }

    /// Every forecast the rollover closed, once.
    fn record_closed_editions(&mut self, game: &Game, season: u32) {
        for forecast in &game.board.forecasts {
            let (Some(actual), Some(actual_games)) =
                (forecast.actual_points, forecast.actual_games)
            else {
                continue;
            };
            let edition = (forecast.competition_id.clone(), forecast.season);
            let Some(finished) = self.finished.get(&edition) else {
                continue;
            };
            let key = (
                forecast.club_id.clone(),
                forecast.competition_id.clone(),
                forecast.season,
            );
            if !self.emitted_editions.insert(key.clone()) {
                continue;
            }
            let (position, reputation_at_end) = finished.get(&forecast.club_id).copied().map_or(
                ("-".to_string(), "-".to_string()),
                |(position, reputation)| (position.to_string(), reputation.to_string()),
            );
            let reputation_at_issue = self
                .reputation_at_issue
                .get(&key)
                .map_or_else(|| "-".to_string(), u32::to_string);
            self.rows.push(format!(
                    "BOARD_FIT_EDITION seed={} scope={} season={season} comp={} edition={} club={} ovr={:.4} rank={} clubs={} games={} ovr_points={:.4} residual_points={:.4} partial={} model={} issued={} reputation_at_issue={reputation_at_issue} reputation_at_end={reputation_at_end} position={position} actual={actual} actual_games={actual_games}",
                    self.seed,
                    self.scope,
                    forecast.competition_id,
                    forecast.season,
                    forecast.club_id,
                    forecast.club_ovr,
                    forecast.ovr_rank,
                    forecast.clubs,
                    forecast.games,
                    forecast.ovr_points,
                    forecast.residual_points,
                    forecast.partial,
                    forecast.model_version,
                    forecast.issued_on,
                ));
        }
    }
}

impl SeasonObserver for FitRows {
    fn on_day_end(&mut self, game: &Game, _season: u32, _day: u32) {
        self.note_new_forecasts(game);
        self.read_the_day_that_opens(game);
    }

    fn on_before_rollover(&mut self, game: &Game, season: u32) {
        self.note_new_forecasts(game);
        self.record_matches(game, season);
        self.record_tables(game);
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, season: u32) {
        self.record_closed_editions(game, season);
        self.note_new_forecasts(game);
        self.read_the_day_that_opens(game);
    }
}

/// The scope of the run: every club in full by default; `BOARD_AI_SCOPE=followed` gives what a
/// career gets.
fn scope() -> (Scope, &'static str) {
    match std::env::var("BOARD_AI_SCOPE").as_deref() {
        Ok("followed") => (Scope::Followed, "followed"),
        _ => (Scope::Everything, "everything"),
    }
}

/// The seeds in `BOARD_FIT_SEEDS`, an inclusive range such as `21-32`, 21 to 32 by default.
fn seeds() -> Vec<u64> {
    let range = std::env::var("BOARD_FIT_SEEDS").unwrap_or_else(|_| "21-32".to_string());
    let (first, last) = range
        .split_once('-')
        .and_then(|(first, last)| Some((first.parse::<u64>().ok()?, last.parse::<u64>().ok()?)))
        .unwrap_or_else(|| panic!("BOARD_FIT_SEEDS is a range such as 21-32, not {range:?}"));
    (first..=last).collect()
}

fn seasons() -> u32 {
    std::env::var("BOARD_FIT_SEASONS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(SEASONS)
}

fn run(seed: u64) -> Result<Vec<String>, String> {
    let (scope, scope_name) = scope();
    let mut game = WorldSpec::gate(seed).with_scope(scope).build()?;
    let mut rows = FitRows::new(&game, seed, scope_name);
    run_seasons(&mut game, RunOptions::seasons(seasons()), &mut rows)
        .map_err(|error| error.to_string())?;
    Ok(rows.rows)
}

fn run_in_parallel<J: Sync, R: Send>(jobs: &[J], work: impl Fn(&J) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism()
        .map_or(4, usize::from)
        .min(jobs.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(job) = jobs.get(index) else { break };
                    let result = work(job);
                    results
                        .lock()
                        .expect("no worker panicked")
                        .push((index, result));
                }
            });
        }
    });
    let mut results = results.into_inner().expect("no worker panicked");
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

/// Given the gate world on the seeds of `BOARD_FIT_SEEDS`
/// When it plays five seasons
/// Then one row is printed per English and Portuguese league match and per closed club-edition
///      forecast, for the offline fit of the board's model.
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn the_rows_the_boards_model_is_fitted_on() {
    let seeds = seeds();
    let mut failed = Vec::new();
    for (seed, rows) in seeds.iter().zip(run_in_parallel(&seeds, |seed| run(*seed))) {
        match rows {
            // A seed that played its seasons but printed no match or no edition rows would read
            // as complete to the fit, so it fails like a seed that could not be played.
            Ok(rows)
                if !["BOARD_FIT_MATCH ", "BOARD_FIT_EDITION "]
                    .iter()
                    .all(|kind| rows.iter().any(|row| row.starts_with(kind))) =>
            {
                println!("BOARD_FIT seed {seed}: RUN FAILED: no match or no edition rows");
                failed.push(*seed);
            }
            Ok(rows) => rows.iter().for_each(|row| println!("{row}")),
            Err(error) => {
                println!("BOARD_FIT seed {seed}: RUN FAILED: {error}");
                failed.push(*seed);
            }
        }
    }
    // A fit on a log missing a seed would look complete, so a failed seed fails the run.
    assert!(failed.is_empty(), "seeds that failed: {failed:?}");
}
