import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import TacticsTab from "./TacticsTab";
import { resetTacticsLineupCache } from "../../hooks/useTacticsLineupProjection";
import { lineupOf } from "../../test-utils/slotPositionLineup";
import type { GameStateData } from "../../store/gameStore";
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
   * A club whose backend answers the lineup for the slots it holds, and a parent that keeps the
   * game the backend answers to a move: moving a slot changes the game, so the lineup is asked for
   * again, as it is in the app.
   */
  function renderMovableLineup() {
    const gameState = makeGameState();
    const roster = gameState.players.filter((p) => p.team_id === "team1");
    const ids = gameState.teams[0].starting_xi_ids;
    let slots: string[] = [...lineupOf(ids).slot_positions];
    mockedInvoke.mockImplementation(async (command: string, args?: unknown) => {
      if (command === "get_squad") return roster;
      if (command === "get_tactics_lineup") return lineupOf(ids, slots);
      if (command === "set_slot_position") {
        const { slotIndex, position } = args as { slotIndex: number; position: string };
        slots = slots.map((own, slot) => (slot === slotIndex ? position : own));
        const moved = structuredClone(gameState);
        moved.teams[0].slot_positions = [...slots];
        return moved;
      }
      return gameState;
    });
    function Parent() {
      const [game, setGame] = useState<GameStateData>(gameState);
      return <TacticsTab gameState={game} onSelectPlayer={vi.fn()} onGameUpdate={setGame} />;
    }
    render(<Parent />);
  }

  /**
   * Given the club's lineup answered, a centre midfielder in slot 6, and a parent that keeps the game
   *       the backend answers
   * When the manager chooses defensive midfield for his slot
   * Then the one set_slot_position command is asked for slot 6, and the screen shows the slot at
   *      defensive midfield from the game the backend answered (its slots changed), not the old one.
   */
  it("moves the slot the manager chose and shows the game the backend answers", async () => {
    renderMovableLineup();

    const select = await screen.findByRole("combobox", { name: "tactics.slotPositionLabel: M2" });
    expect(select).toHaveTextContent("common.posAbbr.CentralMidfielder");
    fireEvent.click(select);
    fireEvent.click(screen.getByRole("option", { name: "common.posAbbr.DefensiveMidfielder" }));

    await waitFor(() =>
      expect(mockedInvoke).toHaveBeenCalledWith("set_slot_position", {
        careerToken: 0,
        slotIndex: 6,
        position: "DefensiveMidfielder",
      }),
    );
    await waitFor(() =>
      expect(
        screen.getByRole("combobox", { name: "tactics.slotPositionLabel: M2" }),
      ).toHaveTextContent("common.posAbbr.DefensiveMidfielder"),
    );
  });

  /**
   * Given a keyboard user with the focus on a slot's select
   * When he commits a new position and the lineup is asked for again (the game's moves changed, so
   *      for a moment the backend has not said what the slot may become)
   * Then once the lineup has answered the select is the focused control again: the control that was
   *      replaced while the answer was awaited does not leave him on the page's body.
   */
  it("keeps the focus on the slot's select across the refresh a move causes", async () => {
    renderMovableLineup();
    const select = await screen.findByRole("combobox", { name: "tactics.slotPositionLabel: M2" });
    select.focus();
    expect(select).toHaveFocus();

    fireEvent.click(select);
    fireEvent.click(screen.getByRole("option", { name: "common.posAbbr.DefensiveMidfielder" }));

    await waitFor(() =>
      expect(
        screen.getByRole("combobox", { name: "tactics.slotPositionLabel: M2" }),
      ).toHaveTextContent("common.posAbbr.DefensiveMidfielder"),
    );
    // The restored select is focused from a mount effect, which can land after the text does:
    // wait for the focus itself rather than asserting it in the same tick, with the same 5s
    // patience the product's own restore window allows (#1558).
    await waitFor(
      () =>
        expect(
          screen.getByRole("combobox", { name: "tactics.slotPositionLabel: M2" }),
        ).toHaveFocus(),
      { timeout: 5_000 },
    );
  }, // The case timeout must outlast the 5s focus wait above, which itself starts only after
  // rendering and the earlier waits have spent their share of the budget.
  20_000);
});
