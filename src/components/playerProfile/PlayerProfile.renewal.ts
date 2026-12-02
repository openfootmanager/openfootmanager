import type { NegotiationFeedbackPanelData } from "../NegotiationFeedbackPanel";
import { formatExactMoney } from "../../lib/helpers";
import type { GamePlayerData } from "../../store/gameStore";

export type { RenewalProjection } from "../../services/contractService";
import type { RenewalProjection } from "../../services/contractService";

export type NegotiationFeedbackData = NegotiationFeedbackPanelData;

export interface RenewalResponseData {
  outcome: "accepted" | "rejected" | "counter_offer";
  game: import("../../store/gameStore").GameStateData;
  suggested_wage: number | null;
  suggested_years: number | null;
  session_status: "idle" | "open" | "agreed" | "blocked" | "stalled";
  is_terminal: boolean;
  cooled_off?: boolean;
  feedback?: NegotiationFeedbackData | null;
}

export interface RenewalProjectionData {
  projection: RenewalProjection;
}

export interface DelegatedRenewalCaseData {
  player_id: string;
  status: "successful" | "failed" | "stalled";
  note: string;
  note_key?: string;
  note_params?: Record<string, string>;
}

export interface DelegatedRenewalResponseData {
  game: import("../../store/gameStore").GameStateData;
  report: {
    success_count: number;
    failure_count: number;
    stalled_count: number;
    cases: DelegatedRenewalCaseData[];
  };
}

export type RenewalStatus =
  | "idle"
  | "accepted"
  | "rejected"
  | "counter_offer"
  | "blocked"
  | "error";

type TranslateFn = (key: string, options?: Record<string, string | number>) => string;

interface RenewalStatusMessageContext {
  renewalSessionStatus: RenewalResponseData["session_status"];
  renewalStatus: RenewalStatus;
  renewalSuggestedWage: number | null;
  renewalSuggestedYears: number | null;
  renewalError: string | null;
}

interface RenewalSubmitState {
  renewalSubmitting: boolean;
  renewalIsTerminal: boolean;
  isRenewalWageValid: boolean;
  isRenewalLengthValid: boolean;
  renewalViolatesSoftCap: boolean;
}

export function getRenewalStatusMessage(
  context: RenewalStatusMessageContext,
  translate: TranslateFn,
): string | null {
  if (context.renewalSessionStatus === "blocked" || context.renewalStatus === "blocked") {
    return translate("playerProfile.renewalBlocked");
  }

  if (context.renewalStatus === "accepted") {
    return translate("playerProfile.renewalAccepted");
  }

  if (context.renewalStatus === "rejected") {
    return translate("playerProfile.renewalRejected");
  }

  if (
    context.renewalStatus === "counter_offer" &&
    context.renewalSuggestedWage !== null &&
    context.renewalSuggestedYears !== null
  ) {
    return translate("playerProfile.renewalCounter", {
      wage: formatExactMoney(context.renewalSuggestedWage),
      years: context.renewalSuggestedYears,
    });
  }

  return context.renewalError;
}

export function getRenewalStatusClassName(renewalStatus: RenewalStatus): string {
  if (renewalStatus === "accepted") {
    return "text-positive";
  }

  if (renewalStatus === "rejected" || renewalStatus === "error") {
    return "text-danger";
  }

  if (renewalStatus === "counter_offer") {
    return "text-warning";
  }

  return "text-fg-muted";
}

export function shouldDisableRenewalSubmit(state: RenewalSubmitState): boolean {
  return (
    state.renewalSubmitting ||
    state.renewalIsTerminal ||
    !state.isRenewalWageValid ||
    !state.isRenewalLengthValid ||
    state.renewalViolatesSoftCap
  );
}

/**
 * Whether the manager is barred from renewing with this player today: his renewal state is
 * `Blocked` and the block either has no end date or ends on or after today (compared as days).
 */
export function hasActiveManagerRenewalBlock(player: GamePlayerData, today: string): boolean {
  const renewalState = player.morale_core?.renewal_state;
  const blockedUntil = renewalState?.manager_blocked_until;

  return (
    renewalState?.status === "Blocked" &&
    (!blockedUntil || blockedUntil.slice(0, 10) >= today.slice(0, 10))
  );
}
