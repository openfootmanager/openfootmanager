use crate::club_books::ClubBooks;
use crate::contracts::RenewalFinancialProjection;
use crate::finances::{
    calc_cash_runway_weeks, calc_wages, player_weekly_wage_for_team, wage_bill_over_budget,
    wages_on_the_books, weekly_commitment_at_wage,
};
use crate::game::Game;
use domain::team::Team;

/// The share of its wage budget a club's board lets its wage bill reach.
pub(crate) const WAGE_SOFT_CAP_PCT: u32 = 110;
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
    // What the screens show is the limit the user's club is held to, whichever club they ask about.
    let limit = WageLimit::a_tenth_over_the_budget(team);

    let current_cash_runway_weeks = calc_cash_runway_weeks(team.finance, -current_bill);
    let projected_cash_runway_weeks = calc_cash_runway_weeks(team.finance, -projected_bill);

    RenewalFinancialProjection {
        current_annual_wage_bill: current_bill,
        projected_annual_wage_bill: projected_bill,
        annual_wage_budget: wage_budget,
        annual_soft_cap: limit.most,
        current_weekly_wage_spend: current_bill,
        projected_weekly_wage_spend: projected_bill,
        current_cash_runway_weeks,
        projected_cash_runway_weeks,
        currently_over_budget: wage_bill_over_budget(current_bill, wage_budget),
        policy_allows: limit.allows(current_bill, projected_bill),
    }
}

/// The wage bill a club within its budget may reach with a signing: 110% of the budget.
fn wage_soft_cap(wage_budget: i64) -> i64 {
    (wage_budget * i64::from(WAGE_SOFT_CAP_PCT)) / 100
}

/// Whether the board lets a club hire staff at `projected_bill`.
///
/// Hires are judged against the 110% cap alone: unlike a renewal, a hire cannot keep a bill that
/// is already past it, so a club over the cap takes on no more staff until the bill is cut or the
/// wage envelope is raised.
pub fn hire_wage_policy_allows(team: &Team, projected_bill: i64) -> bool {
    projected_bill <= wage_soft_cap(team.wage_budget)
}

/// What the board of one club holds its wage bill to after a renewal, a signing, a purchase or a
/// loan: its bill may reach 110% of the budget and no further, and a club already past that may keep
/// or lower the bill it has but not raise it.
///
/// One total for the club, user or AI. A club over budget used to be allowed, for each decision,
/// 25,000 (or 3% of the budget) over the bill it had at that moment, so each renewal passed however
/// many came before it, and a club's bill climbed to twice its budget (#1535).
///
/// A computer club with less than nothing in the bank is held tighter, for as long as it is in debt:
/// its bill may reach the budget and no further, and while it is past that the bill it has excuses no
/// deal. Clubs that fell into debt went on spending all they earned, so nothing paid it back.
///
/// Four kinds of deal go past the limit: the squad-floor exception in [`verdict_for_bills`], a
/// recruit from the club's own youth intake on the youth minimum (`youth_intake::agreed_wage`), and at
/// a club in debt an open place filled for the least anyone is paid
/// ([`ClubWageFacts::may_fill_a_place`]) and a player nobody replaces, kept for no more than he has now
/// (`contracts::keeping`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WageLimit {
    most: i64,
    club_is_in_debt: bool,
}

impl WageLimit {
    pub(crate) fn of(game: &Game, team: &Team) -> Self {
        if !is_a_computer_club_in_debt(game, team) {
            return Self::a_tenth_over_the_budget(team);
        }
        Self {
            most: team.wage_budget,
            club_is_in_debt: true,
        }
    }

    fn a_tenth_over_the_budget(team: &Team) -> Self {
        Self {
            most: wage_soft_cap(team.wage_budget),
            club_is_in_debt: false,
        }
    }

    pub(crate) fn allows(self, current_bill: i64, projected_bill: i64) -> bool {
        projected_bill <= self.most || (!self.club_is_in_debt && projected_bill <= current_bill)
    }

    /// [`Self::allows`] for a deal that pays a player `wage`. A player kept on the least anyone is
    /// paid stays at a club in debt too: whoever took his place would cost it the same.
    fn allows_at_wage(self, current_bill: i64, projected_bill: i64, wage: u32) -> bool {
        self.allows(current_bill, projected_bill)
            || (projected_bill <= current_bill && is_the_least_anyone_is_paid(wage))
    }
}

/// Whether `team` has less than nothing in the bank and is not the user's.
pub(crate) fn is_a_computer_club_in_debt(game: &Game, team: &Team) -> bool {
    team.finance < 0 && game.manager.team_id.as_deref() != Some(team.id.as_str())
}

fn is_the_least_anyone_is_paid(wage: u32) -> bool {
    u64::from(wage) <= crate::contracts::MINIMUM_DEFAULT_WAGE
}

pub fn renewal_wage_policy_allows(
    game: &Game,
    team: &Team,
    player: &domain::player::Player,
    offered_wage: u32,
) -> bool {
    let (current_bill, projected_bill) = projected_wage_bills(game, &team.id, player, offered_wage);
    WageLimit::of(game, team).allows_at_wage(current_bill, projected_bill, offered_wage)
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
    let limit = WageLimit::of(game, team);
    verdict_for_bills(limit, current_bill, projected_bill, offered_wage, || {
        crate::squad_floor::club_needs_him_for_the_floor(game, &team.id, player)
    })
}

/// What a sweep of [`wage_policy_verdict`]s for one club needs to know about it: its wage limit, its
/// wage bill and the seniors it keeps past 30 June. Each verdict scans every player in the world twice for them,
/// and a club past its cap is refused hundreds of players a week; a sweep works them out once and
/// asks for each verdict from them. The answers are those of [`wage_policy_verdict`].
///
/// Valid only while the club's cash, its bill and the contracts it counts do not change: a sweep
/// that renews, signs or releases someone drops it and builds another.
pub(crate) struct ClubWageFacts {
    limit: WageLimit,
    current_bill: i64,
    staying: crate::squad_floor::StayingSeniors,
}

impl ClubWageFacts {
    pub(crate) fn of(game: &Game, team: &Team, books: &ClubBooks) -> Self {
        Self {
            limit: WageLimit::of(game, team),
            current_bill: wages_on_the_books(game, &team.id, books),
            staying: crate::squad_floor::StayingSeniors::of(game, &team.id, books.club(&team.id)),
        }
    }

    pub(crate) fn verdict(
        &self,
        team: &Team,
        player: &domain::player::Player,
        offered_wage: u32,
    ) -> WagePolicyVerdict {
        let projected_bill = projected_bill_from(self.current_bill, &team.id, player, offered_wage);
        verdict_for_bills(
            self.limit,
            self.current_bill,
            projected_bill,
            offered_wage,
            || self.needs_him_for_the_floor(team, player),
        )
    }

    /// Whether the club's wage limit lets `team` pay `player` `offered_wage`, with no exception for
    /// the squad floor.
    pub(crate) fn allows(
        &self,
        team: &Team,
        player: &domain::player::Player,
        offered_wage: u32,
    ) -> bool {
        let projected_bill = projected_bill_from(self.current_bill, &team.id, player, offered_wage);
        self.limit
            .allows_at_wage(self.current_bill, projected_bill, offered_wage)
    }

    /// Whether the board lets `team` fill an open place in its squad with `player` for
    /// `offered_wage`. A club in debt always may for the least anyone is paid: it lets players go whose
    /// places it must fill, and where its bill is past the limit nobody else would fit.
    pub(crate) fn may_fill_a_place(
        &self,
        team: &Team,
        player: &domain::player::Player,
        offered_wage: u32,
    ) -> bool {
        (self.club_is_in_debt() && is_the_least_anyone_is_paid(offered_wage))
            || self.verdict(team, player, offered_wage).permits()
    }

    /// Whether `team` pays a free agent the `ask` he comes with: a club out of debt while its bill is
    /// within its budget, one in debt only if the bill still is with him.
    pub(crate) fn pays_what_he_asks(
        &self,
        team: &Team,
        player: &domain::player::Player,
        ask: u32,
    ) -> bool {
        if self.club_is_in_debt() {
            self.allows(team, player, ask)
        } else {
            !wage_bill_over_budget(self.current_bill, team.wage_budget)
        }
    }

    pub(crate) fn club_is_in_debt(&self) -> bool {
        self.limit.club_is_in_debt
    }

    /// Whether `team` would be below the squad floor in `player`'s group without him.
    pub(crate) fn needs_him_for_the_floor(
        &self,
        team: &Team,
        player: &domain::player::Player,
    ) -> bool {
        self.staying.club_needs_him(&team.id, player)
    }

    /// The most `team` may pay `player` with its bill within its limit, however large the bill is
    /// today: no more than his `ask`, and None when not even the least anyone is paid fits.
    pub(crate) fn most_it_may_pay(
        &self,
        team: &Team,
        player: &domain::player::Player,
        ask: u32,
    ) -> Option<u32> {
        let fits = |wage| {
            projected_bill_from(self.current_bill, &team.id, player, wage) <= self.limit.most
        };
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
    let limit = WageLimit::of(game, team);
    verdict_for_bills(limit, current_bill, projected_bill, offered_wage, || {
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
    BuyerWageFacts::of(game, team).purchase_verdict(team, player, offered_wage)
}

/// What judging a buyer's purchases needs to know about the buyer: its wage limit, its wage bill and
/// its senior counts. A sweep that judges many players for one club (the AI market) works
/// these out once and asks for each verdict without scanning the world again; one
/// purchase goes through [`purchase_wage_policy_verdict`], which builds them itself.
pub(crate) struct BuyerWageFacts {
    limit: WageLimit,
    current_bill: i64,
    seniors: [usize; 4],
}

impl BuyerWageFacts {
    pub(crate) fn of(game: &Game, team: &Team) -> Self {
        Self::new(
            WageLimit::of(game, team),
            calc_wages(game, &team.id),
            crate::squad_floor::senior_counts(game, &team.id),
        )
    }

    /// For a caller that already holds the senior counts (the market sweep's depth map).
    pub(crate) fn new(limit: WageLimit, current_bill: i64, seniors: [usize; 4]) -> Self {
        Self {
            limit,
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
        verdict_for_bills(
            self.limit,
            self.current_bill,
            projected_bill,
            offered_wage,
            || crate::squad_floor::club_needs_him_given(self.seniors, &team.id, player),
        )
    }
}

/// The rule itself, once: what the club's [`WageLimit`] says, then the squad-floor waiver
/// (asked only when the limit says no).
fn verdict_for_bills(
    limit: WageLimit,
    current_bill: i64,
    projected_bill: i64,
    offered_wage: u32,
    club_needs_him_for_the_floor: impl FnOnce() -> bool,
) -> WagePolicyVerdict {
    if limit.allows_at_wage(current_bill, projected_bill, offered_wage) {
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
    use crate::squad_planning::test_fixtures::{found, free_agent, world};
    use domain::player::Position;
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

    /// Whether a club out of debt may take its bill from `current_bill` to `projected_bill`.
    fn board_allows(team: &Team, current_bill: i64, projected_bill: i64) -> bool {
        WageLimit::a_tenth_over_the_budget(team).allows(current_bill, projected_bill)
    }

    /// The user's club and the computer's, each with `cash`, a bill of 19,000 and a budget of 19,500:
    /// 110% of that is 21,450.
    fn two_clubs_with(cash: i64) -> Game {
        let mut game = world();
        for team in &mut game.teams {
            team.finance = cash;
            team.wage_budget = 19_500;
        }
        game
    }

    const USERS: usize = 0;
    const COMPUTERS: usize = 1;

    /// Given a computer club a euro short of nothing in the bank
    /// When deals that take its bill to its budget, and one over it, are judged
    /// Then the first is allowed and the second is not
    #[test]
    fn a_computer_club_in_debt_may_spend_its_budget_and_no_more() {
        let game = two_clubs_with(-1);
        let limit = WageLimit::of(&game, &game.teams[COMPUTERS]);

        assert_eq!(
            [limit.allows(19_000, 19_500), limit.allows(19_000, 19_501)],
            [true, false]
        );
    }

    /// Given the same club past its budget, with a bill of 21,000
    /// When deals that leave the bill as it is, lower it a little, and bring it to the budget, are
    ///      judged
    /// Then only the last is allowed: a wage no higher than today's does not pass by itself
    #[test]
    fn a_computer_club_in_debt_past_its_budget_may_not_keep_the_bill_it_has() {
        let game = two_clubs_with(-1);
        let limit = WageLimit::of(&game, &game.teams[COMPUTERS]);

        assert_eq!(
            [21_000, 19_501, 19_500].map(|bill| limit.allows(21_000, bill)),
            [false, false, true]
        );
    }

    /// Given the same club past its budget
    /// When a player on 500 would stay for it, one on 501 for 501, and one come for 500 who is not
    ///      there yet
    /// Then only the first is allowed: whoever took his place would cost the club as much
    #[test]
    fn a_computer_club_in_debt_keeps_a_player_who_stays_on_500() {
        let game = two_clubs_with(-1);
        let limit = WageLimit::of(&game, &game.teams[COMPUTERS]);

        assert_eq!(
            [
                limit.allows_at_wage(21_000, 21_000, 500),
                limit.allows_at_wage(21_000, 21_000, 501),
                limit.allows_at_wage(21_000, 21_500, 500)
            ],
            [true, false, false]
        );
    }

    /// Given a computer club with nothing in the bank, and no debt
    /// When its limit is asked for
    /// Then it is that of every club: 110% of its budget
    #[test]
    fn a_computer_club_with_nothing_in_the_bank_is_not_in_debt() {
        let game = two_clubs_with(0);
        let team = &game.teams[COMPUTERS];

        assert_eq!(
            WageLimit::of(&game, team),
            WageLimit::a_tenth_over_the_budget(team)
        );
    }

    /// Given the user's club in debt
    /// When its limit is asked for
    /// Then it is that of every club: 110% of its budget
    #[test]
    fn the_users_club_in_debt_keeps_its_limit() {
        let game = two_clubs_with(-1);
        let team = &game.teams[USERS];

        assert_eq!(
            WageLimit::of(&game, team),
            WageLimit::a_tenth_over_the_budget(team)
        );
    }

    /// What the board says to `club` taking its bill from 19,000 to 20,500, 105% of its budget, in each
    /// way it can: a rise for one of its own, asked afresh and in a sweep, a free agent, a newcomer and
    /// a purchase.
    fn verdicts_at_105_percent(game: &mut Game, club: usize) -> [WagePolicyVerdict; 5] {
        game.players
            .push(free_agent("free", Position::Midfielder, 60));
        let team = &game.teams[club];
        let own = found(game, &format!("{}_Midfielder0", team.id));
        let other = &game.teams[1 - club].id;
        let bought = found(game, &format!("{other}_Midfielder0"));
        let free = found(game, "free");
        let books = ClubBooks::of(game);
        [
            wage_policy_verdict(game, team, own, 2_500),
            ClubWageFacts::of(game, team, &books).verdict(team, own, 2_500),
            wage_policy_verdict(game, team, free, 1_500),
            joining_wage_policy_verdict(game, team, free, 1_500),
            purchase_wage_policy_verdict(game, team, bought, 1_500),
        ]
    }

    /// Given a computer club in debt with seniors to spare
    /// When any deal that takes its bill to 105% of its budget is judged
    /// Then the board refuses it
    #[test]
    fn every_deal_of_a_computer_club_in_debt_is_held_to_its_budget() {
        assert_eq!(
            verdicts_at_105_percent(&mut two_clubs_with(-1), COMPUTERS),
            [WagePolicyVerdict::OverPolicy; 5]
        );
    }

    /// Given the same club out of debt
    /// When the same deals are judged
    /// Then the board allows them
    #[test]
    fn every_deal_of_a_computer_club_out_of_debt_may_pass_its_budget() {
        assert_eq!(
            verdicts_at_105_percent(&mut two_clubs_with(0), COMPUTERS),
            [WagePolicyVerdict::WithinPolicy; 5]
        );
    }

    /// Given the user's club in debt
    /// When the same deals are judged
    /// Then the board allows them
    #[test]
    fn every_deal_of_the_users_club_in_debt_may_pass_its_budget() {
        assert_eq!(
            verdicts_at_105_percent(&mut two_clubs_with(-1), USERS),
            [WagePolicyVerdict::WithinPolicy; 5]
        );
    }

    /// Given a computer club in debt and a player of its own
    /// When a screen asks what paying him 2,500 would do to its bill
    /// Then it shows the limit of 110% and that the board allows it, as it did before the club was in
    ///      debt
    #[test]
    fn what_a_screen_shows_of_a_club_does_not_change_when_it_is_in_debt() {
        let game = two_clubs_with(-1);

        let shown =
            project_renewal_financial_impact(&game, "ai_Midfielder0", 2_500).expect("he is found");

        assert_eq!((shown.annual_soft_cap, shown.policy_allows), (21_450, true));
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
        assert!(!board_allows(&team, 11_000, 12_000));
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
                board_allows(&team, 10_500, 11_000),
                board_allows(&team, 10_500, 11_001),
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

        assert!(!board_allows(&team, 12_000, 12_001));
    }

    /// Given a club past the 110% cap, with a bill of 12,000
    /// When a renewal that leaves the bill as it is, and one that lowers it, are judged
    /// Then both are allowed: keeping a player at his wage or for less costs the board nothing
    #[test]
    fn a_club_past_the_cap_may_renew_at_or_below_the_wage_it_pays() {
        let team = team_with_budget(10_000);

        assert_eq!(
            [
                board_allows(&team, 12_000, 12_000),
                board_allows(&team, 12_000, 9_000),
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
