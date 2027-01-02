import { render, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { GameStateData } from "../../store/gameStore";
import { EMPTY_SQUAD_LIST_QUERY, type SquadRosterFilters } from "../squad/SquadRosterView.state";
import DashboardTabContent from "./DashboardTabContent";
import {
  createDashboardTabContentModel,
  type DashboardTabContentHandlers,
} from "./dashboardTabContentModel";

const squad = vi.hoisted(() => ({ props: null as Record<string, unknown> | null }));

vi.mock("../squad/SquadTab", () => ({
  default: (props: Record<string, unknown>) => {
    squad.props = props;
    return <div>Squad Tab Mock</div>;
  },
}));

const gameState = { manager: { id: "manager-1" } } as unknown as GameStateData;
const filters: SquadRosterFilters = {
  query: { ...EMPTY_SQUAD_LIST_QUERY, search: "mid" },
  statusFilter: "xi",
};

function renderSquad(handlers: Partial<DashboardTabContentHandlers>) {
  squad.props = null;
  render(
    <DashboardTabContent
      viewModel={createDashboardTabContentModel({
        activeTab: "Squad",
        gameState,
        seasonComplete: false,
        visitedOnboardingTabs: new Set<string>(),
        squadListFilters: filters,
        initialMessageId: null,
        handlers: { ...baseHandlers(), ...handlers },
      })}
    />,
  );
}

function baseHandlers() {
  return {
    onSelectPlayer: vi.fn(),
    onSelectTeam: vi.fn(),
    onGameUpdate: vi.fn(),
    onNavigate: vi.fn(),
  };
}

describe("DashboardTabContent squad list", () => {
  /**
   * Given a dashboard that owns the roster's filters and sort
   * When the Squad tab is drawn
   * Then the roster gets the owner's filters and its handler, through the same model as the sort.
   */
  it("hands the roster the owner's filters and the handler that keeps them", async () => {
    const onSquadListFiltersChange = vi.fn();
    const onSquadListSortChange = vi.fn();

    renderSquad({ onSquadListFiltersChange, onSquadListSortChange });

    await waitFor(() => expect(squad.props).not.toBeNull());
    expect(squad.props?.filterControl).toEqual({
      value: filters,
      onChange: onSquadListFiltersChange,
    });
    expect(squad.props?.onSortStateChange).toBe(onSquadListSortChange);
  });

  /**
   * Given a dashboard with no owner for the filters
   * When the Squad tab is drawn
   * Then the roster is given none, so it keeps its own and still filters.
   */
  it("leaves the roster uncontrolled when nothing owns the filters", async () => {
    renderSquad({});

    await waitFor(() => expect(squad.props).not.toBeNull());
    expect(squad.props?.filterControl).toBeUndefined();
  });
});
