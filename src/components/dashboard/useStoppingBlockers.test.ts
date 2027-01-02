import { act, renderHook } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { GameStateData } from "../../store/gameStore";
import { createGameState } from "../../test-utils/staffFixtures";
import { useStoppingBlockers } from "./useStoppingBlockers";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const mockedInvoke = vi.mocked(invoke);

/** The game at `revision`: a new object each time, as the store holds after every edit of it. */
function gameAt(revision: number, overrides: Partial<GameStateData> = {}): GameStateData {
  return { ...createGameState([]), career_token: 17, revision, ...overrides };
}

async function drawn(game: GameStateData) {
  const hook = renderHook(({ state }) => useStoppingBlockers(state), {
    initialProps: { state: game },
  });
  await act(async () => {});
  return hook;
}

describe("useStoppingBlockers", () => {
  beforeEach(() => {
    mockedInvoke.mockReset().mockResolvedValue([]);
  });

  /**
   * Given the dashboard drawn with its answer
   * When a message is read, which leaves the game's revision where it was
   * Then the backend is not asked again
   */
  it("asks nothing more when only the inbox was edited", async () => {
    const { rerender } = await drawn(gameAt(4));

    await act(async () => rerender({ state: gameAt(4, { messages: [] }) }));

    expect(mockedInvoke).toHaveBeenCalledTimes(1);
  });

  /**
   * Given the dashboard drawn with its answer
   * When the game moves to its next revision, as it does when the eleven is saved
   * Then the backend is asked again
   */
  it("asks again when the game's revision moves", async () => {
    const { rerender } = await drawn(gameAt(4));

    await act(async () => rerender({ state: gameAt(5) }));

    expect(mockedInvoke).toHaveBeenCalledTimes(2);
  });
});
