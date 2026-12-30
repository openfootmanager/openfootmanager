use super::derive_season_context;
use crate::schedule::generate_league;
use crate::test_support::game_with_user_at_user;

/// Given a league that opened on leap day, when its next transfer window is
/// shown, then the next opener is clamped without moving this season's bounds.
#[test]
fn the_next_window_counts_thirty_days_either_side_of_the_clamped_opener() {
    let mut game = game_with_user_at_user(vec![], vec![]);
    game.clock.current_date = "2025-01-01T00:00:00Z".parse().unwrap();
    game.league = Some(generate_league(
        "League",
        2024,
        &["user".into(), "away".into()],
        "2024-02-29T00:00:00Z".parse().unwrap(),
    ));
    let context = derive_season_context(&game);
    assert_eq!(context.season_start.as_deref(), Some("2024-02-29"));
    assert_eq!(context.season_end.as_deref(), Some("2024-03-07"));
    assert_eq!(
        context.transfer_window.opens_on.as_deref(),
        Some("2025-01-29")
    );
    assert_eq!(
        context.transfer_window.closes_on.as_deref(),
        Some("2025-03-30")
    );
}
