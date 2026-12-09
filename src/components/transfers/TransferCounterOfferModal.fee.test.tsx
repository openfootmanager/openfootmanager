import { cleanup, render, screen } from "@testing-library/react";
import { beforeAll, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../../i18n";
import type { TransferOfferData } from "../../store/gameStore";
import { useSettingsStore } from "../../store/settingsStore";
import { createPlayer, createTeam } from "../../test-utils/factories";
import { displayMoneyToBase } from "../../lib/valueFormatting";
import { parseTransferFeeInput } from "./TransfersTab.helpers";
import TransferCounterOfferModal from "./TransferCounterOfferModal";

/**
 * The counter dialog's Submit and the hint beside it, with the real English texts (the other
 * dialog test stands the texts in with keys).
 */

const CURRENT_OFFER_FEE = 5_000_000;
const OFFER: TransferOfferData = {
  id: "offer-1",
  from_team_id: "team-2",
  fee: CURRENT_OFFER_FEE,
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

function renderDialog(counterAmount: string, activeOffer: TransferOfferData | null = OFFER) {
  const typed = parseTransferFeeInput(counterAmount);
  render(
    <TransferCounterOfferModal
      counterTarget={{
        player: createPlayer({ id: "player-1", full_name: "Test Player" }),
        offerId: OFFER.id,
        fromTeamId: OFFER.from_team_id,
        fee: CURRENT_OFFER_FEE,
      }}
      teams={[createTeam({ id: "team-2", name: "Buying FC" })]}
      counterAmount={counterAmount}
      counterFee={typed === null ? null : displayMoneyToBase(typed)}
      onCounterAmountChange={vi.fn()}
      counterFeedback={null}
      activeCounterOffer={activeOffer}
      counterResult={null}
      counterError={null}
      counterLoading={false}
      onSubmit={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  return screen.getByRole("button", { name: "Submit Counter" });
}

describe("TransferCounterOfferModal fee check", () => {
  /**
   * Given the dialog opens with the amount the current offer already is (the default when the club
   *       suggests no counter)
   * When the manager looks at it
   * Then Submit is disabled and the dialog says why, in English.
   */
  it("disables Submit, and says why, while the fee equals the offer", () => {
    const submit = renderDialog(String(CURRENT_OFFER_FEE));

    expect(submit).toBeDisabled();
    expect(screen.getByText("Counter offer must exceed current offer")).toBeInTheDocument();
  });

  /**
   * Given an amount below the current offer
   * When the manager looks at it
   * Then Submit is disabled and the same hint is there.
   */
  it("disables Submit, and says why, while the fee is below the offer", () => {
    const submit = renderDialog("4000000");

    expect(submit).toBeDisabled();
    expect(screen.getByText("Counter offer must exceed current offer")).toBeInTheDocument();
  });

  /**
   * Given an amount above the current offer
   * When the manager looks at it
   * Then Submit is enabled and there is no hint.
   */
  it("enables Submit, with no hint, once the fee is above the offer", () => {
    const submit = renderDialog(String(CURRENT_OFFER_FEE + 1));

    expect(submit).toBeEnabled();
    expect(screen.queryByText("Counter offer must exceed current offer")).toBeNull();
  });

  /**
   * Given talks that went on: the club's current offer is now higher than the one the dialog
   *       opened on, and the amount is above the old one but not the new one
   * When the manager looks at it
   * Then the check is against the club's current offer, not the one the dialog opened on.
   */
  it("checks against the club's current offer when it has moved", () => {
    const raised = { ...OFFER, fee: CURRENT_OFFER_FEE + 1_000_000 };

    const submit = renderDialog(String(CURRENT_OFFER_FEE + 500_000), raised);

    expect(submit).toBeDisabled();
    expect(screen.getByText("Counter offer must exceed current offer")).toBeInTheDocument();
  });

  /**
   * Given talks that went on: the club's offer is now €6,000,000, the dialog opened on €5,000,000
   * When the manager reads the line under the player's name
   * Then it names the club's current offer, the one the check uses.
   */
  it("names the club's current offer in the header when it has moved", () => {
    renderDialog(String(CURRENT_OFFER_FEE + 2_000_000), {
      ...OFFER,
      fee: CURRENT_OFFER_FEE + 1_000_000,
    });

    expect(screen.getByText(/Current offer.*6,000,000/)).toBeInTheDocument();
  });

  /**
   * Given a negotiation that is over: the club accepted the counter (its offer became the fee the
   *       manager asked for, so the amount equals the offer), or turned it down, or withdrew
   * When the dialog is still open on that amount
   * Then there is no hint and the field is not marked invalid: the fee rule applies to talks that
   *      are still going, and an accepted counter is not an invalid one. The backend's check stays
   *      the authority either way.
   */
  it.each(["Accepted", "PendingRegistration", "Rejected", "Withdrawn"] as const)(
    "shows no fee hint once the talks are %s",
    (status) => {
      renderDialog(String(CURRENT_OFFER_FEE), { ...OFFER, status });

      expect(screen.queryByText("Counter offer must exceed current offer")).toBeNull();
      expect(screen.getByLabelText(/Counter Amount/)).not.toHaveAttribute("aria-invalid");
    },
  );

  /**
   * Given the club's offer is no longer in the game at all
   * When the dialog is still open
   * Then there is no hint; submitting is left to the backend, whose refusal is translated.
   */
  it("shows no fee hint when the offer is gone from the game", () => {
    renderDialog(String(CURRENT_OFFER_FEE), null);

    expect(screen.queryByText("Counter offer must exceed current offer")).toBeNull();
  });

  /**
   * Given a manager who chose pounds and types £1,000,000
   * When the dialog echoes the amount back
   * Then it answers with the figure typed, in pounds, not a converted one.
   */
  it("echoes the typed amount in the chosen currency", () => {
    const currencies = {
      EUR: { code: "EUR", symbol: "€", exchange_rate: 1 },
      GBP: { code: "GBP", symbol: "£", exchange_rate: 0.86 },
    } as const;
    useSettingsStore.setState((state) => ({
      settings: { ...state.settings, currency: "GBP" },
      currency: currencies.GBP,
      supportedCurrencies: currencies,
    }));

    try {
      renderDialog("1000000");

      expect(screen.getByText("£1,000,000")).toBeInTheDocument();
    } finally {
      useSettingsStore.setState((state) => ({
        settings: { ...state.settings, currency: "EUR" },
        currency: currencies.EUR,
        supportedCurrencies: currencies,
      }));
    }
  });

  /**
   * Given the modal, which compares the `counterFee` it is given (the flow's stored euros)
   * When a manager who chose pounds types £1,000,000, and then £4,300,001
   * Then the first is below the club's €5,000,000 offer (£1,000,000 is about €1,162,791), so
   *      Submit stays disabled and the hint shows; the second is above it, so Submit opens. The
   *      conversion itself is pinned in `useTransferCounterFlow.test.tsx`.
   */
  it("disables Submit while the given counter fee is not above the offer", () => {
    const currencies = {
      EUR: { code: "EUR", symbol: "€", exchange_rate: 1 },
      GBP: { code: "GBP", symbol: "£", exchange_rate: 0.86 },
    } as const;
    useSettingsStore.setState((state) => ({
      settings: { ...state.settings, currency: "GBP" },
      currency: currencies.GBP,
      supportedCurrencies: currencies,
    }));

    try {
      const below = renderDialog("1000000");
      expect(below).toBeDisabled();

      cleanup();
      // €5,000,000 is £4,300,000; £4,300,000 is the offer itself, and a pound more is above it.
      const above = renderDialog("4300001");
      expect(above).toBeEnabled();
    } finally {
      useSettingsStore.setState((state) => ({
        settings: { ...state.settings, currency: "EUR" },
        currency: currencies.EUR,
        supportedCurrencies: currencies,
      }));
    }
  });

  /**
   * Given an amount that is no number yet (the field is empty)
   * When the manager looks at it
   * Then no fee is compared, so no hint is shown.
   */
  it("shows no hint while there is no amount to compare", () => {
    renderDialog("");

    expect(screen.queryByText("Counter offer must exceed current offer")).toBeNull();
  });
});
