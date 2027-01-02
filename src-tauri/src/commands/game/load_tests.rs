//! Loading a career as the app and an AI agent do.

use std::fs;

use db::game_database::GameDatabase;
use db::save_manager::SaveManager;
use ofm_core::state::{Career, StateManager};
use ofm_core::turn::missed_days::Progress;

use super::load_game_internal;
use super::testkit::{make_bootstrap_test_game, make_game_with_missed_matches, sample_stats_state};

fn first_name_in(save: &std::path::Path) -> String {
    GameDatabase::open(save)
        .unwrap()
        .conn()
        .query_row(
            "SELECT first_name FROM managers WHERE id = (SELECT manager_id FROM game_meta)",
            [],
            |row| row.get(0),
        )
        .unwrap()
}

/// What the player would lose if a load that fails touched the career in play.
#[derive(PartialEq)]
struct InPlay {
    career_token: u64,
    game: serde_json::Value,
    statistics: serde_json::Value,
}

fn in_play(state: &StateManager) -> InPlay {
    let (career_token, game) = state
        .get_game(|game| (game.career_token, serde_json::to_value(game).unwrap()))
        .unwrap();
    let statistics = state
        .get_stats_state(|stats| serde_json::to_value(stats).unwrap())
        .unwrap();
    InPlay {
        career_token,
        game,
        statistics,
    }
}

/// Given a career in play, and a newer copy of it that took its place in the list and whose
///       statistics do not read
/// When loading that copy fails, and the career still in play is saved
/// Then its game and statistics are as they were, it is saved to its own file, and the copy is as
///      it was
#[test]
fn a_failed_load_leaves_the_career_in_play_with_its_own_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut saves = SaveManager::init(dir.path()).unwrap();
    let id = saves
        .create_save_with_stats(&make_bootstrap_test_game(), &sample_stats_state(), "Career")
        .unwrap();
    let own = dir.path().join(format!("{id}.db"));
    let copy = dir.path().join("copy.db");
    fs::copy(&own, &copy).unwrap();
    GameDatabase::open(&copy)
        .unwrap()
        .conn()
        .execute_batch(
            "UPDATE game_meta SET last_played_at = '2099-03-01T18:00:00+00:00';
             DELETE FROM match_stat_matches;",
        )
        .unwrap();
    // A write-ahead log beside a save keeps it from being read until it is gone.
    let log = dir.path().join("copy.db-wal");
    fs::write(&log, b"").unwrap();
    fs::remove_file(dir.path().join("save_index.json")).unwrap();
    let mut saves = SaveManager::init(dir.path()).unwrap();
    saves.load_saves().unwrap();
    let state = StateManager::new();
    load_game_internal(&state, &mut saves, id.clone(), |_| {}).unwrap();
    fs::remove_file(&log).unwrap();
    assert_eq!(saves.load_saves().unwrap()[0].db_filename, "copy.db");

    let before = in_play(&state);

    assert!(load_game_internal(&state, &mut saves, id, |_| {}).is_err());

    assert!(in_play(&state) == before, "the career in play changed");
    let copy_before = fs::read(&copy).unwrap();
    state
        .update_game_for(Career::Active, |game| {
            game.manager.first_name = "Played On".to_string();
            game.sync_user_manager_record();
        })
        .unwrap();
    crate::application::saving::persist_active_game(&state, &mut saves, Career::Active).unwrap();
    assert!(
        fs::read(&copy).unwrap() == copy_before,
        "the career was saved over the other copy"
    );
    assert_eq!(first_name_in(&own), "Played On");
    let saved = GameDatabase::open(&own).unwrap();
    let statistics = db::repositories::stats_repo::load_stats_state(saved.conn()).unwrap();
    assert_eq!(serde_json::to_value(statistics).unwrap(), before.statistics);
}

/// Given a career saved on the last day of a loan with the player still at the borrower, as one
///       saved before loans ended on arrival is
/// When it is loaded
/// Then he is back at his club before any match of that day is prepared.
#[test]
fn loading_a_career_ends_the_loans_that_are_due() {
    let dir = tempfile::tempdir().unwrap();
    let mut saves = SaveManager::init(dir.path()).unwrap();
    let mut game = make_bootstrap_test_game();
    let today = game.clock.today().to_iso();
    let loanee = game
        .players
        .iter_mut()
        .find(|player| player.team_id.as_deref() == Some("team1"))
        .unwrap();
    let loanee_id = loanee.id.clone();
    loanee.team_id = Some("team2".to_string());
    loanee.active_loan = Some(domain::player::ActiveLoan {
        parent_team_id: "team1".to_string(),
        loan_team_id: "team2".to_string(),
        start_date: "2032-01-01".to_string(),
        end_date: today,
        wage_contribution_pct: 100,
        buy_option_fee: None,
        previous_seasons_minutes: 0,
        previous_seasons_appearances: 0,
        loan_start_minutes: 0,
        loan_start_appearances: 0,
        development_reported_minutes: 0,
        development_reported_appearances: 0,
    });
    let id = saves
        .create_save_with_stats(&game, &sample_stats_state(), "Career")
        .unwrap();
    let state = StateManager::new();

    load_game_internal(&state, &mut saves, id, |_| {}).unwrap();

    let loanee = state
        .get_game(|game| game.players.iter().find(|p| p.id == loanee_id).cloned())
        .flatten()
        .unwrap();
    assert_eq!(loanee.team_id.as_deref(), Some("team1"));
    assert!(loanee.active_loan.is_none());
}

/// Given a save on 1 October that still holds its league's matches of 7 and 14 August
/// When it is loaded, and then loaded again
/// Then the first load is told of each of the two days and that all 55 are over, and the second, which
///      has nothing to play, of nothing
#[test]
fn a_load_tells_how_far_its_missed_matches_have_got() {
    let dir = tempfile::tempdir().unwrap();
    let mut saves = SaveManager::init(dir.path()).unwrap();
    let id = saves
        .create_save_with_stats(
            &make_game_with_missed_matches(),
            &sample_stats_state(),
            "Career",
        )
        .unwrap();
    let state = StateManager::new();
    let mut progress_of_a_load = || {
        let mut progress = Vec::new();
        load_game_internal(&state, &mut saves, id.clone(), |step| progress.push(step)).unwrap();
        progress
    };

    let first = progress_of_a_load();
    let second = progress_of_a_load();

    let steps = [1, 8, 55].map(|days_played| Progress {
        days_played,
        days: 55,
    });
    assert_eq!(first, steps);
    assert!(second.is_empty(), "{second:?}");
}
