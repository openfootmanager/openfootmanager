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
    use domain::manager::Manager;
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
}
