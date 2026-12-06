import { describe, expect, it } from "vitest";

import { makePlayer } from "../test-utils/tacticsTabFixtures";
import { autoPickStartingXi } from "./autoPickStartingXi";
import type { PositionTable } from "./positionTable";

// 4-4-2 的 11 个槽位位置（调用方会传 slotPositionsOf 的结果，测试里直接给）。
const SLOT_POSITIONS = [
  "Goalkeeper",
  "LeftBack", "CenterBack", "CenterBack", "RightBack",
  "LeftMidfielder", "CentralMidfielder", "CentralMidfielder", "RightMidfielder",
  "Forward", "Forward",
];

// 最小可用表：groupOf 恒等（每个位置自成一组），lines 返回位置线。
function positionTable(): PositionTable {
  return {
    loaded: true,
    groupOf: (p) => p,
    rankOf: () => 0,
    lineRankOf: () => 0,
    lines: () => ["Goalkeeper", "Defender", "Midfielder", "Forward"],
    membersOf: (g) => [g],
  };
}

function familiarityFor(map: Record<string, "natural" | "can_play" | "out_of_position">) {
  return {
    loaded: true,
    familiarityOf: (playerId: string) => map[playerId] ?? null,
  };
}

function attrs(ovr: number) {
  return {
    pace: ovr, stamina: ovr, strength: ovr, agility: ovr, passing: ovr, shooting: ovr,
    tackling: ovr, dribbling: ovr, defending: ovr, positioning: ovr, vision: ovr,
    decisions: ovr, composure: ovr, aggression: ovr, teamwork: ovr, leadership: ovr,
    handling: ovr, reflexes: ovr, aerial: ovr,
  };
}

describe("autoPickStartingXi", () => {
  /**
   * Given 一名门将 + 覆盖各线的合格球员，全部 natural 适配
   * When 排最佳首发
   * Then 门将槽只放门将，返回 11 人。
   */
  it("picks the goalkeeper for the GK slot and returns eleven players", () => {
    const gk = makePlayer("gk", "Goalkeeper", { attributes: attrs(90) });
    const lb = makePlayer("lb", "LeftBack", { attributes: attrs(80) });
    const cb1 = makePlayer("cb1", "CenterBack", { attributes: attrs(85) });
    const cb2 = makePlayer("cb2", "CenterBack", { attributes: attrs(75) });
    const rb = makePlayer("rb", "RightBack", { attributes: attrs(78) });
    const lm = makePlayer("lm", "LeftMidfielder", { attributes: attrs(82) });
    const cm1 = makePlayer("cm1", "CentralMidfielder", { attributes: attrs(88) });
    const cm2 = makePlayer("cm2", "CentralMidfielder", { attributes: attrs(70) });
    const rm = makePlayer("rm", "RightMidfielder", { attributes: attrs(76) });
    const f1 = makePlayer("f1", "Forward", { attributes: attrs(92) });
    const f2 = makePlayer("f2", "Forward", { attributes: attrs(72) });

    const players = [gk, lb, cb1, cb2, rb, lm, cm1, cm2, rm, f1, f2];
    const result = autoPickStartingXi({
      players,
      slotPositions: SLOT_POSITIONS,
      positionTable: positionTable(),
      familiarity: familiarityFor(Object.fromEntries(players.map((p) => [p.id, "natural"]))),
      currentXiIds: [],
    });

    expect(result).toHaveLength(11);
    expect(result?.[0]).toBe("gk"); // 门将槽是门将
  });

  /**
   * Given 当前首发已是算法会排出的最佳阵容
   * When 排最佳首发
   * Then 返回 null（无变化，不触发写入）。
   */
  it("returns null when the current XI is already optimal", () => {
    // 每个槽位只有一个合格球员（位置唯一），算法无选择余地。
    const gk = makePlayer("gk", "Goalkeeper", { attributes: attrs(80) });
    const lb = makePlayer("lb", "LeftBack", { attributes: attrs(80) });
    const cb1 = makePlayer("cb1", "CenterBack", { attributes: attrs(80) });
    const cb2 = makePlayer("cb2", "CenterBack", { attributes: attrs(80) });
    const rb = makePlayer("rb", "RightBack", { attributes: attrs(80) });
    const lm = makePlayer("lm", "LeftMidfielder", { attributes: attrs(80) });
    const cm1 = makePlayer("cm1", "CentralMidfielder", { attributes: attrs(80) });
    const cm2 = makePlayer("cm2", "CentralMidfielder", { attributes: attrs(80) });
    const rm = makePlayer("rm", "RightMidfielder", { attributes: attrs(80) });
    const f1 = makePlayer("f1", "Forward", { attributes: attrs(80) });
    const f2 = makePlayer("f2", "Forward", { attributes: attrs(80) });
    const players = [gk, lb, cb1, cb2, rb, lm, cm1, cm2, rm, f1, f2];
    const current = players.map((p) => p.id); // 槽位顺序

    const result = autoPickStartingXi({
      players,
      slotPositions: SLOT_POSITIONS,
      positionTable: positionTable(),
      familiarity: familiarityFor(Object.fromEntries(players.map((p) => [p.id, "natural"]))),
      currentXiIds: current,
    });
    expect(result).toBeNull();
  });

  /**
   * Given 合格球员不足 11 名
   * When 排最佳首发
   * Then 返回 null（补不满 11 不写入，交给经理手动处理）。
   */
  it("returns null when fewer than eleven eligible players", () => {
    const gk = makePlayer("gk", "Goalkeeper", { attributes: attrs(80) });
    const lb = makePlayer("lb", "LeftBack", { attributes: attrs(80) });
    const result = autoPickStartingXi({
      players: [gk, lb],
      slotPositions: SLOT_POSITIONS,
      positionTable: positionTable(),
      familiarity: familiarityFor({ gk: "natural", lb: "natural" }),
      currentXiIds: [],
    });
    expect(result).toBeNull();
  });
});
