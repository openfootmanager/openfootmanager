//! Each club's weekly wage bill against its weekly wage budget (#1535).
//!
//! Measurement only: nothing here judges the numbers. A snapshot lists every club of a domestic
//! league with its bill, the staff part of it, its budget and its cash, so a change to how budgets
//! are set or refilled can be read as a before and after. The user's own club is marked: the
//! harness plays it with no decisions, so it is the nearest thing to a user-like club.

use std::collections::HashMap;

use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::finances::wage_bills_by_club;
use ofm_core::game::Game;

use crate::driver::SeasonObserver;
use domain::league::{CompetitionScope, CompetitionType};

/// One club on one day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClubWages {
    /// The club's division by `League::priority`: 1 is the top flight.
    pub division_priority: u32,
    pub is_user: bool,
    pub weekly_bill: i64,
    pub weekly_staff_bill: i64,
    pub weekly_budget: i64,
    pub cash: i64,
    pub reputation: u32,
}

impl ClubWages {
    /// The bill as a share of the budget; a budget of 0 or less reads as 1 so a ratio always exists.
    pub fn bill_to_budget(&self) -> f64 {
        self.weekly_bill as f64 / self.weekly_budget.max(1) as f64
    }
}

/// Every club that plays in a domestic league, as it stands in `game`.
pub fn wage_snapshot(game: &Game) -> Vec<ClubWages> {
    let bills = wage_bills_by_club(game);
    let mut staff_bills: HashMap<&str, i64> = HashMap::new();
    for member in &game.staff {
        if let Some(team_id) = member.team_id.as_deref() {
            *staff_bills.entry(team_id).or_default() += i64::from(member.wage);
        }
    }
    let divisions = game
        .competitions
        .iter()
        .filter(|c| c.kind == CompetitionType::League && c.scope == CompetitionScope::Domestic);
    let mut rows = Vec::new();
    for division in divisions {
        for team_id in &division.participant_ids {
            let Some(team) = game.teams.iter().find(|team| &team.id == team_id) else {
                continue;
            };
            rows.push(ClubWages {
                division_priority: division.priority,
                is_user: game.manager.team_id.as_deref() == Some(team.id.as_str()),
                weekly_bill: bills.get(&team.id).copied().unwrap_or(0),
                weekly_staff_bill: staff_bills.get(team.id.as_str()).copied().unwrap_or(0),
                weekly_budget: team.wage_budget,
                cash: team.finance,
                reputation: team.reputation,
            });
        }
    }
    rows
}

/// The snapshot after each season's rollover, in order, and the one before the first season.
#[derive(Default)]
pub struct WageLog {
    pub opening: Vec<ClubWages>,
    pub after_each_season: Vec<Vec<ClubWages>>,
    /// The snapshot just before each rollover: the end of the season's bills, with its renewals done.
    pub before_each_rollover: Vec<Vec<ClubWages>>,
}

impl SeasonObserver for WageLog {
    fn on_before_rollover(&mut self, game: &Game, _season: u32) {
        self.before_each_rollover.push(wage_snapshot(game));
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, _season: u32) {
        self.after_each_season.push(wage_snapshot(game));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given a club whose budget is 0
    /// When its bill is read against it
    /// Then the ratio is the bill itself, not a division by zero
    #[test]
    fn a_zero_budget_still_has_a_ratio() {
        let club = ClubWages {
            division_priority: 1,
            is_user: false,
            weekly_bill: 500,
            weekly_staff_bill: 0,
            weekly_budget: 0,
            cash: 0,
            reputation: 0,
        };

        assert_eq!(club.bill_to_budget(), 500.0);
    }
}
