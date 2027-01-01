import { act, fireEvent, render, renderHook, screen, waitFor } from "@testing-library/react";
import type { JSX } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameStateData, LoanOfferData, PlayerData } from "../../store/gameStore";
import { useSettingsStore } from "../../store/settingsStore";
import { counterLoanOffer } from "../../services/transfersService";
import { createPlayer, createSeasonContext, createTeam } from "../../test-utils/factories";
import { useLoanCounterFlow } from "./useLoanCounterFlow";

vi.mock("../../services/transfersService", () => ({
  counterLoanOffer: vi.fn(),
}));

const mockedCounterLoanOffer = vi.mocked(counterLoanOffer);

const CURRENCIES = {
  EUR: { code: "EUR", symbol: "€", exchange_rate: 1 },
  GBP: { code: "GBP", symbol: "£", exchange_rate: 0.86 },
} as const;

function speak(currency: "EUR" | "GBP"): void {
  useSettingsStore.setState((state) => ({
    settings: { ...state.settings, currency },
    currency: CURRENCIES[currency],
    supportedCurrencies: CURRENCIES,
  }));
}

afterEach(() => speak("EUR"));

const OFFER: LoanOfferData = {
  id: "loan-offer-1",
  from_team_id: "team-2",
  parent_team_id: "team-2",
  start_date: "2026-08-01",
  end_date: "2027-01-01",
  wage_contribution_pct: 60,
  buy_option_fee: 1_290_004,
  status: "Pending",
  date: "2026-08-01",
};

function gameWith(player: PlayerData): GameStateData {
  return {
    season_context: createSeasonContext(),
    clock: { current_date: "2026-08-01T12:00:00Z", start_date: "2026-07-01T12:00:00Z" },
    manager: {
      display_name: "Jane Doe",
      id: "manager-1",
      first_name: "Jane",
      last_name: "Doe",
      date_of_birth: "1980-01-01",
      nationality: "England",
      reputation: 50,
      satisfaction: 50,
      fan_approval: 50,
      team_id: "team-1",
      career_stats: {
        matches_managed: 0,
        wins: 0,
        draws: 0,
        losses: 0,
        trophies: 0,
        best_finish: null,
      },
      career_history: [],
    },
    teams: [createTeam({ id: "team-1" }), createTeam({ id: "team-2" })],
    players: [player],
    staff: [],
    messages: [],
    news: [],
    league: { id: "league-1", name: "Premier Division", season: 1, fixtures: [], standings: [] },
    scouting_assignments: [],
    board_objectives: [],
  };
}

function Harness({ player }: { player: PlayerData }): JSX.Element {
  const flow = useLoanCounterFlow({
    loanRegistrationDate: "2026-08-01",
    seasonLoanEnd: "2027-05-24",
    seasonOverByNewYear: false,
    onGameUpdate: undefined,
    transferWindowBlocksRegistration: false,
  });

  return (
    <div>
      <button type="button" onClick={() => flow.openLoanCounterOffer(player, OFFER)}>
        Open
      </button>
      <input
        aria-label="Buy option fee"
        value={flow.loanCounterBuyOptionFee}
        onChange={(event) => flow.setLoanCounterBuyOptionFee(event.target.value)}
      />
      <button type="button" onClick={() => void flow.handleCounterLoanOffer()}>
        Submit
      </button>
    </div>
  );
}

describe("useLoanCounterFlow buy option fee", () => {
  beforeEach(() => {
    mockedCounterLoanOffer.mockReset();
  });

  /**
   * Given a manager who chose pounds and a club's loan offer with a €1,290,004 buy option (a figure
   *       £1,109,403 does not convert back to: that round trip loses a euro)
   * When the counter dialog opens and is submitted untouched
   * Then the option reads £1,109,403, and the counter sends the club's own €1,290,004 rather than
   *      the €1,290,003 a round trip would send.
   */
  it("opens at the offer in pounds and sends the stored euros", async () => {
    speak("GBP");
    const player = createPlayer({ id: "player-1", latest_loan_end: "2028-06-30" });
    const game = gameWith(player);
    mockedCounterLoanOffer.mockResolvedValue({
      decision: "accepted",
      offer_id: OFFER.id,
      suggested_wage_contribution_pct: null,
      suggested_end_date: null,
      suggested_buy_option_fee: null,
      is_terminal: true,
      game,
    });

    render(<Harness player={player} />);
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    expect(screen.getByLabelText("Buy option fee")).toHaveValue("1109403");

    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(mockedCounterLoanOffer).toHaveBeenCalledWith(
        player.id,
        OFFER.id,
        expect.any(String),
        expect.any(Number),
        1_290_004,
      );
    });
  });

  /**
   * Given a manager who chose pounds and types £1,000,000 as the buy option
   * When the counter is submitted
   * Then the backend is asked for the euros that buys (€1,162,791).
   */
  it("sends the euros a typed pound figure buys", async () => {
    speak("GBP");
    const player = createPlayer({ id: "player-1", latest_loan_end: "2028-06-30" });
    const game = gameWith(player);
    mockedCounterLoanOffer.mockResolvedValue({
      decision: "accepted",
      offer_id: OFFER.id,
      suggested_wage_contribution_pct: null,
      suggested_end_date: null,
      suggested_buy_option_fee: null,
      is_terminal: true,
      game,
    });

    render(<Harness player={player} />);
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    fireEvent.change(screen.getByLabelText("Buy option fee"), { target: { value: "1000000" } });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(mockedCounterLoanOffer).toHaveBeenCalledWith(
        player.id,
        OFFER.id,
        expect.any(String),
        expect.any(Number),
        1_162_791,
      );
    });
  });
});

/**
 * Given a player the backend says can be lent until 15 November at the latest, whatever his contract
 * When the counter to an offer for him opens on 1 August
 * Then the three months can be chosen, and the twelve are shut because of his contract.
 */
it("shuts the loan lengths that run past the backend's last day", () => {
  const player = createPlayer({
    id: "player-1",
    contract_end: "2030-06-30",
    latest_loan_end: "2026-11-15",
  });
  const { result } = renderHook(() =>
    useLoanCounterFlow({
      loanRegistrationDate: "2026-08-01",
      seasonLoanEnd: "2027-05-24",
      seasonOverByNewYear: false,
      onGameUpdate: undefined,
      transferWindowBlocksRegistration: false,
    }),
  );

  act(() => result.current.openLoanCounterOffer(player, OFFER));

  const length = (id: string) =>
    result.current.loanCounterPeriodOptions.find((each) => each.id === id);
  expect(length("three_months")).toMatchObject({ disabled: false });
  expect(length("twelve_months")).toMatchObject({
    disabled: true,
    disabledReasonKey: "transfers.loanPeriodUnavailableContract",
  });
});

/**
 * Given a manager whose season is over by the new year
 * When the counter to an offer to borrow a player of theirs opens
 * Then 1 January is not among the lengths to choose from
 */
it("offers no counter to 1 January where the season is over by then", () => {
  const { result } = renderHook(() =>
    useLoanCounterFlow({
      loanRegistrationDate: "2026-08-01",
      seasonLoanEnd: "2026-12-07",
      seasonOverByNewYear: true,
      onGameUpdate: undefined,
      transferWindowBlocksRegistration: false,
    }),
  );

  act(() =>
    result.current.openLoanCounterOffer(createPlayer({ id: "player-1" }), {
      ...OFFER,
      end_date: "2026-12-07",
    }),
  );

  expect(result.current.loanCounterPeriodOptions.map((each) => each.id)).toEqual([
    "three_months",
    "end_of_season",
    "twelve_months",
  ]);
});
