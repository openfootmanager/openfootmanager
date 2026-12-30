import { useRef, useState } from "react";
import type { GamePlayerData, GameStateData, TransferOfferData } from "../../store/gameStore";
import type { NegotiationFeedbackPanelData } from "../NegotiationFeedbackPanel";
import {
  counterOffer,
  getResumedTransferFeedback,
  type TransferNegotiationResponseData,
} from "../../services/transfersService";
import {
  formatTransferFeeInput,
  mapTransferNegotiationError,
  normalizeTransferNegotiationFeedback,
  parseTransferFeeInput,
} from "./TransfersTab.helpers";
import { baseAmountForInput, type PrefilledMoney, prefillMoney } from "../../lib/valueFormatting";
import type { TFunction } from "i18next";
import type { CounterTarget } from "./TransfersTab.types";
interface Input {
  /** The game on the screen now: the dialog reads the club's current offer from it. */
  gameState: GameStateData;
  onGameUpdate: ((game: GameStateData) => void) | undefined;
  t: TFunction<"translation", undefined>;
}
export function useTransferCounterFlow({ gameState, onGameUpdate, t }: Input) {
  const [counterTarget, setCounterTarget] = useState<CounterTarget | null>(null);
  const [counterAmount, setCounterAmount] = useState("");
  const [counterPrefill, setCounterPrefill] = useState<PrefilledMoney | null>(null);
  const [counterLoading, setCounterLoading] = useState(false);
  const [counterError, setCounterError] = useState<string | null>(null);
  const [counterResult, setCounterResult] = useState<
    TransferNegotiationResponseData["decision"] | "error" | null
  >(null);
  const [counterFeedback, setCounterFeedback] = useState<NegotiationFeedbackPanelData | null>(null);
  // Which opening or answer the panel's feedback belongs to.
  const feedbackTurn = useRef(0);
  const openCounterNegotiation = (player: GamePlayerData, offer: TransferOfferData) => {
    setCounterTarget({
      player,
      offerId: offer.id,
      fromTeamId: offer.from_team_id,
      fee: offer.fee,
    });
    const prefill = prefillMoney(offer.suggested_counter_fee ?? offer.fee, formatTransferFeeInput);
    setCounterAmount(prefill.text);
    setCounterPrefill(prefill);
    setCounterError(null);
    setCounterResult(null);
    setCounterFeedback(null);
    const turn = ++feedbackTurn.current;
    getResumedTransferFeedback(player.id, offer.id)
      .then((feedback) => {
        if (turn === feedbackTurn.current) {
          setCounterFeedback(normalizeTransferNegotiationFeedback(feedback));
        }
      })
      .catch((error: unknown) => {
        console.error("Failed to load the negotiation:", error);
      });
  };
  const counterFee = baseAmountForInput(counterAmount, counterPrefill, parseTransferFeeInput);
  const handleCounterOffer = async () => {
    // The dialog shows the chosen currency; the backend stores euros.
    const requestedFee = counterFee;

    if (!counterTarget || requestedFee === null || requestedFee <= 0) return;

    // From here the panel is this counter's: an earlier signal still on its way is stale.
    feedbackTurn.current += 1;

    setCounterLoading(true);
    setCounterError(null);
    setCounterResult(null);
    setCounterFeedback(null);

    try {
      const response = await counterOffer(
        counterTarget.player.id,
        counterTarget.offerId,
        requestedFee,
      );

      if (onGameUpdate) onGameUpdate(response.game);
      setCounterResult(response.decision);
      setCounterFeedback(normalizeTransferNegotiationFeedback(response.feedback));
      if (response.suggested_fee !== null) {
        const prefill = prefillMoney(response.suggested_fee, formatTransferFeeInput);
        setCounterAmount(prefill.text);
        setCounterPrefill(prefill);
      }
    } catch (err: unknown) {
      setCounterError(mapTransferNegotiationError(t, err) || "error");
    } finally {
      setCounterLoading(false);
    }
  };
  // The player in the game on the screen, not the one the dialog opened on: a round in which the
  // club raised its offer comes back as a new game, and the dialog has to compare with that offer.
  const currentPlayer = counterTarget
    ? (gameState.players.find((player) => player.id === counterTarget.player.id) ??
      counterTarget.player)
    : null;
  const activeCounterOffer =
    counterTarget && currentPlayer
      ? (currentPlayer.transfer_offers.find((offer) => offer.id === counterTarget.offerId) ?? null)
      : null;
  return {
    counterTarget,
    setCounterTarget,
    counterAmount,
    setCounterAmount,
    counterFee,
    counterLoading,
    counterError,
    setCounterError,
    counterResult,
    setCounterResult,
    counterFeedback,
    setCounterFeedback,
    openCounterNegotiation,
    handleCounterOffer,
    activeCounterOffer,
  };
}
