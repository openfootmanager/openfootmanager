import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, it, vi } from "vitest";

import type { GameStateData } from "../../store/gameStore";
import DashboardTabContent from "./DashboardTabContent";
import { createDashboardTabContentModel } from "./dashboardTabContentModel";

/** Stands in for a list: like one, it reads what is kept only when it opens. */
function List({ gameState }: { gameState: GameStateData }) {
  const [openedIn] = useState(gameState.career_token);
  return `Opened in career ${openedIn}`;
}
vi.mock("../players/PlayersListTab", () => ({ default: List }));
vi.mock("../scouting/ScoutingTab", () => ({ default: List }));
vi.mock("../youthAcademy/YouthAcademyTab", () => ({ default: List }));

/** The dashboard's content on `activeTab`, in the career of this token. */
function content(activeTab: string, careerToken: number) {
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
        initialMessageId: null,
        handlers,
      })}
    />
  );
}

describe("DashboardTabContent player lists", () => {
  /**
   * Given the Players, the Scouting or the Youth tab open in one career
   * When another career is loaded over it
   * Then the tab opens afresh.
   */
  it.each(["Players", "Scouting", "Youth"])(
    "opens the %s tab afresh for another career",
    async (tab) => {
      const { rerender } = render(content(tab, 1));
      await screen.findByText("Opened in career 1");
      rerender(content(tab, 2));
      await screen.findByText("Opened in career 2");
    },
  );
});
