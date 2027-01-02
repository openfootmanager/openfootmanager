import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { PlayerRole } from "../../../store/types";
import type { MatchSnapshot } from "../types";
import { type ConfirmOutcome, confirmChanges } from "./confirmChanges";
import { useStagedConfirm } from "./useStagedConfirm";

vi.mock("./confirmChanges", () => ({ confirmChanges: vi.fn() }));
const mockedConfirm = vi.mocked(confirmChanges);

const swap = (offId: string, onId: string) => ({ kind: "swap", offId, onId }) as const;

const NO_ROLES: Record<string, PlayerRole[]> = {};

function hook(
  onClose: () => void = () => undefined,
  admittedRoles: Record<string, PlayerRole[]> = NO_ROLES,
) {
  return renderHook(
    ({ admitted, pending }) =>
      useStagedConfirm({
        side: "Home",
        onSnapshot: (_snapshot: MatchSnapshot) => undefined,
        onClose,
        onSettled: () => undefined,
        admittedRoles: admitted,
        formationPending: pending ?? false,
      }),
    {
      initialProps: { admitted: admittedRoles } as {
        admitted: Record<string, PlayerRole[]>;
        pending?: boolean;
      },
    },
  );
}

/** A confirmation the test settles by hand, so the plan can be poked while it is in flight. */
function pendingConfirmation() {
  let settle: (outcome: ConfirmOutcome) => void = () => undefined;
  mockedConfirm.mockReturnValue(new Promise<ConfirmOutcome>((resolve) => (settle = resolve)));
  return (outcome: ConfirmOutcome) => settle(outcome);
}

beforeEach(() => {
  // A block body: a `mockReset()` the arrow returned would be run as this hook's cleanup, and by
  // then it is the pending confirmation the last test left, which never settles.
  mockedConfirm.mockReset();
});

describe("useStagedConfirm while a confirmation is in flight", () => {
  /**
   * Given a swap staged and its confirmation sent but not yet answered
   * When another swap is staged, and then a role, the first swap taken back and everything
   *      discarded
   * Then the plan is still the one that was sent: a change made now would be shown, and then lost
   *      when the answer replaces the plan.
   */
  it("ignores every change to the plan until the engine has answered", () => {
    pendingConfirmation();
    const { result } = hook();
    act(() => result.current.stageSwap("a", "x", 3));
    act(() => result.current.confirm());
    expect(result.current.busy).toBe(true);

    act(() => result.current.stageSwap("b", "y", 3));
    act(() => result.current.stageRole("c", "Stopper", "Standard"));
    act(() => result.current.unstage(swap("a", "x")));
    act(() => result.current.discardAll());

    expect(result.current.plan).toEqual([swap("a", "x")]);
  });

  /**
   * Given the leave prompt open and its confirmation sent but not yet answered
   * When Keep editing is chosen
   * Then the prompt stays: going back to editing would let the plan change under the answer.
   */
  it("keeps the leave prompt up until the engine has answered", () => {
    pendingConfirmation();
    const { result } = hook();
    act(() => result.current.stageSwap("a", "x", 3));
    act(() => result.current.requestClose());
    expect(result.current.leaving).toBe(true);
    act(() => result.current.confirm());

    act(() => result.current.keepEditing());

    expect(result.current.leaving).toBe(true);
  });

  /**
   * Given a confirmation that has been answered with every change taken
   * When the next change is staged
   * Then staging works again.
   */
  it("stages again once the engine has answered", async () => {
    const settle = pendingConfirmation();
    const { result } = hook();
    act(() => result.current.stageSwap("a", "x", 3));
    act(() => result.current.confirm());

    await act(async () => {
      settle({ appliedCount: 1, total: 1, remaining: [] });
    });
    act(() => result.current.stageSwap("b", "y", 3));

    expect(result.current.busy).toBe(false);
    expect(result.current.plan).toEqual([swap("b", "y")]);
  });
});

describe("useStagedConfirm leaving with nothing left to send", () => {
  /**
   * Given the leave prompt open over one staged swap, and that swap taken back
   * When "Confirm and close" is pressed
   * Then the screen closes without sending anything: leaving is what was asked.
   */
  it("closes without sending when the last change was taken back under the leave prompt", () => {
    const onClose = vi.fn();
    const { result } = hook(onClose);
    act(() => result.current.stageSwap("a", "x", 3));
    act(() => result.current.requestClose());
    act(() => result.current.unstage(swap("a", "x")));
    expect(result.current.leaving).toBe(true);

    act(() => result.current.confirm());

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(mockedConfirm).not.toHaveBeenCalled();
  });

  /**
   * Given nothing staged and the leave prompt not open
   * When the confirm shortcut is used
   * Then nothing happens: the manager did not ask to leave.
   */
  it("does nothing on confirm with nothing staged and no one leaving", () => {
    const onClose = vi.fn();
    const { result } = hook(onClose);

    act(() => result.current.confirm());

    expect(onClose).not.toHaveBeenCalled();
    expect(mockedConfirm).not.toHaveBeenCalled();
  });
});

describe("useStagedConfirm when the engine's admitted roles change", () => {
  /**
   * Given a role staged for a starter his slot admitted
   * When a new answer no longer admits it (a formation change moved him)
   * Then the staged role is dropped, so confirming does not send what the engine will refuse.
   */
  it("drops a staged role the refreshed admitted roles refuse", () => {
    const { result, rerender } = hook(undefined, { c: ["Standard", "AttackingFB"] });
    act(() => result.current.stageRole("c", "AttackingFB", "Standard"));
    expect(result.current.plan).toHaveLength(1);

    rerender({ admitted: { c: ["Standard", "Stopper"] } });

    expect(result.current.plan).toEqual([]);
  });

  /**
   * Given a staged role and a swap
   * When a new answer still admits the role
   * Then the plan is untouched.
   */
  it("keeps a staged role the refreshed admitted roles still admit", () => {
    const { result, rerender } = hook(undefined, { c: ["Standard", "AttackingFB"] });
    act(() => result.current.stageRole("c", "AttackingFB", "Standard"));
    act(() => result.current.stageSwap("a", "x", 3));
    const before = result.current.plan;

    rerender({ admitted: { c: ["Standard", "AttackingFB", "DefensiveFB"] } });

    expect(result.current.plan).toBe(before);
  });

  /**
   * Given a confirmation in flight
   * When a new answer refuses a role of the plan it is sending
   * Then the plan is not touched until the engine has answered: the answer replaces it.
   */
  it("leaves the plan alone while a confirmation is in flight", () => {
    pendingConfirmation();
    const { result, rerender } = hook(undefined, { c: ["Standard", "AttackingFB"] });
    act(() => result.current.stageRole("c", "AttackingFB", "Standard"));
    act(() => result.current.confirm());
    expect(result.current.busy).toBe(true);

    rerender({ admitted: { c: ["Standard"] } });

    expect(result.current.plan).toHaveLength(1);
  });

  /**
   * Given a staged role, and two formation changes asked in quick succession
   * When the first answer refuses the role while the second is still pending, and the second
   *      answer admits it again
   * Then the pick is kept: an intermediate formation does not decide it.
   */
  it("keeps a staged role that only an intermediate formation refuses", () => {
    const { result, rerender } = hook(undefined, { c: ["Standard", "AttackingFB"] });
    act(() => result.current.stageRole("c", "AttackingFB", "Standard"));
    rerender({ admitted: { c: ["Standard", "AttackingFB"] }, pending: true });

    rerender({ admitted: { c: ["Standard"] }, pending: true });
    rerender({ admitted: { c: ["Standard", "AttackingFB"] }, pending: false });

    expect(result.current.plan).toEqual([{ kind: "role", playerId: "c", role: "AttackingFB" }]);
  });

  /**
   * Given a staged role and two formation changes asked in quick succession
   * When the second, final answer refuses the role
   * Then it is dropped once nothing is pending.
   */
  it("drops a staged role the final formation refuses once nothing is pending", () => {
    const { result, rerender } = hook(undefined, { c: ["Standard", "AttackingFB"] });
    act(() => result.current.stageRole("c", "AttackingFB", "Standard"));
    rerender({ admitted: { c: ["Standard", "AttackingFB"] }, pending: true });
    rerender({ admitted: { c: ["Standard"] }, pending: true });
    expect(result.current.plan).toHaveLength(1);

    rerender({ admitted: { c: ["Standard"] }, pending: false });

    expect(result.current.plan).toEqual([]);
  });

  /**
   * Given a staged role the first of two formation changes refuses
   * When the second request fails, so nothing is pending and the admitted roles are the same
   *      object as before
   * Then the role stays while a request is pending and goes once nothing is: ending the wait is
   *      itself enough to reconcile.
   */
  it("reconciles when the wait ends with the same admitted roles", () => {
    const refusing: Record<string, PlayerRole[]> = { c: ["Standard"] };
    const { result, rerender } = hook(undefined, { c: ["Standard", "AttackingFB"] });
    act(() => result.current.stageRole("c", "AttackingFB", "Standard"));
    rerender({ admitted: refusing, pending: true });
    expect(result.current.plan).toHaveLength(1);

    rerender({ admitted: refusing, pending: false });

    expect(result.current.plan).toEqual([]);
  });
});
