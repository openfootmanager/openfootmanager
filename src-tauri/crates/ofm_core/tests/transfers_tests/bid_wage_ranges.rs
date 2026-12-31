//! What a bid's preview tells of the wage a player would ask: exact for one the club knows, a range
//! for a stranger.

use super::*;
use ofm_core::game::ScoutedPlayer;
use ofm_core::transfers::TransferBidFinancialProjection;

const FEE: u64 = 1_000_000;

/// A bid target of 26 rated `ovr` at a club the manager does not know. Rated 65 he is worth
/// 2,535,000, between 2,000,000 and 3,000,000; he asks 13,500 and the asks at those two are 10,500
/// and 15,500.
fn stranger_rated(ovr: u8) -> Game {
    let mut player = make_player("target");
    player.ovr = ovr;
    let mut game = make_game_with_player(player, vec![], 50_000_000, 50_000_000);
    game.teams[0].reputation = 50;
    game
}

fn scout_the_target(game: &mut Game) {
    let player = &game.players[0];
    let mut attributes = player.attributes.clone();
    ofm_core::player_rating::move_attributes_to(
        &mut attributes,
        &player.natural_position,
        player.ovr,
    );
    game.scouted_players.push(ScoutedPlayer {
        player_id: "target".to_string(),
        scouted_on: "2026-07-20".to_string(),
        attributes,
        potential: None,
        scout_name: None,
    });
}

fn preview(game: &Game) -> TransferBidFinancialProjection {
    project_transfer_bid_financial_impact(game, "target", FEE).expect("a preview")
}

/// Given a stranger who would ask 13,500, at a club that pays 12,000 a week on a budget of 200,000
/// When a bid for him is previewed
/// Then his ask is 10,500 to 15,500, the bill after the bid is 22,500 to 27,500 and its share of the
///      budget 11% to 14%: each end counts the wages the club already pays, and none gives the 13,500
#[test]
fn a_strangers_bid_preview_gives_only_ranges_of_his_ask() {
    let mut game = stranger_rated(65);
    game.teams[0].wage_budget = 200_000;
    game.players
        .iter_mut()
        .find(|player| player.team_id.as_deref() == Some("team-1"))
        .expect("the club has a squad")
        .stage_wage(12_000);

    let shown = preview(&game);

    assert_eq!(shown.current_weekly_wage_spend, 12_000);
    assert_eq!(
        (
            shown.incoming_player_weekly_wage,
            shown.incoming_player_weekly_wage_to
        ),
        (10_500, Some(15_500))
    );
    assert_eq!(
        (
            shown.projected_weekly_wage_spend,
            shown.projected_weekly_wage_spend_to
        ),
        (22_500, Some(27_500))
    );
    assert_eq!(shown.annual_wage_bill_after, 22_500);
    assert_eq!(
        (
            shown.projected_wage_budget_usage_pct,
            shown.projected_wage_budget_usage_pct_to
        ),
        (11, Some(14))
    );
}

/// Given strangers of 26 rated 60 and 70, both worth between 2,000,000 and 3,000,000
/// When a bid for each is previewed
/// Then the two previews are the same: nothing in them tells the ratings apart
#[test]
fn a_bid_preview_does_not_tell_two_strangers_in_one_range_apart() {
    assert_eq!(preview(&stranger_rated(60)), preview(&stranger_rated(70)));
}

/// Given the stranger who would ask 13,500, and a current scout report on him
/// When a bid for him is previewed
/// Then his ask is exactly 13,500 and no figure is a range
#[test]
fn a_scouted_targets_bid_preview_is_exact() {
    let mut game = stranger_rated(65);
    scout_the_target(&mut game);

    let shown = preview(&game);

    assert_eq!(shown.incoming_player_weekly_wage, 13_500);
    assert_eq!(
        shown.projected_weekly_wage_spend - shown.current_weekly_wage_spend,
        13_500
    );
    assert_eq!(
        (
            shown.incoming_player_weekly_wage_to,
            shown.projected_weekly_wage_spend_to,
            shown.projected_wage_budget_usage_pct_to
        ),
        (None, None, None)
    );
}

/// Whether the board of a club with no wage bill and this wage budget would refuse the stranger, who
/// asks between 10,500 and 15,500, for certain, and whether it only might. It stops at 110% of the
/// budget.
fn refusal_on_a_budget_of(wage_budget: i64) -> (bool, bool) {
    let mut game = stranger_rated(65);
    game.teams[0].wage_budget = wage_budget;
    let shown = preview(&game);
    assert_eq!(shown.current_weekly_wage_spend, 0);
    (
        shown.blocked_by_wage_policy,
        shown.may_be_blocked_by_wage_policy,
    )
}

/// Given a board that stops at 9,900, under the foot of a stranger's range
/// When a bid for him is previewed
/// Then the refusal is certain
#[test]
fn a_board_that_cannot_pay_the_foot_of_the_range_is_sure_to_refuse() {
    assert_eq!(refusal_on_a_budget_of(9_000), (true, false));
}

/// Given a board that stops at 13,200, inside a stranger's range
/// When a bid for him is previewed
/// Then the refusal is possible and not certain
#[test]
fn a_board_that_cannot_pay_the_top_of_the_range_might_refuse() {
    assert_eq!(refusal_on_a_budget_of(12_000), (false, true));
}

/// Given a board that stops at 22,000, over the top of a stranger's range
/// When a bid for him is previewed
/// Then no refusal is possible
#[test]
fn a_board_that_can_pay_the_top_of_the_range_does_not_refuse() {
    assert_eq!(refusal_on_a_budget_of(20_000), (false, false));
}
