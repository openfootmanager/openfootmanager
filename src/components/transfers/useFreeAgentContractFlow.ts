import { useEffect, useState } from "react";

import {
  getRenewalStatusClassName,
  getRenewalStatusMessage,
  shouldDisableRenewalSubmit,
  type RenewalStatus,
} from "../playerProfile/PlayerProfile.renewal";
import type { GamePlayerData, GameStateData, TeamData } from "../../store/gameStore";
import {
  offerFreeAgentContract,
  previewFreeAgentContractImpact,
  type FreeAgentContractProjection,
  type FreeAgentContractResponseData,
} from "../../services/freeAgentService";
import type { FreeAgentOpeningOfferCommandResponse } from "../../store/generated/FreeAgentOpeningOfferCommandResponse";
import { MAX_CONTRACT_YEARS } from "../../store/generated/GameRules";
import type { VisibleExpectedWage } from "../../store/generated/VisibleExpectedWage";
import { resolveBackendError } from "../../utils/backendI18n";
import {
  baseAmountForInput,
  formatWholeMoneyInput,
  parseWholeMoneyInput,
  type PrefilledMoney,
  prefillMoney,
} from "../../lib/valueFormatting";
import { useFreeAgentOpeningOffer } from "./useFreeAgentOpeningOffer";

interface UseFreeAgentContractFlowArgs {
  gameState: GameStateData;
  onGameUpdate?: (game: GameStateData) => void;
}

interface UseFreeAgentContractFlowResult {
  freeAgentTarget: GamePlayerData | null;
  contractWage: string;
  setContractWage: (value: string) => void;
  /** What he would ask as far as the club can tell; null until the backend answers. */
  contractExpectedWage: VisibleExpectedWage | null;
  /** The wage the offer stands for in stored euros: what a projection, a submit or a summary uses. */
  offeredBaseWage: number | null;
  contractLength: string;
  setContractLength: (value: string) => void;
  contractStatus: RenewalStatus;
  contractError: string | null;
  contractFeedback: FreeAgentContractResponseData["feedback"];
  contractProjection: FreeAgentContractProjection | null;
  contractSubmitting: boolean;
  contractSubmitDisabled: boolean;
  contractStatusMessage: (t: TranslateFn) => string | null;
  contractStatusClassName: string;
  myTeam: TeamData | null;
  openFreeAgentContract: (player: GamePlayerData) => void;
  closeFreeAgentContract: () => void;
  submitFreeAgentContract: () => Promise<void>;
}

type TranslateFn = (key: string, options?: Record<string, string | number>) => string;

export function useFreeAgentContractFlow({
  gameState,
  onGameUpdate,
}: UseFreeAgentContractFlowArgs): UseFreeAgentContractFlowResult {
  const myTeam = gameState.teams.find((team) => team.id === gameState.manager.team_id) ?? null;
  // The id, not the player: read from the game state each render (see `useTransferBidFlow`).
  const [freeAgentTargetId, setFreeAgentTargetId] = useState<string | null>(null);
  const freeAgentTarget =
    freeAgentTargetId === null
      ? null
      : (gameState.players.find((player) => player.id === freeAgentTargetId) ?? null);
  const [contractWage, setContractWage] = useState("");
  const [contractWagePrefill, setContractWagePrefill] = useState<PrefilledMoney | null>(null);
  const [contractExpectedWage, setContractExpectedWage] = useState<VisibleExpectedWage | null>(
    null,
  );
  const [contractLength, setContractLength] = useState("");
  const [contractStatus, setContractStatus] = useState<RenewalStatus>("idle");
  const [contractError, setContractError] = useState<string | null>(null);
  const [contractFeedback, setContractFeedback] =
    useState<FreeAgentContractResponseData["feedback"]>(null);
  const [contractProjection, setContractProjection] = useState<FreeAgentContractProjection | null>(
    null,
  );
  const [contractSubmitting, setContractSubmitting] = useState(false);
  const [contractSessionStatus, setContractSessionStatus] =
    useState<FreeAgentContractResponseData["session_status"]>("idle");
  const [contractSuggestedWage, setContractSuggestedWage] = useState<number | null>(null);
  const [contractSuggestedYears, setContractSuggestedYears] = useState<number | null>(null);
  const [contractIsTerminal, setContractIsTerminal] = useState(false);

  // The field shows the chosen currency; the backend stores euros. An untouched prefill keeps the
  // stored wage exactly. Validity is judged on the stored amount, so a display figure that rounds
  // to nothing cannot be submitted as a wage.
  const offeredBaseWage = baseAmountForInput(
    contractWage,
    contractWagePrefill,
    parseWholeMoneyInput,
  );
  const offeredYears = Number(contractLength);
  const isContractWageValid = offeredBaseWage !== null && offeredBaseWage > 0;
  const isContractLengthValid =
    Number.isInteger(offeredYears) && offeredYears > 0 && offeredYears <= MAX_CONTRACT_YEARS;
  const contractViolatesSoftCap =
    isContractWageValid && contractProjection !== null && !contractProjection.policy_allows;

  useEffect(() => {
    if (!freeAgentTarget || offeredBaseWage === null || offeredBaseWage <= 0) {
      setContractProjection(null);
      return;
    }

    let cancelled = false;

    const loadProjection = async (): Promise<void> => {
      try {
        const result = await previewFreeAgentContractImpact(freeAgentTarget.id, offeredBaseWage);

        if (!cancelled) {
          setContractProjection(result.projection ?? null);
        }
      } catch {
        if (!cancelled) {
          setContractProjection(null);
        }
      }
    };

    void loadProjection();

    return () => {
      cancelled = true;
    };
  }, [freeAgentTarget, offeredBaseWage]);

  const applyOpeningOffer = (offer: FreeAgentOpeningOfferCommandResponse): void => {
    // Only a field still empty takes the offer: the manager may have typed while it loaded.
    const prefill = prefillMoney(offer.weekly_wage, formatWholeMoneyInput);
    setContractWage((typed) => typed || prefill.text);
    setContractWagePrefill(prefill);
    setContractExpectedWage(offer.expected_wage);
    setContractLength((typed) => typed || String(offer.contract_years));
  };
  const rejectOpeningOffer = (error: unknown): void => {
    setContractStatus("error");
    setContractError(resolveBackendError(error));
  };
  useFreeAgentOpeningOffer(freeAgentTargetId, applyOpeningOffer, rejectOpeningOffer);

  const openFreeAgentContract = (player: GamePlayerData): void => {
    setFreeAgentTargetId(player.id);
    setContractWage("");
    setContractWagePrefill(null);
    setContractExpectedWage(null);
    setContractLength("");
    setContractStatus("idle");
    setContractError(null);
    setContractFeedback(null);
    setContractProjection(null);
    setContractSessionStatus("idle");
    setContractSuggestedWage(null);
    setContractSuggestedYears(null);
    setContractIsTerminal(false);
  };

  const closeFreeAgentContract = (): void => {
    if (contractSubmitting) {
      return;
    }

    setFreeAgentTargetId(null);
    setContractWage("");
    setContractWagePrefill(null);
    setContractExpectedWage(null);
    setContractLength("");
    setContractStatus("idle");
    setContractError(null);
    setContractFeedback(null);
    setContractProjection(null);
    setContractSessionStatus("idle");
    setContractSuggestedWage(null);
    setContractSuggestedYears(null);
    setContractIsTerminal(false);
  };

  const submitFreeAgentContract = async (): Promise<void> => {
    if (
      !freeAgentTarget ||
      !isContractWageValid ||
      offeredBaseWage === null ||
      !isContractLengthValid
    ) {
      return;
    }

    setContractSubmitting(true);
    setContractStatus("idle");
    setContractError(null);

    try {
      const result = await offerFreeAgentContract(
        freeAgentTarget.id,
        offeredBaseWage,
        offeredYears,
      );

      onGameUpdate?.(result.game);
      setContractStatus(result.outcome);
      setContractFeedback(result.feedback ?? null);
      setContractSessionStatus(result.session_status);
      setContractSuggestedWage(result.suggested_wage);
      setContractSuggestedYears(result.suggested_years);
      setContractIsTerminal(result.is_terminal);

      if (result.outcome === "counter_offer") {
        if (result.suggested_wage !== null) {
          const prefill = prefillMoney(result.suggested_wage, formatWholeMoneyInput);
          setContractWage(prefill.text);
          setContractWagePrefill(prefill);
        }
        if (result.suggested_years !== null) {
          setContractLength(String(result.suggested_years));
        }
      }
    } catch (error) {
      setContractStatus("error");
      setContractError(resolveBackendError(error));
      setContractFeedback(null);
    } finally {
      setContractSubmitting(false);
    }
  };

  return {
    freeAgentTarget,
    contractWage,
    setContractWage,
    contractExpectedWage,
    offeredBaseWage,
    contractLength,
    setContractLength,
    contractStatus,
    contractError,
    contractFeedback,
    contractProjection,
    contractSubmitting,
    contractSubmitDisabled: shouldDisableRenewalSubmit({
      renewalSubmitting: contractSubmitting,
      renewalIsTerminal: contractIsTerminal,
      isRenewalWageValid: isContractWageValid,
      isRenewalLengthValid: isContractLengthValid,
      renewalViolatesSoftCap: contractViolatesSoftCap,
    }),
    contractStatusMessage: (t: TranslateFn) =>
      getRenewalStatusMessage(
        {
          renewalSessionStatus: contractSessionStatus,
          renewalStatus: contractStatus,
          renewalSuggestedWage: contractSuggestedWage,
          renewalSuggestedYears: contractSuggestedYears,
          renewalError: contractError,
        },
        t,
      ),
    contractStatusClassName: getRenewalStatusClassName(contractStatus),
    myTeam,
    openFreeAgentContract,
    closeFreeAgentContract,
    submitFreeAgentContract,
  };
}
