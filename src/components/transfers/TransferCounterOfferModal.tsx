import { useTranslation } from "react-i18next";
import { AlertTriangle } from "lucide-react";

import type { GamePlayerData, TeamData, TransferOfferData } from "../../store/gameStore";
import { formatExactMoney, getTeamName } from "../../lib/helpers";
import type { TransferNegotiationResponseData } from "../../services/transfersService";
import NegotiationFeedbackPanel, {
  type NegotiationFeedbackPanelData,
} from "../NegotiationFeedbackPanel";
import { naturalPositionOf } from "../../lib/positions";
import TransferNegotiationHistory from "./TransferNegotiationHistory";
import { resolveBackendError } from "../../utils/backendI18n";
import { parseTransferFeeInput } from "./TransfersTab.helpers";
import { displayCurrencySymbol, formatDisplayMoney } from "../../lib/valueFormatting";
import PlayerPositionBadge from "../PlayerPositionBadge";
import { Dialog } from "../ui";

interface TransferCounterTarget {
  player: GamePlayerData;
  offerId: string;
  fromTeamId: string;
  fee: number;
}

interface TransferCounterOfferModalProps {
  counterTarget: TransferCounterTarget;
  teams: TeamData[];
  counterAmount: string;
  /** The stored fee the amount stands for, from the flow that owns the prefill. */
  counterFee: number | null;
  onCounterAmountChange: (value: string) => void;
  counterFeedback: NegotiationFeedbackPanelData | null;
  activeCounterOffer: TransferOfferData | null;
  counterResult: TransferNegotiationResponseData["decision"] | "error" | null;
  counterError: string | null;
  counterLoading: boolean;
  submitDisabled?: boolean;
  blockingTitle?: string | null;
  blockingDetail?: string | null;
  onSubmit: () => void;
  onClose: () => void;
}

export default function TransferCounterOfferModal({
  counterTarget,
  teams,
  counterAmount,
  counterFee,
  onCounterAmountChange,
  counterFeedback,
  activeCounterOffer,
  counterResult,
  counterError,
  counterLoading,
  submitDisabled = false,
  blockingTitle = null,
  blockingDetail = null,
  onSubmit,
  onClose,
}: TransferCounterOfferModalProps) {
  const { t } = useTranslation();
  // The field holds the chosen currency; the offer it is compared with is stored in euros, and the
  // flow resolved the typed figure (an untouched prefill keeps its own stored amount).
  const parsedCounterAmount = parseTransferFeeInput(counterAmount);
  // The backend refuses a counter that is not above the club's current offer, and it stays the
  // authority; the dialog says so before the manager presses Submit (the default amount, with no
  // suggested counter, is the offer). Only for talks that are still going: an accepted counter
  // leaves the offer at the fee the manager asked for, which is not a mistake.
  const currentOfferFee = activeCounterOffer?.fee ?? counterTarget.fee;
  const feeNotAboveOffer =
    activeCounterOffer?.status === "Pending" &&
    counterFee !== null &&
    counterFee <= currentOfferFee;

  return (
    <Dialog
      labelledBy="transfer-counter-offer-title"
      onClose={onClose}
      dismissOnBackdrop
      className="w-full max-w-sm rounded-xl p-6"
    >
      <div>
        <h3
          id="transfer-counter-offer-title"
          className="text-sm font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400 mb-3"
        >
          {t("transfers.counterOffer")}
        </h3>
        <div className="flex items-center gap-3 mb-4">
          <PlayerPositionBadge position={naturalPositionOf(counterTarget.player)} />
          <div>
            <p className="font-semibold text-sm text-gray-800 dark:text-gray-200">
              {counterTarget.player.full_name}
            </p>
            <p className="text-xs text-gray-400">
              {getTeamName(teams, counterTarget.fromTeamId)} •
              {t("transfers.currentOffer", {
                fee: formatExactMoney(currentOfferFee),
              })}
            </p>
          </div>
        </div>
        {blockingTitle ? (
          <div
            role="alert"
            className="mb-4 flex gap-2 rounded-lg border border-red-200 bg-red-50 px-3 py-2 text-red-700 dark:border-red-500/30 dark:bg-red-500/10 dark:text-red-200"
          >
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <div className="text-xs">
              <p className="font-heading font-bold uppercase tracking-wider">{blockingTitle}</p>
              {blockingDetail ? <p className="mt-1">{blockingDetail}</p> : null}
            </div>
          </div>
        ) : null}
        {counterFeedback ? (
          <p className="text-xs text-gray-500 dark:text-gray-400 mb-3">
            {t("transfers.resumeNegotiationHint")}
          </p>
        ) : null}
        <label
          htmlFor="counter-offer-amount"
          className="text-xs font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400 mb-1 block"
        >
          {t("transfers.counterAmount", { symbol: displayCurrencySymbol() })}
        </label>
        <input
          id="counter-offer-amount"
          type="text"
          inputMode="numeric"
          pattern="[0-9]*"
          value={counterAmount}
          onChange={(event) => onCounterAmountChange(event.target.value)}
          aria-invalid={feeNotAboveOffer || undefined}
          aria-describedby={feeNotAboveOffer ? "counter-offer-fee-hint" : undefined}
          className="w-full px-3 py-2 rounded-lg bg-gray-50 dark:bg-navy-700 border border-gray-200 dark:border-navy-600 text-sm text-gray-800 dark:text-gray-200 mb-3 focus:outline-none focus:ring-2 focus:ring-primary-500/50"
        />
        {parsedCounterAmount !== null ? (
          <p className="text-xs text-gray-500 dark:text-gray-400 mb-3">
            {formatDisplayMoney(parsedCounterAmount)}{" "}
          </p>
        ) : null}
        {feeNotAboveOffer ? (
          <p id="counter-offer-fee-hint" className="text-caption text-danger mb-3">
            {resolveBackendError("be.error.transfers.counterOfferMustExceedCurrentOffer")}
          </p>
        ) : null}
        <NegotiationFeedbackPanel
          feedback={counterFeedback}
          titleKey="transfers.negotiationPulse"
          roundKey="transfers.negotiationRound"
          patienceKey="transfers.negotiationPatience"
          tensionKey="transfers.negotiationTension"
          className="mb-3"
        />
        <TransferNegotiationHistory offer={activeCounterOffer} mode="incoming" />
        {counterResult ? (
          <div
            className={`text-xs font-heading font-bold uppercase tracking-wider mb-3 ${counterResult === "accepted" ? "text-green-500" : counterResult === "rejected" ? "text-red-500" : "text-amber-500"}`}
          >
            {counterResult === "accepted"
              ? t("transfers.counterAccepted")
              : counterResult === "rejected"
                ? t("transfers.counterRejected")
                : t("transfers.counterCountered")}
          </div>
        ) : null}
        {counterError ? (
          <div className="text-xs font-heading font-bold uppercase tracking-wider mb-3 text-red-500">
            {counterError}
          </div>
        ) : null}
        <div className="flex gap-2">
          <button
            type="button"
            onClick={onSubmit}
            disabled={
              submitDisabled || feeNotAboveOffer || counterLoading || counterResult === "accepted"
            }
            className="flex-1 py-2 bg-primary-700 hover:bg-primary-800 text-white rounded-lg font-heading font-bold text-sm uppercase tracking-wider transition-colors disabled:opacity-50"
          >
            {counterLoading ? t("transfers.submitting") : t("transfers.submitCounter")}
          </button>
          <button
            type="button"
            onClick={onClose}
            className="px-4 py-2 bg-gray-200 dark:bg-navy-700 text-gray-600 dark:text-gray-300 rounded-lg font-heading font-bold text-sm uppercase tracking-wider hover:bg-gray-300 dark:hover:bg-navy-600 transition-colors"
          >
            {t("transfers.close")}
          </button>
        </div>
      </div>
    </Dialog>
  );
}
