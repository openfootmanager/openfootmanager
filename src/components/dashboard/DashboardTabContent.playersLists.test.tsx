import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import type { HeldPlayersQueries } from "../../hooks/useHeldPlayersQueries";
import type { GameStateData } from "../../store/gameStore";
import DashboardTabContent from "./DashboardTabContent";
import { createDashboardTabContentModel } from "./dashboardTabContentModel";

const lists = vi.hoisted(() => ({ held: [] as unknown[] }));
/** Stands in for a list: like one, it reads what is kept only when it opens. */
function List({ heldQueries }: { heldQueries?: unknown }) {
  const [openedWith] = useState(heldQueries);
  lists.held.push(openedWith);
  return "The list";
}
vi.mock("../players/PlayersListTab", () => ({ default: List }));
vi.mock("../scouting/ScoutingTab", () => ({ default: List }));

/** The dashboard's content on `activeTab`, in the career of this token. */
function content(activeTab: string, careerToken: number, heldPlayersQueries: HeldPlayersQueries) {
  const handlers = {
    onSelectPlayer: vi.fn(),
    onSelectTeam: vi.fn(),
    onGameUpdate: vi.fn(),
    onNavigate: vi.fn(),
  };
  const gameState = { manager: { id: "manager-1" }, career_token: careerToken };
  return (
    <DashboardTabContent
      viewModel={createDashboardTabContentModel({
        activeTab,
        gameState: gameState as unknown as GameStateData,
        seasonComplete: false,
        visitedOnboardingTabs: new Set<string>(),
        heldPlayersQueries,
        initialMessageId: null,
        handlers,
      })}
    />
  );
}

describe("DashboardTabContent player lists", () => {
  /**
   * Given a dashboard that keeps what the player lists were asked
   * When the Players or the Scouting tab is drawn
   * Then the tab is handed the dashboard's own, where it finds its filters again.
   */
  it.each(["Players", "Scouting"])("hands the %s tab the queries it keeps", async (activeTab) => {
    lists.held = [];
    const held: HeldPlayersQueries = new Map();
    render(content(activeTab, 1, held));
    await screen.findByText("The list");
    expect(lists.held[0]).toBe(held);
  });

  /**
   * Given the Players or the Scouting tab open in one career
   * When another career is loaded over it, with what its own lists were asked
   * Then the tab opens afresh with those.
   */
  it.each(["Players", "Scouting"])("opens the %s tab afresh for another career", async (tab) => {
    const [first, second]: HeldPlayersQueries[] = [new Map(), new Map()];
    const { rerender } = render(content(tab, 1, first));
    await screen.findByText("The list");
    rerender(content(tab, 2, second));
    await screen.findByText("The list");
    expect(lists.held[lists.held.length - 1]).toBe(second);
  });
});
