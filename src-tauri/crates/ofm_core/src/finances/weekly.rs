//! The posts a club's week produces on a Monday: its wages, upkeep, standing commercial income
//! and sponsor deal.

use std::collections::HashMap;

use domain::date::Day;
use domain::finance::CashKind;

use super::league_position::league_positions;
use super::{PostRequest, calc_upkeep, evaluate_sponsorship_bonus, player_weekly_wage_for_team};
use crate::game::Game;

/// Each club's weekly player wages, by club id.
fn player_wages_by_club(game: &Game) -> HashMap<String, i64> {
    // Sum each player's weekly wage into his team in a single pass, instead of
    // rescanning every player once per team
    // (O(teams * players) -> O(teams + players)).
    let mut player_wages_by_team: HashMap<String, i64> = HashMap::new();
    for player in &game.players {
        if let Some(loan) = &player.active_loan {
            add_weekly_wage(
                &mut player_wages_by_team,
                &loan.loan_team_id,
                player_weekly_wage_for_team(player, &loan.loan_team_id),
            );
            add_weekly_wage(
                &mut player_wages_by_team,
                &loan.parent_team_id,
                player_weekly_wage_for_team(player, &loan.parent_team_id),
            );
        } else if let Some(team_id) = &player.team_id {
            add_weekly_wage(&mut player_wages_by_team, team_id, i64::from(player.wage()));
        }
    }
    player_wages_by_team
}

/// Each club's weekly staff wages, by club id. A club that pays none is absent.
pub(crate) fn staff_wages_by_club(game: &Game) -> HashMap<String, i64> {
    let mut staff_wages_by_team: HashMap<String, i64> = HashMap::new();
    for staff_member in &game.staff {
        if let Some(team_id) = &staff_member.team_id {
            add_weekly_wage(
                &mut staff_wages_by_team,
                team_id,
                i64::from(staff_member.wage),
            );
        }
    }
    staff_wages_by_team
}

fn add_weekly_wage(map: &mut HashMap<String, i64>, team_id: &str, amount: i64) {
    if amount == 0 {
        return;
    }
    if let Some(total) = map.get_mut(team_id) {
        *total += amount;
    } else {
        map.insert(team_id.to_string(), amount);
    }
}

/// Every club's posts for the week, in the order the teams are listed: what it pays in wages and
/// upkeep, its standing commercial income (`commercial_by_club`, worked out once for the week) and
/// what its sponsor pays, the league-position bonus judged on the club's own table.
pub(super) fn weekly_posts_by_club(
    game: &Game,
    post_date: Day,
    commercial_by_club: &HashMap<String, i64>,
) -> Vec<(String, Vec<PostRequest>)> {
    let player_wages_by_team = player_wages_by_club(game);
    let staff_wages_by_team = staff_wages_by_club(game);
    let position_by_team = league_positions(game);

    let mut weekly_by_club: Vec<(String, Vec<PostRequest>)> = Vec::new();
    for team in &game.teams {
        let mut reqs = Vec::new();
        let player_wages = player_wages_by_team.get(&team.id).copied().unwrap_or(0);
        let staff_wages = staff_wages_by_team.get(&team.id).copied().unwrap_or(0);
        let upkeep = calc_upkeep(team);
        if player_wages != 0 {
            reqs.push(PostRequest::new(
                &team.id,
                -player_wages,
                CashKind::PlayerWages,
                post_date,
            ));
        }
        if staff_wages != 0 {
            reqs.push(PostRequest::new(
                &team.id,
                -staff_wages,
                CashKind::StaffWages,
                post_date,
            ));
        }
        if upkeep != 0 {
            reqs.push(PostRequest::new(
                &team.id,
                -upkeep,
                CashKind::Upkeep,
                post_date,
            ));
        }
        let standing_income = commercial_by_club.get(&team.id).copied().unwrap_or(0);
        if standing_income > 0 {
            reqs.push(PostRequest::new(
                &team.id,
                standing_income,
                CashKind::CommercialIncome,
                post_date,
            ));
        }
        let current_position = position_by_team.get(&team.id).copied();
        let sponsorship_income = team
            .sponsorship
            .as_ref()
            .map(|sponsorship| {
                sponsorship.base_value
                    + evaluate_sponsorship_bonus(current_position, &team.form, sponsorship)
            })
            .unwrap_or(0);
        if sponsorship_income > 0 {
            reqs.push(PostRequest::new(
                &team.id,
                sponsorship_income,
                CashKind::Sponsorship,
                post_date,
            ));
        }
        weekly_by_club.push((team.id.clone(), reqs));
    }
    weekly_by_club
}
