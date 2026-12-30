use super::{DepartedContender, forget_departed_contenders};
use crate::schedule::generate_league;
use crate::test_support::game_with_user_at_user;
use domain::player::Position;

/// Given a player who left on the last day of February while a league was
/// unfinished, when checked twelve months later, then expiry clamps to 28 February.
#[test]
fn a_leap_day_departure_expires_at_the_end_of_the_next_february() {
    let mut game = game_with_user_at_user(vec![], vec![]);
    game.clock.current_date = "2025-02-27T00:00:00Z".parse().unwrap();
    let league = generate_league(
        "League",
        2024,
        &["user".into(), "away".into()],
        game.clock.get_date(),
    );
    game.world_history
        .departed_contenders
        .push(DepartedContender {
            competition_id: league.id.clone(),
            season: league.season,
            player_id: "retired".into(),
            player_name: "Pat".into(),
            date_of_birth: "1985-02-03".into(),
            position: Position::Striker,
            team_id: Some("user".into()),
            former_team_ids: vec![],
            stats: Default::default(),
            left_on: "2024-02-29".into(),
            players_ahead: 0,
        });
    game.competitions.push(league);
    forget_departed_contenders(&mut game);
    assert_eq!(game.world_history.departed_contenders.len(), 1);
    game.clock.advance_days(1);
    forget_departed_contenders(&mut game);
    assert!(game.world_history.departed_contenders.is_empty());
}
