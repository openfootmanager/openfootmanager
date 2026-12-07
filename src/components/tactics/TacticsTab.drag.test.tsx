import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../../i18n";
import type { GameStateData } from "../../store/gameStore";
import { resetHarness } from "./TacticsTab.harness";
import TacticsTab from "./TacticsTab";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("../../hooks/useFamiliarity", () => ({
  useFamiliarity: () => ({ loaded: true, familiarityOf: () => "natural" as const }),
}));
vi.mock("../../hooks/usePositionTable", () => ({
  usePositionTable: () => ({
    loaded: true,
    groupOf: (p: string) => p,
    rankOf: () => 0,
    lineRankOf: () => 0,
    lines: () => ["Goalkeeper", "Defender", "Midfielder", "Forward"],
    membersOf: (g: string) => [g],
  }),
}));

/**
 * A game whose saved eleven leaves two defenders on the bench (d3, d4), so the board has bench
 * players to drag. The starting XI is gk1, d1, d2, m1-m4, f1, f2.
 */
function gameWithBench(): GameStateData {
  const game = structuredClone(
    // The harness's makeGame is private; rebuild the shape TacticsTab needs.
    {
      season_context: { season_number: 1, week: 1, day: 1 },
      clock: { current_date: "2026-08-01", start_date: "2026-08-01" },
      manager: {
        display_name: "M", id: "mgr1", first_name: "T", last_name: "M",
        date_of_birth: "1980-01-01", nationality: "GB", reputation: 50,
        satisfaction: 50, fan_approval: 50, team_id: "team1",
        career_stats: { matches_managed: 0, wins: 0, draws: 0, losses: 0, trophies: 0, best_finish: null },
        career_history: [],
      },
      teams: [{
        id: "team1", name: "Test FC", short_name: "TFC", country: "England", city: "C",
        stadium_name: "S", stadium_capacity: 1, finance: 1, manager_id: "mgr1", reputation: 50,
        wage_budget: 1, transfer_budget: 1, season_income: 0, season_expenses: 0,
        formation: "4-4-2", play_style: "Balanced", training_focus: "General",
        training_intensity: "Balanced", training_schedule: "Balanced", founded_year: 1900,
        colors: { primary: "#000", secondary: "#fff" },
        starting_xi_ids: ["gk1", "d1", "d2", "m1", "m2", "m3", "m4", "f1", "f2"],
        form: [], history: [],
      }],
      players: [
        "gk1", "d1", "d2", "d3", "d4", "m1", "m2", "m3", "m4", "f1", "f2",
      ].map((id) => ({
        id, match_name: id.toUpperCase(), full_name: `P ${id}`, date_of_birth: "1998-01-01",
        nationality: "GB", position: id.startsWith("gk") ? "Goalkeeper" : id.startsWith("d") ? "Defender" : id.startsWith("m") ? "Midfielder" : "Forward",
        natural_position: id.startsWith("gk") ? "Goalkeeper" : id.startsWith("d") ? "Defender" : id.startsWith("m") ? "Midfielder" : "Forward",
        alternate_positions: [], training_focus: null,
        attributes: { pace: 60, stamina: 60, strength: 60, agility: 60, passing: 60, shooting: 60, tackling: 60, dribbling: 60, defending: 60, positioning: 60, vision: 60, decisions: 60, composure: 60, aggression: 60, teamwork: 60, leadership: 60, handling: 60, reflexes: 60, aerial: 60 },
        condition: 100, morale: 80, injury: null, team_id: "team1", retired: false,
        match_day_eligible: true,
        contract_end: "2027-06-30", wage: 1, market_value: 1,
        stats: { appearances: 0, goals: 0, assists: 0, clean_sheets: 0, yellow_cards: 0, red_cards: 0, avg_rating: 0, minutes_played: 0 },
        career: [], transfer_listed: false, loan_listed: false, transfer_offers: [], traits: [],
      })),
      staff: [], messages: [], news: [], league: null, scouting_assignments: [], board_objectives: [],
    } as unknown as GameStateData,
  );
  return game;
}

describe("TacticsTab drag (bench list is a workbench column)", () => {
  beforeAll(async () => {
    await i18nReady;
    // jsdom 没有 elementFromPoint；给个默认值，拖拽测试再逐个 spy。
    if (!document.elementFromPoint) {
      document.elementFromPoint = () => null;
    }
  });
  beforeEach(() => { resetHarness(); });
  afterEach(() => { vi.restoreAllMocks(); });

  /**
   * Given a drag in progress over d2's token
   * When the pointer moves
   * Then d2's slot highlights as the drop target; the highlight clears on release.
   */
  it("highlights the slot under the pointer while dragging", async () => {
    const { mockedInvoke } = await import("./TacticsTab.harness");
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return gameWithBench().players;
      return gameWithBench();
    });

    render(<TacticsTab gameState={gameWithBench()} onSelectPlayer={vi.fn()} onGameUpdate={vi.fn()} />);

    vi.spyOn(document, "elementFromPoint").mockReturnValue(screen.getByTestId("pitch-player-d2"));
    await act(async () => { fireEvent.pointerDown(screen.getByTestId("pitch-player-d1"), { clientX: 10, clientY: 10 }); });
    await act(async () => {
      document.dispatchEvent(new PointerEvent("pointermove", { clientX: 80, clientY: 80, bubbles: true }));
    });
    const slot = screen.getByTestId("pitch-slot-2");
    expect(slot).toHaveClass("ring-2", "ring-accent-300/70");

    await act(async () => {
      document.dispatchEvent(new PointerEvent("pointerup", { clientX: 80, clientY: 80, bubbles: true }));
    });
    expect(slot).not.toHaveClass("ring-accent-300/70");
  });

  /**
   * Given a real drag (past the threshold) that ends on a bench item
   * When the browser synthesises a click on the item
   * Then the click is swallowed: the detail drawer does not open (a drag is not a pick).
   */
  it("swallows the synthetic click that follows a real drag", async () => {
    const { mockedInvoke } = await import("./TacticsTab.harness");
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return gameWithBench().players;
      return gameWithBench();
    });

    render(<TacticsTab gameState={gameWithBench()} onSelectPlayer={vi.fn()} onGameUpdate={vi.fn()} />);

    const benchItem = screen.getByTestId("bench-item-d3");
    await act(async () => { fireEvent.pointerDown(benchItem, { clientX: 10, clientY: 10 }); });
    await act(async () => {
      document.dispatchEvent(new PointerEvent("pointermove", { clientX: 80, clientY: 80, bubbles: true }));
    });
    await act(async () => {
      document.dispatchEvent(new PointerEvent("pointerup", { clientX: 80, clientY: 80, bubbles: true }));
    });
    await act(async () => { fireEvent.click(benchItem); });

    expect(screen.queryByRole("dialog")).toBeNull();
  });

  /**
   * Given a plain click (no drag) on a bench item
   * When it lands
   * Then the detail drawer opens (a pick is still a pick).
   */
  it("still opens the detail drawer on a plain click", async () => {
    const { mockedInvoke } = await import("./TacticsTab.harness");
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return gameWithBench().players;
      return gameWithBench();
    });

    render(<TacticsTab gameState={gameWithBench()} onSelectPlayer={vi.fn()} onGameUpdate={vi.fn()} />);

    await act(async () => { fireEvent.click(screen.getByTestId("bench-item-d3")); });

    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });
});
