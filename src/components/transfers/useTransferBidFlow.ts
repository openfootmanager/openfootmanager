import { useEffect, useRef, useState } from "react";

import type {
  GamePlayerData,
  GameStateData,
  TeamData,
  TransferOfferData,
} from "../../store/gameStore";
import {
  type BidNegotiationStatusData,
  getBidNegotiationStatus,
  getResumedTransferFeedback,
  makeTransferBid,
  previewTransferBidFinancialImpact,
  type TransferBidProjectionData,
  type TransferNegotiationFeedbackData,
  type TransferNegotiationResponseData,
} from "../../services/transfersService";
import { getErrorMessage, resolveTranslatedErrorMessage } from "../../utils/errorMessage";
import { baseAmountForInput, type PrefilledMoney, prefillMoney } from "../../lib/valueFormatting";
import {
  formatMillionsInput,
  normalizeTransferNegotiationFeedback,
  parseMillionsInput,
} from "./TransfersTab.helpers";

interface UseTransferBidFlowArgs {
  gameState: GameStateData;
  onGameUpdate?: (game: GameStateData) => void;
}

interface UseTransferBidFlowResult {
  bidTarget: GamePlayerData | null;
  bidAmount: string;
  setBidAmount: (value: string) => void;
  bidResult: TransferNegotiationResponseData["decision"] | "error" | null;
  /** The translated reason a bid failed. Set only when `bidResult` is `"error"`. */
  bidError: string | null;
  bidLoading: boolean;
  bidFeedback: TransferNegotiationFeedbackData | null;
  bidProjection: TransferBidProjectionData["projection"] | null;
  bidFee: number | null;
  activeBidOffer: TransferOfferData | null;
  /** The day broken-off talks can resume; set means the bid form is replaced by that date. */
  talksResumeOn: string | null;
  myTeam: TeamData | null;
  hasExistingOffer: boolean;
  bidSubmitDisabled: boolean;
  openBidNegotiation: (player: GamePlayerData) => void;
  closeBidNegotiation: () => void;
  handleMakeBid: () => Promise<void>;
}

export function useTransferBidFlow({
  gameState,
  onGameUpdate,
}: UseTransferBidFlowArgs): UseTransferBidFlowResult {
  const myTeam = gameState.teams.find((team) => team.id === gameState.manager.team_id) ?? null;
  // The id, not the player: the player is read from the game state on every render, so the panel
  // sees the round and the offers a bid has just advanced instead of the ones it opened with.
  const [bidTargetId, setBidTargetId] = useState<string | null>(null);
  const bidTarget =
    bidTargetId === null
      ? null
      : (gameState.players.find((player) => player.id === bidTargetId) ?? null);
  const [bidAmount, setBidAmount] = useState("");
  // What the field was prefilled with, so an untouched amount sends the stored fee exactly rather
  // than a display round trip that can land a unit away.
  const [bidPrefill, setBidPrefill] = useState<PrefilledMoney | null>(null);
  const [bidResult, setBidResult] = useState<
    TransferNegotiationResponseData["decision"] | "error" | null
  >(null);
  const [bidLoading, setBidLoading] = useState(false);
  const [bidFeedback, setBidFeedback] = useState<TransferNegotiationFeedbackData | null>(null);
  // Separate from `bidResult` on purpose. `bidResult` is the backend's *decision* and the UI
  // switches on it; the message explaining a failure is a different thing and needs
  // translating. Before this they shared one variable, which only type-checked because the
  // catch clause was `any`.
  const [bidError, setBidError] = useState<string | null>(null);
  const [bidProjection, setBidProjection] = useState<
    TransferBidProjectionData["projection"] | null
  >(null);

  // What the backend says the next bid continues (or that talks are broken off until a day): the
  // cooldown is its rule, so the panel asks rather than computing it from the offers.
  const [negotiation, setNegotiation] = useState<BidNegotiationStatusData | null>(null);
  // Opening clears what the panel knew, so every opening, even of the player already open, asks again.
  const [openings, setOpenings] = useState(0);
  useEffect(() => {
    if (bidTargetId === null) {
      setNegotiation(null);
      return;
    }
    let cancelled = false;
    getBidNegotiationStatus(bidTargetId)
      .then((status) => {
        if (!cancelled) setNegotiation(status);
      })
      .catch(() => {
        if (!cancelled) setNegotiation(null);
      });
    return () => {
      cancelled = true;
    };
  }, [bidTargetId, gameState, openings]);

  const activeBidOffer =
    bidTarget && negotiation?.offer_id
      ? (bidTarget.transfer_offers.find((offer) => offer.id === negotiation.offer_id) ?? null)
      : null;
  const talksResumeOn = negotiation?.talks_resume_on ?? null;

  // Resuming a negotiation pre-fills the amount and the feedback once per opening, when the
  // backend's answer first names one; a later answer (after a bid) must not overwrite them.
  const resumedFor = useRef<string | null>(null);
  // Which opening or answer the panel's feedback belongs to.
  const feedbackTurn = useRef(0);
  useEffect(() => {
    // Broken-off talks resume nothing: the panel shows the day they can instead of the form.
    if (!bidTarget || !activeBidOffer || talksResumeOn !== null) return;
    if (resumedFor.current === bidTarget.id) return;
    resumedFor.current = bidTarget.id;
    const prefill = prefillMoney(
      activeBidOffer.suggested_counter_fee ?? activeBidOffer.fee,
      formatMillionsInput,
    );
    setBidAmount(prefill.text);
    setBidPrefill(prefill);
    const turn = ++feedbackTurn.current;
    getResumedTransferFeedback(bidTarget.id, activeBidOffer.id)
      .then((feedback) => {
        if (turn === feedbackTurn.current) {
          setBidFeedback(normalizeTransferNegotiationFeedback(feedback));
        }
      })
      .catch((error: unknown) => {
        console.error("Failed to load the negotiation:", error);
      });
  }, [bidTarget, activeBidOffer, talksResumeOn]);
  // The input holds the chosen currency; the backend stores euros.
  const bidFee = baseAmountForInput(bidAmount, bidPrefill, parseMillionsInput);

  useEffect(() => {
    if (!bidTarget || bidFee === null || bidFee <= 0) {
      setBidProjection(null);
      return;
    }

    let cancelled = false;

    const loadProjection = async (): Promise<void> => {
      try {
        const result = await previewTransferBidFinancialImpact(bidTarget.id, bidFee);

        if (!cancelled) {
          setBidProjection(result.projection ?? null);
        }
      } catch {
        if (!cancelled) {
          setBidProjection(null);
        }
      }
    };

    void loadProjection();

    return () => {
      cancelled = true;
    };
  }, [bidFee, bidTarget]);

  const openBidNegotiation = (player: GamePlayerData): void => {
    resumedFor.current = null;
    feedbackTurn.current += 1;
    setOpenings((count) => count + 1);
    setBidTargetId(player.id);
    const prefill = prefillMoney(player.market_value, formatMillionsInput);
    setBidAmount(prefill.text);
    setBidPrefill(prefill);
    setBidResult(null);
    setBidError(null);
    setBidFeedback(null);
    setBidProjection(null);
    setNegotiation(null);
  };

  const closeBidNegotiation = (): void => {
    resumedFor.current = null;
    feedbackTurn.current += 1;
    setBidTargetId(null);
    setBidAmount("");
    setBidPrefill(null);
    setBidResult(null);
    setBidError(null);
    setBidFeedback(null);
    setBidProjection(null);
  };

  const handleMakeBid = async (): Promise<void> => {
    if (!bidTarget || bidFee === null || bidFee <= 0) {
      return;
    }

    // From here the panel is this bid's: an earlier signal still on its way is stale.
    feedbackTurn.current += 1;
    setBidLoading(true);
    setBidResult(null);
    setBidError(null);
    setBidFeedback(null);

    try {
      const response = await makeTransferBid(bidTarget.id, bidFee);
      // The player is handled now: an offer the game update brings is this bid's own, and its
      // feedback is the response's, not a "resumed negotiation" one.
      resumedFor.current = bidTarget.id;
      setBidResult(response.decision);
      setBidError(null);
      setBidFeedback(normalizeTransferNegotiationFeedback(response.feedback));
      onGameUpdate?.(response.game);

      // `suggested_fee` is in raw euros, but this input is denominated in
      // millions of the chosen currency (see `bidFee` above and
      // `openBidNegotiation`). Convert before pre-filling, or the next submit
      // sends 1,000,000× the value.
      if (response.suggested_fee !== null) {
        const prefill = prefillMoney(response.suggested_fee, formatMillionsInput);
        setBidAmount(prefill.text);
        setBidPrefill(prefill);
      }
    } catch (error: unknown) {
      setBidResult("error");
      setBidError(resolveTranslatedErrorMessage(getErrorMessage(error)));
      setBidFeedback(null);
    } finally {
      setBidLoading(false);
    }
  };

  return {
    bidTarget,
    bidAmount,
    setBidAmount,
    bidResult,
    bidError,
    bidLoading,
    bidFeedback,
    bidProjection,
    bidFee,
    activeBidOffer,
    talksResumeOn,
    myTeam,
    hasExistingOffer: activeBidOffer?.status === "Pending",
    bidSubmitDisabled:
      bidLoading ||
      bidResult === "accepted" ||
      bidFee === null ||
      bidFee <= 0 ||
      talksResumeOn !== null ||
      bidProjection === null ||
      bidProjection.exceeds_transfer_budget ||
      bidProjection.exceeds_finance ||
      bidProjection.blocked_by_wage_policy,
    openBidNegotiation,
    closeBidNegotiation,
    handleMakeBid,
  };
}
