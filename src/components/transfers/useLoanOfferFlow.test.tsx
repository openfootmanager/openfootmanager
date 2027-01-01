import { act, fireEvent, render, renderHook, screen, waitFor } from "@testing-library/react";
import type { JSX } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { GameStateData, PlayerData } from "../../store/gameStore";
import { useSettingsStore } from "../../store/settingsStore";
import { makeLoanOffer } from "../../services/transfersService";
import { createPlayer, createSeasonContext, createTeam } from "../../test-utils/factories";
import { useLoanOfferFlow } from "./useLoanOfferFlow";

vi.mock("../../services/transfersService", () => ({
  makeLoanOffer: vi.fn(),
}));

const mockedMakeLoanOffer = vi.mocked(makeLoanOffer);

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
  const flow = useLoanOfferFlow({
    gameState: gameWith(player),
    loanRegistrationDate: "2026-08-01",
    onGameUpdate: undefined,
    transferWindowBlocksRegistration: false,
  });

  return (
    <div>
      <button type="button" onClick={() => flow.openLoanOffer(player)}>
        Open
      </button>
      <button type="button" onClick={() => flow.setLoanBuyOptionEnabled(true)}>
        Enable option
      </button>
      <input
        aria-label="Buy option fee"
        value={flow.loanBuyOptionFee}
        onChange={(event) => flow.setLoanBuyOptionFee(event.target.value)}
      />
      <button type="button" onClick={() => void flow.handleMakeLoanOffer()}>
        Submit
      </button>
    </div>
  );
}

describe("useLoanOfferFlow buy option fee", () => {
  beforeEach(() => {
    mockedMakeLoanOffer.mockReset();
    speak("EUR");
  });

  /**
   * Given a manager who chose pounds and types £1,000,000 as the buy option
   * When the loan offer is submitted
   * Then the backend is asked for the euros that buys (€1,162,791), not a million euros.
   */
  it("sends the euros a typed pound figure buys", async () => {
    speak("GBP");
    const player = createPlayer({ id: "player-1", latest_loan_end: "2028-06-30" });
    mockedMakeLoanOffer.mockResolvedValue({
      decision: "accepted",
      offer_id: "offer-1",
      suggested_wage_contribution_pct: null,
      suggested_end_date: null,
      suggested_buy_option_fee: null,
      is_terminal: true,
      game: gameWith(player),
    });

    render(<Harness player={player} />);
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    fireEvent.click(screen.getByRole("button", { name: "Enable option" }));
    fireEvent.change(screen.getByLabelText("Buy option fee"), { target: { value: "1000000" } });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(mockedMakeLoanOffer).toHaveBeenCalledWith(
        player.id,
        expect.any(String),
        100,
        1_162_791,
      );
    });
  });

  /**
   * Given a manager who chose pounds and a club that suggests a €1,290,004 buy option (a figure
   *       £1,109,403 does not convert back to: that round trip loses a euro)
   * When the suggestion pre-fills the field
   * Then it is £1,109,403, the amount in the currency the field holds, and submitting it untouched
   *      asks for the €1,290,004 the club suggested rather than €1,290,003.
   */
  it("pre-fills a suggested option in the chosen currency", async () => {
    speak("GBP");
    const player = createPlayer({ id: "player-1", latest_loan_end: "2028-06-30" });
    mockedMakeLoanOffer.mockResolvedValue({
      decision: "counter_offer",
      offer_id: "offer-1",
      suggested_wage_contribution_pct: null,
      suggested_end_date: null,
      suggested_buy_option_fee: 1_290_004,
      is_terminal: false,
      game: gameWith(player),
    });

    render(<Harness player={player} />);
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    fireEvent.click(screen.getByRole("button", { name: "Enable option" }));
    fireEvent.change(screen.getByLabelText("Buy option fee"), { target: { value: "1000000" } });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(screen.getByLabelText("Buy option fee")).toHaveValue("1109403");
    });

    mockedMakeLoanOffer.mockResolvedValue({
      decision: "accepted",
      offer_id: "offer-1",
      suggested_wage_contribution_pct: null,
      suggested_end_date: null,
      suggested_buy_option_fee: null,
      is_terminal: true,
      game: gameWith(player),
    });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(mockedMakeLoanOffer).toHaveBeenLastCalledWith(
        player.id,
        expect.any(String),
        100,
        1_290_004,
      );
    });
  });
});

/**
 * Given a player the backend says can be lent until 15 November at the latest, whatever his contract
 * When his loan dialog opens on 1 August
 * Then the three months can be chosen, and the twelve are shut because of his contract.
 */
it("shuts the loan lengths that run past the backend's last day", () => {
  const player = createPlayer({
    id: "player-1",
    contract_end: "2030-06-30",
    latest_loan_end: "2026-11-15",
  });
  const gameState = gameWith(player);
  const { result } = renderHook(() =>
    useLoanOfferFlow({
      gameState,
      loanRegistrationDate: "2026-08-01",
      onGameUpdate: undefined,
      transferWindowBlocksRegistration: false,
    }),
  );

  act(() => result.current.openLoanOffer(player));

  const length = (id: string) => result.current.loanPeriodOptions.find((each) => each.id === id);
  expect(length("three_months")).toMatchObject({ disabled: false });
  expect(length("twelve_months")).toMatchObject({
    disabled: true,
    disabledReasonKey: "transfers.loanPeriodUnavailableContract",
  });
});
