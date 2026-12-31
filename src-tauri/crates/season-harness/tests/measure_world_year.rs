//! How often the whole world's yearly work is done, and which leagues it leaves standing (#1802).
//! It logs each rollover (`season_harness::world_year`) of one career:
//!
//! * `stays`: a manager in England who never moves, 4 seasons.
//! * `to-brazil`: England, then Brazil from 1 July 2027, 6 seasons, which reach the 2030 World Cup.
//! * `to-england`: Brazil, then England from 1 March 2028, soon after a Brazilian season's end; 4
//!   seasons.
//! * `argentina`: a manager in Argentina who never moves, whose rollovers come in the middle of
//!   Europe's season; 4 seasons. Open it in 2033 with `OFM_MEASURE_YEAR`.
//! * `no-club`: a manager out of work from the first day, 3 seasons.
//!
//! It also logs each day the yearly work was done, and holds the run to two rules: after a move
//! those days are 335 to 395 apart, and a country in play at a rollover is renewed on the day it
//! ends.
//!
//! `OFM_MEASURE_RUN` picks the career (`stays`), `OFM_MEASURE_WORLD` the world (`shipped`, or
//! `gate`, which has no Brazil), `OFM_MEASURE_YEAR` the year it opens (2026), `OFM_MEASURE_SEED`
//! the seed (1), and `OFM_MEASURE_SEASONS` another number of seasons. The moves keep their dates.
//!
//! `OFM_MEASURE_RUN=to-brazil OFM_MEASURE_SEED=2 cargo test --release --locked --manifest-path src-tauri/Cargo.toml -p season-harness --test measure_world_year -- --ignored --nocapture`

use std::str::FromStr;
use std::time::Instant;

use chrono::NaiveDate;
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;
use season_harness::driver::{ClubMove, RunOptions, SeasonObserver, run_seasons};
use season_harness::invariants::Invariants;
use season_harness::world_year::WorldYearLog;
use season_harness::worlds::WorldSpec;

struct Career {
    user_nation: &'static str,
    seasons: u32,
    moves: Vec<ClubMove>,
    without_a_club: bool,
}

fn career(run: &str) -> Career {
    let move_to = |nation, year, month| ClubMove {
        on: NaiveDate::from_ymd_opt(year, month, 1).expect("the first of a month"),
        nation,
    };
    let stays = |user_nation, seasons| Career {
        user_nation,
        seasons,
        moves: Vec::new(),
        without_a_club: false,
    };
    match run {
        "stays" => stays("ENG", 4),
        "argentina" => stays("AR", 4),
        "no-club" => Career {
            without_a_club: true,
            ..stays("ENG", 3)
        },
        "to-brazil" => Career {
            moves: vec![move_to("BR", 2027, 7)],
            ..stays("ENG", 6)
        },
        "to-england" => Career {
            moves: vec![move_to("ENG", 2028, 3)],
            ..stays("BR", 4)
        },
        other => panic!(
            "OFM_MEASURE_RUN is stays, to-brazil, to-england, argentina or no-club, not {other}"
        ),
    }
}

fn setting<T: FromStr>(name: &str, default: T) -> T {
    match std::env::var(name) {
        Ok(value) => value
            .parse()
            .unwrap_or_else(|_| panic!("{name} cannot be {value}")),
        Err(_) => default,
    }
}

fn managers_club(game: &Game) -> &str {
    game.manager.team_id.as_deref().unwrap_or("none")
}

/// Prints each rollover as it happens, so a run that stops early has shown what came before.
struct Printing {
    log: WorldYearLog,
    printed_runs: usize,
    rules: Invariants,
    started: Instant,
}

impl Printing {
    fn print_new_runs(&mut self) {
        for run in &self.log.yearly_runs[self.printed_runs..] {
            eprintln!("YEARLYRUN {run}");
        }
        self.printed_runs = self.log.yearly_runs.len();
    }
}

impl SeasonObserver for Printing {
    fn on_day_end(&mut self, game: &Game, season: u32, day: u32) {
        self.log.on_day_end(game, season, day);
        self.rules.on_day_end(game, season, day);
        self.print_new_runs();
    }

    fn on_before_rollover(&mut self, game: &Game, season: u32) {
        self.log.on_before_rollover(game, season);
    }

    fn on_season_end(&mut self, game: &Game, summary: &EndOfSeasonSummary, season: u32) {
        self.log.on_season_end(game, summary, season);
        self.print_new_runs();
        if let Some(rollover) = self.log.rollovers.last() {
            eprintln!(
                "ROLLOVER {season} club={} label={} {rollover}",
                managers_club(game),
                summary.season
            );
        }
        for (year, cup) in &self.log.world_cups {
            eprintln!(
                "WORLDCUP {year} after_rollover={season} from={} to={} played={}/{}",
                cup.first, cup.last, cup.played, cup.fixtures
            );
        }
        eprintln!(
            "TIME season={season} seconds={}",
            self.started.elapsed().as_secs()
        );
    }
}

/// Given one of the careers above
/// When its seasons are played
/// Then a line per rollover says what it did to the world and what it left in play, every planned
///      move was made, no country in play at a rollover stood idle after it, and after a move the
///      yearly work was done once a year
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn the_worlds_yearly_work_at_each_rollover() {
    let run: String = setting("OFM_MEASURE_RUN", "stays".to_string());
    let world: String = setting("OFM_MEASURE_WORLD", "shipped".to_string());
    let seed = setting("OFM_MEASURE_SEED", 1);
    let Career {
        user_nation,
        seasons,
        moves,
        without_a_club,
    } = career(&run);
    let spec = match world.as_str() {
        "shipped" => WorldSpec::shipped(seed),
        "gate" => WorldSpec::gate(seed),
        other => panic!("OFM_MEASURE_WORLD is shipped or gate, not {other}"),
    };
    let spec = WorldSpec {
        user_nation,
        start_year: setting("OFM_MEASURE_YEAR", 2026),
        ..spec
    };
    let planned = moves.len();
    let options = RunOptions {
        moves,
        without_a_club,
        ..RunOptions::seasons(setting("OFM_MEASURE_SEASONS", seasons))
    };
    let mut game = spec.build().expect("the world builds");
    eprintln!(
        "OPENING run={run} world={world} seed={seed} on={} club={}",
        game.clock.current_date.date_naive(),
        managers_club(&game)
    );
    let opened_on = game.clock.current_date.date_naive();
    let mut printing = Printing {
        log: WorldYearLog::default(),
        printed_runs: 0,
        rules: Invariants::new(&game),
        started: Instant::now(),
    };

    let summary = run_seasons(&mut game, options, &mut printing)
        .unwrap_or_else(|error| panic!("{run}, seed {seed}: {error}"));

    assert_eq!(
        summary.moves as usize, planned,
        "a planned move was not made"
    );
    assert_eq!(printing.rules.report_of("held-countries-are-renewed"), "");
    if planned > 0 {
        let runs = &printing.log.yearly_runs;
        let apart: Vec<i64> = runs.iter().filter_map(|run| run.days_since_last).collect();
        assert!(
            apart.iter().all(|days| (335..=395).contains(days)),
            "days between yearly runs: {apart:?}"
        );
        let last_run = runs.last().map_or(opened_on, |run| run.on);
        let waiting = (game.clock.current_date.date_naive() - last_run).num_days();
        assert!(
            waiting <= 395,
            "no yearly run in the last {waiting} days, since {last_run}"
        );
    }
}
