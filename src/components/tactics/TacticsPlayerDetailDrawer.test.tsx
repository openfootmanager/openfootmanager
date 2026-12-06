import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { makePlayer } from "../../test-utils/tacticsTabFixtures";
import TacticsPlayerDetailDrawer from "./TacticsPlayerDetailDrawer";

const baseProps = {
  position: "CentralMidfielder",
  role: "Standard",
  onRoleChange: vi.fn(),
  matchRoles: undefined,
  onAssignMatchRole: vi.fn(),
  onPromote: vi.fn(),
  onDemote: vi.fn(),
  onAssignBestFit: vi.fn(),
  onOpenProfile: vi.fn(),
  onClose: vi.fn(),
  canPromote: false,
  canDemote: true,
};

describe("TacticsPlayerDetailDrawer", () => {
  /**
   * Given 打开某球员详情
   * When 渲染
   * Then 显示球员名与关闭按钮。
   */
  it("shows the player name and a close button", () => {
    const p = makePlayer("cm", "CentralMidfielder");
    render(<TacticsPlayerDetailDrawer player={p} {...baseProps} />);
    expect(screen.getByText("CM")).toBeTruthy();
    expect(screen.getByRole("button", { name: /close/i })).toBeTruthy();
  });

  /**
   * Given 是首发（canDemote）
   * When 点撤下
   * Then 调用 onDemote。
   */
  it("calls onDemote for a starter", () => {
    const onDemote = vi.fn();
    const p = makePlayer("cm", "CentralMidfielder");
    render(<TacticsPlayerDetailDrawer player={p} {...baseProps} onDemote={onDemote} />);
    fireEvent.click(screen.getByRole("button", { name: /move to bench/i }));
    expect(onDemote).toHaveBeenCalledWith("cm");
  });

  /**
   * Given 是替补（canPromote）
   * When 点提拔
   * Then 调用 onPromote。
   */
  it("calls onPromote for a bench player", () => {
    const onPromote = vi.fn();
    const p = makePlayer("sub", "Forward");
    render(
      <TacticsPlayerDetailDrawer
        player={p}
        {...baseProps}
        canPromote
        canDemote={false}
        onPromote={onPromote}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: /promote/i }));
    expect(onPromote).toHaveBeenCalledWith("sub");
  });

  /**
   * Given 渲染
   * When 点查看资料
   * Then 调用 onOpenProfile。
   */
  it("calls onOpenProfile", () => {
    const onOpenProfile = vi.fn();
    const p = makePlayer("cm", "CentralMidfielder");
    render(<TacticsPlayerDetailDrawer player={p} {...baseProps} onOpenProfile={onOpenProfile} />);
    fireEvent.click(screen.getByRole("button", { name: /profile/i }));
    expect(onOpenProfile).toHaveBeenCalledWith("cm");
  });
});
