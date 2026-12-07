import { act, render, waitFor } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { GameStateData, PlayerData, TeamData } from "../store/gameStore";
import type { TacticsLineup } from "../store/generated/TacticsLineup";
import {
  type TacticsLineupAnswer,
  resetTacticsLineupCache,
  useClubLineup,
} from "./useTacticsLineupProjection";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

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
] as const;

/** The backend's lineup for the 4-4-2, with slot `moved` (if any) taken to defensive midfield. */
const lineupOf = (moved?: number): TacticsLineup => ({
  formation: "4-4-2",
  eleven: FOUR_FOUR_TWO.map((position, slot) => ({
    position: slot === moved ? "DefensiveMidfielder" : position,
    player_id: `p${slot}`,
    role: "Standard",
    familiarity: "natural",
    can_become: [position],
  })),
  slot_positions: FOUR_FOUR_TWO.map((position, slot) =>
    slot === moved ? "DefensiveMidfielder" : position,
  ),
  slot_placements: FOUR_FOUR_TWO.map(() => null),
  substitutes: [],
  reserves: [],
});

const player = (id: string, overrides: Partial<PlayerData> = {}) =>
  ({
    id,
    team_id: "club",
    injury: null,
    condition: 90,
    natural_position: "Goalkeeper",
    ...overrides,
  }) as unknown as PlayerData;

/** The game every screen holds: the club, its players and the day. */
const gameWith = (
  slotPositions: string[] = [],
  clockDate = "2031-08-01",
  players = [player("p0")],
): GameStateData =>
  ({
    career_token: 3,
    manager: { team_id: "club" },
    clock: { current_date: clockDate },
    teams: [
      {
        id: "club",
        formation: "4-4-2",
        slot_positions: slotPositions,
        starting_xi_ids: ["p0"],
        player_roles: {},
      } as unknown as TeamData,
    ],
    players,
  }) as unknown as GameStateData;

/** One screen asking for the club's lineup, recording what it is given. */
function Screen({
  name,
  answers,
  game,
}: {
  name: string;
  answers: Record<string, TacticsLineupAnswer>;
  game: GameStateData;
}) {
  answers[name] = useClubLineup(game);
  return null;
}

/** The dashboard, the squad and the profile menu, each a screen of its own, all holding the game. */
function Screens({
  game,
  answers,
}: {
  game: GameStateData;
  answers: Record<string, TacticsLineupAnswer>;
}) {
  return (
    <>
      <Screen name="dashboard" answers={answers} game={game} />
      <Screen name="squad" answers={answers} game={game} />
      <Screen name="profile" answers={answers} game={game} />
    </>
  );
}

describe("useClubLineup", () => {
  beforeEach(() => {
    resetTacticsLineupCache();
    mockedInvoke.mockReset();
  });

  /**
   * Given the dashboard, the squad and the profile menu mounted together on the same game
   * When they ask for the club's lineup
   * Then the backend is asked once and all three are given the answer.
   */
  it("shares one request across every screen that asks", async () => {
    mockedInvoke.mockResolvedValue(lineupOf());
    const answers: Record<string, TacticsLineupAnswer> = {};

    render(<Screens game={gameWith()} answers={answers} />);

    await waitFor(() => {
      for (const name of ["dashboard", "squad", "profile"]) {
        expect(answers[name]?.loaded).toBe(true);
      }
    });
    expect(mockedInvoke).toHaveBeenCalledTimes(1);
    expect(answers.squad.lineup).toEqual(lineupOf());
  });

  /**
   * Given the three screens holding the club's lineup, a centre-midfield slot unmoved
   * When the manager moves slot 6 to defensive midfield (the team's `slot_positions` changes)
   * Then the backend is asked once more, and every screen is given the answer with slot 6 moved.
   */
  it("asks once more when a slot is moved, and every screen sees the moved slot", async () => {
    mockedInvoke.mockResolvedValueOnce(lineupOf()).mockResolvedValueOnce(lineupOf(6));
    const answers: Record<string, TacticsLineupAnswer> = {};
    const { rerender } = render(<Screens game={gameWith()} answers={answers} />);
    await waitFor(() => expect(answers.dashboard?.loaded).toBe(true));
    expect(answers.dashboard.lineup?.eleven[6].position).toBe("CentralMidfielder");

    const moved = [...FOUR_FOUR_TWO] as string[];
    moved[6] = "DefensiveMidfielder";
    act(() => {
      rerender(<Screens game={gameWith(moved)} answers={answers} />);
    });

    await waitFor(() => {
      for (const name of ["dashboard", "squad", "profile"]) {
        expect(answers[name]?.lineup?.eleven[6].position).toBe("DefensiveMidfielder");
      }
    });
    expect(mockedInvoke).toHaveBeenCalledTimes(2);
  });

  /**
   * Given the three screens holding the club's lineup, and a day advance
   * When the game they hold moves to the next day (with the squad's refresh still out elsewhere)
   * Then the backend is asked exactly once more, not once per screen.
   */
  it("asks once more for a new day, however many screens hold the game", async () => {
    mockedInvoke.mockResolvedValue(lineupOf());
    const answers: Record<string, TacticsLineupAnswer> = {};
    const { rerender } = render(<Screens game={gameWith()} answers={answers} />);
    await waitFor(() => expect(answers.dashboard?.loaded).toBe(true));

    act(() => {
      rerender(<Screens game={gameWith([], "2031-08-02")} answers={answers} />);
    });

    await waitFor(() => expect(mockedInvoke).toHaveBeenCalledTimes(2));
    await act(async () => {});
    expect(mockedInvoke).toHaveBeenCalledTimes(2);
  });

  /**
   * Given a request for the club's lineup that has not been answered
   * When a screen reads it
   * Then it is neither loaded nor failed: it is waiting.
   */
  it("is waiting, not failed, while the request is out", async () => {
    mockedInvoke.mockReturnValue(new Promise(() => {}));
    const answers: Record<string, TacticsLineupAnswer> = {};

    render(<Screens game={gameWith()} answers={answers} />);
    await act(async () => {});

    expect(answers.dashboard).toMatchObject({ loaded: false, failed: false, lineup: null });
  });

  /**
   * Given a request for the club's lineup that is refused
   * When a screen reads it, and then the next attempt succeeds
   * Then it is failed (not loaded) after the refusal, and loaded and no longer failed once the
   *      loader's own retry has been answered.
   */
  it("is failed after a refusal and loaded once the retry is answered", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    mockedInvoke.mockRejectedValueOnce(new Error("offline")).mockResolvedValue(lineupOf());
    const answers: Record<string, TacticsLineupAnswer> = {};

    render(<Screens game={gameWith()} answers={answers} />);

    await waitFor(() => expect(answers.dashboard).toMatchObject({ loaded: false, failed: true }));
    await waitFor(() => expect(answers.dashboard).toMatchObject({ loaded: true, failed: false }), {
      timeout: 4000,
    });
    expect(answers.dashboard.lineup).toEqual(lineupOf());
  });
});
