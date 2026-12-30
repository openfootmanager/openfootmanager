import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { GameStateData } from "../store/gameStore";
import { useClubAnswer } from "./useClubAnswer";

const ask = vi.fn<() => Promise<string>>();

/** A snapshot of the game: a new object each time, as every change of the game is. */
function game(teamId: string | null, careerToken = 1): GameStateData {
  return { career_token: careerToken, manager: { team_id: teamId } } as GameStateData;
}

function drawAt(gameState: GameStateData | null) {
  return renderHook(({ state }) => useClubAnswer(state, ask, "the board's view"), {
    initialProps: { state: gameState },
  });
}

describe("useClubAnswer", () => {
  beforeEach(() => {
    ask.mockReset();
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  /**
   * Given no game loaded
   * When the hook renders
   * Then nothing is asked and there is no answer
   */
  it("asks nothing with no game loaded", () => {
    const { result } = drawAt(null);

    expect(result.current).toBeNull();
    expect(ask).not.toHaveBeenCalled();
  });

  /**
   * Given a club's answer on screen
   * When the game changes at the same club and the next answer is still on its way
   * Then the last answer stays until the new one lands, so the screen does not blink every day
   */
  it("keeps the club's last answer while the next one is on its way", async () => {
    let answerNext: (value: string) => void = () => {};
    ask.mockResolvedValueOnce("warned");
    ask.mockReturnValueOnce(
      new Promise<string>((resolve) => {
        answerNext = resolve;
      }),
    );
    const { result, rerender } = drawAt(game("a"));
    await waitFor(() => expect(result.current).toBe("warned"));

    rerender({ state: game("a") });
    expect(ask).toHaveBeenCalledTimes(2);
    expect(result.current).toBe("warned");

    await act(async () => answerNext("satisfied"));
    expect(result.current).toBe("satisfied");
  });

  /**
   * Given a club's answer on screen
   * When the manager moves to another club and its answer is still on its way
   * Then the old club's answer is gone at once, and the new club's shows when it lands
   */
  it("drops the old club's answer the moment the manager moves", async () => {
    let answerNext: (value: string) => void = () => {};
    ask.mockResolvedValueOnce("warned");
    ask.mockReturnValueOnce(
      new Promise<string>((resolve) => {
        answerNext = resolve;
      }),
    );
    const { result, rerender } = drawAt(game("a"));
    await waitFor(() => expect(result.current).toBe("warned"));

    rerender({ state: game("b") });
    expect(result.current).toBeNull();

    await act(async () => answerNext("satisfied"));
    expect(result.current).toBe("satisfied");
  });

  /**
   * Given a club's answer on screen
   * When the manager moves to another club and the request for it fails
   * Then the old club's answer does not come back
   */
  it("does not fall back to the old club's answer when the new club's fails", async () => {
    ask.mockResolvedValueOnce("warned");
    ask.mockRejectedValueOnce(new Error("no answer"));
    const { result, rerender } = drawAt(game("a"));
    await waitFor(() => expect(result.current).toBe("warned"));

    rerender({ state: game("b") });
    await waitFor(() => expect(console.error).toHaveBeenCalled());
    expect(result.current).toBeNull();
  });

  /**
   * Given an answer in one career
   * When another career is loaded at a club with the same id
   * Then the first career's answer is not shown in it
   */
  it("does not carry an answer into another career at the same club", async () => {
    ask.mockResolvedValueOnce("warned");
    ask.mockReturnValueOnce(new Promise<string>(() => {}));
    const { result, rerender } = drawAt(game("a", 1));
    await waitFor(() => expect(result.current).toBe("warned"));

    rerender({ state: game("a", 2) });
    expect(result.current).toBeNull();
  });
});
