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

/// Given the same instant written two ways, when the daily article cap is checked,
/// then only the exact spelling spends a slot.
#[test]
fn the_world_news_limit_counts_each_timestamp_spelling_separately() {
    use domain::news::{NewsArticle, NewsCategory};
    let mut game = game_with_user_at_user(vec![], vec![]);
    let offset = "2026-07-01T00:00:00+00:00";
    let zulu = "2026-07-01T00:00:00Z";
    game.news.push(NewsArticle::new(
        "story".into(),
        String::new(),
        String::new(),
        String::new(),
        offset.into(),
        NewsCategory::Editorial,
    ));
    let capacity = super::MAX_DAILY_WORLD_NEWS_ARTICLES;
    assert_eq!(
        super::available_world_news_slots(&game, offset),
        capacity - 1
    );
    assert_eq!(super::available_world_news_slots(&game, zulu), capacity);
}

/// Given two spellings of each rumour date, when pruning at the 28-day boundary,
/// then both expire together and leap day counts toward the retention period.
#[test]
fn rumour_retention_compares_the_calendar_day_across_both_utc_spellings() {
    use domain::league::{League, TransferRumour};
    let mut league = League::new(
        "league".into(),
        "League".into(),
        2024,
        &["a".into(), "b".into()],
    );
    for day in ["2024-02-28", "2024-02-29"] {
        for suffix in ["Z", "+00:00"] {
            league.transfer_rumours.push(TransferRumour {
                id: format!("{day}{suffix}"),
                date: format!("{day}T00:00:00{suffix}"),
                player_id: "p".into(),
                player_name: "Pat".into(),
                team_id: "a".into(),
                team_name: "A".into(),
            });
        }
    }
    super::prune_stale_transfer_rumours(&mut league, "2024-03-27".parse().unwrap());
    assert_eq!(
        league
            .transfer_rumours
            .iter()
            .map(|r| r.date.as_str())
            .collect::<Vec<_>>(),
        ["2024-02-29T00:00:00Z", "2024-02-29T00:00:00+00:00"]
    );
}
