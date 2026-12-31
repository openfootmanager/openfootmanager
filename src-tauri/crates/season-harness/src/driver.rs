//! The season loop: the one place the harness advances the game.
//!
//! Every day is `ofm_core::turn::process_day`, and every rollover is
//! `ofm_core::end_of_season::advance_to_next_season` — the same two entry
//! points the game calls — so a run cannot drift from what a player's game does.
//! The loop mirrors no orchestration of its own beyond "until the season is
//! complete".
//!
//! A day on which the player's own club plays can go either of two ways in the
//! game: `process_day` plays it in the batch, or the player's fixture is played
//! on the live engine and the day finished around it. [`DayPath`] picks, and the
//! live one goes through `ofm_core::matchday` — the function the application's
//! own delegate branch calls — rather than a sequence of the harness's own, so
//! there is nothing here to drift from it.

use std::fmt;

use chrono::NaiveDate;
use domain::league::FixtureStatus;
use domain::stats::StatsState;
use ofm_core::end_of_season::{self, EndOfSeasonSummary};
use ofm_core::firing;
use ofm_core::game::Game;
use ofm_core::job_offers;
use ofm_core::matchday;
use ofm_core::turn;
use ofm_core::world;

use crate::invariants::Violation;

/// A season that takes longer than this has stalled. There is no timeout on the
/// CI jobs that run this, so without a cap a season that never completes would
/// hold a runner until GitHub's own ceiling. A real season, with the gap before
/// the next one, is well inside a year.
pub const DEFAULT_MAX_DAYS_PER_SEASON: u32 = 450;

/// Satisfaction the harness holds the manager above. The firing thresholds are
/// private constants in `ofm_core::firing` (the highest is 25), so this sits
/// well clear of all of them rather than copying a number that could change.
const TENURE_FLOOR: u8 = 60;

/// Watches a run. Every method has a default so an observer implements only the
/// moments it cares about.
pub trait SeasonObserver {
    /// After each simulated day. `day` counts from 1 within the season.
    fn on_day_end(&mut self, _game: &Game, _season: u32, _day: u32) {}

    /// The season is complete and has not yet been rolled over: the last moment
    /// the state that is about to be replaced can be read.
    fn on_before_rollover(&mut self, _game: &Game, _season: u32) {}

    /// After the rollover, with the summary of the season that just ended.
    fn on_season_end(&mut self, _game: &Game, _summary: &EndOfSeasonSummary, _season: u32) {}

    /// After all observers have recorded the season, a bound can stop the run.
    fn check_season(&self, _season: u32) -> Result<(), Violation> {
        Ok(())
    }

    /// For each match the day applied, in the order they were applied: what the game hands the
    /// stats store. Told before `on_day_end`.
    fn on_stats_captured(&mut self, _stats: &StatsState) {}
}

impl<T: SeasonObserver + ?Sized> SeasonObserver for &mut T {
    fn check_season(&self, season: u32) -> Result<(), Violation> {
        (**self).check_season(season)
    }

    fn on_day_end(&mut self, game: &Game, season: u32, day: u32) {
        (**self).on_day_end(game, season, day);
    }

    fn on_before_rollover(&mut self, game: &Game, season: u32) {
        (**self).on_before_rollover(game, season);
    }

    fn on_season_end(&mut self, game: &Game, summary: &EndOfSeasonSummary, season: u32) {
        (**self).on_season_end(game, summary, season);
    }

    fn on_stats_captured(&mut self, stats: &StatsState) {
        (**self).on_stats_captured(stats);
    }
}

/// Two observers watching one run, told in order.
impl<A: SeasonObserver, B: SeasonObserver> SeasonObserver for (A, B) {
    fn check_season(&self, season: u32) -> Result<(), Violation> {
        self.0.check_season(season)?;
        self.1.check_season(season)
    }

    fn on_day_end(&mut self, game: &Game, season: u32, day: u32) {
        self.0.on_day_end(game, season, day);
        self.1.on_day_end(game, season, day);
    }

    fn on_before_rollover(&mut self, game: &Game, season: u32) {
        self.0.on_before_rollover(game, season);
        self.1.on_before_rollover(game, season);
    }

    fn on_season_end(&mut self, game: &Game, summary: &EndOfSeasonSummary, season: u32) {
        self.0.on_season_end(game, summary, season);
        self.1.on_season_end(game, summary, season);
    }

    fn on_stats_captured(&mut self, stats: &StatsState) {
        self.0.on_stats_captured(stats);
        self.1.on_stats_captured(stats);
    }
}

/// How a day on which the player's own club has a fixture is played.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayPath {
    /// `turn::process_day`, which plays the player's fixture with the rest.
    Batch,
    /// The fixture goes through `ofm_core::matchday::play_user_matchday_with_capture`:
    /// the live engine, with benches and both managers, finished with the day's tail.
    /// It is played with no one deciding in the match, so this covers the day's
    /// apply-and-finish sequence and not a steppable `Live` session.
    UserMatchLive,
}

/// The manager leaves their club for the strongest club of another country.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClubMove {
    /// Their first day at the new club: it is played with them in charge.
    pub on: NaiveDate,
    /// The football nation they go to, by its code.
    pub nation: &'static str,
}

#[derive(Debug, Clone)]
pub struct RunOptions {
    pub seasons: u32,
    pub day_path: DayPath,
    /// Days a season may take before the run gives up on it.
    pub max_days_per_season: u32,
    /// Hold the manager's satisfaction above the firing thresholds, before every
    /// day and the rollover. The game checks the manager's job on every day of
    /// the turn, so a run long enough will eventually sack a mid-table club's
    /// manager; and a manager with no club turns every later rollover into a
    /// silent no-op, so the harness would keep running and test nothing. This is
    /// a deliberate deviation from the game, like `moves` and `without_a_club`: a scaffold of
    /// the harness (its manager makes no decisions), not a hidden bug, so no issue
    /// is filed for it. `a_manager_the_board_would_sack_is_reported_when_nothing_holds_them_on`
    /// in `tests/gate.rs` covers a run without it.
    pub keep_manager_employed: bool,
    /// Clubs the manager moves to during the run, in any order. A move due once a season is
    /// complete is made after its rollover. The new club never turns them down, and its own
    /// manager is sacked to make room. Empty for a career at one club.
    pub moves: Vec<ClubMove>,
    /// The manager is out of work for the whole run: they leave their club before the first day,
    /// answer no offer, and the run does not stop for want of a club.
    pub without_a_club: bool,
}

impl RunOptions {
    pub fn seasons(seasons: u32) -> Self {
        Self {
            seasons,
            max_days_per_season: DEFAULT_MAX_DAYS_PER_SEASON,
            day_path: DayPath::Batch,
            keep_manager_employed: true,
            moves: Vec::new(),
            without_a_club: false,
        }
    }
}

#[derive(Debug)]
pub enum HarnessError {
    Bound(Violation),
    /// A season did not complete within [`RunOptions::max_days_per_season`]. `unfinished`
    /// names each competition still holding a scheduled fixture, which is what
    /// turns "it hung" into a bug someone can file.
    Stalled {
        season: u32,
        days: u32,
        unfinished: Vec<String>,
    },
    /// The manager lost the club. With the tenure guard on this is a bug in the
    /// harness or the game, and is reported rather than run through.
    ManagerLost {
        season: u32,
        day: Option<u32>,
    },
    /// The live path refused a day the player's club was due to play.
    LiveDay {
        season: u32,
        day: u32,
        reason: String,
    },
    /// A planned move could not be made.
    Move {
        planned: ClubMove,
        reason: String,
    },
    /// The game refused the rollover, although the driver only asks once the
    /// season is complete.
    Rollover {
        season: u32,
        reason: String,
    },
}

impl fmt::Display for HarnessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bound(violation) => violation.fmt(f),
            Self::Stalled {
                season,
                days,
                unfinished,
            } => write!(
                f,
                "season {season} did not complete in {days} days; unfinished: {unfinished:?}"
            ),
            Self::ManagerLost { season, day } => {
                write!(
                    f,
                    "the manager lost the club in season {season} (day {day:?})"
                )
            }
            Self::LiveDay {
                season,
                day,
                reason,
            } => write!(
                f,
                "the live path refused season {season} day {day}: {reason}"
            ),
            Self::Move { planned, reason } => write!(
                f,
                "the move to {} on {} was refused: {reason}",
                planned.nation, planned.on
            ),
            Self::Rollover { season, reason } => {
                write!(f, "the game refused to roll season {season} over: {reason}")
            }
        }
    }
}

impl std::error::Error for HarnessError {}

/// What a run did, so a caller can tell the path it asked for was the path taken.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunSummary {
    pub days: u32,
    /// Days on which the player's own match went through `ofm_core::matchday`.
    pub live_days: u32,
    /// Moves made, of those in [`RunOptions::moves`]: a run can end before one is due.
    pub moves: u32,
}

/// Play `options.seasons` consecutive seasons, telling `observer` as it goes.
pub fn run_seasons(
    game: &mut Game,
    options: RunOptions,
    observer: &mut impl SeasonObserver,
) -> Result<RunSummary, HarnessError> {
    let mut summary = RunSummary::default();
    let mut moves = options.moves;
    moves.sort_by_key(|planned| planned.on);
    let mut moves = moves.into_iter().peekable();
    if options.without_a_club {
        leave_the_club(game);
    }
    for season in 1..=options.seasons {
        let mut day = 0;
        while !end_of_season::is_season_complete(game) {
            let today = game.clock.current_date.date_naive();
            if let Some(planned) = moves.next_if(|planned| planned.on <= today) {
                move_to_strongest_club(game, planned)?;
                summary.moves += 1;
                // The new club's season can be over already, so ask again before playing a day.
                continue;
            }
            day += 1;
            if day > options.max_days_per_season {
                return Err(HarnessError::Stalled {
                    season,
                    days: options.max_days_per_season,
                    unfinished: unfinished_competitions(game),
                });
            }
            if options.keep_manager_employed {
                keep_employed(game);
            }
            summary.days += 1;
            let mut captured = Vec::new();
            if advance_one_day(game, options.day_path, season, day, &mut captured)? {
                summary.live_days += 1;
            }
            for stats in &captured {
                observer.on_stats_captured(stats);
            }
            if !options.without_a_club {
                require_employed(game, season, Some(day))?;
            }
            observer.on_day_end(game, season, day);
        }

        observer.on_before_rollover(game, season);
        if options.keep_manager_employed {
            keep_employed(game);
        }
        let rollover = end_of_season::advance_to_next_season(game)
            .map_err(|reason| HarnessError::Rollover { season, reason })?;
        if !options.without_a_club {
            require_employed(game, season, None)?;
        }
        observer.on_season_end(game, &rollover, season);
        observer.check_season(season).map_err(HarnessError::Bound)?;
    }
    Ok(summary)
}

fn advance_one_day(
    game: &mut Game,
    path: DayPath,
    season: u32,
    day: u32,
    captured: &mut Vec<StatsState>,
) -> Result<bool, HarnessError> {
    let fixture = match path {
        DayPath::Batch => None,
        DayPath::UserMatchLive => {
            let today = game.clock.current_date.format("%Y-%m-%d").to_string();
            game.scheduled_user_fixture_on(&today)
        }
    };
    match fixture {
        Some((competition_index, fixture_index)) => {
            matchday::play_user_matchday_with_capture(
                game,
                competition_index,
                fixture_index,
                &mut |stats| captured.push(stats),
            )
            .map_err(|reason| HarnessError::LiveDay {
                season,
                day,
                reason,
            })?;
            Ok(true)
        }
        None => {
            turn::process_day_with_capture(game, &mut |stats| captured.push(stats));
            Ok(false)
        }
    }
}

/// The manager is out of work and the club looks for another, as after a sacking in the game, but
/// with no letter and no news of it.
fn leave_the_club(game: &mut Game) {
    let today = game.clock.today().to_iso();
    for club in &mut game.teams {
        if club.manager_id.as_deref() == Some(game.manager.id.as_str()) {
            club.manager_id = None;
        }
    }
    for stint in &mut game.board.stints {
        if stint.manager_id == game.manager.id && stint.ended_on.is_none() {
            stint.ended_on = Some(today.clone());
        }
    }
    game.manager.fire(&today);
    game.sync_user_manager_record();
}

/// The club's own manager goes first, by the game's sacking: a club has to be vacant to hire.
fn move_to_strongest_club(game: &mut Game, planned: ClubMove) -> Result<(), HarnessError> {
    let Some(club) = world::strongest_club(&game.teams, planned.nation).map(str::to_string) else {
        let reason = format!("the world has no {} club", planned.nation);
        return Err(HarnessError::Move { planned, reason });
    };
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    firing::fire_ai_manager_for_team(game, &club, &today);
    match job_offers::switch_manager_team(game, &club, &today) {
        Ok(_) => Ok(()),
        Err(reason) => Err(HarnessError::Move { planned, reason }),
    }
}

fn keep_employed(game: &mut Game) {
    game.manager.satisfaction = game.manager.satisfaction.max(TENURE_FLOOR);
    game.manager.warning_stage = 0;
}

fn require_employed(game: &Game, season: u32, day: Option<u32>) -> Result<(), HarnessError> {
    if game.manager.team_id.is_none() {
        return Err(HarnessError::ManagerLost { season, day });
    }
    Ok(())
}

fn unfinished_competitions(game: &Game) -> Vec<String> {
    game.competitions
        .iter()
        .filter_map(|competition| {
            let scheduled: Vec<&str> = competition
                .fixtures
                .iter()
                .filter(|fixture| fixture.status == FixtureStatus::Scheduled)
                .map(|fixture| fixture.date.as_str())
                .collect();
            let next = scheduled.iter().min()?;
            Some(format!(
                "{}: {} scheduled, next on {next}",
                competition.id,
                scheduled.len()
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worlds::WorldSpec;
    use chrono::Duration;
    use domain::league::MatchResult;

    /// The nation of the manager's club after each day, and how often a season was rolled over.
    #[derive(Default)]
    struct Whereabouts {
        nations: Vec<String>,
        rollovers: usize,
    }

    impl SeasonObserver for Whereabouts {
        fn on_day_end(&mut self, game: &Game, _season: u32, _day: u32) {
            self.nations.push(nation_of_the_managers_club(game));
        }

        fn on_season_end(&mut self, _game: &Game, _summary: &EndOfSeasonSummary, _season: u32) {
            self.rollovers += 1;
        }
    }

    fn nation_of_the_managers_club(game: &Game) -> String {
        let club = game.manager.team_id.as_deref();
        game.teams
            .iter()
            .find(|team| Some(team.id.as_str()) == club)
            .map(|team| team.football_nation.clone())
            .expect("the manager has a club")
    }

    fn moving_after(game: &Game, days: i64, nation: &'static str) -> ClubMove {
        ClubMove {
            on: game.clock.current_date.date_naive() + Duration::days(days),
            nation,
        }
    }

    /// Given a manager in England with a move to Portugal planned two days on
    /// When four days are played
    /// Then they are in England for two days and in Portugal from the third
    #[test]
    fn a_planned_move_is_made_on_its_day() {
        let mut game = WorldSpec::gate(1).build().expect("the world builds");
        let options = RunOptions {
            max_days_per_season: 4,
            moves: vec![moving_after(&game, 2, "PT")],
            ..RunOptions::seasons(1)
        };
        let mut whereabouts = Whereabouts::default();

        run_seasons(&mut game, options, &mut whereabouts).expect_err("four days are not a season");

        assert_eq!(whereabouts.nations, ["ENG", "ENG", "PT", "PT"]);
    }

    /// Given two moves planned in the wrong order, to Portugal and before that to Argentina
    /// When the days of both are played
    /// Then each is made on its own day
    #[test]
    fn planned_moves_are_made_in_the_order_of_their_days() {
        let mut game = WorldSpec::gate(1).build().expect("the world builds");
        let options = RunOptions {
            max_days_per_season: 3,
            moves: vec![moving_after(&game, 2, "PT"), moving_after(&game, 1, "AR")],
            ..RunOptions::seasons(1)
        };
        let mut whereabouts = Whereabouts::default();

        run_seasons(&mut game, options, &mut whereabouts).expect_err("three days are not a season");

        assert_eq!(whereabouts.nations, ["ENG", "AR", "PT"]);
    }

    struct Nobody;

    impl SeasonObserver for Nobody {}

    /// Given a run without a club
    /// When three days are played
    /// Then the manager has no club on any of them, and the run goes on
    #[test]
    fn a_manager_out_of_work_plays_on_without_a_club() {
        let mut game = WorldSpec::gate(1).build().expect("the world builds");
        let options = RunOptions {
            max_days_per_season: 3,
            without_a_club: true,
            ..RunOptions::seasons(1)
        };

        let error = run_seasons(&mut game, options, &mut Nobody).expect_err("not a season");

        assert!(
            matches!(error, HarnessError::Stalled { days: 3, .. }),
            "{error}"
        );
        assert_eq!(game.manager.team_id, None);
    }

    /// Given a manager with a club
    /// When they leave it for a run without one
    /// Then the club has no manager and can hire another, and its board has no manager to judge.
    #[test]
    fn a_club_left_for_a_run_without_one_is_vacant() {
        let mut game = WorldSpec::gate(1).build().expect("the world builds");
        let left = game.manager.team_id.clone().expect("a club");
        let manager = game.manager.id.clone();
        let club_of = |game: &Game| {
            let club = game.teams.iter().find(|team| team.id == left);
            club.expect("the club is there").manager_id.clone()
        };
        assert_eq!(club_of(&game).as_deref(), Some(manager.as_str()));

        leave_the_club(&mut game);

        assert_eq!(club_of(&game), None);
        let is_open = |stint: &domain::board::Stint| stint.ended_on.is_none();
        let mut stints = game.board.stints.iter();
        assert!(!stints.any(|stint| stint.manager_id == manager && is_open(stint)));
    }

    /// Given a move to a country the world has no club of
    /// When its day comes
    /// Then the run stops and names it, and the manager keeps the club they had
    #[test]
    fn a_move_to_a_country_without_clubs_stops_the_run() {
        let mut game = WorldSpec::gate(1).build().expect("the world builds");
        let club = game.manager.team_id.clone();
        let planned = moving_after(&game, 0, "BR");
        let options = RunOptions {
            moves: vec![planned.clone()],
            ..RunOptions::seasons(1)
        };

        let error = run_seasons(&mut game, options, &mut Whereabouts::default())
            .expect_err("there is no club to move to");

        assert!(
            matches!(&error, HarnessError::Move { planned: refused, .. } if *refused == planned),
            "{error}"
        );
        assert_eq!(game.manager.team_id, club);
    }

    /// Given a Portuguese league that has played its last match, and a move there due today
    /// When the season is run
    /// Then it is rolled over at once, no day played, and the summary counts the move
    #[test]
    fn a_move_to_a_club_whose_season_is_over_ends_the_season_that_day() {
        let mut game = WorldSpec::gate(1).build().expect("the world builds");
        for fixture in game
            .competitions
            .iter_mut()
            .filter(|league| league.country_id.as_deref() == Some("PT"))
            .filter(|league| world::ladder::is_ladder_table(league))
            .flat_map(|league| &mut league.fixtures)
        {
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(MatchResult::default());
        }
        let options = RunOptions {
            moves: vec![moving_after(&game, 0, "PT")],
            ..RunOptions::seasons(1)
        };
        let mut whereabouts = Whereabouts::default();

        let summary = run_seasons(&mut game, options, &mut whereabouts).expect("it rolls over");

        assert_eq!((summary.days, summary.moves), (0, 1));
        assert_eq!(whereabouts.rollovers, 1);
        assert_eq!(nation_of_the_managers_club(&game), "PT");
    }

    /// Given a save from before the world had a list of competitions, its one league holding the
    ///       user's match of the day
    /// When the day is played on the live path
    /// Then the user's match goes through it, as the game plays such a save
    #[test]
    fn a_legacy_saves_match_is_played_on_the_live_path() {
        let mut game = WorldSpec::gate(1).build().expect("the world builds");
        let club = game.manager.team_id.clone().expect("a club");
        let league = game.league.clone().expect("the user's league");
        let opening = league
            .fixtures
            .iter()
            .filter(|fixture| fixture.home_team_id == club || fixture.away_team_id == club)
            .filter(|fixture| fixture.status == FixtureStatus::Scheduled)
            .map(|fixture| fixture.date.clone())
            .min()
            .expect("a match to play");
        let opening = chrono::NaiveDate::parse_from_str(&opening, "%Y-%m-%d").expect("a date");
        let wait = opening - game.clock.current_date.date_naive();
        game.clock.advance_days(wait.num_days());
        game.competitions.clear();
        game.league = Some(league);

        let played_live = advance_one_day(&mut game, DayPath::UserMatchLive, 1, 1, &mut Vec::new())
            .expect("the day is played");

        assert!(played_live);
    }
}
