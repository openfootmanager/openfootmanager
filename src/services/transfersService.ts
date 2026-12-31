import { invoke } from "@tauri-apps/api/core";

import type { GameStateData } from "../store/gameStore";
import { invokeForCareer } from "./careerInvoke";

export interface TransferNegotiationFeedbackData {
  mood: "calm" | "firm" | "tense" | "positive" | "guarded";
  headline_key: string;
  detail_key?: string | null;
  tension: number;
  patience: number;
  round: number;
  params?: Record<string, string>;
}

export interface TransferNegotiationResponseData {
  decision: "accepted" | "rejected" | "counter_offer";
  suggested_fee: number | null;
  is_terminal: boolean;
  registration_date?: string | null;
  feedback: TransferNegotiationFeedbackData;
  game: GameStateData;
}

export interface TransferBidProjectionData {
  projection: {
    transfer_budget_before: number;
    transfer_budget_after: number;
    finance_before: number;
    finance_after: number;
    annual_wage_bill_before: number;
    annual_wage_bill_after: number;
    annual_wage_budget: number;
    current_weekly_wage_spend: number;
    /**
     * This figure and the others the player's ask moves are the foot of a range when the club does
     * not know him, with the top in the `_to` beside them. No `_to` means the figure is exact.
     */
    projected_weekly_wage_spend: number;
    projected_weekly_wage_spend_to?: number;
    weekly_wage_budget: number;
    incoming_player_weekly_wage: number;
    incoming_player_weekly_wage_to?: number;
    projected_wage_budget_usage_pct: number;
    projected_wage_budget_usage_pct_to?: number;
    exceeds_transfer_budget: boolean;
    exceeds_finance: boolean;
    /** The board would refuse his standard wage at this club, the same verdict the bid is held to. */
    blocked_by_wage_policy: boolean;
    /** The board would refuse him only at the top of the range: the bid itself tells. */
    may_be_blocked_by_wage_policy?: boolean;
    /** Debit fires on this date (window closed → PendingRegistration). Absent when the deal would execute immediately. */
    pending_registration_date?: string | null;
  };
}

export interface LoanOfferResponseData {
  decision: "accepted" | "rejected" | "counter_offer";
  offer_id: string;
  suggested_wage_contribution_pct: number | null;
  suggested_end_date: string | null;
  suggested_buy_option_fee: number | null;
  is_terminal: boolean;
  game: GameStateData;
}

export async function makeTransferBid(
  playerId: string,
  fee: number,
): Promise<TransferNegotiationResponseData> {
  return invokeForCareer<TransferNegotiationResponseData>("make_transfer_bid", {
    playerId,
    fee,
  });
}

export async function makeLoanOffer(
  playerId: string,
  endDate: string,
  wageContributionPct: number,
  buyOptionFee: number | null = null,
): Promise<LoanOfferResponseData> {
  return invokeForCareer<LoanOfferResponseData>("make_loan_offer", {
    playerId,
    endDate,
    wageContributionPct,
    buyOptionFee,
  });
}

export async function exerciseLoanBuyOption(playerId: string): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("exercise_loan_buy_option", {
    playerId,
  });
}

export async function respondToOffer(
  playerId: string,
  offerId: string,
  accept: boolean,
): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("respond_to_offer", {
    playerId,
    offerId,
    accept,
  });
}

export async function respondToLoanOffer(
  playerId: string,
  offerId: string,
  accept: boolean,
): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("respond_to_loan_offer", {
    playerId,
    offerId,
    accept,
  });
}

export async function counterLoanOffer(
  playerId: string,
  offerId: string,
  endDate: string,
  wageContributionPct: number,
  buyOptionFee: number | null = null,
): Promise<LoanOfferResponseData> {
  return invokeForCareer<LoanOfferResponseData>("counter_loan_offer", {
    playerId,
    offerId,
    endDate,
    wageContributionPct,
    buyOptionFee,
  });
}

export async function counterOffer(
  playerId: string,
  offerId: string,
  requestedFee: number,
): Promise<TransferNegotiationResponseData> {
  return invokeForCareer<TransferNegotiationResponseData>("counter_offer", {
    playerId,
    offerId,
    requestedFee,
  });
}

/** The user's negotiation over a player as the backend's own rule reads it. */
export interface BidNegotiationStatusData {
  /** The offer the next bid continues, or the broken-off talks; null when the next bid starts over. */
  offer_id: string | null;
  continues_talks: boolean;
  /** For broken-off talks: the day the owner will talk again (YYYY-MM-DD). */
  talks_resume_on?: string | null;
}

export async function getBidNegotiationStatus(playerId: string): Promise<BidNegotiationStatusData> {
  return invoke<BidNegotiationStatusData>("get_bid_negotiation_status", { playerId });
}

/** What the other club showed when the talks over this offer were last left. */
export async function getResumedTransferFeedback(
  playerId: string,
  offerId: string,
): Promise<TransferNegotiationFeedbackData> {
  return invoke<TransferNegotiationFeedbackData>("get_resumed_transfer_feedback", {
    playerId,
    offerId,
  });
}

export async function previewTransferBidFinancialImpact(
  playerId: string,
  fee: number,
): Promise<TransferBidProjectionData> {
  return invoke<TransferBidProjectionData>("preview_transfer_bid_financial_impact", {
    playerId,
    fee,
  });
}

export async function toggleTransferList(playerId: string): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("toggle_transfer_list", {
    playerId,
  });
}

export async function toggleLoanList(playerId: string): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("toggle_loan_list", {
    playerId,
  });
}
