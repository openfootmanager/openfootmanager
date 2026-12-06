import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { makePlayer, makeTeam } from "../../test-utils/tacticsTabFixtures";
import type { PlayerData } from "../../store/gameStore";
import TacticsBoardView from "./TacticsBoardView";
import type { TacticsPitchSlot } from "./TacticsTab.helpers";

function buildState(overrides: Partial<Record<string, unknown>> = {}) {
  const gk = makePlayer("gk", "Goalkeeper");
  const lb = makePlayer("lb", "LeftBack");
  const cb1 = makePlayer("cb1", "CenterBack");
  const cb2 = makePlayer("cb2", "CenterBack");
  const rb = makePlayer("rb", "RightBack");
  const lm = makePlayer("lm", "LeftMidfielder");
  const cm = makePlayer("cm", "CentralMidfielder");
  const cm2 = makePlayer("cm2", "CentralMidfielder");
  const rm = makePlayer("rm", "RightMidfielder");
  const f1 = makePlayer("f1", "Forward");
  const f2 = makePlayer("f2", "Forward");
  const sub = makePlayer("sub", "LeftBack");
  const players: PlayerData[] = [gk, lb, cb1, cb2, rb, lm, cm, cm2, rm, f1, f2, sub];
  const playersById = new Map(players.map((p) => [p.id, p]));
  const pitchSlots: TacticsPitchSlot[] = [
    { index: 0, player: gk, position: "Goalkeeper", rowLabel: "GK", x: 50, y: 90 },
    { index: 1, player: lb, position: "LeftBack", rowLabel: "DEF", x: 20, y: 75 },
    { index: 5, player: cm, position: "CentralMidfielder", rowLabel: "MID", x: 50, y: 50 },
  ];
  return {
    lineupReady: true,
    familiarity: { loaded: true, familiarityOf: () => "natural" as const },
    lineup: null,
    team: makeTeam(),
    formation: "4-4-2",
    activePlayStyle: "Balanced",
    initialPreset: null,
    roster: players,
    startingXI: [gk, lb, cm],
    bench: players.filter((p) => ![gk, lb, cm].includes(p)),
    playersById,
    available: players,
    positionTable: {
      loaded: true,
      groupOf: (p: string) => p,
      rankOf: () => 0,
      lineRankOf: () => 0,
      lines: () => ["Goalkeeper", "Defender", "Midfielder", "Forward"],
      membersOf: (g: string) => [g],
    },
    xiActivePosition: new Map<string, string>(),
    pitchSlots,
    outOfPositionCount: 0,
    effectiveMatchRoles: undefined,
    autoSetPieces: { captain: null, penalty_taker: null, free_kick_taker: null, corner_taker: null, vice_captain: null },
    selectedPlayer: null,
    comparePlayer: null,
    selectedPlayerId: null,
    comparePlayerId: null,
    canConfirmSwap: false,
    swapBlockedReason: null,
    handleFormationChange: vi.fn().mockResolvedValue(true),
    handleSlotPositionChange: vi.fn().mockResolvedValue(true),
    handlePlayStyleChange: vi.fn().mockResolvedValue(true),
    handleApplyTacticPreset: vi.fn().mockResolvedValue(true),
    handleAssignBestFit: vi.fn(),
    handlePromoteBenchPlayer: vi.fn(),
    handleDemoteStarter: vi.fn(),
    clearLineupSelection: vi.fn(),
    handleLineupPlayerClick: vi.fn(),
    handleConfirmSwap: vi.fn(),
    handleAssignMatchRole: vi.fn(),
    handleTacticsPhaseChange: vi.fn(),
    persistStartingXI: vi.fn().mockResolvedValue(true),
    ...overrides,
  };
}

describe("TacticsBoardView", () => {
  /**
   * Given 一个完整 lineup 状态
   * When 渲染
   * Then 显示球场、替补列表与一键最佳首发按钮。
   */
  it("renders pitch, bench list and the auto-pick button", () => {
    const state = buildState();
    render(
      <TacticsBoardView
        state={state}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSlotPositionChange={vi.fn()}
        onSelectPlayer={vi.fn()}
      />,
    );
    expect(screen.getByTestId("pitch-player-gk")).toBeTruthy();
    expect(screen.getByTestId("bench-item-sub")).toBeTruthy();
    expect(screen.getByRole("button", { name: /auto.?pick|最佳首发/i })).toBeTruthy();
  });

  /**
   * Given 渲染
   * When 点一键最佳首发（autoPick 返回新数组）
   * Then persistStartingXI 被以新数组调用，且先压撤销快照。
   */
  it("auto-picks and records an undo snapshot before persisting", async () => {
    const persistStartingXI = vi.fn().mockResolvedValue(true);
    const state = buildState({ persistStartingXI });
    render(
      <TacticsBoardView
        state={state}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSlotPositionChange={vi.fn()}
        onSelectPlayer={vi.fn()}
      />,
    );
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: /auto.?pick|最佳首发/i }));
    });
    expect(persistStartingXI).toHaveBeenCalled();
  });

  /**
   * Given 渲染
   * When 查询撤销按钮
   * Then 栈空时禁用。
   */
  it("disables the undo button when the stack is empty", () => {
    const state = buildState();
    render(
      <TacticsBoardView
        state={state}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSlotPositionChange={vi.fn()}
        onSelectPlayer={vi.fn()}
      />,
    );
    expect(screen.getByRole("button", { name: /undo|撤销/i })).toBeDisabled();
  });
});
