import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../../i18n";
import {
  counterOffer,
  getResumedTransferFeedback,
  type TransferNegotiationFeedbackData,
} from "../../services/transfersService";
import type { TransferOfferData } from "../../store/gameStore";
import { useSettingsStore } from "../../store/settingsStore";
import { createGameState, createPlayer } from "./TransfersTab.testFixtures";
import { useTransferCounterFlow } from "./useTransferCounterFlow";

vi.mock("../../services/transfersService", () => ({
  counterOffer: vi.fn(),
  getResumedTransferFeedback: vi.fn(),
}));

const mockedCounterOffer = vi.mocked(counterOffer);
const mockedResumed = vi.mocked(getResumedTransferFeedback);

/** Numbers no rule of the screen's own would produce. */
const resumed = (tension: number): TransferNegotiationFeedbackData => ({
  mood: "guarded",
  headline_key: "transfers.resumeNegotiationHeadline",
  detail_key: "transfers.resumeNegotiationDetail",
  tension,
  patience: 93,
  round: 1,
  params: { fee: "5000000" },
});

const OFFER: TransferOfferData = {
  id: "offer-1",
  from_team_id: "team-2",
  fee: 5_000_000,
  wage_offered: 20_000,
  last_manager_fee: null,
  negotiation_round: 1,
  suggested_counter_fee: null,
  status: "Pending",
  date: "2026-08-01",
};

beforeAll(async () => {
  await i18nReady;
  await i18n.changeLanguage("en");
});

beforeEach(() => {
  mockedCounterOffer.mockReset();
  mockedResumed.mockReset();
  mockedResumed.mockResolvedValue(resumed(7));
});

/** The flow with the counter dialog open on `OFFER`, and the real English texts. */
function openedFlow() {
  const player = createPlayer({ id: "player-1", transfer_offers: [OFFER] });
  const hook = renderHook(() =>
    useTransferCounterFlow({
      gameState: createGameState([player]),
      onGameUpdate: undefined,
      t: i18n.t,
    }),
  );
  act(() => {
    hook.result.current.openCounterNegotiation(player, OFFER);
  });
  return hook;
}

/** Submits the counter and lets the backend refuse it, with the string Tauri hands over or an Error. */
async function submitRefusedWith(refusal: string | Error) {
  mockedCounterOffer.mockRejectedValueOnce(refusal);
  const hook = openedFlow();
  await act(async () => {
    await hook.result.current.handleCounterOffer();
  });
  return hook.result.current.counterError;
}

describe("useTransferCounterFlow in the chosen currency", () => {
  const currencies = {
    EUR: { code: "EUR", symbol: "€", exchange_rate: 1 },
    GBP: { code: "GBP", symbol: "£", exchange_rate: 0.86 },
  } as const;

  const speak = (currency: "EUR" | "GBP") =>
    useSettingsStore.setState((state) => ({
      settings: { ...state.settings, currency },
      currency: currencies[currency],
      supportedCurrencies: currencies,
    }));

  afterEach(() => speak("EUR"));

  const accepted = (game: ReturnType<typeof createGameState>) => ({
    decision: "accepted" as const,
    suggested_fee: null,
    is_terminal: true,
    feedback: {
      mood: "positive" as const,
      headline_key: "transfers.transferFeedbackAcceptedHeadline",
      tension: 20,
      patience: 80,
      round: 1,
    },
    game,
  });

  /**
   * Given a manager who chose pounds and an offer of €1,004 with no suggested counter
   * When the dialog opens and the amount is submitted untouched
   * Then it pre-fills £863, resolves the stored €1,004 (£863 does not convert back to it: that
   *      round trip loses a euro), and sends that €1,004 rather than €1,003.
   */
  it("opens at the offer in pounds and sends the stored euros", async () => {
    speak("GBP");
    const offer = { ...OFFER, fee: 1_004 };
    const player = createPlayer({ id: "player-1", transfer_offers: [offer] });
    const gameState = createGameState([player]);
    mockedCounterOffer.mockResolvedValue(accepted(gameState));

    const hook = renderHook(() =>
      useTransferCounterFlow({ gameState, onGameUpdate: undefined, t: i18n.t }),
    );
    act(() => {
      hook.result.current.openCounterNegotiation(player, offer);
    });

    expect(hook.result.current.counterAmount).toBe("863");
    expect(hook.result.current.counterFee).toBe(1_004);

    await act(async () => {
      await hook.result.current.handleCounterOffer();
    });

    expect(mockedCounterOffer).toHaveBeenCalledWith(player.id, offer.id, 1_004);
  });

  /**
   * Given a manager who chose pounds and types £6,000,000
   * When the counter is submitted
   * Then it sends the euros that buys (€6,976,744), not six million euros.
   */
  it("sends the euros a typed pound figure buys", async () => {
    speak("GBP");
    const player = createPlayer({ id: "player-1", transfer_offers: [OFFER] });
    const gameState = createGameState([player]);
    mockedCounterOffer.mockResolvedValue(accepted(gameState));

    const hook = renderHook(() =>
      useTransferCounterFlow({ gameState, onGameUpdate: undefined, t: i18n.t }),
    );
    act(() => {
      hook.result.current.openCounterNegotiation(player, OFFER);
    });
    act(() => {
      hook.result.current.setCounterAmount("6000000");
    });

    expect(hook.result.current.counterFee).toBe(6_976_744);

    await act(async () => {
      await hook.result.current.handleCounterOffer();
    });

    expect(mockedCounterOffer).toHaveBeenCalledWith(player.id, OFFER.id, 6_976_744);
  });
});

describe("useTransferCounterFlow errors", () => {
  /**
   * Given the counter dialog and a fee that is not above the current offer
   * When the backend refuses it with its translation key
   * Then the dialog shows the English message, not the key.
   */
  it("shows the translated message when the fee does not exceed the offer", async () => {
    const error = await submitRefusedWith("be.error.transfers.counterOfferMustExceedCurrentOffer");

    expect(error).toBe("Counter offer must exceed current offer");
  });

  /**
   * Given the counter dialog and an offer the club has since withdrawn
   * When the backend refuses it with the expired-offer key
   * Then the dialog shows the negotiation's own wording, not the key.
   */
  it("shows the expired-negotiation message when the offer is gone", async () => {
    const error = await submitRefusedWith("be.error.transfers.offerNotPending");

    expect(error).toBe(
      "Talks cooled off before you could answer. Start a new negotiation if the club comes back.",
    );
  });

  /**
   * Given the counter dialog
   * When the backend refuses it with another transfer error key
   * Then that key is translated too, whatever it is.
   */
  it("translates any other transfer error key", async () => {
    const error = await submitRefusedWith("be.error.transfers.buyerCannotAffordFee");

    expect(error).toBe(
      "The buying club can no longer afford this fee, so the deal cannot go through.",
    );
  });

  /**
   * Given the counter dialog
   * When the refusal arrives as an Error that carries the key (its text is "Error: be.error...")
   * Then the message is translated all the same.
   */
  it("translates a refusal that arrives as an Error", async () => {
    const error = await submitRefusedWith(
      new Error("be.error.transfers.counterOfferMustExceedCurrentOffer"),
    );

    expect(error).toBe("Counter offer must exceed current offer");
  });

  /**
   * Given the counter dialog
   * When the refusal is plain text that is no key
   * Then it is shown as it came.
   */
  it("shows a refusal that is no key as written", async () => {
    const error = await submitRefusedWith("The connection to the game was lost");

    expect(error).toBe("The connection to the game was lost");
  });
});

describe("useTransferCounterFlow reopening a negotiation", () => {
  /**
   * Given an incoming offer under negotiation
   * When the counter dialog opens on it
   * Then it shows the tension and patience the backend gives for that offer.
   */
  it("shows what the backend says the club showed", async () => {
    const hook = openedFlow();
    await act(async () => {});

    expect(mockedResumed).toHaveBeenCalledWith("player-1", "offer-1");
    expect(hook.result.current.counterFeedback).toMatchObject({ tension: 7, patience: 93 });
  });

  /**
   * Given the dialog opened twice, the first opening's answer still on its way
   * When that older answer arrives after the newer one
   * Then the dialog keeps the newer one.
   */
  it("ignores the answer for an earlier opening", async () => {
    let answerFirst: (feedback: TransferNegotiationFeedbackData) => void = () => {};
    mockedResumed.mockReturnValueOnce(
      new Promise((resolve) => {
        answerFirst = resolve;
      }),
    );
    const hook = openedFlow();
    mockedResumed.mockResolvedValue(resumed(41));
    await act(async () => {
      hook.result.current.openCounterNegotiation(
        createPlayer({ id: "player-1", transfer_offers: [OFFER] }),
        OFFER,
      );
    });

    await act(async () => {
      answerFirst(resumed(7));
    });

    expect(hook.result.current.counterFeedback).toMatchObject({ tension: 41 });
  });
});
