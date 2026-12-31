import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { SquadFitness } from "../services/squadService";
import type { GameStateData } from "../store/gameStore";
import { createSquadFitness } from "../test-utils/factories";
import { createGameState } from "../test-utils/staffFixtures";
import { useSquadFitness } from "./useSquadFitness";

vi.mock("../services/squadService", () => ({ getSquadFitness: vi.fn() }));

const { getSquadFitness } = await import("../services/squadService");
const mockedFitness = vi.mocked(getSquadFitness);

const fitness = (average: number): SquadFitness =>
  createSquadFitness({ average_condition: average });

const game: GameStateData = { ...createGameState([]), career_token: 17, revision: 1 };

beforeEach(() => {
  mockedFitness.mockReset();
});

describe("useSquadFitness", () => {
  /**
   * Given the backend's summary for the squad
   * When the hook mounts
   * Then it is null until the answer, then the backend's figures as they are.
   */
  it("reads the backend's summary", async () => {
    mockedFitness.mockResolvedValue(fitness(72));

    const { result } = renderHook(useSquadFitness, { initialProps: game });
    expect(result.current).toBeNull();

    await waitFor(() => expect(result.current?.average_condition).toBe(72));
  });

  /**
   * Given a newer revision of the game (a day passed)
   * When the hook renders with it
   * Then the backend is asked again, and the last answer stays until the new one lands.
   */
  it("asks again when the game changes and keeps the last answer meanwhile", async () => {
    mockedFitness
      .mockResolvedValueOnce(fitness(72))
      .mockReturnValueOnce(new Promise<SquadFitness | null>(() => {}));
    const { result, rerender } = renderHook(useSquadFitness, { initialProps: game });
    await waitFor(() => expect(result.current?.average_condition).toBe(72));

    rerender(game);
    expect(mockedFitness).toHaveBeenCalledTimes(1);
    rerender({ ...game, revision: 2 });

    await waitFor(() => expect(mockedFitness).toHaveBeenCalledTimes(2));
    expect(result.current?.average_condition).toBe(72);
  });

  /** Given a club's figures, when the career or club changes, then the old figures go at once. */
  it.each([
    { change: "career", next: { ...game, career_token: 18 } },
    { change: "club", next: { ...game, manager: { ...game.manager, team_id: "team-2" } } },
  ])("clears fitness while waiting for a different $change", async ({ next }) => {
    mockedFitness
      .mockResolvedValueOnce(fitness(72))
      .mockReturnValueOnce(new Promise<SquadFitness | null>(() => {}));
    const { result, rerender } = renderHook(useSquadFitness, { initialProps: game });
    await waitFor(() => expect(result.current?.average_condition).toBe(72));

    rerender(next);
    expect(mockedFitness).toHaveBeenCalledTimes(2);
    expect(result.current).toBeNull();
  });

  /**
   * Given a first request still pending when the game changes and a second request answers first
   * When the first request, which belongs to the old game, answers last
   * Then its answer is dropped: the screen keeps the newer game's figures.
   */
  it("ignores a late answer to a request the game has moved past", async () => {
    let answerFirst: (value: SquadFitness) => void = () => {};
    mockedFitness
      .mockReturnValueOnce(
        new Promise<SquadFitness | null>((resolve) => {
          answerFirst = resolve;
        }),
      )
      .mockResolvedValueOnce(fitness(55));
    const { result, rerender } = renderHook(useSquadFitness, { initialProps: game });
    rerender({ ...game, revision: 2 });
    await waitFor(() => expect(result.current?.average_condition).toBe(55));

    await act(async () => {
      answerFirst(fitness(20));
    });

    expect(result.current?.average_condition).toBe(55);
  });

  /**
   * Given an answer for the current club
   * When the next request at that club fails
   * Then the previous figures are cleared.
   */
  it("clears the answer when a request fails", async () => {
    const quiet = vi.spyOn(console, "error").mockImplementation(() => {});
    mockedFitness.mockResolvedValueOnce(fitness(72)).mockRejectedValueOnce(new Error("offline"));
    const { result, rerender } = renderHook(useSquadFitness, { initialProps: game });
    await waitFor(() => expect(result.current?.average_condition).toBe(72));

    rerender({ ...game, revision: 2 });

    await waitFor(() => expect(result.current).toBeNull());
    quiet.mockRestore();
  });
});
