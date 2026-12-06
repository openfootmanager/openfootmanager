import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { useTacticsDrag } from "./useTacticsDrag";
import type { ResolveCtx } from "./dragResolve";

const ctx: ResolveCtx = {
  slotOccupant: (i) => (i === 5 ? "cm" : null),
  isGoalkeeperSlot: () => false,
  isGoalkeeper: () => false,
  isEligible: () => true,
};

function fakePointer(x: number, y: number): React.PointerEvent {
  return { clientX: x, clientY: y, pointerId: 1, isPrimary: true } as React.PointerEvent;
}
function firePointerMove(x: number, y: number) {
  document.dispatchEvent(new PointerEvent("pointermove", { clientX: x, clientY: y, bubbles: true }));
}
function firePointerUp(x: number, y: number) {
  document.dispatchEvent(new PointerEvent("pointerup", { clientX: x, clientY: y, bubbles: true }));
}

describe("useTacticsDrag", () => {
  /**
   * Given 未开始拖拽
   * When 查询状态
   * Then dragging 为 null。
   */
  it("starts idle", () => {
    const { result } = renderHook(() =>
      useTacticsDrag({ onDrop: vi.fn(), onSelect: vi.fn(), hitTest: () => null, resolveCtx: ctx }),
    );
    expect(result.current.dragging).toBeNull();
  });

  /**
   * Given beginDrag 后位移未超阈值就 pointerup
   * When 结束
   * Then 触发 onSelect（点击），不触发 onDrop。
   */
  it("treats a sub-threshold release as a click", () => {
    const onSelect = vi.fn();
    const onDrop = vi.fn();
    const { result } = renderHook(() =>
      useTacticsDrag({ onDrop, onSelect, hitTest: () => null, thresholdPx: 4, resolveCtx: ctx }),
    );
    act(() => result.current.beginDrag({ kind: "bench", playerId: "p" }, fakePointer(10, 10)));
    act(() => firePointerMove(12, 11)); // 位移 < 4px
    act(() => firePointerUp(12, 11));
    expect(onSelect).toHaveBeenCalledWith("p");
    expect(onDrop).not.toHaveBeenCalled();
  });

  /**
   * Given beginDrag 后位移超阈值并落到某槽
   * When pointerup
   * Then 触发 onDrop（resolveDrop 的结果），不触发 onSelect。
   */
  it("drops on the hit-tested target past the threshold", () => {
    const onDrop = vi.fn();
    const onSelect = vi.fn();
    const { result } = renderHook(() =>
      useTacticsDrag({
        onDrop,
        onSelect,
        thresholdPx: 4,
        hitTest: () => ({ kind: "slot", slotIndex: 5 }),
        resolveCtx: ctx,
      }),
    );
    act(() =>
      result.current.beginDrag({ kind: "starter", playerId: "lb", fromSlot: 1 }, fakePointer(10, 10)),
    );
    act(() => firePointerMove(50, 50)); // 超阈值
    act(() => firePointerUp(50, 50));
    expect(onDrop).toHaveBeenCalledWith({ type: "swap", a: 1, b: 5 });
    expect(onSelect).not.toHaveBeenCalled();
  });

  /**
   * Given 超阈值但落点命中为 null（球场外）
   * When pointerup
   * Then onDrop 收到 none（取消）。
   */
  it("resolves a past-threshold release with no hit as none", () => {
    const onDrop = vi.fn();
    const { result } = renderHook(() =>
      useTacticsDrag({
        onDrop,
        onSelect: vi.fn(),
        thresholdPx: 4,
        hitTest: () => null,
        resolveCtx: ctx,
      }),
    );
    act(() =>
      result.current.beginDrag({ kind: "starter", playerId: "lb", fromSlot: 1 }, fakePointer(10, 10)),
    );
    act(() => firePointerMove(50, 50));
    act(() => firePointerUp(50, 50));
    expect(onDrop).toHaveBeenCalledWith({ type: "none" });
  });

  /**
   * Given 拖拽中
   * When 查询 ghost
   * Then 超阈值后 ghost 跟随指针坐标。
   */
  it("tracks the ghost position past the threshold", () => {
    const { result } = renderHook(() =>
      useTacticsDrag({
        onDrop: vi.fn(),
        onSelect: vi.fn(),
        thresholdPx: 4,
        hitTest: () => null,
        resolveCtx: ctx,
      }),
    );
    act(() =>
      result.current.beginDrag({ kind: "starter", playerId: "lb", fromSlot: 1 }, fakePointer(10, 10)),
    );
    act(() => firePointerMove(50, 50));
    expect(result.current.ghost).toEqual({ x: 50, y: 50 });
    act(() => firePointerUp(50, 50));
    expect(result.current.ghost).toBeNull();
  });
});
