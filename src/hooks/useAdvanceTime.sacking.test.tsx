import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { JSX } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import FiredModal from "../components/dashboard/FiredModal";
import i18n, { i18nReady } from "../i18n";
import type { AdvanceTimeWithModeResponse } from "../services/advanceTimeService";
import { type GameStateData, useGameStore } from "../store/gameStore";
import type { ManagerCareerEntry } from "../store/types";
import { useAdvanceTime } from "./useAdvanceTime";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("react-router-dom", () => ({ useNavigate: () => vi.fn() }));

const mockedInvoke = vi.mocked(invoke);

/** The dashboard as far as a plain Continue goes: the real store, the real letter. */
function Dashboard(): JSX.Element {
  const { gameState, setGameState } = useGameStore();
  const { digestStopReason, handleContinue } = useAdvanceTime(
    setGameState,
    false,
    "live",
    true,
    gameState?.manager.team_id === null,
  );
  return (
    <main>
      <button type="button" onClick={() => void handleContinue()}>
        Next day
      </button>
      <output aria-label="Today">{gameState?.clock.current_date}</output>
      <output aria-label="Digest stop">{digestStopReason?.kind ?? "none"}</output>
      <FiredModal />
    </main>
  );
}

function spell(teamName: string, endDate: string | null): ManagerCareerEntry {
  return {
    team_id: teamName,
    team_name: teamName,
    start_date: "2026-01-01",
    end_date: endDate,
    matches: 0,
    wins: 0,
    draws: 0,
    losses: 0,
    best_league_position: null,
  };
}

/** The game on `day`, its manager at the club of his last spell if that one is still open. */
function gameOn(day: string, ...spells: ManagerCareerEntry[]): GameStateData {
  const current = spells.find((entry) => entry.end_date === null);
  return {
    clock: { current_date: day, start_date: "2026-01-01" },
    manager: {
      id: "manager-1",
      nationality: "GB",
      team_id: current?.team_id ?? null,
      career_history: spells,
    },
    teams: [],
    players: [],
    staff: [],
    news: [],
    messages: [],
    league: null,
  } as unknown as GameStateData;
}

/** What the backend sends for a day that passed. */
function passedDay(action: "advanced" | "fired", game: GameStateData): AdvanceTimeWithModeResponse {
  return {
    action,
    game,
    snapshot: null,
    fixture_index: null,
    competition_id: null,
    fixture_id: null,
    mode: null,
    round_summary: null,
    cup_round_summaries: [],
    results: [],
  };
}

function openDashboardOn(game: GameStateData, ...days: AdvanceTimeWithModeResponse[]): void {
  mockedInvoke.mockImplementation(async (command: string) => {
    if (command === "check_blocking_actions") return [];
    if (command === "advance_time_with_mode") return days.shift();
    throw new Error(`unexpected command ${command}`);
  });
  useGameStore.getState().setGameState(game);
  render(<Dashboard />);
}

async function continueTo(day: string): Promise<void> {
  fireEvent.click(screen.getByRole("button", { name: "Next day" }));
  await waitFor((): void => {
    expect(screen.getByRole("status", { name: "Today" })).toHaveTextContent(day);
  });
}

const LETTER = { name: "You've Been Sacked" };

describe("a plain Continue and the board's letter", (): void => {
  beforeEach(async (): Promise<void> => {
    await i18nReady;
    await i18n.changeLanguage("en");
    mockedInvoke.mockReset();
    useGameStore.getState().clearGame();
  });

  /**
   * Given a manager the board sacks today
   * When he presses Continue
   * Then the letter opens, naming the club he lost, and the day's digest says so too, as they do
   *      after a skip
   */
  it("opens the letter for a manager sacked that day", async (): Promise<void> => {
    openDashboardOn(
      gameOn("2026-07-01", spell("Alpha FC", null)),
      passedDay("fired", gameOn("2026-07-02", spell("Alpha FC", "2026-07-01"))),
    );

    await continueTo("2026-07-02");

    expect(await screen.findByRole("dialog", LETTER)).toHaveTextContent("manager of Alpha FC");
    expect(screen.getByRole("status", { name: "Digest stop" })).toHaveTextContent("fired");
  });

  /**
   * Given a manager who has closed the letter
   * When he continues without a club
   * Then it does not open again
   */
  it("does not open the letter again once it is closed", async (): Promise<void> => {
    openDashboardOn(
      gameOn("2026-07-01", spell("Alpha FC", null)),
      passedDay("fired", gameOn("2026-07-02", spell("Alpha FC", "2026-07-01"))),
      passedDay("advanced", gameOn("2026-07-03", spell("Alpha FC", "2026-07-01"))),
    );
    await continueTo("2026-07-02");
    fireEvent.click(await screen.findByRole("button", { name: "Continue" }));
    expect(screen.queryByRole("dialog", LETTER)).not.toBeInTheDocument();

    await continueTo("2026-07-03");

    expect(screen.queryByRole("dialog", LETTER)).not.toBeInTheDocument();
  });

  /**
   * Given a manager who left his club today, for another or for none
   * When he presses Continue
   * Then no letter opens: the board did not sack him
   */
  it.each([
    { left: "for another club", spells: [spell("Alpha FC", "2026-07-01"), spell("Beta FC", null)] },
    { left: "without a new one", spells: [spell("Alpha FC", "2026-07-01")] },
  ])("opens no letter for a manager who left $left", async ({ spells }): Promise<void> => {
    openDashboardOn(
      gameOn("2026-07-01", ...spells),
      passedDay("advanced", gameOn("2026-07-02", ...spells)),
    );

    await continueTo("2026-07-02");

    expect(screen.queryByRole("dialog", LETTER)).not.toBeInTheDocument();
  });

  /**
   * Given a Continue whose answer is still on its way when an agent loads another career
   * When the answer comes, and says that the old career's manager was sacked
   * Then no letter and no digest open over the new career, whose manager has a club
   */
  it("opens nothing for the manager of a career loaded meanwhile", async (): Promise<void> => {
    let answer = (_day: AdvanceTimeWithModeResponse): void => {};
    const onItsWay = new Promise<AdvanceTimeWithModeResponse>((resolve) => {
      answer = resolve;
    });
    openDashboardOn(gameOn("2026-07-01", spell("Alpha FC", null)));
    mockedInvoke.mockImplementation(async (command: string) =>
      command === "check_blocking_actions" ? [] : onItsWay,
    );
    fireEvent.click(screen.getByRole("button", { name: "Next day" }));
    await waitFor(() =>
      expect(mockedInvoke).toHaveBeenCalledWith("advance_time_with_mode", expect.anything()),
    );

    const loaded = { ...gameOn("2031-01-10", spell("Beta FC", null)), career_token: 9 };
    act(() => useGameStore.getState().setGameState(loaded));
    await act(async () => {
      answer(passedDay("fired", gameOn("2026-07-02", spell("Alpha FC", "2026-07-01"))));
    });

    expect(screen.getByRole("status", { name: "Today" })).toHaveTextContent("2031-01-10");
    expect(screen.queryByRole("dialog", LETTER)).not.toBeInTheDocument();
    expect(screen.getByRole("status", { name: "Digest stop" })).toHaveTextContent("none");
  });
});
