import { act, renderHook } from "@testing-library/react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../../i18n";
import { counterOffer } from "../../services/transfersService";
import type { TransferOfferData } from "../../store/gameStore";
import { createGameState, createPlayer } from "./TransfersTab.testFixtures";
import { useTransferCounterFlow } from "./useTransferCounterFlow";

vi.mock("../../services/transfersService", () => ({
  counterOffer: vi.fn(),
}));

const mockedCounterOffer = vi.mocked(counterOffer);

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
