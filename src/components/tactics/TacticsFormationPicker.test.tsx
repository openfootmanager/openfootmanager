import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { FORMATIONS } from "./TacticsTab.helpers";
import TacticsFormationPicker from "./TacticsFormationPicker";

describe("TacticsFormationPicker", () => {
  /**
   * Given 打开选择器
   * When 渲染并展开
   * Then 列出所有 FORMATIONS，每项带阵型字符串。
   */
  it("lists every formation with its string", () => {
    render(<TacticsFormationPicker value="4-4-2" onChange={vi.fn()} disabled={false} />);
    fireEvent.click(screen.getByRole("button", { name: /formation/i }));
    for (const formation of FORMATIONS) {
      expect(screen.getAllByText(formation).length).toBeGreaterThanOrEqual(1);
    }
  });

  /**
   * Given 展开选择器
   * When 点某阵型
   * Then onChange 被以该阵型调用。
   */
  it("calls onChange with the picked formation", () => {
    const onChange = vi.fn();
    render(<TacticsFormationPicker value="4-4-2" onChange={onChange} disabled={false} />);
    fireEvent.click(screen.getByRole("button", { name: /formation/i }));
    fireEvent.click(screen.getByText("4-3-3"));
    expect(onChange).toHaveBeenCalledWith("4-3-3");
  });

  /**
   * Given disabled
   * When 渲染
   * Then 触发按钮禁用。
   */
  it("disables the trigger when disabled", () => {
    render(<TacticsFormationPicker value="4-4-2" onChange={vi.fn()} disabled />);
    expect(screen.getByRole("button", { name: /formation/i })).toBeDisabled();
  });
});
