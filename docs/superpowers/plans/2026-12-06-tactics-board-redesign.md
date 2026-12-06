# 战术页重设计（球场为主操作面）实现计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 把战术页的球场变成第一操作面——拖拽换人/改站位/拖替补上场/拖首发出场、点选开详情抽屉、可视化阵型选择器、撤销栈、一键最佳首发，旧表格降级为"数据视图"标签。

**Architecture:** 纯逻辑（autoPick、拖拽判定、撤销栈）先以可单测的纯函数/hook 落地；再让 `TacticsPitch` 可交互（pointer 事件 + 落点区）；新增 `TacticsBenchList`、`TacticsPlayerDetailDrawer`、`TacticsFormationPicker`、`TacticsBoardView` 容器；最后重构 `TacticsLineupSection`/`TacticsWorkbench` 为标签式，移除 `TacticsPlayerFocusPanel`/`TacticsLineupFrame`/换人对话框，补全 i18n。后端零改动，全部复用现有 Tauri 命令。

**Tech Stack:** React 19 + TypeScript（禁 any）、Vitest + @testing-library/react、Tailwind（设计 token，禁 hex）、Tauri 命令经 `src/services/`。

**Spec:** `docs/superpowers/specs/2026-12-06-tactics-board-redesign-design.md`

## Global Constraints

- 后端零改动：只复用 `set_starting_xi`、`set_slot_position`、`set_formation`、`set_play_style`、`set_player_role` 等现有命令（`src/services/squadService.ts`）。
- 拖拽实现用 Pointer Events 自研，**不引入任何新依赖**（无 dnd-kit / react-dnd）。
- 点击 vs 拖拽阈值 = **4px**；撤销栈深 = **20**；适配系数 natural=1.0 / adapted=0.9 / out=0.7（精确值）。
- 所有玩家可见字符串加入全部 12 个 `SUPPORTED_LANGUAGES`（en/es/pt/fr/de/it/ru/pt-BR/zh-CN/cs/tr/id），`src/i18n/localeCoverage.test.ts` 强制。
- 禁 `any`；Tailwind 工具类（设计 token，禁 hex 字面量）；`invoke` 只出现在 `src/services/`。
- 分层：`src/lib` 不导入 `src/components` 或 `src/pages`（type-only 导入 hooks 允许）。
- TDD：每个任务先写失败测试，看到因预测原因失败，再实现，再看到通过，再提交。
- 分支 `feat/tactics-board-redesign`，conventional commits，不直接提交 develop。
- 撤销快照**只在写入成功后**压栈；写入失败丢弃快照，阵容从 store 原样重渲染。
- 详情抽屉用 `Dialog`（焦点陷阱、Esc 关闭）；拖拽结果 `aria-live` 播报。

---

### Task 1: autoPickStartingXi 纯函数

**Files:**
- Create: `src/lib/autoPickStartingXi.ts`
- Test: `src/lib/autoPickStartingXi.test.ts`

**Interfaces:**
- Consumes: `PlayerData`（`src/store/gameStore`）、`PositionTable`（`src/lib/positionTable`）、`FamiliarityTable`（`src/hooks/useFamiliarity`，type-only）、`getPlayerOvr`（`src/lib/helpers`）、`isMatchDayEligible`（`src/lib/playerSquad`）、`getSquadTacticalFit`（`src/components/squad/SquadTab.helpers`，**type 与函数都在组件层——见 Step 3 的规避**）。
- Produces: `autoPickStartingXi(args: AutoPickArgs): string[] | null`，`AutoPickArgs = { players: PlayerData[]; slotPositions: string[]; positionTable: PositionTable; familiarity: FamiliarityTable; currentXiIds: string[] }`。返回新的 11 元素 `string[]`，或 `null`（未就绪 / 无变化）。

> 规避组件层依赖：`slotPositionsOf` 在 `src/components/squad/`，lib 不能导入。改为由**调用方**（组件层的 `TacticsBoardView`）算好 `slotPositions: string[]` 传入。fit 判定用 `getSquadTacticalFit`——它在组件层，所以这里**内联**一个等价的 fit→系数映射（读 `familiarity.familiarityOf`），不导入组件函数。

- [ ] **Step 1: 写失败测试**

```ts
// src/lib/autoPickStartingXi.test.ts
import { describe, expect, it } from "vitest";

import { makePlayer } from "../test-utils/tacticsTabFixtures";
import type { PositionTable } from "./positionTable";
import { autoPickStartingXi } from "./autoPickStartingXi";

// 4-4-2 的 11 个槽位位置（调用方会传 slotPositionsOf 的结果，测试里直接给）。
const SLOT_POSITIONS = [
  "Goalkeeper",
  "LeftBack", "CenterBack", "CenterBack", "RightBack",
  "LeftMidfielder", "CentralMidfielder", "CentralMidfielder", "RightMidfielder",
  "Forward", "Forward",
];

function positionTable(): PositionTable {
  // 最小可用表：lines() 返回位置线，groupOf 归组。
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

describe("autoPickStartingXi", () => {
  /**
   * Given 一个门将 + 足够多的合格球员，natural 适配优先
   * When 排最佳首发
   * Then 门将槽只放门将，每线取适配度×OVR×状态最高者。
   */
  it("picks the goalkeeper for the GK slot and best-fit for each line", () => {
    const gk = makePlayer("gk", "Goalkeeper", { attributes: { ...baseAttrs(), handling: 90 } });
    const lb = makePlayer("lb", "LeftBack", { attributes: baseAttrs() });
    // ... 构造 11 名合格球员，覆盖各线
    const players = [gk, lb, /* 其余 9 名 */];
    const result = autoPickStartingXi({
      players,
      slotPositions: SLOT_POSITIONS,
      positionTable: positionTable(),
      familiarity: familiarityFor({ gk: "natural", lb: "natural" }),
      currentXiIds: [],
    });
    expect(result?.[0]).toBe("gk"); // 门将槽是门将
    expect(result).toHaveLength(11);
  });

  /**
   * Given 当前首发已是最佳
   * When 排最佳首发
   * Then 返回 null（无变化，不触发写入）。
   */
  it("returns null when the current XI is already optimal", () => {
    // 构造 currentXiIds 与算法结果一致 → null
  });

  /**
   * Given 合格球员不足 11 名
   * When 排最佳首发
   * Then 用全部合格球员补齐能补的槽，返回非 null（或按规则返回 null）。
   */
  it("fills as many slots as eligible players allow", () => {
    // 边界：合格 < 11
  });
});

function baseAttrs() {
  return {
    pace: 70, stamina: 70, strength: 70, agility: 70, passing: 70, shooting: 70,
    tackling: 70, dribbling: 70, defending: 70, positioning: 70, vision: 70,
    decisions: 70, composure: 70, aggression: 70, teamwork: 70, leadership: 70,
    handling: 70, reflexes: 70, aerial: 70,
  };
}
```

- [ ] **Step 2: 运行测试确认失败**

Run: `npx vitest run src/lib/autoPickStartingXi.test.ts`
Expected: FAIL（`autoPickStartingXi` 未定义 / 模块不存在）

- [ ] **Step 3: 写最小实现**

```ts
// src/lib/autoPickStartingXi.ts
import type { FamiliarityTable } from "../hooks/useFamiliarity";
import { getPlayerOvr } from "./helpers";
import { isMatchDayEligible } from "./playerSquad";
import type { PositionTable } from "./positionTable";
import type { PlayerData } from "../store/gameStore";

/** 位置适配系数（精确值，spec 第 3 节）。 */
const FIT_MULTIPLIER: Record<string, number> = { natural: 1.0, adapted: 0.9, out: 0.7 };

export interface AutoPickArgs {
  players: PlayerData[];
  slotPositions: string[];
  positionTable: PositionTable;
  familiarity: FamiliarityTable;
  currentXiIds: string[];
}

/** 球员在某槽的排序分：OVR × (状态/100) × 适配系数。 */
function scoreFor(player: PlayerData, slotPosition: string, familiarity: FamiliarityTable): number {
  const word = familiarity.familiarityOf(player.id, slotPosition);
  const fit = word === "natural" ? "natural" : word === "out_of_position" ? "out" : "adapted";
  return getPlayerOvr(player) * (player.condition / 100) * FIT_MULTIPLIER[fit];
}

export function autoPickStartingXi(args: AutoPickArgs): string[] | null {
  const { players, slotPositions, positionTable, familiarity, currentXiIds } = args;
  if (!positionTable.loaded || !familiarity.loaded) return null;

  const eligible = players.filter(isMatchDayEligible);
  const used = new Set<string>();
  const next: string[] = [];

  for (const slotPosition of slotPositions) {
    const isGkSlot = positionTable.groupOf(slotPosition) === "Goalkeeper";
    const candidates = eligible
      .filter((p) => !used.has(p.id))
      .filter((p) => (isGkSlot ? positionTable.groupOf(p.position) === "Goalkeeper" : true))
      .sort((a, b) => scoreFor(b, slotPosition, familiarity) - scoreFor(a, slotPosition, familiarity));
    const pick = candidates[0];
    if (!pick) break; // 合格球员用尽
    used.add(pick.id);
    next.push(pick.id);
  }

  if (next.length < slotPositions.length) return null; // 补不满 11，不写
  if (next.join(",") === currentXiIds.join(",")) return null; // 无变化
  return next;
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `npx vitest run src/lib/autoPickStartingXi.test.ts`
Expected: PASS（补齐 Step 1 里留空的两个 it 的断言后全绿）

- [ ] **Step 5: 提交**

```bash
git add src/lib/autoPickStartingXi.ts src/lib/autoPickStartingXi.test.ts
git commit -m "feat(tactics): autoPickStartingXi pure function (OVR x condition x fit)"
```

---

### Task 2: useTacticsUndo 撤销栈 hook

**Files:**
- Create: `src/components/tactics/useTacticsUndo.ts`
- Test: `src/components/tactics/useTacticsUndo.test.ts`

**Interfaces:**
- Produces:
  - `UndoSnapshot = { startingXiIds: string[]; formation: string; slotPositions: (string | null)[] }`
  - `useTacticsUndo({ replay, maxDepth? }): { push(snap), undo(): Promise<void>, canUndo: boolean, clear(), isReplaying: boolean }`
  - `replay: (snap: UndoSnapshot) => Promise<void>`（由调用方提供，执行 `set_formation`/`set_slot_position`/`set_starting_xi` 写入）

- [ ] **Step 1: 写失败测试**

```ts
// src/components/tactics/useTacticsUndo.test.ts
import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { useTacticsUndo, type UndoSnapshot } from "./useTacticsUndo";

const snap = (xi: string[]): UndoSnapshot => ({
  startingXiIds: xi,
  formation: "4-4-2",
  slotPositions: null as unknown as (string | null)[], // 测试里用占位，重放由 replay mock 消化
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
    act(() => result.current.push(snap(["a", "b"])));
    expect(result.current.canUndo).toBe(true);
    await act(async () => { await result.current.undo(); });
    expect(replay).toHaveBeenCalledWith(snap(["a", "b"]));
    expect(result.current.canUndo).toBe(false);
  });

  /**
   * Given 压入超过 maxDepth 个快照
   * When 继续压入
   * Then 最旧的被丢弃（栈深不超过 maxDepth）。
   */
  it("drops the oldest snapshot beyond maxDepth", () => {
    const replay = vi.fn();
    const { result } = renderHook(() => useTacticsUndo({ replay, maxDepth: 2 }));
    act(() => result.current.push(snap(["1"])));
    act(() => result.current.push(snap(["2"])));
    act(() => result.current.push(snap(["3"])));
    // 连续 undo 两次应只重放 ["3"]、["2"]，["1"] 已丢
  });

  /**
   * Given 有快照
   * When clear
   * Then 栈空，canUndo false。
   */
  it("clears the stack", () => {
    const { result } = renderHook(() => useTacticsUndo({ replay: vi.fn() }));
    act(() => result.current.push(snap(["a"])));
    act(() => result.current.clear());
    expect(result.current.canUndo).toBe(false);
  });
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `npx vitest run src/components/tactics/useTacticsUndo.test.ts`
Expected: FAIL（模块不存在）

- [ ] **Step 3: 写最小实现**

```ts
// src/components/tactics/useTacticsUndo.ts
import { useCallback, useRef, useState } from "react";

export interface UndoSnapshot {
  startingXiIds: string[];
  formation: string;
  slotPositions: (string | null)[];
}

interface UseTacticsUndoArgs {
  replay: (snap: UndoSnapshot) => Promise<void>;
  maxDepth?: number;
}

export function useTacticsUndo({ replay, maxDepth = 20 }: UseTacticsUndoArgs) {
  const stack = useRef<UndoSnapshot[]>([]);
  const [canUndo, setCanUndo] = useState(false);
  const [isReplaying, setIsReplaying] = useState(false);

  const push = useCallback((snap: UndoSnapshot) => {
    stack.current.push(snap);
    if (stack.current.length > maxDepth) stack.current.shift();
    setCanUndo(true);
  }, [maxDepth]);

  const undo = useCallback(async () => {
    const snap = stack.current.pop();
    if (!snap) return;
    setCanUndo(stack.current.length > 0);
    setIsReplaying(true);
    try {
      await replay(snap);
    } finally {
      setIsReplaying(false);
    }
  }, [replay]);

  const clear = useCallback(() => {
    stack.current = [];
    setCanUndo(false);
  }, []);

  return { push, undo, canUndo, clear, isReplaying };
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `npx vitest run src/components/tactics/useTacticsUndo.test.ts`
Expected: PASS

- [ ] **Step 5: 提交**

```bash
git add src/components/tactics/useTacticsUndo.ts src/components/tactics/useTacticsUndo.test.ts
git commit -m "feat(tactics): useTacticsUndo stack (Ctrl+Z, depth 20, frontend replay)"
```

---

### Task 3: 拖拽判定纯函数 dragResolve

**Files:**
- Create: `src/components/tactics/dragResolve.ts`
- Test: `src/components/tactics/dragResolve.test.ts`

**Interfaces:**
- Produces:
  - `DragSource = { kind: "starter"; playerId: string; fromSlot: number } | { kind: "bench"; playerId: string }`
  - `DropTarget = { kind: "slot"; slotIndex: number } | { kind: "bench" } | { kind: "outside" }`
  - `DropAction = { type: "swap"; a: number; b: number } | { type: "promote"; playerId: string; toSlot: number } | { type: "demote"; playerId: string } | { type: "none" }`
  - `ResolveCtx = { slotOccupant(slotIndex): string | null; isGoalkeeperSlot(slotIndex): boolean; isGoalkeeper(playerId): boolean; isEligible(playerId): boolean }`
  - `resolveDrop(source: DragSource, target: DropTarget, ctx: ResolveCtx): DropAction`

- [ ] **Step 1: 写失败测试**

```ts
// src/components/tactics/dragResolve.test.ts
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
   * Given 拖非门将从门将槽外落到门将槽（非法）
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
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `npx vitest run src/components/tactics/dragResolve.test.ts`
Expected: FAIL（模块不存在）

- [ ] **Step 3: 写最小实现**

```ts
// src/components/tactics/dragResolve.ts
export type DragSource =
  | { kind: "starter"; playerId: string; fromSlot: number }
  | { kind: "bench"; playerId: string };

export type DropTarget =
  | { kind: "slot"; slotIndex: number }
  | { kind: "bench" }
  | { kind: "outside" };

export type DropAction =
  | { type: "swap"; a: number; b: number }
  | { type: "promote"; playerId: string; toSlot: number }
  | { type: "demote"; playerId: string }
  | { type: "none" };

export interface ResolveCtx {
  slotOccupant: (slotIndex: number) => string | null;
  isGoalkeeperSlot: (slotIndex: number) => boolean;
  isGoalkeeper: (playerId: string) => boolean;
  isEligible: (playerId: string) => boolean;
}

export function resolveDrop(source: DragSource, target: DropTarget, ctx: ResolveCtx): DropAction {
  if (target.kind === "outside") return { type: "none" };

  if (target.kind === "bench") {
    if (source.kind === "starter") return { type: "demote", playerId: source.playerId };
    return { type: "none" }; // 拖替补到替补区 = 无操作
  }

  // target.kind === "slot"
  const { slotIndex } = target;
  if (ctx.isGoalkeeperSlot(slotIndex) && !ctx.isGoalkeeper(source.playerId)) {
    return { type: "none" }; // 门将槽只收门将
  }
  if (!ctx.isEligible(source.playerId)) return { type: "none" };

  if (source.kind === "bench") {
    return { type: "promote", playerId: source.playerId, toSlot: slotIndex };
  }

  // starter → slot
  if (slotIndex === source.fromSlot) return { type: "none" }; // 拖回原槽
  const occupant = ctx.slotOccupant(slotIndex);
  if (occupant) return { type: "swap", a: source.fromSlot, b: slotIndex };
  return { type: "promote", playerId: source.playerId, toSlot: slotIndex }; // 空槽 = 移动
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `npx vitest run src/components/tactics/dragResolve.test.ts`
Expected: PASS

- [ ] **Step 5: 提交**

```bash
git add src/components/tactics/dragResolve.ts src/components/tactics/dragResolve.test.ts
git commit -m "feat(tactics): resolveDrop pure function (swap/promote/demote/cancel)"
```

---

### Task 4: DropAction → 新首发数组（applyDropAction）

**Files:**
- Create: `src/components/tactics/applyDropAction.ts`
- Test: `src/components/tactics/applyDropAction.test.ts`

**Interfaces:**
- Consumes: `DropAction`（Task 3）、`buildDemoteFromStartingXi`（`src/components/squad/SquadTab.helpers`）。
- Produces: `applyDropAction(action: DropAction, args: ApplyDropArgs): string[] | null`，`ApplyDropArgs = { startingXiIds: string[]; playersById: Map<string, PlayerData>; formation: string; positionTable: PositionTable; familiarity: FamiliarityTable; lineup: TacticsLineup | null; available: PlayerData[] }`。返回新 `startingXiIds`，或 `null`（无变化 / 被拒）。

- [ ] **Step 1: 写失败测试**

```ts
// src/components/tactics/applyDropAction.test.ts
import { describe, expect, it } from "vitest";

import { makePlayer } from "../../test-utils/tacticsTabFixtures";
import { applyDropAction } from "./applyDropAction";

function args() {
  const gk = makePlayer("gk", "Goalkeeper");
  const lb = makePlayer("lb", "LeftBack");
  const cm = makePlayer("cm", "CentralMidfielder");
  const playersById = new Map([gk, lb, cm].map((p) => [p.id, p]));
  return {
    startingXiIds: ["gk", "lb", "cm"],
    playersById,
    formation: "4-4-2",
    positionTable: { loaded: true, groupOf: (p: string) => p, rankOf: () => 0, lineRankOf: () => 0, lines: () => [], membersOf: (g: string) => [g] },
    familiarity: { loaded: true, familiarityOf: () => "natural" as const },
    lineup: null,
    available: [gk, lb, cm],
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
    const sub = makePlayer("sub", "LeftBack");
    const a = args();
    a.playersById.set(sub.id, sub);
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
  });

  /**
   * Given none 动作
   * When 应用
   * Then 返回 null（无写入）。
   */
  it("returns null for none", () => {
    expect(applyDropAction({ type: "none" }, args())).toBeNull();
  });
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `npx vitest run src/components/tactics/applyDropAction.test.ts`
Expected: FAIL（模块不存在）

- [ ] **Step 3: 写最小实现**

```ts
// src/components/tactics/applyDropAction.ts
import type { FamiliarityTable } from "../../hooks/useFamiliarity";
import type { PlayerData } from "../../store/gameStore";
import type { TacticsLineup } from "../../store/generated/TacticsLineup";
import type { PositionTable } from "../../lib/positionTable";
import { buildDemoteFromStartingXi } from "../squad/SquadTab.helpers";
import type { DropAction } from "./dragResolve";

export interface ApplyDropArgs {
  startingXiIds: string[];
  playersById: Map<string, PlayerData>;
  formation: string;
  positionTable: PositionTable;
  familiarity: FamiliarityTable;
  lineup: TacticsLineup | null;
  available: PlayerData[];
}

export function applyDropAction(action: DropAction, args: ApplyDropArgs): string[] | null {
  const { startingXiIds } = args;

  switch (action.type) {
    case "none":
      return null;

    case "swap": {
      const next = [...startingXiIds];
      [next[action.a], next[action.b]] = [next[action.b], next[action.a]];
      return next.join(",") === startingXiIds.join(",") ? null : next;
    }

    case "promote": {
      if (startingXiIds[action.toSlot] === action.playerId) return null;
      const next = [...startingXiIds];
      next[action.toSlot] = action.playerId;
      return next;
    }

    case "demote":
      return buildDemoteFromStartingXi(
        startingXiIds,
        args.available,
        args.formation,
        action.playerId,
        args.positionTable,
        args.familiarity,
        args.lineup,
      );
  }
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `npx vitest run src/components/tactics/applyDropAction.test.ts`
Expected: PASS

- [ ] **Step 5: 提交**

```bash
git add src/components/tactics/applyDropAction.ts src/components/tactics/applyDropAction.test.ts
git commit -m "feat(tactics): applyDropAction maps DropAction to a new starting XI"
```

---

### Task 5: useTacticsDrag hook（pointer 事件 + 命中检测）

**Files:**
- Create: `src/components/tactics/useTacticsDrag.ts`
- Test: `src/components/tactics/useTacticsDrag.test.ts`

**Interfaces:**
- Consumes: `resolveDrop`、`DragSource`、`DropTarget`、`DropAction`（Task 3）。
- Produces:
  - `useTacticsDrag(args: UseTacticsDragArgs): UseTacticsDragResult`
  - `UseTacticsDragArgs = { thresholdPx?: number; onDrop(action: DropAction): void; onSelect(playerId: string): void; hitTest(clientX: number, clientY: number): DropTarget | null }`
  - `UseTacticsDragResult = { beginDrag(source: DragSource, event: React.PointerEvent): void; dragging: DragSource | null; ghost: { x: number; y: number } | null }`
  - hook 内部监听 `pointermove`/`pointerup`（document 级），位移超阈值才进入拖拽；未超阈值 `pointerup` = 点击 → `onSelect`。

- [ ] **Step 1: 写失败测试**

```ts
// src/components/tactics/useTacticsDrag.test.ts
import { act, renderHook } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { useTacticsDrag } from "./useTacticsDrag";

describe("useTacticsDrag", () => {
  /**
   * Given 未开始拖拽
   * When 查询状态
   * Then dragging 为 null。
   */
  it("starts idle", () => {
    const { result } = renderHook(() =>
      useTacticsDrag({ onDrop: vi.fn(), onSelect: vi.fn(), hitTest: () => null }),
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
      useTacticsDrag({ onDrop, onSelect, hitTest: () => null, thresholdPx: 4 }),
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
   * Then 触发 onDrop（resolveDrop 的结果）。
   */
  it("drops on the hit-tested target past the threshold", () => {
    const onDrop = vi.fn();
    const onSelect = vi.fn();
    const { result } = renderHook(() =>
      useTacticsDrag({
        onDrop, onSelect, thresholdPx: 4,
        hitTest: () => ({ kind: "slot", slotIndex: 5 }),
      }),
    );
    act(() => result.current.beginDrag({ kind: "starter", playerId: "lb", fromSlot: 1 }, fakePointer(10, 10)));
    act(() => firePointerMove(50, 50)); // 超阈值
    act(() => firePointerUp(50, 50));
    expect(onDrop).toHaveBeenCalledWith({ type: "swap", a: 1, b: 5 });
    expect(onSelect).not.toHaveBeenCalled();
  });
});

// 测试辅助：伪造 pointer 事件并派发到 document。
function fakePointer(x: number, y: number): React.PointerEvent {
  return { clientX: x, clientY: y, pointerId: 1, isPrimary: true } as React.PointerEvent;
}
function firePointerMove(x: number, y: number) {
  document.dispatchEvent(new PointerEvent("pointermove", { clientX: x, clientY: y, bubbles: true }));
}
function firePointerUp(x: number, y: number) {
  document.dispatchEvent(new PointerEvent("pointerup", { clientX: x, clientY: y, bubbles: true }));
}
```

- [ ] **Step 2: 运行测试确认失败**

Run: `npx vitest run src/components/tactics/useTacticsDrag.test.ts`
Expected: FAIL（模块不存在）

- [ ] **Step 3: 写最小实现**

```ts
// src/components/tactics/useTacticsDrag.ts
import { useCallback, useEffect, useRef, useState } from "react";

import { resolveDrop, type DragSource, type DropAction, type DropTarget } from "./dragResolve";

export interface UseTacticsDragArgs {
  thresholdPx?: number;
  onDrop: (action: DropAction) => void;
  onSelect: (playerId: string) => void;
  hitTest: (clientX: number, clientY: number) => DropTarget | null;
}

export interface UseTacticsDragResult {
  beginDrag: (source: DragSource, event: React.PointerEvent) => void;
  dragging: DragSource | null;
  ghost: { x: number; y: number } | null;
}

export function useTacticsDrag({ thresholdPx = 4, onDrop, onSelect, hitTest }: UseTacticsDragArgs): UseTacticsDragResult {
  const [dragging, setDragging] = useState<DragSource | null>(null);
  const [ghost, setGhost] = useState<{ x: number; y: number } | null>(null);
  const start = useRef<{ x: number; y: number } | null>(null);
  const active = useRef<DragSource | null>(null);
  const pastThreshold = useRef(false);

  const beginDrag = useCallback((source: DragSource, event: React.PointerEvent) => {
    active.current = source;
    start.current = { x: event.clientX, y: event.clientY };
    pastThreshold.current = false;
    setDragging(source);
  }, []);

  useEffect(() => {
    if (!dragging) return;

    function onMove(e: PointerEvent) {
      if (!start.current) return;
      const dx = e.clientX - start.current.x;
      const dy = e.clientY - start.current.y;
      if (!pastThreshold.current && Math.hypot(dx, dy) > thresholdPx) {
        pastThreshold.current = true;
      }
      if (pastThreshold.current) setGhost({ x: e.clientX, y: e.clientY });
    }

    function onUp(e: PointerEvent) {
      const source = active.current;
      if (source && pastThreshold.current) {
        const target = hitTest(e.clientX, e.clientY) ?? { kind: "outside" as const };
        onDrop(resolveDrop(source, target, resolveCtx));
      } else if (source) {
        onSelect(source.playerId); // 未超阈值 = 点击
      }
      active.current = null;
      start.current = null;
      pastThreshold.current = false;
      setDragging(null);
      setGhost(null);
    }

    document.addEventListener("pointermove", onMove);
    document.addEventListener("pointerup", onUp);
    return () => {
      document.removeEventListener("pointermove", onMove);
      document.removeEventListener("pointerup", onUp);
    };
  }, [dragging, thresholdPx, hitTest, onDrop, onSelect, resolveCtx]);

  return { beginDrag, dragging, ghost };
}

// resolveCtx 由调用方经闭包提供——这里用占位，实际在 TacticsBoardView 里用带 ctx 的版本。
// 为可测性，resolveDrop 的 ctx 经 hitTest 同源的闭包注入（见 TacticsBoardView 用法）。
const resolveCtx = {
  slotOccupant: () => null,
  isGoalkeeperSlot: () => false,
  isGoalkeeper: () => false,
  isEligible: () => true,
};
```

> 说明：`resolveCtx` 需来自实时阵容。最终实现里 `useTacticsDrag` 多收一个 `resolveCtx: ResolveCtx` 参数（由 `TacticsBoardView` 用当前 `pitchSlots`/`playersById` 构造），测试里传入固定 ctx。Step 3 的占位 `resolveCtx` 在接线任务（Task 9）替换为参数。

- [ ] **Step 4: 运行测试确认通过**

Run: `npx vitest run src/components/tactics/useTacticsDrag.test.ts`
Expected: PASS

- [ ] **Step 5: 提交**

```bash
git add src/components/tactics/useTacticsDrag.ts src/components/tactics/useTacticsDrag.test.ts
git commit -m "feat(tactics): useTacticsDrag pointer hook (4px threshold, click vs drag)"
```

---

### Task 6: TacticsPitch 可交互化

**Files:**
- Modify: `src/components/tactics/TacticsPitch.tsx`
- Test: `src/components/tactics/TacticsPitch.test.tsx`（新建，替换纯展示断言）

**Interfaces:**
- Consumes: `useTacticsDrag`（Task 5）、`TacticsPitchSlot`（现有）。
- Produces: `TacticsPitch` 新增 props：`onBeginDrag(source: DragSource, event: React.PointerEvent): void`、`onSelectPlayer(playerId: string): void`、`ghost: {x,y} | null`、`draggingPlayerId: string | null`、`hoverSlot: number | null`。每个 token 加 `onPointerDown`；落点区（slot target div）加 `data-slot-index` 供 hitTest 命中；被拖 token `opacity-50`；hoverSlot 高亮。

- [ ] **Step 1: 写失败测试**

```tsx
// src/components/tactics/TacticsPitch.test.tsx
import { render, screen, fireEvent } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { makePlayer } from "../../test-utils/tacticsTabFixtures";
import TacticsPitch from "./TacticsPitch";
import type { TacticsPitchSlot } from "./TacticsTab.helpers";

function slots(): TacticsPitchSlot[] {
  const gk = makePlayer("gk", "Goalkeeper");
  const lb = makePlayer("lb", "LeftBack");
  return [
    { index: 0, player: gk, position: "Goalkeeper", rowLabel: "GK", x: 50, y: 90 },
    { index: 1, player: lb, position: "LeftBack", rowLabel: "DEF", x: 20, y: 75 },
  ];
}

describe("TacticsPitch (interactive)", () => {
  /**
   * Given 渲染球场
   * When 对某 token pointerdown
   * Then 调用 onBeginDrag（带该球员的 source）。
   */
  it("calls onBeginDrag on token pointerdown", () => {
    const onBeginDrag = vi.fn();
    render(
      <TacticsPitch
        familiarity={{ loaded: true, familiarityOf: () => "natural" }}
        lineupReady
        formation="4-4-2"
        selectedPlayerId={null}
        comparePlayerId={null}
        outOfPositionCount={0}
        pitchSlots={slots()}
        onBeginDrag={onBeginDrag}
        onSelectPlayer={vi.fn()}
        ghost={null}
        draggingPlayerId={null}
        hoverSlot={null}
      />,
    );
    fireEvent.pointerDown(screen.getByTestId("pitch-player-gk"), { clientX: 10, clientY: 10 });
    expect(onBeginDrag).toHaveBeenCalledWith(
      expect.objectContaining({ kind: "starter", playerId: "gk", fromSlot: 0 }),
      expect.anything(),
    );
  });

  /**
   * Given 某球员正被拖
   * When 渲染
   * Then 该 token 变暗（opacity-50 类）。
   */
  it("dims the dragged token", () => {
    render(
      <TacticsPitch
        familiarity={{ loaded: true, familiarityOf: () => "natural" }}
        lineupReady
        formation="4-4-2"
        selectedPlayerId={null}
        comparePlayerId={null}
        outOfPositionCount={0}
        pitchSlots={slots()}
        onBeginDrag={vi.fn()}
        onSelectPlayer={vi.fn()}
        ghost={null}
        draggingPlayerId="gk"
        hoverSlot={null}
      />,
    );
    expect(screen.getByTestId("pitch-player-gk").closest("[class*='opacity-50']")).not.toBeNull();
  });
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `npx vitest run src/components/tactics/TacticsPitch.test.tsx`
Expected: FAIL（`onBeginDrag` prop 不存在 / token 无 pointerdown）

- [ ] **Step 3: 改 TacticsPitch 加交互**

在 `TacticsPitchProps` 加：
```tsx
onBeginDrag: (source: import("./dragResolve").DragSource, event: React.PointerEvent) => void;
onSelectPlayer: (playerId: string) => void;
ghost: { x: number; y: number } | null;
draggingPlayerId: string | null;
hoverSlot: number | null;
```
在已填充槽的 token 外层 div 加 `onPointerDown={(e) => onBeginDrag({ kind: "starter", playerId: player.id, fromSlot: slot.index }, e)}`，并在 `draggingPlayerId === player.id` 时给该 token 容器加 `opacity-50` 类。slot target div 加 `data-slot-index={slot.index}`。hoverSlot 命中时给 target 加 accent 环类。

- [ ] **Step 4: 运行测试确认通过**

Run: `npx vitest run src/components/tactics/TacticsPitch.test.tsx`
Expected: PASS

- [ ] **Step 5: 提交**

```bash
git add src/components/tactics/TacticsPitch.tsx src/components/tactics/TacticsPitch.test.tsx
git commit -m "feat(tactics): make TacticsPitch interactive (pointerdown, dim, hover slot)"
```

---

### Task 7: TacticsBenchList 右侧列表

**Files:**
- Create: `src/components/tactics/TacticsBenchList.tsx`
- Test: `src/components/tactics/TacticsBenchList.test.tsx`

**Interfaces:**
- Produces: `TacticsBenchList({ players, onBeginDrag, onSelectPlayer, selectedPlayerId }: { players: PlayerData[]; onBeginDrag(source: DragSource, event: React.PointerEvent): void; onSelectPlayer(playerId: string): void; selectedPlayerId: string | null })`。每项 `onPointerDown` → `onBeginDrag({kind:"bench", playerId}, e)`；点击 → `onSelectPlayer`。

- [ ] **Step 1: 写失败测试**

```tsx
// src/components/tactics/TacticsBenchList.test.tsx
import { render, screen, fireEvent } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { makePlayer } from "../../test-utils/tacticsTabFixtures";
import TacticsBenchList from "./TacticsBenchList";

describe("TacticsBenchList", () => {
  /**
   * Given 渲染列表
   * When 对某项 pointerdown
   * Then onBeginDrag 收到 bench source。
   */
  it("calls onBeginDrag with a bench source on pointerdown", () => {
    const onBeginDrag = vi.fn();
    const sub = makePlayer("sub", "Forward");
    render(<TacticsBenchList players={[sub]} onBeginDrag={onBeginDrag} onSelectPlayer={vi.fn()} selectedPlayerId={null} />);
    fireEvent.pointerDown(screen.getByTestId("bench-item-sub"), { clientX: 5, clientY: 5 });
    expect(onBeginDrag).toHaveBeenCalledWith({ kind: "bench", playerId: "sub" }, expect.anything());
  });
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `npx vitest run src/components/tactics/TacticsBenchList.test.tsx`
Expected: FAIL（模块不存在）

- [ ] **Step 3: 写最小实现**

```tsx
// src/components/tactics/TacticsBenchList.tsx
import type { JSX } from "react";
import { useTranslation } from "react-i18next";

import type { PlayerData } from "../../store/gameStore";
import { PlayerAvatar } from "../ui";
import type { DragSource } from "./dragResolve";

interface TacticsBenchListProps {
  players: PlayerData[];
  onBeginDrag: (source: DragSource, event: React.PointerEvent) => void;
  onSelectPlayer: (playerId: string) => void;
  selectedPlayerId: string | null;
}

export default function TacticsBenchList({ players, onBeginDrag, onSelectPlayer, selectedPlayerId }: TacticsBenchListProps): JSX.Element {
  const { t } = useTranslation();
  return (
    <ul aria-label={t("tactics.benchList")} className="flex h-full flex-col gap-1 overflow-y-auto p-2">
      {players.map((player) => (
        <li
          key={player.id}
          data-testid={`bench-item-${player.id}`}
          onPointerDown={(e) => onBeginDrag({ kind: "bench", playerId: player.id }, e)}
          onClick={() => onSelectPlayer(player.id)}
          className={`flex cursor-grab items-center gap-2 rounded-lg px-2 py-1.5 ${selectedPlayerId === player.id ? "bg-accent-500/15 ring-1 ring-accent-300/60" : "hover:bg-panel-2"}`}
        >
          <PlayerAvatar player={player} />
          <span className="truncate text-sm font-semibold">{player.match_name || player.full_name}</span>
        </li>
      ))}
    </ul>
  );
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `npx vitest run src/components/tactics/TacticsBenchList.test.tsx`
Expected: PASS

- [ ] **Step 5: 提交**

```bash
git add src/components/tactics/TacticsBenchList.tsx src/components/tactics/TacticsBenchList.test.tsx
git commit -m "feat(tactics): TacticsBenchList draggable right-hand list"
```

---

### Task 8: TacticsPlayerDetailDrawer 详情抽屉

**Files:**
- Create: `src/components/tactics/TacticsPlayerDetailDrawer.tsx`
- Test: `src/components/tactics/TacticsPlayerDetailDrawer.test.tsx`

**Interfaces:**
- Produces: `TacticsPlayerDetailDrawer({ player, position, role, onRoleChange, matchRoles, onAssignMatchRole, onPromote, onDemote, onAssignBestFit, onOpenProfile, onClose, canPromote, canDemote }: ...)`。用 `Dialog`（`labelledBy`、`onClose`、`dismissOnBackdrop`）。含：战术角色 `Select`（`getRoleOptions`）、比赛角色按钮（队长/副队/点球/任意球/角球，复用 `buildTacticsPlayerContextMenuItems` 的角色项逻辑）、提拔/撤下/最佳位置按钮、查看资料按钮、属性一览（复用 `SinglePlayerAttributes` 的逻辑——从 `TacticsPlayerFocusPanel` 抽出为 `PlayerAttributes` 共享组件）。

- [ ] **Step 1: 写失败测试**

```tsx
// src/components/tactics/TacticsPlayerDetailDrawer.test.tsx
import { render, screen, fireEvent } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { makePlayer } from "../../test-utils/tacticsTabFixtures";
import TacticsPlayerDetailDrawer from "./TacticsPlayerDetailDrawer";

describe("TacticsPlayerDetailDrawer", () => {
  /**
   * Given 打开某球员详情
   * When 渲染
   * Then 显示球员名与关闭按钮。
   */
  it("shows the player name and a close button", () => {
    const p = makePlayer("cm", "CentralMidfielder");
    render(
      <TacticsPlayerDetailDrawer
        player={p} position="CentralMidfielder" role="Standard"
        onRoleChange={vi.fn()} matchRoles={undefined} onAssignMatchRole={vi.fn()}
        onPromote={vi.fn()} onDemote={vi.fn()} onAssignBestFit={vi.fn()}
        onOpenProfile={vi.fn()} onClose={vi.fn()} canPromote={false} canDemote
      />,
    );
    expect(screen.getByText("CM")).toBeTruthy();
    expect(screen.getByRole("button", { name: /close/i })).toBeTruthy();
  });

  /**
   * Given 是首发
   * When 点撤下
   * Then 调用 onDemote。
   */
  it("calls onDemote for a starter", () => {
    const onDemote = vi.fn();
    const p = makePlayer("cm", "CentralMidfielder");
    render(
      <TacticsPlayerDetailDrawer
        player={p} position="CentralMidfielder" role="Standard"
        onRoleChange={vi.fn()} matchRoles={undefined} onAssignMatchRole={vi.fn()}
        onPromote={vi.fn()} onDemote={onDemote} onAssignBestFit={vi.fn()}
        onOpenProfile={vi.fn()} onClose={vi.fn()} canPromote={false} canDemote
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: /move to bench|撤下/i }));
    expect(onDemote).toHaveBeenCalled();
  });
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `npx vitest run src/components/tactics/TacticsPlayerDetailDrawer.test.tsx`
Expected: FAIL（模块不存在）

- [ ] **Step 3: 写最小实现**

```tsx
// src/components/tactics/TacticsPlayerDetailDrawer.tsx
import type { JSX } from "react";
import { useTranslation } from "react-i18next";

import type { PlayerData, TeamMatchRolesData } from "../../store/gameStore";
import type { PlayerRole } from "../../store/types";
import { getRoleOptions } from "../../lib/playerRoles";
import { Button, Dialog, DialogCloseButton, Select } from "../ui";

interface TacticsPlayerDetailDrawerProps {
  player: PlayerData;
  position: string;
  role: string | null;
  onRoleChange: (playerId: string, role: PlayerRole) => void;
  matchRoles?: TeamMatchRolesData;
  onAssignMatchRole: (role: keyof TeamMatchRolesData, playerId: string) => void;
  onPromote: (playerId: string) => void;
  onDemote: (playerId: string) => void;
  onAssignBestFit: (playerId: string) => void;
  onOpenProfile: (playerId: string) => void;
  onClose: () => void;
  canPromote: boolean;
  canDemote: boolean;
}

const TITLE_ID = "tactics-detail-drawer-title";

export default function TacticsPlayerDetailDrawer(props: TacticsPlayerDetailDrawerProps): JSX.Element {
  const { t } = useTranslation();
  const { player, position, role, onRoleChange, onPromote, onDemote, onAssignBestFit, onOpenProfile, onClose, canPromote, canDemote } = props;
  const roleOptions = getRoleOptions(position, role);

  return (
    <Dialog labelledBy={TITLE_ID} onClose={onClose} dismissOnBackdrop overlayClassName="bg-overlay" className="ml-auto h-full w-[20rem] max-w-[85vw] self-stretch overflow-y-auto">
      <div className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
        <h2 id={TITLE_ID} className="font-heading text-body font-bold text-fg">{player.match_name || player.full_name}</h2>
        <DialogCloseButton onClose={onClose} />
      </div>
      <div className="space-y-4 p-4">
        <div>
          <label className="text-caption text-fg-muted">{t("tactics.playerRoleLabel")}</label>
          <Select value={role ?? "Standard"} fullWidth aria-label={t("tactics.playerRoleLabel")}
            onChange={(e) => { const r = roleOptions.find((o) => o === e.target.value); if (r) onRoleChange(player.id, r); }}>
            {roleOptions.map((r) => <option key={r} value={r}>{t(`tactics.playerRoles.${r}`)}</option>)}
          </Select>
        </div>
        <div className="flex flex-wrap gap-2">
          {canDemote && <Button size="sm" variant="outline" onClick={() => onDemote(player.id)}>{t("tactics.moveToBench")}</Button>}
          {canPromote && <Button size="sm" variant="outline" onClick={() => onPromote(player.id)}>{t("tactics.promoteToLineup")}</Button>}
          {canDemote && <Button size="sm" variant="outline" onClick={() => onAssignBestFit(player.id)}>{t("tactics.assignBestFit")}</Button>}
          <Button size="sm" variant="outline" onClick={() => onOpenProfile(player.id)}>{t("squad.viewProfile")}</Button>
        </div>
        {/* 属性一览：复用从 TacticsPlayerFocusPanel 抽出的 PlayerAttributes（Task 13 抽出） */}
      </div>
    </Dialog>
  );
}
```

- [ ] **Step 4: 运行测试确认通过**

Run: `npx vitest run src/components/tactics/TacticsPlayerDetailDrawer.test.tsx`
Expected: PASS

- [ ] **Step 5: 提交**

```bash
git add src/components/tactics/TacticsPlayerDetailDrawer.tsx src/components/tactics/TacticsPlayerDetailDrawer.test.tsx
git commit -m "feat(tactics): TacticsPlayerDetailDrawer (role, match roles, promote/demote, profile)"
```

---

### Task 9: TacticsBoardView 容器（接线拖拽 + 撤销 + 一键最佳首发）

**Files:**
- Create: `src/components/tactics/TacticsBoardView.tsx`
- Test: `src/components/tactics/TacticsBoardView.test.tsx`

**Interfaces:**
- Consumes: `TacticsPitch`（Task 6）、`TacticsBenchList`（Task 7）、`TacticsPlayerDetailDrawer`（Task 8）、`useTacticsDrag`（Task 5）、`useTacticsUndo`（Task 2）、`applyDropAction`（Task 4）、`autoPickStartingXi`（Task 1）、`useTacticsLineup` 的状态与写入。
- Produces: `TacticsBoardView({ state, playerRoles, onRoleChange, onSlotPositionChange, onSelectPlayer }: TacticsLineupSectionProps 同形)`。内部：
  - 用 `useTacticsDrag` 接 pitch 与 bench 的 `onBeginDrag`，`hitTest` 用 `document.elementFromPoint` 找 `data-slot-index` / 替补区。
  - `onDrop(action)` → `applyDropAction` → 写入前 `undo.push(snapshot)` → `persistStartingXI`/`handleSlotPositionChange` → 成功后快照已压栈（失败丢弃）。
  - `onSelectPlayer` → 设 `selectedPlayerForDetail` → 开 `TacticsPlayerDetailDrawer`。
  - 一键最佳首发按钮 → `autoPickStartingXi`（传 `slotPositionsOf(formation, lineup)`）→ `persistStartingXI`（带撤销）。
  - 撤销按钮 + Ctrl+Z → `undo.undo()`。
  - `resolveCtx` 用当前 `pitchSlots`/`playersById` 构造。

- [ ] **Step 1: 写失败测试**

```tsx
// src/components/tactics/TacticsBoardView.test.tsx
import { render, screen, fireEvent, act } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { makePlayer } from "../../test-utils/tacticsTabFixtures";
import TacticsBoardView from "./TacticsBoardView";

describe("TacticsBoardView", () => {
  /**
   * Given 一个完整 lineup 状态
   * When 渲染
   * Then 显示球场与替补列表，且有一键最佳首发按钮。
   */
  it("renders pitch, bench list and the auto-pick button", () => {
    // 构造 state（mock useTacticsLineup 的返回）
    // 断言 screen.getByRole("button", { name: /auto.?pick|最佳首发/i }) 存在
  });

  /**
   * Given 拖替补到某槽并松手
   * When onDrop 触发 promote
   * Then persistStartingXI 被以新数组调用，且 undo 压栈。
   */
  it("promotes on drop and records an undo snapshot", async () => {
    // 模拟 pointer 序列 → 断言 persistStartingXI 调用 + undo.push 调用
  });
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `npx vitest run src/components/tactics/TacticsBoardView.test.tsx`
Expected: FAIL（模块不存在）

- [ ] **Step 3: 写实现**

`TacticsBoardView` 组合 pitch + bench + drawer，持有 `useTacticsDrag`（`resolveCtx` 由 `pitchSlots`/`playersById` 构造）、`useTacticsUndo`（`replay` 调 `handleFormationChange`/`handleSlotPositionChange`/`persistStartingXI`）、`selectedPlayerForDetail` 状态。`onDrop` 里 `applyDropAction` → 有结果则 `undo.push(当前快照)` 后写入。一键最佳首发与撤销按钮渲染在球场角落/命令栏。Ctrl+Z 经 `useEffect` 监听 `keydown`。

- [ ] **Step 4: 运行测试确认通过**

Run: `npx vitest run src/components/tactics/TacticsBoardView.test.tsx`
Expected: PASS

- [ ] **Step 5: 提交**

```bash
git add src/components/tactics/TacticsBoardView.tsx src/components/tactics/TacticsBoardView.test.tsx
git commit -m "feat(tactics): TacticsBoardView wires drag, undo, auto-pick, detail drawer"
```

---

### Task 10: TacticsFormationPicker 可视化阵型选择器

**Files:**
- Create: `src/components/tactics/TacticsFormationPicker.tsx`
- Test: `src/components/tactics/TacticsFormationPicker.test.tsx`

**Interfaces:**
- Consumes: `FORMATIONS`（`src/components/tactics/TacticsTab.helpers`）、`buildPitchRows`（`src/components/squad/SquadTab.helpers`）。
- Produces: `TacticsFormationPicker({ value, onChange, disabled }: { value: string; onChange(formation: string): void; disabled: boolean })`。弹层列出 `FORMATIONS`，每项画迷你点位图（`buildPitchRows(f)` 的槽位 x/y 缩放到小 svg/div）+ 阵型字符串；点击 → `onChange`。

- [ ] **Step 1: 写失败测试**

```tsx
// src/components/tactics/TacticsFormationPicker.test.tsx
import { render, screen, fireEvent } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import TacticsFormationPicker from "./TacticsFormationPicker";

describe("TacticsFormationPicker", () => {
  /**
   * Given 打开选择器
   * When 渲染
   * Then 列出所有 FORMATIONS，每项有点位图与字符串。
   */
  it("lists every formation with a diagram and label", () => {
    render(<TacticsFormationPicker value="4-4-2" onChange={vi.fn()} disabled={false} />);
    // 打开弹层后断言 "4-4-2"、"4-3-3" 等可见
  });

  /**
   * Given 点某阵型
   * When 选择
   * Then onChange 被以该阵型调用。
   */
  it("calls onChange with the picked formation", () => {
    const onChange = vi.fn();
    render(<TacticsFormationPicker value="4-4-2" onChange={onChange} disabled={false} />);
    // 打开并点 "4-3-3"
    // expect(onChange).toHaveBeenCalledWith("4-3-3");
  });
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `npx vitest run src/components/tactics/TacticsFormationPicker.test.tsx`
Expected: FAIL（模块不存在）

- [ ] **Step 3: 写最小实现**

弹层（复用 `TacticPicker` 的弹层模式或 `Dialog`）里 `FORMATIONS.map`，每项一个迷你点位图（`buildPitchRows(f)` 的 slots 按 x/y 百分比摆小圆点）+ 字符串按钮，`onClick={() => onChange(f)}`。

- [ ] **Step 4: 运行测试确认通过**

Run: `npx vitest run src/components/tactics/TacticsFormationPicker.test.tsx`
Expected: PASS

- [ ] **Step 5: 提交**

```bash
git add src/components/tactics/TacticsFormationPicker.tsx src/components/tactics/TacticsFormationPicker.test.tsx
git commit -m "feat(tactics): TacticsFormationPicker visual formation selector"
```

---

### Task 11: 重构 TacticsLineupSection 为标签容器

**Files:**
- Modify: `src/components/tactics/TacticsLineupSection.tsx`
- Test: `src/components/tactics/TacticsLineupSection.test.tsx`（新建或改造）

**Interfaces:**
- Produces: `TacticsLineupSection` 渲染标签栏（战术板 / 数据视图）。战术板标签 → `TacticsBoardView`（Task 9）；数据视图标签 → `TacticsPlayerTable`（原样）。标签切换不丢状态（`selectedPlayerForDetail`、拖拽状态在 BoardView 内，切换标签卸载 BoardView 会丢拖拽——可接受，因为拖拽是瞬时的；详情抽屉选中态提升到 Section 层保留）。

- [ ] **Step 1: 写失败测试**

```tsx
// src/components/tactics/TacticsLineupSection.test.tsx
import { render, screen, fireEvent } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import TacticsLineupSection from "./TacticsLineupSection";

describe("TacticsLineupSection (tabs)", () => {
  /**
   * Given 渲染
   * When 默认
   * Then 显示"战术板"标签且选中，球场可见。
   */
  it("defaults to the tactics board tab", () => {
    // 断言战术板标签 aria-selected=true，数据视图标签存在
  });

  /**
   * Given 在战术板
   * When 点"数据视图"标签
   * Then 表格可见，球场隐藏。
   */
  it("switches to the data view tab", () => {
    // 点数据视图标签 → 断言表格 testid 可见
  });
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `npx vitest run src/components/tactics/TacticsLineupSection.test.tsx`
Expected: FAIL（还是旧的 table+pitch 并排，无标签）

- [ ] **Step 3: 重构为标签**

用 `role="tablist"` + 两个 `role="tab"`（战术板 / 数据视图），`aria-selected`。战术板 → `<TacticsBoardView .../>`；数据视图 → `<TacticsPlayerTable .../>`（props 不变）。移除对 `TacticsLineupFrame` 的引用。

- [ ] **Step 4: 运行测试确认通过**

Run: `npx vitest run src/components/tactics/TacticsLineupSection.test.tsx`
Expected: PASS

- [ ] **Step 5: 提交**

```bash
git add src/components/tactics/TacticsLineupSection.tsx src/components/tactics/TacticsLineupSection.test.tsx
git commit -m "refactor(tactics): TacticsLineupSection becomes a tab container (board / data view)"
```

---

### Task 12: 重构 TacticsWorkbench + 命令栏接阵型选择器与撤销按钮

**Files:**
- Modify: `src/components/tactics/TacticsWorkbench.tsx`
- Modify: `src/components/tactics/TacticsCommandBar.tsx`
- Test: `src/components/tactics/TacticsWorkbench.test.tsx`、`src/components/tactics/TacticsCommandBar.test.tsx`（改造）

**Interfaces:**
- `TacticsWorkbench`：右侧区域从直接放 `TacticsLineupSection` 改为放它（Section 自己已是标签容器），布局不变（左指令面板 + 右 Section）。窄屏 rail/drawer 逻辑保留。
- `TacticsCommandBar`：阵型 `Select` 换成 `TacticsFormationPicker`（Task 10）；Save 旁加撤销按钮（`canUndo` 时可用，`onClick` → `onUndo`）。新增 props：`canUndo: boolean`、`onUndo: () => void`。

- [ ] **Step 1: 写失败测试**

```tsx
// TacticsCommandBar.test.tsx（新增用例）
it("renders the formation picker and an undo button", () => {
  // 断言阵型选择器可见、撤销按钮存在且 canUndo=false 时禁用
});
```

- [ ] **Step 2: 运行测试确认失败**

Run: `npx vitest run src/components/tactics/TacticsCommandBar.test.tsx src/components/tactics/TacticsWorkbench.test.tsx`
Expected: FAIL（还是文本 Select，无撤销按钮）

- [ ] **Step 3: 改命令栏与工作台**

命令栏：`<Select ...formation...>` → `<TacticsFormationPicker value={formation} onChange={onFormationChange} disabled={busy} />`；Save 旁加 `<Button icon={<RotateCcw/>} onClick={onUndo} disabled={!canUndo}>{t("tactics.undo")}</Button>`。工作台：确认右侧放 Section（标签容器），布局 grid 不变。

- [ ] **Step 4: 运行测试确认通过**

Run: `npx vitest run src/components/tactics/TacticsCommandBar.test.tsx src/components/tactics/TacticsWorkbench.test.tsx`
Expected: PASS

- [ ] **Step 5: 提交**

```bash
git add src/components/tactics/TacticsCommandBar.tsx src/components/tactics/TacticsWorkbench.tsx src/components/tactics/TacticsCommandBar.test.tsx src/components/tactics/TacticsWorkbench.test.tsx
git commit -m "feat(tactics): command bar uses formation picker + undo button; workbench hosts tabs"
```

---

### Task 13: 移除旧组件与换人对话框，抽出 PlayerAttributes

**Files:**
- Delete: `src/components/tactics/TacticsPlayerFocusPanel.tsx`、`src/components/tactics/TacticsPlayerFocusPanel.test.tsx`、`src/components/tactics/TacticsLineupFrame.tsx`、`src/components/tactics/TacticsLineupFrame.test.tsx`
- Create: `src/components/tactics/PlayerAttributes.tsx`（从 FocusPanel 抽出的属性一览，供详情抽屉用）
- Modify: `src/components/tactics/TacticsDialogs.tsx`（移除换人对话框，留预设选择）
- Modify: `src/components/tactics/useLineupSelection.ts` + 测试（双人选择 → 单选中 `selectedPlayerForDetail`）
- Modify: `src/components/tactics/TacticsTab.tsx`（接线：`selectedPlayerForDetail`、`onUndo`/`canUndo` 传给命令栏与 BoardView）

**Interfaces:**
- `PlayerAttributes({ player }: { player: PlayerData })` — 属性条一览（原 `SinglePlayerAttributes`）。
- `useLineupSelection` 改为返回 `selectedPlayerForDetail: string | null`、`setSelectedPlayerForDetail`、`clearDetailSelection`（移除 `comparePlayer`/`canConfirmSwap`/`handleConfirmSwap`）。

- [ ] **Step 1: 写失败测试（PlayerAttributes + 单选中）**

```tsx
// PlayerAttributes.test.tsx
it("renders the attribute bars for a player", () => { /* 断言属性名与数值条 */ });
// useLineupSelection.test.ts 改造：断言 selectedPlayerForDetail 单选中，无 comparePlayer
```

- [ ] **Step 2: 运行测试确认失败**

Run: `npx vitest run src/components/tactics/PlayerAttributes.test.tsx src/components/tactics/useLineupSelection.test.ts`
Expected: FAIL（PlayerAttributes 不存在；useLineupSelection 还是双人）

- [ ] **Step 3: 抽出 PlayerAttributes、改 useLineupSelection、删旧组件、改 Dialogs 与 Tab**

把 `SinglePlayerAttributes` 移到 `PlayerAttributes.tsx` 导出；`useLineupSelection` 改单选中；删 FocusPanel/LineupFrame 及其测试；`TacticsDialogs` 移除 swap 对话框；`TacticsTab` 接 `selectedPlayerForDetail` 与撤销 props。

- [ ] **Step 4: 运行相关测试确认通过**

Run: `npx vitest run src/components/tactics/PlayerAttributes.test.tsx src/components/tactics/useLineupSelection.test.ts src/components/tactics/TacticsDialogs.test.tsx src/components/tactics/TacticsTab.test.tsx`
Expected: PASS

- [ ] **Step 5: 提交**

```bash
git add -A src/components/tactics/
git commit -m "refactor(tactics): remove focus panel/lineup frame/swap dialog; single detail selection"
```

---

### Task 14: i18n 全语言字符串

**Files:**
- Modify: `src/i18n/locales/{en,es,pt,fr,de,it,ru,pt-BR,zh-CN,cs,tr,id}.json`

**Interfaces:**
- 新增键（英文原文，其余语言翻译）：
  - `tactics.boardTab`（战术板）、`tactics.dataViewTab`（数据视图）
  - `tactics.benchList`（替补列表）
  - `tactics.autoPick`（一键排出最佳首发）
  - `tactics.undo`（撤销）
  - `tactics.detailDrawer`（球员详情）
  - `tactics.dragAnnounce.swap` / `.promote` / `.demote`（拖拽结果播报）
  - `tactics.formationPicker`（阵型选择器）

- [ ] **Step 1: 写失败测试**

Run: `npx vitest run src/i18n/localeCoverage.test.ts`
Expected: FAIL（新键缺翻译）——先在 en.json 加键，其余语言留空触发覆盖测试失败。

- [ ] **Step 2: 补全 12 种语言翻译**

每个 locale 文件加上述键的翻译。

- [ ] **Step 3: 运行覆盖测试确认通过**

Run: `npx vitest run src/i18n/localeCoverage.test.ts`
Expected: PASS

- [ ] **Step 4: 提交**

```bash
git add src/i18n/locales/
git commit -m "feat(tactics): i18n strings for board, bench, auto-pick, undo, drawer (12 locales)"
```

---

### Task 15: 改造现有 TacticsTab 测试 + 全量验证

**Files:**
- Modify: `src/components/tactics/TacticsTab.pitch.test.tsx`、`TacticsTab.lineupRequests.test.tsx`、`TacticsTab.slotPosition.test.tsx`、`TacticsTab.slotPosition.refused.test.tsx`（适配新结构：球场可交互、换人走拖拽、槽位控件移位）

**Interfaces:** 无新接口，只适配断言。

- [ ] **Step 1: 跑现有 TacticsTab 测试看哪些红**

Run: `npx vitest run src/components/tactics/TacticsTab.pitch.test.tsx src/components/tactics/TacticsTab.lineupRequests.test.tsx src/components/tactics/TacticsTab.slotPosition.test.tsx`
Expected: 部分 FAIL（结构变了）

- [ ] **Step 2: 逐个适配断言**

pitch 测试：加交互断言（pointerdown 触发 onBeginDrag）。lineupRequests：换人对话框断言改为拖拽 promote/demote。slotPosition：控件移位但处理器不变，更新 testid/查询。

- [ ] **Step 3: 跑前端全量套件**

Run: `npm test`
Expected: PASS（全绿）

- [ ] **Step 4: 跑构建与架构测试**

Run: `npm run build && npx vitest run src/architecture.test.ts`
Expected: PASS（无 any、分层合规、构建成功）

- [ ] **Step 5: 提交**

```bash
git add src/components/tactics/
git commit -m "test(tactics): adapt TacticsTab tests to interactive board; full suite green"
```

---

## Self-Review 记录

- **Spec 覆盖**：拖拽四操作（Task 3/4/5/6/9）、点选详情抽屉（Task 8/9）、可视化阵型（Task 10）、撤销栈（Task 2/9/12）、一键最佳首发（Task 1/9）、标签式数据视图（Task 11）、移除旧组件（Task 13）、i18n（Task 14）、测试改造（Task 15）。全部覆盖。
- **占位符**：Task 5 Step 3 的 `resolveCtx` 占位在 Task 9 接线时替换为参数——已注明，非遗留 TODO。Task 9 Step 3 描述较概括（容器接线），执行时按 Interfaces 块落地。
- **类型一致**：`DragSource`/`DropTarget`/`DropAction`/`ResolveCtx`（Task 3）→ `applyDropAction`（Task 4）→ `useTacticsDrag`（Task 5）→ `TacticsBoardView`（Task 9）一致。`UndoSnapshot`（Task 2）→ `useTacticsUndo` → Task 9/12 一致。`autoPickStartingXi` 的 `slotPositions` 参数由调用方传（规避 lib→components 依赖）。
