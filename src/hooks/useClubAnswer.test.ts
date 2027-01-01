import { act, renderHook } from "@testing-library/react";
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

/** Every request asked, in order, each answered or refused when the test says so. */
function controlRequests() {
  const requests: { resolve: (value: string) => void; reject: (error: Error) => void }[] = [];
  ask.mockImplementation(
    () => new Promise<string>((resolve, reject) => requests.push({ resolve, reject })),
  );
  return requests;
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

    expect(result.current.value).toBeNull();
    expect(ask).not.toHaveBeenCalled();
  });

  /**
   * Given a club's answer on screen
   * When the game changes at the same club and the next answer is still on its way
   * Then the last answer stays until the new one lands, so the screen does not blink every day
   */
  it("keeps the club's last answer while the next one is on its way", async () => {
    const requests = controlRequests();
    const { result, rerender } = drawAt(game("a"));
    await act(async () => requests[0]?.resolve("warned"));

    rerender({ state: game("a") });
    expect(requests).toHaveLength(2);
    expect(result.current.value).toBe("warned");

    await act(async () => requests[1]?.resolve("satisfied"));
    expect(result.current.value).toBe("satisfied");
  });

  /**
   * Given a club's answer on screen
   * When the game changes at the same club and the request for it fails
   * Then the old answer goes: a warning the board may have lifted is not shown as current
   */
  it("drops the last answer when the request that would replace it fails", async () => {
    const requests = controlRequests();
    const { result, rerender } = drawAt(game("a"));
    await act(async () => requests[0]?.resolve("warned"));

    rerender({ state: game("a") });
    await act(async () => requests[1]?.reject(new Error("no answer")));
    expect(result.current.value).toBeNull();

    rerender({ state: game("a") });
    await act(async () => requests[2]?.resolve("satisfied"));
    expect(result.current.value).toBe("satisfied");
  });

  /**
   * Given a club's answer on screen
   * When the manager moves to another club and its answer is still on its way
   * Then the old club's answer is gone at once, and the new club's shows when it lands
   */
  it("drops the old club's answer the moment the manager moves", async () => {
    const requests = controlRequests();
    const { result, rerender } = drawAt(game("a"));
    await act(async () => requests[0]?.resolve("warned"));

    rerender({ state: game("b") });
    expect(result.current.value).toBeNull();

    await act(async () => requests[1]?.resolve("satisfied"));
    expect(result.current.value).toBe("satisfied");
  });

  /**
   * Given an answer in one career
   * When another career is loaded at a club with the same id
   * Then the first career's answer is not shown in it
   */
  it("does not carry an answer into another career at the same club", async () => {
    const requests = controlRequests();
    const { result, rerender } = drawAt(game("a", 1));
    await act(async () => requests[0]?.resolve("warned"));

    rerender({ state: game("a", 2) });
    expect(result.current.value).toBeNull();
  });

  /**
   * Given a club's answer on screen, and then another club's or another career's still on its way
   * When the manager is back at the first club before that one has answered
   * Then the first club's old answer does not return: a new appointment starts with no warning, and
   *      only its own answer says otherwise
   */
  it.each([
    { by: "club", away: game("b") },
    { by: "career", away: game("a", 2) },
    { by: "spell out of work", away: game(null) },
  ])("forgets an answer once left behind by another $by", async ({ away }) => {
    const requests = controlRequests();
    const { result, rerender } = drawAt(game("a"));
    await act(async () => requests[0]?.resolve("warned"));

    rerender({ state: away });
    rerender({ state: game("a") });
    expect(requests).toHaveLength(3);
    expect(result.current).toEqual({ value: null, settled: false });

    await act(async () => requests[2]?.resolve("satisfied"));
    expect(result.current.value).toBe("satisfied");
  });

  /**
   * Given a club whose first request is still out
   * When it fails, when the next one is out, and when the manager then moves
   * Then the answer is settled from the failure on, though it has no value, until the club changes:
   *      a screen can tell an answer that is missing from one on its way
   */
  it("is settled once a request has come back, even with a failure", async () => {
    const requests = controlRequests();
    const { result, rerender } = drawAt(game("a"));
    expect(result.current).toEqual({ value: null, settled: false });

    await act(async () => requests[0]?.reject(new Error("no answer")));
    expect(result.current).toEqual({ value: null, settled: true });
    rerender({ state: game("a") });
    expect(result.current).toEqual({ value: null, settled: true });

    rerender({ state: game("b") });
    expect(result.current).toEqual({ value: null, settled: false });
  });

  /**
   * Given a request still out when the game changes: at the same club, to another club, or to
   *       another career
   * When the newer request is answered first and the older one after it, with an answer or a
   *      failure
   * Then the newer answer stays on screen: the older one is of a game that is gone
   */
  it.each(
    [
      { change: "at the same club", next: game("a") },
      { change: "to another club", next: game("b") },
      { change: "to another career", next: game("a", 2) },
    ].flatMap((moved) => [
      { ...moved, lateReply: "answer" },
      { ...moved, lateReply: "failure" },
    ]),
  )(
    "ignores a late $lateReply to a request the game has moved past, $change",
    async ({ next, lateReply }) => {
      const requests = controlRequests();
      const { result, rerender } = drawAt(game("a"));
      rerender({ state: next });

      await act(async () => requests[1]?.resolve("satisfied"));
      expect(result.current.value).toBe("satisfied");

      await act(async () =>
        lateReply === "answer"
          ? requests[0]?.resolve("warned")
          : requests[0]?.reject(new Error("no answer")),
      );
      expect(result.current.value).toBe("satisfied");
    },
  );

  /** Draws the hook told what has changed by a plain number, and not by the game itself. */
  function drawRevision(gameState: GameStateData, revision: number) {
    return renderHook(
      ({ state, change }) => useClubAnswer(state, ask, "the board's view", change),
      { initialProps: { state: gameState, change: revision } },
    );
  }

  /**
   * Given an answer asked for by revision
   * When the game on screen is a new object at the same revision
   * Then nothing is asked again: a redraw is not a change of the game
   */
  it("does not ask again for a new object at the same revision", async () => {
    ask.mockResolvedValue("warned");
    const { rerender } = drawRevision(game("a"), 1);
    await act(async () => {});

    await act(async () => rerender({ state: game("a"), change: 1 }));

    expect(ask).toHaveBeenCalledTimes(1);
  });

  /**
   * Given an answer asked for by revision
   * When the revision moves
   * Then it is asked again
   */
  it("asks again when the revision moves", async () => {
    ask.mockResolvedValue("warned");
    const { rerender } = drawRevision(game("a"), 1);
    await act(async () => {});

    await act(async () => rerender({ state: game("a"), change: 2 }));

    expect(ask).toHaveBeenCalledTimes(2);
  });

  /**
   * Given an answer asked for by revision
   * When another career is loaded that stands at the same revision
   * Then it is asked for the new career
   */
  it("asks again for another career at the same revision", async () => {
    ask.mockResolvedValue("warned");
    const { rerender } = drawRevision(game("a", 1), 1);
    await act(async () => {});

    await act(async () => rerender({ state: game("a", 2), change: 1 }));

    expect(ask).toHaveBeenCalledTimes(2);
  });
});
