import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { makePlayer, makeTeam } from "../../test-utils/tacticsTabFixtures";
import type { PlayerData } from "../../store/gameStore";
import TacticsLineupSection from "./TacticsLineupSection";
import type { TacticsPitchSlot } from "./TacticsTab.helpers";

/** 拖拽机 mock：阵容区测试不真拖，只验布局与标签。 */
const dragProps = {
  onBeginDrag: vi.fn(),
  ghost: null,
  draggingPlayerId: null,
  hoverSlot: null,
  onDetailSelect: vi.fn(),
  handleAutoPick: vi.fn(),
  undo: { canUndo: false, isReplaying: false, undo: vi.fn(), push: vi.fn(), clear: vi.fn() },
};

function buildState() {
  const gk = makePlayer("gk", "Goalkeeper");
  const lb = makePlayer("lb", "LeftBack");
  const cm = makePlayer("cm", "CentralMidfielder");
  const sub = makePlayer("sub", "LeftBack");
  const players: PlayerData[] = [gk, lb, cm, sub];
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
    bench: [sub],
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
    persistStartingXI: vi.fn().mockResolvedValue(true),
    xiActivePosition: new Map<string, string>(),
    pitchSlots,
    outOfPositionCount: 0,
    effectiveMatchRoles: {
      captain: null, penalty_taker: null, free_kick_taker: null, corner_taker: null, vice_captain: null,
    },
    autoSetPieces: {
      captain: null, penalty_taker: null, free_kick_taker: null, corner_taker: null, vice_captain: null,
    },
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
  };
}

describe("TacticsLineupSection (tabs)", () => {
  /**
   * Given 渲染
   * When 默认
   * Then "战术板"标签选中，球场可见。
   */
  it("defaults to the tactics board tab with the pitch visible", () => {
    render(
      <TacticsLineupSection
        state={buildState()}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSlotPositionChange={vi.fn()}
        onSelectPlayer={vi.fn()}
        {...dragProps}
      />,
    );
    const boardTab = screen.getByRole("tab", { name: /tactics board|战术板/i });
    expect(boardTab).toHaveAttribute("aria-selected", "true");
    expect(screen.getByTestId("pitch-player-gk")).toBeTruthy();
  });

  /**
   * Given 在战术板
   * When 点"数据视图"标签
   * Then 表格可见，球场隐藏。
   */
  it("switches to the data view tab showing the table", () => {
    render(
      <TacticsLineupSection
        state={buildState()}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSlotPositionChange={vi.fn()}
        onSelectPlayer={vi.fn()}
        {...dragProps}
      />,
    );
    fireEvent.click(screen.getByRole("tab", { name: /data view|数据视图/i }));
    expect(screen.getByTestId("xi-row-gk")).toBeTruthy();
    expect(screen.queryByTestId("pitch-player-gk")).toBeNull();
  });

  /**
   * Given 传入指令条槽（阵型/风格/保存等控件）
   * When 在战术板
   * Then 指令条渲染在标签行，与球场同屏。
   */
  it("renders the command bar slot on the board tab", () => {
    const commandBar = (
      <div role="group" aria-label="tactics.tacticBar">
        controls
      </div>
    );
    render(
      <TacticsLineupSection
        state={buildState()}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSlotPositionChange={vi.fn()}
        onSelectPlayer={vi.fn()}
        commandBar={commandBar}
        {...dragProps}
      />,
    );
    expect(screen.getByRole("group", { name: "tactics.tacticBar" })).toBeInTheDocument();
  });

  /**
   * Given 传入指令条槽，在战术板
   * When 切到数据视图标签
   * Then 指令条仍然可见（阵型/风格在两个视图下都能改）。
   */
  it("keeps the command bar slot visible on the data view tab", () => {
    const commandBar = (
      <div role="group" aria-label="tactics.tacticBar">
        controls
      </div>
    );
    render(
      <TacticsLineupSection
        state={buildState()}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSlotPositionChange={vi.fn()}
        onSelectPlayer={vi.fn()}
        commandBar={commandBar}
        {...dragProps}
      />,
    );
    fireEvent.click(screen.getByRole("tab", { name: /data view|数据视图/i }));
    expect(screen.getByRole("group", { name: "tactics.tacticBar" })).toBeInTheDocument();
  });
});
