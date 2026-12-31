use domain::stats::StatsState;
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::worlds::WorldSpec;

/// Given the shipped world on seed 1, when two seasons finish, then report the entire history
/// at each rollover, including the rows kept from the first season.
#[test]
#[ignore = "two full seasons, run in release mode with output enabled"]
fn two_seasons_report_the_memory_held_by_match_history() {
    let mut game = WorldSpec::shipped(1)
        .build()
        .expect("the shipped world builds");
    let mut history = History::default();
    run_seasons(&mut game, RunOptions::seasons(2), &mut history).expect("both seasons finish");
    assert_eq!(history.reports, 2);
}

#[derive(Default)]
struct History {
    stats: StatsState,
    previous_players: usize,
    previous_teams: usize,
    reports: u32,
}

impl SeasonObserver for History {
    fn on_stats_captured(&mut self, capture: &StatsState) {
        self.stats.append(capture.clone());
    }

    fn on_season_end(&mut self, _: &Game, _: &EndOfSeasonSummary, season: u32) {
        let players = self.stats.player_matches().len();
        let teams = self.stats.team_matches().len();
        // Dropping a vector can leave its pages in the allocator, making the RSS delta zero.
        let bytes = self.stats.estimated_bytes();
        eprintln!(
            "PHIST seed=1 season={season} player_rows={players} team_rows={teams} rows={} estimated_bytes={bytes}",
            players + teams
        );
        assert!(players > self.previous_players && teams > self.previous_teams);
        self.previous_players = players;
        self.previous_teams = teams;
        self.reports += 1;
    }
}
