import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { MatchSnapshot } from "../types";
import { type ConfirmOutcome, confirmChanges } from "./confirmChanges";
import { useStagedConfirm } from "./useStagedConfirm";

vi.mock("./confirmChanges", () => ({ confirmChanges: vi.fn() }));
const mockedConfirm = vi.mocked(confirmChanges);

const swap = (offId: string, onId: string) => ({ kind: "swap", offId, onId }) as const;

function hook(onClose: () => void = () => undefined) {
  return renderHook(() =>
    useStagedConfirm({
      side: "Home",
      onSnapshot: (_snapshot: MatchSnapshot) => undefined,
      onClose,
      onSettled: () => undefined,
    }),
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
