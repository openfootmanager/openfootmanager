import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import FiredModal from "../components/dashboard/FiredModal";
import i18n, { i18nReady } from "../i18n";
import { type GameStateData, useGameStore } from "../store/gameStore";
import { makeGameState, makeSnapshot } from "../test-utils/matchSimulationScreen";
import MatchSimulation from "./MatchSimulation";

vi.mock("../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../test-utils/positionTable");
  return cannedPositionsModule();
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("../components/match/PreMatchSetup", async () =>
  (await import("../test-utils/matchSimulationScreen")).preMatchSetupModule(),
);
vi.mock("../components/match/MatchLive", async () =>
  (await import("../test-utils/matchSimulationScreen")).matchLiveModule(),
);
vi.mock("../components/match/HalfTimeBreak", async () =>
  (await import("../test-utils/matchSimulationScreen")).halfTimeBreakModule(),
);
vi.mock("../components/match/PostMatchScreen", async () =>
  (await import("../test-utils/matchSimulationScreen")).postMatchScreenModule(),
);
vi.mock("../components/match/RoundDigestScreen", async () =>
  (await import("../test-utils/matchSimulationScreen")).roundDigestScreenModule(),
);
vi.mock("../components/match/PressConference", async () =>
  (await import("../test-utils/matchSimulationScreen")).pressConferenceModule(),
);

const mockedInvoke = vi.mocked(invoke);

/** The game at his club, or after the board took it from him, `revision` writes in. */
function gameOfAManager(options: { isSacked: boolean; revision: number }): GameStateData {
  const game = makeGameState() as unknown as GameStateData;
  return {
    ...game,
    revision: options.revision,
    manager: {
      ...game.manager,
      team_id: options.isSacked ? null : "home1",
      career_history: [
        {
          team_id: "home1",
          team_name: "Home FC",
          start_date: "2026-01-01",
          end_date: options.isSacked ? "2026-08-01" : null,
          matches: 1,
          wins: 0,
          draws: 0,
          losses: 1,
          best_league_position: null,
        },
      ],
    },
  };
}

/**
 * Plays the manager's own match from its setup to the final whistle and goes on past the report.
 * The dashboard is the other route: it has the real letter, over the real store.
 */
async function playTheMatch(options: { isSacked: boolean }): Promise<void> {
  mockedInvoke.mockImplementation(async (command: string) => {
    if (command === "get_match_snapshot") return makeSnapshot();
    if (command === "finish_live_match") {
      return {
        game: gameOfAManager({ isSacked: options.isSacked, revision: 2 }),
        round_summary: null,
        cup_round_summaries: [],
        fired: options.isSacked,
      };
    }
    throw new Error(`unexpected command ${command}`);
  });
  useGameStore.getState().setGameState(gameOfAManager({ isSacked: false, revision: 1 }));
  render(
    <MemoryRouter initialEntries={[{ pathname: "/match", state: { mode: "live" } }]}>
      <Routes>
        <Route path="/match" element={<MatchSimulation />} />
        <Route
          path="/dashboard"
          element={
            <main>
              <h1>Dashboard</h1>
              <FiredModal />
            </main>
          }
        />
      </Routes>
    </MemoryRouter>,
  );
  fireEvent.click(await screen.findByRole("button", { name: "Start" }));
  fireEvent.click(await screen.findByRole("button", { name: "Full Time" }));
}

const LETTER = { name: "You've Been Sacked" };

describe("the board's letter after the manager's own match", (): void => {
  beforeEach(async (): Promise<void> => {
    await i18nReady;
    await i18n.changeLanguage("en");
    mockedInvoke.mockReset();
    useGameStore.getState().clearGame();
  });

  /**
   * Given a manager the board sacks on the day of his match
   * When he finishes the match and goes back to the dashboard
   * Then the letter opens there, naming the club he lost, and not over the match report
   */
  it("opens on the dashboard for a manager sacked that day", async (): Promise<void> => {
    await playTheMatch({ isSacked: true });
    const goOn = await screen.findByRole("button", { name: "Continue" });
    expect(screen.queryByRole("dialog", LETTER)).not.toBeInTheDocument();

    fireEvent.click(goOn);

    expect(await screen.findByRole("dialog", LETTER)).toHaveTextContent("manager of Home FC");
    expect(screen.getByRole("heading", { name: "Dashboard" })).toBeInTheDocument();
  });

  /**
   * Given a manager the board keeps
   * When he finishes his match and goes back to the dashboard
   * Then no letter opens
   */
  it("does not open for a manager who keeps his job", async (): Promise<void> => {
    await playTheMatch({ isSacked: false });

    fireEvent.click(await screen.findByRole("button", { name: "Finish Match" }));

    expect(await screen.findByRole("heading", { name: "Dashboard" })).toBeInTheDocument();
    expect(screen.queryByRole("dialog", LETTER)).not.toBeInTheDocument();
  });
});
