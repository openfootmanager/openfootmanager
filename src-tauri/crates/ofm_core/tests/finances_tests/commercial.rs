//! A club's standing commercial income: every club is paid it every Monday, by one rule of its
//! reputation and its division's tier, and a sponsor deal the player signs is paid on top (#669).

use super::*;
use domain::finance::CashKind;
use domain::league::League;
use ofm_core::finances::commercial::weekly_commercial;

fn amounts_of(game: &Game, club_id: &str, kind: CashKind) -> Vec<i64> {
    game.cash_journal
        .iter()
        .filter(|post| post.club_id == club_id && post.kind == kind)
        .map(|post| post.amount)
        .collect()
}

/// Test FC (the user's) and Rovers, two clubs of one reputation, with no league table.
fn two_clubs_of_reputation(reputation: u32) -> Game {
    let mut game = make_monday_game();
    game.teams.push(make_team("team2", "Rovers FC"));
    for team in &mut game.teams {
        team.reputation = reputation;
    }
    game
}

/// A division of the first country's league ladder with no calendar identity, as every save from
/// before 1 October 2026 has them: its place on the ladder is its `priority`, ranked within the
/// country.
fn plain_division(id: &str, priority: u32, club_ids: &[&str]) -> League {
    let ids: Vec<String> = club_ids.iter().map(|id| id.to_string()).collect();
    let mut league = League::new(id.to_string(), id.to_string(), 2025, &ids);
    league.country_id = Some("ENG".to_string());
    league.priority = priority;
    league
}

/// Given the user's club and another club of the same reputation, neither in a division with a tier
/// When a Monday's finances are processed
/// Then each is paid the rule's income for that reputation, the same amount, once
#[test]
fn every_club_is_paid_its_standing_income_by_the_same_rule() {
    let mut game = two_clubs_of_reputation(600);

    finances::process_weekly_finances(&mut game);

    let expected = weekly_commercial(600, None).total();
    assert_eq!(
        amounts_of(&game, "team1", CashKind::CommercialIncome),
        vec![expected]
    );
    assert_eq!(
        amounts_of(&game, "team2", CashKind::CommercialIncome),
        vec![expected]
    );
}

/// Given two clubs of one reputation in a country's first and second divisions, neither division
///       having a calendar identity, their `priority` being 0 and 1
/// When a Monday's finances are processed
/// Then each is paid the rule's income for its rung of the ladder, and the first division's is larger
#[test]
fn a_clubs_division_tier_sets_its_broadcast_money() {
    let mut game = two_clubs_of_reputation(600);
    game.competitions = vec![
        plain_division("first", 0, &["team1"]),
        plain_division("second", 1, &["team2"]),
    ];

    finances::process_weekly_finances(&mut game);

    let first = amounts_of(&game, "team1", CashKind::CommercialIncome);
    let second = amounts_of(&game, "team2", CashKind::CommercialIncome);
    assert_eq!(first, vec![weekly_commercial(600, Some(1)).total()]);
    assert_eq!(second, vec![weekly_commercial(600, Some(2)).total()]);
    assert!(first[0] > second[0]);
}

/// Given a world whose `priority` is a running counter (17 and 203), not 0 and 1
/// When a Monday's finances are processed
/// Then the tier is the rung of the ladder, the first and second division, not the counter
#[test]
fn the_tier_is_the_rung_of_the_ladder_not_the_value_of_the_priority() {
    let mut game = two_clubs_of_reputation(600);
    game.competitions = vec![
        plain_division("first", 17, &["team1"]),
        plain_division("second", 203, &["team2"]),
    ];

    finances::process_weekly_finances(&mut game);

    assert_eq!(
        amounts_of(&game, "team1", CashKind::CommercialIncome),
        vec![weekly_commercial(600, Some(1)).total()]
    );
    assert_eq!(
        amounts_of(&game, "team2", CashKind::CommercialIncome),
        vec![weekly_commercial(600, Some(2)).total()]
    );
}

/// Given a save with only the legacy league table, a first division that lists one club
/// When a Monday's finances are processed
/// Then that club is paid its division's tier, and a club the table does not list is not: it takes
///      no tier from a table it is not in
#[test]
fn a_club_outside_the_legacy_league_table_does_not_take_its_tier() {
    let mut game = two_clubs_of_reputation(600);
    game.competitions.clear();
    game.league = Some(plain_division("legacy", 5, &["team1"]));

    finances::process_weekly_finances(&mut game);

    assert_eq!(
        amounts_of(&game, "team1", CashKind::CommercialIncome),
        vec![weekly_commercial(600, Some(1)).total()]
    );
    assert_eq!(
        amounts_of(&game, "team2", CashKind::CommercialIncome),
        vec![weekly_commercial(600, None).total()]
    );
}

/// Given a legacy save as it loads: its one league table promoted into `competitions` with no
///       country, which puts it on no country's ladder
/// When a Monday's finances are processed
/// Then the clubs it lists are paid as the top flight and a club it does not list is not
#[test]
fn the_one_country_less_table_of_a_loaded_legacy_save_is_the_top_flight() {
    let mut game = two_clubs_of_reputation(600);
    let mut table = plain_division("league", 0, &["team1"]);
    table.country_id = None;
    game.competitions = vec![table];

    finances::process_weekly_finances(&mut game);

    assert_eq!(
        amounts_of(&game, "team1", CashKind::CommercialIncome),
        vec![weekly_commercial(600, Some(1)).total()]
    );
    assert_eq!(
        amounts_of(&game, "team2", CashKind::CommercialIncome),
        vec![weekly_commercial(600, None).total()]
    );
}

/// Given two authored divisions with no country, which have no ladder to say which is higher
/// When a Monday's finances are processed
/// Then both are paid the lowest rate, as a club in no division is
#[test]
fn several_country_less_tables_are_paid_the_lowest_rate() {
    let mut game = two_clubs_of_reputation(600);
    let mut first = plain_division("authored-a", 0, &["team1"]);
    first.country_id = None;
    let mut second = plain_division("authored-b", 1, &["team2"]);
    second.country_id = None;
    game.competitions = vec![first, second];

    finances::process_weekly_finances(&mut game);

    for club in ["team1", "team2"] {
        assert_eq!(
            amounts_of(&game, club, CashKind::CommercialIncome),
            vec![weekly_commercial(600, None).total()],
            "{club}"
        );
    }
}

/// Given a club that spends its whole standing income on one wage, with ten weeks of cash left
///       after the week (17,000 at a net of 1,700 a week)
/// When the board's weekly charge is worked out
/// Then it charges nothing: the board reads the club's weekly net with its standing income in it
#[test]
fn the_board_reads_the_clubs_net_with_its_standing_income_in_it() {
    let mut game = make_monday_game();
    spend_the_standing_income(&mut game, "team1");
    game.teams[0].finance = 18_700;
    game.manager.satisfaction = 60;

    finances::process_weekly_finances(&mut game);

    assert_eq!(game.manager.satisfaction, 60);
    assert_eq!(finance_pressure_messages(&game), 0);
}

/// Given a club with no reputation at all
/// When a Monday's finances are processed
/// Then it is still paid the floor of the rule, not nothing
#[test]
fn a_club_with_no_reputation_is_still_paid_the_floor() {
    let mut game = two_clubs_of_reputation(0);

    finances::process_weekly_finances(&mut game);

    let paid = amounts_of(&game, "team1", CashKind::CommercialIncome);
    assert_eq!(paid, vec![weekly_commercial(0, None).total()]);
    assert!(paid[0] > 0);
}

/// Given a club with a sponsor deal the player signed
/// When a Monday's finances are processed
/// Then the deal is paid as a sponsorship, on top of the standing income, which is unchanged by it
#[test]
fn a_sponsor_deal_is_paid_on_top_of_the_standing_income() {
    let mut with_deal = two_clubs_of_reputation(600);
    with_deal.teams[0].sponsorship = Some(Sponsorship {
        sponsor_name: "Acme".to_string(),
        base_value: 50_000,
        remaining_weeks: 5,
        bonus_criteria: vec![],
    });
    let mut without_deal = two_clubs_of_reputation(600);

    finances::process_weekly_finances(&mut with_deal);
    finances::process_weekly_finances(&mut without_deal);

    assert_eq!(
        amounts_of(&with_deal, "team1", CashKind::Sponsorship),
        vec![50_000]
    );
    assert_eq!(
        amounts_of(&with_deal, "team1", CashKind::CommercialIncome),
        amounts_of(&without_deal, "team1", CashKind::CommercialIncome),
    );
    assert!(amounts_of(&without_deal, "team1", CashKind::Sponsorship).is_empty());
}

/// Given a club that has been paid on one Monday
/// When the next Monday's finances are processed
/// Then it is paid again: one post a week
#[test]
fn the_standing_income_is_paid_every_monday() {
    let mut game = two_clubs_of_reputation(600);

    finances::process_weekly_finances(&mut game);
    game.clock.advance_days(7);
    finances::process_weekly_finances(&mut game);

    let expected = weekly_commercial(600, None).total();
    assert_eq!(
        amounts_of(&game, "team1", CashKind::CommercialIncome),
        vec![expected, expected]
    );
}

/// Given a club with no sponsor deal and no home match this week
/// When its finance snapshot is taken
/// Then its weekly recurring income is the standing income, and its sponsor income is still zero
///      (the Finances tab's "sponsor income" is the player's deal)
#[test]
fn the_snapshot_counts_the_standing_income_as_recurring_and_not_as_a_sponsor_deal() {
    let mut game = two_clubs_of_reputation(600);
    game.teams[0].finance = 5_000_000;

    let snapshot = finances::team_finance_snapshot(&game, "team1").expect("a snapshot");

    assert_eq!(snapshot.weekly_sponsor_income, 0);
    assert_eq!(
        snapshot.weekly_recurring_income,
        weekly_commercial(600, None).total()
    );
}

/// Given two clubs of one reputation, in a country's first and second divisions
/// When each club's finance snapshot is taken
/// Then each counts the standing income of its own rung: the snapshot reads the tier as the
///      payday does
#[test]
fn the_snapshot_reads_each_clubs_tier_as_payday_does() {
    let mut game = two_clubs_of_reputation(600);
    game.competitions = vec![
        plain_division("first", 0, &["team1"]),
        plain_division("second", 1, &["team2"]),
    ];

    let first = finances::team_finance_snapshot(&game, "team1").expect("a snapshot");
    let second = finances::team_finance_snapshot(&game, "team2").expect("a snapshot");

    assert_eq!(
        first.weekly_recurring_income,
        weekly_commercial(600, Some(1)).total()
    );
    assert_eq!(
        second.weekly_recurring_income,
        weekly_commercial(600, Some(2)).total()
    );
}
