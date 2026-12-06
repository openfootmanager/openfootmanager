import { describe, expect, it } from "vitest";

import { makePlayer } from "../../test-utils/tacticsTabFixtures";
import { applyDropAction, type ApplyDropArgs } from "./applyDropAction";

function args(): ApplyDropArgs & { sub: ReturnType<typeof makePlayer> } {
  const gk = makePlayer("gk", "Goalkeeper");
  const lb = makePlayer("lb", "LeftBack");
  const cm = makePlayer("cm", "CentralMidfielder");
  const sub = makePlayer("sub", "LeftBack");
  const playersById = new Map([gk, lb, cm, sub].map((p) => [p.id, p]));
  return {
    startingXiIds: ["gk", "lb", "cm"],
    playersById,
    formation: "4-4-2",
    positionTable: {
      loaded: true,
      groupOf: (p: string) => p,
      rankOf: () => 0,
      lineRankOf: () => 0,
      lines: () => [],
      membersOf: (g: string) => [g],
    },
    familiarity: { loaded: true, familiarityOf: () => "natural" as const },
    lineup: null,
    available: [gk, lb, cm, sub],
    sub,
  };
}

describe("applyDropAction", () => {
  /**
   * Given swap 动作
   * When 应用
   * Then 两个槽的球员互换。
   */
  it("swaps the two slot occupants", () => {
    const next = applyDropAction({ type: "swap", a: 1, b: 2 }, args());
    expect(next).toEqual(["gk", "cm", "lb"]);
  });

  /**
   * Given promote 动作（替补顶某槽）
   * When 应用
   * Then 该槽换成替补，被顶者回替补（不在新数组里）。
   */
  it("promotes a bench player into the slot", () => {
    const a = args();
    const next = applyDropAction({ type: "promote", playerId: "sub", toSlot: 1 }, a);
    expect(next).toEqual(["gk", "sub", "cm"]);
  });

  /**
   * Given demote 动作且有替补可补
   * When 应用
   * Then 被撤者出数组，槽由最佳替补补上（复用 buildDemoteFromStartingXi）。
   */
  it("demotes and auto-fills from the bench", () => {
    const next = applyDropAction({ type: "demote", playerId: "lb" }, args());
    expect(next).not.toContain("lb");
    expect(next).toContain("sub");
  });

  /**
   * Given none 动作
   * When 应用
   * Then 返回 null（无写入）。
   */
  it("returns null for none", () => {
    expect(applyDropAction({ type: "none" }, args())).toBeNull();
  });

  /**
   * Given promote 到该球员已占的槽
   * When 应用
   * Then 返回 null（无变化）。
   */
  it("returns null when promoting into the player's own slot", () => {
    const a = args();
    a.startingXiIds = ["gk", "sub", "cm"];
    const next = applyDropAction({ type: "promote", playerId: "sub", toSlot: 1 }, a);
    expect(next).toBeNull();
  });
});
