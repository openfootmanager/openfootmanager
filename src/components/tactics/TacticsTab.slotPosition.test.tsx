import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import TacticsTab from "./TacticsTab";
import { resetTacticsLineupCache } from "../../hooks/useTacticsLineupProjection";
import { familiarityState, makeGameState } from "../../test-utils/tacticsTabFixtures";

vi.mock("../../hooks/useFamiliarity", async () => {
  const { cannedFamiliarityModule } = await import("../../test-utils/familiarity");
  const { familiarityState } = await import("../../test-utils/tacticsTabFixtures");
  return cannedFamiliarityModule(
    (playerId) => familiarityState.players.get(playerId),
    () => familiarityState.arrived,
  );
});

vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});

vi.mock("react-i18next", () => ({
  // The error banner pulls in utils/backendI18n -> i18n/index, which registers this plugin.
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, fallback?: string | Record<string, unknown>) =>
      typeof fallback === "string" ? fallback : key,
    i18n: { language: "en" },
  }),
}));

vi.mock("../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);

/** A 4-4-2's slots, as the backend lists them: the only positions its lineup can name for one. */
const FOUR_FOUR_TWO = [
  "Goalkeeper",
  "LeftBack",
  "CenterBack",
  "CenterBack",
  "RightBack",
  "LeftMidfielder",
  "CentralMidfielder",
  "CentralMidfielder",
  "RightMidfielder",
  "Striker",
  "Striker",
];

const LINES: Record<string, string[]> = {
  Goalkeeper: ["Goalkeeper"],
  LeftBack: ["LeftBack", "CenterBack", "RightBack"],
  CenterBack: ["LeftBack", "CenterBack", "RightBack"],
  RightBack: ["LeftBack", "CenterBack", "RightBack"],
  LeftMidfielder: ["DefensiveMidfielder", "CentralMidfielder", "LeftMidfielder"],
  CentralMidfielder: ["DefensiveMidfielder", "CentralMidfielder", "RightMidfielder"],
  RightMidfielder: ["DefensiveMidfielder", "CentralMidfielder", "RightMidfielder"],
  Striker: ["Striker", "LeftWinger", "RightWinger"],
};

/** The backend's lineup for the club's saved eleven in a 4-4-2, every slot its formation's own. */
const lineupOf = (ids: string[]) => ({
  formation: "4-4-2",
  eleven: ids.map((player_id, slot) => ({
    position: FOUR_FOUR_TWO[slot],
    player_id,
    role: "Standard",
    familiarity: "natural",
    can_become: LINES[FOUR_FOUR_TWO[slot]],
  })),
  slot_positions: FOUR_FOUR_TWO,
  substitutes: [],
  reserves: [],
});

/**
 * Moving a slot from the Tactics table: the table's select is the one place the manager does it,
 * and what it offers is the backend's list for that slot.
 */
describe("TacticsTab slot positions", () => {
  beforeEach(() => {
    localStorage.clear();
    resetTacticsLineupCache();
    mockedInvoke.mockReset();
    familiarityState.arrived = true;
  });

  /**
   * Given the club's lineup answered, a centre midfielder in slot 6
   * When the manager chooses defensive midfield for his slot
   * Then the one set_slot_position command is asked for slot 6, and the game it answers is what the
   *      screen hands up.
   */
  it("moves the slot the manager chose and hands up the game it answers", async () => {
    const gameState = makeGameState();
    const roster = gameState.players.filter((p) => p.team_id === "team1");
    const ids = gameState.teams[0].starting_xi_ids;
    const moved = structuredClone(gameState);
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return roster;
      if (command === "get_tactics_lineup") return lineupOf(ids);
      if (command === "set_slot_position") return moved;
      return gameState;
    });
    const onGameUpdate = vi.fn();
    render(
      <TacticsTab gameState={gameState} onSelectPlayer={vi.fn()} onGameUpdate={onGameUpdate} />,
    );

    fireEvent.click(await screen.findByRole("combobox", { name: "tactics.slotPositionLabel: M2" }));
    fireEvent.click(screen.getByRole("option", { name: "common.posAbbr.DefensiveMidfielder" }));

    await waitFor(() =>
      expect(mockedInvoke).toHaveBeenCalledWith("set_slot_position", {
        careerToken: 0,
        slotIndex: 6,
        position: "DefensiveMidfielder",
      }),
    );
    await waitFor(() => expect(onGameUpdate).toHaveBeenCalledWith(moved));
  });

  /**
   * Given a backend that refuses the move
   * When the manager chooses a position
   * Then an alert says it did not save, and no game is handed up.
   */
  it("tells the manager when the move did not save", async () => {
    const gameState = makeGameState();
    const roster = gameState.players.filter((p) => p.team_id === "team1");
    const ids = gameState.teams[0].starting_xi_ids;
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "get_squad") return roster;
      if (command === "get_tactics_lineup") return lineupOf(ids);
      if (command === "set_slot_position") throw "be.error.slotPositionOtherLine";
      return gameState;
    });
    const onGameUpdate = vi.fn();
    render(
      <TacticsTab gameState={gameState} onSelectPlayer={vi.fn()} onGameUpdate={onGameUpdate} />,
    );

    fireEvent.click(await screen.findByRole("combobox", { name: "tactics.slotPositionLabel: M2" }));
    fireEvent.click(screen.getByRole("option", { name: "common.posAbbr.DefensiveMidfielder" }));

    expect(await screen.findByRole("alert")).toBeInTheDocument();
    expect(onGameUpdate).not.toHaveBeenCalled();
  });
});
