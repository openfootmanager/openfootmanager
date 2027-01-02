import { useState } from "react";
import type { GamePlayerData, GameStateData, LoanOfferData } from "../../store/gameStore";
import { getErrorMessage, resolveTranslatedErrorMessage } from "../../utils/errorMessage";
import { counterLoanOffer, type LoanOfferResponseData } from "../../services/transfersService";
import {
  buildLoanPeriodOptions,
  formatTransferFeeInput,
  getDefaultLoanPeriodId,
  getLoanPeriodIdForEndDate,
  type LoanPeriodOptionId,
  parseTransferFeeInput,
} from "./TransfersTab.helpers";
import { baseAmountForInput, type PrefilledMoney, prefillMoney } from "../../lib/valueFormatting";
import type { LoanCounterTarget } from "./TransfersTab.types";
interface Input {
  loanRegistrationDate: string;
  /** The backend's end date for a season-long loan. */
  seasonLoanEnd: string | null | undefined;
  /** The backend's answer whether that season is over by the new year. */
  seasonOverByNewYear: boolean;
  onGameUpdate: ((game: GameStateData) => void) | undefined;
  transferWindowBlocksRegistration: boolean;
}
export function useLoanCounterFlow({
  loanRegistrationDate,
  seasonLoanEnd,
  seasonOverByNewYear,
  onGameUpdate,
  transferWindowBlocksRegistration,
}: Input) {
  const loanDates = (latestEnd: string | null | undefined) => ({
    today: loanRegistrationDate,
    latestEnd,
    seasonEnd: seasonLoanEnd,
    seasonOverByNewYear,
  });
  const [loanCounterTarget, setLoanCounterTarget] = useState<LoanCounterTarget | null>(null);
  const [loanCounterPeriodId, setLoanCounterPeriodId] = useState<LoanPeriodOptionId | "">(
    getDefaultLoanPeriodId(loanDates(null)),
  );
  const [loanCounterWageContributionPct, setLoanCounterWageContributionPct] = useState(100);
  const [loanCounterBuyOptionEnabled, setLoanCounterBuyOptionEnabled] = useState(false);
  const [loanCounterBuyOptionFee, setLoanCounterBuyOptionFee] = useState("");
  const [loanCounterBuyOptionPrefill, setLoanCounterBuyOptionPrefill] =
    useState<PrefilledMoney | null>(null);
  const [loanCounterLoading, setLoanCounterLoading] = useState(false);
  const [loanCounterError, setLoanCounterError] = useState<string | null>(null);
  const [loanCounterResult, setLoanCounterResult] = useState<
    LoanOfferResponseData["decision"] | "error" | null
  >(null);
  const [loanCounterSuggestedTerms, setLoanCounterSuggestedTerms] = useState<{
    wageContributionPct: number;
    endDate: string;
    buyOptionFee?: number | null;
  } | null>(null);
  const openLoanCounterOffer = (player: GamePlayerData, offer: LoanOfferData) => {
    setLoanCounterTarget({ player, offer });
    setLoanCounterPeriodId(
      getLoanPeriodIdForEndDate(
        loanDates(player.latest_loan_end),
        offer.suggested_end_date ?? offer.end_date,
      ),
    );
    setLoanCounterWageContributionPct(
      Math.min(
        100,
        Math.max(
          offer.suggested_wage_contribution_pct ?? offer.wage_contribution_pct,
          offer.wage_contribution_pct,
        ),
      ),
    );
    const buyOptionFee = offer.suggested_buy_option_fee ?? offer.buy_option_fee ?? null;
    setLoanCounterBuyOptionEnabled(Boolean(buyOptionFee));
    if (buyOptionFee) {
      const prefill = prefillMoney(buyOptionFee, formatTransferFeeInput);
      setLoanCounterBuyOptionFee(prefill.text);
      setLoanCounterBuyOptionPrefill(prefill);
    } else {
      setLoanCounterBuyOptionFee("");
      setLoanCounterBuyOptionPrefill(null);
    }
    setLoanCounterError(null);
    setLoanCounterResult(null);
    setLoanCounterSuggestedTerms(null);
  };
  const closeLoanCounterOffer = () => {
    setLoanCounterTarget(null);
    setLoanCounterPeriodId(getDefaultLoanPeriodId(loanDates(null)));
    setLoanCounterWageContributionPct(100);
    setLoanCounterBuyOptionEnabled(false);
    setLoanCounterBuyOptionFee("");
    setLoanCounterBuyOptionPrefill(null);
    setLoanCounterError(null);
    setLoanCounterResult(null);
    setLoanCounterSuggestedTerms(null);
  };
  const handleCounterLoanOffer = async () => {
    if (!loanCounterTarget || !selectedLoanCounterPeriodOption) return;

    setLoanCounterLoading(true);
    setLoanCounterError(null);
    setLoanCounterResult(null);
    setLoanCounterSuggestedTerms(null);

    try {
      // The dialog shows the chosen currency; the backend stores euros.
      const requestedBuyOptionFee = loanCounterBuyOptionEnabled
        ? baseAmountForInput(
            loanCounterBuyOptionFee,
            loanCounterBuyOptionPrefill,
            parseTransferFeeInput,
          )
        : null;
      const response = await counterLoanOffer(
        loanCounterTarget.player.id,
        loanCounterTarget.offer.id,
        selectedLoanCounterPeriodOption.endDate,
        Math.max(0, Math.min(100, Math.round(loanCounterWageContributionPct))),
        requestedBuyOptionFee,
      );
      setLoanCounterResult(response.decision);
      if (response.decision === "counter_offer") {
        setLoanCounterSuggestedTerms({
          wageContributionPct:
            response.suggested_wage_contribution_pct ?? loanCounterWageContributionPct,
          endDate: response.suggested_end_date ?? selectedLoanCounterPeriodOption.endDate,
          buyOptionFee: response.suggested_buy_option_fee,
        });
        if (response.suggested_wage_contribution_pct !== null) {
          setLoanCounterWageContributionPct(response.suggested_wage_contribution_pct);
        }
        if (response.suggested_end_date) {
          setLoanCounterPeriodId(
            getLoanPeriodIdForEndDate(
              loanDates(loanCounterTarget.player.latest_loan_end),
              response.suggested_end_date,
            ),
          );
        }
        if (response.suggested_buy_option_fee) {
          setLoanCounterBuyOptionEnabled(true);
          const prefill = prefillMoney(response.suggested_buy_option_fee, formatTransferFeeInput);
          setLoanCounterBuyOptionFee(prefill.text);
          setLoanCounterBuyOptionPrefill(prefill);
        }
      }
      if (onGameUpdate) onGameUpdate(response.game);
    } catch (err: unknown) {
      setLoanCounterResult("error");
      setLoanCounterError(resolveTranslatedErrorMessage(getErrorMessage(err)));
    } finally {
      setLoanCounterLoading(false);
    }
  };
  const parsedLoanCounterBuyOptionFee = loanCounterBuyOptionEnabled
    ? parseTransferFeeInput(loanCounterBuyOptionFee)
    : null;
  const loanCounterReferenceEndDate =
    loanCounterSuggestedTerms?.endDate ??
    loanCounterTarget?.offer.suggested_end_date ??
    loanCounterTarget?.offer.end_date ??
    null;
  const loanCounterPeriodOptions = loanCounterTarget
    ? buildLoanPeriodOptions(
        loanDates(loanCounterTarget.player.latest_loan_end),
        loanCounterReferenceEndDate,
      )
    : [];
  const selectedLoanCounterPeriodOption =
    loanCounterPeriodOptions.find(
      (option) => option.id === loanCounterPeriodId && !option.disabled,
    ) ?? null;
  const loanCounterSubmitDisabled =
    loanCounterLoading ||
    !selectedLoanCounterPeriodOption ||
    loanCounterResult === "accepted" ||
    transferWindowBlocksRegistration ||
    (loanCounterBuyOptionEnabled &&
      (parsedLoanCounterBuyOptionFee === null || parsedLoanCounterBuyOptionFee <= 0));
  return {
    loanCounterTarget,
    loanCounterPeriodId,
    setLoanCounterPeriodId,
    loanCounterWageContributionPct,
    setLoanCounterWageContributionPct,
    loanCounterBuyOptionEnabled,
    setLoanCounterBuyOptionEnabled,
    loanCounterBuyOptionFee,
    setLoanCounterBuyOptionFee,
    loanCounterLoading,
    loanCounterError,
    loanCounterResult,
    loanCounterSuggestedTerms,
    openLoanCounterOffer,
    closeLoanCounterOffer,
    handleCounterLoanOffer,
    loanCounterPeriodOptions,
    selectedLoanCounterPeriodOption,
    loanCounterSubmitDisabled,
  };
}
