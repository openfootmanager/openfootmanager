import { renderHook, waitFor } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { resetTacticsLineupCache } from "../../hooks/useTacticsLineupProjection";
import type { GameStateData, PlayerData, TeamData } from "../../store/gameStore";
import { usePlayerProfileActions } from "./usePlayerProfileActions";

/**
 * The roles a profile offers for a starter are those of the slot he fills (the backend validates a
 * role against it), and a slot the manager moved within its line is a different slot.
 */

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("./useContractActionsFlow", () => ({
  useContractActionsFlow: () => ({ showTerminationModal: false, openTerminationModal: vi.fn() }),
}));
vi.mock("./useContractRenewalFlow", () => ({
  useContractRenewalFlow: () => ({ showRenewalModal: false, openRenewalModal: vi.fn() }),
}));
vi.mock("./useScoutPlayerFlow", () => ({ useScoutPlayerFlow: () => ({}) }));
vi.mock("../transfers/useFreeAgentContractFlow", () => ({ useFreeAgentContractFlow: () => ({}) }));
vi.mock("../transfers/useTransferBidFlow", () => ({ useTransferBidFlow: () => ({}) }));

const mockedInvoke = vi.mocked(invoke);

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

/** A club whose eleven stand in a 4-4-2's own positions, with slot 6 moved to defensive midfield. */
function gameWithSlotSixMoved(): { game: GameStateData; player: PlayerData } {
  const players = FOUR_FOUR_TWO.map((position, slot) => ({
    id: `p${slot}`,
    team_id: "club",
    position,
    natural_position: position,
    injury: null,
    condition: 90,
  })) as unknown as PlayerData[];
  const team = {
    id: "club",
    formation: "4-4-2",
    slot_positions: FOUR_FOUR_TWO.map((position, slot) =>
      slot === 6 ? "DefensiveMidfielder" : position,
    ),
    starting_xi_ids: players.map((player) => player.id),
    player_roles: {},
  } as unknown as TeamData;
  const game = {
    career_token: 1,
    manager: { team_id: "club" },
    clock: { current_date: "2031-08-01" },
    teams: [team],
    players,
  } as unknown as GameStateData;
  return { game, player: players[6] };
}

const movedLineup = {
  formation: "4-4-2",
  eleven: FOUR_FOUR_TWO.map((position, slot) => ({
    position: slot === 6 ? "DefensiveMidfielder" : position,
    player_id: `p${slot}`,
    role: "Standard",
    familiarity: "natural",
    can_become: [position],
  })),
  slot_positions: FOUR_FOUR_TWO.map((position, slot) =>
    slot === 6 ? "DefensiveMidfielder" : position,
  ),
  substitutes: [],
  reserves: [],
};

describe("usePlayerProfileActions", () => {
  beforeEach(() => {
    resetTacticsLineupCache();
    mockedInvoke.mockReset();
  });

  /**
   * Given a centre midfielder in a slot the manager moved to defensive midfield
   * When his profile offers tactical roles, before and after the backend's lineup has answered
   * Then before it they are a centre midfielder's (the formation's slot), and after it they are a
   *      defensive midfielder's: an anchor man is offered, a box-to-box midfielder is not.
   */
  it("offers the roles of the moved slot the starter fills", async () => {
    mockedInvoke.mockResolvedValue(movedLineup);
    const { game, player } = gameWithSlotSixMoved();

    const { result } = renderHook(() =>
      usePlayerProfileActions({
        player,
        gameState: game,
        isManagerOwnedProfile: true,
        hasAssistantManager: false,
        startWithRenewalModal: false,
        startWithTerminationModal: false,
      }),
    );

    expect(result.current.tacticalRole.options).toContain("BoxToBox");
    await waitFor(() => expect(result.current.tacticalRole.options).toContain("AnchorMan"));
    expect(result.current.tacticalRole.options).not.toContain("BoxToBox");
  });
});
