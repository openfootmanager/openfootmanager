import { fireEvent, render, screen } from "@testing-library/react";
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

const baseProps = {
  familiarity: { loaded: true, familiarityOf: () => "natural" as const },
  lineupReady: true,
  formation: "4-4-2",
  selectedPlayerId: null,
  comparePlayerId: null,
  outOfPositionCount: 0,
  pitchSlots: slots(),
  ghost: null,
  draggingPlayerId: null,
  hoverSlot: null,
};

describe("TacticsPitch (interactive)", () => {
  /**
   * Given 渲染球场并传入 onBeginDrag
   * When 对某 token pointerdown
   * Then 调用 onBeginDrag（带该球员的 starter source）。
   */
  it("calls onBeginDrag on token pointerdown", () => {
    const onBeginDrag = vi.fn();
    render(
      <TacticsPitch {...baseProps} onBeginDrag={onBeginDrag} onSelectPlayer={vi.fn()} />,
    );
    fireEvent.pointerDown(screen.getByTestId("pitch-player-gk"), { clientX: 10, clientY: 10 });
    expect(onBeginDrag).toHaveBeenCalledWith(
      { kind: "starter", playerId: "gk", fromSlot: 0 },
      expect.anything(),
    );
  });

  /**
   * Given 某球员正被拖
   * When 渲染
   * Then 该 token 变暗（opacity-50）。
   */
  it("dims the dragged token", () => {
    render(
      <TacticsPitch
        {...baseProps}
        onBeginDrag={vi.fn()}
        onSelectPlayer={vi.fn()}
        draggingPlayerId="gk"
      />,
    );
    expect(
      screen.getByTestId("pitch-player-gk").closest("[class*='opacity-50']"),
    ).not.toBeNull();
  });

  /**
   * Given 未传入交互 props（纯展示用法）
   * When 对 token pointerdown
   * Then 不报错（onBeginDrag 可选）。
   */
  it("stays display-only when interactive props are omitted", () => {
    const { pitchSlots, ...displayOnly } = baseProps;
    render(<TacticsPitch {...displayOnly} pitchSlots={pitchSlots} />);
    expect(() =>
      fireEvent.pointerDown(screen.getByTestId("pitch-player-gk"), {
        clientX: 10,
        clientY: 10,
      }),
    ).not.toThrow();
  });
});

describe("TacticsPitch (lineup actions in the card header)", () => {
  const undoEmpty = { canUndo: false, isReplaying: false, undo: vi.fn() };

  /**
   * Given 传入了 handleAutoPick 与 undo
   * When 渲染
   * Then 一键最佳首发/撤销两个按钮都在球场卡片头部内，与标题同一行。
   */
  it("renders auto-pick and undo inside the card header when the props are provided", () => {
    render(
      <TacticsPitch
        {...baseProps}
        onBeginDrag={vi.fn()}
        onSelectPlayer={vi.fn()}
        handleAutoPick={vi.fn()}
        undo={undoEmpty}
      />,
    );

    const autoPick = screen.getByRole("button", { name: /auto.?pick|最佳首发/i });
    const undo = screen.getByRole("button", { name: /undo|撤销/i });
    const header = autoPick.closest("[class*='rounded-t-xl']");
    expect(header).not.toBeNull();
    expect(header).toContainElement(screen.getByRole("heading", { name: /starting xi|首发/i }));
    expect(header).toContainElement(undo);
  });

  /**
   * Given 未传入 handleAutoPick/undo（纯展示用法）
   * When 渲染
   * Then 头部没有一键最佳首发/撤销按钮。
   */
  it("renders no lineup actions when the props are omitted", () => {
    const { pitchSlots, ...displayOnly } = baseProps;
    render(<TacticsPitch {...displayOnly} pitchSlots={pitchSlots} />);

    expect(screen.queryByRole("button", { name: /auto.?pick|最佳首发/i })).toBeNull();
    expect(screen.queryByRole("button", { name: /undo|撤销/i })).toBeNull();
  });

  /**
   * Given 传入了 handleAutoPick
   * When 点一键最佳首发
   * Then 触发 handleAutoPick。
   */
  it("auto-pick calls handleAutoPick", () => {
    const handleAutoPick = vi.fn();
    render(
      <TacticsPitch
        {...baseProps}
        onBeginDrag={vi.fn()}
        onSelectPlayer={vi.fn()}
        handleAutoPick={handleAutoPick}
        undo={undoEmpty}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: /auto.?pick|最佳首发/i }));
    expect(handleAutoPick).toHaveBeenCalled();
  });

  /**
   * Given 撤销栈为空
   * When 渲染
   * Then 撤销按钮禁用。
   */
  it("disables undo when the stack is empty", () => {
    render(
      <TacticsPitch
        {...baseProps}
        onBeginDrag={vi.fn()}
        onSelectPlayer={vi.fn()}
        handleAutoPick={vi.fn()}
        undo={undoEmpty}
      />,
    );

    expect(screen.getByRole("button", { name: /undo|撤销/i })).toBeDisabled();
  });
});
