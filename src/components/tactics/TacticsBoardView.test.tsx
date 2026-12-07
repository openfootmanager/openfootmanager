import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { makePlayer, makeTeam } from "../../test-utils/tacticsTabFixtures";
import type { PlayerData } from "../../store/gameStore";
import TacticsBoardView from "./TacticsBoardView";
import type { TacticsPitchSlot } from "./TacticsTab.helpers";

function buildState(overrides: Partial<Record<string, unknown>> = {}) {
  const gk = makePlayer("gk", "Goalkeeper");
  const lb = makePlayer("lb", "LeftBack");
  const cm = makePlayer("cm", "CentralMidfielder");
  const players: PlayerData[] = [gk, lb, cm];
  const playersById = new Map(players.map((p) => [p.id, p]));
  const pitchSlots: TacticsPitchSlot[] = [
    { index: 0, player: gk, position: "Goalkeeper", rowLabel: "GK", x: 50, y: 90 },
    { index: 1, player: lb, position: "LeftBack", rowLabel: "DEF", x: 20, y: 75 },
    { index: 2, player: cm, position: "CentralMidfielder", rowLabel: "MID", x: 50, y: 50 },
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
    startingXI: players,
    bench: [],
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
    effectiveMatchRoles: { captain: null, penalty_taker: null, free_kick_taker: null, corner_taker: null, vice_captain: null },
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

/** 拖拽机 mock：球场列测试不真拖，只验工具条与球场布局。 */
const dragProps = {
  onBeginDrag: vi.fn(),
  ghost: null,
  draggingPlayerId: null,
  hoverSlot: null,
  onDetailSelect: vi.fn(),
  handleAutoPick: vi.fn(),
  undo: { canUndo: false, isReplaying: false, undo: vi.fn(), push: vi.fn(), clear: vi.fn() },
};

describe("TacticsBoardView (pitch column)", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  /**
   * Given 战术板球场列已渲染
   * When 查看一键最佳首发/撤销工具条
   * Then 工具条不绝对定位盖在球场卡片标题上，而是排在球场之前（上方）。
   */
  it("keeps the auto-pick and undo toolbar clear of the pitch card", () => {
    render(<TacticsBoardView state={buildState()} {...dragProps} />);

    const autoPick = screen.getByRole("button", { name: /auto.?pick|最佳首发/i });
    const toolbar = autoPick.parentElement!;
    expect(toolbar).not.toHaveClass("absolute");
    const pitchTitle = screen.getByRole("heading", { name: /starting xi|首发/i });
    expect(toolbar.compareDocumentPosition(pitchTitle) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  /**
   * Given 战术板球场列已渲染
   * When 查看球场尺寸上限
   * Then 球场与它的容器都用更大的宽度上限，球场占满板面。
   */
  it("gives the pitch the board's full width", () => {
    render(<TacticsBoardView state={buildState()} {...dragProps} />);

    const autoPick = screen.getByRole("button", { name: /auto.?pick|最佳首发/i });
    expect(autoPick.parentElement?.parentElement).toHaveClass("max-w-[40rem]");
  });

  /**
   * Given 战术板球场列已渲染
   * When 查看球场卡片的高度布局
   * Then 卡片填满列高、球场按高度驱动尺寸。
   */
  it("sizes the pitch from the available height so the card header stays visible", () => {
    render(<TacticsBoardView state={buildState()} {...dragProps} />);

    const drawing = screen.getByTestId("pitch-drawing");
    expect(drawing).toHaveClass("h-full", "aspect-[8/10]");
    expect(drawing).not.toHaveClass("min-h-[35rem]");
    const card = drawing.closest(".bg-panel");
    expect(card).toHaveClass("flex-1", "min-h-0", "flex-col");
    const autoPick = screen.getByRole("button", { name: /auto.?pick|最佳首发/i });
    expect(autoPick.parentElement?.parentElement).toHaveClass("h-full", "flex-col");
  });

  /**
   * Given 渲染
   * When 点一键最佳首发（handleAutoPick 被调用）
   * Then 工具条按钮触发 handleAutoPick。
   */
  it("auto-pick button calls handleAutoPick", () => {
    const handleAutoPick = vi.fn();
    render(<TacticsBoardView state={buildState()} {...dragProps} handleAutoPick={handleAutoPick} />);

    fireEvent.click(screen.getByRole("button", { name: /auto.?pick|最佳首发/i }));
    expect(handleAutoPick).toHaveBeenCalled();
  });

  /**
   * Given 渲染
   * When 查询撤销按钮
   * Then 栈空时禁用。
   */
  it("disables the undo button when the stack is empty", () => {
    render(<TacticsBoardView state={buildState()} {...dragProps} />);
    expect(screen.getByRole("button", { name: /undo|撤销/i })).toBeDisabled();
  });
});
