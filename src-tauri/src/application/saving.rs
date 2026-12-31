use db::save_manager::SaveManager;
use domain::stats::StatsState;
use ofm_core::game::Game;
use ofm_core::state::{Career, StateManager};
use std::collections::HashSet;
use std::sync::{Arc, MutexGuard};

/// Keep exit atomic with start/finish and career replacement, including unsaved careers.
pub(crate) fn exit_to_menu(
    state: &StateManager,
    save_manager: &mut SaveManager,
) -> Result<bool, String> {
    let operation = super::live_session::idle_operation(state)?;
    let saved = state.get_save_id().is_some_and(|id| !id.is_empty());
    if saved {
        // Leaving is the player's explicit act on the career in front of them, and a screen that has
        // lost its game must still be able to leave, so it names no career: whichever is active is
        // saved and closed.
        persist_game_under_operation(state, save_manager, Career::Active, &operation)?;
    }
    state.clear_game();
    state.clear_save_id();
    Ok(saved)
}

/// Persist the active career under the live-session idle gate.
pub fn persist_active_game(
    state: &StateManager,
    save_manager: &mut SaveManager,
    career: Career,
) -> Result<(), String> {
    let operation = super::live_session::idle_operation(state)?;
    persist_game_under_operation(state, save_manager, career, &operation)
}

/// The career as a save writes it, taken out of the session so that no lock on it is held while the
/// disk is written.
struct CareerToSave {
    save_id: String,
    game: Game,
    /// The session's own history, not a copy: a copy would double the largest thing in memory for as
    /// long as the write takes.
    stats: Arc<StatsState>,
}

fn career_to_save(state: &StateManager, career: Career) -> Result<CareerToSave, String> {
    let save_id = state
        .get_save_id()
        .filter(|id| !id.is_empty())
        .ok_or_else(|| "be.error.noActiveSaveSession".to_string())?;
    let game = state
        .get_game(|game| career.check(game).map(|()| game.clone()))
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())??;
    Ok(CareerToSave {
        save_id,
        game,
        stats: state.share_stats_state().unwrap_or_default(),
    })
}

// Ordinary saves and save-on-exit snapshot dirty journal ids before I/O, then
// remove only the flushed ids so concurrent new posts remain dirty. The guard
// token keeps this shared flush protocol inside its caller's idle gate.
fn persist_game_under_operation(
    state: &StateManager,
    save_manager: &mut SaveManager,
    career: Career,
    _operation: &MutexGuard<'_, ()>,
) -> Result<(), String> {
    let CareerToSave {
        save_id,
        game,
        stats,
    } = career_to_save(state, career)?;
    save_manager.save_game_with_stats(&game, &stats, &save_id)?;
    let flushed: HashSet<String> = game.cash_journal_dirty_ids.into_iter().collect();
    // Bookkeeping on the game just saved, under the idle gate `install_career` also takes, so
    // it is that career: `Active` is exact here, not a way round the check above.
    state.update_game_for(Career::Active, |live| {
        live.cash_journal_dirty_ids
            .retain(|id| !flushed.contains(id));
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use domain::league::FixtureCompetition;
    use domain::manager::Manager;
    use domain::stats::TeamMatchStatsRecord;
    use ofm_core::clock::GameClock;

    fn saved_career() -> (tempfile::TempDir, StateManager, SaveManager) {
        let game = Game::new(
            GameClock::new(Utc.with_ymd_and_hms(2026, 8, 16, 12, 0, 0).unwrap()),
            Manager::new(
                "m1".to_string(),
                "A".to_string(),
                "B".to_string(),
                "1980-01-01".to_string(),
                "England".to_string(),
            ),
            vec![],
            vec![],
            vec![],
            vec![],
        );
        let dir = tempfile::tempdir().unwrap();
        let mut saves = SaveManager::init(dir.path()).unwrap();
        let save_id = saves.create_save(&game, "Career").unwrap();
        let state = StateManager::new();
        state.set_game(game);
        state.set_stats_state(StatsState::default());
        state.set_save_id(save_id);
        (dir, state, saves)
    }

    /// Given a career with a match history
    /// When it is saved
    /// Then the save is lent the session's own history, not a copy, and keeps no hold of it
    ///      afterwards: the next match would copy a history still lent
    #[test]
    fn a_save_borrows_the_match_history_and_gives_it_back() {
        let (_dir, state, mut saves) = saved_career();
        let live = state.share_stats_state().unwrap();

        let lent = career_to_save(&state, Career::Active).unwrap().stats;
        assert!(Arc::ptr_eq(&lent, &live));
        drop(lent);
        persist_active_game(&state, &mut saves, Career::Active).unwrap();

        // The session's and this test's.
        assert_eq!(Arc::strong_count(&live), 2);
    }

    /// The history one match leaves, by the id of its fixture.
    fn a_match(fixture_id: &str) -> StatsState {
        StatsState {
            player_matches: vec![],
            team_matches: vec![TeamMatchStatsRecord {
                fixture_id: fixture_id.to_string(),
                season: 2026,
                matchday: 1,
                date: "2026-08-15".to_string(),
                competition: FixtureCompetition::League,
                team_id: "home".to_string(),
                opponent_team_id: "away".to_string(),
                home_team_id: "home".to_string(),
                away_team_id: "away".to_string(),
                goals_for: 2,
                goals_against: 1,
                possession_pct: 55,
                shots: 12,
                shots_on_target: 5,
                passes_completed: 400,
                passes_attempted: 480,
                tackles_won: 15,
                interceptions: 9,
                fouls_committed: 11,
                yellow_cards: 1,
                red_cards: 0,
            }],
        }
    }

    fn fixtures_of(history: &StatsState) -> Vec<&str> {
        let rows = history.team_matches.iter();
        rows.map(|row| row.fixture_id.as_str()).collect()
    }

    /// The history in the save, read by a save manager that has seen nothing of the career.
    fn history_on_disk(dir: &tempfile::TempDir, save_id: &str) -> StatsState {
        let mut reader = SaveManager::init(dir.path()).unwrap();
        reader.load_stats_state(save_id).unwrap()
    }

    /// Given a saved career that has played a match since its save was made
    /// When it is saved
    /// Then the match is in the save's history
    #[test]
    fn a_save_writes_the_matches_played_since_the_last_one() {
        let (dir, state, mut saves) = saved_career();
        let save_id = state.get_save_id().unwrap();
        state.append_stats_state(a_match("played-since"));

        persist_active_game(&state, &mut saves, Career::Active).unwrap();

        drop(saves);
        assert_eq!(
            fixtures_of(&history_on_disk(&dir, &save_id)),
            ["played-since"]
        );
    }

    /// Given a career with a match its save does not hold yet
    /// When a save fails, because there is no save of that name to write, and the next one does not
    /// Then the failed save gives the session its history back whole, and the next one writes the
    ///      match
    #[test]
    fn a_save_that_fails_loses_none_of_the_match_history() {
        let (dir, state, mut saves) = saved_career();
        let save_id = state.get_save_id().unwrap();
        state.append_stats_state(a_match("played-since"));
        let live = state.share_stats_state().unwrap();

        state.set_save_id("a-save-that-is-gone".to_string());
        persist_active_game(&state, &mut saves, Career::Active).unwrap_err();

        let kept = state.get_stats_state(|history| fixtures_of(history) == ["played-since"]);
        assert_eq!(kept, Some(true));
        // The session's and this test's.
        assert_eq!(Arc::strong_count(&live), 2);

        state.set_save_id(save_id.clone());
        persist_active_game(&state, &mut saves, Career::Active).unwrap();
        drop(saves);
        assert_eq!(
            fixtures_of(&history_on_disk(&dir, &save_id)),
            ["played-since"]
        );
    }
}
