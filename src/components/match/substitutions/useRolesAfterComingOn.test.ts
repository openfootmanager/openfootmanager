import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { PlayerRole } from "../../../store/types";
import { useRolesAfterComingOn } from "./useRolesAfterComingOn";

// A plain double, not `vi.fn()`: a spy records each rejected promise it returns, and that
// bookkeeping must not be what the refusal test ends up reporting.
const service = vi.hoisted(() => ({
  answers: [] as (() => Promise<string>)[],
  calls: [] as [string, string][],
}));
vi.mock("../../../services/liveMatchService", () => ({
  getRoleAfterSubstitution: (offId: string, onId: string) => {
    service.calls.push([offId, onId]);
    const next = service.answers.shift();
    return next ? next() : Promise.resolve("Standard");
  },
}));
const answer = (role: PlayerRole) => () => Promise.resolve(role);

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
    const { result } = renderHook(() =>
      useRolesAfterComingOn([{ offId: "a", onId: "x" }], "minute-58"),
    );

    await waitFor(() => expect(result.current("a", "x")).toBe("Standard"));
    expect(result.current("b", "y")).toBeUndefined();
    expect(service.calls).toEqual([["a", "x"]]);
  });

  /**
   * Given a swap already asked about
   * When the hook is rendered again with the same swap
   * Then the engine is not asked twice.
   */
  it("asks each swap once", async () => {
    service.answers = [answer("Stopper")];
    const { rerender, result } = renderHook(
      ({ revision }) => useRolesAfterComingOn([{ offId: "a", onId: "x" }], revision),
      { initialProps: { revision: "minute-58" } },
    );
    await waitFor(() => expect(result.current("a", "x")).toBe("Stopper"));

    rerender({ revision: "minute-58" });

    expect(service.calls).toHaveLength(1);
  });

  /**
   * Given an answer read at one minute
   * When the match moves on (the revision changes)
   * Then the swap is asked again, and the old answer is not shown meanwhile.
   */
  it("asks again when the match moves on", async () => {
    service.answers = [answer("Stopper"), answer("Standard")];
    const { rerender, result } = renderHook(
      ({ revision }) => useRolesAfterComingOn([{ offId: "a", onId: "x" }], revision),
      { initialProps: { revision: "minute-58" } },
    );
    await waitFor(() => expect(result.current("a", "x")).toBe("Stopper"));

    rerender({ revision: "minute-59" });

    expect(result.current("a", "x")).toBeUndefined();
    await waitFor(() => expect(result.current("a", "x")).toBe("Standard"));
  });

  /**
   * Given the engine refusing the swap
   * When the hook is asked about it
   * Then it answers nothing and does not throw.
   */
  it("answers nothing for a swap the engine refuses", async () => {
    service.answers = [() => Promise.reject(new Error("be.error.liveMatch.playerNotOnBench"))];
    const logged = vi.spyOn(console, "error").mockImplementation(() => {});
    const { result } = renderHook(() =>
      useRolesAfterComingOn([{ offId: "a", onId: "x" }], "minute-58"),
    );

    await waitFor(() => expect(logged).toHaveBeenCalled());
    expect(result.current("a", "x")).toBeUndefined();
  });

  /**
   * Given a question asked at one revision and not yet answered
   * When the revision changes and then returns to the same string, and the first reply arrives last
   * Then the first reply is dropped: only the visit now current supplies the answer.
   */
  it("drops a late reply from an earlier visit to the same revision", async () => {
    let lateReply: (role: PlayerRole) => void = () => undefined;
    service.answers = [
      () => new Promise<string>((resolve) => (lateReply = resolve as (role: PlayerRole) => void)),
      answer("Standard"),
      answer("Standard"),
    ];
    const { rerender, result } = renderHook(
      ({ revision }) => useRolesAfterComingOn([{ offId: "a", onId: "x" }], revision),
      { initialProps: { revision: "4-4-2" } },
    );
    rerender({ revision: "5-3-2" });
    await waitFor(() => expect(result.current("a", "x")).toBe("Standard"));
    rerender({ revision: "4-4-2" });
    await waitFor(() => expect(service.calls).toHaveLength(3));
    await waitFor(() => expect(result.current("a", "x")).toBe("Standard"));

    // Let the late reply be handled completely (its state update included) before looking.
    await act(async () => {
      lateReply("AnchorMan");
      await new Promise((resolve) => setTimeout(resolve, 0));
    });

    expect(result.current("a", "x")).toBe("Standard");
  });
});
