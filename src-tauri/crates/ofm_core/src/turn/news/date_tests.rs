use super::weekly_digest_suffix;
use crate::test_support::game_with_user_at_user;

/// Given a digest near New Year, when its key is built, then both parts
/// belong to the ISO week, including week 53 and the zero-padded first week.
#[test]
fn the_digest_year_can_differ_from_the_calendar_year_in_either_direction() {
    let mut game = game_with_user_at_user(vec![], vec![]);
    for (day, key) in [
        ("2020-12-28", "2020_w53"),
        ("2021-01-03", "2020_w53"),
        ("2021-01-04", "2021_w01"),
        ("2024-12-30", "2025_w01"),
    ] {
        game.clock.current_date = format!("{day}T00:00:00Z").parse().unwrap();
        assert_eq!(weekly_digest_suffix(&game), key, "{day}");
    }
}
