use log::info;
use ofm_core::game::Game;
use ofm_core::job_offers::{self, JobApplicationResult, JobOpportunity};
use ofm_core::state::{Career, StateManager};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub fn get_available_jobs(
    state: State<'_, Arc<StateManager>>,
) -> Result<Vec<JobOpportunity>, String> {
    info!("[cmd] get_available_jobs");
    state
        .get_game(job_offers::get_available_jobs)
        .ok_or_else(|| "be.error.noActiveGameSession".to_string())
}

#[tauri::command]
pub fn apply_for_job(
    state: State<'_, Arc<StateManager>>,
    team_id: String,
    career_token: u64,
) -> Result<JobApplicationResponse, String> {
    info!("[cmd] apply_for_job: team_id={}", team_id);
    apply_for_job_internal(&state, Career::Token(career_token), &team_id)
}

/// What an application came to, with the game after it.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct JobApplicationResponse {
    pub result: JobApplicationResult,
    pub game: Game,
}

/// A club can hire the manager on the spot. Hold the lock through the decision so a match
/// cannot start between the check and the appointment.
pub fn apply_for_job_internal(
    state: &StateManager,
    career: Career,
    team_id: &str,
) -> Result<JobApplicationResponse, String> {
    let _operation = crate::application::live_session::idle_operation(state)?;
    state.update_game_for(career, |game| {
        let result = job_offers::apply_for_job(game, team_id);
        JobApplicationResponse {
            result,
            game: game.clone(),
        }
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::apply_for_job_internal;
    use chrono::{TimeZone, Utc};
    use domain::manager::Manager;
    use domain::team::Team;
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;
    use ofm_core::state::{Career, StateManager};

    pub(crate) fn state_in_career(token: u64) -> StateManager {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2026, 8, 1, 12, 0, 0).unwrap());
        let manager = Manager::new(
            "m".into(),
            "A".into(),
            "B".into(),
            "1980-01-01".into(),
            "England".into(),
        );
        // An unemployed manager and a club with no manager of the same reputation: the best odds
        // the game gives an application, so the positive half of the test hires.
        let mut vacant_club = Team::new(
            "team-9".into(),
            "Vacant FC".into(),
            "VAC".into(),
            "England".into(),
            "London".into(),
            "Ground".into(),
            20_000,
        );
        vacant_club.reputation = manager.reputation;
        let mut game = Game::new(clock, manager, vec![vacant_club], vec![], vec![], vec![]);
        game.career_token = token;
        let state = StateManager::new();
        state.set_game(game);
        state
    }

    /// Given career B is active (token 2) and a screen holds career A's token (1)
    /// When the screen applies for a job
    /// Then it is refused with the career-changed key and B's game is untouched; with B's own
    ///      token the application goes through.
    #[test]
    fn a_job_application_for_a_replaced_career_is_refused() {
        let state = state_in_career(2);
        let before = crate::commands::game_json::active_game_json(&state);

        let refused = apply_for_job_internal(&state, Career::Token(1), "team-9");

        assert_eq!(refused.err(), Some("be.error.careerChanged".to_string()));
        let after = crate::commands::game_json::active_game_json(&state);
        assert_eq!(after, before);
        let applied = apply_for_job_internal(&state, Career::Token(2), "team-9").unwrap();
        // As the screen receives it.
        let applied = serde_json::to_value(applied).unwrap();
        assert_eq!(applied["result"], "hired");
        assert_eq!(applied["game"]["manager"]["team_id"], "team-9");
        let hired_by = state.get_game(|g| g.manager.team_id.clone()).unwrap();
        assert_eq!(hired_by.as_deref(), Some("team-9"));
    }
}
