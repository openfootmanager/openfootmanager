import { fireEvent, render, screen } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import TacticsTab from "./TacticsTab";
import de from "../../i18n/locales/de.json";
import { changeAppLanguage, i18nReady } from "../../i18n";
import { resetTacticsLineupCache } from "../../hooks/useTacticsLineupProjection";
import { lineupOf } from "../../test-utils/slotPositionLineup";
import { familiarityState, makeGameState } from "../../test-utils/tacticsTabFixtures";
import { openDataViewTab } from "./TacticsTab.harness";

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

vi.mock("../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const mockedInvoke = vi.mocked(invoke);

/** A refused slot move, told to the manager in the language of the game (real i18n, German). */
describe("TacticsTab slot position refusals", () => {
  beforeAll(async () => {
    await i18nReady;
    await changeAppLanguage("de");
  });

  afterAll(async () => {
    await changeAppLanguage("en");
  });

  beforeEach(() => {
    localStorage.clear();
    resetTacticsLineupCache();
    mockedInvoke.mockReset();
    familiarityState.arrived = true;
  });

  /**
   * Given the game in German and a backend that refuses the move with the other-line key
   * When the manager chooses a position for a slot
   * Then the alert holds the German sentence for that key, not the key, and no game is handed up.
   */
  it("tells the manager in their language why the move did not save", async () => {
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
    openDataViewTab();

    const select = await screen.findByRole("combobox", {
      name: `${de.tactics.slotPositionLabel}: M2`,
    });
    fireEvent.click(select);
    fireEvent.click(screen.getAllByRole("option")[0]);

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(de.be.error.slotPositionOtherLine);
    expect(alert).not.toHaveTextContent("be.error.slotPositionOtherLine");
    expect(onGameUpdate).not.toHaveBeenCalled();
  });
});
