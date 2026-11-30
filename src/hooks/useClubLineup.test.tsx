import { act, render, waitFor } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { PlayerData, TeamData } from "../store/gameStore";
import type { TacticsLineup } from "../store/generated/TacticsLineup";
import {
  type TacticsLineupAnswer,
  resetTacticsLineupCache,
  useClubLineup,
} from "./useTacticsLineupProjection";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const mockedInvoke = vi.mocked(invoke);

const lineup: TacticsLineup = {
  formation: "4-4-2",
  eleven: [
    {
      position: "Goalkeeper",
      player_id: "gk",
      role: "Standard",
      familiarity: "natural",
      can_become: ["Goalkeeper"],
    },
  ],
  substitutes: [],
  reserves: [],
};

const team = {
  id: "club",
  formation: "4-4-2",
  slot_positions: [],
  starting_xi_ids: ["gk"],
  player_roles: {},
} as unknown as TeamData;

const player = (id: string, overrides: Partial<PlayerData> = {}) =>
  ({
    id,
    team_id: "club",
    injury: null,
    condition: 90,
    natural_position: "Goalkeeper",
    ...overrides,
  }) as unknown as PlayerData;

/** One screen asking for the club's lineup, recording what it is given. */
function Screen({
  name,
  answers,
  team: heldTeam,
  players,
}: {
  name: string;
  answers: Record<string, TacticsLineupAnswer>;
  team: TeamData;
  players: PlayerData[];
}) {
  answers[name] = useClubLineup({
    careerToken: 3,
    team: heldTeam,
    players,
    clockDate: "2031-08-01",
  });
  return null;
}

/**
 * The dashboard holds the game's players; the squad holds them as `get_squad` answered (with the
 * backend's own eligibility flag); the profile menu holds the game's again. Each is a screen of its
 * own, mounted separately.
 */
function Screens({
  heldTeam,
  answers,
}: {
  heldTeam: TeamData;
  answers: Record<string, TacticsLineupAnswer>;
}) {
  const gamePlayers = [player("gk")];
  const squadPlayers = [player("gk", { match_day_eligible: true })];
  return (
    <>
      <Screen name="dashboard" answers={answers} team={heldTeam} players={gamePlayers} />
      <Screen name="squad" answers={answers} team={heldTeam} players={squadPlayers} />
      <Screen name="profile" answers={answers} team={heldTeam} players={gamePlayers} />
    </>
  );
}

describe("useClubLineup", () => {
  beforeEach(() => {
    resetTacticsLineupCache();
    mockedInvoke.mockReset();
  });

  /**
   * Given the dashboard, the squad and the profile menu mounted together, each holding the club in
   *       its own way (the squad's players carry the backend's eligibility flag, the others do not)
   * When they ask for the club's lineup
   * Then the backend is asked once and all three are given the answer.
   */
  it("shares one request across every screen that asks", async () => {
    mockedInvoke.mockResolvedValue(lineup);
    const answers: Record<string, TacticsLineupAnswer> = {};

    render(<Screens heldTeam={team} answers={answers} />);

    await waitFor(() => {
      for (const name of ["dashboard", "squad", "profile"]) {
        expect(answers[name]?.loaded).toBe(true);
      }
    });
    expect(mockedInvoke).toHaveBeenCalledTimes(1);
    expect(answers.squad.lineup).toEqual(lineup);
  });

  /**
   * Given the three screens holding the club's lineup
   * When the manager moves a slot (the team's `slot_positions` changes)
   * Then the backend is asked once more, for all three, and each is given the new answer.
   */
  it("asks once more when a slot is moved, for every screen", async () => {
    const moved = {
      ...lineup,
      eleven: [{ ...lineup.eleven[0], position: "Goalkeeper" as const }],
    };
    mockedInvoke.mockResolvedValueOnce(lineup).mockResolvedValueOnce(moved);
    const answers: Record<string, TacticsLineupAnswer> = {};
    const { rerender } = render(<Screens heldTeam={team} answers={answers} />);
    await waitFor(() => expect(answers.dashboard?.loaded).toBe(true));

    act(() => {
      rerender(
        <Screens
          heldTeam={{ ...team, slot_positions: ["Goalkeeper"] } as unknown as TeamData}
          answers={answers}
        />,
      );
    });

    await waitFor(() => expect(mockedInvoke).toHaveBeenCalledTimes(2));
    await waitFor(() => {
      for (const name of ["dashboard", "squad", "profile"]) {
        expect(answers[name]?.lineup).toEqual(moved);
      }
    });
    expect(mockedInvoke).toHaveBeenCalledTimes(2);
  });
});
