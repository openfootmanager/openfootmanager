import { describe, expect, it } from "vitest";

import { resolveDrop, type ResolveCtx } from "./dragResolve";

function ctx(overrides: Partial<ResolveCtx> = {}): ResolveCtx {
  return {
    slotOccupant: (i) => (i === 0 ? "gk" : i === 1 ? "lb" : i === 5 ? "cm" : null),
    isGoalkeeperSlot: (i) => i === 0,
    isGoalkeeper: (id) => id === "gk",
    isEligible: () => true,
    ...overrides,
  };
}

describe("resolveDrop", () => {
  /**
   * Given 拖首发到另一首发占用的槽
   * When 判定落点
   * Then 返回 swap（两个槽索引）。
   */
  it("swaps two starters dropped on each other's slots", () => {
    const action = resolveDrop(
      { kind: "starter", playerId: "lb", fromSlot: 1 },
      { kind: "slot", slotIndex: 5 },
      ctx(),
    );
    expect(action).toEqual({ type: "swap", a: 1, b: 5 });
  });

  /**
   * Given 拖替补到某槽
   * When 判定落点
   * Then 返回 promote（该球员到该槽）。
   */
  it("promotes a bench player dropped on a slot", () => {
    const action = resolveDrop(
      { kind: "bench", playerId: "sub" },
      { kind: "slot", slotIndex: 1 },
      ctx(),
    );
    expect(action).toEqual({ type: "promote", playerId: "sub", toSlot: 1 });
  });

  /**
   * Given 拖首发出球场到替补区
   * When 判定落点
   * Then 返回 demote。
   */
  it("demotes a starter dropped on the bench zone", () => {
    const action = resolveDrop(
      { kind: "starter", playerId: "lb", fromSlot: 1 },
      { kind: "bench" },
      ctx(),
    );
    expect(action).toEqual({ type: "demote", playerId: "lb" });
  });

  /**
   * Given 拖非门将从场外落到门将槽（非法）
   * When 判定落点
   * Then 返回 none（前端禁止）。
   */
  it("refuses a non-keeper dropped on the GK slot", () => {
    const action = resolveDrop(
      { kind: "bench", playerId: "sub" },
      { kind: "slot", slotIndex: 0 },
      ctx(),
    );
    expect(action).toEqual({ type: "none" });
  });

  /**
   * Given 拖到球场外
   * When 判定落点
   * Then 返回 none（取消）。
   */
  it("cancels a drop outside the pitch", () => {
    const action = resolveDrop(
      { kind: "starter", playerId: "lb", fromSlot: 1 },
      { kind: "outside" },
      ctx(),
    );
    expect(action).toEqual({ type: "none" });
  });

  /**
   * Given 拖首发回自己原槽
   * When 判定落点
   * Then 返回 none（无操作）。
   */
  it("no-ops a starter dropped on its own slot", () => {
    const action = resolveDrop(
      { kind: "starter", playerId: "lb", fromSlot: 1 },
      { kind: "slot", slotIndex: 1 },
      ctx(),
    );
    expect(action).toEqual({ type: "none" });
  });

  /**
   * Given 拖首发到空槽
   * When 判定落点
   * Then 返回 promote（移动到空槽）。
   */
  it("moves a starter to an empty slot as a promote", () => {
    const action = resolveDrop(
      { kind: "starter", playerId: "lb", fromSlot: 1 },
      { kind: "slot", slotIndex: 9 }, // 空槽
      ctx(),
    );
    expect(action).toEqual({ type: "promote", playerId: "lb", toSlot: 9 });
  });

  /**
   * Given 拖不合格球员（受伤）到某槽
   * When 判定落点
   * Then 返回 none。
   */
  it("refuses an ineligible player", () => {
    const action = resolveDrop(
      { kind: "bench", playerId: "injured" },
      { kind: "slot", slotIndex: 1 },
      ctx({ isEligible: (id) => id !== "injured" }),
    );
    expect(action).toEqual({ type: "none" });
  });
});
