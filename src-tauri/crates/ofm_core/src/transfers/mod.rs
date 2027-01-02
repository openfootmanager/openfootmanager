use crate::contract_wage_policy::{
    BuyerWageFacts, loan_borrower_wage_policy_error_message, purchase_wage_policy_verdict,
    renewal_wage_policy_error_message, wage_policy_allows_projection,
};
use crate::contracts::{
    ERR_UNABLE_TO_CALCULATE_CONTRACT_END_DATE, contract_days_remaining, contract_entry,
    contract_record, record_movement, standard_contract_terms,
};
use crate::finances::calc_wages;
use crate::game::Game;
use domain::contract_ledger::ContractSource;
use domain::date::Day;
use domain::league::CompletedTransfer;
use domain::negotiation::{ClubMood, NegotiationFeedback, NegotiationMood};
use domain::player::{
    ActiveLoan, LoanOfferStatus, Player, PlayerMovementEntry, PlayerMovementKind, Position,
    TransferOfferStatus,
};
use domain::season::TransferWindowStatus;
use domain::team::Team;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

mod affordability;
mod bids;
use affordability::{
    committed_transfer_fees_by_club, settled_transfer_spend_by_club,
    this_seasons_spend_includes_date,
};
mod consts;
mod execution;
mod lifecycle;
mod loans;
mod market;
mod notifications;
mod registration;

pub use affordability::{
    available_transfer_budget, available_transfer_budgets_by_club, committed_transfer_fees,
    lift_transfer_budgets_by_settled_spend, settled_transfer_spend, teams_for_world_snapshot,
};
pub(crate) use affordability::{can_afford_fee, fee_block, transfer_fee_ceiling};
pub(crate) use affordability::{
    fold_settled_spend_into_unrenewed_limits, lift_limits_by_settled_spend,
};
pub use bids::*;
use consts::*;
// `pub`: the loan screen greys out a length the backend would refuse, so `wire_types` sends it these.
pub use consts::{MAX_LOAN_DAYS, MIN_LOAN_DAYS};
pub use execution::*;
use lifecycle::*;
pub use loans::*;
pub use market::*;
use notifications::*;
use registration::*;
pub use registration::{Listing, toggle_listing};
pub(crate) use registration::{
    has_pending_transfer_registration, player_has_active_or_pending_loan,
    player_has_pending_registration, registration_day,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TransferNegotiationDecision {
    Accepted,
    Rejected,
    CounterOffer,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransferNegotiationOutcome {
    pub decision: TransferNegotiationDecision,
    pub suggested_fee: Option<u64>,
    pub is_terminal: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registration_date: Option<String>,
    pub feedback: NegotiationFeedback,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransferBidFinancialProjection {
    /// Spendable room before this bid: season limit minus reserved minus spent.
    pub transfer_budget_before: i64,
    /// Spendable room after this bid.
    pub transfer_budget_after: i64,
    pub finance_before: i64,
    pub finance_after: i64,
    pub annual_wage_bill_before: i64,
    pub annual_wage_bill_after: i64,
    pub annual_wage_budget: i64,
    /// Weekly wage figures (stored wages are already weekly), so the UI can
    /// show the same before → after breakdown the renewal projection uses
    /// instead of a lone usage %.
    ///
    /// The wage the player would ask is a range when the club does not know him
    /// (`contracts::visible_expected_wage`). The figures it moves (the bill after the bid, its share
    /// of the budget) are then ranges too, or they would give it away: each is the foot of its range
    /// and the `_to` beside it the top, which is none when the figure is exact.
    pub current_weekly_wage_spend: i64,
    pub projected_weekly_wage_spend: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projected_weekly_wage_spend_to: Option<i64>,
    pub weekly_wage_budget: i64,
    pub incoming_player_weekly_wage: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incoming_player_weekly_wage_to: Option<i64>,
    pub projected_wage_budget_usage_pct: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projected_wage_budget_usage_pct_to: Option<i64>,
    pub exceeds_transfer_budget: bool,
    pub exceeds_finance: bool,
    /// The board would refuse the player's standard wage at this club: the verdict the bid itself
    /// is held to, so the preview and the refusal cannot disagree. Of a range, the board would refuse
    /// even its foot.
    #[serde(default)]
    pub blocked_by_wage_policy: bool,
    /// The board would allow the foot of the range and refuse its top, so only the bid itself tells.
    #[serde(default)]
    pub may_be_blocked_by_wage_policy: bool,
    /// Set when the window is closed and this bid would land as
    /// PendingRegistration: the date the debit will actually fire. `None` when
    /// the window is open and the debit fires immediately on acceptance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_registration_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LoanOfferDecision {
    Accepted,
    Rejected,
    CounterOffer,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LoanOfferOutcome {
    pub decision: LoanOfferDecision,
    pub offer_id: String,
    pub suggested_wage_contribution_pct: Option<u8>,
    pub suggested_end_date: Option<String>,
    pub suggested_buy_option_fee: Option<u64>,
    pub is_terminal: bool,
}

pub(crate) enum PlayerImportance {
    Key,
    Regular,
    Fringe,
}

pub(crate) struct MarketCandidate {
    player_id: String,
    owner_team_id: String,
    score: i32,
    fee: u64,
}

/// A player worth pursuing, with buyer-independent appeal precomputed once so
/// every club can reuse it instead of re-scoring the whole world.
pub(crate) struct MarketTarget {
    player_id: String,
    owner_team_id: String,
    is_user_owned: bool,
    score: i32,
    fee: u64,
    /// Broad position group (0=GK, 1=DEF, 2=MID, 3=FWD), used to gate buyers
    /// that are already stacked in that area.
    position_group_index: usize,
    /// Reputation of the player's current club, used for reputation-fit gating.
    owner_reputation: u32,
}

pub(crate) struct LoanMarketCandidate {
    player_id: String,
    wage_contribution_pct: u8,
    buy_option_fee: Option<u64>,
    score: i32,
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod reservations_tests;
