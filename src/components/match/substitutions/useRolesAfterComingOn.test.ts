import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { SwapPair } from "../../../services/liveMatchService";
import type { PlayerRole } from "../../../store/types";
import { useRolesAfterComingOn } from "./useRolesAfterComingOn";

// A plain double, not `vi.fn()`: a spy records each rejected promise it returns, and that
// bookkeeping must not be what the refusal test ends up reporting.
type Answer = () => Promise<(PlayerRole | null)[]>;
const service = vi.hoisted(() => ({
  answers: [] as (() => Promise<(string | null)[]>)[],
  calls: [] as { offId: string; onId: string }[][],
}));
vi.mock("../../../services/liveMatchService", () => ({
  getRolesAfterSubstitutions: (swaps: { offId: string; onId: string }[]) => {
    service.calls.push(swaps);
    const next = service.answers.shift();
    return next ? next() : Promise.resolve(swaps.map(() => "Standard"));
  },
}));
const answer =
  (...roles: (PlayerRole | null)[]): Answer =>
  () =>
    Promise.resolve(roles);

const A: SwapPair = { offId: "a", onId: "x" };
const B: SwapPair = { offId: "b", onId: "y" };
const C: SwapPair = { offId: "c", onId: "z" };

beforeEach(() => {
  service.answers = [];
  service.calls = [];
  vi.spyOn(console, "error").mockImplementation(() => {});
});

describe("useRolesAfterComingOn", () => {
  /**
   * Given a swap the engine says leaves the substitute on Standard
   * When the hook is asked about it
   * Then roleAfter answers the engine's role, and nothing for a swap it was not asked about.
   */
  it("answers the engine's role for a swap", async () => {
    service.answers = [answer("Standard")];
    const { result } = renderHook(() => useRolesAfterComingOn([A], "minute-58"));

    await waitFor(() => expect(result.current("a", "x")).toBe("Standard"));
    expect(result.current("b", "y")).toBeUndefined();
    expect(service.calls).toEqual([[A]]);
  });

  /**
   * Given two swaps lined up, the second meeting the state the first leaves
   * When the hook is asked about them
   * Then the engine is asked once, for both in order, and each swap gets the role of its place in
   *      the chain.
   */
  it("asks the engine for the whole chain at once and answers each swap from its place", async () => {
    service.answers = [answer("SweeperKeeper", "Standard")];
    const { result } = renderHook(() => useRolesAfterComingOn([A, B], "minute-58"));

    await waitFor(() => expect(result.current("b", "y")).toBe("Standard"));
    expect(result.current("a", "x")).toBe("SweeperKeeper");
    expect(service.calls).toEqual([[A, B]]);
  });

  /**
   * Given the answers for the chain A then B
   * When the chain becomes C then B (the same pair after another swap)
   * Then B's old answer is not shown for it: a swap's role depends on the swaps before it, so it is
   *      asked again, and C's and B's new answers are the ones given.
   */
  it("does not reuse a swap's answer after a different chain", async () => {
    service.answers = [answer("SweeperKeeper", "Stopper"), answer("Standard", "Standard")];
    const { rerender, result } = renderHook(({ pairs }) => useRolesAfterComingOn(pairs, "m"), {
      initialProps: { pairs: [A, B] },
    });
    await waitFor(() => expect(result.current("b", "y")).toBe("Stopper"));

    rerender({ pairs: [C, B] });

    expect(result.current("b", "y")).toBeUndefined();
    await waitFor(() => expect(result.current("b", "y")).toBe("Standard"));
    expect(service.calls).toEqual([
      [A, B],
      [C, B],
    ]);
  });

  /**
   * Given a chain already asked about
   * When the hook is rendered again with the same chain
   * Then the engine is not asked twice.
   */
  it("asks each chain once", async () => {
    service.answers = [answer("Stopper")];
    const { rerender, result } = renderHook(
      ({ revision }) => useRolesAfterComingOn([A], revision),
      { initialProps: { revision: "minute-58" } },
    );
    await waitFor(() => expect(result.current("a", "x")).toBe("Stopper"));

    rerender({ revision: "minute-58" });

    expect(service.calls).toHaveLength(1);
  });

  /**
   * Given an answer read at one minute
   * When the match moves on (the revision changes)
   * Then the chain is asked again, and the old answer is not shown meanwhile.
   */
  it("asks again when the match moves on", async () => {
    service.answers = [answer("Stopper"), answer("Standard")];
    const { rerender, result } = renderHook(
      ({ revision }) => useRolesAfterComingOn([A], revision),
      { initialProps: { revision: "minute-58" } },
    );
    await waitFor(() => expect(result.current("a", "x")).toBe("Stopper"));

    rerender({ revision: "minute-59" });

    expect(result.current("a", "x")).toBeUndefined();
    await waitFor(() => expect(result.current("a", "x")).toBe("Standard"));
  });

  /**
   * Given the engine refusing the first swap of a chain (null, and null after it)
   * When the hook is asked about them
   * Then it answers nothing for either.
   */
  it("answers nothing for a swap the engine would refuse, nor the ones after it", async () => {
    service.answers = [answer(null, null)];
    const { result } = renderHook(() => useRolesAfterComingOn([A, B], "minute-58"));

    await waitFor(() => expect(service.calls).toHaveLength(1));
    await act(async () => {
      await Promise.resolve();
    });
    expect(result.current("a", "x")).toBeUndefined();
    expect(result.current("b", "y")).toBeUndefined();
  });

  /**
   * Given the engine failing to answer
   * When the hook is asked about a chain
   * Then it answers nothing and does not throw.
   */
  it("answers nothing when the engine cannot be asked", async () => {
    service.answers = [() => Promise.reject(new Error("be.error.noActiveLiveMatch"))];
    const logged = vi.spyOn(console, "error").mockImplementation(() => {});
    const { result } = renderHook(() => useRolesAfterComingOn([A], "minute-58"));

    await waitFor(() => expect(logged).toHaveBeenCalled());
    expect(result.current("a", "x")).toBeUndefined();
  });

  /**
   * Given a question asked at one revision and not yet answered
   * When the revision changes and then returns to the same string, and the first reply arrives last
   * Then the first reply is dropped: only the visit now current supplies the answer.
   */
  it("drops a late reply from an earlier visit to the same revision", async () => {
    let lateReply: (roles: (PlayerRole | null)[]) => void = () => undefined;
    service.answers = [
      () =>
        new Promise<(string | null)[]>(
          (resolve) => (lateReply = resolve as (roles: (PlayerRole | null)[]) => void),
        ),
      answer("Standard"),
      answer("Standard"),
    ];
    const { rerender, result } = renderHook(
      ({ revision }) => useRolesAfterComingOn([A], revision),
      { initialProps: { revision: "4-4-2" } },
    );
    rerender({ revision: "5-3-2" });
    await waitFor(() => expect(result.current("a", "x")).toBe("Standard"));
    rerender({ revision: "4-4-2" });
    await waitFor(() => expect(service.calls).toHaveLength(3));
    await waitFor(() => expect(result.current("a", "x")).toBe("Standard"));

    // Let the late reply be handled completely (its state update included) before looking.
    await act(async () => {
      lateReply(["AnchorMan"]);
      await new Promise((resolve) => setTimeout(resolve, 0));
    });

    expect(result.current("a", "x")).toBe("Standard");
  });
});
