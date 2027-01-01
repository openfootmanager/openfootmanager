//! The money a club can raise when it is under pressure, and when it may ask: the sponsor pitch,
//! the marketing campaign, and the weekly income the finance screen projects. Every club here is
//! test FC from `make_monday_game`, with a weekly wage bill of 1,700.

use super::*;

/// Given test FC with no sponsor and a home league match on Thursday, three days away, in a
///       40,000 stadium
/// When its finance snapshot is taken on Monday
/// Then its weekly recurring income is that match's expected gate: sponsor income plus the gates
///      due this week
#[test]
fn the_finance_snapshot_adds_this_weeks_home_gate_to_sponsor_income() {
    let mut game = make_monday_game();
    let thursday = Fixture {
        id: "thursday".to_string(),
        matchday: 1,
        date: "2025-06-19".to_string(),
        home_team_id: "team1".to_string(),
        away_team_id: "team2".to_string(),
        competition: FixtureCompetition::League,
        status: FixtureStatus::Scheduled,
        ..Default::default()
    };
    game.competitions = vec![League {
        id: "l1".to_string(),
        name: "Test League".to_string(),
        season: 1,
        fixtures: vec![thursday.clone()],
        standings: vec![StandingEntry::new("team1".to_string())],
        ..Default::default()
    }];
    game.sync_legacy_league();
    let gate = finances::gate::expected_gate(&game, 40_000, &thursday).expect("a priced gate");
    assert!(gate > 0, "a full stadium takes something");

    let snapshot = finances::team_finance_snapshot(&game, "team1").expect("a snapshot");

    assert_eq!(
        (
            snapshot.weekly_sponsor_income,
            snapshot.weekly_recurring_income
        ),
        (0, gate + standing_income(&game, "team1"))
    );
}

/// Given test FC on a wage bill its income does not cover, a home match on Thursday, and three weeks
///       of cash left once that match's gate is counted
/// When the weekly finances run
/// Then the finance director warns of three weeks and of the whole weekly bill, as the snapshot does
#[test]
fn the_runway_warning_counts_this_weeks_home_gate() {
    let mut game = make_monday_game();
    game.players[0].stage_wage(1_200_000);
    let thursday = Fixture {
        id: "thursday".to_string(),
        matchday: 1,
        date: "2025-06-19".to_string(),
        home_team_id: "team1".to_string(),
        away_team_id: "team2".to_string(),
        competition: FixtureCompetition::League,
        status: FixtureStatus::Scheduled,
        ..Default::default()
    };
    let gate = finances::gate::expected_gate(&game, 40_000, &thursday).expect("a priced gate");
    game.competitions = vec![League {
        id: "l1".to_string(),
        name: "Test League".to_string(),
        season: 1,
        fixtures: vec![thursday],
        standings: vec![StandingEntry::new("team1".to_string())],
        ..Default::default()
    }];
    game.sync_legacy_league();
    let wages = finances::calc_wages(&game, "team1");
    let standing = standing_income(&game, "team1");
    let lost_a_week = wages - standing - gate;
    assert!(lost_a_week > 0, "the club loses money every week");
    // Today's wages and income are posted before the director looks.
    game.teams[0].finance = wages - standing + 3 * lost_a_week;

    finances::process_weekly_finances(&mut game);

    let message = game
        .messages
        .iter()
        .find(|message| message.id.starts_with("finance_warning_"))
        .expect("the finance director warns of the runway");
    assert_eq!(message.i18n_params["weeksLeft"], "3");
    assert_eq!(message.i18n_params["weeklyWages"], wages.to_string());
    let snapshot = finances::team_finance_snapshot(&game, "team1").expect("a snapshot");
    assert_eq!(snapshot.cash_runway_weeks, Some(3));
}

/// Given test FC in debt (−60,000) and far over its wage budget: the campaign's gross revenue
///       clamps to its 250,000 ceiling
/// When it runs a marketing campaign
/// Then the campaign costs a quarter of that, 62,500
#[test]
fn a_marketing_campaign_costs_a_quarter_of_its_gross_revenue() {
    let mut game = make_monday_game();
    game.teams[0].wage_budget = 50_000;
    game.teams[0].finance = -60_000;

    let result = finances::request_marketing_campaign(&mut game, "team1").expect("campaign");

    assert_eq!(
        (result.gross_revenue, result.campaign_cost),
        (250_000, 62_500)
    );
}

/// Given a small club (reputation 100, 20,000 seats) in debt and over its wage budget
/// When it runs a marketing campaign
/// Then the gross revenue is the sum of its parts, under the ceiling: 25,000 for reputation,
///      60,000 for the stadium, 40,000 for Critical finances, 20,000 for debt and 15,000 for wage
///      pressure, 160,000 in all
#[test]
fn a_marketing_campaigns_gross_revenue_sums_reputation_stadium_and_pressure() {
    let mut game = make_monday_game();
    game.teams[0].reputation = 100;
    game.teams[0].stadium_capacity = 20_000;
    game.teams[0].finance = -60_000;
    game.teams[0].wage_budget = 1_000;

    let result = finances::request_marketing_campaign(&mut game, "team1").expect("campaign");

    assert_eq!(result.gross_revenue, 160_000);
}

/// Given test FC (reputation 500) in debt and over its wage budget, with no league position
/// When it pitches for a sponsor
/// Then the offer is 160,000 a week: the 40,000 base, 60,000 for reputation, 25,000 for Critical
///      finances, 15,000 for wage pressure and 20,000 for debt
#[test]
fn a_sponsor_pitch_pays_more_for_a_club_under_financial_pressure() {
    let mut game = make_monday_game();
    game.teams[0].wage_budget = 1_000;
    game.teams[0].finance = -10_000;

    let result = finances::request_sponsor_pitch(&mut game, "team1").expect("pitch");

    assert_eq!(result.weekly_amount, 160_000);
}

/// Given test FC solvent (10,000 in cash) and well within its wage budget, but with only about
///       five weeks of cash left
/// When it asks for a marketing campaign
/// Then it gets one: a short runway is enough on its own
#[test]
fn a_solvent_club_with_eight_weeks_of_cash_left_or_less_can_run_a_marketing_campaign() {
    let mut game = make_monday_game();
    spend_the_standing_income(&mut game, "team1");
    game.teams[0].finance = 10_000;

    assert!(finances::request_marketing_campaign(&mut game, "team1").is_ok());
}

/// Given test FC solvent (10,000 in cash) and well within its wage budget, but with only about
///       five weeks of cash left
/// When it pitches for a sponsor
/// Then it may: a short runway is enough on its own
#[test]
fn a_solvent_club_with_eight_weeks_of_cash_left_or_less_can_pitch_for_a_sponsor() {
    let mut game = make_monday_game();
    spend_the_standing_income(&mut game, "team1");
    game.teams[0].finance = 10_000;

    assert!(finances::request_sponsor_pitch(&mut game, "team1").is_ok());
}

/// Test FC with plenty of cash, its 1,700 bill 10 over a 1,690 budget: over budget, but at less
/// than 1% over its status is only Watch.
fn a_club_just_over_its_wage_budget() -> Game {
    let mut game = make_monday_game();
    game.teams[0].wage_budget = 1_690;
    game
}

/// Given a club less than 1% over its wage budget, with plenty of cash
/// When it pitches for a sponsor
/// Then it may: being over budget at all is reason enough
#[test]
fn a_club_less_than_one_percent_over_its_wage_budget_can_pitch_for_a_sponsor() {
    let mut game = a_club_just_over_its_wage_budget();

    assert!(finances::request_sponsor_pitch(&mut game, "team1").is_ok());
}

/// Given a club less than 1% over its wage budget, with plenty of cash
/// When it asks for a marketing campaign
/// Then it gets one: being over budget at all is reason enough
#[test]
fn a_club_less_than_one_percent_over_its_wage_budget_can_run_a_marketing_campaign() {
    let mut game = a_club_just_over_its_wage_budget();

    assert!(finances::request_marketing_campaign(&mut game, "team1").is_ok());
}

/// Given test FC just over its wage budget, with little cash, and wages its standing income exactly
///       covers, so its runway is safe only while that income is counted
/// When the weekly finances run
/// Then the director's message offers the levers the Finances tab opens, and no other
#[test]
fn the_directors_message_offers_the_levers_the_finances_tab_opens() {
    let mut game = make_monday_game();
    let standing = standing_income(&game, "team1");
    let others = finances::calc_wages(&game, "team1") - 1_000;
    game.players[0].stage_wage(u32::try_from(standing - others).unwrap());
    game.teams[0].wage_budget = standing - 10;
    game.teams[0].finance = 10_000;

    finances::process_weekly_finances(&mut game);

    let tab = finances::finance_action_previews(&game, "team1").expect("the club has a tab");
    let opened: Vec<&str> = [
        (tab.board_support.is_some(), "lever_board_support"),
        (tab.sponsor_pitch.is_some(), "lever_sponsor_pitch"),
        (tab.marketing_campaign.is_some(), "lever_marketing_campaign"),
    ]
    .into_iter()
    .filter_map(|(is_open, lever)| is_open.then_some(lever))
    .collect();
    assert_eq!(opened, ["lever_sponsor_pitch", "lever_marketing_campaign"]);
    let messages = lever_messages(&game);
    assert_eq!(messages.len(), 1);
    assert_eq!(offered_levers(messages[0]), opened);
}
