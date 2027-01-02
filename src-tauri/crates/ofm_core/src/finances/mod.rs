mod board_pressure;
pub mod cash_flow;
pub mod commercial;
mod envelopes;
pub mod gate;
pub mod journal;
mod league_position;
mod weekly;

pub use domain::finance::{CashJournal, CashKind};
pub use envelopes::{
    ENVELOPE_WAGE_STEP_WEEKLY, EnvelopeReallocation, EnvelopeReallocationPreview,
    envelope_reallocation_preview, projected_envelope_reallocation, reallocate_board_envelopes,
};
pub use journal::{
    PostRequest, backfill_opening_balances, credit_opening_cash, journal_matches_cash, post,
    post_all, validate_posts,
};

/// Weeks of committed wages a club must be able to cover after the weekly unit lock.
pub const MIN_OPENING_RUNWAY_WEEKS: i64 = 16;

pub(crate) use self::board_pressure::open_new_season_envelopes;
use self::league_position::{league_position, league_positions};
pub(crate) use self::weekly::staff_wages_by_club;
use crate::club_books::ClubBooks;
use crate::game::Game;
use domain::date::Day;
use domain::message::*;
use domain::team::{
    FinancialTransaction, FinancialTransactionKind, Sponsorship, SponsorshipBonusCriterion, Team,
};
use serde::Serialize;
use std::collections::HashMap;

const BOARD_SUPPORT_MIN_AMOUNT: i64 = 150_000;
const BOARD_SUPPORT_MAX_AMOUNT: i64 = 1_000_000;
const BOARD_SUPPORT_TARGET_RUNWAY_WEEKS: i64 = 8;
const BOARD_SUPPORT_SATISFACTION_PENALTY: u8 = 12;
const MARKETING_CAMPAIGN_COOLDOWN_DAYS: i64 = 28;
const MARKETING_CAMPAIGN_MIN_GROSS_REVENUE: i64 = 60_000;
const MARKETING_CAMPAIGN_MAX_GROSS_REVENUE: i64 = 250_000;
const MARKETING_CAMPAIGN_MIN_COST: i64 = 15_000;
const SPONSOR_PITCH_DURATION_WEEKS: u32 = 12;
const SPONSOR_PITCH_MIN_WEEKLY_AMOUNT: i64 = 40_000;
const SPONSOR_PITCH_MAX_WEEKLY_AMOUNT: i64 = 180_000;
const SPONSOR_PITCH_REPUTATION_MULTIPLIER: i64 = 120;

fn marketing_campaign_activation_description() -> String {
    ["Marketing", "campaign", "activation", "spend"].join(" ")
}

fn marketing_campaign_revenue_description() -> String {
    ["Marketing", "campaign", "merchandise", "revenue"].join(" ")
}

fn board_support_description(season: u32) -> String {
    format!(
        "{} {}",
        ["Board", "support", "package", "for", "season"].join(" "),
        season
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FinanceHealthLevel {
    Stable,
    Watch,
    Warning,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TeamFinanceSnapshot {
    #[serde(default)]
    pub committed_transfer_fees: i64,
    #[serde(default)]
    pub available_transfer_budget: i64,
    pub annual_wage_bill: i64,
    pub weekly_wage_spend: i64,
    pub weekly_player_wages: Option<i64>,
    pub weekly_wage_budget: i64,
    pub weekly_recurring_income: i64,
    pub weekly_sponsor_income: i64,
    pub projected_weekly_net: i64,
    pub cash_runway_weeks: Option<i64>,
    pub wage_budget_usage_percent: u32,
    pub currently_in_debt: bool,
    pub currently_over_budget: bool,
    pub wage_budget_status: FinanceHealthLevel,
    pub runway_status: FinanceHealthLevel,
    pub overall_status: FinanceHealthLevel,
    pub marketing_campaign_cooldown_days_remaining: u32,
    /// The club's latest weeks of money in and out, from the cash journal (`cash_flow`).
    pub cash_flow: Vec<cash_flow::WeeklyCashFlow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct BoardSupportResult {
    pub support_amount: i64,
    pub transfer_budget_reduction: i64,
    pub satisfaction_penalty: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SponsorPitchPreview {
    pub sponsor_name: String,
    pub weekly_amount: i64,
    pub duration_weeks: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MarketingCampaignPreview {
    pub gross_revenue: i64,
    pub campaign_cost: i64,
    pub net_income: i64,
    pub cooldown_days: u32,
}

/// What upgrading one facility would cost and whether the club may do it now.
///
/// The UI renders this and decides nothing: the same verdict gates `upgrade_facility`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FacilityUpgradePreview {
    /// The id `upgrade_facility` takes: `Training`, `Medical` or `Scouting`.
    pub facility: String,
    pub next_cost: i64,
    pub can_afford: bool,
    /// A `be.error.finance.*` key when the club's finances forbid any upgrade.
    pub block_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
pub struct FinanceActionPreviews {
    pub board_support: Option<BoardSupportResult>,
    pub sponsor_pitch: Option<SponsorPitchPreview>,
    /// The `be.error.finance.*` key a pitch would be refused with now; none when it may go ahead.
    pub sponsor_pitch_refusal: Option<String>,
    pub marketing_campaign: Option<MarketingCampaignPreview>,
    pub facility_upgrades: Vec<FacilityUpgradePreview>,
    pub raise_wage: EnvelopeReallocationPreview,
    pub raise_transfer: EnvelopeReallocationPreview,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SponsorPitchResult {
    pub message_id: String,
    pub sponsor_name: String,
    pub weekly_amount: i64,
    pub duration_weeks: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MarketingCampaignResult {
    pub message_id: String,
    pub gross_revenue: i64,
    pub campaign_cost: i64,
    pub net_income: i64,
    pub cooldown_days: u32,
}

/// A wage bill more than this share of the budget, past what the board's own policy allows, puts a
/// club's wages at Critical.
const WAGE_CRITICAL_PERCENT: u32 = crate::contract_wage_policy::WAGE_SOFT_CAP_PCT;

/// A wage bill of at least this share of the budget puts a club's wages at Warning.
///
/// 101, not 100: a bill up to 1% over budget stays at Watch, with no satisfaction penalty and no
/// board message. That is where the rounded-down percentage put the line, and the maintainer
/// ruled (on #978) that fixing how the bill is compared must not change the balance. The club
/// is still over budget for every other purpose: the snapshot's flag, the finance director's
/// warning and the board's wage policy all read `wage_bill_over_budget`.
const WAGE_WARNING_PERCENT: u32 = 101;

/// How a club's wage bill compares with `percent` of its wage budget, exactly.
///
/// Every wage threshold reads this rather than `wage_budget_usage_percent`. That percentage is a
/// whole number rounded down, so a bill up to 1% past a line read as on it: a club 0.5% over
/// budget was Watch, 110.5% was Warning rather than Critical, and met "wages within budget".
fn wage_bill_against_percent(wage_bill: i64, wage_budget: i64, percent: u32) -> std::cmp::Ordering {
    (i128::from(wage_bill) * 100).cmp(&(i128::from(wage_budget) * i128::from(percent)))
}

/// Whether a club's wage bill is over its wage budget: the one definition behind the finance
/// snapshot's flag, its wage status, the finance director's warning and the board's wage policy.
pub(crate) fn wage_bill_over_budget(wage_bill: i64, wage_budget: i64) -> bool {
    wage_bill_against_percent(wage_bill, wage_budget, 100) == std::cmp::Ordering::Greater
}

/// Whether the wages `team_id` is committed to today are within `percent` of its wage budget,
/// compared exactly; `None` for a club the game does not have. The board's wage demand reads it: it
/// needs the wages alone, not the income and cash the whole [`team_finance_snapshot`] works out.
pub(crate) fn wages_within_budget(game: &Game, team_id: &str, percent: u32) -> Option<bool> {
    let team = game.teams.iter().find(|team| team.id == team_id)?;
    let against = wage_bill_against_percent(calc_wages(game, team_id), team.wage_budget, percent);
    Some(against != std::cmp::Ordering::Greater)
}

fn wage_budget_status(wage_bill: i64, wage_budget: i64, usage_percent: u32) -> FinanceHealthLevel {
    // A budget of 0 is read as 1, as the usage percentage reads it: otherwise no wages against
    // no budget sit exactly on the Warning line.
    let wage_budget = wage_budget.max(1);
    if wage_bill_against_percent(wage_bill, wage_budget, WAGE_CRITICAL_PERCENT)
        == std::cmp::Ordering::Greater
    {
        return FinanceHealthLevel::Critical;
    }

    if wage_bill_against_percent(wage_bill, wage_budget, WAGE_WARNING_PERCENT)
        != std::cmp::Ordering::Less
    {
        return FinanceHealthLevel::Warning;
    }

    // Exact as it stands: a whole number rounded down reaches 85 exactly when the bill does.
    if usage_percent >= 85 {
        return FinanceHealthLevel::Watch;
    }

    FinanceHealthLevel::Stable
}

/// A club whose cash lasts this many weeks or fewer is watched.
const RUNWAY_WATCH_WEEKS: i64 = 12;

fn runway_status(balance: i64, runway_weeks: Option<i64>) -> FinanceHealthLevel {
    if balance < 0 {
        return FinanceHealthLevel::Critical;
    }

    let Some(runway_weeks) = runway_weeks else {
        return FinanceHealthLevel::Stable;
    };

    if runway_weeks <= 4 {
        return FinanceHealthLevel::Critical;
    }

    if runway_weeks <= 8 {
        return FinanceHealthLevel::Warning;
    }

    if runway_weeks <= RUNWAY_WATCH_WEEKS {
        return FinanceHealthLevel::Watch;
    }

    FinanceHealthLevel::Stable
}

fn most_severe_level(left: FinanceHealthLevel, right: FinanceHealthLevel) -> FinanceHealthLevel {
    fn severity(level: FinanceHealthLevel) -> u8 {
        match level {
            FinanceHealthLevel::Stable => 0,
            FinanceHealthLevel::Watch => 1,
            FinanceHealthLevel::Warning => 2,
            FinanceHealthLevel::Critical => 3,
        }
    }

    if severity(left) >= severity(right) {
        left
    } else {
        right
    }
}

pub(crate) fn action(
    id: &str,
    label: &str,
    label_key: &str,
    action_type: ActionType,
) -> MessageAction {
    MessageAction {
        id: id.to_string(),
        label: label.to_string(),
        action_type,
        resolved: false,
        label_key: Some(label_key.to_string()),
    }
}

/// Committed weekly wages for `team_id`, including the parent/loanee split.
pub fn calc_wages(game: &Game, team_id: &str) -> i64 {
    weekly_wages(game, team_id).total
}

/// [`calc_wages`] from the club's books, which hold everyone who can cost it anything.
pub(crate) fn wages_on_the_books(game: &Game, team_id: &str, books: &ClubBooks) -> i64 {
    let players: i64 = books
        .club(team_id)
        .iter()
        .map(|&position| player_weekly_wage_for_team(&game.players[position], team_id))
        .sum();
    players + books.staff_wages(team_id)
}

struct WeeklyWages {
    players: i64,
    total: i64,
}

fn weekly_wages(game: &Game, team_id: &str) -> WeeklyWages {
    let players: i64 = game
        .players
        .iter()
        .map(|player| player_weekly_wage_for_team(player, team_id))
        .sum();
    let staff: i64 = game
        .staff
        .iter()
        .filter(|staff_member| staff_member.team_id.as_deref() == Some(team_id))
        .map(|staff_member| i64::from(staff_member.wage))
        .sum();
    WeeklyWages {
        players,
        total: players + staff,
    }
}

/// [`calc_wages`] for every club at once, in one pass over the players and staff. A club paying
/// nothing is absent. Anything that asks of many clubs in a row reads this; the per-club answer
/// scans every player.
pub fn wage_bills_by_club(game: &Game) -> HashMap<String, i64> {
    let mut bills: HashMap<String, i64> = HashMap::new();
    for player in &game.players {
        let wage = i64::from(player.wage());
        // Only these can be paying him: the borrower and the parent on a loan, else his club.
        let paying: [Option<&str>; 2] = match &player.active_loan {
            Some(loan) => [
                Some(loan.loan_team_id.as_str()),
                (loan.parent_team_id != loan.loan_team_id).then_some(loan.parent_team_id.as_str()),
            ],
            None => [player.team_id.as_deref(), None],
        };
        for team_id in paying.into_iter().flatten() {
            let share = weekly_share(player, team_id, wage, false);
            if share != 0 {
                *bills.entry(team_id.to_string()).or_default() += share;
            }
        }
    }
    for staff_member in &game.staff {
        if let Some(team_id) = staff_member.team_id.as_deref()
            && staff_member.wage != 0
        {
            *bills.entry(team_id.to_string()).or_default() += i64::from(staff_member.wage);
        }
    }
    bills
}

/// This club's share of `player.wage` this week (loan split, otherwise the
/// employing club).
pub fn player_weekly_wage_for_team(player: &domain::player::Player, team_id: &str) -> i64 {
    weekly_share(player, team_id, i64::from(player.wage()), false)
}

/// This club's weekly commitment if `player` were paid `wage` (loan split on
/// an existing loan; otherwise the full wage — signing and own-player renewal).
pub fn weekly_commitment_at_wage(player: &domain::player::Player, team_id: &str, wage: i64) -> i64 {
    weekly_share(player, team_id, wage, true)
}

fn weekly_share(
    player: &domain::player::Player,
    team_id: &str,
    wage: i64,
    offered_to_this_club: bool,
) -> i64 {
    if let Some(loan) = &player.active_loan {
        let loan_share = (wage * i64::from(loan.wage_contribution_pct)) / 100;
        if loan.loan_team_id == team_id {
            return loan_share;
        }
        if loan.parent_team_id == team_id {
            return wage.saturating_sub(loan_share);
        }
        return 0;
    }

    if offered_to_this_club || player.team_id.as_deref() == Some(team_id) {
        wage
    } else {
        0
    }
}

/// Raise cash to 16 weeks of committed weekly wages. Credits the gap as
/// `OpeningBalance` so the journal still matches `Team.finance`.
///
/// Call from `save_manager::load_game` after opening-balance backfill, gated
/// on `save_format_version < 6`. Returns whether any club was credited.
pub fn apply_weekly_unit_runway_floor(game: &mut Game) -> bool {
    let date = game.clock.today();
    let team_ids: Vec<String> = game.teams.iter().map(|team| team.id.clone()).collect();
    let mut changed = false;

    for team_id in team_ids {
        let weekly = calc_wages(game, &team_id);
        let required = weekly.saturating_mul(MIN_OPENING_RUNWAY_WEEKS);
        let Some(finance) = game
            .teams
            .iter()
            .find(|team| team.id == team_id)
            .map(|team| team.finance)
        else {
            continue;
        };
        let target = finance.max(required);
        let delta = target.saturating_sub(finance);
        if delta <= 0 {
            continue;
        }
        if let Err(err) = credit_opening_cash(game, &team_id, delta, date) {
            log::error!("weekly unit runway floor failed for {team_id}: {err}");
            continue;
        }
        changed = true;
    }

    changed
}

pub fn calc_cash_runway_weeks(balance: i64, projected_weekly_net: i64) -> Option<i64> {
    if projected_weekly_net >= 0 {
        return None;
    }

    Some(std::cmp::max(0, balance / projected_weekly_net.abs()))
}

pub fn calc_upkeep(_team: &Team) -> i64 {
    0
}

/// The parts of a club's finance snapshot its health is read from, without the cash-flow history
/// and transfer commitments, which cost a journal scan per club.
struct FinanceHealth {
    weekly_wage_spend: i64,
    weekly_sponsor_income: i64,
    weekly_recurring_income: i64,
    projected_weekly_net: i64,
    cash_runway_weeks: Option<i64>,
    wage_budget_usage_percent: u32,
    currently_over_budget: bool,
    wage_budget_status: FinanceHealthLevel,
    runway_status: FinanceHealthLevel,
}

impl FinanceHealth {
    fn overall(&self) -> FinanceHealthLevel {
        most_severe_level(self.wage_budget_status, self.runway_status)
    }

    /// The level the board holds against the manager: his club's cash, and a wage bill past what
    /// its policy allows that the club cannot carry. A bill within the policy is one the board let
    /// him commit to (`contract_wage_policy`), and one the club's income or savings cover costs it
    /// nothing, so neither counts. The finance screen and the letters still name both.
    fn held_against_the_manager(&self) -> FinanceHealthLevel {
        let past_the_policy = matches!(self.wage_budget_status, FinanceHealthLevel::Critical);
        if past_the_policy && !self.carries_its_wages() {
            most_severe_level(self.wage_budget_status, self.runway_status)
        } else {
            self.runway_status
        }
    }

    /// Whether the club earns at least what it spends each week, or has the cash to go on for
    /// more full weeks than [`RUNWAY_WATCH_WEEKS`].
    fn carries_its_wages(&self) -> bool {
        self.projected_weekly_net >= 0
            || self
                .cash_runway_weeks
                .is_some_and(|weeks| weeks > RUNWAY_WATCH_WEEKS)
    }
}

/// `team`'s finance health, from its weekly wage bill, the gates it is due next week, its standing
/// commercial income and its place in its league table: the snapshot reads them for one club, the
/// weekly charge reads them batched for every club.
fn finance_health(
    team: &Team,
    weekly_wage_spend: i64,
    weekly_matchday_income: i64,
    weekly_commercial_income: i64,
    current_position: Option<u32>,
) -> FinanceHealth {
    let annual_wage_bill = weekly_wage_spend;
    let weekly_sponsor_income = team
        .sponsorship
        .as_ref()
        .map(|sponsorship| {
            sponsorship.base_value
                + evaluate_sponsorship_bonus(current_position, &team.form, sponsorship)
        })
        .unwrap_or(0);
    let weekly_recurring_income =
        weekly_sponsor_income + weekly_matchday_income + weekly_commercial_income;
    let projected_weekly_net = weekly_recurring_income - weekly_wage_spend;
    let cash_runway_weeks = calc_cash_runway_weeks(team.finance, projected_weekly_net);
    let wage_budget_usage_percent = ((annual_wage_bill * 100) / std::cmp::max(1, team.wage_budget))
        .clamp(0, u32::MAX as i64) as u32;
    let currently_over_budget = wage_bill_over_budget(annual_wage_bill, team.wage_budget);
    let wage_budget_status = wage_budget_status(
        annual_wage_bill,
        team.wage_budget,
        wage_budget_usage_percent,
    );
    let runway_status = runway_status(team.finance, cash_runway_weeks);

    FinanceHealth {
        weekly_wage_spend,
        weekly_sponsor_income,
        weekly_recurring_income,
        projected_weekly_net,
        cash_runway_weeks,
        wage_budget_usage_percent,
        currently_over_budget,
        wage_budget_status,
        runway_status,
    }
}

/// [`finance_health`] of one club, each input read for it alone. The weekly charge has them for
/// every club already.
fn finance_health_of(game: &Game, team: &Team, weekly_wage_spend: i64) -> FinanceHealth {
    finance_health(
        team,
        weekly_wage_spend,
        gate::expected_gate_next_week(game, &team.id, team.stadium_capacity),
        commercial::weekly_commercial_income(game, &team.id),
        league_position(game, &team.id),
    )
}

fn team_and_health<'a>(game: &'a Game, team_id: &str) -> Result<(&'a Team, FinanceHealth), String> {
    let team = game
        .teams
        .iter()
        .find(|team| team.id == team_id)
        .ok_or("be.error.managedTeamNotFound".to_string())?;
    let health = finance_health_of(game, team, calc_wages(game, team_id));
    Ok((team, health))
}

pub fn team_finance_snapshot(game: &Game, team_id: &str) -> Option<TeamFinanceSnapshot> {
    let team = game.teams.iter().find(|team| team.id == team_id)?;
    let wages = weekly_wages(game, team_id);
    let FinanceHealth {
        weekly_wage_spend,
        weekly_sponsor_income,
        weekly_recurring_income,
        projected_weekly_net,
        cash_runway_weeks,
        wage_budget_usage_percent,
        currently_over_budget,
        wage_budget_status,
        runway_status,
    } = finance_health_of(game, team, wages.total);
    let annual_wage_bill = weekly_wage_spend;

    Some(TeamFinanceSnapshot {
        committed_transfer_fees: crate::transfers::committed_transfer_fees(game, team_id),
        available_transfer_budget: crate::transfers::available_transfer_budget(game, team),
        annual_wage_bill,
        weekly_wage_spend,
        weekly_player_wages: (game.manager.team_id.as_deref() == Some(team_id))
            .then_some(wages.players),
        weekly_wage_budget: team.wage_budget,
        weekly_recurring_income,
        weekly_sponsor_income,
        projected_weekly_net,
        cash_runway_weeks,
        wage_budget_usage_percent,
        currently_in_debt: team.finance < 0,
        currently_over_budget,
        wage_budget_status,
        runway_status,
        overall_status: most_severe_level(wage_budget_status, runway_status),
        marketing_campaign_cooldown_days_remaining: marketing_campaign_cooldown_days_remaining(
            team,
            game.clock.today(),
        ),
        cash_flow: cash_flow::weekly_cash_flow(game, team_id),
    })
}

fn finance_board_pressure_message(
    today: &str,
    severity: FinanceHealthLevel,
    penalty: u8,
) -> InboxMessage {
    let (body_key, priority) = match severity {
        FinanceHealthLevel::Critical => (
            "be.msg.financeBoardPressure.bodyCritical",
            MessagePriority::Urgent,
        ),
        FinanceHealthLevel::Warning => (
            "be.msg.financeBoardPressure.bodyWarning",
            MessagePriority::High,
        ),
        FinanceHealthLevel::Stable | FinanceHealthLevel::Watch => unreachable!(),
    };

    InboxMessage::new(
        format!("finance_board_pressure_{}", today),
        String::new(),
        String::new(),
        String::new(),
        today.to_string(),
    )
    .with_category(MessageCategory::BoardDirective)
    .with_priority(priority)
    .with_sender_role("")
    .with_i18n("be.msg.financeBoardPressure.subject", body_key, {
        let mut p = std::collections::HashMap::new();
        p.insert("penalty".to_string(), penalty.to_string());
        p
    })
    .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman")
    .with_action(action(
        "view_finances",
        "",
        "be.msg.action.viewFinances",
        ActionType::NavigateTo {
            route: "/dashboard?tab=Finances".to_string(),
        },
    ))
}

fn marketing_campaign_message(
    today: &str,
    gross_revenue: i64,
    campaign_cost: i64,
    net_income: i64,
    cooldown_days: u32,
) -> InboxMessage {
    InboxMessage::new(
        format!("marketing_campaign_{}", today),
        String::new(),
        String::new(),
        String::new(),
        today.to_string(),
    )
    .with_category(MessageCategory::Finance)
    .with_priority(MessagePriority::Normal)
    .with_sender_role("")
    .with_i18n(
        "be.msg.marketingCampaign.subject",
        "be.msg.marketingCampaign.body",
        {
            let mut p = std::collections::HashMap::new();
            p.insert("grossRevenue".to_string(), gross_revenue.to_string());
            p.insert("campaignCost".to_string(), campaign_cost.to_string());
            p.insert("netIncome".to_string(), net_income.to_string());
            p.insert("days".to_string(), cooldown_days.to_string());
            p
        },
    )
    .with_sender_i18n("be.sender.commercialDirector", "be.role.commercialDirector")
    .with_action(action(
        "ack",
        "",
        "be.msg.event.ack",
        ActionType::Acknowledge,
    ))
}

/// Tells the manager, once a season per distinct set, which recovery levers are open to the club
/// right now and takes them to the Finances tab.
///
/// The levers come from the verdicts `finance_action_previews` gives the tab, so the message names
/// exactly what the tab would allow and never a lever it would refuse (board support already used
/// this season, a sponsor already signed or a pitch pending, a campaign cooling down). Each open
/// lever is an action; the body only introduces them. Nothing open, no message.
fn finance_levers_message(
    game: &Game,
    team: &Team,
    health: &FinanceHealth,
    today: &str,
) -> Option<InboxMessage> {
    let team_id = team.id.as_str();
    let open: Vec<(&str, &str)> = [
        (
            board_support_for(game, team, health).is_ok(),
            (
                "lever_board_support",
                "be.msg.financeLevers.action.boardSupport",
            ),
        ),
        (
            sponsor_pitch_for(game, team, health).is_ok(),
            (
                "lever_sponsor_pitch",
                "be.msg.financeLevers.action.sponsorPitch",
            ),
        ),
        (
            marketing_campaign_for(team, health, game.clock.today()).is_ok(),
            (
                "lever_marketing_campaign",
                "be.msg.financeLevers.action.marketingCampaign",
            ),
        ),
    ]
    .into_iter()
    .filter_map(|(is_open, lever)| is_open.then_some(lever))
    .collect();

    // Only a lever not yet announced this season is news. A lever closing never triggers a
    // message and the same lever reopening does not either, so a club gets at most one message per
    // lever per season (three at most), and each still names everything open now.
    let season = board_support_season(game);
    let announced = announced_levers(game, season, team_id);
    if open
        .iter()
        .all(|(id, _)| announced.contains(id.trim_start_matches("lever_")))
    {
        return None;
    }

    let open_set = open
        .iter()
        .map(|(id, _)| id.trim_start_matches("lever_"))
        .collect::<Vec<_>>()
        .join("+");
    let mut message = InboxMessage::new(
        format!("finance_levers_{season}_{team_id}_{open_set}"),
        String::new(),
        String::new(),
        String::new(),
        today.to_string(),
    )
    .with_category(MessageCategory::Finance)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_i18n(
        "be.msg.financeLevers.subject",
        "be.msg.financeLevers.body",
        std::collections::HashMap::new(),
    )
    .with_sender_i18n("be.sender.financialDirector", "be.role.financialDirector");
    for (id, label_key) in open {
        message = message.with_action(action(
            id,
            "",
            label_key,
            ActionType::NavigateTo {
                route: "/dashboard?tab=Finances".to_string(),
            },
        ));
    }
    Some(message)
}

/// The levers already announced to `team_id` in `season`, read back from the sent-ledger: each
/// lever message's key (`finance_levers_{season}_{team_id}_{lever}+{lever}...`) names the levers it
/// announced. Keyed by club so a manager who moves clubs mid-season still hears about the new one.
fn announced_levers(game: &Game, season: u32, team_id: &str) -> std::collections::HashSet<String> {
    let prefix = format!("finance_levers_{season}_{team_id}_");
    game.emitted_events
        .iter()
        .filter_map(|key| key.strip_prefix(&prefix))
        .flat_map(|levers| levers.split('+'))
        .map(str::to_string)
        .collect()
}

fn board_support_season(game: &Game) -> u32 {
    crate::end_of_season::user_division(game)
        .map(|league| league.season)
        .unwrap_or_else(|| game.clock.today().year().max(0) as u32)
}

fn sponsor_pitch_available(team: &Team, health: &FinanceHealth) -> bool {
    health.currently_over_budget
        || team.finance < 0
        || matches!(
            health.wage_budget_status,
            FinanceHealthLevel::Warning | FinanceHealthLevel::Critical
        )
        || matches!(
            health.runway_status,
            FinanceHealthLevel::Warning | FinanceHealthLevel::Critical
        )
}

fn board_support_available(team: &Team, health: &FinanceHealth) -> bool {
    team.finance < 0
        || matches!(
            health.runway_status,
            FinanceHealthLevel::Warning | FinanceHealthLevel::Critical
        )
}

fn marketing_campaign_available(team: &Team, health: &FinanceHealth) -> bool {
    health.currently_over_budget
        || team.finance < 0
        || matches!(
            health.wage_budget_status,
            FinanceHealthLevel::Warning | FinanceHealthLevel::Critical
        )
        || matches!(
            health.runway_status,
            FinanceHealthLevel::Warning | FinanceHealthLevel::Critical
        )
}

fn most_recent_marketing_campaign_date(team: &Team) -> Option<Day> {
    team.financial_ledger
        .iter()
        .filter(|entry| entry.kind == FinancialTransactionKind::CommercialCampaign)
        .filter_map(|entry| Day::parse_lenient(&entry.date))
        .max()
}

fn marketing_campaign_cooldown_days_remaining(team: &Team, today: Day) -> u32 {
    let Some(last_campaign) = most_recent_marketing_campaign_date(team) else {
        return 0;
    };

    let days_since = today.days_since(last_campaign);
    if days_since >= MARKETING_CAMPAIGN_COOLDOWN_DAYS {
        0
    } else {
        (MARKETING_CAMPAIGN_COOLDOWN_DAYS - days_since) as u32
    }
}

fn marketing_campaign_gross_revenue(team: &Team, health: &FinanceHealth) -> i64 {
    let reputation_component = (team.reputation as i64) * 250;
    let stadium_component = (team.stadium_capacity as i64) * 3;
    let pressure_component = match health.overall() {
        FinanceHealthLevel::Stable => 0,
        FinanceHealthLevel::Watch => 10_000,
        FinanceHealthLevel::Warning => 25_000,
        FinanceHealthLevel::Critical => 40_000,
    };
    let debt_bonus = if team.finance < 0 { 20_000 } else { 0 };
    let wage_pressure_bonus = if health.currently_over_budget {
        15_000
    } else {
        0
    };

    (reputation_component
        + stadium_component
        + pressure_component
        + debt_bonus
        + wage_pressure_bonus)
        .clamp(
            MARKETING_CAMPAIGN_MIN_GROSS_REVENUE,
            MARKETING_CAMPAIGN_MAX_GROSS_REVENUE,
        )
}

fn marketing_campaign_cost(gross_revenue: i64) -> i64 {
    (gross_revenue / 4).max(MARKETING_CAMPAIGN_MIN_COST)
}

fn has_pending_sponsor_offer(game: &Game) -> bool {
    game.messages.iter().any(|message| {
        message.id.starts_with("sponsor_") && message.actions.iter().any(|action| !action.resolved)
    })
}

fn sponsor_pitch_message_id(game: &Game) -> String {
    format!("sponsor_pitch_{}", game.clock.today().to_iso())
}

fn sponsor_pitch_partner(team_id: &str, current_date: Day) -> String {
    const SPONSORS: [&[&str]; 8] = [
        &["Northstar", "Logistics"],
        &["Harbor", "Bank"],
        &["Crest", "Mobile"],
        &["Vertex", "Nutrition"],
        &["Iron", "Peak", "Tools"],
        &["Brightline", "Energy"],
        &["Summit", "Capital"],
        &["Evergreen", "Foods"],
    ];

    let seed = team_id
        .bytes()
        .fold(current_date.day_of_year() as usize, |acc, byte| {
            acc.wrapping_mul(31).wrapping_add(byte as usize)
        });

    SPONSORS[seed % SPONSORS.len()].join(" ")
}

fn sponsor_pitch_weekly_amount(
    team: &Team,
    health: &FinanceHealth,
    current_position: Option<u32>,
) -> i64 {
    let reputation_component = team.reputation as i64 * SPONSOR_PITCH_REPUTATION_MULTIPLIER;
    let league_position_component = match current_position {
        Some(1) => 18_000,
        Some(2..=4) => 12_000,
        Some(5..=8) => 6_000,
        _ => 0,
    };
    let pressure_component = match health.overall() {
        FinanceHealthLevel::Stable => 0,
        FinanceHealthLevel::Watch => 5_000,
        FinanceHealthLevel::Warning => 15_000,
        FinanceHealthLevel::Critical => 25_000,
    };
    let wage_pressure_bonus = if health.currently_over_budget {
        15_000
    } else {
        0
    };
    let debt_bonus = if team.finance < 0 { 20_000 } else { 0 };

    (SPONSOR_PITCH_MIN_WEEKLY_AMOUNT
        + reputation_component
        + league_position_component
        + pressure_component
        + wage_pressure_bonus
        + debt_bonus)
        .clamp(
            SPONSOR_PITCH_MIN_WEEKLY_AMOUNT,
            SPONSOR_PITCH_MAX_WEEKLY_AMOUNT,
        )
}

pub fn preview_board_support(game: &Game, team_id: &str) -> Result<BoardSupportResult, String> {
    let (team, health) = team_and_health(game, team_id)?;
    board_support_for(game, team, &health)
}

fn board_support_for(
    game: &Game,
    team: &Team,
    health: &FinanceHealth,
) -> Result<BoardSupportResult, String> {
    if !board_support_available(team, health) {
        return Err("be.error.finance.boardSupportUnavailable".to_string());
    }

    let season = board_support_season(game);
    if team.financial_ledger.iter().any(|entry| {
        entry.kind == FinancialTransactionKind::BoardSupport
            && entry.description == board_support_description(season)
    }) {
        return Err("be.error.finance.boardSupportAlreadyUsed".to_string());
    }

    let reserve_target = std::cmp::max(
        health.weekly_wage_spend * BOARD_SUPPORT_TARGET_RUNWAY_WEEKS,
        BOARD_SUPPORT_MIN_AMOUNT,
    );
    let support_amount =
        (reserve_target - team.finance).clamp(BOARD_SUPPORT_MIN_AMOUNT, BOARD_SUPPORT_MAX_AMOUNT);
    let transfer_budget_reduction = crate::transfers::available_transfer_budget(game, team)
        .max(0)
        .min(support_amount / 2);

    Ok(BoardSupportResult {
        support_amount,
        transfer_budget_reduction,
        satisfaction_penalty: board_pressure::board_support_charge(
            game,
            &team.id,
            BOARD_SUPPORT_SATISFACTION_PENALTY,
        ),
    })
}

pub fn preview_sponsor_pitch(game: &Game, team_id: &str) -> Result<SponsorPitchPreview, String> {
    let (team, health) = team_and_health(game, team_id)?;
    sponsor_pitch_for(game, team, &health)
}

fn sponsor_pitch_for(
    game: &Game,
    team: &Team,
    health: &FinanceHealth,
) -> Result<SponsorPitchPreview, String> {
    if team
        .sponsorship
        .as_ref()
        .is_some_and(|sponsorship| sponsorship.remaining_weeks > 0 && sponsorship.base_value > 0)
    {
        return Err("be.error.finance.sponsorPitchActiveSponsor".to_string());
    }

    if has_pending_sponsor_offer(game) {
        return Err("be.error.finance.sponsorPitchPendingOffer".to_string());
    }

    if !sponsor_pitch_available(team, health) {
        return Err("be.error.finance.sponsorPitchUnavailable".to_string());
    }

    let message_id = sponsor_pitch_message_id(game);
    if crate::inbox::already_emitted(game, &message_id) {
        return Err("be.error.finance.sponsorPitchAlreadyAttemptedToday".to_string());
    }

    let current_position = league_position(game, &team.id);

    Ok(SponsorPitchPreview {
        sponsor_name: sponsor_pitch_partner(&team.id, game.clock.today()),
        weekly_amount: sponsor_pitch_weekly_amount(team, health, current_position),
        duration_weeks: SPONSOR_PITCH_DURATION_WEEKS,
    })
}

pub fn preview_marketing_campaign(
    game: &Game,
    team_id: &str,
) -> Result<MarketingCampaignPreview, String> {
    let (team, health) = team_and_health(game, team_id)?;
    marketing_campaign_for(team, &health, game.clock.today())
}

fn marketing_campaign_for(
    team: &Team,
    health: &FinanceHealth,
    today: Day,
) -> Result<MarketingCampaignPreview, String> {
    if !marketing_campaign_available(team, health) {
        return Err("be.error.finance.marketingCampaignUnavailable".to_string());
    }

    if marketing_campaign_cooldown_days_remaining(team, today) > 0 {
        return Err("be.error.finance.marketingCampaignCoolingDown".to_string());
    }

    let gross_revenue = marketing_campaign_gross_revenue(team, health);
    let campaign_cost = marketing_campaign_cost(gross_revenue);

    Ok(MarketingCampaignPreview {
        gross_revenue,
        campaign_cost,
        net_income: gross_revenue - campaign_cost,
        cooldown_days: MARKETING_CAMPAIGN_COOLDOWN_DAYS as u32,
    })
}

/// The finance-health reason a club may not upgrade any facility, shared by the preview the UI
/// renders and the `upgrade_facility` command that enforces it.
pub fn facility_upgrade_block_reason(snapshot: &TeamFinanceSnapshot) -> Option<&'static str> {
    upgrade_block_reason(snapshot.currently_over_budget, snapshot.overall_status)
}

fn upgrade_block_reason(
    currently_over_budget: bool,
    overall_status: FinanceHealthLevel,
) -> Option<&'static str> {
    if currently_over_budget {
        return Some("be.error.finance.facilityUpgradeOverBudget");
    }
    if matches!(
        overall_status,
        FinanceHealthLevel::Warning | FinanceHealthLevel::Critical
    ) {
        return Some("be.error.finance.facilityUpgradeCritical");
    }
    None
}

fn facility_upgrade_previews(
    team: &domain::team::Team,
    health: &FinanceHealth,
) -> Vec<FacilityUpgradePreview> {
    let block_reason = upgrade_block_reason(health.currently_over_budget, health.overall());

    [
        ("Training", domain::team::FacilityType::Training),
        ("Medical", domain::team::FacilityType::Medical),
        ("Scouting", domain::team::FacilityType::Scouting),
    ]
    .into_iter()
    .map(|(facility, facility_type)| {
        let next_cost = crate::club::next_upgrade_cost(team, &facility_type);
        FacilityUpgradePreview {
            facility: facility.to_string(),
            next_cost,
            can_afford: team.finance >= next_cost,
            block_reason: block_reason.map(str::to_string),
        }
    })
    .collect()
}

pub fn finance_action_previews(game: &Game, team_id: &str) -> Option<FinanceActionPreviews> {
    let (team, health) = team_and_health(game, team_id).ok()?;
    let sponsor_pitch = sponsor_pitch_for(game, team, &health);

    Some(FinanceActionPreviews {
        board_support: board_support_for(game, team, &health).ok(),
        sponsor_pitch_refusal: sponsor_pitch.as_ref().err().cloned(),
        sponsor_pitch: sponsor_pitch.ok(),
        marketing_campaign: marketing_campaign_for(team, &health, game.clock.today()).ok(),
        facility_upgrades: facility_upgrade_previews(team, &health),
        raise_wage: envelope_reallocation_preview(game, team_id, ENVELOPE_WAGE_STEP_WEEKLY),
        raise_transfer: envelope_reallocation_preview(game, team_id, -ENVELOPE_WAGE_STEP_WEEKLY),
    })
}

pub fn request_sponsor_pitch(game: &mut Game, team_id: &str) -> Result<SponsorPitchResult, String> {
    let preview = preview_sponsor_pitch(game, team_id)?;
    let message_id = sponsor_pitch_message_id(game);
    let weekly_amount = preview.weekly_amount;
    let sponsor_name = preview.sponsor_name;
    let team = game
        .teams
        .iter()
        .find(|team| team.id == team_id)
        .ok_or("be.error.managedTeamNotFound".to_string())?;
    let team_name = team.name.clone();
    let date = game.clock.today().to_iso();

    let offer = crate::random_events::sponsor_offer_message(
        &message_id,
        &team_name,
        &sponsor_name,
        weekly_amount as u64,
        &date,
    );
    crate::inbox::emit(game, offer);

    Ok(SponsorPitchResult {
        message_id,
        sponsor_name,
        weekly_amount,
        duration_weeks: preview.duration_weeks,
    })
}

pub fn request_marketing_campaign(
    game: &mut Game,
    team_id: &str,
) -> Result<MarketingCampaignResult, String> {
    let preview = preview_marketing_campaign(game, team_id)?;
    let today = game.clock.today();
    let gross_revenue = preview.gross_revenue;
    let campaign_cost = preview.campaign_cost;
    let net_income = preview.net_income;
    let today_label = today.to_iso();
    let message = marketing_campaign_message(
        &today_label,
        gross_revenue,
        campaign_cost,
        net_income,
        preview.cooldown_days,
    );
    let message_id = message.id.clone();
    post_all(
        game,
        &[
            PostRequest::new(team_id, -campaign_cost, CashKind::CommercialCampaign, today),
            PostRequest::new(team_id, gross_revenue, CashKind::CommercialCampaign, today),
        ],
    )?;
    let team = game
        .teams
        .iter_mut()
        .find(|team| team.id == team_id)
        .ok_or("be.error.managedTeamNotFound".to_string())?;

    team.financial_ledger.push(FinancialTransaction {
        date: today_label.clone(),
        description: marketing_campaign_activation_description(),
        amount: -campaign_cost,
        kind: FinancialTransactionKind::CommercialCampaign,
    });
    team.financial_ledger.push(FinancialTransaction {
        date: today_label,
        description: marketing_campaign_revenue_description(),
        amount: gross_revenue,
        kind: FinancialTransactionKind::CommercialCampaign,
    });
    crate::inbox::emit(game, message);

    Ok(MarketingCampaignResult {
        message_id,
        gross_revenue,
        campaign_cost,
        net_income,
        cooldown_days: preview.cooldown_days,
    })
}

pub fn request_board_support(game: &mut Game, team_id: &str) -> Result<BoardSupportResult, String> {
    let preview = preview_board_support(game, team_id)?;
    let season = board_support_season(game);
    let support_amount = preview.support_amount;
    let transfer_budget_reduction = preview.transfer_budget_reduction;
    let date = game.clock.today();
    post(game, team_id, support_amount, CashKind::BoardSupport, date)?;
    let team = game
        .teams
        .iter_mut()
        .find(|team| team.id == team_id)
        .ok_or("be.error.managedTeamNotFound".to_string())?;
    team.transfer_budget -= transfer_budget_reduction;
    team.financial_ledger.push(FinancialTransaction {
        date: game.clock.today().to_iso(),
        description: board_support_description(season),
        amount: support_amount,
        kind: FinancialTransactionKind::BoardSupport,
    });

    let before = game.manager.satisfaction;
    game.manager.satisfaction = before.saturating_sub(preview.satisfaction_penalty);
    board_pressure::record_board_support_charge(
        game,
        team_id,
        preview.satisfaction_penalty,
        (before, game.manager.satisfaction),
    );

    Ok(preview)
}

pub fn evaluate_sponsorship_bonus(
    current_position: Option<u32>,
    recent_form: &[String],
    sponsorship: &Sponsorship,
) -> i64 {
    sponsorship
        .bonus_criteria
        .iter()
        .map(|criterion| match criterion {
            SponsorshipBonusCriterion::LeaguePosition {
                max_position,
                bonus_amount,
            } => {
                if current_position.is_some_and(|position| position <= *max_position) {
                    *bonus_amount
                } else {
                    0
                }
            }
            SponsorshipBonusCriterion::UnbeatenRun {
                required_matches,
                bonus_amount,
            } => {
                if recent_form.len() >= *required_matches
                    && recent_form
                        .iter()
                        .rev()
                        .take(*required_matches)
                        .all(|result| result != "L")
                {
                    *bonus_amount
                } else {
                    0
                }
            }
        })
        .sum()
}

fn commit_weekly_posts(game: &mut Game, reqs: &[PostRequest]) -> bool {
    if reqs.is_empty() {
        return true;
    }
    match post_all(game, reqs) {
        Ok(_) => true,
        Err(err) => {
            log::error!("weekly finance post failed: {err}");
            false
        }
    }
}

/// Process weekly financial operations (called every Monday = weekday 0).
/// - Deduct player wages (stored `Player.wage` is weekly; loanees split)
/// - Deduct staff wages (stored `Staff.wage` is weekly)
/// - Add matchday revenue for home matches played that week
/// - Check financial health and generate warnings
pub fn process_weekly_finances(game: &mut Game) {
    let weekday = game.clock.today().weekday_from_monday();
    if weekday != 0 {
        return; // Only process on Mondays
    }

    let today = game.clock.today().to_iso();

    let post_date = game.clock.today();
    let commercial_by_club = commercial::weekly_commercial_by_club(game);
    let weekly_by_club = weekly::weekly_posts_by_club(game, post_date, &commercial_by_club);

    // One `post_all` per club on purpose: a single overflow must not skip the
    // rest of the league (`post_all` is all-or-nothing). `posted_clubs` below
    // gates sponsorship expiry and board pressure. Opening-balance lookup is
    // O(1) on the journal, so this loop is not clubs × journal size.
    let mut posted_clubs = std::collections::HashSet::new();
    for (team_id, reqs) in weekly_by_club {
        if commit_weekly_posts(game, &reqs) {
            posted_clubs.insert(team_id);
        }
    }

    for team in game.teams.iter_mut() {
        if !posted_clubs.contains(&team.id) {
            continue;
        }
        if let Some(sponsorship) = team.sponsorship.as_mut() {
            sponsorship.remaining_weeks = sponsorship.remaining_weeks.saturating_sub(1);
            if sponsorship.remaining_weeks == 0 {
                team.sponsorship = None;
            }
        }
    }

    let owed = gate::settle_gate_income(game, post_date);

    // The board's charge first, so the user's message reports the charge actually made. Every
    // club's health reads the same four inputs (wages, gates, standing income and place in the
    // table), so they are worked out once for all of them.
    let wage_bills = wage_bills_by_club(game);
    let gates = gate::expected_gates_next_week_by_club(game, &owed);
    let positions = league_positions(game);
    let health_of = |game: &Game, club_id: &str| {
        let team = game.teams.iter().find(|team| team.id == club_id)?;
        let wages = wage_bills.get(club_id).copied().unwrap_or(0);
        let gate = gates.get(club_id).copied().unwrap_or(0);
        let position = positions.get(club_id).copied();
        let commercial = commercial_by_club.get(club_id).copied().unwrap_or(0);
        Some(finance_health(team, wages, gate, commercial, position))
    };
    let users_charge = board_pressure::charge_weekly_finances(
        game,
        &posted_clubs,
        post_date,
        |game: &Game, club_id: &str| {
            health_of(game, club_id).map(|health| health.held_against_the_manager())
        },
    );
    // The charge moved the board's satisfaction, which no club's health reads.
    let users_health = game
        .manager
        .team_id
        .as_deref()
        .and_then(|club_id| health_of(game, club_id));
    if let Some(health) = users_health {
        generate_financial_warnings(game, &today, &health, users_charge);
    }
}

/// Generate inbox messages warning about financial issues. `health` is the user's club's this week.
fn generate_financial_warnings(
    game: &mut Game,
    today: &str,
    health: &FinanceHealth,
    users_charge: Option<(FinanceHealthLevel, u8)>,
) {
    let user_team_id = match &game.manager.team_id {
        Some(id) => id.clone(),
        None => return,
    };

    let team = match game.teams.iter().find(|t| t.id == user_team_id) {
        Some(t) => t,
        None => return,
    };

    // The ledger, not the mailbox: a message the player deleted was still sent.
    // Borrowed, not cloned — the ledger is never pruned, so it only grows.
    let existing_ids = &game.emitted_events;

    let mut new_messages: Vec<InboxMessage> = Vec::new();

    let weekly_wages = health.weekly_wage_spend;
    let weeks_left = health.cash_runway_weeks.unwrap_or(999);

    // Critical: finances negative
    if team.finance < 0 {
        let msg_id = format!("finance_critical_{}", today);
        if !existing_ids.contains(&msg_id) {
            new_messages.push(
                InboxMessage::new(
                    msg_id,
                    String::new(),
                    String::new(),
                    String::new(),
                    today.to_string(),
                )
                .with_category(MessageCategory::Finance)
                .with_priority(MessagePriority::Urgent)
                .with_sender_role("")
                .with_i18n(
                    "be.msg.financeCritical.subject",
                    "be.msg.financeCritical.body",
                    {
                        let mut p = std::collections::HashMap::new();
                        p.insert("amount".to_string(), (-team.finance).to_string());
                        p
                    },
                )
                .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman")
                .with_action(action(
                    "view_finances",
                    "",
                    "be.msg.action.viewFinances",
                    ActionType::NavigateTo {
                        route: "/dashboard?tab=Finances".to_string(),
                    },
                )),
            );
        }
    }
    // Warning: less than 4 weeks of runway
    else if (0..4).contains(&weeks_left) {
        let msg_id = format!("finance_warning_{}", today);
        if !existing_ids.contains(&msg_id) {
            new_messages.push(
                InboxMessage::new(
                    msg_id,
                    String::new(),
                    String::new(),
                    String::new(),
                    today.to_string(),
                )
                .with_category(MessageCategory::Finance)
                .with_priority(MessagePriority::High)
                .with_sender_role("")
                .with_i18n(
                    "be.msg.financeWarning.subject",
                    "be.msg.financeWarning.body",
                    {
                        let mut p = std::collections::HashMap::new();
                        p.insert("weeklyWages".to_string(), weekly_wages.to_string());
                        p.insert("weeksLeft".to_string(), weeks_left.to_string());
                        p
                    },
                )
                .with_sender_i18n("be.sender.financialDirector", "be.role.financialDirector")
                .with_action(action(
                    "view_finances",
                    "",
                    "be.msg.action.viewFinances",
                    ActionType::NavigateTo {
                        route: "/dashboard?tab=Finances".to_string(),
                    },
                )),
            );
        }
    }
    // Over budget warning: wages exceed budget
    else if wage_bill_over_budget(weekly_wages, team.wage_budget) {
        let msg_id = format!("wage_over_budget_{}", today);
        if !existing_ids.contains(&msg_id) {
            new_messages.push(
                InboxMessage::new(
                    msg_id,
                    String::new(),
                    String::new(),
                    String::new(),
                    today.to_string(),
                )
                .with_category(MessageCategory::Finance)
                .with_priority(MessagePriority::Normal)
                .with_sender_role("")
                .with_i18n(
                    "be.msg.wageOverBudget.subject",
                    "be.msg.wageOverBudget.body",
                    {
                        let mut p = std::collections::HashMap::new();
                        p.insert("weeklyWageBill".to_string(), weekly_wages.to_string());
                        p.insert("wageBudget".to_string(), team.wage_budget.to_string());
                        p
                    },
                )
                .with_sender_i18n("be.sender.financialDirector", "be.role.financialDirector")
                .with_action(action(
                    "view_finances",
                    "",
                    "be.msg.action.viewFinances",
                    ActionType::NavigateTo {
                        route: "/dashboard?tab=Finances".to_string(),
                    },
                )),
            );
        }
    }

    if let Some((severity, charge)) = users_charge {
        let msg_id = format!("finance_board_pressure_{}", today);
        if !existing_ids.contains(&msg_id) {
            new_messages.push(finance_board_pressure_message(today, severity, charge));
        }
    }

    new_messages.extend(finance_levers_message(game, team, health, today));

    crate::inbox::emit_all(game, new_messages);
}

#[cfg(test)]
mod tests {
    use super::preview_sponsor_pitch;
    use crate::clock::GameClock;
    use crate::game::Game;
    use domain::date::Day;
    use domain::league::League;
    use domain::manager::Manager;
    use domain::team::Team;

    fn loan_player(
        id: &str,
        parent: &str,
        borrower: &str,
        wage: u32,
        pct: u8,
    ) -> domain::player::Player {
        let mut player =
            crate::test_support::rated_player(id, borrower, domain::player::Position::Forward, 60);
        player.stage_wage(wage);
        player.active_loan = Some(domain::player::ActiveLoan {
            parent_team_id: parent.into(),
            loan_team_id: borrower.into(),
            start_date: "2026-01-01".into(),
            end_date: "2026-06-01".into(),
            wage_contribution_pct: pct,
            buy_option_fee: None,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
        player
    }

    fn loan_game(wage: u32, pct: u8) -> Game {
        let mut game = make_game();
        game.players
            .push(loan_player("p", "team1", "team2", wage, pct));
        game
    }

    /// Given a permanent player and loans both ways, when the profile opens, then it counts each share once.
    #[test]
    fn the_profile_counts_owned_borrowed_and_lent_players_together() {
        let mut game = loan_game(20_000, 60);
        let mut owned = crate::test_support::rated_player(
            "owned",
            "team1",
            domain::player::Position::Forward,
            60,
        );
        owned.stage_wage(10_000);
        game.players.push(owned);
        game.players
            .push(loan_player("incoming", "team2", "team1", 30_000, 50));
        let snapshot = super::team_finance_snapshot(&game, "team1").unwrap();
        assert_eq!(snapshot.weekly_player_wages, Some(33_000));
    }

    /// Given a 60 percent loan, when both bills are read, then each pays its agreed part.
    #[test]
    fn both_clubs_pay_the_agreed_loan_shares() {
        let game = loan_game(520_000, 60);
        assert_eq!(super::calc_wages(&game, "team1"), 208_000);
        assert_eq!(super::calc_wages(&game, "team2"), 312_000);
    }

    /// Given a half share of an odd wage, when the parent opens its profile, then it pays the remainder.
    #[test]
    fn the_parents_player_bill_includes_the_odd_euro() {
        let game = loan_game(101, 50);
        let snapshot = super::team_finance_snapshot(&game, "team1").unwrap();
        assert_eq!(snapshot.weekly_player_wages, Some(51));
    }

    /// Given an odd wage, when the borrower reads its bill, then its half rounds down.
    #[test]
    fn the_borrowers_player_bill_rounds_down() {
        let mut game = loan_game(101, 50);
        game.manager.team_id = Some("team2".into());
        let snapshot = super::team_finance_snapshot(&game, "team2").unwrap();
        assert_eq!(snapshot.weekly_player_wages, Some(50));
    }

    /// Given a loan to a rival, when its finances are queried, then its player bill stays private.
    #[test]
    fn a_rivals_player_bill_is_withheld() {
        let game = loan_game(101, 50);
        let snapshot = super::team_finance_snapshot(&game, "team2").unwrap();
        assert_eq!(snapshot.weekly_player_wages, None);
    }

    /// Given a coach and a loan, when the profile reads the squad bill, then it excludes staff.
    #[test]
    fn the_profile_excludes_staff_pay_from_player_wages() {
        use domain::staff::{Staff, StaffAttributes, StaffRole};
        let mut game = loan_game(101, 50);
        let mut coach = Staff::new(
            "coach".into(),
            "Alex".into(),
            "Coach".into(),
            "1980-01-01".into(),
            StaffRole::Coach,
            StaffAttributes {
                coaching: 50,
                judging_ability: 50,
                judging_potential: 50,
                physiotherapy: 50,
            },
        );
        coach.team_id = Some("team1".into());
        coach.wage = 300;
        game.staff.push(coach);
        let snapshot = super::team_finance_snapshot(&game, "team1").unwrap();
        assert_eq!(snapshot.weekly_wage_spend, 351);
        assert_eq!(snapshot.weekly_player_wages, Some(51));
    }

    fn make_team(id: &str, name: &str) -> Team {
        let mut team = Team::new(
            id.to_string(),
            name.to_string(),
            name[..3].to_string(),
            "England".to_string(),
            "Testville".to_string(),
            format!("{} Ground", name),
            22_000,
        );
        team.reputation = 650;
        team.finance = -25_000;
        team.wage_budget = 400_000;
        team.transfer_budget = 500_000;
        team
    }

    fn make_game() -> Game {
        let clock = GameClock::new(Day::from_ymd(2026, 2, 16).unwrap().noon());
        let mut manager = Manager::new(
            "mgr-user".to_string(),
            "Alex".to_string(),
            "Boss".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team1".to_string());

        let mut game = Game::new(
            clock,
            manager,
            vec![
                make_team("team1", "Alpha FC"),
                make_team("team2", "Beta FC"),
            ],
            vec![],
            vec![],
            vec![],
        );

        let mut league = League::new(
            "league-1".to_string(),
            "Premier Division".to_string(),
            2026,
            &["team1".to_string(), "team2".to_string()],
        );
        league
            .standings
            .iter_mut()
            .find(|entry| entry.team_id == "team1")
            .unwrap()
            .points = 32;
        league
            .standings
            .iter_mut()
            .find(|entry| entry.team_id == "team2")
            .unwrap()
            .points = 18;
        game.league = Some(league);
        game
    }

    #[test]
    fn preview_sponsor_pitch_rewards_stronger_league_position() {
        let game = make_game();

        let leader_pitch = preview_sponsor_pitch(&game, "team1").expect("leader pitch");
        let trailing_pitch = preview_sponsor_pitch(&game, "team2").expect("trailing pitch");

        assert!(
            leader_pitch.weekly_amount > trailing_pitch.weekly_amount,
            "A stronger league position should improve sponsor pitch value when other club factors are equal"
        );
    }

    fn sponsor_pitch_refusal(game: &Game) -> Option<String> {
        super::finance_action_previews(game, "team1")
            .unwrap()
            .sponsor_pitch_refusal
    }

    fn without_money_trouble(mut game: Game) -> Game {
        game.teams[0].finance = 50_000_000;
        game.teams[0].wage_budget = 5_000_000;
        game
    }

    fn with_a_sponsor(mut game: Game) -> Game {
        game.teams[0].sponsorship = Some(domain::team::Sponsorship {
            sponsor_name: "Acme Corp".to_string(),
            base_value: 125_000,
            remaining_weeks: 8,
            bonus_criteria: vec![],
        });
        game
    }

    fn with_an_offer_to_answer(mut game: Game) -> Game {
        game.messages
            .push(crate::random_events::sponsor_offer_message(
                "sponsor_2026-02-10",
                "Alpha FC",
                "Acme Corp",
                100_000,
                "2026-02-10",
            ));
        game
    }

    /// Given a club short of money, with no sponsor and no offer to answer
    /// When its finances are read
    /// Then no reason stands against a sponsor pitch
    #[test]
    fn nothing_refuses_a_sponsor_pitch_the_club_may_make() {
        assert_eq!(sponsor_pitch_refusal(&make_game()), None);
    }

    /// Given a club with a sponsor already, and no money trouble either
    /// When its finances are read
    /// Then the reason against a pitch is the sponsor it has
    #[test]
    fn a_pitch_is_refused_for_the_sponsor_the_club_has() {
        let game = with_a_sponsor(without_money_trouble(make_game()));

        assert_eq!(
            sponsor_pitch_refusal(&game).as_deref(),
            Some("be.error.finance.sponsorPitchActiveSponsor")
        );
    }

    /// Given a club without money trouble that has a sponsor's offer to answer
    /// When its finances are read
    /// Then the reason against a pitch is that offer
    #[test]
    fn a_pitch_is_refused_for_the_offer_still_to_answer() {
        let game = with_an_offer_to_answer(without_money_trouble(make_game()));

        assert_eq!(
            sponsor_pitch_refusal(&game).as_deref(),
            Some("be.error.finance.sponsorPitchPendingOffer")
        );
    }

    /// Given a club with both a sponsor and another's offer to answer
    /// When its finances are read
    /// Then the sponsor it has is the reason given
    #[test]
    fn the_sponsor_the_club_has_comes_before_an_offer_to_answer() {
        let game = with_an_offer_to_answer(with_a_sponsor(make_game()));

        assert_eq!(
            sponsor_pitch_refusal(&game).as_deref(),
            Some("be.error.finance.sponsorPitchActiveSponsor")
        );
    }

    /// Given a club without money trouble, sponsor or offer
    /// When its finances are read
    /// Then the reason against a pitch is that it does not need one
    #[test]
    fn a_pitch_is_refused_to_a_club_without_money_trouble() {
        assert_eq!(
            sponsor_pitch_refusal(&without_money_trouble(make_game())).as_deref(),
            Some("be.error.finance.sponsorPitchUnavailable")
        );
    }

    /// Given clubs with plain contracts, a loan split between parent and borrower, a loan whose
    /// parent is also the borrower, and staff, When every club's bill is read at once, Then each
    /// is the bill `calc_wages` gives it alone, and a club paying nothing has none.
    #[test]
    fn every_clubs_wage_bill_in_one_pass_is_the_bill_it_has_alone() {
        use domain::player::{ActiveLoan, Player, PlayerAttributes, Position};
        use domain::staff::{Staff, StaffAttributes, StaffRole};

        let mut game = make_game();
        let attrs = PlayerAttributes {
            pace: 60,
            stamina: 60,
            strength: 60,
            agility: 60,
            passing: 60,
            shooting: 60,
            tackling: 60,
            dribbling: 60,
            defending: 60,
            positioning: 60,
            vision: 60,
            decisions: 60,
            composure: 60,
            aggression: 60,
            teamwork: 60,
            leadership: 60,
            handling: 60,
            reflexes: 60,
            aerial: 60,
        };
        let player = |id: &str, team: &str, wage: u32, loan: Option<(&str, &str, u8)>| {
            let mut p = Player::new(
                id.to_string(),
                id.to_string(),
                id.to_string(),
                "1998-01-01".to_string(),
                "England".to_string(),
                Position::Midfielder,
                attrs.clone(),
            );
            p.team_id = Some(team.to_string());
            p.stage_wage(wage);
            p.active_loan = loan.map(|(parent, borrower, pct)| ActiveLoan {
                parent_team_id: parent.to_string(),
                loan_team_id: borrower.to_string(),
                start_date: "2026-01-01".to_string(),
                end_date: "2026-12-31".to_string(),
                wage_contribution_pct: pct,
                buy_option_fee: None,
                loan_start_minutes: 0,
                loan_start_appearances: 0,
                development_reported_minutes: 0,
                development_reported_appearances: 0,
            });
            p
        };
        game.players = vec![
            player("plain", "team1", 10_000, None),
            player("split", "team2", 20_000, Some(("team1", "team2", 60))),
            player("self-loan", "team2", 7_000, Some(("team2", "team2", 50))),
            player("free", "team1", 0, None),
            player("idle", "zero-club", 0, None),
        ];
        game.players[3].team_id = None;
        let mut coach = Staff::new(
            "coach".to_string(),
            "C".to_string(),
            "C".to_string(),
            "1970-01-01".to_string(),
            StaffRole::AssistantManager,
            StaffAttributes {
                coaching: 50,
                judging_ability: 50,
                judging_potential: 50,
                physiotherapy: 50,
            },
        );
        coach.team_id = Some("team2".to_string());
        coach.wage = 500;
        let mut volunteer = coach.clone();
        volunteer.id = "volunteer".to_string();
        volunteer.team_id = Some("volunteer-club".to_string());
        volunteer.wage = 0;
        game.staff = vec![coach, volunteer];

        let bills = super::wage_bills_by_club(&game);

        for club in ["team1", "team2", "nobody", "volunteer-club", "zero-club"] {
            assert_eq!(
                bills.get(club).copied().unwrap_or(0),
                super::calc_wages(&game, club),
                "{club}"
            );
        }
        assert!(!bills.contains_key("nobody"));
        assert!(
            !bills.contains_key("zero-club"),
            "a club whose players all earn nothing is absent too"
        );
        assert!(
            !bills.contains_key("volunteer-club"),
            "a club paying nobody is absent, as documented"
        );
    }
}

#[cfg(test)]
mod board_concern_tests {
    use super::FinanceHealthLevel::{Critical, Stable, Warning, Watch};
    use super::{FinanceHealthLevel, finance_health};

    /// What the board holds against the manager of a club with a wage budget of 100,000 a week.
    fn held_against(wages: i64, balance: i64, weekly_income: i64) -> FinanceHealthLevel {
        let mut club = crate::test_support::club_in_442("club");
        club.sponsorship = None;
        club.wage_budget = 100_000;
        club.finance = balance;
        finance_health(&club, wages, weekly_income, 0, None).held_against_the_manager()
    }

    /// Given a club that loses money and has cash for ten weeks, which alone is only watched
    /// When its wage bill is 110% of the budget, the most the board's policy allows, or a euro more
    /// Then the first costs the manager nothing and the second counts against the manager
    #[test]
    fn wages_count_only_past_what_the_policy_allows() {
        assert_eq!(held_against(110_000, 1_100_000, 0), Watch);
        assert_eq!(held_against(110_001, 1_100_010, 0), Critical);
    }

    /// Given a wage bill of 120% of the budget
    /// When the club earns what it spends, has cash for 13 weeks, or has cash for 12
    /// Then only the last, which cannot carry it, counts against the manager
    #[test]
    fn wages_past_the_policy_count_only_when_the_club_cannot_carry_them() {
        assert_eq!(held_against(120_000, 1_000, 120_000), Stable);
        assert_eq!(held_against(120_000, 1_560_000, 0), Stable);
        assert_eq!(held_against(120_000, 1_559_999, 0), Critical);
    }

    /// Given wages within the budget
    /// When the club's cash runs short, or its balance is below zero
    /// Then the board holds that against the manager
    #[test]
    fn running_out_of_cash_counts_whatever_the_wages() {
        assert_eq!(held_against(90_000, 700_000, 0), Warning);
        assert_eq!(held_against(90_000, 300_000, 0), Critical);
        assert_eq!(held_against(90_000, -1, 200_000), Critical);
    }
}

#[cfg(test)]
mod date_tests {
    use super::{CashKind, Day, post, preview_sponsor_pitch};
    use crate::test_support::{club_in_442, game_with_user_at_user};

    /// Given the same indebted club, when it pitches on consecutive days,
    /// then the partner draw uses the one-based day of the year including leap day.
    #[test]
    fn march_sponsor_pitches_move_by_one_partner_in_a_leap_year() {
        let mut game = game_with_user_at_user(vec![club_in_442("user")], vec![]);
        post(
            &mut game,
            "user",
            -1_025_000,
            CashKind::PlayerWages,
            Day::from_ymd(2024, 2, 27).unwrap(),
        )
        .unwrap();
        for (date, name) in [
            ("2024-02-28", "Summit Capital"),
            ("2024-02-29", "Evergreen Foods"),
            ("2024-03-01", "Northstar Logistics"),
            ("2025-03-01", "Evergreen Foods"),
        ] {
            game.clock.current_date = Day::parse_lenient(date).unwrap().noon();
            assert_eq!(
                preview_sponsor_pitch(&game, "user").unwrap().sponsor_name,
                name,
                "{date}"
            );
        }
    }
}
