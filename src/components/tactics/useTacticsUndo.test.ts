import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { useTacticsUndo, type UndoSnapshot } from "./useTacticsUndo";

const snap = (xi: string[]): UndoSnapshot => ({
  startingXiIds: xi,
  formation: "4-4-2",
  slotPositions: ["Goalkeeper", "LeftBack"],
});

describe("useTacticsUndo", () => {
  /**
   * Given 栈为空
   * When 查询 canUndo
   * Then 为 false。
   */
  it("starts with canUndo false", () => {
    const { result } = renderHook(() => useTacticsUndo({ replay: vi.fn() }));
    expect(result.current.canUndo).toBe(false);
  });

  /**
   * Given 压入一个快照
   * When 调用 undo
   * Then replay 被以该快照调用，canUndo 回到 false。
   */
  it("replays the pushed snapshot on undo", async () => {
    const replay = vi.fn().mockResolvedValue(undefined);
    const { result } = renderHook(() => useTacticsUndo({ replay }));
    const pushed = snap(["a", "b"]);
    act(() => result.current.push(pushed));
    expect(result.current.canUndo).toBe(true);
    await act(async () => {
      await result.current.undo();
    });
    expect(replay).toHaveBeenCalledWith(pushed);
    expect(result.current.canUndo).toBe(false);
  });

  /**
   * Given 压入超过 maxDepth 个快照
   * When 继续压入
   * Then 最旧的被丢弃（栈深不超过 maxDepth）。
   */
  it("drops the oldest snapshot beyond maxDepth", async () => {
    const replay = vi.fn().mockResolvedValue(undefined);
    const { result } = renderHook(() => useTacticsUndo({ replay, maxDepth: 2 }));
    const s1 = snap(["1"]);
    const s2 = snap(["2"]);
    const s3 = snap(["3"]);
    act(() => result.current.push(s1));
    act(() => result.current.push(s2));
    act(() => result.current.push(s3));
    // 连续 undo 两次只重放 s3、s2；s1 已丢。
    await act(async () => {
      await result.current.undo();
    });
    expect(replay).toHaveBeenLastCalledWith(s3);
    await act(async () => {
      await result.current.undo();
    });
    expect(replay).toHaveBeenLastCalledWith(s2);
    expect(result.current.canUndo).toBe(false);
  });

  /**
   * Given 有快照
   * When clear
   * Then 栈空，canUndo false。
   */
  it("clears the stack", () => {
    const { result } = renderHook(() => useTacticsUndo({ replay: vi.fn() }));
    act(() => result.current.push(snap(["a"])));
    expect(result.current.canUndo).toBe(true);
    act(() => result.current.clear());
    expect(result.current.canUndo).toBe(false);
  });

  /**
   * Given 重放进行中
   * When undo 被调用
   * Then isReplaying 在重放期间为 true，结束后为 false。
   */
  it("reports isReplaying while the replay is out", async () => {
    let release: () => void = () => {};
    const replay = vi.fn(
      () =>
        new Promise<void>((resolve) => {
          release = resolve;
        }),
    );
    const { result } = renderHook(() => useTacticsUndo({ replay }));
    act(() => result.current.push(snap(["a"])));
    let pending: Promise<void> | undefined;
    act(() => {
      pending = result.current.undo();
    });
    expect(result.current.isReplaying).toBe(true);
    act(() => release());
    await act(async () => {
      await pending;
    });
    expect(result.current.isReplaying).toBe(false);
  });
});
