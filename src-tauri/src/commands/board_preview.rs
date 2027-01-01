//! What a club's board would ask of the user, before the user takes the club
//! (`ofm_core::board_preview`, #1526).

use std::sync::Arc;

use tauri::State;

use ofm_core::board_preview::{career_start_board_preview, job_board_preview, BoardPreview};
use ofm_core::game::Game;
use ofm_core::state::StateManager;

const NO_ACTIVE_GAME: &str = "be.error.noActiveGameSession";

/// What the board of `team_id` would ask if the user took the job there today, by accepting its
/// offer or by applying; `None` when the job cannot be taken or its board would set no mandate. It
/// gives no reasons for a club whose squad the user does not know.
#[tauri::command]
pub async fn get_job_board_preview(
    state: State<'_, Arc<StateManager>>,
    team_id: String,
) -> Result<Option<BoardPreview>, String> {
    get_job_board_preview_internal(&state, &team_id)
}

/// The MCP tools that list jobs and job offers ask `ofm_core` for the same preview, on the copy of
/// the game their list came from.
pub(crate) fn get_job_board_preview_internal(
    state: &StateManager,
    team_id: &str,
) -> Result<Option<BoardPreview>, String> {
    Ok(job_board_preview(copy_of_the_game(state)?, team_id))
}

/// What the board of `team_id` would ask if the user began the career there; `None` once the career
/// has begun, or when its board would set no mandate.
#[tauri::command]
pub async fn get_career_start_board_preview(
    state: State<'_, Arc<StateManager>>,
    team_id: String,
) -> Result<Option<BoardPreview>, String> {
    get_career_start_board_preview_internal(&state, &team_id)
}

/// The `game_preview_team` MCP tool asks `ofm_core` for the same preview, on the copy of the game it
/// checked the choice on.
fn get_career_start_board_preview_internal(
    state: &StateManager,
    team_id: &str,
) -> Result<Option<BoardPreview>, String> {
    Ok(career_start_board_preview(
        copy_of_the_game(state)?,
        team_id,
    ))
}

/// The copy the user is appointed on. The game is locked while it is copied and not while the
/// preview is worked out, which for a career start rebuilds a season's fixtures.
fn copy_of_the_game(state: &StateManager) -> Result<Game, String> {
    state
        .get_game(Clone::clone)
        .ok_or_else(|| NO_ACTIVE_GAME.to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::commands::game_json::active_game_json;
    use crate::commands::messages::tests::choice_message;
    use crate::commands::slices::get_board_expectation_internal;
    use domain::board::BoardState;
    use domain::manager::Manager;
    use domain::stats::StatsState;
    use ofm_core::board_view::BoardExpectationView;
    use ofm_core::career::{begin_career, CareerScope};
    use ofm_core::clock::GameClock;
    use ofm_core::generator::{
        generate_world_data_seeded_with, DefinitionSources, ReputationBasis, WorldGenConfig,
    };
    use ofm_core::state::Career;
    use ofm_core::world::build::{build_game_from_world_data, PastHistory};

    const YEAR: i32 = 2031;
    const NATION: &str = "SCO";

    /// A generated world of one eight-club league on its opening day, with no career begun.
    pub(crate) fn world_before_a_career() -> Game {
        world_with_a_past(0)
    }

    /// The same world with `seasons` seasons behind it.
    pub(crate) fn world_with_a_past(seasons: u32) -> Game {
        let mut config = WorldGenConfig::standard();
        config.nations.retain(|nation| nation.code == NATION);
        config.clubs_per_division = 8;
        config.opening_year = u32::try_from(YEAR).ok();
        let world =
            generate_world_data_seeded_with(1526, &config, &DefinitionSources::embedded_only());
        let manager = Manager::new(
            "mgr-user".into(),
            "Alex".into(),
            "Morgan".into(),
            "1980-01-01".into(),
            "Scotland".into(),
        );
        let clock = GameClock::new(ofm_core::world::start_date_for_year(YEAR).unwrap().into());
        let history = PastHistory {
            start_year: YEAR,
            depth_years: seasons,
        };
        build_game_from_world_data(clock, manager, history, world, ReputationBasis::Stored).0
    }

    /// The user in charge of one club of that world, and another, the id of which it returns,
    /// without a manager and stronger in reputation than any other, so it would take the user on.
    pub(crate) fn career_with_a_vacant_club() -> (Game, String) {
        let mut game = world_before_a_career();
        let own = game.teams[0].id.clone();
        begin_career(
            &mut game,
            &own,
            CareerScope::default(),
            StatsState::default(),
        )
        .expect("the career begins");
        let vacant = &mut game.teams[1];
        vacant.manager_id = None;
        vacant.reputation = 1_000;
        let vacant = vacant.id.clone();
        game.manager.reputation = 900;
        (game, vacant)
    }

    pub(crate) fn offer_id(team_id: &str) -> String {
        format!("job_offer_{team_id}_{YEAR}-07-01")
    }

    /// `game` with an offer from `team_id` in the inbox, not answered yet.
    pub(crate) fn offered_a_job(mut game: Game, team_id: &str) -> Game {
        let mut offer = choice_message(&offer_id(team_id), &["accept", "decline"]);
        offer.date = game.clock.current_date.format("%Y-%m-%d").to_string();
        offer.context.team_id = Some(team_id.to_string());
        game.messages.push(offer);
        game
    }

    /// The board's own state, which the game's JSON leaves out, and how many writes the game has had.
    fn board_and_revision(state: &StateManager) -> (BoardState, u64) {
        state
            .get_game(|game| (game.board.clone(), game.revision))
            .expect("a game is loaded")
    }

    fn state_of(game: Game) -> StateManager {
        let state = StateManager::new();
        state.set_game(game);
        state
    }

    fn asked_now(state: &StateManager) -> BoardExpectationView {
        get_board_expectation_internal(state)
            .expect("a game is loaded")
            .expect("the board has set a mandate")
    }

    fn accept(state: &StateManager, team_id: &str) {
        let offer = offer_id(team_id);
        crate::commands::messages::resolve_message_action_internal(
            state,
            Career::Active,
            &offer,
            &format!("action-{offer}"),
            Some("accept"),
        )
        .expect("the offer is accepted");
    }

    /// Given two games alike with a job offer in the inbox
    /// When in one the user reads what the board would ask, and then both accept the offer
    /// Then reading it changed nothing, the board asks exactly what it showed, and the two games
    ///      are still alike
    #[test]
    fn a_job_preview_is_what_the_accepted_job_brings_and_leaves_the_game_alone() {
        let (game, club) = career_with_a_vacant_club();
        let game = offered_a_job(game, &club);
        let (read, unread) = (state_of(game.clone()), state_of(game));
        let before = active_game_json(&read);
        let board_before = board_and_revision(&read);

        let preview = get_job_board_preview_internal(&read, &club)
            .expect("a game is loaded")
            .expect("the club has a mandate");

        assert_eq!(active_game_json(&read), before);
        assert_eq!(board_and_revision(&read), board_before);
        accept(&read, &club);
        accept(&unread, &club);
        assert_eq!(asked_now(&read), preview.expectation);
        assert_eq!(active_game_json(&read), active_game_json(&unread));
    }

    /// Given a world with no career begun
    /// When the player reads what a club's board would ask, twice, and then takes the club
    /// Then reading it changed nothing and gave the same answer twice, and the board asks exactly
    ///      what it showed
    #[test]
    fn a_career_start_preview_is_what_the_chosen_club_brings_and_leaves_the_game_alone() {
        let state = state_of(world_before_a_career());
        let club = state.get_game(|game| game.teams[0].id.clone()).unwrap();
        let before = active_game_json(&state);
        let board_before = board_and_revision(&state);

        let preview = get_career_start_board_preview_internal(&state, &club)
            .expect("a game is loaded")
            .expect("the club has a mandate");

        assert_eq!(
            get_career_start_board_preview_internal(&state, &club),
            Ok(Some(preview.clone()))
        );
        assert_eq!(active_game_json(&state), before);
        assert_eq!(board_and_revision(&state), board_before);
        let saves = tempfile::tempdir().unwrap();
        let mut save_manager = db::save_manager::SaveManager::init(saves.path()).unwrap();
        crate::commands::game::select_team_internal(
            &state,
            &mut save_manager,
            &club,
            CareerScope::default(),
            |_| Ok(()),
            |_| {},
        )
        .expect("the club is taken");
        assert_eq!(asked_now(&state), preview.expectation);
    }

    /// Given no game is loaded
    /// When either preview is read
    /// Then it answers the no-session key
    #[test]
    fn a_preview_without_a_session_answers_a_key() {
        let state = StateManager::new();
        let refused = Err(NO_ACTIVE_GAME.to_string());

        assert_eq!(get_job_board_preview_internal(&state, "club"), refused);
        assert_eq!(
            get_career_start_board_preview_internal(&state, "club"),
            refused
        );
    }
}
