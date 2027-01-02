import { useEffect, useRef } from "react";

import { getFreeAgentOpeningOffer } from "../../services/freeAgentService";
import type { FreeAgentOpeningOfferCommandResponse } from "../../store/generated/FreeAgentOpeningOfferCommandResponse";

/**
 * The terms the backend opens free-agent talks with, fetched once a player is named. Only the
 * fetch and its cancellation live here: the flow applies the offer, because it owns the wage text
 * and the stored amount that text was prefilled from.
 */
export function useFreeAgentOpeningOffer(
  playerId: string | null,
  onOffer: (offer: FreeAgentOpeningOfferCommandResponse) => void,
  onError: (error: unknown) => void,
): void {
  // The latest handlers, so a re-render does not fetch again: the fetch depends on the player only.
  const handlers = useRef({ onOffer, onError });
  useEffect(() => {
    handlers.current = { onOffer, onError };
  });

  useEffect(() => {
    if (playerId === null) {
      return;
    }

    let cancelled = false;

    getFreeAgentOpeningOffer(playerId)
      .then((offer) => {
        if (!cancelled) handlers.current.onOffer(offer);
      })
      .catch((error: unknown) => {
        if (!cancelled) handlers.current.onError(error);
      });

    return () => {
      cancelled = true;
    };
  }, [playerId]);
}
