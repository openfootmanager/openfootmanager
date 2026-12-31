//! Results of the transfer tools.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::tool_results;

/// Players the market listing shows before it summarises the rest.
const LISTED_IN_TEXT: usize = 30;

fn yes_no(value: bool) -> &'static str {
    if value {
        "Yes"
    } else {
        "No"
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferListingToggled {
    pub player_id: String,
    pub player_name: String,
    pub listed: bool,
}

impl fmt::Display for TransferListingToggled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let status = if self.listed {
            "Transfer Listed ✓"
        } else {
            "Not Listed"
        };
        write!(
            f,
            "## Transfer Status Updated\n\n**{}**: {}",
            self.player_name, status
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoanListingToggled {
    pub player_id: String,
    pub player_name: String,
    pub listed: bool,
}

impl fmt::Display for LoanListingToggled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let status = if self.listed {
            "Loan Listed ✓"
        } else {
            "Not Listed"
        };
        write!(
            f,
            "## Loan Status Updated\n\n**{}**: {}",
            self.player_name, status
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BidMade {
    pub player_name: String,
    pub fee: u64,
    pub decision: String,
    pub suggested_fee: Option<u64>,
    pub is_terminal: bool,
    pub mood: String,
    pub tension: u8,
    pub patience: u8,
    pub round: u8,
}

impl fmt::Display for BidMade {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "## Transfer Bid: {} — {} 💰\n\n",
            self.player_name, self.fee
        )?;
        writeln!(f, "**Decision**: {}", self.decision)?;
        if let Some(suggested) = self.suggested_fee {
            writeln!(f, "**Suggested Fee**: {suggested}")?;
        }
        writeln!(f, "**Terminal**: {}", self.is_terminal)?;
        writeln!(f, "**Mood**: {}", self.mood)?;
        writeln!(f, "**Tension**: {}/100", self.tension)?;
        writeln!(f, "**Patience**: {}/100", self.patience)?;
        writeln!(f, "**Round**: {}", self.round)?;
        if self.is_terminal {
            write!(f, "\n✅ Negotiation complete.")
        } else {
            write!(
                f,
                "\n🔄 Negotiation continues — make another bid or walk away."
            )
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BidPreview {
    pub player_name: String,
    pub fee: u64,
    pub transfer_budget_before: i64,
    pub transfer_budget_after: i64,
    pub finance_before: i64,
    pub finance_after: i64,
    pub current_weekly_wage_spend: i64,
    /// This figure and the others his ask moves are the foot of a range when the club does not know
    /// the player, with the top in the `_to` beside them, which is `None` for an exact figure.
    ///
    /// This one, its share of the budget and the board's refusal are `None` when unknown: the server
    /// always fills them, but before the ranges it sent null for a player whose wage was hidden.
    #[serde(default)]
    pub projected_weekly_wage_spend: Option<i64>,
    #[serde(default)]
    pub projected_weekly_wage_spend_to: Option<i64>,
    pub weekly_wage_budget: i64,
    #[serde(default)]
    pub projected_wage_budget_usage_pct: Option<i64>,
    #[serde(default)]
    pub projected_wage_budget_usage_pct_to: Option<i64>,
    pub exceeds_transfer_budget: bool,
    pub exceeds_finance: bool,
    /// The board would refuse him at any wage he may ask.
    #[serde(default)]
    pub blocked_by_wage_policy: Option<bool>,
    /// The board would refuse him only at the top of the range.
    #[serde(default)]
    pub may_be_blocked_by_wage_policy: bool,
    /// What he would ask of the club a week.
    #[serde(default)]
    pub expected_weekly_wage: i64,
    #[serde(default)]
    pub expected_weekly_wage_to: Option<i64>,
    /// The player's current weekly wage as the club may see it: rounded for a player a scout reported on,
    /// `None` for anyone else.
    #[serde(default)]
    pub incoming_weekly_wage: Option<u32>,
    /// `incoming_weekly_wage` is a scout's rounded figure, not the contract's.
    #[serde(default)]
    pub incoming_wage_is_approximate: bool,
}

/// A figure, or the range it falls in when `to` names the top of one.
fn figure_or_range(from: i64, to: Option<i64>) -> String {
    match to {
        Some(to) if to != from => format!("{from}–{to}"),
        _ => from.to_string(),
    }
}

impl fmt::Display for BidPreview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let or_unknown = |figure: Option<String>| figure.unwrap_or_else(|| "?".to_string());
        write!(
            f,
            "## Transfer Bid Preview: {} — {} 💰\n\n| Field | Value |\n|-------|-------|\n| Transfer Budget Before | {} |\n| Transfer Budget After | {} |\n| Finance Before | {} |\n| Finance After | {} |\n| Weekly Wage Bill Before | {} |\n| Weekly Wage Bill After | {} |\n| Weekly Wage Budget | {} |\n| Projected Wage Usage | {} |\n| Exceeds Transfer Budget | {} |\n| Exceeds Finance | {} |\n| Blocked By Wage Policy | {} |\n| Expected Weekly Wage | {} |\n| Current Weekly Wage | {} |\n\nThis is a preview — no bid was made.",
            self.player_name,
            self.fee,
            self.transfer_budget_before,
            self.transfer_budget_after,
            self.finance_before,
            self.finance_after,
            self.current_weekly_wage_spend,
            or_unknown(
                self.projected_weekly_wage_spend
                    .map(|spend| figure_or_range(spend, self.projected_weekly_wage_spend_to))
            ),
            self.weekly_wage_budget,
            or_unknown(self.projected_wage_budget_usage_pct.map(|usage| format!(
                "{}%",
                figure_or_range(usage, self.projected_wage_budget_usage_pct_to)
            ))),
            yes_no(self.exceeds_transfer_budget),
            yes_no(self.exceeds_finance),
            if self.may_be_blocked_by_wage_policy {
                "Only at the top of his expected wage"
            } else {
                self.blocked_by_wage_policy.map_or("?", yes_no)
            },
            figure_or_range(self.expected_weekly_wage, self.expected_weekly_wage_to),
            match (self.incoming_weekly_wage, self.incoming_wage_is_approximate) {
                (Some(wage), true) => format!("~{wage}"),
                (Some(wage), false) => wage.to_string(),
                (None, _) => "?".to_string(),
            },
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferAnswered {
    pub player_id: String,
    pub offer_id: String,
    pub accepted: bool,
}

impl fmt::Display for OfferAnswered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let action = if self.accepted {
            "accepted"
        } else {
            "rejected"
        };
        write!(
            f,
            "## Offer {}\n\nOffer {} for player {}.",
            action, self.offer_id, self.player_id
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CounterOffered {
    pub requested_fee: u64,
    pub decision: String,
    pub suggested_fee: Option<u64>,
    pub is_terminal: bool,
}

impl fmt::Display for CounterOffered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "## Counter Offer: {} 💰\n\n", self.requested_fee)?;
        writeln!(f, "**Decision**: {}", self.decision)?;
        if let Some(suggested) = self.suggested_fee {
            writeln!(f, "**Suggested Fee**: {suggested}")?;
        }
        writeln!(f, "**Terminal**: {}", self.is_terminal)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketPlayer {
    pub id: String,
    pub name: String,
    pub position: String,
    pub age: String,
    /// The rating the club may see: a division rival's, and nobody else's until a scout's estimate
    /// exists (`ofm_core::player_knowledge`). `None` for a scouted or unknown player.
    pub ovr: Option<u8>,
    /// `None` for a free agent.
    pub team: Option<String>,
    pub transfer_listed: bool,
    pub loan_listed: bool,
    /// The weekly wage the club may see: exact for its own player, rounded to two significant
    /// figures for a scouted one, and `None` for anyone else (`max_price` never filters on it).
    pub wage: Option<u32>,
    /// `wage` is a scout's rounded figure, not the contract's.
    #[serde(default)]
    pub wage_is_approximate: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferMarket {
    pub players: Vec<MarketPlayer>,
}

impl fmt::Display for TransferMarket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.players.is_empty() {
            return write!(
                f,
                "## Transfer Market\n\nNo players found matching criteria."
            );
        }
        write!(
            f,
            "## Transfer Market ({} players)\n\n| ID | Name | Pos | Age | OVR | Team | Listed | Wage |\n|----|------|-----|-----|-----|------|--------|------|\n",
            self.players.len()
        )?;
        for p in self.players.iter().take(LISTED_IN_TEXT) {
            let listed = if p.transfer_listed {
                "T"
            } else if p.loan_listed {
                "L"
            } else {
                "-"
            };
            let ovr = p.ovr.map_or_else(|| "?".to_string(), |ovr| ovr.to_string());
            let wage = match (p.wage, p.wage_is_approximate) {
                (Some(wage), true) => format!("~{wage}"),
                (Some(wage), false) => wage.to_string(),
                (None, _) => "?".to_string(),
            };
            writeln!(
                f,
                "| {} | {} | {} | {} | {} | {} | {} | {} |",
                p.id,
                p.name,
                p.position,
                p.age,
                ovr,
                p.team.as_deref().unwrap_or("Free"),
                listed,
                wage,
            )?;
        }
        if self.players.len() > LISTED_IN_TEXT {
            write!(
                f,
                "\n... and {} more. Use filters to narrow results.",
                self.players.len() - LISTED_IN_TEXT
            )?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreeAgentOffered {
    pub weekly_wage: u32,
    pub contract_years: u32,
    pub outcome: String,
}

impl fmt::Display for FreeAgentOffered {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "## Free Agent Offer\n\n**Wage**: {}/wk × {}yr\n**Outcome**: {}",
            self.weekly_wage, self.contract_years, self.outcome
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreeAgentPreview {
    pub weekly_wage: u32,
    /// What he would ask of the club a week, or the foot of the range it falls in when the club does
    /// not know him.
    #[serde(default)]
    pub expected_weekly_wage: u32,
    /// The top of that range; `None` when the figure is exact.
    #[serde(default)]
    pub expected_weekly_wage_to: Option<u32>,
    pub current_weekly_wage_spend: i64,
    pub projected_weekly_wage_spend: i64,
    pub annual_wage_budget: i64,
    pub annual_soft_cap: i64,
    pub current_cash_runway_weeks: Option<i64>,
    pub projected_cash_runway_weeks: Option<i64>,
    pub currently_over_budget: bool,
    pub policy_allows: bool,
}

impl fmt::Display for FreeAgentPreview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let weeks = |weeks: Option<i64>| weeks.map_or_else(|| "N/A".to_string(), |w| w.to_string());
        write!(
            f,
            "## Free Agent Preview\n\n| Field | Value |\n|-------|-------|\n| Weekly Wage Offered | {}/wk |\n| Expected Weekly Wage | {}/wk |\n| Current Weekly Wage Bill | {} |\n| Projected Weekly Wage Bill | {} |\n| Annual Wage Budget | {} |\n| Annual Soft Cap | {} |\n| Cash Runway (weeks) | {} → {} |\n| Currently Over Budget | {} |\n| Policy Allows | {} |\n\nThis is a preview — no offer was made.",
            self.weekly_wage,
            figure_or_range(
                self.expected_weekly_wage.into(),
                self.expected_weekly_wage_to.map(i64::from)
            ),
            self.current_weekly_wage_spend,
            self.projected_weekly_wage_spend,
            self.annual_wage_budget,
            self.annual_soft_cap,
            weeks(self.current_cash_runway_weeks),
            weeks(self.projected_cash_runway_weeks),
            yes_no(self.currently_over_budget),
            yes_no(self.policy_allows),
        )
    }
}

tool_results!(
    TransferListingToggled,
    LoanListingToggled,
    BidMade,
    BidPreview,
    OfferAnswered,
    CounterOffered,
    TransferMarket,
    FreeAgentOffered,
    FreeAgentPreview,
);
