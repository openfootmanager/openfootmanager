import { invoke } from "@tauri-apps/api/core";

import type { EnvelopeReallocationCommandResponse } from "../store/generated/EnvelopeReallocationCommandResponse";
import type { GameStateData } from "../store/gameStore";
import { invokeForCareer } from "./careerInvoke";

export type FinanceHealthLevelData = "stable" | "watch" | "warning" | "critical";

interface BackendTeamFinanceSnapshotData {
  committed_transfer_fees: number;
  available_transfer_budget: number;
  annual_wage_bill: number;
  weekly_wage_spend: number;
  weekly_player_wages: number | null;
  weekly_wage_budget: number;
  weekly_recurring_income: number;
  weekly_sponsor_income: number;
  projected_weekly_net: number;
  cash_runway_weeks: number | null;
  wage_budget_usage_percent: number;
  currently_in_debt: boolean;
  currently_over_budget: boolean;
  wage_budget_status: FinanceHealthLevelData;
  runway_status: FinanceHealthLevelData;
  overall_status: FinanceHealthLevelData;
  marketing_campaign_cooldown_days_remaining: number;
  cash_flow: BackendWeeklyCashFlowData[];
}

/** One week of a club's money in and out, summed by the backend from its cash journal. */
interface BackendWeeklyCashFlowData {
  week_start: string;
  income: number;
  expenses: number;
}

interface BackendBoardSupportPreviewData {
  support_amount: number;
  transfer_budget_reduction: number;
  satisfaction_penalty: number;
}

interface BackendSponsorPitchPreviewData {
  sponsor_name: string;
  weekly_amount: number;
  duration_weeks: number;
}

interface BackendMarketingCampaignPreviewData {
  gross_revenue: number;
  campaign_cost: number;
  net_income: number;
  cooldown_days: number;
}

interface BackendFacilityUpgradePreviewData {
  facility: string;
  next_cost: number;
  can_afford: boolean;
  block_reason: string | null;
}

interface BackendEnvelopeReallocationPreviewData {
  wage_delta_weekly: number;
  transfer_delta: number;
  next_wage_budget: number;
  next_transfer_budget: number;
  allowed: boolean;
  block_reason: string | null;
}

interface BackendFinanceActionPreviewsData {
  facility_upgrades?: BackendFacilityUpgradePreviewData[];
  board_support?: BackendBoardSupportPreviewData | null;
  sponsor_pitch?: BackendSponsorPitchPreviewData | null;
  sponsor_pitch_refusal?: string | null;
  marketing_campaign?: BackendMarketingCampaignPreviewData | null;
  raise_wage?: BackendEnvelopeReallocationPreviewData;
  raise_transfer?: BackendEnvelopeReallocationPreviewData;
}

export interface BackendFinanceSnapshotResponseData {
  snapshot: BackendTeamFinanceSnapshotData;
  previews?: BackendFinanceActionPreviewsData | null;
}

export interface TeamFinanceSnapshotData {
  committedTransferFees: number;
  availableTransferBudget: number;
  annualWageBill: number;
  weeklyWageSpend: number;
  weeklyPlayerWages?: number | null;
  weeklyWageBudget: number;
  weeklyRecurringIncome: number;
  weeklySponsorIncome: number;
  projectedWeeklyNet: number;
  cashRunwayWeeks: number | null;
  wageBudgetUsagePercent: number;
  currentlyInDebt: boolean;
  currentlyOverBudget: boolean;
  wageBudgetStatus: FinanceHealthLevelData;
  runwayStatus: FinanceHealthLevelData;
  overallStatus: FinanceHealthLevelData;
  marketingCampaignCooldownDaysRemaining: number;
  /** The club's latest weeks of cash flow, oldest first, from the backend's cash journal. */
  cashFlow: WeeklyCashFlowData[];
}

export interface WeeklyCashFlowData {
  /** The Monday the week starts on, `YYYY-MM-DD`. */
  weekStart: string;
  income: number;
  /** Money out, as a positive number. */
  expenses: number;
}

export interface BoardSupportPreviewData {
  supportAmount: number;
  transferBudgetReduction: number;
  satisfactionPenalty: number;
}

export interface SponsorPitchPreviewData {
  sponsorName: string;
  weeklyAmount: number;
  durationWeeks: number;
}

export interface MarketingCampaignPreviewData {
  grossRevenue: number;
  campaignCost: number;
  netIncome: number;
  cooldownDays: number;
}

export interface FacilityUpgradePreviewData {
  /** The id `upgrade_facility` takes: `Training`, `Medical` or `Scouting`. */
  facility: string;
  nextCost: number;
  canAfford: boolean;
  /** A `be.error.finance.*` key when the club's finances forbid any upgrade. */
  blockReason: string | null;
}

export interface EnvelopeReallocationPreviewData {
  wageDeltaWeekly: number;
  transferDelta: number;
  nextWageBudget: number;
  nextTransferBudget: number;
  allowed: boolean;
  blockReason: string | null;
}

export interface FinanceRecoveryPreviewsData {
  facilityUpgrades: FacilityUpgradePreviewData[];
  boardSupport: BoardSupportPreviewData | null;
  sponsorPitch: SponsorPitchPreviewData | null;
  /** The backend error key a pitch would be refused with; null when it may go ahead. */
  sponsorPitchRefusal: string | null;
  marketingCampaign: MarketingCampaignPreviewData | null;
  raiseWage: EnvelopeReallocationPreviewData | null;
  raiseTransfer: EnvelopeReallocationPreviewData | null;
}

export interface FinanceSnapshotData {
  snapshot: TeamFinanceSnapshotData;
  previews: FinanceRecoveryPreviewsData;
}

function mapSnapshot(snapshot: BackendTeamFinanceSnapshotData): TeamFinanceSnapshotData {
  return {
    committedTransferFees: snapshot.committed_transfer_fees,
    availableTransferBudget: snapshot.available_transfer_budget,
    annualWageBill: snapshot.annual_wage_bill,
    weeklyWageSpend: snapshot.weekly_wage_spend,
    weeklyPlayerWages: snapshot.weekly_player_wages,
    weeklyWageBudget: snapshot.weekly_wage_budget,
    weeklyRecurringIncome: snapshot.weekly_recurring_income,
    weeklySponsorIncome: snapshot.weekly_sponsor_income,
    projectedWeeklyNet: snapshot.projected_weekly_net,
    cashRunwayWeeks: snapshot.cash_runway_weeks,
    wageBudgetUsagePercent: snapshot.wage_budget_usage_percent,
    currentlyInDebt: snapshot.currently_in_debt,
    currentlyOverBudget: snapshot.currently_over_budget,
    wageBudgetStatus: snapshot.wage_budget_status,
    runwayStatus: snapshot.runway_status,
    overallStatus: snapshot.overall_status,
    marketingCampaignCooldownDaysRemaining: snapshot.marketing_campaign_cooldown_days_remaining,
    cashFlow: snapshot.cash_flow.map((week) => ({
      weekStart: week.week_start,
      income: week.income,
      expenses: week.expenses,
    })),
  };
}

function mapEnvelopePreview(
  preview?: BackendEnvelopeReallocationPreviewData,
): EnvelopeReallocationPreviewData | null {
  if (!preview) return null;
  return {
    wageDeltaWeekly: preview.wage_delta_weekly,
    transferDelta: preview.transfer_delta,
    nextWageBudget: preview.next_wage_budget,
    nextTransferBudget: preview.next_transfer_budget,
    allowed: preview.allowed,
    blockReason: preview.block_reason,
  };
}

function mapPreviews(
  previews?: BackendFinanceActionPreviewsData | null,
): FinanceRecoveryPreviewsData {
  return {
    facilityUpgrades: (previews?.facility_upgrades ?? []).map((upgrade) => ({
      facility: upgrade.facility,
      nextCost: upgrade.next_cost,
      canAfford: upgrade.can_afford,
      blockReason: upgrade.block_reason,
    })),
    boardSupport: previews?.board_support
      ? {
          supportAmount: previews.board_support.support_amount,
          transferBudgetReduction: previews.board_support.transfer_budget_reduction,
          satisfactionPenalty: previews.board_support.satisfaction_penalty,
        }
      : null,
    sponsorPitch: previews?.sponsor_pitch
      ? {
          sponsorName: previews.sponsor_pitch.sponsor_name,
          weeklyAmount: previews.sponsor_pitch.weekly_amount,
          durationWeeks: previews.sponsor_pitch.duration_weeks,
        }
      : null,
    sponsorPitchRefusal: previews?.sponsor_pitch_refusal ?? null,
    marketingCampaign: previews?.marketing_campaign
      ? {
          grossRevenue: previews.marketing_campaign.gross_revenue,
          campaignCost: previews.marketing_campaign.campaign_cost,
          netIncome: previews.marketing_campaign.net_income,
          cooldownDays: previews.marketing_campaign.cooldown_days,
        }
      : null,
    raiseWage: mapEnvelopePreview(previews?.raise_wage),
    raiseTransfer: mapEnvelopePreview(previews?.raise_transfer),
  };
}

export async function getFinanceSnapshot(teamId?: string): Promise<FinanceSnapshotData> {
  const response = await invoke<BackendFinanceSnapshotResponseData>("get_finance_snapshot", {
    teamId: teamId ?? null,
  });

  return {
    snapshot: mapSnapshot(response.snapshot),
    previews: mapPreviews(response.previews),
  };
}

export type EnvelopeReallocationResponseData = Omit<EnvelopeReallocationCommandResponse, "game"> & {
  game: GameStateData;
};

export async function reallocateBoardEnvelopes(
  wageDeltaWeekly: number,
): Promise<EnvelopeReallocationResponseData> {
  return invokeForCareer<EnvelopeReallocationResponseData>("reallocate_board_envelopes", {
    wageDeltaWeekly,
  });
}
