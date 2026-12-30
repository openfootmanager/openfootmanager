import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { HeldPlayersQueries } from "../../hooks/useHeldPlayersQueries";
import type { GameStateData } from "../../store/gameStore";
import DashboardTabContent from "./DashboardTabContent";
import { createDashboardTabContentModel } from "./dashboardTabContentModel";

const lists = vi.hoisted(() => ({ held: [] as unknown[] }));
const list = vi.hoisted(() => (props: { heldQueries?: unknown }) => {
  lists.held.push(props.heldQueries);
  return "The list";
});
vi.mock("../players/PlayersListTab", () => ({ default: list }));
vi.mock("../scouting/ScoutingTab", () => ({ default: list }));

describe("DashboardTabContent player lists", () => {
  /**
   * Given a dashboard that keeps what the player lists were asked
   * When the Players or the Scouting tab is drawn
   * Then the tab is handed the dashboard's own, where it finds its filters again.
   */
  it.each(["Players", "Scouting"])("hands the %s tab the queries it keeps", async (activeTab) => {
    lists.held = [];
    const heldPlayersQueries: HeldPlayersQueries = new Map();
    const handlers = {
      onSelectPlayer: vi.fn(),
      onSelectTeam: vi.fn(),
      onGameUpdate: vi.fn(),
      onNavigate: vi.fn(),
    };
    render(
      <DashboardTabContent
        viewModel={createDashboardTabContentModel({
          activeTab,
          gameState: { manager: { id: "manager-1" } } as unknown as GameStateData,
          seasonComplete: false,
          visitedOnboardingTabs: new Set<string>(),
          heldPlayersQueries,
          initialMessageId: null,
          handlers,
        })}
      />,
    );
    await screen.findByText("The list");
    expect(lists.held[0]).toBe(heldPlayersQueries);
  });
});
