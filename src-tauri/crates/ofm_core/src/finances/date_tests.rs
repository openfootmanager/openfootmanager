use super::{CashKind, post, preview_sponsor_pitch};
use crate::test_support::{club_in_442, game_with_user_at_user};

/// Given the same indebted club, when it pitches on consecutive days,
/// then the partner draw uses the one-based day of the year including leap day.
#[test]
fn march_sponsor_pitches_move_by_one_partner_in_a_leap_year() {
    let mut game = game_with_user_at_user(vec![club_in_442("user")], vec![]);
    post(
        &mut game,
        "user",
        -1_025_000,
        CashKind::PlayerWages,
        "2024-02-27".parse().unwrap(),
    )
    .unwrap();
    for (date, name) in [
        ("2024-02-28", "Summit Capital"),
        ("2024-02-29", "Evergreen Foods"),
        ("2024-03-01", "Northstar Logistics"),
        ("2025-03-01", "Evergreen Foods"),
    ] {
        game.clock.current_date = format!("{date}T12:00:00Z").parse().unwrap();
        assert_eq!(
            preview_sponsor_pitch(&game, "user").unwrap().sponsor_name,
            name,
            "{date}"
        );
    }
}
