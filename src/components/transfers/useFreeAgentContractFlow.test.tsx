import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { JSX } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameStateData, PlayerData, TeamData } from "../../store/gameStore";
import {
  getFreeAgentOpeningOffer,
  offerFreeAgentContract,
  previewFreeAgentContractImpact,
} from "../../services/freeAgentService";
import type { FreeAgentOpeningOfferCommandResponse } from "../../store/generated/FreeAgentOpeningOfferCommandResponse";
import { resolveBackendError } from "../../utils/backendI18n";
import { useSettingsStore } from "../../store/settingsStore";
import { useFreeAgentContractFlow } from "./useFreeAgentContractFlow";
import { createSeasonContext } from "../../test-utils/factories";

vi.mock("../../services/freeAgentService", () => ({
  getFreeAgentOpeningOffer: vi.fn(),
  offerFreeAgentContract: vi.fn(),
  previewFreeAgentContractImpact: vi.fn(),
}));

vi.mock("../../utils/backendI18n", () => ({
  resolveBackendError: vi.fn((error: unknown) =>
    error instanceof Error ? error.message : String(error),
  ),
}));

const mockedGetFreeAgentOpeningOffer = vi.mocked(getFreeAgentOpeningOffer);
const mockedOfferFreeAgentContract = vi.mocked(offerFreeAgentContract);
const mockedPreviewFreeAgentContractImpact = vi.mocked(previewFreeAgentContractImpact);
const mockedResolveBackendError = vi.mocked(resolveBackendError);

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

/** The backend's answer for a player it knows to ask exactly the wage talks open at. */
function opensAt(weeklyWage: number, contractYears: number): FreeAgentOpeningOfferCommandResponse {
  return {
    weekly_wage: weeklyWage,
    contract_years: contractYears,
    expected_wage: { from: weeklyWage, to: null },
  };
}

function createTeam(overrides: Partial<TeamData> = {}): TeamData {
  return {
    id: "team-1",
    name: "User FC",
    short_name: "USR",
    country: "England",
    city: "London",
    stadium_name: "User Ground",
    stadium_capacity: 25000,
    finance: 5000000,
    manager_id: "manager-1",
    reputation: 50,
    wage_budget: 50000,
    transfer_budget: 2000000,
    season_income: 0,
    season_expenses: 0,
    formation: "4-4-2",
    play_style: "Balanced",
    training_focus: "Physical",
    training_intensity: "Medium",
    training_schedule: "Balanced",
    founded_year: 1900,
    colors: { primary: "#111111", secondary: "#ffffff" },
    facilities: { training: 1, medical: 1, scouting: 1 },
    starting_xi_ids: [],
    match_roles: {
      captain: null,
      vice_captain: null,
      penalty_taker: null,
      free_kick_taker: null,
      corner_taker: null,
    },
    form: [],
    history: [],
    ...overrides,
  };
}

function createPlayer(overrides: Partial<PlayerData> = {}): PlayerData {
  return {
    id: "free-agent-1",
    match_name: "F. Agent",
    full_name: "Free Agent",
    date_of_birth: "2000-01-01",
    nationality: "England",
    position: "Forward",
    natural_position: "Forward",
    alternate_positions: [],
    training_focus: null,
    attributes: {
      pace: 60,
      stamina: 60,
      strength: 60,
      agility: 60,
      passing: 60,
      shooting: 60,
      tackling: 60,
      dribbling: 60,
      defending: 60,
      positioning: 60,
      vision: 60,
      decisions: 60,
      composure: 60,
      aggression: 60,
      teamwork: 60,
      leadership: 60,
      handling: 30,
      reflexes: 30,
      aerial: 60,
    },
    condition: 90,
    morale: 70,
    injury: null,
    team_id: null,
    retired: false,
    contract_end: null,
    wage: 0,
    market_value: 600000,
    stats: {
      appearances: 0,
      goals: 0,
      assists: 0,
      clean_sheets: 0,
      yellow_cards: 0,
      red_cards: 0,
      avg_rating: 0,
      minutes_played: 0,
    },
    career: [],
    transfer_listed: false,
    loan_listed: false,
    transfer_offers: [],
    traits: [],
    ...overrides,
  };
}

function createGameState(players: PlayerData[] = [createPlayer()]): GameStateData {
  return {
    season_context: createSeasonContext(),
    clock: {
      current_date: "2026-08-01T12:00:00Z",
      start_date: "2026-07-01T12:00:00Z",
    },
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
    teams: [createTeam()],
    players,
    staff: [],
    messages: [],
    news: [],
    league: {
      id: "league-1",
      name: "Premier Division",
      season: 1,
      fixtures: [],
      standings: [],
    },
    scouting_assignments: [],
    board_objectives: [],
  };
}

function HookHarness({
  gameState,
  target,
  otherTarget,
}: {
  gameState: GameStateData;
  target: PlayerData;
  otherTarget?: PlayerData;
}): JSX.Element {
  const {
    contractError,
    contractWage,
    setContractWage,
    contractExpectedWage,
    offeredBaseWage,
    contractLength,
    setContractLength,
    openFreeAgentContract,
    submitFreeAgentContract,
  } = useFreeAgentContractFlow({ gameState });

  return (
    <div>
      <button type="button" onClick={() => openFreeAgentContract(target)}>
        Open
      </button>
      <button type="button" onClick={() => openFreeAgentContract(otherTarget ?? target)}>
        Open other
      </button>
      <output aria-label="Error">{contractError ?? ""}</output>
      <output aria-label="expected-wage">{JSON.stringify(contractExpectedWage)}</output>
      <output aria-label="base-wage">{offeredBaseWage ?? "none"}</output>
      <label htmlFor="wage">Wage</label>
      <input
        id="wage"
        value={contractWage}
        onChange={(event) => setContractWage(event.target.value)}
      />
      <label htmlFor="years">Years</label>
      <input
        id="years"
        value={contractLength}
        onChange={(event) => setContractLength(event.target.value)}
      />
      <button type="button" onClick={() => void submitFreeAgentContract()}>
        Submit
      </button>
    </div>
  );
}

describe("useFreeAgentContractFlow", () => {
  beforeEach(() => {
    mockedGetFreeAgentOpeningOffer.mockReset();
    mockedGetFreeAgentOpeningOffer.mockResolvedValue(opensAt(3000, 3));
    mockedOfferFreeAgentContract.mockReset();
    mockedPreviewFreeAgentContractImpact.mockReset();
    mockedResolveBackendError.mockClear();
    mockedPreviewFreeAgentContractImpact.mockResolvedValue({
      projection: {
        current_annual_wage_bill: 0,
        projected_annual_wage_bill: 4000,
        annual_wage_budget: 50000,
        annual_soft_cap: 55000,
        current_weekly_wage_spend: 0,
        projected_weekly_wage_spend: 4000,
        current_cash_runway_weeks: 40,
        projected_cash_runway_weeks: 30,
        currently_over_budget: false,
        policy_allows: true,
      },
    });
  });

  /**
   * Given a manager who chose pounds and a club that opens at €3,004 a week (a figure £2,583 does
   *       not convert back to: that round trip loses a euro)
   * When the modal opens and is submitted untouched
   * Then it reads £2,583, the wage the summary would show is the stored €3,004, and the offer
   *      sent is the club's own €3,004 rather than the €3,003 a round trip of the display figure
   *      would send.
   */
  it("opens at the opening offer in pounds and sends the stored euros", async () => {
    speak("GBP");
    const target = createPlayer();
    const gameState = createGameState([target]);
    mockedGetFreeAgentOpeningOffer.mockResolvedValue(opensAt(3_004, 3));
    mockedOfferFreeAgentContract.mockResolvedValue({
      outcome: "accepted",
      game: gameState,
      suggested_wage: null,
      suggested_years: null,
      session_status: "agreed",
      is_terminal: true,
    });

    render(<HookHarness gameState={gameState} target={target} />);
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => {
      expect(screen.getByLabelText("Wage")).toHaveValue("2583");
    });
    expect(screen.getByLabelText("base-wage")).toHaveTextContent("3004");

    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(mockedOfferFreeAgentContract).toHaveBeenCalledWith(target.id, 3_004, 3);
    });
  });

  /**
   * Given a manager who chose pounds and types £4,000 a week
   * When the offer is submitted
   * Then the backend is asked for the euros that buys (€4,651).
   */
  it("sends the euros a typed pound figure buys", async () => {
    speak("GBP");
    const target = createPlayer();
    const gameState = createGameState([target]);
    mockedOfferFreeAgentContract.mockResolvedValue({
      outcome: "accepted",
      game: gameState,
      suggested_wage: null,
      suggested_years: null,
      session_status: "agreed",
      is_terminal: true,
    });

    render(<HookHarness gameState={gameState} target={target} />);
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    await waitFor(() => {
      expect(screen.getByLabelText("Wage")).toHaveValue("2580");
    });
    fireEvent.change(screen.getByLabelText("Wage"), { target: { value: "4000" } });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(mockedOfferFreeAgentContract).toHaveBeenCalledWith(target.id, 4_651, 3);
    });
  });

  /**
   * Given a manager who chose pounds and a club that counters at €12,004 a week
   * When the counter fills the field and it is submitted untouched
   * Then the field reads £10,323 and the offer sent back is the club's own €12,004, not the
   *      €12,003 a round trip of the display figure would send.
   */
  it("keeps a counter-offer suggestion in pounds and sends it back exactly", async () => {
    speak("GBP");
    const target = createPlayer();
    const gameState = createGameState([target]);
    mockedOfferFreeAgentContract.mockResolvedValueOnce({
      outcome: "counter_offer",
      game: gameState,
      suggested_wage: 12_004,
      suggested_years: 3,
      session_status: "open",
      is_terminal: false,
    });

    render(<HookHarness gameState={gameState} target={target} />);
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    await waitFor(() => {
      expect(screen.getByLabelText("Wage")).toHaveValue("2580");
    });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(screen.getByLabelText("Wage")).toHaveValue("10323");
    });

    mockedOfferFreeAgentContract.mockResolvedValue({
      outcome: "accepted",
      game: gameState,
      suggested_wage: null,
      suggested_years: null,
      session_status: "agreed",
      is_terminal: true,
    });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(mockedOfferFreeAgentContract).toHaveBeenLastCalledWith(target.id, 12_004, 3);
    });
  });

  it("does not submit when the computed wage is invalid", async () => {
    const target = createPlayer();
    const gameState = createGameState([target]);

    render(<HookHarness gameState={gameState} target={target} />);

    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => {
      expect(mockedPreviewFreeAgentContractImpact).toHaveBeenCalledWith(target.id, 3000);
    });

    fireEvent.change(screen.getByLabelText("Wage"), {
      target: { value: "abc" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(mockedOfferFreeAgentContract).not.toHaveBeenCalled();
    });
  });

  /**
   * Given a manager who chose pounds and types a figure that rounds to no euros
   * When the offer is submitted
   * Then nothing is sent: a wage of nothing was never made invalid by the currency change, and
   *      the flow's own guard refuses it as firmly as the disabled button does.
   */
  it("does not submit a wage that converts to nothing", async () => {
    speak("GBP");
    const target = createPlayer();
    const gameState = createGameState([target]);

    render(<HookHarness gameState={gameState} target={target} />);
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => {
      expect(screen.getByLabelText("Wage")).toHaveValue("2580");
    });

    fireEvent.change(screen.getByLabelText("Wage"), { target: { value: "0.4" } });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(mockedOfferFreeAgentContract).not.toHaveBeenCalled();
    });
  });

  it("submits the contract offer with current values", async () => {
    const target = createPlayer();
    const gameState = createGameState([target]);
    mockedOfferFreeAgentContract.mockResolvedValue({
      outcome: "counter_offer",
      game: gameState,
      suggested_wage: 4000,
      suggested_years: 3,
      session_status: "open",
      is_terminal: false,
      feedback: null,
    });

    render(<HookHarness gameState={gameState} target={target} />);

    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    fireEvent.change(screen.getByLabelText("Wage"), {
      target: { value: "4000" },
    });
    fireEvent.change(screen.getByLabelText("Years"), {
      target: { value: "3" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(mockedOfferFreeAgentContract).toHaveBeenCalledWith(target.id, 4000, 3);
    });
  });

  /**
   * Given talks with a free agent and a wage he could be paid
   * When the manager offers five years, the longest the backend takes
   * Then the offer is sent
   */
  it("submits an offer of five years", async () => {
    const target = createPlayer();
    const gameState = createGameState([target]);
    mockedOfferFreeAgentContract.mockResolvedValue({
      outcome: "accepted",
      game: gameState,
      suggested_wage: null,
      suggested_years: null,
      session_status: "agreed",
      is_terminal: true,
      feedback: null,
    });

    render(<HookHarness gameState={gameState} target={target} />);

    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    fireEvent.change(screen.getByLabelText("Wage"), { target: { value: "4000" } });
    fireEvent.change(screen.getByLabelText("Years"), { target: { value: "5" } });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(mockedOfferFreeAgentContract).toHaveBeenCalledWith(target.id, 4000, 5);
    });
  });

  /**
   * Given talks with a free agent and a wage he could be paid
   * When the manager offers six years
   * Then nothing is sent: the length alone stops it
   */
  it("does not submit offers longer than five years", async () => {
    const target = createPlayer();
    const gameState = createGameState([target]);

    render(<HookHarness gameState={gameState} target={target} />);

    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    fireEvent.change(screen.getByLabelText("Wage"), { target: { value: "4000" } });
    fireEvent.change(screen.getByLabelText("Years"), {
      target: { value: "6" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(mockedOfferFreeAgentContract).not.toHaveBeenCalled();
    });
  });

  // Given a free agent the backend opens talks with at 7,000 a week for four years (terms no
  // formula over his value and age would give: 600,000 and 26 make 3,000 for three)
  // When the manager opens talks
  // Then the form starts from the backend's terms
  it("opens talks on the backend's opening offer", async () => {
    const target = createPlayer();
    const gameState = createGameState([target]);
    mockedGetFreeAgentOpeningOffer.mockResolvedValue(opensAt(7000, 4));

    render(<HookHarness gameState={gameState} target={target} />);

    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => {
      expect(screen.getByLabelText("Wage")).toHaveValue("7000");
    });
    expect(screen.getByLabelText("Years")).toHaveValue("4");
    expect(mockedGetFreeAgentOpeningOffer).toHaveBeenCalledWith(target.id);
  });

  // Given a stranger the backend says would ask between 5,500 and 8,000, and whose talks open at
  // 6,750
  // When the manager opens talks with him
  // Then the range comes with the offer
  it("carries the range the player would ask in beside the offer", async () => {
    const target = createPlayer();
    mockedGetFreeAgentOpeningOffer.mockResolvedValue({
      ...opensAt(6_750, 3),
      expected_wage: { from: 5_500, to: 8_000 },
    });

    render(<HookHarness gameState={createGameState([target])} target={target} />);
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => {
      expect(screen.getByLabelText("expected-wage")).toHaveTextContent('{"from":5500,"to":8000}');
    });
    expect(screen.getByLabelText("Wage")).toHaveValue("6750");
  });

  // Given talks open with one player, whose expected wage shows, and a second player whose answer has
  // not arrived
  // When the manager opens talks with the second
  // Then the first's expected wage is gone
  it("drops the expected wage of the player talked to before", async () => {
    const first = createPlayer({ id: "first" });
    const second = createPlayer({ id: "second" });
    mockedGetFreeAgentOpeningOffer.mockImplementation((playerId) =>
      playerId === "first" ? Promise.resolve(opensAt(6_500, 3)) : new Promise(() => {}),
    );
    render(
      <HookHarness
        gameState={createGameState([first, second])}
        target={first}
        otherTarget={second}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    await waitFor(() => {
      expect(screen.getByLabelText("expected-wage")).toHaveTextContent('{"from":6500,"to":null}');
    });

    fireEvent.click(screen.getByRole("button", { name: "Open other" }));

    expect(screen.getByLabelText("expected-wage").textContent).toBe("null");
  });

  // Given the manager types a wage before the opening offer arrives
  // When the offer arrives
  // Then his wage stands, and only the length he left empty takes the offer's
  it("keeps a wage typed before the opening offer arrives", async () => {
    const target = createPlayer();
    const gameState = createGameState([target]);
    let answer: (offer: FreeAgentOpeningOfferCommandResponse) => void = () => {};
    mockedGetFreeAgentOpeningOffer.mockImplementation(
      () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    );

    render(<HookHarness gameState={gameState} target={target} />);

    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    fireEvent.change(screen.getByLabelText("Wage"), { target: { value: "4500" } });
    await act(async () => {
      answer(opensAt(7000, 4));
    });

    expect(screen.getByLabelText("Wage")).toHaveValue("4500");
    expect(screen.getByLabelText("Years")).toHaveValue("4");
  });

  // Given a player the backend will not open talks with
  // When the manager opens talks
  // Then the backend's reason is shown, and there is no offer to submit
  it("shows why the backend has no opening offer", async () => {
    const target = createPlayer();
    const gameState = createGameState([target]);
    mockedGetFreeAgentOpeningOffer.mockRejectedValue(
      new Error("be.error.contracts.playerNotFreeAgent"),
    );
    mockedResolveBackendError.mockReturnValue("Not a free agent");

    render(<HookHarness gameState={gameState} target={target} />);

    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => {
      expect(screen.getByRole("status", { name: "Error" })).toHaveTextContent("Not a free agent");
    });
    expect(screen.getByLabelText("Wage")).toHaveValue("");
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));
    expect(mockedOfferFreeAgentContract).not.toHaveBeenCalled();
  });

  // Given the manager opens talks with one player, then with another, before either answer
  // arrives
  // When the first player's opening offer arrives while the form is still empty, then the second's
  // Then the form shows the second player's terms: the first answer, stale, never filled it
  it("ignores an opening offer for a player no longer in talks", async () => {
    const first = createPlayer({ id: "first" });
    const second = createPlayer({ id: "second" });
    const gameState = createGameState([first, second]);
    type Answer = (offer: FreeAgentOpeningOfferCommandResponse) => void;
    const answers = new Map<string, Answer>();
    mockedGetFreeAgentOpeningOffer.mockImplementation(
      (playerId) =>
        new Promise((resolve) => {
          answers.set(playerId, resolve);
        }),
    );

    render(<HookHarness gameState={gameState} target={first} otherTarget={second} />);

    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    fireEvent.click(screen.getByRole("button", { name: "Open other" }));
    await act(async () => {
      answers.get("first")?.(opensAt(9000, 5));
    });
    await act(async () => {
      answers.get("second")?.(opensAt(5000, 2));
    });

    expect(screen.getByLabelText("Wage")).toHaveValue("5000");
    expect(screen.getByLabelText("Years")).toHaveValue("2");
  });

  it("resolves backend errors before storing them", async () => {
    const target = createPlayer();
    const gameState = createGameState([target]);
    mockedOfferFreeAgentContract.mockRejectedValue(
      new Error("be.error.contracts.boardWagePolicy?budget=50000"),
    );
    mockedResolveBackendError.mockReturnValue("Board wage policy");

    render(<HookHarness gameState={gameState} target={target} />);

    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    await waitFor(() => {
      expect(screen.getByLabelText("Wage")).toHaveValue("3000");
    });
    fireEvent.click(screen.getByRole("button", { name: "Submit" }));

    await waitFor(() => {
      expect(mockedResolveBackendError).toHaveBeenCalledWith(
        expect.objectContaining({
          message: "be.error.contracts.boardWagePolicy?budget=50000",
        }),
      );
    });
  });
});
