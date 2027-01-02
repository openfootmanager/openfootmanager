use crate::club_books::ClubBooks;
use crate::contracts::RenewalFinancialProjection;
use crate::finances::{
    calc_cash_runway_weeks, calc_wages, player_weekly_wage_for_team, wage_bill_over_budget,
    wages_on_the_books, weekly_commitment_at_wage,
};
use crate::game::Game;
use domain::team::Team;

const WAGE_SOFT_CAP_PCT: i64 = 110;
const ERR_PLAYER_HAS_NO_TEAM: &str = "be.error.contracts.playerHasNoTeam";

fn backend_error_with_param(key: &str, param_name: &str, param_value: i64) -> String {
    let param_value = param_value.to_string();
    let mut message = String::with_capacity(key.len() + param_name.len() + param_value.len() + 2);
    message.push_str(key);
    message.push('?');
    message.push_str(param_name);
    message.push('=');
    message.push_str(&param_value);
    message
}

fn projected_wage_bills(
    game: &Game,
    team_id: &str,
    player: &domain::player::Player,
    offered_wage: u32,
) -> (i64, i64) {
    let current_bill = calc_wages(game, team_id);
    (
        current_bill,
        projected_bill_from(current_bill, team_id, player, offered_wage),
    )
}

/// The club's bill once `player` is paid `offered_wage` instead of what he costs it now.
fn projected_bill_from(
    current_bill: i64,
    team_id: &str,
    player: &domain::player::Player,
    offered_wage: u32,
) -> i64 {
    let current_contribution = player_weekly_wage_for_team(player, team_id);
    let offered_contribution = weekly_commitment_at_wage(player, team_id, i64::from(offered_wage));
    current_bill - current_contribution + offered_contribution
}

pub fn project_contract_offer_financial_impact(
    game: &Game,
    team: &Team,
    player: &domain::player::Player,
    offered_wage: u32,
) -> RenewalFinancialProjection {
    let (current_bill, projected_bill) = projected_wage_bills(game, &team.id, player, offered_wage);
    let wage_budget = team.wage_budget;
    let soft_cap = wage_soft_cap(wage_budget);

    let current_cash_runway_weeks = calc_cash_runway_weeks(team.finance, -current_bill);
    let projected_cash_runway_weeks = calc_cash_runway_weeks(team.finance, -projected_bill);

    RenewalFinancialProjection {
        current_annual_wage_bill: current_bill,
        projected_annual_wage_bill: projected_bill,
        annual_wage_budget: wage_budget,
        annual_soft_cap: soft_cap,
        current_weekly_wage_spend: current_bill,
        projected_weekly_wage_spend: projected_bill,
        current_cash_runway_weeks,
        projected_cash_runway_weeks,
        currently_over_budget: wage_bill_over_budget(current_bill, wage_budget),
        policy_allows: wage_policy_allows_projection(team, current_bill, projected_bill),
    }
}

/// The wage bill a club within its budget may reach with a signing: 110% of the budget.
fn wage_soft_cap(wage_budget: i64) -> i64 {
    (wage_budget * WAGE_SOFT_CAP_PCT) / 100
}

/// Whether the board lets a club hire staff at `projected_bill`.
///
/// Hires are judged against the 110% cap alone: unlike a renewal, a hire cannot keep a bill that
/// is already past it, so a club over the cap takes on no more staff until the bill is cut or the
/// wage envelope is raised.
pub fn hire_wage_policy_allows(team: &Team, projected_bill: i64) -> bool {
    projected_bill <= wage_soft_cap(team.wage_budget)
}

/// Whether the board lets a club pay what `projected_bill` comes to after a renewal, a signing or
/// a purchase: its bill may reach 110% of the budget and no further, and a club already past
/// that may keep or lower the bill it has but not raise it.
///
/// One total for the club and the same for every club, user or AI. A club over budget used to be
/// allowed, for each decision, 25,000 (or 3% of the budget) over the bill it had at that moment,
/// so each renewal passed however many came before it, and a club's bill climbed to twice its
/// budget (#1535). Two of the deals it judges go past it: the squad-floor exception in [`verdict_for_bills`], and a
/// recruit from the club's own youth intake on the youth minimum (`youth_intake::agreed_wage`).
pub fn wage_policy_allows_projection(team: &Team, current_bill: i64, projected_bill: i64) -> bool {
    projected_bill <= wage_soft_cap(team.wage_budget).max(current_bill)
}

pub fn renewal_wage_policy_allows(
    game: &Game,
    team: &Team,
    player: &domain::player::Player,
    offered_wage: u32,
) -> bool {
    let (current_bill, projected_bill) = projected_wage_bills(game, &team.id, player, offered_wage);
    wage_policy_allows_projection(team, current_bill, projected_bill)
}

/// What the board says to paying a player a wage, to keep him or to sign him.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WagePolicyVerdict {
    /// The wage bill stays within the board's policy.
    WithinPolicy,
    /// Over the policy, allowed because the club would be below the squad
    /// floor in his group without him.
    OverPolicyToKeepSquadFloor,
    /// Over the policy, refused.
    OverPolicy,
}

impl WagePolicyVerdict {
    pub fn permits(self) -> bool {
        self != Self::OverPolicy
    }

    /// The line a manager is shown when the board waived its policy, for a
    /// deal they struck themselves.
    pub(crate) fn waiver_feedback_detail_key(self) -> Option<&'static str> {
        (self == Self::OverPolicyToKeepSquadFloor)
            .then_some("playerProfile.renewalFeedbackAcceptedToKeepSquadFloorDetail")
    }
}

/// Whether the board lets `team` pay `player` `offered_wage`.
///
/// The one rule for every contract a club offers to keep or sign a player —
/// the manager's renewals and free-agent signings, the assistant's delegated
/// renewals, an AI club's renewals and the squad floor's top-up. The wage
/// policy holds, except when the club would be below the squad floor in the
/// player's group without him (counted as the floor counts): a club that cannot
/// put a side out has no wage bill worth protecting.
pub fn wage_policy_verdict(
    game: &Game,
    team: &Team,
    player: &domain::player::Player,
    offered_wage: u32,
) -> WagePolicyVerdict {
    let (current_bill, projected_bill) = projected_wage_bills(game, &team.id, player, offered_wage);
    verdict_for_bills(team, current_bill, projected_bill, || {
        crate::squad_floor::club_needs_him_for_the_floor(game, &team.id, player)
    })
}

/// What a sweep of [`wage_policy_verdict`]s for one club needs to know about it: its wage bill and
/// the seniors it keeps past 30 June. Each verdict scans every player in the world twice for them,
/// and a club past its cap is refused hundreds of players a week; a sweep works them out once and
/// asks for each verdict from them. The answers are those of [`wage_policy_verdict`].
///
/// Valid only while the club's bill and the contracts it counts do not change: a sweep that
/// renews, signs or releases someone drops it and builds another.
pub(crate) struct ClubWageFacts {
    current_bill: i64,
    staying: crate::squad_floor::StayingSeniors,
}

impl ClubWageFacts {
    pub(crate) fn of(game: &Game, team_id: &str, books: &ClubBooks) -> Self {
        Self {
            current_bill: wages_on_the_books(game, team_id, books),
            staying: crate::squad_floor::StayingSeniors::of(game, team_id, books.club(team_id)),
        }
    }

    pub(crate) fn verdict(
        &self,
        team: &Team,
        player: &domain::player::Player,
        offered_wage: u32,
    ) -> WagePolicyVerdict {
        let projected_bill = projected_bill_from(self.current_bill, &team.id, player, offered_wage);
        verdict_for_bills(team, self.current_bill, projected_bill, || {
            self.needs_him_for_the_floor(team, player)
        })
    }

    /// Whether `team` would be below the squad floor in `player`'s group without him.
    pub(crate) fn needs_him_for_the_floor(
        &self,
        team: &Team,
        player: &domain::player::Player,
    ) -> bool {
        self.staying.club_needs_him(&team.id, player)
    }

    /// Whether the club's bill is over its wage budget.
    pub(crate) fn over_budget(&self, team: &Team) -> bool {
        wage_bill_over_budget(self.current_bill, team.wage_budget)
    }

    /// The most `team` may pay `player` with its bill within the cap, however large the bill is
    /// today: no more than his `ask`, and None when not even the least anyone is paid fits.
    pub(crate) fn most_it_may_pay(
        &self,
        team: &Team,
        player: &domain::player::Player,
        ask: u32,
    ) -> Option<u32> {
        let cap = wage_soft_cap(team.wage_budget);
        let fits = |wage| projected_bill_from(self.current_bill, &team.id, player, wage) <= cap;
        let mut most = crate::contracts::MINIMUM_DEFAULT_WAGE as u32;
        if !fits(most) {
            return None;
        }
        // Searched for, because a club pays only its share of a player out on loan.
        let mut too_much = ask.max(most).saturating_add(1);
        while too_much - most > 1 {
            let between = most + (too_much - most) / 2;
            if fits(between) {
                most = between;
            } else {
                too_much = between;
            }
        }
        Some(most)
    }
}

/// The same verdict for a player *joining* `team` who is not on its wage bill yet,
/// though he may already be registered to it — a youngster taken into its academy.
/// His whole wage is new to the bill. [`wage_policy_verdict`] takes a registered
/// player's current wage off before adding the offer, which is right for a renewal
/// and would let a newcomer pay for himself.
pub(crate) fn joining_wage_policy_verdict(
    game: &Game,
    team: &Team,
    player: &domain::player::Player,
    offered_wage: u32,
) -> WagePolicyVerdict {
    let current_bill = calc_wages(game, &team.id);
    let projected_bill =
        current_bill + weekly_commitment_at_wage(player, &team.id, i64::from(offered_wage));
    verdict_for_bills(team, current_bill, projected_bill, || {
        crate::squad_floor::club_needs_him_for_the_floor(game, &team.id, player)
    })
}

/// The same verdict for a club *buying* the player, who will then be on its books at
/// the full `offered_wage`. A player already on loan at the buyer is counted at his
/// loan share today and at the whole wage after the purchase, which
/// [`wage_policy_verdict`] would not do (it keeps the loan split).
pub fn purchase_wage_policy_verdict(
    game: &Game,
    team: &Team,
    player: &domain::player::Player,
    offered_wage: u32,
) -> WagePolicyVerdict {
    BuyerWageFacts::of(game, &team.id).purchase_verdict(team, player, offered_wage)
}

/// What judging a buyer's purchases needs to know about the buyer: its wage bill and its
/// senior counts. A sweep that judges many players for one club (the AI market) works
/// these out once and asks for each verdict without scanning the world again; one
/// purchase goes through [`purchase_wage_policy_verdict`], which builds them itself.
pub(crate) struct BuyerWageFacts {
    current_bill: i64,
    seniors: [usize; 4],
}

impl BuyerWageFacts {
    pub(crate) fn of(game: &Game, team_id: &str) -> Self {
        Self::new(
            calc_wages(game, team_id),
            crate::squad_floor::senior_counts(game, team_id),
        )
    }

    /// For a caller that already holds the senior counts (the market sweep's depth map).
    pub(crate) fn new(current_bill: i64, seniors: [usize; 4]) -> Self {
        Self {
            current_bill,
            seniors,
        }
    }

    pub(crate) fn purchase_verdict(
        &self,
        team: &Team,
        player: &domain::player::Player,
        offered_wage: u32,
    ) -> WagePolicyVerdict {
        let current_contribution = player_weekly_wage_for_team(player, &team.id);
        let projected_bill = self.current_bill - current_contribution + i64::from(offered_wage);
        verdict_for_bills(team, self.current_bill, projected_bill, || {
            crate::squad_floor::club_needs_him_given(self.seniors, &team.id, player)
        })
    }
}

/// The rule itself, once: the policy on the two bills, then the squad-floor waiver
/// (asked only when the policy says no).
fn verdict_for_bills(
    team: &Team,
    current_bill: i64,
    projected_bill: i64,
    club_needs_him_for_the_floor: impl FnOnce() -> bool,
) -> WagePolicyVerdict {
    if wage_policy_allows_projection(team, current_bill, projected_bill) {
        WagePolicyVerdict::WithinPolicy
    } else if club_needs_him_for_the_floor() {
        WagePolicyVerdict::OverPolicyToKeepSquadFloor
    } else {
        WagePolicyVerdict::OverPolicy
    }
}

pub fn renewal_wage_policy_error_message(team: &Team) -> String {
    backend_error_with_param(
        "be.error.contracts.boardWagePolicy",
        "budget",
        team.wage_budget,
    )
}

pub fn hire_wage_policy_error_message(team: &Team) -> String {
    backend_error_with_param(
        "be.error.contracts.boardHireWagePolicy",
        "budget",
        team.wage_budget,
    )
}

pub fn loan_borrower_wage_policy_error_message(borrower: &Team) -> String {
    backend_error_with_param(
        "be.error.transfers.loanBorrowerCannotAffordWages",
        "budget",
        borrower.wage_budget,
    )
}

pub fn project_renewal_financial_impact(
    game: &Game,
    player_id: &str,
    offered_wage: u32,
) -> Result<RenewalFinancialProjection, String> {
    let player = game
        .players
        .iter()
        .find(|player| player.id == player_id)
        .ok_or_else(|| "be.error.playerNotFound".to_string())?;
    let team_id = player
        .contract_club_id()
        .ok_or_else(|| ERR_PLAYER_HAS_NO_TEAM.to_string())?;
    let team = game
        .teams
        .iter()
        .find(|team| team.id == team_id)
        .ok_or_else(|| "be.error.teamNotFound".to_string())?;

    Ok(project_contract_offer_financial_impact(
        game,
        team,
        player,
        offered_wage,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::team::Team;

    fn team_with_budget(wage_budget: i64) -> Team {
        let mut team = Team::new(
            "team-1".to_string(),
            "User FC".to_string(),
            "USR".to_string(),
            "England".to_string(),
            "London".to_string(),
            "User Ground".to_string(),
            25_000,
        );
        team.wage_budget = wage_budget;
        team
    }

    /// Given a projected bill on the board's 110% cap
    /// When a hire is judged
    /// Then the board allows it.
    #[test]
    fn hire_wage_policy_allows_a_bill_on_the_soft_cap() {
        let team = team_with_budget(10_000);
        assert!(hire_wage_policy_allows(&team, 11_000));
    }

    /// Given a projected bill one euro past the 110% cap
    /// When a hire is judged
    /// Then the board refuses it.
    #[test]
    fn hire_wage_policy_refuses_a_bill_past_the_soft_cap() {
        let team = team_with_budget(10_000);
        assert!(!hire_wage_policy_allows(&team, 11_001));
    }

    /// Given the club is already on the 110% cap
    /// When a renewal that would raise the bill is judged, and a hire
    /// Then both are refused: neither may raise a bill that is on the cap
    #[test]
    fn neither_a_renewal_nor_a_hire_may_raise_a_bill_past_the_cap() {
        let team = team_with_budget(10_000);
        assert!(!wage_policy_allows_projection(&team, 11_000, 12_000));
        assert!(!hire_wage_policy_allows(&team, 12_000));
    }

    /// Given a club over its budget but under the 110% cap, with a bill of 10,500 on a budget of
    ///       10,000
    /// When a renewal that would take the bill to 11,000, and one to 11,001, are judged
    /// Then the first is allowed and the second refused: the cap is one total for the club, whether it
    ///      is a little over its budget or under it
    #[test]
    fn a_club_a_little_over_budget_may_raise_its_bill_up_to_the_cap_and_no_further() {
        let team = team_with_budget(10_000);

        assert_eq!(
            [
                wage_policy_allows_projection(&team, 10_500, 11_000),
                wage_policy_allows_projection(&team, 10_500, 11_001),
            ],
            [true, false]
        );
    }

    /// Given a club past the 110% cap, with a bill of 12,000 on a budget of 10,000
    /// When a renewal that would raise the bill by one is judged
    /// Then it is refused: no allowance is given for each decision, however small the rise
    #[test]
    fn a_club_past_the_cap_cannot_raise_its_bill_by_any_renewal() {
        let team = team_with_budget(10_000);

        assert!(!wage_policy_allows_projection(&team, 12_000, 12_001));
    }

    /// Given a club past the 110% cap, with a bill of 12,000
    /// When a renewal that leaves the bill as it is, and one that lowers it, are judged
    /// Then both are allowed: keeping a player at his wage or for less costs the board nothing
    #[test]
    fn a_club_past_the_cap_may_renew_at_or_below_the_wage_it_pays() {
        let team = team_with_budget(10_000);

        assert_eq!(
            [
                wage_policy_allows_projection(&team, 12_000, 12_000),
                wage_policy_allows_projection(&team, 12_000, 9_000),
            ],
            [true, true]
        );
    }

    /// Given a hire the board wage policy refuses
    /// When the hire path builds the error
    /// Then the message uses the hire key and the club's weekly wage cap.
    #[test]
    fn hire_wage_policy_error_uses_the_hire_key() {
        let team = team_with_budget(10_000);
        assert_eq!(
            hire_wage_policy_error_message(&team),
            "be.error.contracts.boardHireWagePolicy?budget=10000"
        );
    }
}
