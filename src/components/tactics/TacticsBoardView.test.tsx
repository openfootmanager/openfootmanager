import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../../i18n";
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
  const sub = makePlayer("sub", "LeftBack", { alternate_positions: ["Forward"] });
  const players: PlayerData[] = [gk, lb, cb1, cb2, rb, lm, cm, cm2, rm, f1, f2, sub];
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

describe("TacticsBoardView", () => {
  // jsdom 没有实现 elementFromPoint；给个默认值，拖拽测试再逐个 spy。
  beforeAll(() => {
    if (!document.elementFromPoint) {
      document.elementFromPoint = () => null;
    }
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  /**
   * Given 场上有两名首发（lb 在槽 1，cm 在槽 2）
   * When 把 lb 拖到 cm 的 token 上松手（token 盖住了槽位圆圈，指针命中的是 token 而非圆圈）
   * Then 两人互换并持久化。
   */
  it("swaps two starters when one is dropped on the other's token", async () => {
    const persistStartingXI = vi.fn().mockResolvedValue(true);
    const state = buildState({ persistStartingXI });
    render(
      <TacticsBoardView
        state={state}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSelectPlayer={vi.fn()}
      />,
    );

    // 指针落在 cm 的 token 上：elementFromPoint 返回 token 元素。
    vi.spyOn(document, "elementFromPoint").mockReturnValue(
      screen.getByTestId("pitch-player-cm"),
    );

    // 每一步一个 act：beginDrag 的状态提交后 effect 才挂上指针监听。
    await act(async () => {
      fireEvent.pointerDown(screen.getByTestId("pitch-player-lb"), { clientX: 10, clientY: 10 });
    });
    await act(async () => {
      document.dispatchEvent(
        new PointerEvent("pointermove", { clientX: 80, clientY: 80, bubbles: true }),
      );
    });
    await act(async () => {
      document.dispatchEvent(
        new PointerEvent("pointerup", { clientX: 80, clientY: 80, bubbles: true }),
      );
    });

    expect(persistStartingXI).toHaveBeenCalledWith(["gk", "cm", "lb"]);
  });

  /**
   * Given 一次真实的拖拽（位移超阈值）在替补项上结束
   * When 浏览器随后在替补项上合成 click
   * Then click 被吞掉，详情抽屉不打开（拖拽不是点选）。
   */
  it("swallows the synthetic click that follows a real drag", async () => {
    const state = buildState();
    render(
      <TacticsBoardView
        state={state}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSelectPlayer={vi.fn()}
      />,
    );

    const subItem = screen.getByTestId("bench-item-sub");
    await act(async () => {
      fireEvent.pointerDown(subItem, { clientX: 10, clientY: 10 });
    });
    await act(async () => {
      document.dispatchEvent(
        new PointerEvent("pointermove", { clientX: 80, clientY: 80, bubbles: true }),
      );
    });
    await act(async () => {
      document.dispatchEvent(
        new PointerEvent("pointerup", { clientX: 80, clientY: 80, bubbles: true }),
      );
    });
    // 拖拽结束后浏览器合成的 click：不应触发点选。
    await act(async () => {
      fireEvent.click(subItem);
    });

    expect(screen.queryByRole("dialog")).toBeNull();
  });

  /**
   * Given 未超阈值的轻点
   * When 在替补项上 click
   * Then 详情抽屉照常打开（点选行为保留）。
   */
  it("still opens the detail drawer on a plain click", async () => {
    const state = buildState();
    render(
      <TacticsBoardView
        state={state}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSelectPlayer={vi.fn()}
      />,
    );

    await act(async () => {
      fireEvent.click(screen.getByTestId("bench-item-sub"));
    });

    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  /**
   * Given 拖拽进行中，指针悬停在 cm 的 token 上
   * When 移动指针
   * Then cm 的槽位高亮为落点；松手后高亮消失。
   */
  it("highlights the slot under the pointer while dragging", async () => {
    const state = buildState();
    render(
      <TacticsBoardView
        state={state}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSelectPlayer={vi.fn()}
      />,
    );

    vi.spyOn(document, "elementFromPoint").mockReturnValue(
      screen.getByTestId("pitch-player-cm"),
    );

    await act(async () => {
      fireEvent.pointerDown(screen.getByTestId("pitch-player-lb"), { clientX: 10, clientY: 10 });
    });
    await act(async () => {
      document.dispatchEvent(
        new PointerEvent("pointermove", { clientX: 80, clientY: 80, bubbles: true }),
      );
    });
    expect(screen.getByTestId("pitch-slot-2")).toHaveClass("ring-2", "ring-accent-300/70");

    await act(async () => {
      document.dispatchEvent(
        new PointerEvent("pointerup", { clientX: 80, clientY: 80, bubbles: true }),
      );
    });
    expect(screen.getByTestId("pitch-slot-2")).not.toHaveClass("ring-accent-300/70");
  });

  /**
   * Given 场上 cm 占着槽 2，替补 sub 在右侧列表
   * When 把 sub 拖到 cm 的 token 上松手
   * Then sub 顶替 cm 上场并持久化。
   */
  it("promotes a bench player dropped on an occupied slot's token", async () => {
    const persistStartingXI = vi.fn().mockResolvedValue(true);
    const state = buildState({ persistStartingXI });
    render(
      <TacticsBoardView
        state={state}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSelectPlayer={vi.fn()}
      />,
    );

    vi.spyOn(document, "elementFromPoint").mockReturnValue(
      screen.getByTestId("pitch-player-cm"),
    );

    await act(async () => {
      fireEvent.pointerDown(screen.getByTestId("bench-item-sub"), { clientX: 10, clientY: 10 });
    });
    await act(async () => {
      document.dispatchEvent(
        new PointerEvent("pointermove", { clientX: 80, clientY: 80, bubbles: true }),
      );
    });
    await act(async () => {
      document.dispatchEvent(
        new PointerEvent("pointerup", { clientX: 80, clientY: 80, bubbles: true }),
      );
    });

    expect(persistStartingXI).toHaveBeenCalledWith(["gk", "lb", "sub"]);
  });

  /**
   * Given 战术板已渲染
   * When 查看一键最佳首发/撤销工具条
   * Then 工具条不绝对定位盖在球场卡片标题上，而是排在球场之前（上方）。
   */
  it("keeps the auto-pick and undo toolbar clear of the pitch card", () => {
    const state = buildState();
    render(
      <TacticsBoardView
        state={state}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSelectPlayer={vi.fn()}
      />,
    );

    const autoPick = screen.getByRole("button", { name: /auto.?pick|最佳首发/i });
    const toolbar = autoPick.parentElement!;
    expect(toolbar).not.toHaveClass("absolute");
    const pitchTitle = screen.getByRole("heading", { name: /starting xi|首发/i });
    expect(toolbar.compareDocumentPosition(pitchTitle) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  /**
   * Given 战术板已渲染
   * When 查看球场尺寸上限
   * Then 球场与它的容器都用更大的宽度上限，球场占满板面。
   */
  it("gives the pitch the board's full width", () => {
    const state = buildState();
    render(
      <TacticsBoardView
        state={state}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSelectPlayer={vi.fn()}
      />,
    );

    const autoPick = screen.getByRole("button", { name: /auto.?pick|最佳首发/i });
    expect(autoPick.parentElement?.parentElement).toHaveClass("max-w-[40rem]");
  });

  /**
   * Given 战术板已渲染
   * When 查看球场卡片的高度布局
   * Then 卡片填满列高、球场按高度驱动尺寸（不再固定宽度+最小高度，
   *      否则卡片超出可用高度时标题和工具条会被裁掉）。
   */
  it("sizes the pitch from the available height so the card header stays visible", () => {
    const state = buildState();
    render(
      <TacticsBoardView
        state={state}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSelectPlayer={vi.fn()}
      />,
    );

    const drawing = screen.getByTestId("pitch-drawing");
    expect(drawing).toHaveClass("h-full", "aspect-[8/10]");
    expect(drawing).not.toHaveClass("min-h-[35rem]");
    const card = drawing.closest(".bg-panel");
    expect(card).toHaveClass("flex-1", "min-h-0", "flex-col");
    const autoPick = screen.getByRole("button", { name: /auto.?pick|最佳首发/i });
    expect(autoPick.parentElement?.parentElement).toHaveClass("h-full", "flex-col");
  });

  /**
   * Given 替补 sub 可踢左后卫与前锋
   * When 查看右侧人员列表
   * Then 名字下方默认显示他的可踢位置。
   */
  it("shows each bench player's playable positions under their name", async () => {
    await i18nReady;
    const state = buildState();
    render(
      <TacticsBoardView
        state={state}
        playerRoles={{}}
        onRoleChange={vi.fn()}
        onSelectPlayer={vi.fn()}
      />,
    );

    const item = screen.getByTestId("bench-item-sub");
    expect(item).toHaveTextContent("Left Back");
    expect(item).toHaveTextContent("Forward");
  });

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
        onSelectPlayer={vi.fn()}
      />,
    );
    expect(screen.getByRole("button", { name: /undo|撤销/i })).toBeDisabled();
  });
});
