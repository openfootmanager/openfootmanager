import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { makePlayer } from "../../test-utils/tacticsTabFixtures";
import PlayerAttributes from "./PlayerAttributes";

describe("PlayerAttributes", () => {
  /**
   * Given 渲染某球员的属性一览
   * When 渲染
   * Then 显示属性名与数值。
   */
  it("renders attribute names and values", () => {
    const p = makePlayer("cm", "CentralMidfielder", {
      attributes: {
        pace: 75, stamina: 80, strength: 60, agility: 70, passing: 85, shooting: 65,
        tackling: 55, dribbling: 78, defending: 50, positioning: 82, vision: 88,
        decisions: 79, composure: 71, aggression: 66, teamwork: 74, leadership: 69,
        handling: 40, reflexes: 45, aerial: 58,
      },
    });
    render(<PlayerAttributes player={p} />);
    // 物理组与数值
    expect(screen.getByText("75")).toBeTruthy();
    expect(screen.getByText("88")).toBeTruthy();
  });

  /**
   * Given 非门将
   * When 渲染
   * Then 不显示门将属性组。
   */
  it("hides the goalkeeper group for a non-keeper", () => {
    const p = makePlayer("cm", "CentralMidfielder");
    render(<PlayerAttributes player={p} />);
    // 门将组标题（Handling/Reflexes/Aerial 的组名）不应出现
    expect(screen.queryByText(/goalkeeper/i)).toBeNull();
  });
});
