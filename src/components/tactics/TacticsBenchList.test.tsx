import { fireEvent, render, screen } from "@testing-library/react";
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
    render(
      <TacticsBenchList
        players={[sub]}
        onBeginDrag={onBeginDrag}
        onSelectPlayer={vi.fn()}
        selectedPlayerId={null}
      />,
    );
    fireEvent.pointerDown(screen.getByTestId("bench-item-sub"), { clientX: 5, clientY: 5 });
    expect(onBeginDrag).toHaveBeenCalledWith({ kind: "bench", playerId: "sub" }, expect.anything());
  });

  /**
   * Given 渲染列表
   * When 点击某项
   * Then onSelectPlayer 被以该球员调用。
   */
  it("calls onSelectPlayer on click", () => {
    const onSelectPlayer = vi.fn();
    const sub = makePlayer("sub", "Forward");
    render(
      <TacticsBenchList
        players={[sub]}
        onBeginDrag={vi.fn()}
        onSelectPlayer={onSelectPlayer}
        selectedPlayerId={null}
      />,
    );
    fireEvent.click(screen.getByTestId("bench-item-sub"));
    expect(onSelectPlayer).toHaveBeenCalledWith("sub");
  });

  /**
   * Given 某球员被选中
   * When 渲染
   * Then 该项高亮（selected 类）。
   */
  it("highlights the selected player", () => {
    const sub = makePlayer("sub", "Forward");
    render(
      <TacticsBenchList
        players={[sub]}
        onBeginDrag={vi.fn()}
        onSelectPlayer={vi.fn()}
        selectedPlayerId="sub"
      />,
    );
    expect(screen.getByTestId("bench-item-sub").className).toMatch(/accent/);
  });
});
