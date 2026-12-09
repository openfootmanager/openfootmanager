//! A club's standing commercial income: every club is paid it every Monday, by one rule of its
//! reputation and its division's tier, and a sponsor deal the player signs is paid on top (#669).

use super::*;
use domain::competition_calendar::{CalendarMetadata, DivisionIdentity, SeasonCalendar};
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

fn division_of_tier(id: &str, tier: u32, club_ids: &[&str]) -> League {
    let ids: Vec<String> = club_ids.iter().map(|id| id.to_string()).collect();
    let mut league = League::new(id.to_string(), id.to_string(), 2025, &ids);
    league.calendar = Some(CalendarMetadata {
        season: SeasonCalendar {
            division: Some(DivisionIdentity {
                family_id: "family".to_string(),
                tier,
                phase: Default::default(),
            }),
            ..Default::default()
        },
        ..Default::default()
    });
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

/// Given two clubs of one reputation, one in a first division and one in a third
/// When a Monday's finances are processed
/// Then each is paid the rule's income for its own tier, and the first division's is the larger
#[test]
fn a_clubs_division_tier_sets_its_broadcast_money() {
    let mut game = two_clubs_of_reputation(600);
    game.competitions = vec![
        division_of_tier("first", 1, &["team1"]),
        division_of_tier("third", 3, &["team2"]),
    ];

    finances::process_weekly_finances(&mut game);

    let first = amounts_of(&game, "team1", CashKind::CommercialIncome);
    let third = amounts_of(&game, "team2", CashKind::CommercialIncome);
    assert_eq!(first, vec![weekly_commercial(600, Some(1)).total()]);
    assert_eq!(third, vec![weekly_commercial(600, Some(3)).total()]);
    assert!(first[0] > third[0]);
}

/// Given a save with only the legacy league table, a first division that lists one club
/// When a Monday's finances are processed
/// Then that club is paid its division's tier, and a club the table does not list is not: it takes
///      no tier from a table it is not in
#[test]
fn a_club_outside_the_legacy_league_table_does_not_take_its_tier() {
    let mut game = two_clubs_of_reputation(600);
    game.competitions.clear();
    game.league = Some(division_of_tier("legacy", 1, &["team1"]));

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
