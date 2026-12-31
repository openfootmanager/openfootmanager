import { invoke } from "@tauri-apps/api/core";

import type { NegotiationFeedbackPanelData } from "../components/NegotiationFeedbackPanel";
import type { GameStateData } from "../store/gameStore";
import { invokeForCareer } from "./careerInvoke";

export interface FreeAgentContractProjection {
  current_annual_wage_bill: number;
  projected_annual_wage_bill: number;
  annual_wage_budget: number;
  annual_soft_cap: number;
  current_weekly_wage_spend: number;
  projected_weekly_wage_spend: number;
  current_cash_runway_weeks: number | null;
  projected_cash_runway_weeks: number | null;
  currently_over_budget: boolean;
  policy_allows: boolean;
}

export interface FreeAgentContractResponseData {
  outcome: "accepted" | "rejected" | "counter_offer";
  game: GameStateData;
  suggested_wage: number | null;
  suggested_years: number | null;
  session_status: "idle" | "open" | "agreed" | "blocked" | "stalled";
  is_terminal: boolean;
  cooled_off?: boolean;
  feedback?: NegotiationFeedbackPanelData | null;
}

/**
 * What a player would ask a week, as far as the club can tell
 * (`ofm_core::player_knowledge::VisibleExpectedWage`): the figure, or a range with its top in `to`.
 */
export interface VisibleExpectedWage {
  from: number;
  to: number | null;
}

/** The terms the backend opens free-agent talks with, and the wage they were chosen from. */
export interface FreeAgentOpeningOffer {
  weekly_wage: number;
  contract_years: number;
  expected_wage: VisibleExpectedWage;
}

export interface FreeAgentContractProjectionResponseData {
  projection: FreeAgentContractProjection;
}

export async function offerFreeAgentContract(
  playerId: string,
  weeklyWage: number,
  contractYears: number,
): Promise<FreeAgentContractResponseData> {
  return invokeForCareer<FreeAgentContractResponseData>("offer_free_agent_contract", {
    playerId,
    weeklyWage,
    contractYears,
  });
}

export async function previewFreeAgentContractImpact(
  playerId: string,
  weeklyWage: number,
): Promise<FreeAgentContractProjectionResponseData> {
  return invoke<FreeAgentContractProjectionResponseData>("preview_free_agent_contract_impact", {
    playerId,
    weeklyWage,
  });
}

export async function getFreeAgentOpeningOffer(playerId: string): Promise<FreeAgentOpeningOffer> {
  return invoke<FreeAgentOpeningOffer>("get_free_agent_opening_offer", { playerId });
}
