import { act, render, waitFor } from "@testing-library/react";
import type { InvokeArgs } from "@tauri-apps/api/core";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { i18nReady } from "../../i18n";
import { resetTacticsLineupCache } from "../../hooks/useTacticsLineupProjection";
import type { GameStateData, PlayerData } from "../../store/gameStore";
import TacticsTab from "./TacticsTab";
import { currentGame, fakeBackend, mockedInvoke, resetHarness } from "./TacticsTab.harness";

/**
 * The backend's lineup is asked for once per change of the club, not once per copy of the squad a
 * screen happens to hold: a day advance leaves the Tactics tab's own `get_squad` refresh in flight
 * for a moment, and the key every screen asks the lineup by must not wait for it.
 */

vi.mock("../../hooks/useFamiliarity", async () => {
  const { cannedFamiliarityModule } = await import("../../test-utils/familiarity");
  const { familiarityState } = await import("../../test-utils/tacticsFamiliarityState");
  return cannedFamiliarityModule(
    (playerId) => familiarityState.players.get(playerId) as PlayerData | undefined,
    () => familiarityState.arrived,
  );
});

vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

// Every case mounts the whole TacticsTab with the real i18n; see TacticsTab.preset.test.tsx.
const TACTICS_TAB_CASE_TIMEOUT_MS = 20_000;

const lineupRequests = () =>
  mockedInvoke.mock.calls.filter(([command]) => command === "get_tactics_lineup").length;

describe("TacticsTab and the lineup requests", { timeout: TACTICS_TAB_CASE_TIMEOUT_MS }, () => {
  beforeAll(async () => {
    await i18nReady;
  });

  beforeEach(() => {
    localStorage.clear();
    resetTacticsLineupCache();
    mockedInvoke.mockReset();
    resetHarness();
  });

  /**
   * Given the Tactics tab mounted on a game, its squad refresh answered
   * When the day advances while the next squad refresh is still out, and then the refresh answers
   * Then the backend's lineup was asked for once at the start and exactly once more for the new
   *      day: the squad's arrival is not a change of the club the lineup is asked by.
   */
  it("asks once for the first day and once for a day advance, whatever the squad refresh does", async () => {
    fakeBackend();
    const answerLike = mockedInvoke.getMockImplementation();
    let squadHeld = false;
    let releaseSquad: () => void = () => {};
    const held = new Promise<void>((resolve) => {
      releaseSquad = resolve;
    });
    mockedInvoke.mockImplementation(async (command: string, args?: InvokeArgs) => {
      const answer = await answerLike?.(command, args);
      if (command !== "get_squad") return answer;
      if (squadHeld) await held;
      // The squad as the backend answers it, a little more tired than the game's copy: a key that
      // reads the squad copy would change when it arrives.
      return (answer as PlayerData[]).map((player) => ({
        ...player,
        condition: player.condition - 5,
      }));
    });
    const today = currentGame();
    const tomorrow: GameStateData = {
      ...structuredClone(today),
      clock: { ...today.clock, current_date: "2026-08-02" },
    };
    const { rerender } = render(
      <TacticsTab gameState={today} onSelectPlayer={vi.fn()} onGameUpdate={vi.fn()} />,
    );
    await act(async () => {});
    await waitFor(() => expect(lineupRequests()).toBe(1));

    squadHeld = true;
    rerender(<TacticsTab gameState={tomorrow} onSelectPlayer={vi.fn()} onGameUpdate={vi.fn()} />);
    await waitFor(() => expect(lineupRequests()).toBe(2));
    await act(async () => releaseSquad());
    await act(async () => {});

    expect(lineupRequests()).toBe(2);
  });
});
