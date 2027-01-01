import { useState } from "react";
import type { GamePlayerData, GameStateData } from "../../store/gameStore";
import { getErrorMessage, resolveTranslatedErrorMessage } from "../../utils/errorMessage";
import { makeLoanOffer, type LoanOfferResponseData } from "../../services/transfersService";
import {
  buildLoanPeriodOptions,
  formatTransferFeeInput,
  getDefaultLoanPeriodId,
  getLoanPeriodIdForEndDate,
  type LoanPeriodOptionId,
  parseTransferFeeInput,
} from "./TransfersTab.helpers";
import { baseAmountForInput, type PrefilledMoney, prefillMoney } from "../../lib/valueFormatting";
interface Input {
  gameState: GameStateData;
  loanRegistrationDate: string;
  onGameUpdate: ((game: GameStateData) => void) | undefined;
  transferWindowBlocksRegistration: boolean;
}
export function useLoanOfferFlow({
  gameState,
  loanRegistrationDate,
  onGameUpdate,
  transferWindowBlocksRegistration,
}: Input) {
  const loanDates = (latestEnd: string | null | undefined) => ({
    today: loanRegistrationDate,
    latestEnd,
    seasonEnd: gameState.season_context.season_loan_end,
    seasonEndsInDecember: gameState.season_context.season_ends_in_december,
  });
  // The id, not the player: read from the game state each render, so the dialog sees the player
  // as the game now has him rather than as he was when it opened.
  const [loanTargetId, setLoanTargetId] = useState<string | null>(null);
  const loanTarget =
    loanTargetId === null
      ? null
      : (gameState.players.find((player) => player.id === loanTargetId) ?? null);
  const [loanPeriodId, setLoanPeriodId] = useState<LoanPeriodOptionId | "">(
    getDefaultLoanPeriodId(loanDates(null)),
  );
  const [loanWageContributionPct, setLoanWageContributionPct] = useState(100);
  const [loanBuyOptionEnabled, setLoanBuyOptionEnabled] = useState(false);
  const [loanBuyOptionFee, setLoanBuyOptionFee] = useState("");
  const [loanBuyOptionPrefill, setLoanBuyOptionPrefill] = useState<PrefilledMoney | null>(null);
  const [loanLoading, setLoanLoading] = useState(false);
  const [loanError, setLoanError] = useState<string | null>(null);
  const [loanResult, setLoanResult] = useState<LoanOfferResponseData["decision"] | "error" | null>(
    null,
  );
  const [loanSuggestedTerms, setLoanSuggestedTerms] = useState<{
    wageContributionPct: number;
    endDate: string;
    buyOptionFee?: number | null;
  } | null>(null);
  const openLoanOffer = (player: GamePlayerData) => {
    setLoanTargetId(player.id);
    setLoanPeriodId(getDefaultLoanPeriodId(loanDates(player.latest_loan_end)));
    setLoanWageContributionPct(100);
    setLoanBuyOptionEnabled(false);
    setLoanBuyOptionFee("");
    setLoanBuyOptionPrefill(null);
    setLoanError(null);
    setLoanResult(null);
    setLoanSuggestedTerms(null);
  };
  const closeLoanOffer = () => {
    setLoanTargetId(null);
    setLoanPeriodId(getDefaultLoanPeriodId(loanDates(null)));
    setLoanWageContributionPct(100);
    setLoanBuyOptionEnabled(false);
    setLoanBuyOptionFee("");
    setLoanBuyOptionPrefill(null);
    setLoanError(null);
    setLoanResult(null);
    setLoanSuggestedTerms(null);
  };
  const handleMakeLoanOffer = async () => {
    if (!loanTarget || !selectedLoanPeriodOption) return;

    setLoanLoading(true);
    setLoanError(null);
    setLoanResult(null);
    setLoanSuggestedTerms(null);

    try {
      // The dialog shows the chosen currency; the backend stores euros.
      const requestedBuyOptionFee = loanBuyOptionEnabled
        ? baseAmountForInput(loanBuyOptionFee, loanBuyOptionPrefill, parseTransferFeeInput)
        : null;
      const response = await makeLoanOffer(
        loanTarget.id,
        selectedLoanPeriodOption.endDate,
        Math.max(0, Math.min(100, Math.round(loanWageContributionPct))),
        requestedBuyOptionFee,
      );
      setLoanResult(response.decision);
      if (response.decision === "counter_offer") {
        setLoanSuggestedTerms({
          wageContributionPct: response.suggested_wage_contribution_pct ?? loanWageContributionPct,
          endDate: response.suggested_end_date ?? selectedLoanPeriodOption.endDate,
          buyOptionFee: response.suggested_buy_option_fee,
        });
        if (response.suggested_wage_contribution_pct !== null) {
          setLoanWageContributionPct(
            Math.max(0, Math.min(100, Math.round(response.suggested_wage_contribution_pct))),
          );
        }
        if (response.suggested_end_date) {
          setLoanPeriodId(
            getLoanPeriodIdForEndDate(
              loanDates(loanTarget.latest_loan_end),
              response.suggested_end_date,
            ),
          );
        }
        if (response.suggested_buy_option_fee !== null) {
          setLoanBuyOptionEnabled(true);
          const prefill = prefillMoney(response.suggested_buy_option_fee, formatTransferFeeInput);
          setLoanBuyOptionFee(prefill.text);
          setLoanBuyOptionPrefill(prefill);
        } else {
          setLoanBuyOptionEnabled(false);
          setLoanBuyOptionFee("");
          setLoanBuyOptionPrefill(null);
        }
      }
      if (onGameUpdate) onGameUpdate(response.game);
    } catch (err: unknown) {
      setLoanResult("error");
      setLoanError(resolveTranslatedErrorMessage(getErrorMessage(err)));
    } finally {
      setLoanLoading(false);
    }
  };
  const parsedLoanBuyOptionFee = loanBuyOptionEnabled
    ? parseTransferFeeInput(loanBuyOptionFee)
    : null;
  const loanPeriodOptions = loanTarget
    ? buildLoanPeriodOptions(loanDates(loanTarget.latest_loan_end))
    : [];
  const selectedLoanPeriodOption =
    loanPeriodOptions.find((option) => option.id === loanPeriodId && !option.disabled) ?? null;
  const loanSubmitDisabled =
    loanLoading ||
    !selectedLoanPeriodOption ||
    loanResult === "accepted" ||
    transferWindowBlocksRegistration ||
    (loanBuyOptionEnabled && (parsedLoanBuyOptionFee === null || parsedLoanBuyOptionFee <= 0));
  return {
    loanTarget,
    loanPeriodId,
    setLoanPeriodId,
    loanWageContributionPct,
    setLoanWageContributionPct,
    loanBuyOptionEnabled,
    setLoanBuyOptionEnabled,
    loanBuyOptionFee,
    setLoanBuyOptionFee,
    loanLoading,
    loanError,
    loanResult,
    loanSuggestedTerms,
    openLoanOffer,
    closeLoanOffer,
    handleMakeLoanOffer,
    loanPeriodOptions,
    selectedLoanPeriodOption,
    loanSubmitDisabled,
  };
}
