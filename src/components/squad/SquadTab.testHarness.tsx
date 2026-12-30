import { render } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { vi } from "vitest";
import type { GameStateData, PlayerSelectionOptions } from "../../store/gameStore";
import { resetTacticsLineupCache } from "../../hooks/useTacticsLineupProjection";
import SquadTab from "./SquadTab";
import { riskLevels } from "./SquadTab.testMocks";

/** TEST-ONLY: the render harness the SquadTab suites share. */

export const mockedInvoke = vi.mocked(invoke);

export function resetSquadTabHarness(): void {
  riskLevels.current = {};
  mockedInvoke.mockReset();
  // The club's lineup is one shared answer per revision: an earlier case's unanswered request
  // would stand for this one's.
  resetTacticsLineupCache();
}

export function renderSquadTab(
  gameState: GameStateData,
  opts: {
    onGameUpdate?: (g: GameStateData) => void;
    onSelectPlayer?: (id: string, options?: PlayerSelectionOptions) => void;
    /** The backend's answer to the club's lineup; unanswered (a change of lineup waits) when absent. */
    lineup?: unknown;
  } = {},
) {
  // Prime the initial get_squad fetch so that mockResolvedValue overrides set
  // up by mutation tests don't accidentally serve non-PlayerData[] to the squad
  // loader on mount.
  // By command: the club's lineup is asked for as well, and which of the two asks first is not the
  // test's business.
  mockedInvoke.mockImplementation(async (command: string) => {
    if (command === "get_squad") return gameState.players.filter((p) => p.team_id === "team1");
    if (command === "get_players_page") {
      const own = gameState.players.filter((p) => p.team_id === "team1");
      return { items: own.map((p) => ({ id: p.id })), total: own.length };
    }
    return command === "get_tactics_lineup" ? opts.lineup : undefined;
  });

  render(
    <SquadTab
      gameState={gameState}
      managerId="mgr1"
      onSelectPlayer={opts.onSelectPlayer ?? vi.fn()}
      onGameUpdate={opts.onGameUpdate ?? vi.fn()}
    />,
  );
}
