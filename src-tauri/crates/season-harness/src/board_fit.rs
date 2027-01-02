//! The rows the board's per-match model and season forecast are fitted on (epic #1526, PR 4).
//!
//! For every league of England and Portugal it records:
//!
//! * `BOARD_FIT_MATCH`, one per league match: both clubs' Club OVR as the match day opens (the
//!   players available that day, and the full squad), the board stint each club's manager was on,
//!   whether the result has a match report (`engine`) or lacks one (`scoreline`), and the score.
//! * `BOARD_FIT_EDITION`, one per club and closed league edition: the board's stored forecast
//!   (`game.board.forecasts`), reputation when first seen and at the finish, and final place.
//!
//! `season` counts seasons of the run. `edition` is the league's own season. `reputation_at_end`
//! is the club's reputation on the first day the observer sees the finished table. If the league
//! already restarted that day, this includes changes made during its rollover.
//!
//! The forecast's points come from the model constants of the build that ran, so the fit never
//! reads them: it recomputes the expected points from the Club OVRs with the constants it fits
//! (`scripts/board_fit.py`).
//!
//! Argentina is left out because its two tables follow a different calendar from England's.

use std::collections::{HashMap, HashSet};

use domain::league::standings_in_order;
use ofm_core::club_rating::{Availability, club_ovr};
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;

use crate::driver::SeasonObserver;
use crate::played::{Edition, SeenMatches, editions};

/// The nations whose leagues are measured: they share one calendar.
const NATIONS: [&str; 2] = ["ENG", "PT"];

/// A club in a league edition.
type ClubEdition = (String, String, u32);
type FinalTable = HashMap<String, (usize, u32)>;

/// One club as a match day opened.
#[derive(Clone, Copy, Default)]
struct KickOffSide {
    today: Option<f64>,
    full_strength: Option<f64>,
    stint: Option<u64>,
}

/// The observer that collects the match and edition rows of a board-fit measurement run.
#[derive(Default)]
pub struct BoardFitRows {
    seed: u64,
    scope: &'static str,
    /// The sides of each league fixture, read as the day it was played on opened.
    kick_off: HashMap<(String, u32, String), (KickOffSide, KickOffSide)>,
    /// Each forecast's club reputation on the first day the forecast was seen.
    reputation_at_issue: HashMap<ClubEdition, u32>,
    /// Each finished edition's table: club → (position, reputation at the season's end).
    finished: HashMap<(String, u32), FinalTable>,
    emitted_matches: SeenMatches,
    emitted_editions: HashSet<ClubEdition>,
    rows: Vec<String>,
}

fn is_measured_league(game: &Game, league: &Edition<'_>) -> bool {
    league.is_league()
        && league.participant_ids.first().is_some_and(|club| {
            game.teams
                .iter()
                .any(|team| &team.id == club && NATIONS.contains(&team.football_nation.as_str()))
        })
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

fn rating(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_string(), |ovr| format!("{ovr:.4}"))
}

fn id(value: Option<u64>) -> String {
    value.map_or_else(|| "-".to_string(), |id| id.to_string())
}

/// Whether `rows` holds at least one match and one closed-edition row: a seed that printed
/// neither kind would read as complete to the fit, so the measurement run fails it.
pub fn has_match_and_edition_rows(rows: &[String]) -> bool {
    ["BOARD_FIT_MATCH ", "BOARD_FIT_EDITION "]
        .iter()
        .all(|kind| rows.iter().any(|row| row.starts_with(kind)))
}

impl BoardFitRows {
    /// Creates the observer for `game`, reading the sides of the fixtures of the day that opens.
    /// Construct it before the first day is advanced: earlier days' kick-off ratings are never seen.
    pub fn new(game: &Game, seed: u64, scope: &'static str) -> Self {
        let mut rows = Self {
            seed,
            scope,
            ..Self::default()
        };
        rows.note_new_forecasts(game);
        rows.record_tables(game);
        rows.read_the_day_that_opens(game);
        rows
    }

    /// The rows collected so far. This does not finish a run or check completeness; call
    /// [`has_match_and_edition_rows`] when deciding whether a seed's output is usable.
    pub fn into_rows(self) -> Vec<String> {
        self.rows
    }

    /// Reads both sides of every league fixture of the day the clock now shows, which is the day
    /// the turn processes next: the clock moves on at the end of each day, before the observer
    /// sees it.
    fn read_the_day_that_opens(&mut self, game: &Game) {
        let today = game.clock.today().to_iso();
        let fixtures = game
            .competitions
            .iter()
            .map(Edition::from)
            .filter(|league| is_measured_league(game, league))
            .flat_map(|league| league.fixtures.iter().map(move |fixture| (league, fixture)))
            .filter(|(_, fixture)| {
                fixture.date == today
                    && fixture.result.is_none()
                    && fixture.counts_for_league_standings()
            });
        for (league, fixture) in fixtures {
            let sides = (
                side(game, &fixture.home_team_id),
                side(game, &fixture.away_team_id),
            );
            self.kick_off.insert(
                (league.id.to_owned(), league.season, fixture.id.clone()),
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
        for league in editions(game).filter(|league| is_measured_league(game, league)) {
            for fixture in league
                .fixtures
                .iter()
                .filter(|fixture| fixture.counts_for_league_standings())
            {
                let Some(result) = &fixture.result else {
                    continue;
                };
                if !self.emitted_matches.first_read(&league, fixture) {
                    continue;
                }
                let (home, away) = self
                    .kick_off
                    .remove(&(league.id.to_owned(), league.season, fixture.id.clone()))
                    .unwrap_or_default();
                let report_label = if result.report.is_some() {
                    "engine"
                } else {
                    "scoreline"
                };
                self.rows.push(format!(
                    "BOARD_FIT_MATCH seed={} scope={} season={season} comp={} edition={} fixture={} date={} home={} away={} today_home={} today_away={} full_home={} full_away={} stint_home={} stint_away={} mechanism={report_label} score={}-{}",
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
    }

    fn read_forecasts_and_tables(&mut self, game: &Game, season: u32) {
        self.note_new_forecasts(game);
        self.record_tables(game);
        self.record_closed_editions(game, season);
    }

    fn record_tables(&mut self, game: &Game) {
        for league in editions(game) {
            let key = (league.id.to_owned(), league.season);
            if self.finished.contains_key(&key)
                || !league.is_finished_league()
                || !is_measured_league(game, &league)
            {
                continue;
            }
            let finished = standings_in_order(league.standings)
                .into_iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    let team = game.teams.iter().find(|team| team.id == entry.team_id)?;
                    Some((entry.team_id.clone(), (index + 1, team.reputation)))
                })
                .collect();
            self.finished.insert(key, finished);
        }
    }

    /// The board can drop an older forecast before the user's next rollover.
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

impl SeasonObserver for BoardFitRows {
    fn on_day_end(&mut self, game: &Game, season: u32, _day: u32) {
        self.read_forecasts_and_tables(game, season);
        self.read_the_day_that_opens(game);
    }

    fn on_before_rollover(&mut self, game: &Game, season: u32) {
        self.record_matches(game, season);
        self.read_forecasts_and_tables(game, season);
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, season: u32) {
        self.read_forecasts_and_tables(game, season);
        self.read_the_day_that_opens(game);
    }
}

#[cfg(test)]
mod tests {
    use super::{BoardFitRows, has_match_and_edition_rows};
    use crate::driver::SeasonObserver;
    use domain::board::{ClubEditionForecast, Settlement, Stint};
    use domain::date::Day;
    use domain::league::{
        CompactMatchReport, CompactTeamMatchStats, Fixture, FixtureCompetition, FixtureStatus,
        League, MatchResult,
    };
    use domain::manager::Manager;
    use domain::player::{Injury, Player, PlayerAttributes, Position};
    use domain::team::Team;
    use ofm_core::clock::GameClock;
    use ofm_core::club_rating::{Availability, club_ovr};
    use ofm_core::edition_archive::archive_completed_edition;
    use ofm_core::end_of_season::EndOfSeasonSummary;
    use ofm_core::game::Game;
    use ofm_core::player_rating::formation_slots;

    fn attributes(value: u8) -> PlayerAttributes {
        PlayerAttributes {
            pace: value,
            stamina: value,
            strength: value,
            agility: value,
            passing: value,
            shooting: value,
            tackling: value,
            dribbling: value,
            defending: value,
            positioning: value,
            vision: value,
            decisions: value,
            composure: value,
            aggression: value,
            teamwork: value,
            leadership: value,
            handling: value,
            reflexes: value,
            aerial: value,
        }
    }

    fn club(id: &str, reputation: u32) -> Team {
        let mut team = Team::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "ENG".to_string(),
            "Town".to_string(),
            "Ground".to_string(),
            10_000,
        );
        team.reputation = reputation;
        team
    }

    fn squad(club_id: &str, rating: u8) -> Vec<Player> {
        formation_slots("4-4-2")
            .into_iter()
            .enumerate()
            .map(|(index, position)| {
                let id = format!("{club_id}-{index}");
                let mut player = Player::new(
                    id.clone(),
                    id.clone(),
                    id,
                    "1995-01-01".to_string(),
                    "ENG".to_string(),
                    position,
                    attributes(rating),
                );
                player.team_id = Some(club_id.to_string());
                player.ovr = rating;
                player
            })
            .collect()
    }

    /// A stronger forward who is injured, so today's side is weaker than the full-strength side.
    fn injured_star(club_id: &str, rating: u8) -> Player {
        let id = format!("{club_id}-star");
        let mut player = Player::new(
            id.clone(),
            id.clone(),
            id,
            "1995-01-01".to_string(),
            "ENG".to_string(),
            Position::Forward,
            attributes(rating),
        );
        player.team_id = Some(club_id.to_string());
        player.ovr = rating;
        player.injury = Some(Injury {
            name: "Knock".to_string(),
            days_remaining: 3,
        });
        player
    }

    fn forecast(club_id: &str, season: u32, actual: Option<(u32, u32)>) -> ClubEditionForecast {
        let (actual_points, actual_games) = match actual {
            Some((points, games)) => (Some(points), Some(games)),
            None => (None, None),
        };
        ClubEditionForecast {
            club_id: club_id.to_string(),
            competition_id: "eng-1".to_string(),
            season,
            model_version: 2,
            issued_on: "2026-08-01".to_string(),
            club_ovr: 72.5,
            ovr_rank: 2,
            clubs: 2,
            games: 2,
            ovr_points: 50.25,
            residual_points: -1.5,
            partial: false,
            actual_points,
            actual_games,
            settlement: Some(Settlement::Scoreline),
        }
    }

    fn game(teams: Vec<Team>, players: Vec<Player>) -> Game {
        let clock = GameClock::new(Day::from_ymd(2026, 9, 1).unwrap().noon());
        let manager = Manager::new(
            "mgr".to_string(),
            "A".to_string(),
            "B".to_string(),
            "1980-01-01".to_string(),
            "ENG".to_string(),
        );
        Game::new(clock, manager, teams, players, vec![], vec![])
    }

    fn league(id: &str, season: u32, clubs: &[&str]) -> League {
        let ids: Vec<String> = clubs.iter().map(|club| club.to_string()).collect();
        let mut league = League::new(id.to_string(), id.to_string(), season, &ids);
        league.country_id = Some("ENG".to_string());
        league
    }

    fn scheduled(id: &str, competition: &str, date: &str, home: &str, away: &str) -> Fixture {
        Fixture {
            id: id.to_string(),
            competition_id: competition.to_string(),
            matchday: 1,
            date: date.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            competition: FixtureCompetition::League,
            status: FixtureStatus::Scheduled,
            result: None,
            postponement: None,
        }
    }

    fn stats() -> CompactTeamMatchStats {
        CompactTeamMatchStats {
            possession_pct: 50,
            shots: 0,
            shots_on_target: 0,
            fouls: 0,
            corners: 0,
            yellow_cards: 0,
            red_cards: 0,
        }
    }

    fn complete(fixture: &mut Fixture, home_goals: u8, away_goals: u8, has_report: bool) {
        fixture.status = FixtureStatus::Completed;
        fixture.result = Some(MatchResult {
            home_goals,
            away_goals,
            report: has_report.then(|| CompactMatchReport {
                total_minutes: 90,
                home_stats: stats(),
                away_stats: stats(),
                events: vec![],
            }),
            ..MatchResult::default()
        });
    }

    fn opening() -> Game {
        let mut players = squad("alpha", 75);
        players.extend(squad("beta", 65));
        let mut game = game(vec![club("alpha", 610), club("beta", 480)], players);
        for team in &mut game.teams {
            team.football_nation = "PT".into();
        }
        let mut division = league("pt-1", 2026, &["alpha", "beta"]);
        division.country_id = Some("PT".into());
        division.fixtures = vec![
            scheduled("first", "pt-1", "2026-09-01", "alpha", "beta"),
            scheduled("return", "pt-1", "2026-09-02", "beta", "alpha"),
        ];
        game.competitions.push(division);
        let mut issued = forecast("alpha", 2026, None);
        issued.competition_id = "pt-1".into();
        game.board.forecasts.push(issued);
        game
    }

    fn play_leg(game: &mut Game, index: usize) {
        let league = &mut game.competitions[0];
        let goals = if index == 0 { 1 } else { 3 };
        complete(&mut league.fixtures[index], goals, 0, true);
        league.standings[index].record_result(goals, 0);
        league.standings[1 - index].record_result(0, goals);
        game.clock.advance_days(1);
    }

    fn renew(game: &mut Game) {
        archive_completed_edition(&mut game.edition_archive, &game.competitions[0]).unwrap();
        game.competitions[0] = league("pt-1", 2027, &["alpha", "beta"]);
        game.competitions[0].country_id = Some("PT".into());
    }

    fn rollover(rows: &mut BoardFitRows, game: &Game, season: u32) {
        rows.on_before_rollover(game, season);
        rows.on_season_end(game, &EndOfSeasonSummary::default(), season);
    }

    /// Given a league renewed between its last kick-off and the next daily read
    /// When the user rolls over twice
    /// Then both results keep their kick-off ratings and the one closed forecast keeps the final
    /// place and the reputation first seen at the finish.
    #[test]
    fn an_early_archive_keeps_both_matches_and_one_closed_forecast() {
        let mut game = opening();
        let home = club_ovr(&game, "alpha", Availability::Today).unwrap();
        let mut rows = BoardFitRows::new(&game, 7, "everything");
        play_leg(&mut game, 0);
        game.players = squad("alpha", 70);
        game.players.extend(squad("beta", 65));
        game.teams[0].reputation = 600;
        rows.on_day_end(&game, 1, 1);
        let away = club_ovr(&game, "alpha", Availability::Today).unwrap();
        assert_ne!(home, away);
        play_leg(&mut game, 1);
        renew(&mut game);
        game.players.clear();
        game.teams[0].reputation = 590;
        rows.on_day_end(&game, 1, 2);
        game.teams[0].reputation = 550;
        game.board.forecasts[0].actual_points = Some(3);
        game.board.forecasts[0].actual_games = Some(2);

        rollover(&mut rows, &game, 1);
        rollover(&mut rows, &game, 2);

        let output = rows.into_rows();
        assert_eq!(output.len(), 3, "{output:?}");
        assert!(
            output
                .iter()
                .all(|row| row.contains("season=1 comp=pt-1 edition=2026 "))
        );
        assert!(output.iter().any(|row| row.contains("fixture=first ")
            && row.contains(&format!("today_home={home:.4}"))
            && row.ends_with("score=1-0")));
        assert!(output.iter().any(|row| row.contains("fixture=return ")
            && row.contains(&format!("today_away={away:.4}"))
            && row.ends_with("score=3-0")));
        assert!(output.iter().any(|row| row.starts_with("BOARD_FIT_EDITION ")
            && row.ends_with("reputation_at_issue=610 reputation_at_end=590 position=2 actual=3 actual_games=2")));
    }

    /// Given an archived season and a new season with the same competition and fixture ids
    /// When two rollovers see both seasons
    /// Then neither season hides the other or prints twice.
    #[test]
    fn the_same_league_gives_rows_for_both_archived_and_current_seasons() {
        let mut game = opening();
        play_leg(&mut game, 0);
        play_leg(&mut game, 1);
        let mut next = game.competitions[0].clone();
        next.season = 2027;
        for fixture in &mut next.fixtures {
            fixture.date = fixture.date.replace("2026", "2027");
        }
        renew(&mut game);
        game.competitions[0] = next;
        let issued = &mut game.board.forecasts[0];
        issued.actual_points = Some(3);
        issued.actual_games = Some(2);
        let mut second = issued.clone();
        second.season = 2027;
        game.board.forecasts.push(second);
        let mut rows = BoardFitRows::new(&game, 7, "everything");

        rollover(&mut rows, &game, 2);
        rollover(&mut rows, &game, 3);

        let output = rows.into_rows();
        assert_eq!(output.len(), 6, "{output:?}");
        for year in [2026, 2027] {
            for field in ["fixture=first", "fixture=return", "club=alpha"] {
                let expected = format!("season=2 comp=pt-1 edition={year} {field} ");
                assert_eq!(
                    output.iter().filter(|row| row.contains(&expected)).count(),
                    1,
                    "{output:?}"
                );
            }
        }
    }

    /// Given a league with one result at rollover that finishes before the next read
    /// When the archive holds both legs and the board later drops its forecast
    /// Then only the return match and the closed forecast belong to the second run season.
    #[test]
    fn a_partial_season_keeps_its_later_result_after_renewal() {
        let mut game = opening();
        let mut rows = BoardFitRows::new(&game, 7, "everything");
        play_leg(&mut game, 0);
        rollover(&mut rows, &game, 1);
        play_leg(&mut game, 1);
        renew(&mut game);
        game.board.forecasts[0].actual_points = Some(3);
        game.board.forecasts[0].actual_games = Some(2);
        rows.on_day_end(&game, 2, 1);
        game.board.forecasts.clear();
        rollover(&mut rows, &game, 2);

        let output = rows.into_rows();
        assert_eq!(output.len(), 3, "{output:?}");
        assert!(
            output
                .iter()
                .any(|row| row.contains("season=1 comp=pt-1 edition=2026 fixture=first "))
        );
        assert!(
            output
                .iter()
                .any(|row| row.contains("season=2 comp=pt-1 edition=2026 fixture=return "))
        );
        assert!(output.iter().any(
            |row| row.contains("season=2 comp=pt-1 edition=2026 club=alpha ")
                && row.contains("position=2 ")
        ));
    }

    /// Given two league fixtures, one result with a report and one without
    /// When the squads change after kick-off and the match rows are recorded
    /// Then the rows keep the kick-off ratings, stint and scores and show which result has a report
    #[test]
    fn a_match_row_records_the_kick_off_ratings_stint_and_result() {
        let mut home = club("home", 500);
        home.manager_id = Some("mgr-home".to_string());
        let away = club("away", 500);
        let mut players = squad("home", 80);
        players.extend(squad("away", 60));
        players.push(injured_star("home", 95));
        players.push(injured_star("away", 70));
        let mut game = game(vec![home, away], players);
        game.board.stints.push(Stint {
            id: 9,
            manager_id: "mgr-home".to_string(),
            club_id: "home".to_string(),
            started_on: "2026-07-01".to_string(),
            ..Stint::default()
        });
        let today = game.clock.today().to_iso();
        let mut season = league("eng-1", 1, &["home", "away"]);
        season.fixtures = vec![
            scheduled("fx-scoreline", "eng-1", &today, "home", "away"),
            scheduled("fx-engine", "eng-1", &today, "away", "home"),
        ];
        game.competitions = vec![season];
        let home_today = club_ovr(&game, "home", Availability::Today).expect("home rated");
        let away_today = club_ovr(&game, "away", Availability::Today).expect("away rated");
        let home_full = club_ovr(&game, "home", Availability::FullStrength).expect("home rated");
        let away_full = club_ovr(&game, "away", Availability::FullStrength).expect("away rated");
        assert_ne!(home_today, away_today);
        assert!(
            home_full > home_today,
            "today {home_today} full {home_full}"
        );
        assert!(
            away_full > away_today,
            "today {away_today} full {away_full}"
        );
        let mut rows = BoardFitRows::new(&game, 7, "everything");
        // Both squads drop below eleven after kick-off, so a row recomputed at rollover would
        // read "-" instead of the opening-day ratings.
        game.players
            .retain(|player| player.id != "home-0" && player.id != "away-0");
        complete(&mut game.competitions[0].fixtures[0], 2, 1, false);
        complete(&mut game.competitions[0].fixtures[1], 0, 0, true);

        rows.record_matches(&game, 1);

        let match_rows: Vec<&String> = rows
            .rows
            .iter()
            .filter(|row| row.starts_with("BOARD_FIT_MATCH "))
            .collect();
        assert_eq!(match_rows.len(), 2, "{:?}", rows.rows);
        let without_report = match_rows[0];
        assert!(
            without_report.contains(&format!(
                "seed=7 scope=everything season=1 comp=eng-1 edition=1 fixture=fx-scoreline date={today} home=home away=away"
            )),
            "{without_report}"
        );
        assert!(
            without_report.contains(&format!("today_home={home_today:.4}")),
            "{without_report}"
        );
        assert!(
            without_report.contains(&format!("today_away={away_today:.4}")),
            "{without_report}"
        );
        assert!(
            without_report.contains(&format!("full_home={home_full:.4}")),
            "{without_report}"
        );
        assert!(
            without_report.contains(&format!("full_away={away_full:.4}")),
            "{without_report}"
        );
        assert!(without_report.contains("stint_home=9"), "{without_report}");
        assert!(
            without_report.contains("mechanism=scoreline score=2-1"),
            "{without_report}"
        );
        let with_report = match_rows[1];
        assert!(
            with_report.contains("fixture=fx-engine")
                && with_report.contains("mechanism=engine score=0-0"),
            "{with_report}"
        );
    }

    fn complete_schedule(league: &mut League) {
        league.fixtures = vec![
            scheduled("first", &league.id, "2026-09-01", "home", "away"),
            scheduled("return", &league.id, "2026-09-08", "away", "home"),
        ];
        complete(&mut league.fixtures[0], 2, 0, false);
        complete(&mut league.fixtures[1], 1, 2, false);
    }

    /// Given a club whose forecast was issued while its reputation was 650, and which closed the
    ///       edition top of the table after its reputation fell to 640
    /// When the edition's table and closed forecast are recorded
    /// Then the edition row carries the forecast identity, issue and end reputations, finishing
    ///      position and actual points, and is not emitted twice
    #[test]
    fn an_edition_row_records_the_forecast_identity_and_closed_result() {
        let mut game = game(
            vec![club("home", 650), club("away", 500)],
            [squad("home", 80).as_slice(), squad("away", 60).as_slice()].concat(),
        );
        let mut season = league("eng-1", 1, &["home", "away"]);
        season.standings[0].played = 2;
        season.standings[0].won = 2;
        season.standings[0].points = 6;
        season.standings[0].goals_for = 4;
        season.standings[0].goals_against = 1;
        season.standings[1].played = 2;
        season.standings[1].lost = 2;
        season.standings[1].goals_for = 1;
        season.standings[1].goals_against = 4;
        // The winner is stored second, so finishing position has to be computed from the table.
        season.standings.swap(0, 1);
        game.competitions = vec![season];
        game.board.forecasts = vec![forecast("home", 1, None)];
        let mut rows = BoardFitRows::new(&game, 11, "followed");
        rows.note_new_forecasts(&game);
        game.teams[0].reputation = 640;
        complete_schedule(&mut game.competitions[0]);

        rows.record_tables(&game);
        rows.record_closed_editions(&game, 2);
        assert!(
            rows.rows
                .iter()
                .all(|row| !row.starts_with("BOARD_FIT_EDITION ")),
            "an open forecast has no closed edition row: {:?}",
            rows.rows
        );
        game.board.forecasts[0].actual_points = Some(4);
        game.board.forecasts[0].actual_games = Some(2);
        rows.record_closed_editions(&game, 2);
        rows.record_closed_editions(&game, 2);

        let edition_rows: Vec<&String> = rows
            .rows
            .iter()
            .filter(|row| row.starts_with("BOARD_FIT_EDITION "))
            .collect();
        assert_eq!(edition_rows.len(), 1, "{:?}", rows.rows);
        assert_eq!(
            edition_rows[0],
            "BOARD_FIT_EDITION seed=11 scope=followed season=2 comp=eng-1 edition=1 club=home ovr=72.5000 rank=2 clubs=2 games=2 ovr_points=50.2500 residual_points=-1.5000 partial=false model=2 issued=2026-08-01 reputation_at_issue=650 reputation_at_end=640 position=1 actual=4 actual_games=2"
        );
    }

    /// Given two clubs in one closed edition, each with its own forecast and actual result
    /// When the edition is recorded twice
    /// Then each club gets exactly one edition row with its own identity, issue reputation,
    ///      finishing position and actual points
    #[test]
    fn two_clubs_in_one_edition_each_get_an_edition_row() {
        let mut game = game(vec![club("home", 650), club("away", 500)], vec![]);
        let mut season = league("eng-1", 1, &["home", "away"]);
        season.standings[0].points = 4;
        season.standings[1].points = 3;
        season.standings.swap(0, 1);
        game.competitions = vec![season];
        game.board.forecasts = vec![
            forecast("home", 1, Some((4, 2))),
            forecast("away", 1, Some((3, 2))),
        ];
        let mut rows = BoardFitRows::new(&game, 12, "everything");
        complete_schedule(&mut game.competitions[0]);
        rows.note_new_forecasts(&game);
        rows.record_tables(&game);
        rows.record_closed_editions(&game, 3);
        rows.record_closed_editions(&game, 3);

        let edition_rows: Vec<&String> = rows
            .rows
            .iter()
            .filter(|row| row.starts_with("BOARD_FIT_EDITION "))
            .collect();
        assert_eq!(edition_rows.len(), 2, "{:?}", rows.rows);
        let home = edition_rows
            .iter()
            .find(|row| row.contains(" club=home "))
            .expect("home row");
        assert!(home.contains("season=3 comp=eng-1 edition=1"), "{home}");
        assert!(home.contains("reputation_at_issue=650"), "{home}");
        assert!(
            home.contains("position=1 actual=4 actual_games=2"),
            "{home}"
        );
        let away = edition_rows
            .iter()
            .find(|row| row.contains(" club=away "))
            .expect("away row");
        assert!(away.contains("reputation_at_issue=500"), "{away}");
        assert!(
            away.contains("position=2 actual=3 actual_games=2"),
            "{away}"
        );
    }

    /// Given the same club forecast in two successive editions with different actual results
    /// When both closed editions are recorded twice
    /// Then one row per edition survives, each carrying its own position and actual points
    #[test]
    fn consecutive_editions_for_one_club_each_keep_a_row() {
        let mut game = game(vec![club("home", 650), club("away", 500)], vec![]);
        let mut season = league("eng-1", 1, &["home", "away"]);
        season.standings[0].points = 6;
        season.standings[1].points = 3;
        game.competitions = vec![season];
        game.board.forecasts = vec![
            forecast("home", 1, Some((4, 2))),
            forecast("home", 2, Some((6, 2))),
        ];
        let mut rows = BoardFitRows::new(&game, 13, "everything");
        complete_schedule(&mut game.competitions[0]);
        rows.note_new_forecasts(&game);
        rows.record_tables(&game);
        game.competitions[0].season = 2;
        game.competitions[0].standings[0].points = 3;
        game.competitions[0].standings[1].points = 6;
        rows.record_tables(&game);
        rows.record_closed_editions(&game, 3);
        rows.record_closed_editions(&game, 3);

        let edition_rows: Vec<&String> = rows
            .rows
            .iter()
            .filter(|row| row.starts_with("BOARD_FIT_EDITION "))
            .collect();
        assert_eq!(edition_rows.len(), 2, "{:?}", rows.rows);
        let first = edition_rows
            .iter()
            .find(|row| row.contains(" edition=1 "))
            .expect("edition 1 row");
        assert!(
            first.contains("season=3 comp=eng-1 edition=1 club=home"),
            "{first}"
        );
        assert!(
            first.contains("position=1 actual=4 actual_games=2"),
            "{first}"
        );
        let second = edition_rows
            .iter()
            .find(|row| row.contains(" edition=2 "))
            .expect("edition 2 row");
        assert!(
            second.contains("season=3 comp=eng-1 edition=2 club=home"),
            "{second}"
        );
        assert!(
            second.contains("position=2 actual=6 actual_games=2"),
            "{second}"
        );
    }

    /// Given a seed's output with neither, either one, or both row kinds
    /// When the measurement run checks whether it is complete
    /// Then only output holding both a match and an edition row is accepted
    #[test]
    fn a_seed_needs_both_match_and_edition_rows() {
        let match_row = "BOARD_FIT_MATCH seed=1".to_string();
        let edition_row = "BOARD_FIT_EDITION seed=1".to_string();

        assert!(!has_match_and_edition_rows(&[]));
        assert!(!has_match_and_edition_rows(std::slice::from_ref(
            &match_row
        )));
        assert!(!has_match_and_edition_rows(std::slice::from_ref(
            &edition_row
        )));
        assert!(has_match_and_edition_rows(&[match_row, edition_row]));
    }
}
