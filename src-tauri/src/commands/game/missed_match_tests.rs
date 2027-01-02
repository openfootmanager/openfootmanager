//! Choosing a club in a career that opens too late for some of its matches (#807).

use db::save_manager::SaveManager;
use ofm_core::career::CareerScope;
use ofm_core::state::StateManager;

use super::select_team_internal;
use super::testkit::{
    assert_every_match_was_played_and_saved, make_game_with_missed_matches, sample_stats_state,
    statistics_in_save,
};
use crate::application::career::install_career;

/// Given a career that opens in October, with its league's two August matches still to play
/// When the player picks a club
/// Then both were played, and their statistics are in the save's file beside those it had; the
///      caller heard of each day from the first of them
#[test]
fn the_matches_a_career_missed_are_in_its_save() {
    let dir = tempfile::tempdir().unwrap();
    let mut saves = SaveManager::init(dir.path()).unwrap();
    let state = StateManager::new();
    install_career(
        &state,
        make_game_with_missed_matches(),
        sample_stats_state(),
        None,
    );

    let mut progress = Vec::new();

    let (game, save_id) = select_team_internal(
        &state,
        &mut saves,
        "team1",
        CareerScope::default(),
        |_| Ok(()),
        |step| progress.push(step),
    )
    .unwrap();

    let saved = statistics_in_save(dir.path(), &save_id);
    assert_every_match_was_played_and_saved(&game, &saved);
    assert_eq!(saved.team_matches().len(), 1 + 2 * 2);
    // 7 August to 30 September.
    let days_played: Vec<usize> = progress.iter().map(|step| step.days_played).collect();
    assert_eq!(days_played, (1..=55).collect::<Vec<_>>());
}

/// Given the same career, bound to a save that is not there any more
/// When the player picks a club, and its missed matches are played but the save fails
/// Then the career in play is as it was: no club, no match played, no statistics added
#[test]
fn a_club_choice_that_fails_after_the_matches_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut saves = SaveManager::init(dir.path()).unwrap();
    let state = StateManager::new();
    install_career(
        &state,
        make_game_with_missed_matches(),
        sample_stats_state(),
        Some("deleted-save".to_string()),
    );
    let in_play = || {
        (
            state
                .get_game(|game| serde_json::to_value(game).unwrap())
                .unwrap(),
            state
                .get_stats_state(|stats| serde_json::to_value(stats).unwrap())
                .unwrap(),
            state.get_save_id(),
        )
    };
    let before = in_play();
    let mut days = 0;

    let refused = select_team_internal(
        &state,
        &mut saves,
        "team1",
        CareerScope::default(),
        |_| Ok(()),
        |_| days += 1,
    );

    assert!(refused.is_err());
    assert_eq!(days, 55, "the matches were played before it failed");
    assert!(in_play() == before, "the career in play changed");
}
