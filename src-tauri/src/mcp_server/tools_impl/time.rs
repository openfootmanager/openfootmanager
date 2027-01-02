//! MCP tool implementations: time

use mcp_results::time::{
    Blocker, Blockers, DayAdvanced, Outcome, PlayedMatch, SkipToMatchDay, StandingsUpdate,
    YourMatch,
};

use crate::application::time_advancement::ModeAdvanceOutcome;
use crate::application::time_blockers::{stopping_blockers, TimeBlocker};
use crate::commands::time::SkipOutcome;
use crate::mcp_server::context::McpContext;
use crate::mcp_server::tools_impl::helpers::{require_game, serde_label};
use crate::SaveManagerState;
use ofm_core::game::Game;
use ofm_core::state::StateManager;
use std::sync::{Arc, Mutex};

// ─── time_advance ───────────────────────────────────────────────────────────

/// Advances one day. While a warning stands it refuses and lists the warnings, unless the agent
/// asks to `continue_anyway`, as a player may on the screen (maintainer ruling, 24 Dec 2026). That
/// goes past the warnings only: a live match in progress still refuses below. A match that a side
/// has nobody to put out for is forfeited, as it is for a player on the screen.
pub fn time_advance<R: tauri::Runtime>(
    ctx: Arc<McpContext<R>>,
    continue_anyway: bool,
) -> Result<DayAdvanced, String> {
    let revision = ctx
        .state_manager
        .get_game(|game| {
            if !continue_anyway {
                advance_gate(game)?;
            }
            Ok::<_, String>(game.revision)
        })
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())??;

    // Rate limiting: enforce minimum delay between advances
    if ctx.config.min_tick_delay_ms > 0 {
        // Simple approach: sleep for the configured delay
        // A more sophisticated approach would track last_advance timestamp
        std::thread::sleep(std::time::Duration::from_millis(
            ctx.config.min_tick_delay_ms,
        ));
    }

    // Use the delegate mode to force auto-simulation of matches
    let response = crate::application::time_advancement::advance_time_with_mode(
        &ctx.state_manager,
        ofm_core::state::Career::Active,
        "delegate",
    )
    .inspect_err(|_| {
        // The day is begun in place, so one that is refused may still have left mail in the inbox.
        if ctx.state_manager.get_game(|game| game.revision) != Some(revision) {
            announce_change(&ctx);
        }
    })?;

    let game: Option<&Game> = match &response.outcome {
        ModeAdvanceOutcome::Advanced { game, .. } | ModeAdvanceOutcome::Fired { game, .. } => {
            Some(game.as_ref())
        }
        ModeAdvanceOutcome::LiveMatch { .. } => None,
    };
    let round_summary = response.round_summary.as_ref();
    let user_team_id = game.and_then(|game| game.manager.team_id.as_deref());

    let results: Vec<PlayedMatch> = round_summary
        .map(|summary| {
            summary
                .completed_results
                .iter()
                .map(|result| PlayedMatch {
                    home_team: result.home_team_name.clone(),
                    home_goals: result.home_goals,
                    away_goals: result.away_goals,
                    away_team: result.away_team_name.clone(),
                })
                .collect()
        })
        .unwrap_or_default();

    let day = DayAdvanced {
        date: game.map_or_else(
            || "Unknown".to_string(),
            |game| game.clock.today().to_english_padded(),
        ),
        your_match: round_summary
            .zip(user_team_id)
            .and_then(|(summary, team_id)| your_match_in(&summary.completed_results, team_id)),
        standings: round_summary
            .zip(game)
            .and_then(|(_, game)| standings_update(game)),
        fired: matches!(&response.outcome, ModeAdvanceOutcome::Fired { .. }),
        auto_saved: false,
        results,
    };

    let auto_saved = game.is_some()
        && auto_save_if_due(
            &ctx.state_manager,
            &ctx.save_manager_state,
            ctx.config.auto_save_interval_days,
        );

    announce_change(&ctx);

    Ok(DayAdvanced { auto_saved, ..day })
}

/// Tells the screens to read the game again.
fn announce_change<R: tauri::Runtime>(ctx: &McpContext<R>) {
    use tauri::Emitter;
    let _ = ctx.app_handle.emit("game-state-changed", ());
}

/// Refuses while a blocker stands, on exactly the list the screen's Continue stops on, and says how
/// to go on: resolve them, or ask to continue anyway.
pub(crate) fn advance_gate(game: &Game) -> Result<(), String> {
    let blockers = blockers_of(game, false).blockers;
    if blockers.is_empty() {
        return Ok(());
    }
    let list: Vec<String> = blockers.iter().map(|b| format!("- {b}")).collect();
    Err(format!(
        "Time stops on these warnings:\n{}\nResolve them, or call time_advance with continue_anyway set to true to go past them. Use time_check_blockers to see them again.",
        list.join("\n")
    ))
}

fn your_match_in(
    results: &[ofm_core::turn::RoundResultSummary],
    team_id: &str,
) -> Option<YourMatch> {
    results
        .iter()
        .find(|result| result.home_team_id == team_id || result.away_team_id == team_id)
        .map(|result| {
            let at_home = result.home_team_id == team_id;
            let (your_goals, their_goals, opponent) = if at_home {
                (result.home_goals, result.away_goals, &result.away_team_name)
            } else {
                (result.away_goals, result.home_goals, &result.home_team_name)
            };
            YourMatch {
                outcome: match your_goals.cmp(&their_goals) {
                    std::cmp::Ordering::Greater => Outcome::Won,
                    std::cmp::Ordering::Less => Outcome::Lost,
                    std::cmp::Ordering::Equal => Outcome::Drew,
                },
                your_goals,
                their_goals,
                opponent: opponent.clone(),
                at_home,
            }
        })
}

fn standings_update(game: &ofm_core::game::Game) -> Option<StandingsUpdate> {
    let league = game.user_league()?;
    let team_id = game.manager.team_id.as_deref()?;
    let standings = league.sorted_standings();
    let position = standings.iter().position(|s| s.team_id == team_id)?;
    let standing = &standings[position];
    Some(StandingsUpdate {
        position: position + 1,
        points: standing.points,
        goal_difference: i64::from(standing.goal_difference()),
    })
}

/// Saves the game every `interval_days` in-game days, counted per save; 0 turns it off.
/// Returns whether it saved.
fn auto_save_if_due(state: &StateManager, saves: &SaveManagerState, interval_days: u32) -> bool {
    if interval_days == 0 {
        return false;
    }
    let Some(save_id) = state.get_save_id() else {
        return false;
    };
    use std::collections::HashMap;
    use std::sync::LazyLock;
    static SAVE_DAY_COUNTERS: LazyLock<Mutex<HashMap<String, u32>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));

    let Ok(mut counters) = SAVE_DAY_COUNTERS.lock() else {
        return false;
    };
    let days = counters.entry(save_id).or_insert(0);
    *days += 1;
    if *days < interval_days {
        return false;
    }
    *days = 0;
    drop(counters); // release lock before save
    saves.0.lock().is_ok_and(|mut sm| {
        crate::commands::util::persist_active_game(state, &mut sm, ofm_core::state::Career::Active)
            .is_ok()
    })
}

// ─── squad_get ──────────────────────────────────────────────────────────────

// ─── time_skip_to_match_day ─────────────────────────────────────────────────

pub fn time_skip_to_match_day(ctx: Arc<McpContext>) -> Result<SkipToMatchDay, String> {
    let outcome = skip_to_match_day_in(&ctx.state_manager)?;
    if skip_moved_the_game(&outcome) {
        use tauri::Emitter;
        let _ = ctx.app_handle.emit("game-state-changed", ());
    }
    Ok(outcome)
}

/// Whether the skip moved the game on, so the screens must be told: any day it advanced, a
/// sacking and running out of days included. Standing still on a match day, or on a blocker that
/// stood at the start, changes nothing.
fn skip_moved_the_game(outcome: &SkipToMatchDay) -> bool {
    match outcome {
        SkipToMatchDay::MatchDayToday {} => false,
        SkipToMatchDay::Aborted { days_advanced }
        | SkipToMatchDay::Fired { days_advanced }
        | SkipToMatchDay::Skipped { days_advanced, .. }
        | SkipToMatchDay::Blocked { days_advanced, .. } => *days_advanced > 0,
    }
}

/// Skips to the next match day through the screen's own skip (`commands::time::skip_to_match_day_internal`),
/// so an agent stops where a player stops: on any day the user's club has a match scheduled, in
/// any competition, before it is played; after any day that brings a blocker; or when he is
/// sacked. The tool had its own loop that aimed at the next league fixture in the `game.league`
/// mirror and advanced in delegate mode, so a cup tie on the way, or the user's own match when
/// called on a match day, was simulated without him (#1193). Only the check that a blocker
/// already stands is its own: the screen makes it before offering the skip.
pub(crate) fn skip_to_match_day_in(state: &StateManager) -> Result<SkipToMatchDay, String> {
    crate::application::live_session::ensure_idle(state)?;
    let game = require_game(state)?;
    let blockers = blockers_of(&game, false).blockers;
    if !blockers.is_empty() {
        return Ok(SkipToMatchDay::Blocked {
            days_advanced: 0,
            blockers,
        });
    }

    let response =
        crate::commands::time::skip_to_match_day_internal(state, ofm_core::state::Career::Active)?;
    Ok(skip_outcome(&response.outcome))
}

/// How the screen's skip ended, as the agent's result. Read from the `outcome` alone, never from
/// the game afterwards: the skip has released the game by then, and a write in between could
/// change the date or the blockers. A sacking and blockers as the skip reported them; otherwise it
/// arrived, on a match day (none passed: match day today; some: skipped) or out of days, the skip's
/// 60-day limit, with none found (aborted).
fn skip_outcome(outcome: &SkipOutcome) -> SkipToMatchDay {
    match outcome {
        SkipOutcome::Fired { days_skipped } => SkipToMatchDay::Fired {
            days_advanced: *days_skipped,
        },
        SkipOutcome::Blocked {
            blockers,
            days_skipped,
        } => SkipToMatchDay::Blocked {
            days_advanced: *days_skipped,
            blockers: blockers.iter().map(blocker_of).collect(),
        },
        SkipOutcome::Arrived {
            days_skipped,
            reached_match_day: false,
            ..
        } => SkipToMatchDay::Aborted {
            days_advanced: *days_skipped,
        },
        SkipOutcome::Arrived {
            days_skipped: 0, ..
        } => SkipToMatchDay::MatchDayToday {},
        SkipOutcome::Arrived {
            date, days_skipped, ..
        } => SkipToMatchDay::Skipped {
            days_advanced: *days_skipped,
            target_date: date.clone(),
        },
    }
}

// ─── time_check_blockers ────────────────────────────────────────────────────

pub fn time_check_blockers(ctx: Arc<McpContext>) -> Result<Blockers, String> {
    let game = require_game(&ctx.state_manager)?;
    let live_match_in_progress =
        crate::application::live_session::ensure_idle(&ctx.state_manager).is_err();
    Ok(blockers_of(&game, live_match_in_progress))
}

/// The blockers the UI's own check reports (`application::time_blockers::stopping_blockers`), so
/// an agent and a player are stopped by the same list with the same severities.
pub(crate) fn blockers_of(game: &Game, live_match_in_progress: bool) -> Blockers {
    Blockers {
        blockers: stopping_blockers(game).iter().map(blocker_of).collect(),
        live_match_in_progress,
    }
}

/// One blocker as the screen's check words it (`application::time_blockers`), as an agent reads it.
fn blocker_of(blocker: &TimeBlocker) -> Blocker {
    Blocker {
        id: blocker.id.to_string(),
        severity: serde_label(&blocker.severity),
        tab: blocker.tab.to_string(),
        params: Some(serde_json::json!(blocker.text_params)),
    }
}

// ─── transfer_market_browse ─────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::{
        auto_save_if_due, skip_moved_the_game, skip_outcome, standings_update, SkipOutcome,
        TimeBlocker,
    };
    use crate::application::time_blockers::BlockerSeverity;
    use crate::commands::game::testkit::make_bootstrap_test_game;
    use crate::commands::wrapper_testkit::WrapperApp;
    use crate::mcp_server::tools_impl::testkit::McpTestApp;
    use domain::date::Day;
    use domain::league::{League, StandingEntry};
    use domain::manager::Manager;
    use mcp_results::time::SkipToMatchDay;
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;

    /// Given a manager without a club, when two days pass,
    /// then neither day reports a dismissal.
    #[test]
    fn a_manager_without_a_club_is_not_told_they_were_fired() {
        let game = make_bootstrap_test_game();
        assert!(game.manager.team_id.is_none());
        let start = game.clock.today();
        let app = McpTestApp::with_game(game);

        for days in 1..=2 {
            let day = super::time_advance(app.ctx.clone(), true).unwrap();
            assert_eq!(app.game().clock.today(), start.add_days(days));
            assert!(!day.fired);
            assert!(!day.to_string().contains("You have been fired!"));
        }
    }

    /// Given a manager the board sacks today, when today and tomorrow pass,
    /// then only today's report says they were fired.
    #[test]
    fn a_sacking_is_reported_only_on_the_day_it_happens() {
        let mut game = make_bootstrap_test_game();
        game.manager.hire(game.teams[0].id.clone());
        game.teams[0].manager_id = Some(game.manager.id.clone());
        game.manager.satisfaction = 5;
        game.manager.warning_stage = 1;
        let start = game.clock.today();
        let app = McpTestApp::with_game(game);

        let today = super::time_advance(app.ctx.clone(), true).unwrap();
        assert!(app.game().manager.team_id.is_none());
        assert!(today.fired);
        assert_eq!(today.to_string().matches("You have been fired!").count(), 1);

        let tomorrow = super::time_advance(app.ctx.clone(), true).unwrap();
        assert_eq!(app.game().clock.today(), start.add_days(2));
        assert!(!tomorrow.fired);
        assert!(!tomorrow.to_string().contains("You have been fired!"));
    }

    fn entry(team_id: &str, goals_for: u32, goals_against: u32) -> StandingEntry {
        StandingEntry {
            team_id: team_id.to_string(),
            played: 3,
            won: 1,
            drawn: 0,
            lost: 2,
            goals_for,
            goals_against,
            points: 3,
        }
    }

    /// Given two clubs level on points, one with more goals scored and the other the better goal difference
    /// When the standings update for the better goal difference's club is built
    /// Then it is first, because the game ranks by points, goal difference, then goals scored.
    #[test]
    fn a_tie_on_points_is_split_by_goal_difference_not_goals_scored() {
        let mut manager = Manager::new(
            "mgr".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("tidy".to_string());
        let clock = GameClock::new(Day::from_ymd(2030, 9, 1).unwrap().noon());
        let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
        let mut league = League::new(
            "league".to_string(),
            "League".to_string(),
            2030,
            &["open".to_string(), "tidy".to_string()],
        );
        league.standings = vec![entry("open", 8, 8), entry("tidy", 3, 1)];
        game.league = Some(league);

        let update = standings_update(&game).expect("the manager's club is in the table");

        assert_eq!(update.position, 1);
        assert_eq!(update.goal_difference, 2);
    }

    /// Given the user's league in competitions, where they lead, and a cup in the mirror with no table
    /// When the standings update is built
    /// Then it is first from the domestic table, not missing because the slot holds a cup
    #[test]
    fn standings_update_reads_the_users_league_not_a_cup_in_the_mirror() {
        let mut manager = Manager::new(
            "mgr".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("tidy".to_string());
        let clock = GameClock::new(Day::from_ymd(2030, 9, 1).unwrap().noon());
        let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
        let mut league = League::new(
            "league".to_string(),
            "League".to_string(),
            2030,
            &["open".to_string(), "tidy".to_string()],
        );
        league.standings = vec![entry("open", 8, 8), entry("tidy", 3, 1)];
        let mut cup = League::new(
            "cup".to_string(),
            "Cup".to_string(),
            1,
            &["tidy".to_string(), "open".to_string()],
        );
        cup.kind = domain::league::CompetitionType::Cup;
        cup.standings.clear();
        game.league = Some(cup);
        game.competitions = vec![league];

        let update = standings_update(&game).expect("the manager's club is in the table");

        assert_eq!(update.position, 1);
        assert_eq!(update.goal_difference, 2);
    }

    fn game_to_autosave() -> Game {
        let manager = Manager::new(
            "mgr".to_string(),
            "Original".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        let clock = GameClock::new(Day::from_ymd(2030, 9, 1).unwrap().noon());
        Game::new(clock, manager, vec![], vec![], vec![], vec![])
    }

    /// Changes the live game after its save was made, so a save shows up as a different name on disk.
    fn rename_in_memory(app: &WrapperApp) {
        app.state()
            .update_game(|game| game.manager.first_name = "Renamed".to_string())
            .expect("game");
    }

    /// Given an interval of 0 (auto-save off) and a changed game
    /// When a day passes
    /// Then it reports no save and the file on disk is unchanged.
    #[test]
    fn an_interval_of_zero_never_saves() {
        let app = WrapperApp::new(game_to_autosave(), true);
        rename_in_memory(&app);

        let saved = auto_save_if_due(&app.state(), &app.saves(), 0);

        assert!(!saved);
        assert_eq!(app.saved_game().manager.first_name, "Original");
    }

    /// Given a game that has no save behind it
    /// When a day passes with auto-save on
    /// Then it reports no save, rather than claiming one it cannot make.
    #[test]
    fn a_game_without_a_save_is_not_auto_saved() {
        let app = WrapperApp::new(game_to_autosave(), false);

        assert!(!auto_save_if_due(&app.state(), &app.saves(), 1));
    }

    /// Given an interval of 1 and a changed game
    /// When a day passes
    /// Then it reports a save and the file on disk holds the change.
    #[test]
    fn an_interval_of_one_saves_every_day() {
        let app = WrapperApp::new(game_to_autosave(), true);
        rename_in_memory(&app);

        let saved = auto_save_if_due(&app.state(), &app.saves(), 1);

        assert!(saved);
        assert_eq!(app.saved_game().manager.first_name, "Renamed");
    }

    /// Given an interval of 2 and a changed game
    /// When two days pass
    /// Then the first day saves nothing and the second saves.
    #[test]
    fn an_interval_of_two_saves_on_the_second_day_only() {
        let app = WrapperApp::new(game_to_autosave(), true);
        rename_in_memory(&app);

        let first = auto_save_if_due(&app.state(), &app.saves(), 2);
        let on_disk_after_first = app.saved_game().manager.first_name;
        let second = auto_save_if_due(&app.state(), &app.saves(), 2);

        assert!(!first);
        assert_eq!(on_disk_after_first, "Original");
        assert!(second);
        assert_eq!(app.saved_game().manager.first_name, "Renamed");
    }

    /// Given the screen's skip answering that it arrived after 60 days without reaching a match
    /// When the agent's result is read from it
    /// Then it is aborted after 60 days: the skip ran out of days
    #[test]
    fn a_skip_that_ran_out_of_days_is_reported_as_aborted() {
        let outcome = SkipOutcome::Arrived {
            date: "2030-10-31".to_string(),
            days_skipped: 60,
            reached_match_day: false,
        };

        assert_eq!(
            skip_outcome(&outcome),
            SkipToMatchDay::Aborted { days_advanced: 60 }
        );
    }

    /// Given the screen's skip answering that the board sacked the manager on its fourth day
    /// When the agent's result is read from it
    /// Then it is fired after 4 days, not aborted or skipped
    #[test]
    fn a_skip_that_ended_in_a_sacking_is_reported_as_fired() {
        let outcome = SkipOutcome::Fired { days_skipped: 4 };

        assert_eq!(
            skip_outcome(&outcome),
            SkipToMatchDay::Fired { days_advanced: 4 }
        );
    }

    /// Given the screen's skip answering that it reached the user's match day after 3 days, on
    ///      2030-09-04
    /// When the agent's result is read from it
    /// Then it is skipped 3 days to 2030-09-04: the day the skip stopped on, as it reported it
    #[test]
    fn a_skip_that_reached_its_match_day_reports_the_day_it_stopped_on() {
        let outcome = SkipOutcome::Arrived {
            date: "2030-09-04".to_string(),
            days_skipped: 3,
            reached_match_day: true,
        };

        assert_eq!(
            skip_outcome(&outcome),
            SkipToMatchDay::Skipped {
                days_advanced: 3,
                target_date: "2030-09-04".to_string(),
            }
        );
    }

    /// Given the screen's skip answering that it was blocked after 2 days by an injured starter
    /// When the agent's result is read from it
    /// Then the agent is told of that blocker, the one the skip found, not whatever the game holds
    ///      by the time the result is read
    #[test]
    fn a_blocked_skip_reports_the_blockers_the_skip_found() {
        let outcome = SkipOutcome::Blocked {
            blockers: vec![TimeBlocker {
                id: "injured_xi",
                severity: BlockerSeverity::Warn,
                tab: "Squad",
                text_key: "notifications.blockers.injuredXi",
                text_params: [("count", "1".to_string())].into(),
            }],
            days_skipped: 2,
        };

        let SkipToMatchDay::Blocked {
            days_advanced,
            blockers,
        } = skip_outcome(&outcome)
        else {
            panic!("a blocked skip is reported as blocked");
        };
        assert_eq!(days_advanced, 2);
        let ids: Vec<&str> = blockers.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, vec!["injured_xi"]);
        assert_eq!(blockers[0].tab, "Squad");
        assert_eq!(blockers[0].severity, "warn");
        assert_eq!(
            blockers[0].params,
            Some(serde_json::json!({ "count": "1" }))
        );
    }

    /// Given each way a skip can end
    /// When the screens are to be told the game changed
    /// Then they are whenever a day passed (a sacking, running out of days, a skip, a blocker after
    ///      a day) and not when the skip stood still on a match day or a blocker already standing
    #[test]
    fn the_screens_are_told_whenever_the_skip_moved_the_game() {
        assert!(skip_moved_the_game(&SkipToMatchDay::Fired {
            days_advanced: 1
        }));
        assert!(skip_moved_the_game(&SkipToMatchDay::Aborted {
            days_advanced: 60
        }));
        assert!(skip_moved_the_game(&SkipToMatchDay::Skipped {
            days_advanced: 3,
            target_date: "2030-09-04".to_string(),
        }));
        assert!(skip_moved_the_game(&SkipToMatchDay::Blocked {
            days_advanced: 2,
            blockers: vec![],
        }));
        assert!(!skip_moved_the_game(&SkipToMatchDay::MatchDayToday {}));
        assert!(!skip_moved_the_game(&SkipToMatchDay::Blocked {
            days_advanced: 0,
            blockers: vec![],
        }));
    }
}
