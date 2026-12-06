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
